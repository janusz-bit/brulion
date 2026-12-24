import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ACP_EVENT,
  ANDROID_PLUGIN_NAME,
  safeUnlisten,
  subscribeAcpEvents,
  subscribeAiStream,
  subscribeAndroidActivation,
  subscribeAndroidAutomationUri,
  subscribeAndroidShare,
  subscribeAndroidWidgetInbox,
  subscribeAutomationRuleFired,
  subscribeDeepLink,
  subscribeDictationUpdate,
  subscribeHookServerStatus,
  subscribeIpcAction,
  subscribeIpcUiRequest,
  subscribeLocalModelProgress,
  subscribeMcpStatus,
  subscribeQuitRequested,
  subscribeScheduleRan,
  subscribeSpeechProgress,
  subscribeSyncProgress,
  subscribeTerminalOutput,
  subscribeTrayAction,
} from './nativeBridge';

interface MockTauriInternalsWindow {
  __TAURI_INTERNALS__?: {
    invoke: (cmd: string, args?: Record<string, unknown>, options?: unknown) => Promise<unknown>;
    convertFileSrc: (filePath: string, protocol?: string) => string;
    transformCallback: (cb?: (payload: unknown) => void) => number;
    unregisterCallback: (id: number) => void;
  };
  __TAURI_EVENT_PLUGIN_INTERNALS__?: {
    unregisterListener: (event: string, eventId: number) => void;
  };
}

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
}

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function flushAsyncTurns(): Promise<void> {
  for (let i = 0; i < 6; i += 1) {
    await Promise.resolve();
  }
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  for (let i = 0; i < 4; i += 1) {
    await Promise.resolve();
  }
}

function clearTauriGlobals(): void {
  const win = window as unknown as MockTauriInternalsWindow;
  delete win.__TAURI_INTERNALS__;
  delete win.__TAURI_EVENT_PLUGIN_INTERNALS__;
}

function clearEventPluginInternals(): void {
  const win = window as unknown as MockTauriInternalsWindow;
  delete win.__TAURI_EVENT_PLUGIN_INTERNALS__;
}

interface TauriEventHarness {
  invoke: ReturnType<typeof vi.fn>;
  unregisterListener: ReturnType<typeof vi.fn>;
  emitEvent: (eventName: string, payload?: unknown) => void;
}

function installRealTauriEventHarness(
  handler?: (cmd: string, args: Record<string, unknown>) => unknown,
): TauriEventHarness {
  let nextCbId = 1;
  let nextEventId = 100;
  const callbacks = new Map<number, (payload: unknown) => void>();
  const eventListeners = new Map<string, Array<{ eventId: number; callbackId: number }>>();

  const unregisterListener = vi.fn((event: string, eventId: number) => {
    const list = eventListeners.get(event);
    if (list) {
      eventListeners.set(
        event,
        list.filter((entry) => entry.eventId !== eventId),
      );
    }
  });

  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      const event = String(args.event ?? '');
      const callbackId = Number(args.handler);
      const eventId = nextEventId++;
      const list = eventListeners.get(event) ?? [];
      list.push({ eventId, callbackId });
      eventListeners.set(event, list);
      if (handler) {
        const override = handler(cmd, args);
        if (override !== undefined) {
          return override;
        }
      }
      return eventId;
    }
    if (handler) {
      return handler(cmd, args);
    }
    return undefined;
  });

  const win = window as unknown as MockTauriInternalsWindow;
  win.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: (filePath: string, protocol = 'asset') =>
      `${protocol}://localhost/${encodeURIComponent(filePath)}`,
    transformCallback: (cb?: (payload: unknown) => void) => {
      const id = nextCbId++;
      if (cb) {
        callbacks.set(id, cb);
      }
      return id;
    },
    unregisterCallback: (id: number) => {
      callbacks.delete(id);
    },
  };
  win.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener,
  };

  return {
    invoke,
    unregisterListener,
    emitEvent: (eventName: string, payload?: unknown) => {
      for (const entry of eventListeners.get(eventName) ?? []) {
        callbacks.get(entry.callbackId)?.({ event: eventName, id: entry.eventId, payload });
      }
    },
  };
}

const SYNC_LISTEN_SUBSCRIBERS: Array<{ name: string; subscribe: () => () => void }> = [
  { name: 'subscribeQuitRequested', subscribe: () => subscribeQuitRequested(() => {}) },
  { name: 'subscribeSyncProgress', subscribe: () => subscribeSyncProgress(() => {}) },
  { name: 'subscribeDeepLink', subscribe: () => subscribeDeepLink(() => {}) },
  { name: 'subscribeTrayAction', subscribe: () => subscribeTrayAction(() => {}) },
  { name: 'subscribeIpcUiRequest', subscribe: () => subscribeIpcUiRequest(() => {}) },
  { name: 'subscribeIpcAction', subscribe: () => subscribeIpcAction(() => {}) },
  { name: 'subscribeLocalModelProgress', subscribe: () => subscribeLocalModelProgress(() => {}) },
  { name: 'subscribeAiStream', subscribe: () => subscribeAiStream(() => {}) },
  { name: 'subscribeSpeechProgress', subscribe: () => subscribeSpeechProgress(() => {}) },
  { name: 'subscribeDictationUpdate', subscribe: () => subscribeDictationUpdate(() => {}) },
  { name: 'subscribeAutomationRuleFired', subscribe: () => subscribeAutomationRuleFired(() => {}) },
  { name: 'subscribeScheduleRan', subscribe: () => subscribeScheduleRan(() => {}) },
  { name: 'subscribeMcpStatus', subscribe: () => subscribeMcpStatus(() => {}) },
  { name: 'subscribeHookServerStatus', subscribe: () => subscribeHookServerStatus(() => {}) },
  { name: 'subscribeTerminalOutput', subscribe: () => subscribeTerminalOutput(() => {}) },
];

const PLUGIN_LISTENER_SUBSCRIBERS: Array<{ name: string; subscribe: () => () => void }> = [
  { name: 'subscribeAndroidActivation', subscribe: () => subscribeAndroidActivation(() => {}) },
  { name: 'subscribeAndroidShare', subscribe: () => subscribeAndroidShare(() => {}) },
  { name: 'subscribeAndroidAutomationUri', subscribe: () => subscribeAndroidAutomationUri(() => {}) },
  { name: 'subscribeAndroidWidgetInbox', subscribe: () => subscribeAndroidWidgetInbox(() => {}) },
];

describe('nativeBridge Tauri unlisten() teardown safety (real @tauri-apps/api/event)', () => {
  const unhandledRejections: unknown[] = [];
  const onUnhandledRejection = (reason: unknown) => {
    unhandledRejections.push(reason);
  };

  beforeEach(() => {
    unhandledRejections.length = 0;
    process.on('unhandledRejection', onUnhandledRejection);
  });

  afterEach(async () => {
    await flushAsyncTurns();
    process.off('unhandledRejection', onUnhandledRejection);
    clearTauriGlobals();
    vi.restoreAllMocks();
  });

  it('safeUnlisten handles null/undefined, synchronous throws, and async rejections cleanly', async () => {
    expect(() => safeUnlisten(null)).not.toThrow();
    expect(() => safeUnlisten(undefined)).not.toThrow();

    let syncCalls = 0;
    expect(() =>
      safeUnlisten(() => {
        syncCalls += 1;
        throw new Error('sync direct failure');
      }),
    ).not.toThrow();
    expect(syncCalls).toBe(1);

    let asyncCalls = 0;
    const asyncReject = (async () => {
      asyncCalls += 1;
      throw new TypeError("Cannot read properties of undefined (reading 'unregisterListener')");
    }) as unknown as () => void;
    expect(() => safeUnlisten(asyncReject)).not.toThrow();
    await flushAsyncTurns();

    expect(asyncCalls).toBe(1);
    expect(unhandledRejections).toEqual([]);
  });

  it('catches async rejection from subscribeAcpEvents unlisten() when __TAURI_EVENT_PLUGIN_INTERNALS__ is missing after listen() resolves', async () => {
    installRealTauriEventHarness();

    const unsub = await subscribeAcpEvents(() => {});
    clearEventPluginInternals();

    expect(() => unsub()).not.toThrow();
    await flushAsyncTurns();

    expect(unhandledRejections).toEqual([]);
  });

  it('catches async rejection from subscribeAcpEvents unlisten() on immediate unmount teardown before listen() resolves', async () => {
    const deferredEventId = createDeferred<number>();
    installRealTauriEventHarness((cmd) => {
      if (cmd === 'plugin:event|listen') {
        return deferredEventId.promise;
      }
      return undefined;
    });

    // Simulate AgentsView useEffect pattern: unmount happens before subscribeAcpEvents resolves,
    // and test/webview teardown deletes __TAURI_EVENT_PLUGIN_INTERNALS__ before the promise settles.
    let active = true;
    let unsub: (() => void) | null = null;
    const subscriptionDone = subscribeAcpEvents(() => {}).then((fn) => {
      if (active) {
        unsub = fn;
      } else {
        fn();
      }
    });

    // Immediate unmount + Tauri internals teardown while listen() is still in flight
    active = false;
    clearEventPluginInternals();

    deferredEventId.resolve(77);
    await subscriptionDone;
    await flushAsyncTurns();

    expect(unsub).toBeNull();
    expect(unhandledRejections).toEqual([]);
  });

  it('catches async rejection from subscribeAcpEvents unlisten() when both Tauri globals are removed or plugin:event|unlisten rejects', async () => {
    installRealTauriEventHarness((cmd) => {
      if (cmd === 'plugin:event|unlisten') {
        return Promise.reject(new Error('IPC bridge closed during teardown'));
      }
      return undefined;
    });

    const unsubIpcReject = await subscribeAcpEvents(() => {});
    expect(() => unsubIpcReject()).not.toThrow();
    await flushAsyncTurns();
    expect(unhandledRejections).toEqual([]);

    const unsubNoGlobals = await subscribeAcpEvents(() => {});
    clearTauriGlobals();
    expect(() => unsubNoGlobals()).not.toThrow();
    await flushAsyncTurns();
    expect(unhandledRejections).toEqual([]);
  });

  it('makes subscribeAcpEvents teardown idempotent and suppresses late events after unsubscribe', async () => {
    const harness = installRealTauriEventHarness();
    const received: string[] = [];

    const unsub = await subscribeAcpEvents((ev) => {
      received.push(ev.text ?? '');
    });

    harness.emitEvent(ACP_EVENT, {
      sessionId: 'acp-pl-1',
      kind: 'delta',
      text: 'Zażółć gęślą jaźń',
      timestampMs: 1,
    });
    expect(received).toEqual(['Zażółć gęślą jaźń']);

    unsub();
    unsub();
    await flushAsyncTurns();

    expect(harness.unregisterListener).toHaveBeenCalledTimes(1);
    const unlistenCalls = harness.invoke.mock.calls.filter(([cmd]) => cmd === 'plugin:event|unlisten');
    expect(unlistenCalls).toHaveLength(1);

    // Even if an event callback were somehow invoked again after teardown, listener is suppressed.
    harness.emitEvent(ACP_EVENT, {
      sessionId: 'acp-pl-1',
      kind: 'delta',
      text: 'po zamknięciu',
      timestampMs: 2,
    });
    expect(received).toEqual(['Zażółć gęślą jaźń']);
    expect(unhandledRejections).toEqual([]);
  });

  it.each(SYNC_LISTEN_SUBSCRIBERS)(
    '$name catches async rejection after listen() resolves when __TAURI_EVENT_PLUGIN_INTERNALS__ is missing',
    async ({ subscribe }) => {
      installRealTauriEventHarness();

      const unsub = subscribe();
      await flushAsyncTurns();

      clearEventPluginInternals();
      expect(() => unsub()).not.toThrow();
      await flushAsyncTurns();

      expect(unhandledRejections).toEqual([]);
    },
  );

  it.each(SYNC_LISTEN_SUBSCRIBERS)(
    '$name catches async rejection on immediate unmount before listen() resolves when __TAURI_EVENT_PLUGIN_INTERNALS__ is missing',
    async ({ subscribe }) => {
      const deferredEventId = createDeferred<number>();
      installRealTauriEventHarness((cmd) => {
        if (cmd === 'plugin:event|listen') {
          return deferredEventId.promise;
        }
        return undefined;
      });

      const unsub = subscribe();
      // Unsubscribe immediately before listen() resolves, then tear down event internals
      expect(() => unsub()).not.toThrow();
      clearEventPluginInternals();

      deferredEventId.resolve(303);
      await flushAsyncTurns();

      expect(unhandledRejections).toEqual([]);
    },
  );

  it.each(SYNC_LISTEN_SUBSCRIBERS)(
    '$name catches async rejection when plugin:event|unlisten rejects or all Tauri globals are cleared',
    async ({ subscribe }) => {
      installRealTauriEventHarness((cmd) => {
        if (cmd === 'plugin:event|unlisten') {
          return Promise.reject(new Error('webview destroyed'));
        }
        return undefined;
      });

      const unsubReject = subscribe();
      await flushAsyncTurns();
      expect(() => unsubReject()).not.toThrow();
      await flushAsyncTurns();
      expect(unhandledRejections).toEqual([]);

      const unsubCleared = subscribe();
      await flushAsyncTurns();
      clearTauriGlobals();
      expect(() => unsubCleared()).not.toThrow();
      await flushAsyncTurns();
      expect(unhandledRejections).toEqual([]);
    },
  );

  it.each(PLUGIN_LISTENER_SUBSCRIBERS)(
    '$name catches async rejection from plugin listener unregister() both post-resolve and pre-resolve',
    async ({ subscribe }) => {
      // Post-resolve remove_listener rejection
      installRealTauriEventHarness((cmd) => {
        if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|remove_listener`) {
          return Promise.reject(new Error('Android plugin torn down'));
        }
        return undefined;
      });

      const unsubPost = subscribe();
      await flushAsyncTurns();
      expect(() => unsubPost()).not.toThrow();
      await flushAsyncTurns();
      expect(unhandledRejections).toEqual([]);

      // Pre-resolve immediate unmount + remove_listener rejection
      const deferredRegister = createDeferred<undefined>();
      installRealTauriEventHarness((cmd) => {
        if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|register_listener`) {
          return deferredRegister.promise;
        }
        if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|remove_listener`) {
          return Promise.reject(new Error('Android plugin torn down before resolve'));
        }
        return undefined;
      });

      const unsubPre = subscribe();
      expect(() => unsubPre()).not.toThrow();
      clearTauriGlobals();
      deferredRegister.resolve(undefined);
      await flushAsyncTurns();

      expect(unhandledRejections).toEqual([]);
    },
  );
});

describe('nativeBridge unlisten() teardown safety with mocked @tauri-apps/api/event (sync throw & async reject)', () => {
  const unhandledRejections: unknown[] = [];
  const onUnhandledRejection = (reason: unknown) => {
    unhandledRejections.push(reason);
  };

  beforeEach(() => {
    unhandledRejections.length = 0;
    process.on('unhandledRejection', onUnhandledRejection);
    const win = window as unknown as MockTauriInternalsWindow;
    win.__TAURI_INTERNALS__ = {
      invoke: vi.fn(async () => undefined),
      convertFileSrc: (p: string) => p,
      transformCallback: () => 1,
      unregisterCallback: () => {},
    };
  });

  afterEach(async () => {
    await flushAsyncTurns();
    process.off('unhandledRejection', onUnhandledRejection);
    vi.doUnmock('@tauri-apps/api/event');
    vi.resetModules();
    clearTauriGlobals();
    vi.restoreAllMocks();
  });

  it('catches both synchronous throwing and async rejecting unlisten() across subscribeAcpEvents and all sync subscribers (post-resolve and pre-resolve)', async () => {
    // Use plain functions (not vi.fn) for unlisten mocks: Vitest's spy attaches `.then` to
    // returned promises to record `settledResults`, which would mask real unhandled rejections.
    let syncThrowCalls = 0;
    const syncThrowUnlisten = () => {
      syncThrowCalls += 1;
      throw new Error('sync unlisten failure');
    };
    let asyncRejectCalls = 0;
    const asyncRejectUnlisten = async () => {
      asyncRejectCalls += 1;
      throw new TypeError("Cannot read properties of undefined (reading 'unregisterListener')");
    };

    type ListenBehavior = () => Promise<() => void>;
    let currentBehavior: ListenBehavior = async () => syncThrowUnlisten;

    vi.resetModules();
    vi.doMock('@tauri-apps/api/event', () => ({
      listen: () => currentBehavior(),
    }));

    const bridge = await import('./nativeBridge');

    /** `events`: how many it listens to, one unless said. */
    const syncSubscribers: Array<{ name: string; subscribe: () => () => void; events?: number }> = [
      {
        name: 'subscribeQuitRequested',
        subscribe: () => bridge.subscribeQuitRequested(() => {}),
        events: 2,
      },
      { name: 'subscribeSyncProgress', subscribe: () => bridge.subscribeSyncProgress(() => {}) },
      { name: 'subscribeDeepLink', subscribe: () => bridge.subscribeDeepLink(() => {}) },
      { name: 'subscribeTrayAction', subscribe: () => bridge.subscribeTrayAction(() => {}) },
      { name: 'subscribeIpcUiRequest', subscribe: () => bridge.subscribeIpcUiRequest(() => {}) },
      { name: 'subscribeIpcAction', subscribe: () => bridge.subscribeIpcAction(() => {}) },
      { name: 'subscribeLocalModelProgress', subscribe: () => bridge.subscribeLocalModelProgress(() => {}) },
      { name: 'subscribeAiStream', subscribe: () => bridge.subscribeAiStream(() => {}) },
      { name: 'subscribeSpeechProgress', subscribe: () => bridge.subscribeSpeechProgress(() => {}) },
      { name: 'subscribeDictationUpdate', subscribe: () => bridge.subscribeDictationUpdate(() => {}) },
      { name: 'subscribeAutomationRuleFired', subscribe: () => bridge.subscribeAutomationRuleFired(() => {}) },
      { name: 'subscribeScheduleRan', subscribe: () => bridge.subscribeScheduleRan(() => {}) },
      { name: 'subscribeMcpStatus', subscribe: () => bridge.subscribeMcpStatus(() => {}) },
      { name: 'subscribeHookServerStatus', subscribe: () => bridge.subscribeHookServerStatus(() => {}) },
      { name: 'subscribeTerminalOutput', subscribe: () => bridge.subscribeTerminalOutput(() => {}) },
    ];

    // 1. Synchronous throwing unlisten() on subscribeAcpEvents
    currentBehavior = async () => syncThrowUnlisten;
    const acpSyncUnsub = await bridge.subscribeAcpEvents(() => {});
    expect(() => acpSyncUnsub()).not.toThrow();
    expect(syncThrowCalls).toBe(1);

    // 2. Async rejecting unlisten() on subscribeAcpEvents (post-resolve)
    currentBehavior = async () => asyncRejectUnlisten as unknown as () => void;
    const acpAsyncUnsub = await bridge.subscribeAcpEvents(() => {});
    expect(() => acpAsyncUnsub()).not.toThrow();
    await flushAsyncTurns();
    expect(asyncRejectCalls).toBe(1);
    expect(unhandledRejections).toEqual([]);

    // 3. Synchronous throwing unlisten() on all 15 sync subscribers (post-resolve + pre-resolve)
    for (const { subscribe, events = 1 } of syncSubscribers) {
      syncThrowCalls = 0;
      currentBehavior = async () => syncThrowUnlisten;
      const unsubPost = subscribe();
      await flushAsyncTurns();
      expect(() => unsubPost()).not.toThrow();
      expect(syncThrowCalls).toBe(events);

      syncThrowCalls = 0;
      const deferred = createDeferred<() => void>();
      currentBehavior = () => deferred.promise;
      const unsubPre = subscribe();
      expect(() => unsubPre()).not.toThrow();
      deferred.resolve(syncThrowUnlisten);
      await flushAsyncTurns();
      expect(syncThrowCalls).toBe(events);
    }

    // 4. Async rejecting unlisten() on all 15 sync subscribers (post-resolve + pre-resolve)
    for (const { subscribe, events = 1 } of syncSubscribers) {
      asyncRejectCalls = 0;
      currentBehavior = async () => asyncRejectUnlisten as unknown as () => void;
      const unsubPost = subscribe();
      await flushAsyncTurns();
      expect(() => unsubPost()).not.toThrow();
      await flushAsyncTurns();
      expect(asyncRejectCalls).toBe(events);

      asyncRejectCalls = 0;
      const deferred = createDeferred<() => void>();
      currentBehavior = () => deferred.promise;
      const unsubPre = subscribe();
      expect(() => unsubPre()).not.toThrow();
      deferred.resolve(asyncRejectUnlisten as unknown as () => void);
      await flushAsyncTurns();
      expect(asyncRejectCalls).toBe(events);
    }

    expect(unhandledRejections).toEqual([]);
  });

  it('still invokes and catches async rejecting unlisten() even after window.__TAURI_INTERNALS__ is removed', async () => {
    let asyncRejectCalls = 0;
    const asyncRejectUnlisten = async () => {
      asyncRejectCalls += 1;
      throw new TypeError("Cannot read properties of undefined (reading 'unregisterListener')");
    };

    vi.resetModules();
    vi.doMock('@tauri-apps/api/event', () => ({
      listen: async () => asyncRejectUnlisten,
    }));

    const bridge = await import('./nativeBridge');

    const unsubDeepLink = bridge.subscribeDeepLink(() => {});
    const unsubAcp = await bridge.subscribeAcpEvents(() => {});
    await flushAsyncTurns();

    // Tear down window.__TAURI_INTERNALS__ before calling unsub()
    clearTauriGlobals();

    expect(() => unsubDeepLink()).not.toThrow();
    expect(() => unsubAcp()).not.toThrow();
    await flushAsyncTurns();

    expect(asyncRejectCalls).toBe(2);
    expect(unhandledRejections).toEqual([]);
  });
});
