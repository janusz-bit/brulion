import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type LockStatus,
  type RpcMethodName,
  type RpcParams,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { showsEncryptedText, useAppStore } from '@/store/appStore';
import { PageView } from '@/views/PageView';
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from './draftFlush';
import { clearLinkPreviewCache, LinkHoverPreview } from './LinkHoverPreview';
import { useEncryptedNotesLock } from './useEncryptedNotesLock';

/**
 * Encrypted notes that lock because their time is over: the window asks the shell on time and,
 * once told, saves what is typed and shows none of their text — with nothing being touched.
 */

const MINUTE = 60_000;
const NOTE = 'page-secret.mdenc';
const NOTE_SECRET = 'BRULION-VAULT-2026';
const PASSAGE_PAGE = 'page-inline-secret';
const PASSWORD = 'brulion';

/** The mock's shell with the time the real one keeps (`SecurityState::expire_secrets`). */
class TimedShell {
  readonly calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  limit: number | null = 5 * MINUTE;
  private used = 0;
  private open = false;
  private readonly base = createMockTransport({ language: 'pl' });
  private readonly listeners = new Set<(ev: ShellEvent) => void>();
  /** Holds back the answers of these methods until `release`. */
  readonly held = new Map<RpcMethodName, Array<() => void>>();

  constructor() {
    this.base.subscribe((ev) => this.emit(ev));
  }

  /** Somebody else locked every note: another window, or an agent. */
  async lock() {
    this.open = false;
    await this.base.call('encryption.lockNote', {});
  }

  emit(ev: ShellEvent) {
    for (const listener of this.listeners) listener(ev);
  }

  transport(): RpcTransport {
    return {
      kind: this.base.kind,
      call: (async (method: RpcMethodName, params: unknown) => {
        this.calls.push({ method, params });
        const answer = await this.answer(method, params);
        const queue = this.held.get(method);
        if (queue) await new Promise<void>((resolve) => queue.push(resolve));
        return answer;
      }) as RpcTransport['call'],
      subscribe: (listener) => {
        this.listeners.add(listener);
        return () => this.listeners.delete(listener);
      },
      dispose: () => this.base.dispose?.(),
    };
  }

  ticks() {
    return this.calls.filter(
      (c) => c.method === 'lock.activity' && (c.params as RpcParams<'lock.activity'>).event === 'tick',
    );
  }

  private async answer(method: RpcMethodName, params: unknown): Promise<unknown> {
    if (method === 'lock.activity') {
      const ago = (params as RpcParams<'lock.activity'>).encryptedNotesUsedMsAgo;
      if (ago !== undefined && this.open) this.used = Math.max(this.used, Date.now() - ago);
    }
    if (this.open && this.limit !== null && Date.now() - this.used >= this.limit) {
      this.open = false;
      await this.base.call('encryption.lockNote', {});
    }
    const res = await this.base.call(method === 'lock.activity' ? 'lock.status' : method, params as never);
    if (['encryption.unlockNote', 'encryption.decryptInline'].includes(method)) {
      if ((res as { ok: boolean }).ok) {
        this.open = true;
        this.used = Date.now();
      }
    }
    if (method === 'encryption.lockNote') this.open = false;
    if (method === 'lock.activity' || method === 'lock.status') {
      // No PIN: nothing but this time locks anything.
      const status = { ...(res as LockStatus), pinConfigured: false, idleTimeoutMinutes: 0 };
      return this.open && this.limit !== null
        ? { ...status, encryptedNotesCheckInMs: Math.max(0, this.used + this.limit - Date.now()) }
        : status;
    }
    return res;
  }
}

function Watcher() {
  useEncryptedNotesLock();
  return null;
}

const pass = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
const run = (step: () => Promise<unknown>) =>
  act(async () => {
    const done = step();
    await vi.advanceTimersByTimeAsync(0);
    await done;
    await vi.advanceTimersByTimeAsync(0);
  });
const text = () => JSON.stringify(useAppStore.getState().activePage);

let shell: TimedShell;

async function start() {
  shell = new TimedShell();
  await run(() => useAppStore.getState().bootstrap(new BrulionClient(shell.transport())));
}

async function openNote() {
  await run(() => useAppStore.getState().openPage(NOTE));
  await run(() => useAppStore.getState().unlockEncryptedNote(NOTE, PASSWORD));
  expect(text()).toContain(NOTE_SECRET);
}

beforeEach(async () => {
  vi.useFakeTimers({ now: new Date('2026-12-23T10:00:00') });
  window.localStorage.clear();
  clearLinkPreviewCache();
  await start();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('the time of an open encrypted note', () => {
  it('locks it when it is over, with nothing touched and no PIN', async () => {
    render(<Watcher />);
    await openNote();
    expect(useAppStore.getState().lockStatus.pinConfigured).toBe(false);
    await pass(5 * MINUTE - 1000);
    expect(text()).toContain(NOTE_SECRET);

    await pass(1000);
    expect(useAppStore.getState().activePage?.unlocked).toBe(false);
    expect(text()).not.toContain(NOTE_SECRET);
    expect(showsEncryptedText(useAppStore.getState())).toBe(false);
  });

  it('counts typing and moving as a use', async () => {
    render(<Watcher />);
    await openNote();
    for (const use of [
      () => fireEvent.keyDown(document.body, { key: 'a' }),
      () => fireEvent.wheel(document.body),
      () => fireEvent.pointerDown(document.body),
    ]) {
      await pass(4 * MINUTE);
      use();
    }
    await pass(5 * MINUTE - 1000);
    expect(text()).toContain(NOTE_SECRET);
    await pass(1000);
    expect(text()).not.toContain(NOTE_SECRET);
  });

  it('is asked for at once when the window comes back to the front', async () => {
    render(<Watcher />);
    await openNote();
    // Asleep: no timer ran, the clock went on.
    vi.setSystemTime(Date.now() + 60 * MINUTE);
    expect(text()).toContain(NOTE_SECRET);
    await act(async () => {
      fireEvent.focus(window);
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(text()).not.toContain(NOTE_SECRET);
  });

  it('is not longer when the clock is set back', async () => {
    render(<Watcher />);
    await openNote();
    fireEvent.keyDown(document.body, { key: 'a' });
    vi.setSystemTime(Date.now() - 60 * MINUTE);
    await pass(MINUTE);
    const { params } = shell.ticks().at(-1)!;
    expect(params).toEqual({ event: 'tick', encryptedNotesUsedMsAgo: MINUTE });
  });

  it('is asked for only while a note is open', async () => {
    render(<Watcher />);
    await pass(10 * MINUTE);
    expect(shell.ticks()).toHaveLength(0);

    await openNote();
    await pass(10 * MINUTE);
    const asked = shell.ticks().length;
    expect(asked).toBeGreaterThan(9);
    await pass(10 * MINUTE);
    expect(shell.ticks()).toHaveLength(asked);
  });

  it('is not asked for again and again when notes stay open until the notebook is locked', async () => {
    shell.limit = null;
    render(<Watcher />);
    await openNote();
    await pass(60 * MINUTE);
    expect(shell.ticks()).toHaveLength(1);
    expect(text()).toContain(NOTE_SECRET);
  });

  it('is kept by the split pane too, which drops the passages it shows', async () => {
    render(<Watcher />);
    await run(() => useAppStore.getState().openInSplitPane(PASSAGE_PAGE));
    const page = useAppStore.getState().splitPage!;
    render(<PageView pageOverride={page} isSplitPane />);
    await pass(100);
    fireEvent.change(screen.getByTestId('inline-span-password-0'), { target: { value: PASSWORD } });
    await act(async () => {
      fireEvent.click(screen.getByTestId('inline-span-reveal-0'));
      await vi.advanceTimersByTimeAsync(100);
    });
    const shown = screen.getByTestId('inline-span-revealed-0').textContent;
    expect(shown).toBeTruthy();
    // The main page shows nothing encrypted.
    expect(showsEncryptedText(useAppStore.getState())).toBe(false);

    await pass(5 * MINUTE);
    expect(screen.queryByTestId('inline-span-revealed-0')).toBeNull();
    expect(screen.getByTestId('inline-span-password-0')).toBeInTheDocument();
  });
});

it('a note open in the split pane alone is unlocked there, and locks there', async () => {
  render(<Watcher />);
  await run(() => useAppStore.getState().openInSplitPane(NOTE));
  const split = () => JSON.stringify(useAppStore.getState().splitPage);
  expect(split()).not.toContain(NOTE_SECRET);
  await run(() => useAppStore.getState().unlockEncryptedNote(NOTE, PASSWORD));
  expect(split()).toContain(NOTE_SECRET);
  await pass(5 * MINUTE);
  expect(split()).not.toContain(NOTE_SECRET);
});

describe('a lock of encrypted notes', () => {
  it('waits for what is typed, and takes a quote and the open preview with it', async () => {
    render(
      <>
        <Watcher />
        <LinkHoverPreview target={NOTE} label="Sejf" />
      </>,
    );
    await openNote();
    useAppStore.setState({ pendingCommentQuote: NOTE_SECRET });
    fireEvent.mouseEnter(screen.getByText('Sejf').parentElement!);
    await pass(400);
    expect(screen.getByTestId('link-hover-preview')).toHaveTextContent(NOTE_SECRET);

    const order: string[] = [];
    const onFlush = (event: Event) => {
      const { promises } = (event as CustomEvent<FlushActiveEditDetail>).detail;
      promises.push(
        new Promise<void>((resolve) => {
          setTimeout(() => {
            order.push(text().includes(NOTE_SECRET) ? 'saved while shown' : 'saved too late');
            resolve();
          }, 50);
        }),
      );
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    try {
      await act(async () => {
        void shell.lock();
        await vi.advanceTimersByTimeAsync(100);
      });
    } finally {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlush);
    }
    expect(order).toEqual(['saved while shown']);
    expect(useAppStore.getState().pendingCommentQuote).toBeNull();
    expect(screen.queryByTestId('link-hover-preview')).toBeNull();
  });

  it('of one note, told by another window, leaves the others open', async () => {
    await openNote();
    await act(async () => {
      shell.emit({ type: 'encryption.locked', pageId: 'inny.mdenc' });
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(text()).toContain(NOTE_SECRET);
  });

  it('is not undone by a save that is answered after it', async () => {
    await openNote();
    const block = useAppStore.getState().activePage!.blocks.find((b) => b.text.includes(NOTE_SECRET))!;
    shell.held.set('editor.command', []);
    let saved: Promise<unknown> = Promise.resolve();
    await act(async () => {
      saved = useAppStore.getState().runEditorCommand(NOTE, {
        type: 'updateBlock',
        blockId: block.id,
        text: `${block.text} i więcej`,
      });
      await vi.advanceTimersByTimeAsync(0);
    });
    await run(() => useAppStore.getState().lockEncryptedNote());
    expect(text()).not.toContain(NOTE_SECRET);
    await act(async () => {
      for (const release of shell.held.get('editor.command')!) release();
      shell.held.delete('editor.command');
      await saved;
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(text()).not.toContain(NOTE_SECRET);
  });

  it('is not undone by a page that was read before it and comes after it', async () => {
    render(<Watcher />);
    await openNote();
    const read = useAppStore.getState().activePage!;
    await run(() => useAppStore.getState().lockEncryptedNote());
    act(() => useAppStore.setState({ activePage: read }));
    expect(text()).toContain(NOTE_SECRET);
    await pass(100);
    expect(text()).not.toContain(NOTE_SECRET);
  });
});
