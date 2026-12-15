import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockItem } from './BlockItem';

// Comments on a block: the block's badge in the outliner, "Comment on selection" naming the
// block, and the Comments panel's block labels and filter.

const PAGE = 'page-nocny2';
const SEEDED_BLOCK = 'p-n2-2';
const SEEDED_BLOCK_ID = 'nocny-surfaces';
const SEEDED_BLOCK_WORDS = 'Prawdziwa czerń pod treścią notatki';
const SEEDED_BLOCK_COMMENT = 'cmt-seed-3';
const BLOCK = 'p-n2-3';
const BLOCK_WORDS = 'Trzy głosy typografii';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

async function openNocnyPage(width: number) {
  setViewportWidth(width);
  const transport = createMockTransport({ language: 'en' });
  const originalCall = transport.call.bind(transport);
  const callSpy = vi.spyOn(transport, 'call');
  const callsOf = <M extends RpcMethodName>(method: M) =>
    callSpy.mock.calls
      .filter(([m]) => m === method)
      .map(([, params]) => params as RpcParams<M>);
  const failNextEnsureBlockId = () => {
    callSpy.mockImplementation(async (method, params) => {
      if (
        method === 'editor.command' &&
        (params as RpcParams<'editor.command'>).command.type === 'ensureBlockId'
      ) {
        const command = (params as RpcParams<'editor.command'>).command as {
          type: 'ensureBlockId';
          blockId: string;
        };
        throw new Error(`Block not found: ${command.blockId}`);
      }
      return originalCall(method, params);
    });
  };

  render(<App client={new BrulionClient(transport)} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().openPage(PAGE);
  });
  const pageView = await screen.findByTestId('page-view');
  const row = (id = BLOCK) => pageView.querySelector<HTMLElement>(`[data-block-id="${id}"]`)!;
  const badge = (id = BLOCK) =>
    row(id).querySelector<HTMLElement>(`[data-testid="block-comments-${id}"]`);
  const blockId = (id = BLOCK) =>
    useAppStore.getState().activePage?.blocks.find((b) => b.id === id)?.blockId ?? null;
  return { transport, callsOf, failNextEnsureBlockId, pageView, row, badge, blockId };
}

/** Selects `words` in the block's editor and presses "Comment" on the selection toolbar. */
async function commentOnSelection(row: HTMLElement, words: string) {
  fireEvent.click(row.querySelector<HTMLElement>('.block-content')!);
  const textarea = row.querySelector<HTMLTextAreaElement>(`textarea[data-block-input="${BLOCK}"]`)!;
  const start = textarea.value.indexOf(words);
  expect(start).toBeGreaterThanOrEqual(0);
  textarea.setSelectionRange(start, start + words.length);
  fireEvent.select(textarea);
  fireEvent.click(await within(row).findByTestId('selection-toolbar-comment'));
  return screen.findByTestId('comments-panel');
}

function writeComment(panel: HTMLElement, body: string) {
  fireEvent.change(within(panel).getByTestId('comment-body-input'), { target: { value: body } });
  fireEvent.click(within(panel).getByTestId('comment-submit-btn'));
}


/** Shows the open page in Reading mode. */
async function showReading(pageView: HTMLElement) {
  fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
  return within(pageView).findByTestId('page-reading-view');
}

/** Selects `words` in Reading mode, as a mouse would, and presses "Comment" on the toolbar. */
async function commentOnReadingSelection(reading: HTMLElement, words: string) {
  const walker = document.createTreeWalker(reading, NodeFilter.SHOW_TEXT);
  let node: Node | null = walker.nextNode();
  while (node && !(node.textContent ?? '').includes(words)) node = walker.nextNode();
  expect(node).not.toBeNull();
  const start = node!.textContent!.indexOf(words);
  const range = document.createRange();
  range.setStart(node!, start);
  range.setEnd(node!, start + words.length);
  const selection = window.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  fireEvent.mouseUp(node!.parentElement!);
  fireEvent.click(await within(reading).findByTestId('selection-toolbar-comment'));
  return screen.findByTestId('comments-panel');
}

/** Records the elements scrolled into view (jsdom has no `scrollIntoView`). */
function recordScrolls() {
  const scrolled: Element[] = [];
  Object.defineProperty(Element.prototype, 'scrollIntoView', {
    configurable: true,
    writable: true,
    value(this: Element) {
      scrolled.push(this);
    },
  });
  return scrolled;
}

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
});

afterEach(() => {
  vi.restoreAllMocks();
  delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
  window.getSelection()?.removeAllRanges();
  useAppStore.getState().dispose();
});

describe('BlockItem comment badge', () => {
  const block = { id: 'blk-7', indent: 0, text: 'Zażółć gęślą jaźń', blockId: 'k3f9ab' };

  beforeEach(() => {
    useAppStore.setState({ language: 'en' });
  });

  it('shows how many of the block’s threads are open and opens them when pressed', () => {
    const onOpen = vi.fn();
    render(
      <BlockItem block={block} commentCount={{ open: 2, total: 3 }} onOpenBlockComments={onOpen} />,
    );
    const badge = screen.getByTestId('block-comments-blk-7');
    expect(badge).toHaveTextContent(/^2$/);
    expect(badge).toHaveAccessibleName('Comments on this block — open: 2 of 3');
    expect(badge).not.toHaveClass('block-comment-badge--resolved');
    // The row keeps room for its menu button beside the badge.
    expect(badge.closest('.block-body')).toHaveClass('block-body--has-comments');

    fireEvent.click(badge);
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(onOpen).toHaveBeenCalledWith('blk-7');
  });

  it('says that every thread is resolved instead of counting none', () => {
    render(<BlockItem block={block} commentCount={{ open: 0, total: 2 }} />);
    const badge = screen.getByTestId('block-comments-blk-7');
    expect(badge).toHaveClass('block-comment-badge--resolved');
    expect(badge).toHaveAccessibleName('Comments on this block — all resolved (2)');
    expect(badge).toHaveTextContent('');
    expect(badge.querySelectorAll('svg')).toHaveLength(2);
  });

  it('shows no badge on a block without comments', () => {
    const { rerender } = render(<BlockItem block={block} />);
    expect(screen.queryByTestId('block-comments-blk-7')).toBeNull();
    rerender(<BlockItem block={block} commentCount={{ open: 0, total: 0 }} />);
    expect(screen.queryByTestId('block-comments-blk-7')).toBeNull();
    expect(document.querySelector('.block-body--has-comments')).toBeNull();
  });

  it('stays on the row while the block is being written', () => {
    render(
      <BlockItem block={block} editable isFocused commentCount={{ open: 1, total: 1 }} />,
    );
    expect(document.querySelector('textarea[data-block-input="blk-7"]')).not.toBeNull();
    expect(screen.getByTestId('block-comments-blk-7')).toHaveTextContent('1');
  });
});

describe('comments on a block: outliner badge and Comments panel', () => {
  it('surfaces the seeded block comment badge directly from the mock transport and filters by it', async () => {
    const page = await openNocnyPage(1280);
    expect(page.blockId(SEEDED_BLOCK)).toBe(SEEDED_BLOCK_ID);
    const seededBadge = page.badge(SEEDED_BLOCK);
    expect(seededBadge).not.toBeNull();
    expect(seededBadge).toHaveTextContent(/^1$/);
    expect(seededBadge).toHaveAccessibleName('Comments on this block — open: 1 of 1');
    expect(page.pageView.querySelectorAll('.block-comment-badge')).toHaveLength(1);
    expect(page.badge()).toBeNull();

    fireEvent.click(seededBadge!);
    const panel = await screen.findByTestId('comments-panel');
    expect(useAppStore.getState().commentsBlockFilter).toEqual({
      pageId: PAGE,
      blockId: SEEDED_BLOCK_ID,
    });
    expect(within(panel).getByTestId('comments-block-filter-label')).toHaveTextContent(
      SEEDED_BLOCK_WORDS,
    );
    expect(within(panel).getByTestId(`comment-thread-${SEEDED_BLOCK_COMMENT}`)).toBeInTheDocument();
    expect(within(panel).queryByTestId('comment-thread-cmt-seed-1')).toBeNull();
    expect(within(panel).getByTestId('comments-count')).toHaveTextContent('1/1');

    fireEvent.click(within(panel).getByTestId('comments-filter-clear'));
    await waitFor(() => {
      expect(within(panel).getByTestId('comment-thread-cmt-seed-1')).toBeInTheDocument();
    });
    expect(within(panel).getByTestId(`comment-block-${SEEDED_BLOCK_COMMENT}`)).toHaveTextContent(
      SEEDED_BLOCK_WORDS,
    );
    expect(
      within(within(panel).getByTestId('comment-thread-cmt-seed-1')).queryByTestId(
        /^comment-block-/,
      ),
    ).toBeNull();
    expect(within(panel).getByTestId('comments-count')).toHaveTextContent('2/2');
  });

  it('"Comment on selection" names the block, gives it an id only when sent, and badges it', async () => {
    const page = await openNocnyPage(1280);
    expect(page.badge()).toBeNull();
    expect(page.blockId()).toBeNull();

    const panel = await commentOnSelection(page.row(), 'Literata');
    await waitFor(() => {
      expect(within(panel).getByTestId('comment-quote-input')).toHaveValue('Literata');
    });
    // The composer says which block the comment is about, by the block's words.
    expect(within(panel).getByTestId('comment-target-block-label')).toHaveTextContent(BLOCK_WORDS);
    expect(within(panel).getByTestId('comment-body-input')).toHaveAttribute(
      'placeholder',
      'Add a comment to this block…',
    );
    // Nothing is written into the note for a comment that is not sent yet.
    expect(page.blockId()).toBeNull();
    expect(page.callsOf('editor.command').some((p) => p.command.type === 'ensureBlockId')).toBe(
      false,
    );

    writeComment(panel, 'Czy Literata zostaje? Zażółć gęślą jaźń');
    await waitFor(() => expect(page.badge()).not.toBeNull());

    const blockId = page.blockId();
    expect(blockId).toBeTruthy();
    expect(page.callsOf('comments.add').at(-1)).toEqual({
      pageId: PAGE,
      body: 'Czy Literata zostaje? Zażółć gęślą jaźń',
      quote: 'Literata',
      blockId,
    });
    expect(page.badge()).toHaveTextContent(/^1$/);
    expect(page.badge()).toHaveAccessibleName('Comments on this block — open: 1 of 1');
    // Only the seeded block and the newly commented block carry badges; the seeded page thread has none.
    expect(page.pageView.querySelectorAll('.block-comment-badge')).toHaveLength(2);
    expect(page.badge(SEEDED_BLOCK)).toHaveTextContent(/^1$/);

    // In the list both block threads carry their block's name; the page's own thread carries none.
    const labels = within(panel).getAllByTestId(/^comment-block-/);
    expect(labels).toHaveLength(2);
    expect(labels.some((el) => el.textContent?.includes(SEEDED_BLOCK_WORDS))).toBe(true);
    expect(labels.some((el) => el.textContent?.includes(BLOCK_WORDS))).toBe(true);
    expect(
      within(within(panel).getByTestId('comment-thread-cmt-seed-1')).queryByTestId(
        /^comment-block-/,
      ),
    ).toBeNull();
    // Sent: the composer is the page's again.
    expect(within(panel).queryByTestId('comment-target-block')).toBeNull();
  });

  it('the badge opens Comments filtered to its block; "Show all" brings the others back', async () => {
    const page = await openNocnyPage(1280);
    const panelAtFirst = await commentOnSelection(page.row(), 'Inter');
    writeComment(panelAtFirst, 'Inter do obsługi?');
    await waitFor(() => expect(page.badge()).not.toBeNull());
    const blockId = page.blockId()!;

    // Another tab of the side panel is shown; the badge brings Comments back, filtered.
    act(() => useAppStore.getState().setInspectorTab('outline'));
    await waitFor(() => expect(screen.queryByTestId('comments-panel')).toBeNull());
    fireEvent.click(page.badge()!);

    const panel = await screen.findByTestId('comments-panel');
    expect(useAppStore.getState().commentsBlockFilter).toEqual({ pageId: PAGE, blockId });
    expect(useAppStore.getState().inspectorOpen).toBe(true);
    const filter = within(panel).getByTestId('comments-block-filter');
    expect(within(filter).getByTestId('comments-block-filter-label')).toHaveTextContent(
      BLOCK_WORDS,
    );
    expect(within(panel).queryByTestId('comment-thread-cmt-seed-1')).toBeNull();
    expect(within(panel).getAllByTestId(/^comment-thread-/)).toHaveLength(1);
    expect(within(panel).getByText('Inter do obsługi?')).toBeInTheDocument();
    expect(within(panel).getByTestId('comments-count')).toHaveTextContent('1/1');

    // A comment written under the filter is the block's — unless it is taken off the block.
    expect(within(panel).getByTestId('comment-target-block-label')).toHaveTextContent(BLOCK_WORDS);
    writeComment(panel, 'Drugi wątek tego bloku');
    await waitFor(() => expect(page.badge()).toHaveTextContent(/^2$/));
    expect(page.callsOf('comments.add').at(-1)).toMatchObject({ blockId });

    fireEvent.click(within(panel).getByTestId('comment-target-clear'));
    expect(within(panel).queryByTestId('comment-target-block')).toBeNull();
    writeComment(panel, 'O całej stronie');
    await waitFor(() => expect(page.callsOf('comments.add')).toHaveLength(3));
    expect(page.callsOf('comments.add').at(-1)).toEqual({ pageId: PAGE, body: 'O całej stronie' });
    expect(page.badge()).toHaveTextContent(/^2$/);
    // Still the block's list: the page's new comment is not in it.
    expect(within(panel).queryByText('O całej stronie')).toBeNull();

    fireEvent.click(within(panel).getByTestId('comments-filter-clear'));
    await waitFor(() => {
      expect(within(panel).getByTestId('comment-thread-cmt-seed-1')).toBeInTheDocument();
    });
    expect(within(panel).queryByTestId('comments-block-filter')).toBeNull();
    expect(within(panel).getByText('O całej stronie')).toBeInTheDocument();
    expect(useAppStore.getState().commentsBlockFilter).toBeNull();

    // A thread's block name is the same filter.
    const newBlockLabel = within(panel)
      .getAllByTestId(/^comment-block-/)
      .find((el) => el.textContent?.includes(BLOCK_WORDS))!;
    fireEvent.click(newBlockLabel);
    expect(await within(panel).findByTestId('comments-block-filter')).toBeInTheDocument();
    expect(within(panel).getByTestId('comments-block-filter-label')).toHaveTextContent(BLOCK_WORDS);
    expect(within(panel).queryByTestId('comment-thread-cmt-seed-1')).toBeNull();
    expect(within(panel).queryByTestId(`comment-thread-${SEEDED_BLOCK_COMMENT}`)).toBeNull();
  });

  it('an answer stays with its thread’s block, and resolving every thread turns the badge', async () => {
    const page = await openNocnyPage(1280);
    const panel = await commentOnSelection(page.row(), 'JetBrains Mono');
    writeComment(panel, 'Mono tylko do liczb?');
    await waitFor(() => expect(page.badge()).not.toBeNull());
    const blockId = page.blockId()!;
    const thread = within(panel)
      .getAllByTestId(/^comment-thread-/)
      .find((el) => within(el).queryByText('Mono tylko do liczb?'))!;
    const rootId = thread.getAttribute('data-testid')!.replace('comment-thread-', '');

    fireEvent.click(within(thread).getByTestId(`comment-reply-toggle-${rootId}`));
    fireEvent.change(within(thread).getByTestId(`comment-reply-input-${rootId}`), {
      target: { value: 'Tak — i do dat.' },
    });
    fireEvent.click(within(thread).getByTestId(`comment-reply-submit-${rootId}`));
    await waitFor(() => expect(within(thread).getByText('Tak — i do dat.')).toBeInTheDocument());
    expect(page.callsOf('comments.add').at(-1)).toEqual({
      pageId: PAGE,
      body: 'Tak — i do dat.',
      parentId: rootId,
      blockId,
    });
    // An answer is no thread of its own.
    expect(page.badge()).toHaveTextContent(/^1$/);

    fireEvent.click(within(thread).getByTestId(`comment-resolve-${rootId}`));
    await waitFor(() => expect(page.badge()).toHaveClass('block-comment-badge--resolved'));
    expect(page.badge()).toHaveAccessibleName('Comments on this block — all resolved (1)');

    fireEvent.click(within(thread).getByTestId(`comment-delete-${rootId}`));
    await waitFor(() => expect(page.badge()).toBeNull());
  });

  it('does not move a comment to the page when its block is gone', async () => {
    const page = await openNocnyPage(1280);
    const panel = await commentOnSelection(page.row(), 'Literata');
    page.failNextEnsureBlockId();
    writeComment(panel, 'Uwaga do bloku, którego już nie ma');

    await screen.findByText(/This block is no longer in the note/);
    expect(page.callsOf('comments.add')).toHaveLength(0);
    // What was written is still there, and so is the block's name with its "×".
    expect(within(panel).getByTestId('comment-body-input')).toHaveValue(
      'Uwaga do bloku, którego już nie ma',
    );
    fireEvent.click(within(panel).getByTestId('comment-target-clear'));
    fireEvent.click(within(panel).getByTestId('comment-submit-btn'));
    await waitFor(() => expect(page.callsOf('comments.add')).toHaveLength(1));
    expect(page.callsOf('comments.add')[0]).toEqual({
      pageId: PAGE,
      body: 'Uwaga do bloku, którego już nie ma',
      quote: 'Literata',
    });
    expect(page.badge()).toBeNull();
  });

  it('on a phone the badge opens the Comments sheet', async () => {
    const page = await openNocnyPage(390);
    await act(async () => {
      await useAppStore
        .getState()
        .runEditorCommand(PAGE, { type: 'ensureBlockId', blockId: BLOCK });
    });
    const blockId = page.blockId()!;
    await act(async () => {
      await useAppStore
        .getState()
        .addPageComment({ pageId: PAGE, body: 'Z telefonu: żółć', blockId });
    });
    await waitFor(() => expect(page.badge()).toHaveTextContent(/^1$/));
    expect(useAppStore.getState().mobileInspectorOpen).toBe(false);

    fireEvent.click(page.badge()!);
    await waitFor(() => expect(useAppStore.getState().mobileInspectorOpen).toBe(true));
    expect(useAppStore.getState().inspectorTab).toBe('comments');
    const panel = await screen.findByTestId('comments-panel');
    expect(within(panel).getByTestId('comments-block-filter-label')).toHaveTextContent(BLOCK_WORDS);
    expect(within(panel).getByText('Z telefonu: żółć')).toBeInTheDocument();
    expect(within(panel).queryByTestId('comment-thread-cmt-seed-1')).toBeNull();
  });

  it('another page shows all of its comments, whatever block was filtered before', async () => {
    const page = await openNocnyPage(1280);
    const panel = await commentOnSelection(page.row(), 'Literata');
    writeComment(panel, 'Filtr tej strony');
    await waitFor(() => expect(page.badge()).not.toBeNull());
    fireEvent.click(page.badge()!);
    await within(panel).findByTestId('comments-block-filter');

    await act(async () => {
      await useAppStore.getState().openPage('page-tauri');
    });
    act(() => useAppStore.getState().setInspectorTab('comments'));
    const otherPanel = await screen.findByTestId('comments-panel');
    expect(within(otherPanel).queryByTestId('comments-block-filter')).toBeNull();
    expect(within(otherPanel).queryByTestId('comment-target-block')).toBeNull();
  });
});

describe('comments on a block: Reading mode, the block menu, and going to the block', () => {
  it('"Comment on selection" in Reading mode names the block and gives it an id when sent', async () => {
    const page = await openNocnyPage(1280);
    expect(page.blockId()).toBeNull();
    const reading = await showReading(page.pageView);

    const panel = await commentOnReadingSelection(reading, 'Literata');
    await waitFor(() => {
      expect(within(panel).getByTestId('comment-quote-input')).toHaveValue('Literata');
    });
    // The comment is the selected block's, not the page's.
    expect(within(panel).getByTestId('comment-target-block-label')).toHaveTextContent(BLOCK_WORDS);
    expect(page.blockId()).toBeNull();
    expect(page.callsOf('editor.command').some((p) => p.command.type === 'ensureBlockId')).toBe(
      false,
    );

    writeComment(panel, 'Literata w czytaniu — zażółć gęślą jaźń');
    await waitFor(() => expect(page.callsOf('comments.add')).toHaveLength(1));
    const blockId = page.blockId();
    expect(blockId).toBeTruthy();
    expect(page.callsOf('comments.add')[0]).toEqual({
      pageId: PAGE,
      body: 'Literata w czytaniu — zażółć gęślą jaźń',
      quote: 'Literata',
      blockId,
    });
  });

  it('a selection over a block that already has an id names that id and writes nothing', async () => {
    const page = await openNocnyPage(1280);
    const reading = await showReading(page.pageView);
    const panel = await commentOnReadingSelection(reading, 'Prawdziwa czerń');
    expect(within(panel).getByTestId('comment-target-block-label')).toHaveTextContent(
      SEEDED_BLOCK_WORDS,
    );
    writeComment(panel, 'Czerń zostaje');
    await waitFor(() => expect(page.callsOf('comments.add')).toHaveLength(1));
    expect(page.callsOf('comments.add')[0]).toMatchObject({ blockId: SEEDED_BLOCK_ID });
    expect(page.callsOf('editor.command').some((p) => p.command.type === 'ensureBlockId')).toBe(
      false,
    );
  });

  it('the block menu\'s "Comment on block" opens Comments about that block, no text selected', async () => {
    const page = await openNocnyPage(1280);
    fireEvent.click(within(page.row()).getByTestId(`block-actions-${BLOCK}`));
    const menu = await screen.findByTestId('block-menu');
    const action = within(menu).getByTestId('block-menu-comment');
    expect(action).toHaveTextContent('Comment on block');
    fireEvent.click(action);

    const panel = await screen.findByTestId('comments-panel');
    await waitFor(() => {
      expect(within(panel).getByTestId('comment-target-block-label')).toHaveTextContent(
        BLOCK_WORDS,
      );
    });
    expect(screen.queryByTestId('block-menu')).toBeNull();
    expect(within(panel).getByTestId('comment-quote-input')).toHaveValue('');
    expect(page.blockId()).toBeNull();

    writeComment(panel, 'Cały blok: ąćęłńóśźż');
    await waitFor(() => expect(page.badge()).not.toBeNull());
    const blockId = page.blockId();
    expect(blockId).toBeTruthy();
    expect(page.callsOf('comments.add').at(-1)).toEqual({
      pageId: PAGE,
      body: 'Cały blok: ąćęłńóśźż',
      blockId,
    });
  });

  it('a thread\'s block name scrolls the outline to the block as well as filtering', async () => {
    const scrolled = recordScrolls();
    const page = await openNocnyPage(1280);
    act(() => useAppStore.getState().setInspectorTab('comments'));
    const panel = await screen.findByTestId('comments-panel');
    fireEvent.click(await within(panel).findByTestId(`comment-block-${SEEDED_BLOCK_COMMENT}`));

    expect(await within(panel).findByTestId('comments-block-filter')).toBeInTheDocument();
    await waitFor(() => {
      expect(scrolled.some((el) => page.row(SEEDED_BLOCK).contains(el))).toBe(true);
    });
  });

  it('a thread\'s block name scrolls Reading mode to the block and marks it', async () => {
    const scrolled = recordScrolls();
    const page = await openNocnyPage(1280);
    const reading = await showReading(page.pageView);
    act(() => useAppStore.getState().setInspectorTab('comments'));
    const panel = await screen.findByTestId('comments-panel');
    fireEvent.click(await within(panel).findByTestId(`comment-block-${SEEDED_BLOCK_COMMENT}`));

    expect(await within(panel).findByTestId('comments-block-filter')).toBeInTheDocument();
    await waitFor(() => expect(scrolled).toHaveLength(1));
    const target = scrolled[0]!;
    expect(reading.contains(target)).toBe(true);
    expect(target).toHaveTextContent(SEEDED_BLOCK_WORDS);
    expect(target).toHaveClass('reading-block--revealed');
  });

  it('on a phone a thread\'s block name closes the sheet over the note and scrolls to the block', async () => {
    const scrolled = recordScrolls();
    const page = await openNocnyPage(390);
    act(() => {
      useAppStore.getState().setInspectorTab('comments');
      useAppStore.getState().setMobileInspectorOpen(true);
    });
    const panel = await screen.findByTestId('comments-panel');
    fireEvent.click(await within(panel).findByTestId(`comment-block-${SEEDED_BLOCK_COMMENT}`));

    await waitFor(() => expect(useAppStore.getState().mobileInspectorOpen).toBe(false));
    expect(useAppStore.getState().commentsBlockFilter).toEqual({
      pageId: PAGE,
      blockId: SEEDED_BLOCK_ID,
    });
    await waitFor(() => {
      expect(scrolled.some((el) => el.closest(`[data-block-id="${SEEDED_BLOCK}"]`))).toBe(true);
    });
    expect(page.row(SEEDED_BLOCK)).toBeInTheDocument();
  });
});
