import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CommentItemDto,
  type CommentListResult,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockItem } from './BlockItem';

// Comments on a block: the block's badge in the outliner, "Comment on selection" naming the
// block, and the Comments panel's block labels and filter.

const PAGE = 'page-nocny2';
const BLOCK = 'p-n2-3';
const BLOCK_WORDS = 'Trzy głosy typografii';

interface RecordedCall {
  method: RpcMethodName;
  params: unknown;
}

/**
 * The mock transport, with comments that remember their block as the app shell's do
 * (`CommentItemDto.blockId`), every call written down, and `editor.command` made to fail on
 * demand (a block that is gone).
 */
function blockCommentsTransport() {
  const inner = createMockTransport({ language: 'en' });
  const blockOf = new Map<string, string>();
  const calls: RecordedCall[] = [];
  const state = { failEnsureBlockId: false };

  const withBlock = (item: CommentItemDto): CommentItemDto => {
    const blockId = blockOf.get(item.id);
    return blockId ? { ...item, blockId } : item;
  };
  const decorate = (list: CommentListResult): CommentListResult => ({
    ...list,
    threads: list.threads.map((thread) => ({
      ...thread,
      root: withBlock(thread.root),
      replies: thread.replies.map(withBlock),
    })),
  });
  const idsOf = (list: CommentListResult) =>
    new Set(list.threads.flatMap((th) => [th.root.id, ...th.replies.map((r) => r.id)]));

  const transport: RpcTransport = {
    kind: inner.kind,
    subscribe: (listener) => inner.subscribe(listener),
    dispose: () => inner.dispose?.(),
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      if (method === 'editor.command' && state.failEnsureBlockId) {
        const command = (params as RpcParams<'editor.command'>).command;
        if (command.type === 'ensureBlockId') {
          throw new Error(`Block not found: ${command.blockId}`);
        }
      }
      if (method === 'comments.add') {
        const p = params as RpcParams<'comments.add'>;
        const before = idsOf(await inner.call('comments.list', { pageId: p.pageId }));
        const after = await inner.call('comments.add', p);
        if (p.blockId) {
          for (const id of idsOf(after)) {
            if (!before.has(id)) blockOf.set(id, p.blockId.replace(/^\^/, ''));
          }
        }
        return decorate(after) as RpcResult<M>;
      }
      const result = await inner.call(method, params);
      if (method.startsWith('comments.')) {
        return decorate(result as CommentListResult) as RpcResult<M>;
      }
      return result;
    },
  };
  const callsOf = <M extends RpcMethodName>(method: M) =>
    calls.filter((c) => c.method === method).map((c) => c.params as RpcParams<M>);
  return { transport, callsOf, state };
}

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

async function openNocnyPage(width: number) {
  setViewportWidth(width);
  const rpc = blockCommentsTransport();
  render(<App client={new BrulionClient(rpc.transport)} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().openPage(PAGE);
  });
  const pageView = await screen.findByTestId('page-view');
  const row = () => pageView.querySelector<HTMLElement>(`[data-block-id="${BLOCK}"]`)!;
  const badge = () => row().querySelector<HTMLElement>(`[data-testid="block-comments-${BLOCK}"]`);
  const blockId = () =>
    useAppStore.getState().activePage?.blocks.find((b) => b.id === BLOCK)?.blockId ?? null;
  return { ...rpc, pageView, row, badge, blockId };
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

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
});

afterEach(() => {
  vi.restoreAllMocks();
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
    // The other blocks have no comments of their own: the seeded thread is the page's.
    expect(page.pageView.querySelectorAll('.block-comment-badge')).toHaveLength(1);

    // In the list the thread carries its block's name; the page's own thread carries none.
    const labels = within(panel).getAllByTestId(/^comment-block-/);
    expect(labels).toHaveLength(1);
    expect(labels[0]).toHaveTextContent(BLOCK_WORDS);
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
    fireEvent.click(within(panel).getAllByTestId(/^comment-block-/)[0]!);
    expect(await within(panel).findByTestId('comments-block-filter')).toBeInTheDocument();
    expect(within(panel).queryByTestId('comment-thread-cmt-seed-1')).toBeNull();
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
    page.state.failEnsureBlockId = true;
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
