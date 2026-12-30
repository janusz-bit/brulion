import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isTauriRuntime } from '../transports/tauri';
import { diagLogEvent } from './desktop';
import { invokeTyped } from './internal';
import { safeUnlisten } from './runtime';

export const QUIT_REQUESTED_EVENT = 'brulion://quit-requested';

/** A window was told to stay, and tells all of them: the quit they were asked about is off. */
export const QUIT_CALLED_OFF_EVENT = 'brulion://quit-called-off';

export const NOTEBOOK_LEAVING_EVENT = 'brulion://notebook-leaving';

const QUIT_LIVENESS_CHANNEL = 'brulion:quit-liveness';

/** How often a window waiting after "Discard" checks that another asking window is still alive. */
const QUIT_LIVENESS_INTERVAL_MS = 2_000;

/** How long a liveness ping waits for an asking window to answer before taking the quit for off. */
const QUIT_LIVENESS_TIMEOUT_MS = 350;

let quitLivenessSeq = 0;

function nextQuitPeerId(): string {
  quitLivenessSeq += 1;
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}-${quitLivenessSeq}`;
}

type QuitLivenessMessage =
  | { type: 'asking'; from: string }
  | { type: 'discarded'; from: string }
  | { type: 'done'; from: string }
  | { type: 'started'; from: string }
  | { type: 'ping'; from: string; id: number }
  | { type: 'pong'; from: string; to: string; id: number };

function isQuitLivenessMessage(value: unknown): value is QuitLivenessMessage {
  if (value === null || typeof value !== 'object') return false;
  const msg = value as { type?: unknown; from?: unknown; to?: unknown; id?: unknown };
  if (typeof msg.from !== 'string' || msg.from.length === 0) return false;
  switch (msg.type) {
    case 'asking':
    case 'discarded':
    case 'done':
    case 'started':
      return true;
    case 'ping':
      return typeof msg.id === 'number' && Number.isFinite(msg.id);
    case 'pong':
      return (
        typeof msg.to === 'string' &&
        msg.to.length > 0 &&
        typeof msg.id === 'number' &&
        Number.isFinite(msg.id)
      );
    default:
      return false;
  }
}

interface QuitLivenessChannel {
  post(message: QuitLivenessMessage): void;
  close(): void;
}

function logQuitLivenessFailure(context: string, err: unknown): void {
  const reason = err instanceof Error ? err.message : String(err);
  void diagLogEvent('app', 'warning', `quit liveness (${context}): ${reason}`);
}

/**
 * Cross-window channel for quit-question liveness: `BroadcastChannel` where available, falling back
 * to `localStorage` `storage` events (which reach every other window of the same origin), or a
 * no-op channel when neither is available.
 */
function openQuitLivenessChannel(
  selfId: string,
  onMessage: (message: QuitLivenessMessage) => void,
): QuitLivenessChannel {
  const deliver = (value: unknown) => {
    if (!isQuitLivenessMessage(value) || value.from === selfId) return;
    onMessage(value);
  };

  if (typeof BroadcastChannel === 'function') {
    try {
      const channel = new BroadcastChannel(QUIT_LIVENESS_CHANNEL);
      channel.onmessage = (event: MessageEvent) => deliver(event.data);
      // Node's BroadcastChannel (tests) would otherwise keep the process alive.
      (channel as unknown as { unref?: () => void }).unref?.();
      let closed = false;
      return {
        post(message) {
          if (closed) return;
          try {
            channel.postMessage(message);
          } catch (err) {
            logQuitLivenessFailure('broadcast post', err);
          }
        },
        close() {
          if (closed) return;
          closed = true;
          channel.onmessage = null;
          try {
            channel.close();
          } catch (err) {
            logQuitLivenessFailure('broadcast close', err);
          }
        },
      };
    } catch (err) {
      logQuitLivenessFailure('broadcast open', err);
    }
  }

  if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
    const onStorage = (event: StorageEvent) => {
      if (event.key !== QUIT_LIVENESS_CHANNEL || !event.newValue) return;
      try {
        deliver((JSON.parse(event.newValue) as { message?: unknown }).message);
      } catch (err) {
        logQuitLivenessFailure('storage parse', err);
      }
    };
    window.addEventListener('storage', onStorage);
    let sent = 0;
    return {
      post(message) {
        try {
          sent += 1;
          window.localStorage.setItem(
            QUIT_LIVENESS_CHANNEL,
            JSON.stringify({ message, n: `${selfId}:${sent}` }),
          );
        } catch (err) {
          logQuitLivenessFailure('storage write', err);
        }
      },
      close() {
        window.removeEventListener('storage', onStorage);
      },
    };
  }

  return { post() {}, close() {} };
}

const quitCalledOffListeners = new Set<(isAsking: boolean) => void>();

/**
 * Notified whenever a quit is called off in this window — from `QUIT_CALLED_OFF_EVENT`, the
 * dead-peer liveness watchdog, or a failed `quit_request` invoke — without registering a duplicate
 * Tauri event listener.
 */
export function subscribeQuitCalledOff(listener: (isAsking: boolean) => void): () => void {
  quitCalledOffListeners.add(listener);
  return () => {
    quitCalledOffListeners.delete(listener);
  };
}

function notifyQuitCalledOff(isAsking: boolean): void {
  for (const listener of quitCalledOffListeners) {
    try {
      listener(isAsking);
    } catch (err) {
      logQuitLivenessFailure('quit-called-off listener', err);
    }
  }
}

/**
 * Subscribes to desktop `brulion://quit-requested`, flushes via `onFlush`, and always answers:
 * `quit_app` when `mayQuit` says `true` at once, also when the flush failed. Else the user is being
 * asked, which takes longer than the shell waits: `quit_hold` keeps the app, and `quit_request`
 * quits once they answer `true`.
 *
 * With that the shell asks every window once more, and the quit goes on until one of them is told to
 * stay: that window says so to all (`QUIT_CALLED_OFF_EVENT`), and `onCalledOff` hears whether this
 * one still asks about it. What was answered for that quit counts for no other — including when the
 * process that draws another asking window dies or unloads without answering.
 */
export function subscribeQuitRequested(
  onFlush: () => Promise<void> | void,
  mayQuit: () => true | Promise<boolean> = () => true,
  onCalledOff: (isAsking: boolean) => void = () => {},
): () => void {
  if (!isTauriRuntime()) {
    return () => {};
  }

  const selfId = nextQuitPeerId();
  let disposed = false;
  const stops: UnlistenFn[] = [];
  const hear = (event: string, onHeard: () => void) => {
    listen<void>(event, () => {
      if (!disposed) onHeard();
    })
      .then((stop) => {
        if (disposed) safeUnlisten(stop);
        else stops.push(stop);
      })
      .catch(() => {
        // Ignore event plugin setup errors when unavailable.
      });
  };
  let quitting = false;
  // The question on the screen, and the shell's word that the app waits for it.
  let question: { held: Promise<unknown> } | null = null;
  // This window answered "Discard" and invoked `quit_request`; waiting for the quit to end or call off.
  let waitingAfterDiscard = false;
  // True between invoking `quit_request` and receiving our own `QUIT_REQUESTED_EVENT` round-trip.
  let ownQuitRequestPending = false;
  // Peer windows known to be asking about the current quit.
  const knownAskers = new Set<string>();
  let pingSeq = 0;
  let watchdogTimer: ReturnType<typeof setTimeout> | null = null;
  let activeProbe: {
    id: number;
    timer: ReturnType<typeof setTimeout>;
    resolve: (alive: boolean) => void;
    promise: Promise<boolean>;
  } | null = null;

  const hold = () => Promise.allSettled([invokeTyped('quit_hold')]);

  const stopLiveness = () => {
    if (watchdogTimer !== null) {
      clearTimeout(watchdogTimer);
      watchdogTimer = null;
    }
    if (activeProbe !== null) {
      const probe = activeProbe;
      activeProbe = null;
      clearTimeout(probe.timer);
      probe.resolve(false);
    }
  };

  const resolveProbe = (alive: boolean) => {
    if (activeProbe === null) return;
    const probe = activeProbe;
    activeProbe = null;
    clearTimeout(probe.timer);
    probe.resolve(alive);
  };

  const callOffLocal = () => {
    if (disposed || !waitingAfterDiscard) return;
    waitingAfterDiscard = false;
    ownQuitRequestPending = false;
    knownAskers.clear();
    stopLiveness();
    notifyQuitCalledOff(false);
    onCalledOff(false);
  };

  const emitCalledOffSafely = () => {
    try {
      void Promise.resolve(emit(QUIT_CALLED_OFF_EVENT)).catch((err: unknown) => {
        logQuitLivenessFailure('emit quit-called-off', err);
      });
    } catch (err) {
      logQuitLivenessFailure('emit quit-called-off', err);
    }
  };

  const probeAskers = (): Promise<boolean> => {
    if (disposed || !waitingAfterDiscard || knownAskers.size === 0) {
      return Promise.resolve(true);
    }
    if (activeProbe !== null) {
      return activeProbe.promise;
    }
    pingSeq += 1;
    const id = pingSeq;
    let resolveFn!: (alive: boolean) => void;
    const promise = new Promise<boolean>((resolve) => {
      resolveFn = resolve;
    });
    const timer = setTimeout(() => {
      if (activeProbe?.id !== id) return;
      activeProbe = null;
      resolveFn(false);
    }, QUIT_LIVENESS_TIMEOUT_MS);
    activeProbe = { id, timer, resolve: resolveFn, promise };
    channel.post({ type: 'ping', from: selfId, id });
    return promise;
  };

  const checkAskersAndReschedule = () => {
    void probeAskers().then((alive) => {
      if (disposed || !waitingAfterDiscard) return;
      if (!alive) {
        callOffLocal();
        return;
      }
      scheduleWatchdog();
    });
  };

  const scheduleWatchdog = () => {
    if (disposed || !waitingAfterDiscard || knownAskers.size === 0 || watchdogTimer !== null) {
      return;
    }
    watchdogTimer = setTimeout(() => {
      watchdogTimer = null;
      if (disposed || !waitingAfterDiscard || knownAskers.size === 0) return;
      checkAskersAndReschedule();
    }, QUIT_LIVENESS_INTERVAL_MS);
  };

  const channel = openQuitLivenessChannel(selfId, (msg) => {
    if (disposed) return;
    switch (msg.type) {
      case 'asking': {
        knownAskers.add(msg.from);
        if (waitingAfterDiscard) {
          scheduleWatchdog();
        }
        break;
      }
      case 'discarded': {
        knownAskers.delete(msg.from);
        if (knownAskers.size === 0) {
          if (watchdogTimer !== null) {
            clearTimeout(watchdogTimer);
            watchdogTimer = null;
          }
          resolveProbe(true);
        }
        break;
      }
      case 'done': {
        knownAskers.delete(msg.from);
        if (waitingAfterDiscard && knownAskers.size === 0 && !ownQuitRequestPending) {
          callOffLocal();
        }
        break;
      }
      case 'started': {
        // Another window just (re)loaded — e.g. after its WebView process died and recovered.
        if (waitingAfterDiscard && knownAskers.size > 0 && !ownQuitRequestPending) {
          if (watchdogTimer !== null) {
            clearTimeout(watchdogTimer);
            watchdogTimer = null;
          }
          checkAskersAndReschedule();
        }
        break;
      }
      case 'ping': {
        if (question !== null || ownQuitRequestPending || (quitting && !waitingAfterDiscard)) {
          channel.post({ type: 'pong', from: selfId, to: msg.from, id: msg.id });
        }
        break;
      }
      case 'pong': {
        if (msg.to === selfId && activeProbe?.id === msg.id) {
          resolveProbe(true);
        }
        break;
      }
    }
  });
  channel.post({ type: 'started', from: selfId });

  const releaseIfAsking = () => {
    if (question === null) return;
    question = null;
    knownAskers.clear();
    channel.post({ type: 'done', from: selfId });
    emitCalledOffSafely();
  };

  const onPageHide = () => {
    if (!disposed) {
      releaseIfAsking();
    }
  };
  if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
    window.addEventListener('pagehide', onPageHide);
  }

  const ask = async (answer: Promise<boolean>) => {
    const mine = { held: hold() };
    question = mine;
    channel.post({ type: 'asking', from: selfId });
    const leave = await answer;
    // (Another window was told to stay, and this question went with that.)
    if (question !== mine || disposed) return;
    question = null;
    if (!leave) {
      knownAskers.clear();
      channel.post({ type: 'done', from: selfId });
      await emit(QUIT_CALLED_OFF_EVENT);
      return;
    }
    waitingAfterDiscard = true;
    ownQuitRequestPending = true;
    try {
      // (The shell takes its calls in no fixed order: held after it, the quit would be off.)
      await mine.held;
      if (disposed || !waitingAfterDiscard) return;
      channel.post({ type: 'discarded', from: selfId });
      await invokeTyped('quit_request');
      if (!disposed && waitingAfterDiscard && knownAskers.size > 0) {
        scheduleWatchdog();
      }
    } catch (err) {
      waitingAfterDiscard = false;
      ownQuitRequestPending = false;
      knownAskers.clear();
      stopLiveness();
      notifyQuitCalledOff(false);
      onCalledOff(false);
      throw err;
    }
  };

  hear(QUIT_REQUESTED_EVENT, () => {
    if (quitting) return;
    if (question) {
      // The same quit, asked for once more by another window or the user: one answer is for both.
      question.held = Promise.all([question.held, hold()]);
      channel.post({ type: 'asking', from: selfId });
      return;
    }
    quitting = true;
    const isOwnRoundTrip = ownQuitRequestPending;
    ownQuitRequestPending = false;
    void (async () => {
      if (waitingAfterDiscard && !isOwnRoundTrip && knownAskers.size > 0) {
        const alive = await probeAskers();
        if (disposed) {
          quitting = false;
          return;
        }
        if (!alive) {
          callOffLocal();
        }
      }
      let answer: true | Promise<boolean> = true;
      try {
        await onFlush();
        answer = mayQuit();
      } catch {
        // Always complete the quit handshake even if flushing fails.
      }
      if (disposed) {
        quitting = false;
        return;
      }
      // The app may stay, for this window or for another one, and be asked to quit again: as soon as
      // the shell has this answer, which is before it is known here. (What was asked up to now, this
      // answers.)
      quitting = false;
      try {
        if (answer === true) {
          await invokeTyped('quit_app');
          if (!disposed && waitingAfterDiscard && knownAskers.size > 0) {
            scheduleWatchdog();
          }
        } else {
          await ask(answer);
        }
      } catch {
        // Ignore errors if the app is already exiting.
      }
    })();
  });
  hear(QUIT_CALLED_OFF_EVENT, () => {
    const isAsking = question !== null;
    question = null;
    waitingAfterDiscard = false;
    ownQuitRequestPending = false;
    knownAskers.clear();
    stopLiveness();
    notifyQuitCalledOff(isAsking);
    onCalledOff(isAsking);
  });

  return () => {
    if (disposed) return;
    disposed = true;
    releaseIfAsking();
    waitingAfterDiscard = false;
    ownQuitRequestPending = false;
    knownAskers.clear();
    stopLiveness();
    if (typeof window !== 'undefined' && typeof window.removeEventListener === 'function') {
      window.removeEventListener('pagehide', onPageHide);
    }
    channel.close();
    stops.splice(0).forEach(safeUnlisten);
  };
}

/**
 * A note's window: before its notebook is left, `save` saves what is typed there, and the shell,
 * which waits a moment for it, hears that it is done — also when it could not be saved.
 */
export function subscribeNotebookLeaving(save: () => Promise<void>): () => void {
  if (!isTauriRuntime()) return () => {};
  let isDisposed = false;
  let unlisten: UnlistenFn | null = null;
  const logFailure = (err: unknown) => {
    const reason = err instanceof Error ? err.message : String(err);
    void diagLogEvent('app', 'warning', `a note's window and the notebook left: ${reason}`);
  };
  const answer = async (id: number) => {
    try {
      await save();
    } finally {
      await invokeTyped('notebook_window_saved', { id });
    }
  };
  listen<{ id: number }>(NOTEBOOK_LEAVING_EVENT, ({ payload }) => {
    if (!isDisposed) answer(payload.id).catch(logFailure);
  }).then((stop) => {
    if (isDisposed) safeUnlisten(stop);
    else unlisten = stop;
  }, logFailure);
  return () => {
    isDisposed = true;
    safeUnlisten(unlisten);
    unlisten = null;
  };
}
