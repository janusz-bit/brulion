/**
 * Which tab of a browser saves the notebook (the browser build only; loaded on the WASM path).
 *
 * The whole notebook is one stored snapshot and every tab holds its own copy in memory, so only
 * one tab — the writer — may save. The writer holds a Web Lock (`navigator.locks`) for as long as
 * it lives; a tab that finds the lock taken stays paused until the writer is closed (the lock then
 * comes to it by itself) or until the user takes over there. Tabs talk over a `BroadcastChannel`
 * (`storage` events of `localStorage` where there is none): a tab that takes over asks the writer
 * first, the writer saves what is pending and answers, and only then is the lock taken from it.
 *
 * Where Web Locks are missing (an insecure origin, an old browser) the same messages alone decide:
 * a new tab asks who the writer is and pauses when one answers.
 *
 * None of this is what keeps the stored notebook safe — the storage's compare-and-swap on the
 * snapshot's revision is (`wasmPersistence.ts`). This only makes the refusal rare and tells the
 * user which tab to use.
 */

import {
  DEFAULT_SNAPSHOT_KEY,
  type SnapshotTabCoordinator,
  type SnapshotTabHandlers,
} from './wasmPersistence';

export type TabMessage =
  /** `from` wants to become the writer. */
  | { type: 'takeover'; from: string }
  /** `from` has saved and stopped saving, for `to`. */
  | { type: 'released'; from: string; to: string }
  /** `from` has just started (no Web Locks): is there a writer? */
  | { type: 'hello'; from: string }
  /** `from` is the writer, since `since` (no Web Locks). */
  | { type: 'owner'; from: string; since: number };

/** Messages between the tabs of one browser; a tab never receives its own. */
export interface TabChannel {
  post(message: TabMessage): void;
  subscribe(listener: (message: TabMessage) => void): () => void;
  close(): void;
}

function isTabMessage(value: unknown): value is TabMessage {
  if (value === null || typeof value !== 'object') return false;
  const message = value as { type?: unknown; from?: unknown };
  return (
    typeof message.from === 'string' &&
    (message.type === 'takeover' ||
      message.type === 'released' ||
      message.type === 'hello' ||
      message.type === 'owner')
  );
}

/**
 * A `BroadcastChannel` named `name`; without one, `storage` events of the `localStorage` key
 * `name` (they reach every other tab of the origin); without either, a channel nobody hears.
 */
export function createTabChannel(name: string): TabChannel {
  const listeners = new Set<(message: TabMessage) => void>();
  const deliver = (value: unknown) => {
    if (!isTabMessage(value)) return;
    for (const listener of Array.from(listeners)) {
      listener(value);
    }
  };
  const subscribe = (listener: (message: TabMessage) => void) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  };

  if (typeof BroadcastChannel === 'function') {
    try {
      const channel = new BroadcastChannel(name);
      channel.onmessage = (event: MessageEvent) => deliver(event.data);
      // Node's BroadcastChannel (tests) would keep the process alive.
      (channel as unknown as { unref?: () => void }).unref?.();
      return {
        post(message) {
          try {
            channel.postMessage(message);
          } catch {
            // Closed: nobody to tell.
          }
        },
        subscribe,
        close() {
          listeners.clear();
          channel.close();
        },
      };
    } catch {
      // Fall through to storage events.
    }
  }

  if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
    const onStorage = (event: StorageEvent) => {
      if (event.key !== name || !event.newValue) return;
      try {
        deliver((JSON.parse(event.newValue) as { message?: unknown }).message);
      } catch {
        // Not one of ours.
      }
    };
    window.addEventListener('storage', onStorage);
    let sent = 0;
    return {
      post(message) {
        try {
          // The counter makes two equal messages in a row two changes of the key.
          sent += 1;
          window.localStorage.setItem(
            name,
            JSON.stringify({ message, n: `${Date.now()}:${sent}` }),
          );
        } catch {
          // No storage: the tabs cannot talk, the storage's revision check still holds.
        }
      },
      subscribe,
      close() {
        listeners.clear();
        window.removeEventListener('storage', onStorage);
      },
    };
  }

  return { post() {}, subscribe, close() {} };
}

export interface SnapshotTabCoordinatorOptions {
  /** Names the lock (`<name>:writer`) and the channel (`<name>:tabs`). Default: the snapshot's key. */
  name?: string;
  /** `null`: no Web Locks. Default: `navigator.locks`. */
  locks?: LockManager | null;
  channel?: TabChannel;
  /**
   * How long a starting tab waits for a taken lock before it pauses: a reload asks for the lock
   * while the page it replaces may still be letting go of it. Default: 250 ms.
   */
  graceMs?: number;
  /** How long a takeover waits for the writer to save and answer. Default: 3000 ms. */
  handoffMs?: number;
  tabId?: string;
}

function resolveLocks(): LockManager | null {
  try {
    if (typeof navigator !== 'undefined' && navigator.locks) {
      return navigator.locks;
    }
  } catch {
    // Not available in this context.
  }
  return null;
}

function randomTabId(): string {
  try {
    if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
      return crypto.randomUUID();
    }
  } catch {
    // Fall through.
  }
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
}

export function createSnapshotTabCoordinator(
  options?: SnapshotTabCoordinatorOptions,
): SnapshotTabCoordinator {
  const name = options?.name ?? DEFAULT_SNAPSHOT_KEY;
  const lockName = `${name}:writer`;
  /** `null` without Web Locks, and from the moment the browser refuses a request for one. */
  let locks = options?.locks === undefined ? resolveLocks() : options.locks;
  const channel = options?.channel ?? createTabChannel(`${name}:tabs`);
  const graceMs = options?.graceMs ?? 250;
  const handoffMs = options?.handoffMs ?? 3000;
  const tabId = options?.tabId ?? randomTabId();

  let handlers: SnapshotTabHandlers | null = null;
  let disposed = false;
  /** This tab is the one that saves. */
  let writer = false;
  /** When this tab became the writer (compared between tabs without Web Locks). */
  let writerSince = 0;
  /** Lets go of the Web Lock this tab holds. */
  let releaseHeld: (() => void) | null = null;
  /** Cancels this tab's place in the lock's queue. */
  let waiting: AbortController | null = null;

  const becomeWriter = () => {
    writer = true;
    writerSince = Date.now();
  };

  /** Asks for the lock; resolves with whether this tab holds it now. */
  const requestLock = (lockOptions: LockOptions): Promise<boolean> =>
    new Promise<boolean>((settle) => {
      if (!locks) {
        settle(false);
        return;
      }
      let release: (() => void) | null = null;
      let asked: Promise<unknown>;
      try {
        asked = locks.request(lockName, lockOptions, (lock) => {
          if (!lock || disposed) {
            settle(false);
            return undefined;
          }
          return new Promise<void>((resolve) => {
            release = resolve;
            releaseHeld = resolve;
            settle(true);
          });
        });
      } catch (err) {
        asked = Promise.reject(err);
      }
      asked.catch((err: unknown) => {
        if (release === null) {
          // Never granted: the wait was cancelled (`AbortError`), or the browser refuses locks
          // here (`SecurityError` with site data blocked) and the messages alone must decide.
          if ((err as { name?: unknown } | null)?.name !== 'AbortError') {
            locks = null;
          }
          settle(false);
          return;
        }
        // Granted, then taken by another tab (`steal`).
        if (releaseHeld === release) {
          releaseHeld = null;
          const wasWriter = writer;
          writer = false;
          if (!disposed) {
            if (wasWriter) handlers?.onLost();
            resumeWhenGranted(waitForLock());
          }
        }
      });
    });

  /** Queues for the lock: it comes when the tab that holds it is closed. */
  const waitForLock = (): Promise<boolean> => {
    waiting?.abort();
    const controller = new AbortController();
    waiting = controller;
    return requestLock({ signal: controller.signal }).then((granted) => {
      if (waiting === controller) waiting = null;
      return granted;
    });
  };

  /** The lock that comes later makes this tab the writer again, with the stored notebook. */
  const resumeWhenGranted = (granted: Promise<boolean>): void => {
    void granted.then((late) => {
      if (!late || disposed) return;
      becomeWriter();
      void handlers?.onGranted();
    });
  };

  const waitForMessage = (
    matches: (message: TabMessage) => boolean,
    timeoutMs: number,
  ): Promise<boolean> =>
    new Promise<boolean>((resolve) => {
      const finish = (answered: boolean) => {
        clearTimeout(timer);
        unsubscribe();
        resolve(answered);
      };
      const unsubscribe = channel.subscribe((message) => {
        if (matches(message)) finish(true);
      });
      const timer = setTimeout(() => finish(false), timeoutMs);
    });

  const unsubscribeChannel = channel.subscribe((message) => {
    if (disposed || message.from === tabId) return;
    switch (message.type) {
      case 'takeover': {
        if (writer) {
          writer = false;
          const answer = () => channel.post({ type: 'released', from: tabId, to: message.from });
          // The Web Lock stays held until the other tab takes it, so no third tab gets it between.
          void (handlers?.onReleaseRequested() ?? Promise.resolve()).then(answer, answer);
        } else if (releaseHeld) {
          // Paused already, for a tab that never came for the lock.
          channel.post({ type: 'released', from: tabId, to: message.from });
        }
        break;
      }
      case 'hello': {
        if (!locks && writer) {
          channel.post({ type: 'owner', from: tabId, since: writerSince });
        }
        break;
      }
      case 'owner': {
        if (locks || !writer) break;
        const theirsIsOlder =
          message.since < writerSince || (message.since === writerSince && message.from < tabId);
        if (theirsIsOlder) {
          writer = false;
          handlers?.onLost();
        } else {
          channel.post({ type: 'owner', from: tabId, since: writerSince });
        }
        break;
      }
      case 'released':
        break;
    }
  });

  return {
    async start(startHandlers) {
      handlers = startHandlers;
      if (!locks) {
        becomeWriter();
        channel.post({ type: 'hello', from: tabId });
        return true;
      }
      if (await requestLock({ ifAvailable: true })) {
        becomeWriter();
        return true;
      }
      if (!locks) {
        // The browser refused the lock itself.
        becomeWriter();
        channel.post({ type: 'hello', from: tabId });
        return true;
      }
      const granted = waitForLock();
      let graceTimer: ReturnType<typeof setTimeout> | undefined;
      const grace = new Promise<false>((resolve) => {
        graceTimer = setTimeout(() => resolve(false), graceMs);
      });
      const inTime = await Promise.race([granted, grace]);
      clearTimeout(graceTimer);
      if (inTime) {
        becomeWriter();
        return true;
      }
      resumeWhenGranted(granted);
      return false;
    },

    async takeOver() {
      if (disposed || writer) return;
      if (releaseHeld) {
        // This tab still holds the lock: it gave way to a tab that never took it.
        becomeWriter();
        return;
      }
      waiting?.abort();
      waiting = null;
      const answered = waitForMessage(
        (message) => message.type === 'released' && message.to === tabId,
        locks ? handoffMs : Math.min(handoffMs, 1000),
      );
      channel.post({ type: 'takeover', from: tabId });
      await answered;
      if (disposed) return;
      if (locks && !(await requestLock({ steal: true }))) {
        throw new Error('The lock of the tab that saves could not be taken');
      }
      becomeWriter();
    },

    dispose() {
      if (disposed) return;
      disposed = true;
      writer = false;
      waiting?.abort();
      waiting = null;
      releaseHeld?.();
      releaseHeld = null;
      unsubscribeChannel();
      channel.close();
    },
  };
}
