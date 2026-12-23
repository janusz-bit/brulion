import { act, render } from '@testing-library/react';
import { expect, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type LockStatus,
  type RpcMethodName,
  type RpcParams,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useEncryptedNotesLock } from '@/shell/useEncryptedNotesLock';
import { useAppStore } from '@/store/appStore';

/** The mock's shell with the time the real one keeps of its open encrypted notes. */

export const MINUTE = 60_000;
/** How long the shell keeps the keys for the last saves of notes whose time is over. */
export const LAST_SAVES_MS = 10_000;
/** The mock's encrypted note, a line of its text, and the password of every secret in it. */
export const NOTE = 'page-secret.mdenc';
export const NOTE_PHRASE = 'BRULION-VAULT-2026';
export const PASSAGE_PAGE = 'page-inline-secret';
export const PLAIN_PAGE = 'page-tauri';
export const PASSWORD = 'brulion';

/** `SecurityState::expire_secrets` in short: every request finds the time over, and says so. */
export class TimedShell {
  readonly calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  limit: number | null = 5 * MINUTE;
  hasPin = false;
  private used = 0;
  private open = false;
  private timeOver = false;
  private keysGoneAt = 0;
  private readonly base = createMockTransport({ language: 'pl' });
  private readonly listeners = new Set<(ev: ShellEvent) => void>();
  /** Holds back the answers of these methods until `release`. */
  private readonly held = new Map<RpcMethodName, Array<() => void>>();
  /** What these methods answer instead of the mock. */
  readonly answers = new Map<RpcMethodName, (params: unknown) => unknown>();

  constructor() {
    this.base.subscribe((ev) =>
      this.emit(ev.type === 'encryption.locked' && this.timeOver ? { ...ev, timeOver: true } : ev),
    );
  }

  /** Every note locks by hand, in another window or by an agent. */
  async lock() {
    this.open = false;
    await this.base.call('encryption.lockNote', {});
  }

  emit(ev: ShellEvent) {
    for (const listener of this.listeners) listener(ev);
  }

  hold(method: RpcMethodName) {
    this.held.set(method, []);
  }

  release(method: RpcMethodName) {
    const waiting = this.held.get(method) ?? [];
    this.held.delete(method);
    for (const answer of waiting) answer();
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

  /** The questions about the notes' time, by what they told of a use. */
  asked(): Array<number | undefined> {
    return this.calls.flatMap(({ method, params }) => {
      const { event, encryptedNotesUsedMsAgo } = (params ?? {}) as RpcParams<'lock.activity'>;
      return method === 'lock.activity' && event === 'encryptedNotes'
        ? [encryptedNotesUsedMsAgo]
        : [];
    });
  }

  private async expire() {
    if (!this.open || this.limit === null || Date.now() - this.used < this.limit) return;
    this.open = false;
    this.timeOver = true;
    this.keysGoneAt = Date.now() + LAST_SAVES_MS;
    await this.base.call('encryption.lockNote', {});
    this.timeOver = false;
  }

  private async answer(method: RpcMethodName, params: unknown): Promise<unknown> {
    const asksTime = method === 'lock.activity';
    if (asksTime) {
      const ago = (params as RpcParams<'lock.activity'>).encryptedNotesUsedMsAgo;
      const late = this.limit !== null && Date.now() - this.used >= this.limit;
      if (ago !== undefined && this.open && (!late || ago < Date.now() - this.used)) {
        this.used = Math.max(this.used, Date.now() - ago);
      }
    }
    await this.expire();
    const own = this.answers.get(method);
    if (own) return own(params);
    const res = await this.base.call(asksTime ? 'lock.status' : method, params as never);
    if (['encryption.unlockNote', 'encryption.decryptInline'].includes(method)) {
      if ((res as { ok: boolean }).ok) {
        this.open = true;
        this.used = Date.now();
      }
    }
    if (method === 'encryption.lockNote' || method === 'lock.lock') this.open = false;
    if (asksTime || method === 'lock.status') {
      // No PIN, unless a test sets one: nothing but this time locks anything.
      const status = this.hasPin
        ? (res as LockStatus)
        : { ...(res as LockStatus), pinConfigured: false, idleTimeoutMinutes: 0 };
      const due = this.open ? this.limit !== null && this.used + this.limit : this.keysGoneAt;
      return due !== false && (this.open || due > Date.now())
        ? { ...status, encryptedNotesCheckInMs: Math.max(0, due - Date.now()) }
        : status;
    }
    return res;
  }
}

/** The part of a window that keeps the notes' time. */
export function Watcher() {
  useEncryptedNotesLock();
  return null;
}

export const state = () => useAppStore.getState();
/** What the store holds of the open page. */
export const pageText = () => JSON.stringify(state().activePage);

/** Lets `ms` go by, and what was asked for at the end of it be answered. */
export const pass = (ms: number) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
    await vi.advanceTimersByTimeAsync(0);
  });

/** Does `step` and lets its answers come, with the clock standing still. */
export const run = (step: () => unknown) =>
  act(async () => {
    const done = step();
    await vi.advanceTimersByTimeAsync(0);
    await done;
    await vi.advanceTimersByTimeAsync(0);
  });

export async function startTimedShell(): Promise<TimedShell> {
  const shell = new TimedShell();
  await run(() => state().bootstrap(new BrulionClient(shell.transport())));
  return shell;
}

export async function unlockNote() {
  await run(() => state().unlockEncryptedNote(NOTE, PASSWORD));
  expect(pageText()).toContain(NOTE_PHRASE);
}

export async function openNote() {
  await run(() => state().openPage(NOTE));
  await unlockNote();
}

/** Draws `ui`, and lets what it asks for come. */
export async function show(ui: React.ReactElement) {
  const view = render(ui);
  await pass(0);
  return view;
}
