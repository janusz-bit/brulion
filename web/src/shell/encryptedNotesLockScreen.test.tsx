import { cleanup, fireEvent, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WritingDialog } from '@/shell/WritingDialog';
import { ToastStack } from '@/components';
import { RpcCallError, type AgentMessage, type PageDetail } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  MINUTE,
  NOTE,
  NOTE_PHRASE,
  openNote,
  pageText,
  pass,
  PLAIN_PAGE,
  run,
  show,
  startTimedShell,
  state,
  type TimedShell,
  unlockNote,
  Watcher,
} from '@/test/timedShell';
import { AgentsView } from '@/views/AgentsView';
import { CanvasView } from '@/views/CanvasView';
import { GraphView } from '@/views/GraphView';
import { PageView } from '@/views/PageView';
import { AppShell } from './AppShell';
import { ChatSidePane } from './ChatSidePane';
import { CommentsPanel } from './CommentsPanel';
import { FLUSH_ACTIVE_EDIT_EVENT, flushActiveEdits } from './draftFlush';
import { clearLinkPreviewCache, LinkHoverPreview } from './LinkHoverPreview';
import { TemplatePickerModal } from './TemplatePickerModal';
import { useSayNotSaved } from './typedField';

/**
 * What a lock of the encrypted notes takes off the screen besides the note itself, what it saves
 * first, and what it keeps for the unlock.
 */

let shell: TimedShell;
const flushed = vi.fn();
const onScreen = () => document.body.innerHTML + fieldTexts();
const fieldTexts = () =>
  [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input, textarea')]
    .map((field) => field.value)
    .join('\n');
const timeOver = () => pass(5 * MINUTE + 1000);
/** The same lock, by hand in this window. */
const lockByHand = () => run(() => state().lockEncryptedNote());

beforeEach(async () => {
  vi.useFakeTimers({ now: new Date('2026-12-23T10:00:00') });
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.localStorage.clear();
  clearLinkPreviewCache();
  window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, flushed);
  shell = await startTimedShell();
});

afterEach(() => {
  cleanup();
  state().dispose();
  window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, flushed);
  flushed.mockClear();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('a lock of the encrypted notes takes their text out of', () => {
  it('the whole app', async () => {
    await show(<AppShell />);
    await openNote();
    await pass(1000);
    expect(onScreen()).toContain(NOTE_PHRASE);
    await timeOver();
    expect(onScreen()).not.toContain(NOTE_PHRASE);
  });

  it('the AI writing dialog, and leaves one with another text', async () => {
    await show(
      <>
        <Watcher />
        <WritingDialog />
      </>,
    );
    await openNote();
    const openDialog = (pageId: string) =>
      run(() =>
        state().openWritingDialog({ pageId, sourceText: NOTE_PHRASE, scope: 'block', blockId: 'b' }),
      );
    await openDialog(PLAIN_PAGE);
    await timeOver();
    expect(state().writingDialog?.sourceText).toBe(NOTE_PHRASE);

    await unlockNote();
    await openDialog(NOTE);
    expect(screen.getByTestId('writing-dialog')).toBeInTheDocument();
    await timeOver();
    expect(screen.queryByTestId('writing-dialog')).toBeNull();
    expect(state().writingDialog).toBeNull();
  });

  it('the dialog that encrypts a selection', async () => {
    await openNote();
    await show(
      <>
        <Watcher />
        <PageView />
      </>,
    );
    await run(() => state().requestInlineEncrypt(NOTE, `zaznaczone ${NOTE_PHRASE}`));
    const text = () =>
      screen.queryByTestId<HTMLTextAreaElement>('enc-inline-text-input')?.value ?? '';
    expect(text()).toBe(`zaznaczone ${NOTE_PHRASE}`);
    await timeOver();
    expect(screen.queryByTestId('note-encryption-modal')).toBeNull();
    await unlockNote();
    expect(screen.queryByTestId('note-encryption-modal')).toBeNull();
    expect(onScreen()).not.toContain('zaznaczone');
  });

  describe('a card on a canvas', () => {
    const card = () => screen.getByTestId('canvas-node-karta');
    const showCanvas = async () => {
      shell.answers.set('canvas.read', () => ({
        id: 'canvas-main',
        title: 'Plan',
        nodes: [
          { id: 'karta', kind: 'file', x: 0, y: 0, width: 300, height: 200, text: '', pageId: NOTE },
        ],
        edges: [],
      }));
      await show(<Watcher />);
      await openNote();
      await run(() => state().openPage(PLAIN_PAGE));
      await run(() => state().loadCanvas('canvas-main'));
    };

    it('at once, before the locked note is read', async () => {
      await showCanvas();
      await show(<CanvasView />);
      expect(card()).toHaveTextContent(NOTE_PHRASE);
      const locked = card().cloneNode(true) as HTMLElement;
      shell.hold('page.read');
      await timeOver();
      expect(card()).not.toHaveTextContent(NOTE_PHRASE);
      await run(() => shell.release('page.read'));
      expect(card()).not.toHaveTextContent(NOTE_PHRASE);
      // It was read again: the card is that of a note, not one that is still waited for.
      expect(card().textContent).toContain('Sejf haseł');
      expect(card().textContent).not.toBe(locked.textContent);
    });

    it('also when it was being read', async () => {
      await showCanvas();
      shell.hold('page.read');
      await show(<CanvasView />);
      await run(() => shell.lock());
      await run(() => shell.release('page.read'));
      expect(card()).toHaveTextContent('Sejf haseł');
      expect(card()).not.toHaveTextContent(NOTE_PHRASE);
    });
  });

  it('the preview beside the graph', async () => {
    await show(<Watcher />);
    await openNote();
    // (A tag in the text of an encrypted note is as secret as the text.)
    const open = { ...(state().activePage as PageDetail), tags: ['hasło-żółw'] };
    await run(() => state().openPage(PLAIN_PAGE));
    shell.answers.set('page.read', () => open);
    useAppStore.setState({
      graph: {
        nodes: [{ id: NOTE, title: 'Sejf haseł', x: 90, y: 90, connections: 0, isToday: false }],
        edges: [],
      } as never,
    });
    await show(<GraphView />);
    fireEvent.keyDown(screen.getByTestId(`graph-node-${NOTE}`), { key: 'Enter' });
    await pass(1000);
    const excerpt = () => screen.queryByTestId('graph-preview-excerpt');
    expect(excerpt()).toHaveTextContent(NOTE_PHRASE);
    expect(onScreen()).toContain('hasło-żółw');
    shell.answers.delete('page.read');
    const reads = () =>
      shell.calls.filter(
        ({ method, params }) =>
          method === 'page.read' && (params as { pageId: string }).pageId === NOTE,
      ).length;
    const before = reads();
    shell.hold('page.read');
    await timeOver();
    expect(onScreen()).not.toContain(NOTE_PHRASE);
    expect(onScreen()).not.toContain('hasło-żółw');
    // It is asked for again, for what is shown of a locked note.
    expect(reads()).toBe(before + 1);
    await run(() => shell.release('page.read'));
    expect(onScreen()).not.toContain(NOTE_PHRASE);
  });

  it('the card of a link, also when it is shown again', async () => {
    await openNote();
    await show(
      <>
        <Watcher />
        <LinkHoverPreview target="Sejf haseł" label="Sejf haseł" />
      </>,
    );
    const hover = async () => {
      fireEvent.mouseEnter(screen.getByRole('button', { name: /Sejf haseł/ }).parentElement!);
      fireEvent.mouseOver(screen.getByRole('button', { name: /Sejf haseł/ }));
      await pass(1000);
    };
    await hover();
    expect(onScreen()).toContain(NOTE_PHRASE);
    // (At once: what is kept of a page to show it again is kept for a short time only.)
    await run(() => shell.lock());
    expect(onScreen()).not.toContain(NOTE_PHRASE);
    fireEvent.mouseOut(screen.getByRole('button', { name: /Sejf haseł/ }));
    await pass(1000);
    await hover();
    expect(onScreen()).not.toContain(NOTE_PHRASE);
  });
});

describe('what is typed and not saved yet when the notes lock', () => {
  it('is saved first, in a window that shows such a note and in no other', async () => {
    await openNote();
    await show(<PageView />);
    await run(() => shell.emit({ type: 'encryption.locked', timeOver: true }));
    expect(flushed).toHaveBeenCalledTimes(1);

    await run(() => state().openPage(PLAIN_PAGE));
    flushed.mockClear();
    await run(() => shell.emit({ type: 'encryption.locked', timeOver: true }));
    expect(flushed).not.toHaveBeenCalled();
  });

  const source = () => screen.getByTestId<HTMLTextAreaElement>('source-editor');
  const writes = () =>
    shell.calls.flatMap(({ method, params }) =>
      method === 'page.write' ? [(params as { content: string }).content] : [],
    );
  const openSource = async () => {
    await run(() => state().updateSettings({ editorSourceMode: true }));
    await openNote();
    await show(
      <>
        <Watcher />
        <PageView />
      </>,
    );
    fireEvent.change(source(), { target: { value: `${source().value}\ndopisane: żółw\n` } });
  };

  /** Types into the text field right before the time is over: `LEFT_MS` later it is. */
  const LEFT_MS = 200;
  const typeLast = async () => {
    await openSource();
    await pass(5 * MINUTE - LEFT_MS);
    shell.calls.length = 0;
    fireEvent.change(source(), { target: { value: `${source().value}na koniec: gęś\n` } });
    expect(writes()).toEqual([]);
  };

  it('goes from the text field to the shell at once when the time is over', async () => {
    await typeLast();
    // The shell still takes it: it keeps the keys for the last saves.
    const locked = { content: '', blocks: [], unlocked: false };
    shell.answers.set('page.write', () => ({ ...state().activePage, ...locked }));
    shell.hold('page.write');
    await pass(LEFT_MS);
    expect(writes()).toEqual([expect.stringContaining('na koniec: gęś')]);
    // Its text stays until the answer: a refusal would leave nothing to save again.
    expect(pageText()).toContain(NOTE_PHRASE);
    await run(() => shell.release('page.write'));
    expect(pageText()).not.toContain(NOTE_PHRASE);
  });

  it('stays with no text on the screen when the lock was by hand: its keys are gone', async () => {
    await openSource();
    shell.hold('page.write');
    await run(() => shell.lock());
    expect(writes()).toEqual([]);
    expect(onScreen()).not.toContain(NOTE_PHRASE);
    expect(pageText()).not.toContain(NOTE_PHRASE);
    await run(() => shell.release('page.write'));
    await unlockNote();
    await pass(5000);
    expect(writes()).toEqual([expect.stringContaining('dopisane: żółw')]);
    expect(source().value).toContain('dopisane: żółw');
  });

  it('is saved from the text field after the unlock when the lock came first', async () => {
    await typeLast();
    shell.answers.set('page.write', () => {
      throw new RpcCallError('locked', 'note_locked');
    });
    await pass(LEFT_MS);
    await pass(5000);
    // Refused once, and not tried again while it is locked.
    expect(writes()).toHaveLength(1);
    expect(onScreen()).not.toContain(NOTE_PHRASE);

    shell.answers.delete('page.write');
    await pass(MINUTE);
    expect(writes()).toHaveLength(1);
    await unlockNote();
    await pass(5000);
    expect(writes().slice(1)).toEqual([expect.stringContaining('na koniec: gęś')]);
    expect(source().value).toContain('na koniec: gęś');
  });

  it('is told of when the locked note is left with it', async () => {
    await openSource();
    shell.answers.set('page.write', () => {
      throw new RpcCallError('locked', 'note_locked');
    });
    await run(() => shell.lock());
    await run(() => state().openPage(PLAIN_PAGE));
    const toast = state().toasts.find((item) => item.secret);
    expect(toast?.message).toContain('Źródło');
    expect(toast?.message).not.toContain('żółw');
    expect(toast?.onAction).toBeUndefined();
  });

  it('puts nothing of the note back with an answer that says it is locked', async () => {
    await openNote();
    const before = state().activePage as PageDetail;
    shell.answers.set('page.setProperty', () => ({ properties: [], locked: true }));
    shell.answers.set('page.read', () => ({ ...before }));
    const shown = new Set<unknown>();
    const stop = useAppStore.subscribe((s) => shown.add(s.activePage?.properties));
    await run(() => state().setPageProperty(NOTE, 'pole', 'wartość'));
    stop();
    expect([...shown]).toEqual([before.properties]);

    shell.answers.set('editor.command', () => ({
      pageId: NOTE,
      mode: 'live',
      blocks: [],
      source: '',
      locked: true,
    }));
    await run(() =>
      state().runEditorCommand(NOTE, { type: 'appendBlock', text: 'żółw' } as never),
    );
    expect(state().activePage?.blocks).toEqual(before.blocks);
    expect(state().activePage?.content).toBe(before.content);
  });
});

describe('what is not in the note yet when it locks', () => {
  const body = () => screen.getByTestId<HTMLTextAreaElement>('comment-body-input');

  it('is a comment that is there again after the unlock', async () => {
    await show(
      <>
        <Watcher />
        <CommentsPanel />
      </>,
    );
    await openNote();
    fireEvent.change(body(), { target: { value: `o haśle ${NOTE_PHRASE}` } });
    await timeOver();
    expect(onScreen()).not.toContain(NOTE_PHRASE);
    fireEvent.change(body(), { target: { value: 'dopisane po blokadzie' } });

    await unlockNote();
    expect(body().value).toBe(`o haśle ${NOTE_PHRASE}\ndopisane po blokadzie`);
  });

  it('is a comment that is gone after a lock by hand', async () => {
    await show(<CommentsPanel />);
    await openNote();
    fireEvent.change(body(), { target: { value: `o haśle ${NOTE_PHRASE}` } });
    await lockByHand();
    expect(body().value).toBe('');
    await unlockNote();
    expect(body().value).toBe('');
  });

  it('is gone too when it is locked by hand after its time was over', async () => {
    await show(
      <>
        <Watcher />
        <CommentsPanel />
      </>,
    );
    await openNote();
    fireEvent.change(body(), { target: { value: `o haśle ${NOTE_PHRASE}` } });
    await timeOver();
    await lockByHand();
    await unlockNote();
    expect(body().value).toBe('');
  });

  /** A field whose text the shell refuses. */
  const NotSaved = () => {
    const sayNotSaved = useSayNotSaved();
    const toasts = useAppStore((s) => s.toasts);
    return (
      <>
        <button
          type="button"
          onClick={() =>
            sayNotSaved(new RpcCallError('zły YAML', 'invalid_params'), {
              field: 'YAML',
              text: `hasło: ${NOTE_PHRASE}`,
              pageId: NOTE,
            })
          }
        >
          odmów
        </button>
        <ToastStack toasts={toasts} onDismiss={() => {}} closeLabel="Zamknij" />
      </>
    );
  };
  const refuse = async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    await show(
      <>
        <Watcher />
        <NotSaved />
      </>,
    );
    await openNote();
    fireEvent.click(screen.getByRole('button', { name: 'odmów' }));
    return writeText;
  };
  const copy = () => screen.queryByRole('button', { name: 'Kopiowanie' });

  it('is a text that was refused: it can be copied while the note is open', async () => {
    const writeText = await refuse();
    expect(onScreen()).not.toContain(NOTE_PHRASE);
    expect(copy()).toBeInTheDocument();
    await timeOver();
    expect(copy()).toBeNull();
    await unlockNote();
    fireEvent.click(copy()!);
    await pass(0);
    expect(writeText).toHaveBeenCalledWith(`hasło: ${NOTE_PHRASE}`);
  });

  it('is a refused text that a lock by hand drops, and the message says so', async () => {
    await refuse();
    const before = state().toasts.at(-1)!.message;
    await lockByHand();
    const after = state().toasts.find((toast) => toast.message.includes('YAML'))!;
    expect(after.message).not.toBe(before);
    expect(after.secret).toBeUndefined();
    await unlockNote();
    expect(copy()).toBeNull();
  });

  it('is a refused text that goes with its notebook', async () => {
    await refuse();
    await timeOver();
    const id = state().toasts.find((toast) => toast.secret)!.id;
    await run(() => state().openVault('/home/user/Drugi'));
    const toast = state().toasts.find((item) => item.id === id)!;
    expect(toast.secret).toBeUndefined();
    expect(toast.onAction).toBeUndefined();
    // A note of the same name in the other notebook brings nothing of it back.
    await openNote();
    expect(copy()).toBeNull();
  });

  it('is a text refused only after its notebook was left', async () => {
    let sayNotSaved!: ReturnType<typeof useSayNotSaved>;
    const Field = () => {
      sayNotSaved = useSayNotSaved();
      return null;
    };
    await show(<Field />);
    await openNote();
    const sayOfThisNotebook = sayNotSaved;
    await run(() => state().openVault('/home/user/Drugi'));
    await run(() =>
      sayOfThisNotebook(new RpcCallError('odmowa', 'io_error'), {
        field: 'YAML',
        text: `hasło: ${NOTE_PHRASE}`,
        pageId: NOTE,
        secret: true,
      }),
    );
    const toast = state().toasts.at(-1)!;
    expect(toast.message).toContain('YAML');
    expect(toast.secret).toBeUndefined();
    expect(toast.onAction).toBeUndefined();
  });

  describe('is a table in the table editor', () => {
    const cell = () => screen.queryByLabelText<HTMLInputElement>('Wiersz 1, kolumna 1');
    const typeTable = async () => {
      await show(
        <>
          <Watcher />
          <PageView />
        </>,
      );
      await openNote();
      await openTable();
      fireEvent.change(cell()!, { target: { value: 'PIN do sejfu 4711' } });
    };
    const openTable = async () => {
      fireEvent.click(screen.getByTestId('page-desktop-more-btn'));
      await pass(0);
      fireEvent.click(screen.getByTestId('page-table-editor-btn'));
      await pass(0);
    };

    it('that is there again after the unlock', async () => {
      await typeTable();
      await timeOver();
      expect(onScreen()).not.toContain('4711');
      expect(screen.queryByTestId('table-editor-modal')).toBeNull();
      await unlockNote();
      expect(cell()?.value).toBe('PIN do sejfu 4711');

      // Closed by the user, it is done with.
      fireEvent.keyDown(window, { key: 'Escape' });
      await pass(1000);
      expect(cell()).toBeNull();
      await openTable();
      expect(cell()?.value).toBe('');
    });

    it('that waits for its page, and is not over another one', async () => {
      await typeTable();
      await run(() => state().openPage(PLAIN_PAGE));
      expect(onScreen()).not.toContain('4711');
      await timeOver();
      await run(() => state().openPage(NOTE));
      expect(onScreen()).not.toContain('4711');
      await unlockNote();
      expect(cell()?.value).toBe('PIN do sejfu 4711');
    });

    it.each([
      ['by hand', () => Promise.resolve()],
      ['by hand after its time was over', timeOver],
    ])('that is gone after a lock %s', async (_, before) => {
      await typeTable();
      await before();
      await lockByHand();
      expect(onScreen()).not.toContain('4711');
      await unlockNote();
      expect(screen.queryByTestId('table-editor-modal')).toBeNull();
      await openTable();
      expect(cell()?.value).toBe('');
    });
  });
});

describe('a block or a new one that is not saved when the note locks', () => {
  const TYPED = 'dopisane do sejfu: żółw 4711';
  /** The block that is edited, or the row below the last one. */
  const places = {
    'a block': async () => {
      fireEvent.click(document.querySelector('[data-block-id] .block-content')!);
      await pass(0);
      return document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
    },
    'the row': async () => {
      fireEvent.click(screen.getByTestId('outliner-append-trigger'));
      await pass(0);
      return screen.getByTestId<HTMLTextAreaElement>('outliner-append-input');
    },
  };
  const type = async (place: keyof typeof places) => {
    await show(
      <>
        <Watcher />
        <PageView />
      </>,
    );
    await openNote();
    const field = await places[place]();
    fireEvent.change(field, { target: { value: TYPED } });
  };
  const refused = (code: string) => () => {
    throw new RpcCallError('odmowa', code);
  };
  const told = () => state().toasts.filter((toast) => toast.secret);
  const copied = async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    await run(() => told()[0]?.onAction?.());
    return writeText.mock.calls.flat();
  };

  it.each(['a block', 'the row'] as const)('%s: the refusal is said once', async (place) => {
    await type(place);
    shell.answers.set('editor.command', refused('io_error'));
    await timeOver();
    await pass(5000);
    expect(onScreen()).not.toContain(TYPED);
    expect(told()).toHaveLength(1);
    expect(told()[0]!.message).not.toContain(TYPED);
    expect(told()[0]!.onAction).toBeUndefined();
    await unlockNote();
    expect(await copied()).toEqual([TYPED]);
  });

  it.each(['a block', 'the row'] as const)('%s: also one that comes late', async (place) => {
    await type(place);
    shell.answers.set(
      'editor.command',
      () =>
        new Promise((_, reject) => {
          setTimeout(() => reject(new RpcCallError('locked', 'note_locked')), 12_000);
        }),
    );
    await timeOver();
    expect(state().activePage?.unlocked).toBe(false);
    await pass(30_000);
    expect(told()).toHaveLength(1);
    await unlockNote();
    expect(await copied()).toEqual([TYPED]);
  });

  it.each(['a block', 'the row'] as const)('%s: a save that works says nothing', async (place) => {
    await type(place);
    await run(() => state().openPage(PLAIN_PAGE));
    await pass(5000);
    expect(state().toasts).toEqual([]);
    const sent = shell.calls.filter(({ method }) => method === 'editor.command');
    expect(sent.map(({ params }) => params)).toEqual([
      expect.objectContaining({ pageId: NOTE, command: expect.objectContaining({ text: TYPED }) }),
    ]);
  });
});

/** When a window hears of the lock its own request ran into. (The browser's shell: within it.) */
const LOCK_TOLD = ['within the request', 'before the answer', 'after the answer'] as const;

/**
 * The paste is the first request after the time was over: the shell saves it with the key kept for
 * that, and answers without its text.
 */
describe('a paste that finds the time over', () => {
  const LIST = '- żółw\n- gęś';
  const clipboard = (html: boolean) => ({
    clipboardData: {
      types: html ? ['text/html', 'text/plain'] : ['text/plain'],
      getData: (type: string) => (type === 'text/html' ? (html ? '<ul>…</ul>' : '') : LIST),
      files: [],
      items: [],
    },
  });
  const field = {
    'a block': async () => {
      fireEvent.click(document.querySelector('[data-block-id] .block-content')!);
      await pass(0);
      const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
      fireEvent.change(input, { target: { value: 'dopisane: ' } });
      input.setSelectionRange(10, 10);
      return input;
    },
    'the row': async () => {
      fireEvent.click(screen.getByTestId('outliner-append-trigger'));
      await pass(0);
      return screen.getByTestId<HTMLTextAreaElement>('outliner-append-input');
    },
  };
  const cases = (['a block', 'the row'] as const).flatMap((place) =>
    [false, true].flatMap((html) =>
      LOCK_TOLD.map((order) => ({ place, order, clip: html ? 'HTML' : 'plain', html })),
    ),
  );

  it.each(cases)('$place, $clip, the lock told $order: saved once', async (paste) => {
    await show(
      <>
        <Watcher />
        <PageView />
      </>,
    );
    await openNote();
    // The computer slept: no timer ran, and the paste itself finds the time over.
    const sleep = () => {
      if (paste.order === 'within the request') vi.setSystemTime(Date.now() + 6 * MINUTE);
    };
    shell.answers.set('editor.pasteHtml', () => {
      sleep();
      return { outcome: 'converted', markdown: LIST, droppedImages: 0 };
    });
    // (Only the lock is told of here; the mock would read the page back as an open one.)
    shell.hold('page.read');
    const input = await field[paste.place]();
    shell.calls.length = 0;
    const sent = () =>
      shell.calls.flatMap(({ method, params }) =>
        method === 'editor.command' ? [(params as { command: object }).command] : [],
      );
    const lock = () => shell.emit({ type: 'encryption.locked', timeOver: true });
    let answer = () => {};
    shell.answers.set('editor.command', () => {
      if (paste.order === 'before the answer') lock();
      return new Promise((resolve) => {
        answer = () =>
          resolve({ pageId: NOTE, mode: 'outline', blocks: [], source: '', locked: true });
      });
    });
    flushed.mockClear();
    if (!paste.html) sleep();
    fireEvent.paste(input, clipboard(paste.html));
    await pass(5);
    expect(flushed).toHaveBeenCalledTimes(paste.order === 'after the answer' ? 0 : 1);
    expect(sent()).toHaveLength(1);
    // The lock waits for the paste: its text is still there.
    expect(pageText()).toContain(NOTE_PHRASE);
    await run(() => answer());
    if (paste.order === 'after the answer') await run(lock);
    await pass(5000);
    expect(pageText()).not.toContain(NOTE_PHRASE);
    expect(sent()).toEqual([
      expect.objectContaining(
        paste.place === 'a block'
          ? { type: 'pasteMarkdown', text: 'dopisane: ', markdown: LIST }
          : { type: 'appendBlock', paste: expect.objectContaining({ markdown: LIST }) },
      ),
    ]);
    expect(state().toasts).toEqual([]);
  });
});

/**
 * What saves the typed text (a key that then changes the note, the caret leaving the block, a quit)
 * is the first request after the time was over: the shell saves the text, and answers without it.
 */
describe('a save of typed text that finds the time over', () => {
  const steps = {
    // (After "głowa".)
    Enter: { caret: 5, save: (el: Element) => fireEvent.keyDown(el, { key: 'Enter' }) },
    'Backspace at the start': {
      caret: 0,
      save: (el: Element) => fireEvent.keyDown(el, { key: 'Backspace' }),
    },
    Tab: { caret: 5, save: (el: Element) => fireEvent.keyDown(el, { key: 'Tab' }) },
    'leaving the block': { caret: 5, save: (el: Element) => fireEvent.blur(el) },
    'a quit': { caret: 5, save: () => flushActiveEdits() },
  };
  const cases = (Object.keys(steps) as Array<keyof typeof steps>).flatMap((step) =>
    LOCK_TOLD.map((order) => ({ step, order })),
  );

  it.each(cases)('$step, the lock told $order: the text is saved once', async (typed) => {
    await show(
      <>
        <Watcher />
        <PageView />
      </>,
    );
    await openNote();
    // (Only the lock is told of here; the mock would read the page back as an open one.)
    shell.hold('page.read');
    const type = async () => {
      // A block with another one above it.
      fireEvent.click(document.querySelectorAll('[data-block-id] .block-content')[1]!);
      await pass(0);
      const field = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
      fireEvent.change(field, { target: { value: 'głowa ogon' } });
      return field;
    };
    const input = await type();
    const { caret, save: saveBy } = steps[typed.step];
    input.setSelectionRange(caret, caret);
    shell.calls.length = 0;
    const sent = () =>
      shell.calls.flatMap(({ method, params }) =>
        method === 'editor.command' ? [(params as { command: object }).command] : [],
      );
    const lock = () => shell.emit({ type: 'encryption.locked', timeOver: true });
    const answers: Array<() => void> = [];
    shell.answers.set('editor.command', () => {
      if (typed.order === 'before the answer' && answers.length === 0) lock();
      return new Promise((resolve) => {
        answers.push(() =>
          resolve({ pageId: NOTE, mode: 'outline', blocks: [], source: '', locked: true }),
        );
      });
    });
    const answerAll = () => run(() => answers.splice(0).forEach((answer) => answer()));
    flushed.mockClear();
    const isWithin = typed.order === 'within the request';
    // (The computer slept: no timer ran, and the request itself finds the time over.)
    if (isWithin) vi.setSystemTime(Date.now() + 6 * MINUTE);
    saveBy(input);
    // (A quit is a flush of its own.)
    const flushes = (isWithin ? 1 : 0) + (typed.step === 'a quit' ? 1 : 0);
    expect(flushed).toHaveBeenCalledTimes(flushes);
    await pass(5);
    // The lock waits for the save: the note is still there.
    expect(pageText()).toContain(NOTE_PHRASE);
    await answerAll();
    if (typed.order === 'after the answer') await run(lock);
    await answerAll();
    await pass(5000);
    expect(pageText()).not.toContain(NOTE_PHRASE);
    const save = expect.objectContaining({ type: 'updateBlock', text: 'głowa ogon' });
    expect(sent()).toEqual([save]);
    expect(state().toasts).toEqual([]);

    // The same text typed after the unlock, into a block that reads otherwise, is a new one.
    shell.answers.delete('editor.command');
    await run(() => shell.release('page.read'));
    await unlockNote();
    fireEvent.blur(await type());
    await pass(0);
    expect(sent()).toEqual([save, save]);
  });

  it.each([
    { dirty: true, lockFirst: false, label: 'dirty block, updateBlock locked' },
    { dirty: false, lockFirst: false, label: 'clean block, splitBlock locked' },
    { dirty: true, lockFirst: true, label: 'dirty block, lock event before answer' },
    { dirty: false, lockFirst: true, label: 'clean block, lock event before answer' },
  ])(
    'letters typed between Enter and locked: true are reported ($label)',
    async ({ dirty, lockFirst }) => {
      await show(
        <>
          <Watcher />
          <PageView />
        </>,
      );
      await openNote();
      shell.hold('page.read');
      fireEvent.click(document.querySelectorAll('[data-block-id] .block-content')[1]!);
      await pass(0);
      const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
      if (dirty) {
        fireEvent.change(input, { target: { value: 'głowa ogon' } });
      }
      input.setSelectionRange(5, 5);
      shell.calls.length = 0;

      const answers: Array<() => void> = [];
      shell.answers.set('editor.command', () => {
        if (lockFirst && answers.length === 0) {
          shell.emit({ type: 'encryption.locked', timeOver: true });
        }
        return new Promise((resolve) => {
          answers.push(() =>
            resolve({ pageId: NOTE, mode: 'outline', blocks: [], source: '', locked: true }),
          );
        });
      });

      fireEvent.keyDown(input, { key: 'Enter' });
      for (const ch of 'żółw') {
        fireEvent.keyDown(input, { key: ch });
      }
      await pass(5);
      await run(() => answers.splice(0).forEach((answer) => answer()));
      await pass(50);

      // The letters typed between Enter and the locked answer must produce a not-saved toast
      // without leaking the secret text itself into the toast message.
      expect(state().toasts.length).toBeGreaterThanOrEqual(1);
      expect(state().toasts.some((toast) => toast.id.startsWith('draft-not-saved-'))).toBe(true);
      for (const toast of state().toasts) {
        expect(toast.message).not.toContain('żółw');
      }
    },
  );

  it('letters entered via change event between Enter and locked: true are not dropped silently', async () => {
    await show(
      <>
        <Watcher />
        <PageView />
      </>,
    );
    await openNote();
    shell.hold('page.read');
    fireEvent.click(document.querySelectorAll('[data-block-id] .block-content')[1]!);
    await pass(0);
    const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
    fireEvent.change(input, { target: { value: 'głowa ogon' } });
    input.setSelectionRange(5, 5);
    shell.calls.length = 0;

    let answer = () => {};
    shell.answers.set('editor.command', () => {
      return new Promise((resolve) => {
        answer = () =>
          resolve({ pageId: NOTE, mode: 'outline', blocks: [], source: '', locked: true });
      });
    });

    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.change(input, {
      target: { value: 'głoważółw ogon', selectionStart: 9, selectionEnd: 9 },
    });
    await pass(5);
    await run(() => answer());
    await pass(50);

    expect(state().toasts.some((toast) => toast.id.startsWith('draft-not-saved-'))).toBe(true);
    for (const toast of state().toasts) {
      expect(toast.message).not.toContain('żółw');
    }
  });

  it('letters composed via IME between Enter and locked: true are not dropped silently', async () => {
    await show(
      <>
        <Watcher />
        <PageView />
      </>,
    );
    await openNote();
    shell.hold('page.read');
    fireEvent.click(document.querySelectorAll('[data-block-id] .block-content')[1]!);
    await pass(0);
    const input = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
    fireEvent.change(input, { target: { value: 'głowa ogon' } });
    input.setSelectionRange(5, 5);
    shell.calls.length = 0;

    let answer = () => {};
    shell.answers.set('editor.command', () => {
      return new Promise((resolve) => {
        answer = () =>
          resolve({ pageId: NOTE, mode: 'outline', blocks: [], source: '', locked: true });
      });
    });

    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.compositionStart(input);
    fireEvent.input(input, {
      isComposing: true,
      target: { value: 'głoważółw ogon', selectionStart: 9, selectionEnd: 9 },
    });
    await pass(5);
    await run(() => answer());
    await pass(50);

    expect(state().toasts.some((toast) => toast.id.startsWith('draft-not-saved-'))).toBe(true);
    for (const toast of state().toasts) {
      expect(toast.message).not.toContain('żółw');
    }
  });
});

it('a selection made bold by the first click after the time was over is saved once, bold', async () => {
  await show(<PageView />);
  await openNote();
  fireEvent.click(document.querySelectorAll('[data-block-id] .block-content')[1]!);
  await pass(0);
  const field = document.querySelector<HTMLTextAreaElement>('textarea[data-block-input]')!;
  fireEvent.change(field, { target: { value: 'głowa ogon' } });
  field.setSelectionRange(0, 5);
  fireEvent.select(field);
  await pass(0);
  shell.calls.length = 0;
  shell.answers.set('editor.command', () => ({
    pageId: NOTE,
    mode: 'outline',
    blocks: [],
    source: '',
    locked: true,
  }));
  // (The computer slept: the request itself finds the time over, and the lock asks for the draft.)
  vi.setSystemTime(Date.now() + 6 * MINUTE);
  flushed.mockClear();
  fireEvent.click(screen.getByTestId('selection-toolbar-bold'));
  expect(flushed).toHaveBeenCalledTimes(1);
  await pass(5000);
  expect(
    shell.calls.flatMap(({ method, params }) =>
      method === 'editor.command' ? [(params as { command: object }).command] : [],
    ),
  ).toEqual([expect.objectContaining({ type: 'updateBlock', text: '**głowa** ogon' })]);
  expect(pageText()).not.toContain(NOTE_PHRASE);
  expect(state().toasts).toEqual([]);
});

describe('an answer that comes after the lock', () => {
  /** What the store keeps of the note besides its text, made of the text. */
  const madeOfText = () => {
    const { activePageOutline, activePageRichBlocks, pageQr } = state();
    return { outline: activePageOutline.length, rich: activePageRichBlocks, qr: pageQr };
  };
  const NOTHING = { outline: 0, rich: null, qr: null };

  it.each(['stats.summary', 'tags.list'] as const)(
    'brings no outline back after an edit (%s was slow)',
    async (slow) => {
      await openNote();
      expect(madeOfText().outline).toBeGreaterThan(0);
      shell.hold(slow);
      await run(() => {
        void state().runEditorCommand(NOTE, { type: 'appendBlock', text: '# Żółw' } as never);
      });
      await lockByHand();
      expect(madeOfText()).toEqual(NOTHING);
      await run(() => shell.release(slow));
      expect(madeOfText()).toEqual(NOTHING);
    },
  );

  it('brings back no rich blocks and no QR code of the text', async () => {
    await openNote();
    for (const [method, ask] of [
      ['page.richBlocks', () => state().loadPageRichBlocks(NOTE)],
      ['page.qr', () => state().loadPageQr(NOTE)],
    ] as const) {
      shell.hold(method);
      await run(() => {
        void ask();
      });
      await lockByHand();
      await run(() => shell.release(method));
      expect(madeOfText()).toEqual(NOTHING);
      await unlockNote();
    }
  });
});

describe('an answer from before the unlock', () => {
  it('locks nothing on the screen again', async () => {
    await show(<Watcher />);
    await openNote();
    await run(() => state().openInSplitPane(NOTE));
    const inSplit = () => JSON.stringify(state().splitPage);
    expect(inSplit()).toContain(NOTE_PHRASE);
    // The locked page is read back slowly; the note is open again before it comes.
    shell.hold('page.read');
    await timeOver();
    expect(pageText()).not.toContain(NOTE_PHRASE);
    await unlockNote();
    await run(() => shell.release('page.read'));
    expect(pageText()).toContain(NOTE_PHRASE);
    expect(inSplit()).toContain(NOTE_PHRASE);
    expect(state().activePageEncryption?.isUnlocked).toBe(true);
  });

  it('nor does the answer of the last save, when what is read after it comes late', async () => {
    await show(<Watcher />);
    await openNote();
    const open = state().activePage!;
    // The save is taken with the key kept for it, and answers with the locked page.
    const locked = { ...open, unlocked: false, content: '', blocks: [], properties: [] };
    shell.answers.set('page.write', () => locked);
    let answerLate = () => {};
    shell.answers.set('stats.summary', () => {
      shell.answers.delete('stats.summary');
      return new Promise((resolve) => {
        answerLate = () => resolve(null);
      });
    });
    await timeOver();
    const saved = state().savePageContent(NOTE, `${open.content}\nostatnie zdanie`, undefined, {
      baseContent: open.content,
    });
    await pass(0);
    expect(pageText()).not.toContain(NOTE_PHRASE);
    await unlockNote();
    await run(() => {
      answerLate();
      return saved;
    });
    expect(pageText()).toContain(NOTE_PHRASE);
    expect(state().activePageEncryption?.isUnlocked).toBe(true);
  });
});

describe('a passage for the chat', () => {
  it('that no chat took yet goes with the note', async () => {
    await show(<Watcher />);
    await openNote();
    await run(() => state().setPendingAgentPrompt(`zapytaj o ${NOTE_PHRASE}`));
    await timeOver();
    expect(state().pendingAgentPrompt).toBeNull();
  });
});

describe('over the page of a locked note', () => {
  const writes = () => shell.calls.filter(({ method }) => method === 'page.write');

  it('dictation keeps its text for the unlock', async () => {
    await show(
      <>
        <Watcher />
        <PageView />
      </>,
    );
    await openNote();
    const insert = () => {
      const detail = { text: 'podyktowane', target: 'editor', handled: false };
      window.dispatchEvent(
        new CustomEvent('brulion:dictation-insert', { detail, cancelable: true }),
      );
      return detail.handled;
    };
    await timeOver();
    let handled = insert();
    await pass(0);
    expect(handled).toBe(false);
    expect(writes()).toEqual([]);
    expect(state().toasts.at(-1)?.message).toBe(
      'Ta strona jest zablokowana. Odblokuj ją, a potem wstaw podyktowany tekst.',
    );

    await unlockNote();
    handled = insert();
    await pass(0);
    expect(handled).toBe(true);
    expect(writes()).toHaveLength(1);
    // Made from the text shown here, which the shell compares: a lock meanwhile replaces nothing.
    expect(writes()[0]!.params).toMatchObject({
      pageId: NOTE,
      content: expect.stringContaining(NOTE_PHRASE),
      baseContent: expect.stringContaining(NOTE_PHRASE),
    });
    expect(pageText()).toContain('podyktowane');
  });

  it('a dictated text that is refused is handed over', async () => {
    await show(<PageView />);
    await openNote();
    shell.answers.set('page.write', () => {
      throw new RpcCallError('locked', 'note_locked');
    });
    const detail = { text: 'podyktowane', target: 'editor' };
    window.dispatchEvent(new CustomEvent('brulion:dictation-insert', { detail, cancelable: true }));
    await pass(0);
    const toast = state().toasts.find((item) => item.secret);
    expect(toast?.message).not.toContain('podyktowane');
    expect(toast?.onAction).toBeDefined();
  });

  it.each([
    ['the chat beside it', <ChatSidePane key="pane" />],
    ['the agents view', <AgentsView key="view" />],
  ])('%s saves no drawing, and says so', async (_, view) => {
    await openNote();
    await run(() => state().setChatSidePaneOpen(true));
    const [thread] = state().agentThreads;
    const drawing = { id: 'd', title: 'Rysunek', svg: '<svg><circle r="3" /></svg>', caption: '' };
    const message: AgentMessage = {
      id: 'odpowiedź',
      role: 'assistant',
      text: 'Rysunek:',
      timestamp: '10:00',
      drawings: [drawing],
    };
    useAppStore.setState({
      agentThreads: [{ ...thread!, messages: [message] }],
      activeThreadId: thread!.id,
    });
    await show(view);
    await lockByHand();
    const save = () => run(() => fireEvent.click(screen.getByTestId('chat-drawing-save')));
    await save();
    expect(state().toasts.map((toast) => toast.id)).toEqual([
      expect.stringContaining('drawing-save-failed'),
    ]);

    await unlockNote();
    shell.calls.length = 0;
    await save();
    expect(writes().map(({ params }) => params)).toEqual([
      expect.objectContaining({
        content: expect.stringMatching(new RegExp(`${NOTE_PHRASE}[^]*<circle`)),
        baseContent: expect.stringContaining(NOTE_PHRASE),
      }),
    ]);
    // (The mock's own threads are read again after a save, so the card is not there to look at.)
    expect(state().toasts.map((toast) => toast.id)).toContainEqual(
      expect.stringContaining('drawing-saved'),
    );
  });

  it('the template picker has no page to add to', async () => {
    await show(
      <>
        <Watcher />
        <TemplatePickerModal />
      </>,
    );
    await openNote();
    await run(() => state().setTemplatePickerOpen(true));
    const add = () => screen.queryByTestId('template-insert-current-btn');
    expect(add()).toBeInTheDocument();
    await timeOver();
    expect(screen.getByTestId('template-picker-modal')).toBeInTheDocument();
    expect(add()).toBeNull();

    await unlockNote();
    await run(() => fireEvent.click(add()!));
    expect(writes()).toHaveLength(1);
    expect(writes()[0]!.params).toMatchObject({
      baseContent: expect.stringContaining(NOTE_PHRASE),
    });
  });
});
