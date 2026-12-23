import { cleanup, fireEvent, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WritingDialog } from '@/shell/WritingDialog';
import { ToastStack } from '@/components';
import { RpcCallError, type PageDetail } from '@/rpc';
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
import { CanvasView } from '@/views/CanvasView';
import { GraphView } from '@/views/GraphView';
import { PageView } from '@/views/PageView';
import { AppShell } from './AppShell';
import { CommentsPanel } from './CommentsPanel';
import { FLUSH_ACTIVE_EDIT_EVENT } from './draftFlush';
import { clearLinkPreviewCache, LinkHoverPreview } from './LinkHoverPreview';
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

  it('goes from the text field to the shell at once', async () => {
    await openSource();
    expect(writes()).toEqual([]);
    // The shell still takes it: the note's time was over a moment ago.
    shell.answers.set('page.write', () => ({ ok: true }));
    shell.hold('page.write');
    await run(() => shell.lock());
    expect(writes()).toEqual([expect.stringContaining('dopisane: żółw')]);
    // Its text stays until the answer: a refusal would leave nothing to save again.
    expect(pageText()).toContain(NOTE_PHRASE);
    await run(() => shell.release('page.write'));
    expect(pageText()).not.toContain(NOTE_PHRASE);
  });

  it('is saved from the text field after the unlock when the lock came first', async () => {
    await openSource();
    shell.answers.set('page.write', () => {
      throw new RpcCallError('locked', 'note_locked');
    });
    await run(() => shell.lock());
    await pass(5000);
    // Refused once, and not tried again while it is locked.
    expect(writes()).toHaveLength(1);
    expect(onScreen()).not.toContain(NOTE_PHRASE);

    shell.answers.delete('page.write');
    await pass(MINUTE);
    expect(writes()).toHaveLength(1);
    await unlockNote();
    await pass(5000);
    expect(writes().slice(1)).toEqual([expect.stringContaining('dopisane: żółw')]);
    expect(source().value).toContain('dopisane: żółw');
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
});
