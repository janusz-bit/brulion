import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  aiSendMessageStream,
  ANDROID_ACTIVATION_EVENT,
  ANDROID_PLUGIN_NAME,
  BrulionClient,
  buildAndroidRemindersFromCalendar,
  caldavCreateEvent,
  caldavDeleteEvent,
  caldavGetConfig,
  caldavListEvents,
  caldavRsvpEvent,
  caldavSaveConfig,
  caldavSyncNow,
  caldavTestConnection,
  caldavUpdateEvent,
  CLOSE_TO_TRAY_STORAGE_KEY,
  createMockTransport,
  DEFAULT_AI_CONFIG,
  DEFAULT_CALDAV_CONFIG,
  DEFAULT_GITHUB_CONFIG,
  DEFAULT_SYNC_CONFIG,
  DEFAULT_SYNCTHING_CONFIG,
  DEFAULT_WEBHOOK_LIST,
  DEFAULT_WEBHOOK_PORT,
  DEFAULT_EXT_VM_LIST,
  dismissMissedReminder,
  extVmDispatchAction,
  extVmEvalConsole,
  extVmExercisesSearch,
  extVmList,
  extVmListTimers,
  extVmRenderView,
  extVmRunCommand,
  extVmStopTimer,
  EXTENSION_NOTIFY_EVENT,
  EXTENSION_TIMERS_EVENT,
  subscribeExtensionNotify,
  subscribeExtensionTimers,
  getAiConfig,
  getAndroidPermissions,
  getRemindersStatus,
  getStoredCloseToTray,
  getSyncConfig,
  githubGetConfig,
  githubSaveConfig,
  githubSyncNow,
  githubTestConnection,
  ioListCapabilities,
  ioRunExport,
  ioRunImport,
  isAndroidIgnoringBatteryOptimizations,
  isAndroidTauri,
  isDesktopTauri,
  openAndroidBatteryOptimizationSettings,
  openAndroidNotificationChannel,
  openExternalPath,
  openExternalUrl,
  pickImportFile,
  pickReminderSoundFile,
  pickVaultDirectory,
  previewReminderSound,
  publishPreview,
  publishToFolder,
  QUIT_CALLED_OFF_EVENT,
  QUIT_REQUESTED_EVENT,
  requestAndroidPermission,
  resolveVaultAssetUrl,
  runNativeSync,
  saveAiConfig,
  saveSyncConfig,
  scheduleAndroidReminders,
  scheduleCheckDue,
  scheduleDelete,
  scheduleList,
  scheduleRunNow,
  scheduleSave,
  sendNativeAiMessage,
  sendTestReminderNotification,
  setCloseToTray,
  subscribeAndroidActivation,
  subscribeQuitRequested,
  syncthingGetConfig,
  syncthingSaveConfig,
  syncthingStatus,
  syncthingWriteStignore,
  takeAndroidActivation,
  testAiConnection,
  testSyncConnection,
  webhookDelete,
  webhookList,
  webhookSave,
  webhookSetListener,
  webhookTestTrigger,
  type CalendarItem,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  codeFileRead,
  codeFilesList,
  codeGitCheckpoint,
  codeGitCommit,
  codeGitDiff,
  codeGitDiscard,
  codeGitStage,
  codeGitStatus,
  codeGitSwitchBranch,
  codeProjectsAdd,
  codeProjectsList,
  codeProjectsRemove,
  codeTerminalExec,
  DEFAULT_GIT_STATUS,
  ACP_EVENT,
  acpAgentsManage,
  acpDevicesManage,
  acpDiscoverAgents,
  acpSessionPoll,
  acpSessionQueue,
  acpSessionRespondPermission,
  acpSessionResumeQueue,
  acpSessionSend,
  acpSessionSetOption,
  acpSessionStart,
  acpSessionStop,
  acpThreadDelegate,
  acpMessageDelivery,
  acpThreadSend,
  acpThreadSession,
  acpThreadSetNotesAccess,
  agentLimitsStatus,
  agentUsageSummary,
  DEFAULT_ACP_DEVICES_MANAGE,
  DEFAULT_AGENT_USAGE_SUMMARY,
  secretDropCreate,
  secretDropListOrDiscard,
  subscribeAcpEvents,
  DEFAULT_SEMANTIC_STATUS,
  docscanToPdf,
  mediaInspect,
  mediaSaveTranscript,
  pdfAddAnnotation,
  pdfInspect,
  pickScanImageFiles,
  semanticReindex,
  semanticSearch,
  semanticStatus,
  webpictureDownload,
} from './index';
import { useAppStore } from '@/store/appStore';

interface MockTauriHarness {
  invoke: ReturnType<typeof vi.fn>;
  convertFileSrc: ReturnType<typeof vi.fn>;
  unregisterListener: ReturnType<typeof vi.fn>;
  emitEvent: (eventName: string, payload?: unknown) => void;
  emitPluginEvent: (plugin: string, eventName: string, payload: unknown) => void;
}

function installMockTauri(
  handler?: (cmd: string, args: Record<string, unknown>) => unknown,
): MockTauriHarness {
  let nextCbId = 1;
  let nextEventId = 100;
  const callbacks = new Map<number, (payload: unknown) => void>();
  const eventListeners = new Map<string, Array<{ eventId: number; callbackId: number }>>();
  const pluginListeners = new Map<string, Array<{ channelId: number; nextIndex: number }>>();

  const unregisterListener = vi.fn((event: string, eventId: number) => {
    const list = eventListeners.get(event);
    if (list) {
      eventListeners.set(
        event,
        list.filter((entry) => entry.eventId !== eventId),
      );
    }
  });

  const convertFileSrc = vi.fn(
    (filePath: string, protocol = 'asset') =>
      `${protocol}://localhost/${encodeURIComponent(filePath)}`,
  );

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

    if (cmd === 'plugin:event|unlisten') {
      return handler ? handler(cmd, args) : undefined;
    }

    if (cmd.endsWith('|register_listener')) {
      const plugin = cmd.slice('plugin:'.length, cmd.indexOf('|'));
      const event = String(args.event ?? '');
      const channel = args.handler as { id: number };
      const key = `${plugin}:${event}`;
      const list = pluginListeners.get(key) ?? [];
      list.push({ channelId: channel.id, nextIndex: 0 });
      pluginListeners.set(key, list);
      if (handler) {
        const override = handler(cmd, args);
        if (override !== undefined) {
          return override;
        }
      }
      return undefined;
    }

    if (cmd.endsWith('|remove_listener')) {
      const plugin = cmd.slice('plugin:'.length, cmd.indexOf('|'));
      const event = String(args.event ?? '');
      const channelId = Number(args.channelId);
      const key = `${plugin}:${event}`;
      const list = pluginListeners.get(key);
      if (list) {
        pluginListeners.set(
          key,
          list.filter((entry) => entry.channelId !== channelId),
        );
      }
      return handler ? handler(cmd, args) : undefined;
    }

    return handler ? handler(cmd, args) : undefined;
  });

  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc,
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

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener,
  };

  return {
    invoke,
    convertFileSrc,
    unregisterListener,
    emitEvent: (eventName: string, payload?: unknown) => {
      const entries = eventListeners.get(eventName) ?? [];
      for (const entry of entries) {
        const cb = callbacks.get(entry.callbackId);
        cb?.({ event: eventName, id: entry.eventId, payload });
      }
    },
    emitPluginEvent: (plugin: string, eventName: string, payload: unknown) => {
      const entries = pluginListeners.get(`${plugin}:${eventName}`) ?? [];
      for (const entry of entries) {
        const cb = callbacks.get(entry.channelId);
        cb?.({ index: entry.nextIndex++, message: payload });
      }
    },
  };
}

function createPlatformMockTransport(platform: PlatformKind): RpcTransport {
  const base = createMockTransport();
  return {
    kind: 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function flushMicrotasks(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  vi.useRealTimers();
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('nativeBridge runtime helpers', () => {
  it('classifies desktop and Android Tauri runtimes accurately', () => {
    expect(isDesktopTauri('linux')).toBe(false);
    expect(isAndroidTauri('android')).toBe(false);

    installMockTauri();

    expect(isDesktopTauri('linux')).toBe(true);
    expect(isDesktopTauri('macos')).toBe(true);
    expect(isDesktopTauri('windows')).toBe(true);
    expect(isDesktopTauri('android')).toBe(false);
    expect(isDesktopTauri('ios')).toBe(false);
    expect(isDesktopTauri('web')).toBe(false);

    expect(isAndroidTauri('android')).toBe(true);
    expect(isAndroidTauri('linux')).toBe(false);
    expect(isAndroidTauri('web')).toBe(false);
  });

  describe('pickVaultDirectory', () => {
    it('returns null outside Tauri without calling IPC', async () => {
      expect(await pickVaultDirectory({ defaultPath: '/home/jan', title: 'Select' })).toBeNull();
    });

    it('invokes plugin:dialog|open with nested options wrapper and handles string, array, null, and errors', async () => {
      const harness = installMockTauri((cmd) => {
        if (cmd === 'plugin:dialog|open') {
          return '/home/jan/Notes';
        }
        return undefined;
      });

      const single = await pickVaultDirectory({
        defaultPath: '/home/jan/Brulion',
        title: 'Choose vault',
      });
      expect(single).toBe('/home/jan/Notes');
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:dialog|open',
        {
          options: {
            directory: true,
            multiple: false,
            defaultPath: '/home/jan/Brulion',
            title: 'Choose vault',
          },
        },
        undefined,
      );

      harness.invoke.mockResolvedValueOnce(['/home/jan/First', '/home/jan/Second']);
      expect(await pickVaultDirectory()).toBe('/home/jan/First');

      harness.invoke.mockResolvedValueOnce(null);
      expect(await pickVaultDirectory()).toBeNull();

      harness.invoke.mockRejectedValueOnce('FolderPickerNotImplemented');
      expect(await pickVaultDirectory()).toBeNull();
    });
  });

  describe('openExternalUrl', () => {
    it('opens safe URLs via plugin:opener|open_url on Tauri and falls back to window.open on error', async () => {
      const openSpy = vi.spyOn(window, 'open').mockImplementation(() => null);
      const harness = installMockTauri();

      await openExternalUrl('https://brulion.app/docs');
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:opener|open_url',
        { url: 'https://brulion.app/docs' },
        undefined,
      );
      expect(openSpy).not.toHaveBeenCalled();

      await openExternalUrl('mailto:hello@brulion.app');
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:opener|open_url',
        { url: 'mailto:hello@brulion.app' },
        undefined,
      );

      harness.invoke.mockRejectedValueOnce(new Error('opener unavailable'));
      await openExternalUrl('http://localhost:8384');
      expect(openSpy).toHaveBeenCalledWith('http://localhost:8384', '_blank', 'noopener,noreferrer');
    });

    it('rejects unsafe URL schemes and uses window.open on non-Tauri web', async () => {
      const openSpy = vi.spyOn(window, 'open').mockImplementation(() => null);

      await openExternalUrl('javascript:alert(1)');
      await openExternalUrl('file:///etc/passwd');
      await openExternalUrl('data:text/html,hi');
      expect(openSpy).not.toHaveBeenCalled();

      await openExternalUrl('https://example.org');
      expect(openSpy).toHaveBeenCalledWith('https://example.org', '_blank', 'noopener,noreferrer');
    });
  });

  describe('resolveVaultAssetUrl', () => {
    it('preserves data:, blob:, http:, https:, and asset: preview URLs in all runtimes', () => {
      expect(
        resolveVaultAssetUrl('/vault', 'assets/a.png', 'data:image/png;base64,AAA'),
      ).toBe('data:image/png;base64,AAA');
      expect(resolveVaultAssetUrl('/vault', 'assets/a.png', 'https://cdn.example/a.png')).toBe(
        'https://cdn.example/a.png',
      );
      expect(resolveVaultAssetUrl('/vault', 'assets/a.png', 'blob:http://localhost/123')).toBe(
        'blob:http://localhost/123',
      );
      expect(resolveVaultAssetUrl('/vault', 'assets/a.png', 'asset://localhost/a.png')).toBe(
        'asset://localhost/a.png',
      );
      expect(resolveVaultAssetUrl('/vault', 'assets/a.png')).toBeUndefined();
    });

    it('joins vaultPath and relPath without double slashes and calls convertFileSrc on Tauri', () => {
      const harness = installMockTauri();

      const url1 = resolveVaultAssetUrl('/home/jan/Brulion/', '/assets/photo.png');
      expect(harness.convertFileSrc).toHaveBeenCalledWith(
        '/home/jan/Brulion/assets/photo.png',
        'asset',
      );
      expect(url1).toBe(
        `asset://localhost/${encodeURIComponent('/home/jan/Brulion/assets/photo.png')}`,
      );

      const url2 = resolveVaultAssetUrl('/home/jan/Brulion///', './assets/nested/pic.jpg');
      expect(harness.convertFileSrc).toHaveBeenCalledWith(
        '/home/jan/Brulion/assets/nested/pic.jpg',
        'asset',
      );
      expect(url2).toContain(encodeURIComponent('/home/jan/Brulion/assets/nested/pic.jpg'));

      const url3 = resolveVaultAssetUrl('C:\\Users\\jan\\Brulion\\', 'assets/photo.png');
      expect(harness.convertFileSrc).toHaveBeenCalledWith(
        'C:\\Users\\jan\\Brulion\\assets\\photo.png',
        'asset',
      );
      expect(url3).toContain(encodeURIComponent('C:\\Users\\jan\\Brulion\\assets\\photo.png'));
    });
  });

  describe('close-to-tray & quit handshake', () => {
    it('persists brulion.closeToTray in localStorage and calls set_close_to_tray on Tauri', async () => {
      expect(getStoredCloseToTray()).toBe(true);

      const harness = installMockTauri();
      await setCloseToTray(false);
      expect(window.localStorage.getItem(CLOSE_TO_TRAY_STORAGE_KEY)).toBe('false');
      expect(getStoredCloseToTray()).toBe(false);
      expect(harness.invoke).toHaveBeenCalledWith('set_close_to_tray', { enabled: false }, undefined);

      await setCloseToTray(true);
      expect(window.localStorage.getItem(CLOSE_TO_TRAY_STORAGE_KEY)).toBe('true');
      expect(getStoredCloseToTray()).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith('set_close_to_tray', { enabled: true }, undefined);
    });

    it('flushes and always invokes quit_app on brulion://quit-requested, and cleans up safely', async () => {
      const harness = installMockTauri();
      const onFlush = vi.fn(async () => {
        throw new Error('flush failed');
      });

      const unsubscribe = subscribeQuitRequested(onFlush);
      await flushMicrotasks();

      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushMicrotasks();

      expect(onFlush).toHaveBeenCalledTimes(1);
      expect(harness.invoke).toHaveBeenCalledWith('quit_app', {}, undefined);

      unsubscribe();
      await flushMicrotasks();
      expect(harness.unregisterListener).toHaveBeenCalled();
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:event|unlisten',
        expect.objectContaining({ event: QUIT_REQUESTED_EVENT }),
        undefined,
      );
    });

    it('holds the quit while the user is asked, and asks for it again after a yes', async () => {
      const harness = installMockTauri();
      const answers: Array<(leave: boolean) => void> = [];
      let mayQuit: () => true | Promise<boolean> = () =>
        new Promise((resolve) => answers.push(resolve));
      const unsubscribe = subscribeQuitRequested(vi.fn(), () => mayQuit());
      await flushMicrotasks();
      const sent = () =>
        harness.invoke.mock.calls.map(([cmd]) => cmd).filter((cmd) => cmd.startsWith('quit_'));

      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushMicrotasks();
      expect(sent()).toEqual(['quit_hold']);
      answers[0]!(false);
      await flushMicrotasks();
      expect(sent()).toEqual(['quit_hold']);

      // The app stayed: the next request is answered anew.
      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushMicrotasks();
      answers[1]!(true);
      await flushMicrotasks();
      expect(sent()).toEqual(['quit_hold', 'quit_hold', 'quit_request']);

      mayQuit = () => true;
      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushMicrotasks();
      expect(sent()).toEqual(['quit_hold', 'quit_hold', 'quit_request', 'quit_app']);
      unsubscribe();
    });

    it('answers a request that comes before its last answer is acknowledged', async () => {
      const acknowledge: Array<(value: null) => void> = [];
      const harness = installMockTauri((cmd) =>
        cmd === 'quit_hold' ? new Promise((resolve) => acknowledge.push(resolve)) : null,
      );
      const flushed: Array<() => void> = [];
      const onFlush = vi.fn(() => new Promise<void>((resolve) => flushed.push(resolve)));
      const unsubscribe = subscribeQuitRequested(onFlush, () => new Promise(() => {}));
      await flushMicrotasks();
      const held = () => harness.invoke.mock.calls.filter(([cmd]) => cmd === 'quit_hold').length;

      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushMicrotasks();
      // While this window saves, one answer is for both.
      harness.emitEvent(QUIT_REQUESTED_EVENT);
      flushed[0]!();
      await flushMicrotasks();
      expect(held()).toBe(1);

      // The shell has taken the answer, and the user quits again: unanswered, the app would end.
      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushMicrotasks();
      expect(held()).toBe(2);
      acknowledge.forEach((resolve) => resolve(null));
      await flushMicrotasks();
      expect(onFlush).toHaveBeenCalledTimes(1);
      unsubscribe();
    });

    it('asks for the quit after the shell has heard of each hold, and once', async () => {
      const acknowledge: Array<(value: null) => void> = [];
      const harness = installMockTauri((cmd) =>
        cmd === 'quit_hold' ? new Promise((resolve) => acknowledge.push(resolve)) : null,
      );
      let answer: (leave: boolean) => void = () => {};
      const mayQuit = vi.fn(() => new Promise<boolean>((resolve) => (answer = resolve)));
      const unsubscribe = subscribeQuitRequested(vi.fn(), mayQuit);
      await flushMicrotasks();
      const asked = () =>
        harness.invoke.mock.calls.filter(([cmd]) => cmd === 'quit_request').length;

      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushMicrotasks();
      acknowledge[0]!(null);
      harness.emitEvent(QUIT_REQUESTED_EVENT);
      answer(true);
      await flushMicrotasks();
      expect(mayQuit).toHaveBeenCalledTimes(1);
      expect(asked()).toBe(0);
      acknowledge[1]!(null);
      await flushMicrotasks();
      expect(asked()).toBe(1);
      unsubscribe();
    });

    it('takes the quit for called off when the shell refuses it', async () => {
      const harness = installMockTauri((cmd) => {
        if (cmd === 'quit_request') throw new Error('odmowa');
        return null;
      });
      const onCalledOff = vi.fn();
      const unsubscribe = subscribeQuitRequested(vi.fn(), async () => true, onCalledOff);
      await flushMicrotasks();
      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushMicrotasks();
      expect(onCalledOff.mock.calls).toEqual([[false]]);
      unsubscribe();
    });

    it('handles race-safe disposal before listen() resolves', async () => {
      const resolveListens: Array<(id: number) => void> = [];
      const harness = installMockTauri((cmd) => {
        if (cmd === 'plugin:event|listen') {
          return new Promise<number>((resolve) => resolveListens.push(resolve));
        }
        return undefined;
      });

      const unsubscribe = subscribeQuitRequested(() => {});
      // Dispose immediately before listen resolves
      unsubscribe();
      resolveListens.forEach((resolve, idx) => resolve(42 + idx));
      await flushMicrotasks();

      for (const [idx, event] of [QUIT_REQUESTED_EVENT, QUIT_CALLED_OFF_EVENT].entries()) {
        expect(harness.invoke).toHaveBeenCalledWith(
          'plugin:event|unlisten',
          { event, eventId: 42 + idx },
          undefined,
        );
      }
    });

    /**
     * Multi-window Tauri quit harness where each window can be killed abruptly (`killProcess`,
     * mimicking WebKitWebProcess / WKWebView / WebView2 process termination with zero JS teardown)
     * or unloaded gracefully (`pagehide` / `unsubscribe`).
     */
    function installMultiWindowQuitHarness() {
      const channelsByWindow = new Map<string, BroadcastChannel[]>();
      const listenersByWindow = new Map<string, Array<{ event: string; eventId: number }>>();
      const pagehideByWindow = new Map<string, EventListenerOrEventListenerObject[]>();
      let currentWindow = 'main';
      const NativeBC = globalThis.BroadcastChannel;
      const TrackedBC = class extends NativeBC {
        constructor(name: string) {
          super(name);
          const owner = currentWindow;
          const list = channelsByWindow.get(owner) ?? [];
          list.push(this);
          channelsByWindow.set(owner, list);
        }
      };
      Object.defineProperty(globalThis, 'BroadcastChannel', {
        value: TrackedBC,
        configurable: true,
        writable: true,
      });

      const origAddEventListener = window.addEventListener.bind(window);
      const origRemoveEventListener = window.removeEventListener.bind(window);
      vi.spyOn(window, 'addEventListener').mockImplementation((type, listener, options) => {
        if (type === 'pagehide' && listener) {
          const owner = currentWindow;
          const list = pagehideByWindow.get(owner) ?? [];
          list.push(listener);
          pagehideByWindow.set(owner, list);
        }
        origAddEventListener(type, listener, options);
      });

      const emittedEvents: string[] = [];
      const quitCommands: Array<{ cmd: string; args: Record<string, unknown> }> = [];
      const harness = installMockTauri((cmd, args) => {
        if (cmd === 'plugin:event|emit') {
          const event = String(args.event ?? '');
          emittedEvents.push(event);
          harness.emitEvent(event, args.payload);
          return null;
        }
        if (cmd === 'quit_request') {
          quitCommands.push({ cmd, args });
          harness.emitEvent(QUIT_REQUESTED_EVENT);
          return null;
        }
        if (cmd.startsWith('quit_')) {
          quitCommands.push({ cmd, args });
          return null;
        }
        return undefined;
      });

      const origInvoke = harness.invoke.getMockImplementation()!;
      harness.invoke.mockImplementation(async (cmd: string, args: Record<string, unknown> = {}) => {
        const owner = currentWindow;
        const res = await origInvoke(cmd, args);
        if (cmd === 'plugin:event|listen' && typeof res === 'number') {
          const list = listenersByWindow.get(owner) ?? [];
          list.push({ event: String(args.event ?? ''), eventId: res });
          listenersByWindow.set(owner, list);
        }
        return res;
      });

      const subscribeWindow = (
        label: string,
        mayQuit: () => true | Promise<boolean>,
        onCalledOff: (isAsking: boolean) => void,
      ) => {
        currentWindow = label;
        return subscribeQuitRequested(vi.fn(), mayQuit, onCalledOff);
      };

      /** Simulates SIGKILL / renderer OOM: severs Tauri listeners, pagehide and channels with zero JS teardown. */
      const killProcess = (label: string) => {
        for (const { event, eventId } of listenersByWindow.get(label) ?? []) {
          harness.unregisterListener(event, eventId);
        }
        listenersByWindow.delete(label);
        for (const listener of pagehideByWindow.get(label) ?? []) {
          origRemoveEventListener('pagehide', listener);
        }
        pagehideByWindow.delete(label);
        for (const ch of channelsByWindow.get(label) ?? []) {
          ch.onmessage = null;
          ch.close();
        }
        channelsByWindow.delete(label);
      };

      const dispatchPageHideFor = (label: string) => {
        for (const listener of pagehideByWindow.get(label) ?? []) {
          const ev = new Event('pagehide');
          if (typeof listener === 'function') listener(ev);
          else listener.handleEvent(ev);
        }
      };

      const restore = () => {
        for (const list of pagehideByWindow.values()) {
          for (const listener of list) {
            origRemoveEventListener('pagehide', listener);
          }
        }
        pagehideByWindow.clear();
        for (const list of channelsByWindow.values()) {
          for (const ch of list) {
            ch.onmessage = null;
            ch.close();
          }
        }
        channelsByWindow.clear();
        Object.defineProperty(globalThis, 'BroadcastChannel', {
          value: NativeBC,
          configurable: true,
          writable: true,
        });
      };

      return {
        harness,
        emittedEvents,
        quitCommands,
        subscribeWindow,
        killProcess,
        dispatchPageHideFor,
        restore,
      };
    }

    /** Drains microtasks and Node BroadcastChannel I/O callbacks without advancing fake timers. */
    async function flushChannels(): Promise<void> {
      for (let i = 0; i < 4; i += 1) {
        await new Promise<void>((resolve) => setImmediate(resolve));
      }
    }

    function useFakeQuitTimers(): void {
      vi.useFakeTimers({
        toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'],
      });
    }

    it('forgets "Discard" in another window when the asking window process dies and does not reload', async () => {
      useFakeQuitTimers();
      const multi = installMultiWindowQuitHarness();
      try {
        let aDiscarded = false;
        const aAnswers: Array<(leave: boolean) => void> = [];
        const aCalledOff = vi.fn(() => {
          aDiscarded = false;
        });
        const unsubA = multi.subscribeWindow(
          'page-zażółć',
          () => (aDiscarded ? true : new Promise((resolve) => aAnswers.push(resolve))),
          aCalledOff,
        );

        const bAnswers: Array<(leave: boolean) => void> = [];
        const bCalledOff = vi.fn();
        multi.subscribeWindow(
          'main',
          () => new Promise((resolve) => bAnswers.push(resolve)),
          bCalledOff,
        );
        await flushChannels();

        // Both windows ask on quit.
        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        expect(aAnswers).toHaveLength(1);
        expect(bAnswers).toHaveLength(1);

        // User clicks "Discard" in window A; window B keeps asking and holds the quit.
        aDiscarded = true;
        aAnswers[0]!(true);
        await flushChannels();
        expect(aCalledOff).not.toHaveBeenCalled();

        // Window B's drawing process crashes (no Keep editing, no pagehide, no reload).
        multi.killProcess('main');

        // Watchdog detects no live asking window remains and calls off the remembered Discard.
        await vi.advanceTimersByTimeAsync(5_000);
        await flushChannels();
        expect(aCalledOff.mock.calls).toEqual([[false]]);
        expect(aDiscarded).toBe(false);

        // The next quit asks window A again instead of silently discarding its unsaved work.
        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        expect(aAnswers).toHaveLength(2);
        unsubA();
      } finally {
        multi.restore();
        vi.useRealTimers();
      }
    });

    it('asks again immediately when a new quit arrives right after the asking window process died', async () => {
      useFakeQuitTimers();
      const multi = installMultiWindowQuitHarness();
      try {
        let aDiscarded = false;
        const aAnswers: Array<(leave: boolean) => void> = [];
        const aCalledOff = vi.fn(() => {
          aDiscarded = false;
        });
        const unsubA = multi.subscribeWindow(
          'page-gęślą',
          () => (aDiscarded ? true : new Promise((resolve) => aAnswers.push(resolve))),
          aCalledOff,
        );

        const bAnswers: Array<(leave: boolean) => void> = [];
        multi.subscribeWindow(
          'main',
          () => new Promise((resolve) => bAnswers.push(resolve)),
          vi.fn(),
        );
        await flushChannels();

        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        aDiscarded = true;
        aAnswers[0]!(true);
        await flushChannels();

        // Window B dies and the user tries to quit again BEFORE the periodic watchdog fires.
        multi.killProcess('main');
        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await vi.advanceTimersByTimeAsync(500);
        await flushChannels();

        expect(aCalledOff.mock.calls).toEqual([[false]]);
        expect(aDiscarded).toBe(false);
        expect(aAnswers).toHaveLength(2);
        unsubA();
      } finally {
        multi.restore();
        vi.useRealTimers();
      }
    });

    it('forgets "Discard" promptly when the dead asking window reloads a fresh page', async () => {
      useFakeQuitTimers();
      const multi = installMultiWindowQuitHarness();
      try {
        let aDiscarded = false;
        const aAnswers: Array<(leave: boolean) => void> = [];
        const aCalledOff = vi.fn(() => {
          aDiscarded = false;
        });
        const unsubA = multi.subscribeWindow(
          'page-jaźń',
          () => (aDiscarded ? true : new Promise((resolve) => aAnswers.push(resolve))),
          aCalledOff,
        );

        const bAnswers: Array<(leave: boolean) => void> = [];
        multi.subscribeWindow(
          'main',
          () => new Promise((resolve) => bAnswers.push(resolve)),
          vi.fn(),
        );
        await flushChannels();

        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        aDiscarded = true;
        aAnswers[0]!(true);
        await flushChannels();

        // Window B's web process dies and reloads (Linux webview_recovery / macOS WKWebView).
        multi.killProcess('main');
        const unsubBReloaded = multi.subscribeWindow('main-reloaded', () => true, vi.fn());
        await flushChannels();
        await vi.advanceTimersByTimeAsync(500);
        await flushChannels();

        expect(aCalledOff.mock.calls).toEqual([[false]]);
        expect(aDiscarded).toBe(false);

        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        expect(aAnswers).toHaveLength(2);
        unsubA();
        unsubBReloaded();
      } finally {
        multi.restore();
        vi.useRealTimers();
      }
    });

    it('calls off the quit on pagehide or disposal while a window is asking, and not when idle', async () => {
      const multi = installMultiWindowQuitHarness();
      try {
        let aDiscarded = false;
        const aAnswers: Array<(leave: boolean) => void> = [];
        const aCalledOff = vi.fn(() => {
          aDiscarded = false;
        });
        const unsubA = multi.subscribeWindow(
          'page-1',
          () => (aDiscarded ? true : new Promise((resolve) => aAnswers.push(resolve))),
          aCalledOff,
        );
        const unsubB = multi.subscribeWindow('main', () => new Promise(() => {}), vi.fn());
        await flushChannels();

        // Idle pagehide emits nothing.
        window.dispatchEvent(new Event('pagehide'));
        await flushChannels();
        expect(multi.emittedEvents).toEqual([]);

        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        aDiscarded = true;
        aAnswers[0]!(true);
        await flushChannels();

        // Graceful pagehide of the asking window notifies other windows immediately.
        multi.dispatchPageHideFor('main');
        await flushChannels();
        expect(multi.emittedEvents).toEqual([QUIT_CALLED_OFF_EVENT]);
        expect(aCalledOff.mock.calls).toEqual([[false]]);
        expect(aDiscarded).toBe(false);

        // And a second quit called off by disposal (unmount) while asking also notifies others.
        multi.emittedEvents.length = 0;
        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        aDiscarded = true;
        aAnswers[1]!(true);
        await flushChannels();

        unsubB();
        await flushChannels();
        expect(multi.emittedEvents).toEqual([QUIT_CALLED_OFF_EVENT]);
        expect(aCalledOff.mock.calls).toEqual([[false], [false]]);
        expect(aDiscarded).toBe(false);
        unsubA();
      } finally {
        multi.restore();
      }
    });

    it('keeps "Discard" while the other asking window stays alive, and exits cleanly once it discards', async () => {
      useFakeQuitTimers();
      const multi = installMultiWindowQuitHarness();
      try {
        let aDiscarded = false;
        let bDiscarded = false;
        const aAnswers: Array<(leave: boolean) => void> = [];
        const bAnswers: Array<(leave: boolean) => void> = [];
        const aCalledOff = vi.fn(() => {
          aDiscarded = false;
        });
        const bCalledOff = vi.fn(() => {
          bDiscarded = false;
        });
        const unsubA = multi.subscribeWindow(
          'page-1',
          () => (aDiscarded ? true : new Promise((resolve) => aAnswers.push(resolve))),
          aCalledOff,
        );
        const unsubB = multi.subscribeWindow(
          'main',
          () => (bDiscarded ? true : new Promise((resolve) => bAnswers.push(resolve))),
          bCalledOff,
        );
        await flushChannels();

        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        aDiscarded = true;
        aAnswers[0]!(true);
        await flushChannels();

        // User thinks for 10 seconds in window B: A stays ready to quit and never falsely resets.
        for (let step = 0; step < 5; step += 1) {
          await vi.advanceTimersByTimeAsync(2_000);
          await flushChannels();
        }
        expect(aCalledOff).not.toHaveBeenCalled();
        expect(aDiscarded).toBe(true);

        // Another quit request while B is still alive does not re-ask A.
        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        await vi.advanceTimersByTimeAsync(500);
        await flushChannels();
        expect(aAnswers).toHaveLength(1);
        expect(aCalledOff).not.toHaveBeenCalled();

        // User finally clicks "Discard" in B: both windows agree and call quit_app without re-asking.
        bDiscarded = true;
        bAnswers[0]!(true);
        await flushChannels();
        await vi.advanceTimersByTimeAsync(500);
        await flushChannels();
        expect(aAnswers).toHaveLength(1);
        expect(bAnswers).toHaveLength(1);
        expect(aCalledOff).not.toHaveBeenCalled();
        expect(bCalledOff).not.toHaveBeenCalled();
        unsubA();
        unsubB();
      } finally {
        multi.restore();
        vi.useRealTimers();
      }
    });

    it('does not let two discarded windows fool each other on a simultaneous quit after the third dies', async () => {
      useFakeQuitTimers();
      const multi = installMultiWindowQuitHarness();
      try {
        let aDiscarded = false;
        let bDiscarded = false;
        const aAnswers: Array<(leave: boolean) => void> = [];
        const bAnswers: Array<(leave: boolean) => void> = [];
        const aCalledOff = vi.fn(() => {
          aDiscarded = false;
        });
        const bCalledOff = vi.fn(() => {
          bDiscarded = false;
        });
        const unsubA = multi.subscribeWindow(
          'page-a',
          () => (aDiscarded ? true : new Promise((resolve) => aAnswers.push(resolve))),
          aCalledOff,
        );
        const unsubB = multi.subscribeWindow(
          'page-b',
          () => (bDiscarded ? true : new Promise((resolve) => bAnswers.push(resolve))),
          bCalledOff,
        );
        const cAnswers: Array<(leave: boolean) => void> = [];
        multi.subscribeWindow(
          'main',
          () => new Promise((resolve) => cAnswers.push(resolve)),
          vi.fn(),
        );
        await flushChannels();

        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        aDiscarded = true;
        aAnswers[0]!(true);
        await flushChannels();
        bDiscarded = true;
        bAnswers[0]!(true);
        await flushChannels();

        // The only remaining asking window (C) dies, and a new quit hits A and B simultaneously.
        multi.killProcess('main');
        multi.harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        await vi.advanceTimersByTimeAsync(500);
        await flushChannels();

        expect(aCalledOff.mock.calls).toEqual([[false]]);
        expect(bCalledOff.mock.calls).toEqual([[false]]);
        expect(aAnswers).toHaveLength(2);
        expect(bAnswers).toHaveLength(2);
        unsubA();
        unsubB();
      } finally {
        multi.restore();
        vi.useRealTimers();
      }
    });

    it('falls back to storage events when BroadcastChannel is unavailable', async () => {
      useFakeQuitTimers();
      const origBC = globalThis.BroadcastChannel;
      Object.defineProperty(globalThis, 'BroadcastChannel', {
        value: undefined,
        configurable: true,
        writable: true,
      });
      const harness = installMockTauri((cmd) => {
        if (cmd === 'quit_request') {
          harness.emitEvent(QUIT_REQUESTED_EVENT);
          return null;
        }
        return null;
      });
      try {
        let aDiscarded = false;
        const aAnswers: Array<(leave: boolean) => void> = [];
        const aCalledOff = vi.fn(() => {
          aDiscarded = false;
        });
        const unsubA = subscribeQuitRequested(
          vi.fn(),
          () => (aDiscarded ? true : new Promise((resolve) => aAnswers.push(resolve))),
          aCalledOff,
        );
        await flushChannels();

        harness.emitEvent(QUIT_REQUESTED_EVENT);
        await flushChannels();
        // Another window announces via storage event that it is asking about the quit.
        window.dispatchEvent(
          new StorageEvent('storage', {
            key: 'brulion:quit-liveness',
            newValue: JSON.stringify({
              message: { type: 'asking', from: 'other-window' },
              n: 'other-window:1',
            }),
          }),
        );
        aDiscarded = true;
        aAnswers[0]!(true);
        await flushChannels();

        // The other window dies (never replies to pings over storage).
        await vi.advanceTimersByTimeAsync(5_000);
        await flushChannels();
        expect(aCalledOff.mock.calls).toEqual([[false]]);
        expect(aDiscarded).toBe(false);
        unsubA();
      } finally {
        Object.defineProperty(globalThis, 'BroadcastChannel', {
          value: origBC,
          configurable: true,
          writable: true,
        });
        vi.useRealTimers();
      }
    });

    it('does not invoke quit_request if quit was called off while quit_hold was still settling', async () => {
      const resolveHolds: Array<(value: null) => void> = [];
      const harness = installMockTauri((cmd) =>
        cmd === 'quit_hold' ? new Promise((resolve) => resolveHolds.push(resolve)) : null,
      );
      let answer!: (leave: boolean) => void;
      const onCalledOff = vi.fn();
      const unsub = subscribeQuitRequested(
        vi.fn(),
        () => new Promise<boolean>((resolve) => (answer = resolve)),
        onCalledOff,
      );
      await flushChannels();

      harness.emitEvent(QUIT_REQUESTED_EVENT);
      await flushChannels();
      answer(true);
      await flushChannels();

      // Another window calls off the quit before quit_hold finishes settling.
      harness.emitEvent(QUIT_CALLED_OFF_EVENT);
      resolveHolds.forEach((resolve) => resolve(null));
      await flushChannels();

      expect(onCalledOff.mock.calls).toEqual([[false]]);
      expect(harness.invoke.mock.calls.filter(([cmd]) => cmd === 'quit_request')).toHaveLength(0);
      unsub();
    });
  });

  describe('Android plugin bridge', () => {
    it('returns safe defaults outside Tauri', async () => {
      expect(await getAndroidPermissions()).toEqual({
        allFiles: true,
        notifications: true,
        exactAlarms: true,
        fullScreenIntent: true,
      });
      expect(await requestAndroidPermission('allFiles')).toBeNull();
      expect(await requestAndroidPermission('notifications')).toBeNull();
      expect(await isAndroidIgnoringBatteryOptimizations()).toBe(true);
      expect(await openAndroidBatteryOptimizationSettings()).toBe(false);
      expect(await scheduleAndroidReminders([])).toEqual({ scheduled: 0, exact: false });
      expect(await takeAndroidActivation()).toBeNull();
      expect(typeof subscribeAndroidActivation(() => {})).toBe('function');
    });

    it('queries and requests all 4 Android permissions via plugin:brulion-android|*', async () => {
      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case `plugin:${ANDROID_PLUGIN_NAME}|has_all_files_access`:
            return { granted: false };
          case `plugin:${ANDROID_PLUGIN_NAME}|notification_permission`:
            return { granted: true };
          case `plugin:${ANDROID_PLUGIN_NAME}|can_schedule_exact`:
            return { granted: false };
          case `plugin:${ANDROID_PLUGIN_NAME}|can_use_full_screen_intent`:
            return { granted: true };
          case `plugin:${ANDROID_PLUGIN_NAME}|request_notification_permission`:
            return { granted: true };
          default:
            return null;
        }
      });

      expect(await getAndroidPermissions()).toEqual({
        allFiles: false,
        notifications: true,
        exactAlarms: false,
        fullScreenIntent: true,
      });

      expect(await requestAndroidPermission('allFiles')).toBeNull();
      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|request_all_files_access`,
        {},
        undefined,
      );

      expect(await requestAndroidPermission('notifications')).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|request_notification_permission`,
        {},
        undefined,
      );

      expect(await requestAndroidPermission('exactAlarms')).toBeNull();
      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|request_exact_alarms`,
        {},
        undefined,
      );

      expect(await requestAndroidPermission('fullScreenIntent')).toBeNull();
      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|request_full_screen_intent`,
        {},
        undefined,
      );
    });

    it('queries battery optimisation exemption and opens Android battery settings via plugin:brulion-android|*', async () => {
      let ignoring = false;
      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case `plugin:${ANDROID_PLUGIN_NAME}|is_ignoring_battery_optimizations`:
            return { granted: ignoring };
          case `plugin:${ANDROID_PLUGIN_NAME}|open_battery_optimization_settings`:
            return null;
          default:
            return null;
        }
      });

      expect(await isAndroidIgnoringBatteryOptimizations()).toBe(false);
      ignoring = true;
      expect(await isAndroidIgnoringBatteryOptimizations()).toBe(true);
      expect(await openAndroidBatteryOptimizationSettings()).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|open_battery_optimization_settings`,
        {},
        undefined,
      );
    });

    it('schedules reminders, takes pending activation, and subscribes to live activations with race-safe cleanup', async () => {
      const harness = installMockTauri((cmd) => {
        if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`) {
          return { scheduled: 2, exact: true };
        }
        if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|take_activation`) {
          return { path: 'page-tauri', line: 5 };
        }
        return undefined;
      });

      const sched = await scheduleAndroidReminders([
        {
          id: 123,
          title: 'Standup',
          body: '',
          at: 1_900_000_000_000,
          alarm: false,
          path: 'page-tauri',
          line: 0,
        },
      ]);
      expect(sched).toEqual({ scheduled: 2, exact: true });
      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`,
        {
          items: [
            {
              id: 123,
              title: 'Standup',
              body: '',
              at: 1_900_000_000_000,
              alarm: false,
              path: 'page-tauri',
              line: 0,
            },
          ],
        },
        undefined,
      );

      expect(await takeAndroidActivation()).toEqual({ path: 'page-tauri', line: 5 });

      harness.invoke.mockResolvedValueOnce({});
      expect(await takeAndroidActivation()).toBeNull();

      const onActivate = vi.fn();
      const unsubscribe = subscribeAndroidActivation(onActivate);
      await flushMicrotasks();

      harness.emitPluginEvent(ANDROID_PLUGIN_NAME, ANDROID_ACTIVATION_EVENT, {
        path: 'page-nocny2',
        line: 12,
      });
      expect(onActivate).toHaveBeenCalledWith({ path: 'page-nocny2', line: 12 });

      unsubscribe();
      await flushMicrotasks();
      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|remove_listener`,
        expect.objectContaining({ event: ANDROID_ACTIVATION_EVENT }),
        undefined,
      );
    });

    it('unregisters Android activation listener if disposed before addPluginListener resolves', async () => {
      let resolveRegister!: () => void;
      const harness = installMockTauri((cmd) => {
        if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|register_listener`) {
          return new Promise<void>((resolve) => {
            resolveRegister = resolve;
          });
        }
        return undefined;
      });

      const onActivate = vi.fn();
      const unsubscribe = subscribeAndroidActivation(onActivate);
      unsubscribe();
      resolveRegister();
      await flushMicrotasks();

      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|remove_listener`,
        expect.objectContaining({ event: ANDROID_ACTIVATION_EVENT }),
        undefined,
      );
    });
  });

  describe('buildAndroidRemindersFromCalendar', () => {
    it('filters past, done, untimed, and non-reminder items and emits deterministic int32 IDs', () => {
      const nowMs = new Date(2026, 11, 7, 10, 0, 0, 0).getTime();
      const items: CalendarItem[] = [
        {
          id: 'rem-past',
          date: '2026-12-07',
          time: '09:30',
          title: 'Already passed',
          kind: 'reminder',
          pageId: 'page-1',
        },
        {
          id: 'rem-exact-now',
          date: '2026-12-07',
          time: '10:00',
          title: 'Exactly now',
          kind: 'reminder',
          pageId: 'page-1',
        },
        {
          id: 'rem-done',
          date: '2026-12-07',
          time: '11:00',
          title: 'Completed reminder',
          kind: 'reminder',
          done: true,
          pageId: 'page-1',
        },
        {
          id: 'rem-no-time',
          date: '2026-12-08',
          title: 'All day reminder',
          kind: 'reminder',
          pageId: 'page-1',
        },
        {
          id: 'evt-future',
          date: '2026-12-07',
          time: '12:00',
          title: 'Plain event',
          kind: 'event',
          pageId: 'page-1',
        },
        {
          id: 'task-future',
          date: '2026-12-07',
          time: '12:30',
          title: 'Plain task',
          kind: 'task',
          pageId: 'page-1',
        },
        {
          id: 'rem-future',
          date: '2026-12-07',
          time: '14:15',
          title: 'Review release notes',
          kind: 'reminder',
          pageId: 'page-tauri',
        },
        {
          id: 'alarm-future',
          date: '2026-12-08',
          time: '07:00',
          title: 'Morning alarm',
          kind: 'alarm',
        },
      ];

      const built1 = buildAndroidRemindersFromCalendar(items, nowMs);
      const built2 = buildAndroidRemindersFromCalendar(items, nowMs);

      expect(built1).toEqual(built2);
      expect(built1).toHaveLength(2);

      const [rem, alarm] = built1;
      expect(rem).toMatchObject({
        title: 'Review release notes',
        body: '',
        at: new Date(2026, 11, 7, 14, 15, 0, 0).getTime(),
        alarm: false,
        path: 'page-tauri',
        line: 0,
      });
      expect(alarm).toMatchObject({
        title: 'Morning alarm',
        body: '',
        at: new Date(2026, 11, 8, 7, 0, 0, 0).getTime(),
        alarm: true,
        path: '',
        line: 0,
      });

      for (const entry of built1) {
        expect(Number.isInteger(entry.id)).toBe(true);
        expect(entry.id).toBeGreaterThanOrEqual(-2_147_483_648);
        expect(entry.id).toBeLessThanOrEqual(2_147_483_647);
      }
      expect(rem!.id).not.toBe(alarm!.id);
    });
  });

  describe('native sync bridge (Nextcloud / WebDAV / Folder)', () => {
    it('returns safe defaults outside Tauri without calling IPC', async () => {
      expect(await getSyncConfig()).toEqual(DEFAULT_SYNC_CONFIG);
      expect(
        await saveSyncConfig({
          provider: 'nextcloud',
          serverUrl: ' https://cloud.example.com ',
          remoteFolder: ' Brulion ',
          username: ' jan ',
          password: 'secret',
          localFolder: '',
          e2eEnabled: true,
          e2ePassphrase: 'correct-horse-battery-staple',
        }),
      ).toEqual({
        provider: 'nextcloud',
        serverUrl: 'https://cloud.example.com',
        remoteFolder: 'Brulion',
        username: 'jan',
        hasPassword: true,
        localFolder: '',
        e2eEnabled: true,
        hasE2ePassphrase: true,
        syncIntervalMinutes: 0,
      });
      expect(
        await saveSyncConfig({
          provider: 'nextcloud',
          serverUrl: 'https://cloud.example.com',
          remoteFolder: 'Brulion',
          username: 'jan',
          password: 'secret',
          clearPassword: true,
          localFolder: '',
          e2eEnabled: false,
          e2ePassphrase: 'ignored',
          clearE2ePassphrase: true,
        }),
      ).toMatchObject({
        hasPassword: false,
        e2eEnabled: false,
        hasE2ePassphrase: false,
      });
      const testRes = await testSyncConnection();
      expect(testRes.ok).toBe(false);
      expect(await runNativeSync()).toMatchObject({ ok: true, state: 'local', provider: 'Local' });
    });

    it('invokes sync_get_config, sync_save_config, sync_test_connection, and sync_run_now on Tauri', async () => {
      const harness = installMockTauri((cmd, args) => {
        switch (cmd) {
          case 'sync_get_config':
            return {
              provider: 'nextcloud',
              serverUrl: 'https://cloud.example.com',
              remoteFolder: 'Brulion',
              username: 'jan',
              hasPassword: true,
              localFolder: '',
              e2eEnabled: true,
              hasE2ePassphrase: true,
            };
          case 'sync_save_config':
            return {
              ...(args.config as Record<string, unknown>),
              hasPassword: true,
              hasE2ePassphrase: !(args.config as { clearE2ePassphrase?: boolean })
                .clearE2ePassphrase,
            };
          case 'sync_test_connection':
            return {
              ok: true,
              message: 'Connection successful',
              resolvedUrl: 'https://cloud.example.com/remote.php/dav/files/jan/Brulion',
            };
          case 'sync_run_now':
            return {
              ok: true,
              state: 'synced',
              provider: 'Nextcloud',
              lastSyncedAt: '21:45',
              uploaded: 2,
              downloaded: 1,
              deleted: 0,
              merged: 1,
              conflicts: 0,
              message: 'Synced (↑2 ↓1 ⇄1 −0)',
              encrypted: true,
              recoveryKey: 'abcd-efgh-ijkl-mnop-qrst-uvwx-yz23-4567-abcd-efgh-ijkl-mnop-qrst',
            };
          default:
            return undefined;
        }
      });

      const cfg = await getSyncConfig();
      expect(cfg).toEqual({
        provider: 'nextcloud',
        serverUrl: 'https://cloud.example.com',
        remoteFolder: 'Brulion',
        username: 'jan',
        hasPassword: true,
        localFolder: '',
        e2eEnabled: true,
        hasE2ePassphrase: true,
        syncIntervalMinutes: 0,
      });
      expect(harness.invoke).toHaveBeenCalledWith('sync_get_config', {}, undefined);

      const draft = {
        provider: 'nextcloud' as const,
        serverUrl: 'https://cloud.example.com',
        remoteFolder: 'Brulion',
        username: 'jan',
        password: 'app-password',
        clearPassword: false,
        localFolder: '',
        e2eEnabled: true,
        e2ePassphrase: 'correct-horse-battery-staple',
        clearE2ePassphrase: false,
      };

      const saved = await saveSyncConfig(draft);
      expect(saved.hasPassword).toBe(true);
      expect(saved.e2eEnabled).toBe(true);
      expect(saved.hasE2ePassphrase).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        'sync_save_config',
        { config: draft },
        undefined,
      );

      const testRes = await testSyncConnection(draft);
      expect(testRes).toEqual({
        ok: true,
        message: 'Connection successful',
        resolvedUrl: 'https://cloud.example.com/remote.php/dav/files/jan/Brulion',
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'sync_test_connection',
        { config: draft },
        undefined,
      );

      const runRes = await runNativeSync();
      expect(runRes).toMatchObject({
        ok: true,
        state: 'synced',
        provider: 'Nextcloud',
        uploaded: 2,
        downloaded: 1,
        merged: 1,
        encrypted: true,
        recoveryKey: 'abcd-efgh-ijkl-mnop-qrst-uvwx-yz23-4567-abcd-efgh-ijkl-mnop-qrst',
      });
      expect(harness.invoke).toHaveBeenCalledWith('sync_run_now', {}, undefined);

      // Connection test errors are returned as structured { ok: false, message }
      harness.invoke.mockRejectedValueOnce('Authentication failed (401)');
      expect(await testSyncConnection()).toEqual({
        ok: false,
        message: 'Authentication failed (401)',
      });
    });
  });

  describe('native AI provider bridge (Anthropic / OpenAI-compatible / Ollama)', () => {
    it('returns safe defaults outside Tauri without calling IPC', async () => {
      expect(await getAiConfig()).toEqual(DEFAULT_AI_CONFIG);
      expect(
        await saveAiConfig({
          provider: 'anthropic',
          baseUrl: ' https://api.anthropic.com/ ',
          model: ' claude-sonnet-4-5 ',
          apiKey: 'sk-ant-test',
          systemPrompt: ' Be concise. ',
        }),
      ).toEqual({
        provider: 'anthropic',
        baseUrl: 'https://api.anthropic.com',
        model: 'claude-sonnet-4-5',
        hasApiKey: true,
        systemPrompt: 'Be concise.',
        effectiveModel: 'claude-sonnet-4-5',
      });
      expect((await testAiConnection()).ok).toBe(false);
      expect(
        await sendNativeAiMessage({
          messages: [{ role: 'user', text: 'Hello' }],
        }),
      ).toMatchObject({ ok: false, text: '', inputTokens: 0, outputTokens: 0 });
    });

    it('invokes ai_get_config, ai_save_config, ai_test_connection, and ai_send_message on Tauri', async () => {
      const harness = installMockTauri((cmd, args) => {
        switch (cmd) {
          case 'ai_get_config':
            return {
              provider: 'anthropic',
              baseUrl: '',
              model: 'claude-sonnet-4-5',
              hasApiKey: true,
              systemPrompt: 'Answer in Polish.',
              effectiveModel: 'claude-sonnet-4-5',
            };
          case 'ai_save_config': {
            const cfg = args.config as Record<string, unknown>;
            return {
              provider: cfg.provider,
              baseUrl: cfg.baseUrl,
              model: cfg.model,
              hasApiKey: true,
              systemPrompt: cfg.systemPrompt,
              effectiveModel: cfg.model || 'claude-opus-5-5',
            };
          }
          case 'ai_test_connection':
            return {
              ok: true,
              message: 'Connected (claude-sonnet-4-5): OK',
              model: 'claude-sonnet-4-5',
            };
          case 'ai_send_message':
            return {
              ok: true,
              text: 'Oto podsumowanie Twojej notatki.',
              model: 'claude-sonnet-4-5',
              inputTokens: 140,
              outputTokens: 32,
            };
          default:
            return undefined;
        }
      });

      const cfg = await getAiConfig();
      expect(cfg).toEqual({
        provider: 'anthropic',
        baseUrl: '',
        model: 'claude-sonnet-4-5',
        hasApiKey: true,
        systemPrompt: 'Answer in Polish.',
        effectiveModel: 'claude-sonnet-4-5',
      });
      expect(harness.invoke).toHaveBeenCalledWith('ai_get_config', {}, undefined);

      // Propagates Tauri invoke errors instead of silently masking them as DEFAULT_AI_CONFIG
      harness.invoke.mockRejectedValueOnce(new Error('Keyring locked: żółć'));
      await expect(getAiConfig()).rejects.toThrow('Keyring locked: żółć');

      const draft = {
        provider: 'anthropic' as const,
        baseUrl: '',
        model: 'claude-sonnet-4-5',
        apiKey: 'sk-ant-test-123',
        clearApiKey: false,
        systemPrompt: 'Answer in Polish.',
      };
      const saved = await saveAiConfig(draft);
      expect(saved.hasApiKey).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith('ai_save_config', { config: draft }, undefined);

      const testRes = await testAiConnection(draft);
      expect(testRes).toEqual({
        ok: true,
        message: 'Connected (claude-sonnet-4-5): OK',
        model: 'claude-sonnet-4-5',
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'ai_test_connection',
        { config: draft },
        undefined,
      );

      const sendArgs = {
        messages: [{ role: 'user' as const, text: 'Streść tę stronę' }],
        activePageId: 'page-tauri',
        mode: 'notes',
      };
      const sendRes = await sendNativeAiMessage(sendArgs);
      expect(sendRes).toEqual({
        ok: true,
        text: 'Oto podsumowanie Twojej notatki.',
        model: 'claude-sonnet-4-5',
        inputTokens: 140,
        outputTokens: 32,
        error: undefined,
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'ai_send_message',
        { args: sendArgs },
        undefined,
      );

      harness.invoke.mockRejectedValueOnce('the API key was refused (HTTP 401)');
      expect(await testAiConnection()).toEqual({
        ok: false,
        message: 'the API key was refused (HTTP 401)',
      });

      harness.invoke.mockRejectedValueOnce('no connection: connection refused');
      expect(await sendNativeAiMessage(sendArgs)).toMatchObject({
        ok: false,
        error: 'no connection: connection refused',
      });
    });
  });
});

describe('appStore native bridge lifecycle', () => {
  it('registers desktop quit handshake without overwriting Rust close_to_tray on bootstrap', async () => {
    const harness = installMockTauri();
    const client = new BrulionClient(createPlatformMockTransport('linux'));

    await useAppStore.getState().bootstrap(client);
    await flushMicrotasks();

    expect(harness.invoke).not.toHaveBeenCalledWith('set_close_to_tray', expect.anything(), undefined);

    harness.emitEvent(QUIT_REQUESTED_EVENT);
    await flushMicrotasks();
    expect(harness.invoke).toHaveBeenCalledWith('quit_app', {}, undefined);

    useAppStore.getState().dispose();
    await flushMicrotasks();
    expect(harness.invoke).toHaveBeenCalledWith(
      'plugin:event|unlisten',
      expect.objectContaining({ event: QUIT_REQUESTED_EVENT }),
      undefined,
    );
  });

  it('wires Android activation navigation (with jump line) and reminder syncing on bootstrap and refreshCoreData without clobbering on loadCalendar', async () => {
    let takeCount = 0;
    const harness = installMockTauri((cmd) => {
      if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|take_activation`) {
        takeCount += 1;
        return takeCount === 1 ? { path: 'page-tauri', line: 3 } : {};
      }
      if (cmd === `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`) {
        return { scheduled: 1, exact: true };
      }
      return undefined;
    });

    const client = new BrulionClient(createPlatformMockTransport('android'));
    await useAppStore.getState().bootstrap(client);
    await flushMicrotasks();

    expect(useAppStore.getState().activeDestination).toBe('page');
    expect(useAppStore.getState().activePageId).toBe('page-tauri');
    expect(useAppStore.getState().pendingJumpLine).toEqual({ pageId: 'page-tauri', line: 3 });

    const scheduleCallsAfterBoot = harness.invoke.mock.calls.filter(
      ([cmd]) => cmd === `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`,
    ).length;
    expect(scheduleCallsAfterBoot).toBeGreaterThanOrEqual(1);

    // Live activation navigates to another page and updates pendingJumpLine
    harness.emitPluginEvent(ANDROID_PLUGIN_NAME, ANDROID_ACTIVATION_EVENT, {
      path: 'page-nocny2',
      line: 1,
    });
    await flushMicrotasks();
    expect(useAppStore.getState().activePageId).toBe('page-nocny2');
    expect(useAppStore.getState().pendingJumpLine).toEqual({ pageId: 'page-nocny2', line: 1 });

    // refreshCoreData re-syncs reminders from today..+90 days
    await useAppStore.getState().refreshCoreData();
    const scheduleCallsAfterRefresh = harness.invoke.mock.calls.filter(
      ([cmd]) => cmd === `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`,
    ).length;
    expect(scheduleCallsAfterRefresh).toBeGreaterThan(scheduleCallsAfterBoot);

    // Browsing an arbitrary calendar month must NOT overwrite Android reminders
    await useAppStore.getState().loadCalendar('2026-12-01', '2026-12-31', 'month');
    const scheduleCallsAfterCalendar = harness.invoke.mock.calls.filter(
      ([cmd]) => cmd === `plugin:${ANDROID_PLUGIN_NAME}|schedule_reminders`,
    ).length;
    expect(scheduleCallsAfterCalendar).toBe(scheduleCallsAfterRefresh);
  });

  it('routes appStore.triggerSync() to sync_run_now when remote provider is configured and to sync.trigger when local', async () => {
    let activeProvider: 'local' | 'nextcloud' = 'nextcloud';
    const harness = installMockTauri((cmd) => {
      if (cmd === 'sync_get_config') {
        return {
          provider: activeProvider,
          serverUrl: activeProvider === 'nextcloud' ? 'https://cloud.example.com' : '',
          remoteFolder: 'Brulion',
          username: 'jan',
          hasPassword: activeProvider === 'nextcloud',
          localFolder: '',
        };
      }
      if (cmd === 'sync_run_now') {
        return {
          ok: true,
          state: 'synced',
          provider: 'Nextcloud',
          lastSyncedAt: '22:10',
          uploaded: 3,
          downloaded: 1,
          deleted: 0,
          merged: 1,
          conflicts: 0,
          message: 'Synced',
        };
      }
      return undefined;
    });

    const baseTransport = createPlatformMockTransport('linux');
    const rpcCalls: string[] = [];
    const spyTransport: RpcTransport = {
      kind: 'tauri',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        rpcCalls.push(method);
        return baseTransport.call(method, params);
      },
      subscribe(listener) {
        return baseTransport.subscribe(listener);
      },
    };

    const client = new BrulionClient(spyTransport);
    await useAppStore.getState().bootstrap(client);
    rpcCalls.length = 0;

    // With Nextcloud configured -> calls sync_run_now (NOT sync.trigger), refreshes data, pushes toast
    await useAppStore.getState().triggerSync();
    expect(harness.invoke).toHaveBeenCalledWith('sync_run_now', {}, undefined);
    expect(rpcCalls).not.toContain('sync.trigger');
    expect(rpcCalls).toContain('tree.list');
    expect(rpcCalls).toContain('conflicts.list');
    expect(useAppStore.getState().syncStatus).toEqual({
      state: 'synced',
      provider: 'Nextcloud',
      lastSyncedAt: '22:10',
      conflictCount: 0,
    });
    expect(useAppStore.getState().toasts.at(-1)?.tone).toBe('success');

    // Switch back to Local -> routes to sync.trigger RPC, does NOT invoke sync_run_now again
    activeProvider = 'local';
    rpcCalls.length = 0;
    const syncRunCallsBefore = harness.invoke.mock.calls.filter(
      ([cmd]) => cmd === 'sync_run_now',
    ).length;

    await useAppStore.getState().triggerSync();
    expect(rpcCalls).toContain('sync.trigger');
    const syncRunCallsAfter = harness.invoke.mock.calls.filter(
      ([cmd]) => cmd === 'sync_run_now',
    ).length;
    expect(syncRunCallsAfter).toBe(syncRunCallsBefore);
  });

  it('routes appStore.sendAgentMessage() to ai_send_message when AI provider is enabled and to agents.send when disabled', async () => {
    let aiProvider: 'none' | 'anthropic' = 'anthropic';
    let nextSendOk = true;
    const harness = installMockTauri((cmd) => {
      if (cmd === 'ai_get_config') {
        return {
          provider: aiProvider,
          baseUrl: '',
          model: aiProvider === 'anthropic' ? 'claude-sonnet-4-5' : '',
          hasApiKey: aiProvider === 'anthropic',
          systemPrompt: '',
          effectiveModel: aiProvider === 'anthropic' ? 'claude-sonnet-4-5' : '',
        };
      }
      if (cmd === 'ai_send_message') {
        if (nextSendOk) {
          return {
            ok: true,
            text: 'Real Claude answer for your note.',
            model: 'claude-sonnet-4-5',
            inputTokens: 88,
            outputTokens: 21,
          };
        }
        return {
          ok: false,
          text: '',
          model: 'claude-sonnet-4-5',
          inputTokens: 0,
          outputTokens: 0,
          error: 'the API key was refused (HTTP 401)',
        };
      }
      return undefined;
    });

    const baseTransport = createPlatformMockTransport('linux');
    const rpcCalls: string[] = [];
    const spyTransport: RpcTransport = {
      kind: 'tauri',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        rpcCalls.push(method);
        return baseTransport.call(method, params);
      },
      subscribe(listener) {
        return baseTransport.subscribe(listener);
      },
    };

    const client = new BrulionClient(spyTransport);
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().openPage('page-tauri');
    const existingThreadId = useAppStore.getState().agentThreads[0]!.id;
    rpcCalls.length = 0;

    // Configured Anthropic -> calls ai_send_message with thread history & activePageId, NOT agents.send
    await useAppStore.getState().sendAgentMessage({
      threadId: existingThreadId,
      message: 'Explain the architecture',
      mode: 'notes',
    });

    expect(rpcCalls).not.toContain('agents.send');
    expect(harness.invoke).toHaveBeenCalledWith(
      'ai_send_message',
      {
        args: expect.objectContaining({
          activePageId: 'page-tauri',
          mode: 'notes',
          messages: expect.arrayContaining([
            { role: 'user', text: 'Explain the architecture' },
          ]),
        }),
      },
      undefined,
    );
    const updatedThread = useAppStore
      .getState()
      .agentThreads.find((th) => th.id === existingThreadId)!;
    expect(updatedThread.state).toBe('idle');
    expect(updatedThread.messages.at(-1)?.role).toBe('assistant');
    expect(updatedThread.messages.at(-1)?.text).toBe('Real Claude answer for your note.');
    expect(updatedThread.messages.at(-1)?.workLog).toContain('claude-sonnet-4-5');
    expect(updatedThread.messages.at(-1)?.workLog).toContain('88 in / 21 out');

    // Provider error -> appends error reply, marks thread failed, pushes danger toast
    nextSendOk = false;
    await useAppStore.getState().sendAgentMessage({
      threadId: existingThreadId,
      message: 'Retry question',
      mode: 'notes',
    });
    const failedThread = useAppStore
      .getState()
      .agentThreads.find((th) => th.id === existingThreadId)!;
    expect(failedThread.state).toBe('failed');
    expect(failedThread.messages.at(-1)?.text).toContain('HTTP 401');
    expect(useAppStore.getState().toasts.at(-1)?.tone).toBe('danger');

    // Disabled AI provider -> falls back to agents.send RPC
    aiProvider = 'none';
    rpcCalls.length = 0;
    const aiSendCallsBefore = harness.invoke.mock.calls.filter(
      ([cmd]) => cmd === 'ai_send_message',
    ).length;

    await useAppStore.getState().sendAgentMessage({
      threadId: existingThreadId,
      message: 'Local agent ping',
      mode: 'notes',
    });
    expect(rpcCalls).toContain('agents.send');
    const aiSendCallsAfter = harness.invoke.mock.calls.filter(
      ([cmd]) => cmd === 'ai_send_message',
    ).length;
    expect(aiSendCallsAfter).toBe(aiSendCallsBefore);
  });

  describe('native IO & Static Site Publishing bridge', () => {
    it('returns safe fallbacks or throws descriptive errors outside Tauri', async () => {
      expect(await pickImportFile({ extensions: ['*.enex', '*.zip'] })).toBeNull();
      expect(await openExternalPath('/tmp/exports')).toBe(false);
      expect(await ioListCapabilities()).toEqual({ importers: [], exporters: [] });
      await expect(
        ioRunImport({ importerId: 'markdown', sourcePath: '/tmp/notes' }),
      ).rejects.toThrow(/desktop or Android/i);
      await expect(
        ioRunExport({ exporterId: 'markdown-zip', destinationPath: '/tmp/out' }),
      ).rejects.toThrow(/desktop or Android/i);
      await expect(
        publishPreview({ scope: 'vault', siteTitle: 'Site', includeAttachments: true }),
      ).rejects.toThrow(/desktop or Android/i);
      await expect(
        publishToFolder({
          destinationDir: '/tmp/site',
          scope: 'vault',
          siteTitle: 'Site',
          includeAttachments: true,
        }),
      ).rejects.toThrow(/desktop or Android/i);
    });

    it('invokes file picker with normalized extension filters and openExternalPath via opener plugin', async () => {
      const harness = installMockTauri((cmd) => {
        if (cmd === 'plugin:dialog|open') {
          return '/home/jan/export.enex';
        }
        return undefined;
      });

      const picked = await pickImportFile({
        defaultPath: '/home/jan',
        title: 'Choose import file',
        extensions: ['*.enex', 'NoteStore.sqlite', '*.ZIP'],
        filterName: 'Evernote',
      });
      expect(picked).toBe('/home/jan/export.enex');
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:dialog|open',
        {
          options: {
            directory: false,
            multiple: false,
            defaultPath: '/home/jan',
            title: 'Choose import file',
            filters: [{ name: 'Evernote', extensions: ['enex', 'sqlite', 'zip'] }],
          },
        },
        undefined,
      );

      expect(await openExternalPath('/home/jan/exports/site')).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:opener|reveal_item_in_dir',
        { paths: ['/home/jan/exports/site'] },
        undefined,
      );

      // Falls back to open_path when reveal_item_in_dir rejects
      harness.invoke.mockRejectedValueOnce(new Error('unsupported'));
      expect(await openExternalPath('/home/jan/exports/index.html')).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:opener|open_path',
        { path: '/home/jan/exports/index.html' },
        undefined,
      );
    });

    it('invokes io_list_capabilities, io_run_import, io_run_export, publish_preview, and publish_to_folder on Tauri', async () => {
      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'io_list_capabilities':
            return {
              importers: [
                {
                  id: 'obsidian',
                  name: 'Obsidian',
                  description: 'Import Obsidian vault',
                  extensions: ['*.zip', '*.md'],
                  acceptsDirectory: true,
                  acceptsFile: true,
                },
                {
                  id: 'csv',
                  name: 'CSV',
                  description: 'Import CSV',
                  extensions: ['*.csv'],
                  acceptsDirectory: true,
                  acceptsFile: true,
                },
              ],
              exporters: [
                {
                  id: 'markdown-zip',
                  name: 'Markdown (ZIP)',
                  description: 'Plain Markdown ZIP',
                  defaultExtension: '.zip',
                  producesDirectory: false,
                },
                {
                  id: 'paper-html',
                  name: 'Paper / Print HTML',
                  description: 'Print-ready Paper HTML',
                  defaultExtension: '.html',
                  producesDirectory: false,
                },
              ],
            };
          case 'io_run_import':
            return {
              importerId: 'obsidian',
              importedPages: 12,
              importedAssets: 4,
              skipped: 1,
              warnings: ['Renamed duplicate page'],
              targetFolder: 'Imported/Obsidian',
            };
          case 'io_run_export':
            return {
              exporterId: 'markdown-zip',
              filesWritten: 1,
              totalBytes: 24_576,
              outputPath: '/home/jan/exports/Brulion-2026-12-07.zip',
              warnings: [],
            };
          case 'publish_preview':
            return {
              pageCount: 8,
              assetCount: 3,
              totalBytes: 120_400,
              excludedCount: 2,
              samplePaths: ['index.html', 'style.css', 'Notes/Plan.html'],
            };
          case 'publish_to_folder':
            return {
              filesWritten: 11,
              totalBytes: 134_200,
              protected: true,
              outputPath: '/home/jan/public-site',
              indexPath: '/home/jan/public-site/index.html',
              excludedCount: 2,
            };
          default:
            return undefined;
        }
      });

      const caps = await ioListCapabilities();
      expect(caps.importers).toHaveLength(2);
      expect(caps.exporters).toHaveLength(2);
      expect(harness.invoke).toHaveBeenCalledWith('io_list_capabilities', {}, undefined);

      const impRes = await ioRunImport({
        importerId: 'obsidian',
        sourcePath: '/home/jan/ObsidianVault',
        targetFolder: 'Imported/Obsidian',
      });
      expect(impRes).toEqual({
        importerId: 'obsidian',
        importedPages: 12,
        importedAssets: 4,
        skipped: 1,
        warnings: ['Renamed duplicate page'],
        targetFolder: 'Imported/Obsidian',
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'io_run_import',
        {
          request: {
            importerId: 'obsidian',
            sourcePath: '/home/jan/ObsidianVault',
            targetFolder: 'Imported/Obsidian',
          },
        },
        undefined,
      );

      const expRes = await ioRunExport({
        exporterId: 'markdown-zip',
        destinationPath: '/home/jan/exports',
        pageIds: ['Notes/Plan.md'],
      });
      expect(expRes).toEqual({
        exporterId: 'markdown-zip',
        filesWritten: 1,
        totalBytes: 24_576,
        outputPath: '/home/jan/exports/Brulion-2026-12-07.zip',
        warnings: [],
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'io_run_export',
        {
          request: {
            exporterId: 'markdown-zip',
            destinationPath: '/home/jan/exports',
            pageIds: ['Notes/Plan.md'],
          },
        },
        undefined,
      );

      const previewRes = await publishPreview({
        scope: 'tag',
        tag: 'blog',
        siteTitle: 'Garden',
        includeAttachments: true,
      });
      expect(previewRes).toEqual({
        pageCount: 8,
        assetCount: 3,
        totalBytes: 120_400,
        excludedCount: 2,
        samplePaths: ['index.html', 'style.css', 'Notes/Plan.html'],
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'publish_preview',
        {
          request: {
            scope: 'tag',
            tag: 'blog',
            siteTitle: 'Garden',
            includeAttachments: true,
          },
        },
        undefined,
      );

      const pubRes = await publishToFolder({
        destinationDir: '/home/jan/public-site',
        scope: 'vault',
        siteTitle: 'Garden',
        includeAttachments: true,
        password: 'site-password-secret',
        passwordHint: 'Ask Jan',
      });
      expect(pubRes).toEqual({
        filesWritten: 11,
        totalBytes: 134_200,
        protected: true,
        outputPath: '/home/jan/public-site',
        indexPath: '/home/jan/public-site/index.html',
        excludedCount: 2,
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'publish_to_folder',
        {
          request: {
            destinationDir: '/home/jan/public-site',
            scope: 'vault',
            siteTitle: 'Garden',
            includeAttachments: true,
            password: 'site-password-secret',
            passwordHint: 'Ask Jan',
          },
        },
        undefined,
      );
    });
  });

  describe('Wave 11A integrations bridge (GitHub/GitLab/Forgejo, CalDAV & Syncthing)', () => {
    it('returns safe defaults outside Tauri without calling IPC', async () => {
      expect(await githubGetConfig()).toEqual(DEFAULT_GITHUB_CONFIG);
      expect(
        await githubSaveConfig({
          hostKind: 'forgejo',
          apiBaseUrl: 'https://codeberg.org/',
          owner: 'jan',
          repo: 'notatki',
          branch: 'main',
          subdir: 'notes',
          token: 'secret-token',
        }),
      ).toMatchObject({
        hostKind: 'forgejo',
        apiBaseUrl: 'https://codeberg.org',
        owner: 'jan',
        repo: 'notatki',
        hasToken: true,
      });
      expect((await githubTestConnection()).ok).toBe(false);
      expect((await githubSyncNow('pull')).ok).toBe(false);

      expect(await caldavGetConfig()).toEqual(DEFAULT_CALDAV_CONFIG);
      expect(
        await caldavSaveConfig({
          enabled: true,
          serverUrl: 'https://dav.example.org',
          username: 'jan',
          password: 'secret',
          calendarUrl: 'https://dav.example.org/calendars/jan/home/',
          taskListUrl: '',
          icsFeedUrls: [' https://example.org/work.ics ', ''],
          syncTasksBidirectional: true,
        }),
      ).toMatchObject({
        enabled: true,
        hasPassword: true,
        icsFeedUrls: ['https://example.org/work.ics'],
        syncTasksBidirectional: true,
      });
      expect((await caldavTestConnection()).ok).toBe(false);
      expect((await caldavSyncNow()).ok).toBe(false);
      expect(await caldavListEvents('2026-12-01', '2026-12-31')).toEqual({
        events: [],
        calendars: [],
      });
      expect(
        (
          await caldavCreateEvent({
            calendarId: 'c1',
            title: 'Standup',
            date: '2026-12-09',
            allDay: false,
            startTime: '09:00',
            endTime: '09:30',
          })
        ).ok,
      ).toBe(false);
      expect(
        (
          await caldavUpdateEvent({
            calendarId: 'c1',
            uid: 'u1',
            title: 'Standup',
            date: '2026-12-09',
            allDay: false,
          })
        ).ok,
      ).toBe(false);
      expect((await caldavDeleteEvent({ calendarId: 'c1', uid: 'u1' })).ok).toBe(false);
      expect(
        (await caldavRsvpEvent({ calendarId: 'c1', uid: 'u1', status: 'accepted' })).ok,
      ).toBe(false);

      expect(await syncthingGetConfig()).toEqual(DEFAULT_SYNCTHING_CONFIG);
      expect(
        await syncthingSaveConfig({
          apiUrl: 'http://127.0.0.1:8384/',
          apiKey: 'st-key',
          folderId: 'brulion-1',
        }),
      ).toMatchObject({
        apiUrl: 'http://127.0.0.1:8384',
        folderId: 'brulion-1',
        hasApiKey: true,
      });
      expect((await syncthingStatus()).ok).toBe(false);
      await expect(syncthingWriteStignore(false)).rejects.toThrow();
    });

    it('invokes all 13 GitHub/CalDAV/Syncthing Tauri commands with expected payloads', async () => {
      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'github_get_config':
            return {
              hostKind: 'gitlab',
              apiBaseUrl: 'https://gitlab.example.com',
              owner: 'team/notes',
              repo: 'vault',
              branch: 'main',
              subdir: 'docs',
              hasToken: true,
              autoPullOnOpen: true,
              commitAuthorName: 'Jan',
              commitAuthorEmail: 'jan@example.com',
              lastSyncedAt: '14:15',
              lastCommitSha: 'abcdef123456',
            };
          case 'github_save_config':
            return {
              hostKind: 'forgejo',
              apiBaseUrl: 'https://codeberg.org',
              owner: 'jan',
              repo: 'notes',
              branch: 'main',
              subdir: '',
              hasToken: true,
              autoPullOnOpen: false,
              commitAuthorName: '',
              commitAuthorEmail: '',
              lastSyncedAt: '',
              lastCommitSha: '',
            };
          case 'github_test_connection':
            return {
              ok: true,
              message: 'Connected to jan/notes (main @ abcdef12)',
              defaultBranch: 'main',
              headSha: 'abcdef1234567890',
            };
          case 'github_sync_now':
            return {
              ok: true,
              pulledFiles: 3,
              pushedFiles: 2,
              headSha: 'fedcba0987654321',
              conflicts: [],
              message: 'Synced (↓3 ↑2)',
            };
          case 'caldav_get_config':
            return {
              enabled: true,
              serverUrl: 'https://dav.example.org',
              username: 'jan',
              hasPassword: true,
              calendarUrl: 'https://dav.example.org/calendars/jan/home/',
              taskListUrl: 'https://dav.example.org/calendars/jan/tasks/',
              icsFeedUrls: ['https://example.org/holidays.ics'],
              syncTasksBidirectional: true,
              lastSyncedAt: '14:20',
            };
          case 'caldav_save_config':
            return {
              enabled: true,
              serverUrl: 'https://dav.example.org',
              username: 'jan',
              hasPassword: true,
              calendarUrl: 'https://dav.example.org/calendars/jan/home/',
              taskListUrl: 'https://dav.example.org/calendars/jan/tasks/',
              icsFeedUrls: ['https://example.org/holidays.ics'],
              syncTasksBidirectional: true,
              lastSyncedAt: '14:20',
            };
          case 'caldav_test_connection':
            return {
              ok: true,
              message: 'Connected — discovered 2 calendar(s)',
              calendars: [
                {
                  url: 'https://dav.example.org/calendars/jan/home/',
                  displayName: 'Personal',
                  supportsEvents: true,
                  supportsTasks: false,
                },
                {
                  url: 'https://dav.example.org/calendars/jan/tasks/',
                  displayName: 'Tasks',
                  supportsEvents: false,
                  supportsTasks: true,
                },
              ],
            };
          case 'caldav_sync_now':
            return {
              ok: true,
              eventsSynced: 12,
              tasksPulled: 2,
              tasksPushed: 1,
              message: 'Synced 12 events, tasks ↓2 ↑1',
            };
          case 'caldav_list_events':
            return {
              events: [
                {
                  id: 'c-events:uid-1:2026-12-07:09:30',
                  title: 'Design Review',
                  date: '2026-12-07',
                  startTime: '09:30',
                  endTime: '10:30',
                  allDay: false,
                  calendarName: 'Personal',
                  location: 'Studio',
                  description: 'Review Wave 11A',
                },
              ],
            };
          case 'syncthing_get_config':
            return {
              apiUrl: 'http://127.0.0.1:8384',
              folderId: 'brulion-1',
              hasApiKey: true,
              hasStignore: false,
            };
          case 'syncthing_save_config':
            return {
              apiUrl: 'http://127.0.0.1:8384',
              folderId: 'brulion-1',
              hasApiKey: true,
              hasStignore: false,
            };
          case 'syncthing_status':
            return {
              ok: true,
              state: 'idle',
              folderId: 'brulion-1',
              folderLabel: 'Brulion Vault',
              completionPercent: 100,
              needFiles: 0,
              globalFiles: 120,
              needBytes: 0,
              globalBytes: 512_000,
              connectedDevices: 2,
              errors: 0,
              message: "Folder 'brulion-1': idle (100.0% in sync, 2 connected peer(s))",
            };
          case 'syncthing_write_stignore':
            return {
              written: true,
              path: '/vault/.stignore',
              alreadyExisted: false,
            };
          default:
            return undefined;
        }
      });

      const ghCfg = await githubGetConfig();
      expect(ghCfg.hostKind).toBe('gitlab');
      expect(ghCfg.hasToken).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith('github_get_config', {}, undefined);

      await githubSaveConfig({
        hostKind: 'forgejo',
        apiBaseUrl: 'https://codeberg.org',
        owner: 'jan',
        repo: 'notes',
        branch: 'main',
        subdir: '',
        token: 'cb-token',
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'github_save_config',
        {
          config: {
            hostKind: 'forgejo',
            apiBaseUrl: 'https://codeberg.org',
            owner: 'jan',
            repo: 'notes',
            branch: 'main',
            subdir: '',
            token: 'cb-token',
          },
        },
        undefined,
      );

      const ghTest = await githubTestConnection();
      expect(ghTest).toMatchObject({ ok: true, defaultBranch: 'main', headSha: 'abcdef1234567890' });
      expect(harness.invoke).toHaveBeenCalledWith('github_test_connection', {}, undefined);

      const ghSync = await githubSyncNow('sync', 'Sync from Brulion');
      expect(ghSync).toMatchObject({ ok: true, pulledFiles: 3, pushedFiles: 2 });
      expect(harness.invoke).toHaveBeenCalledWith(
        'github_sync_now',
        { mode: 'sync', commitMessage: 'Sync from Brulion' },
        undefined,
      );

      const calCfg = await caldavGetConfig();
      expect(calCfg.syncTasksBidirectional).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith('caldav_get_config', {}, undefined);

      await caldavSaveConfig({
        enabled: true,
        serverUrl: 'https://dav.example.org',
        username: 'jan',
        password: 'pw',
        calendarUrl: 'https://dav.example.org/calendars/jan/home/',
        taskListUrl: 'https://dav.example.org/calendars/jan/tasks/',
        icsFeedUrls: ['https://example.org/holidays.ics'],
        syncTasksBidirectional: true,
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'caldav_save_config',
        expect.objectContaining({
          config: expect.objectContaining({ serverUrl: 'https://dav.example.org' }),
        }),
        undefined,
      );

      const calTest = await caldavTestConnection();
      expect(calTest.ok).toBe(true);
      expect(calTest.calendars).toHaveLength(2);
      expect(harness.invoke).toHaveBeenCalledWith('caldav_test_connection', {}, undefined);

      const calSync = await caldavSyncNow();
      // A native side from before `tasksSynced` / `failedSources` sent the counts only: tasks moved
      // when a count is not 0, and no source failed.
      expect(calSync).toMatchObject({
        ok: true,
        eventsSynced: 12,
        tasksPulled: 2,
        tasksPushed: 1,
        tasksSynced: true,
        failedSources: 0,
      });
      expect(harness.invoke).toHaveBeenCalledWith('caldav_sync_now', {}, undefined);

      const calEvents = await caldavListEvents('2026-12-01', '2026-12-31');
      expect(calEvents.events).toHaveLength(1);
      expect(calEvents.events[0]!.title).toBe('Design Review');
      expect(harness.invoke).toHaveBeenCalledWith(
        'caldav_list_events',
        { fromDate: '2026-12-01', toDate: '2026-12-31' },
        undefined,
      );

      const stCfg = await syncthingGetConfig();
      expect(stCfg.hasApiKey).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith('syncthing_get_config', {}, undefined);

      await syncthingSaveConfig({
        apiUrl: 'http://127.0.0.1:8384',
        apiKey: 'st-secret',
        folderId: 'brulion-1',
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'syncthing_save_config',
        {
          config: {
            apiUrl: 'http://127.0.0.1:8384',
            apiKey: 'st-secret',
            folderId: 'brulion-1',
          },
        },
        undefined,
      );

      const stStat = await syncthingStatus();
      expect(stStat).toMatchObject({
        ok: true,
        state: 'idle',
        completionPercent: 100,
        globalFiles: 120,
        connectedDevices: 2,
      });
      expect(harness.invoke).toHaveBeenCalledWith('syncthing_status', {}, undefined);

      const stWrite = await syncthingWriteStignore(true);
      expect(stWrite).toEqual({
        written: true,
        path: '/vault/.stignore',
        alreadyExisted: false,
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'syncthing_write_stignore',
        { overwrite: true },
        undefined,
      );
    });
  });

  describe('Wave 11B: scheduled AI & webhook automation bridge', () => {
    it('returns safe fallbacks outside Tauri without calling IPC', async () => {
      expect(await scheduleList()).toEqual({ rules: [], dueCount: 0 });
      expect(await scheduleCheckDue()).toEqual({ dueIds: [], rules: [] });
      expect(await scheduleDelete('s-1')).toEqual({ ok: false });
      expect(await scheduleRunNow('s-1')).toMatchObject({ ok: false, outputPagePath: '' });
      await expect(
        scheduleSave({
          name: 'Daily',
          enabled: true,
          prompt: 'Summarize',
          kind: 'daily',
          hour: 9,
          minute: 0,
          weekday: 1,
          dayOfMonth: 1,
          intervalMinutes: 60,
          targetMode: 'journal',
          targetPageTitle: '',
        }),
      ).rejects.toThrow(/desktop or Android/);

      expect(await webhookList()).toEqual(DEFAULT_WEBHOOK_LIST);
      expect(await webhookDelete('wh-1')).toEqual({ ok: false });
      expect(await webhookTestTrigger('wh-1', '{"ping":true}')).toMatchObject({
        ok: false,
        statusCode: 0,
      });
      await expect(
        webhookSave({
          name: 'Hook',
          enabled: true,
          prompt: '',
          targetMode: 'journal',
          targetPageTitle: '',
          minIntervalSeconds: 60,
        }),
      ).rejects.toThrow(/desktop or Android/);
      await expect(webhookSetListener(true, DEFAULT_WEBHOOK_PORT)).rejects.toThrow(
        /desktop or Android/,
      );
    });

    it('invokes all 10 schedule_* and webhook_* commands with exact Tauri IPC contracts', async () => {
      const sampleRule = {
        id: 'sched_abc123',
        name: 'Morning Brief',
        enabled: true,
        prompt: 'Summarize priorities',
        kind: 'daily',
        hour: 8,
        minute: 30,
        weekday: 1,
        dayOfMonth: 1,
        intervalMinutes: 60,
        targetMode: 'journal',
        targetPageTitle: '',
        nextRunAt: '2026-12-08 08:30',
        isDue: true,
        lastRunAt: '',
        lastStatus: '',
        lastError: '',
      };

      const sampleHook = {
        id: 'wh_xyz789',
        name: 'CI Alerts',
        enabled: true,
        maskedToken: 'Xk3d…',
        endpointPreview: 'http://127.0.0.1:39481/hooks/Xk3d…',
        prompt: 'Record build status',
        targetMode: 'page',
        targetPageTitle: 'CI Log',
        minIntervalSeconds: 60,
        lastTriggeredAt: '2026-12-08 10:00',
        triggerCount: 1,
        lastStatus: 'ok',
      };

      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'schedule_list':
            return { rules: [sampleRule], dueCount: 1 };
          case 'schedule_save':
            return sampleRule;
          case 'schedule_delete':
            return { ok: true };
          case 'schedule_run_now':
            return {
              ok: true,
              outputPagePath: 'journals/2026-12-08.md',
              replyPreview: 'Top priorities ready.',
              message: 'Saved scheduled AI response to journals/2026-12-08.md',
            };
          case 'schedule_check_due':
            return { dueIds: ['sched_abc123'], rules: [sampleRule] };
          case 'webhook_list':
            return {
              listenerEnabled: true,
              listenerRunning: true,
              listenPort: 39481,
              baseUrl: 'http://127.0.0.1:39481',
              hooks: [sampleHook],
            };
          case 'webhook_save':
            return {
              rule: sampleHook,
              createdToken: 'Xk3dAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA',
              endpointUrl:
                'http://127.0.0.1:39481/hooks/Xk3dAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA',
            };
          case 'webhook_delete':
            return { ok: true };
          case 'webhook_set_listener':
            return {
              listenerEnabled: true,
              listenerRunning: true,
              listenPort: 39500,
              baseUrl: 'http://127.0.0.1:39500',
              hooks: [sampleHook],
            };
          case 'webhook_test_trigger':
            return {
              ok: true,
              statusCode: 200,
              outputPagePath: 'CI Log.md',
              bodyKind: 'json',
              preview: 'Webhook captured',
              message: 'Webhook processed and saved to CI Log.md',
            };
          default:
            return undefined;
        }
      });

      const list = await scheduleList();
      expect(list.dueCount).toBe(1);
      expect(list.rules[0]!.nextRunAt).toBe('2026-12-08 08:30');
      expect(harness.invoke).toHaveBeenCalledWith('schedule_list', {}, undefined);

      const savedRule = await scheduleSave({
        name: 'Morning Brief',
        enabled: true,
        prompt: 'Summarize priorities',
        kind: 'daily',
        hour: 8,
        minute: 30,
        weekday: 1,
        dayOfMonth: 1,
        intervalMinutes: 60,
        targetMode: 'journal',
        targetPageTitle: '',
      });
      expect(savedRule.id).toBe('sched_abc123');
      expect(harness.invoke).toHaveBeenCalledWith(
        'schedule_save',
        expect.objectContaining({ rule: expect.objectContaining({ name: 'Morning Brief' }) }),
        undefined,
      );

      const runRes = await scheduleRunNow('sched_abc123');
      expect(runRes).toMatchObject({ ok: true, outputPagePath: 'journals/2026-12-08.md' });
      expect(harness.invoke).toHaveBeenCalledWith(
        'schedule_run_now',
        { id: 'sched_abc123' },
        undefined,
      );

      const dueRes = await scheduleCheckDue();
      expect(dueRes.dueIds).toEqual(['sched_abc123']);
      expect(harness.invoke).toHaveBeenCalledWith('schedule_check_due', {}, undefined);

      const delRule = await scheduleDelete('sched_abc123');
      expect(delRule).toEqual({ ok: true });
      expect(harness.invoke).toHaveBeenCalledWith(
        'schedule_delete',
        { id: 'sched_abc123' },
        undefined,
      );

      const whList = await webhookList();
      expect(whList.listenerRunning).toBe(true);
      expect(whList.hooks[0]!.maskedToken).toBe('Xk3d…');
      expect(harness.invoke).toHaveBeenCalledWith('webhook_list', {}, undefined);

      const whSaved = await webhookSave({
        name: 'CI Alerts',
        enabled: true,
        prompt: 'Record build status',
        targetMode: 'page',
        targetPageTitle: 'CI Log',
        minIntervalSeconds: 60,
      });
      expect(whSaved.createdToken).toBe('Xk3dAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA');
      expect(whSaved.endpointUrl).toContain('http://127.0.0.1:39481/hooks/Xk3d');
      expect(harness.invoke).toHaveBeenCalledWith(
        'webhook_save',
        expect.objectContaining({ input: expect.objectContaining({ name: 'CI Alerts' }) }),
        undefined,
      );

      const whListener = await webhookSetListener(true, 39500);
      expect(whListener.listenPort).toBe(39500);
      expect(harness.invoke).toHaveBeenCalledWith(
        'webhook_set_listener',
        { enabled: true, port: 39500 },
        undefined,
      );

      const whTrigger = await webhookTestTrigger('wh_xyz789', '{"ok":true}', 'application/json');
      expect(whTrigger).toMatchObject({ ok: true, statusCode: 200, outputPagePath: 'CI Log.md' });
      expect(harness.invoke).toHaveBeenCalledWith(
        'webhook_test_trigger',
        { id: 'wh_xyz789', payload: '{"ok":true}', contentType: 'application/json' },
        undefined,
      );

      const whDel = await webhookDelete('wh_xyz789');
      expect(whDel).toEqual({ ok: true });
      expect(harness.invoke).toHaveBeenCalledWith('webhook_delete', { id: 'wh_xyz789' }, undefined);
    });
  });

  describe('Wave 10: Live Luau Extensions VM & Exercise Catalog bridge', () => {
    it('returns safe unavailable fallbacks outside Tauri without calling IPC', async () => {
      expect(await extVmList('pl')).toEqual(DEFAULT_EXT_VM_LIST);

      const view = await extVmRenderView({ extensionId: 'silownia', viewId: 'today' });
      expect(view.extensionId).toBe('silownia');
      expect(view.error).toContain('Tauri');

      const action = await extVmDispatchAction({
        extensionId: 'silownia',
        viewId: 'today',
        actionId: 'addSet',
      });
      expect(action.ok).toBe(false);
      expect(action.mutatedPaths).toEqual([]);

      const cmd = await extVmRunCommand({ extensionId: 'silownia', commandId: 'start' });
      expect(cmd.ok).toBe(false);

      const evalRes = await extVmEvalConsole('return 1 + 1');
      expect(evalRes.ok).toBe(false);
      expect(evalRes.status).toBe('unavailable');

      const search = await extVmExercisesSearch({ query: 'przysiad', locale: 'pl' });
      expect(search).toEqual({ total: 0, locale: 'pl', muscles: [], items: [] });
    });

    it('invokes all 6 ext_vm_* commands on Tauri with typed camelCase arguments', async () => {
      const sampleRoot = {
        type: 'stack' as const,
        children: [
          { type: 'heading' as const, text: 'Siłownia', level: 2 },
          {
            type: 'button' as const,
            label: '+ seria',
            actionId: 'addSet',
            payload: { ref: 'journals/2026-12-08.md#L2@abc' },
            primary: false,
            tone: '',
            icon: '',
            hint: '',
            key: '',
          },
        ],
      };

      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'ext_vm_list':
            return {
              available: true,
              vmVersion: 'Luau 0.748',
              activeVaultPath: '/home/jan/Brulion',
              extensions: [
                {
                  id: 'silownia',
                  name: 'Siłownia',
                  description: 'Dziennik siłowni',
                  builtin: true,
                  enabled: true,
                  permissions: ['write'],
                  commands: [{ id: 'start', label: 'Zacznij trening' }],
                  views: [{ id: 'today', title: 'Dziś' }],
                  errors: [],
                },
              ],
            };
          case 'ext_vm_render_view':
            return {
              extensionId: 'silownia',
              viewId: 'today',
              title: 'Siłownia',
              root: sampleRoot,
              logs: ['rendered'],
              elapsedMs: 4,
            };
          case 'ext_vm_dispatch_action':
            return {
              ok: true,
              view: {
                extensionId: 'silownia',
                viewId: 'today',
                title: 'Siłownia',
                root: sampleRoot,
                logs: [],
                elapsedMs: 6,
              },
              toast: 'Dodano serię',
              toastTone: 'success',
              mutatedPaths: ['journals/2026-12-08.md'],
            };
          case 'ext_vm_run_command':
            return {
              ok: true,
              output: 'Trening rozpoczęty',
              value: 'Trening rozpoczęty',
              logs: [],
              toast: 'Trening rozpoczęty',
              mutatedPaths: ['journals/2026-12-08.md'],
              elapsedMs: 5,
            };
          case 'ext_vm_eval_console':
            return {
              ok: true,
              status: 'ok',
              output: '42',
              value: 42,
              logs: ['hi'],
              elapsedMs: 2,
              mutatedPaths: [],
            };
          case 'ext_vm_exercises_search':
            return {
              total: 1,
              locale: 'pl',
              muscles: [{ id: 'quadriceps', label: 'czworogłowe uda', count: 42 }],
              items: [
                {
                  id: 'back-squat',
                  name: 'Przysiad ze sztangą',
                  namePl: 'Przysiad ze sztangą',
                  nameEn: 'Back squat',
                  aliases: ['Przysiad'],
                  primaryMuscles: ['quadriceps'],
                  primaryMuscleLabels: ['czworogłowe uda'],
                  secondaryMuscles: ['glutes'],
                  secondaryMuscleLabels: ['pośladki'],
                  equipment: 'barbell',
                  equipmentLabel: 'sztanga',
                  category: 'strength',
                  categoryLabel: 'siłowe',
                  level: 'beginner',
                  levelLabel: 'początkujący',
                  instructions: ['Ustaw sztangę na plecach.'],
                },
              ],
            };
          default:
            return undefined;
        }
      });

      const listed = await extVmList('pl');
      expect(listed.available).toBe(true);
      expect(listed.vmVersion).toBe('Luau 0.748');
      expect(listed.extensions[0]!.id).toBe('silownia');
      expect(harness.invoke).toHaveBeenCalledWith('ext_vm_list', { locale: 'pl' }, undefined);

      const rendered = await extVmRenderView({
        extensionId: 'silownia',
        viewId: 'today',
        locale: 'pl',
        theme: 'dark',
        params: { shown: 'page' },
      });
      expect(rendered.title).toBe('Siłownia');
      expect(rendered.root.type).toBe('stack');
      expect(harness.invoke).toHaveBeenCalledWith(
        'ext_vm_render_view',
        {
          extensionId: 'silownia',
          viewId: 'today',
          locale: 'pl',
          theme: 'dark',
          params: { shown: 'page' },
        },
        undefined,
      );

      const act = await extVmDispatchAction({
        extensionId: 'silownia',
        viewId: 'today',
        actionId: 'addSet',
        payload: { ref: 'journals/2026-12-08.md#L2@abc' },
        formState: { value: '100' },
      });
      expect(act.ok).toBe(true);
      expect(act.toast).toBe('Dodano serię');
      expect(act.mutatedPaths).toEqual(['journals/2026-12-08.md']);
      expect(harness.invoke).toHaveBeenCalledWith(
        'ext_vm_dispatch_action',
        {
          extensionId: 'silownia',
          viewId: 'today',
          actionId: 'addSet',
          payload: { ref: 'journals/2026-12-08.md#L2@abc' },
          formState: { value: '100' },
        },
        undefined,
      );

      const cmdRes = await extVmRunCommand({
        extensionId: 'silownia',
        commandId: 'start',
        args: { plan: 'Trening A' },
      });
      expect(cmdRes.ok).toBe(true);
      expect(cmdRes.output).toBe('Trening rozpoczęty');
      expect(harness.invoke).toHaveBeenCalledWith(
        'ext_vm_run_command',
        { extensionId: 'silownia', commandId: 'start', args: { plan: 'Trening A' } },
        undefined,
      );

      const evalRes = await extVmEvalConsole('return 6 * 7', 'silownia');
      expect(evalRes.ok).toBe(true);
      expect(evalRes.output).toBe('42');
      expect(evalRes.logs).toEqual(['hi']);
      expect(harness.invoke).toHaveBeenCalledWith(
        'ext_vm_eval_console',
        { code: 'return 6 * 7', extensionId: 'silownia' },
        undefined,
      );

      const searchRes = await extVmExercisesSearch({
        query: 'przysiad',
        muscleGroup: 'quadriceps',
        locale: 'pl',
        limit: 15,
      });
      expect(searchRes.total).toBe(1);
      expect(searchRes.items[0]!.id).toBe('back-squat');
      expect(harness.invoke).toHaveBeenCalledWith(
        'ext_vm_exercises_search',
        { query: 'przysiad', muscleGroup: 'quadriceps', locale: 'pl', limit: 15 },
        undefined,
      );
    });
  });

  describe('Wave 12A: Real Code Mode, Git & Terminal bridge', () => {
    it('returns safe fallbacks or throws outside Tauri without calling IPC', async () => {
      expect(await codeProjectsList()).toEqual([]);
      expect(await codeProjectsRemove('proj_1')).toEqual({ ok: false });
      expect(await codeGitStatus('proj_1')).toEqual(DEFAULT_GIT_STATUS);
      expect(await codeGitDiff('proj_1', 'README.md', false)).toEqual({
        filePath: 'README.md',
        staged: false,
        isBinary: false,
        hunks: [],
        rawDiff: '',
        truncated: false,
      });
      expect(await codeGitDiscard('proj_1', ['README.md'])).toEqual({ ok: false });
      expect(await codeGitCheckpoint('proj_1', { action: 'list' })).toEqual({
        ok: false,
        checkpoints: [],
        message: '',
      });
      expect(await codeFilesList('proj_1')).toEqual({
        files: [],
        totalCount: 0,
        truncated: false,
      });

      await expect(codeProjectsAdd('/tmp/repo')).rejects.toThrow(/native/i);
      await expect(codeGitStage('proj_1', ['a.rs'], false)).rejects.toThrow(/native/i);
      await expect(codeGitCommit('proj_1', 'msg')).rejects.toThrow(/native/i);
      await expect(codeGitSwitchBranch('proj_1', 'main', false)).rejects.toThrow(/native/i);
      await expect(codeFileRead('proj_1', 'README.md')).rejects.toThrow(/native/i);
      await expect(codeTerminalExec('proj_1', 'echo hi')).rejects.toThrow(/native/i);
    });

    it('invokes all 13 Code Mode Tauri commands with camelCase args and normalizes DTOs', async () => {
      const sampleProject = {
        id: 'proj_abc123',
        name: 'brulion',
        rootPath: '/home/jan/brulion',
        addedAt: '2026-12-08 11:00',
        isGitRepo: true,
        currentBranch: 'main',
        dirtyCount: 2,
      };
      const sampleStatus = {
        isGitRepo: true,
        branch: 'main',
        detached: false,
        initial: false,
        upstream: 'origin/main',
        ahead: 1,
        behind: 0,
        staged: [
          {
            path: 'src/lib.rs',
            oldPath: '',
            status: 'modified',
            letter: 'M',
            stagedCode: 'M',
            unstagedCode: '.',
          },
        ],
        unstaged: [
          {
            path: 'README.md',
            oldPath: '',
            status: 'modified',
            letter: 'M',
            stagedCode: '.',
            unstagedCode: 'M',
          },
        ],
        untracked: [
          {
            path: 'notes.txt',
            oldPath: '',
            status: 'untracked',
            letter: 'U',
            stagedCode: '?',
            unstagedCode: '?',
          },
        ],
        branches: [
          {
            name: 'main',
            current: true,
            remote: false,
            upstream: 'origin/main',
            ahead: 1,
            behind: 0,
            oid: 'abcdef1234567890',
          },
        ],
        worktrees: [
          {
            path: '/home/jan/brulion',
            branch: 'main',
            head: 'abcdef1234567890',
            bare: false,
            detached: false,
            locked: false,
          },
        ],
        recentCommits: [
          {
            oid: 'abcdef1234567890',
            shortOid: 'abcdef1',
            authorName: 'Jan',
            authorEmail: 'jan@example.org',
            authorTime: 1_765_100_000,
            subject: 'Initial commit',
          },
        ],
      };

      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'code_projects_list':
            return [sampleProject];
          case 'code_projects_add':
            return sampleProject;
          case 'code_projects_remove':
            return { ok: true };
          case 'code_git_status':
            return sampleStatus;
          case 'code_git_diff':
            return {
              filePath: 'README.md',
              staged: false,
              isBinary: false,
              hunks: [
                {
                  header: '@@ -1,1 +1,2 @@',
                  oldStart: 1,
                  oldLines: 1,
                  newStart: 1,
                  newLines: 2,
                  section: '',
                  lines: [
                    { kind: 'context', prefix: ' ', text: '# Brulion', oldLine: 1, newLine: 1 },
                    { kind: 'add', prefix: '+', text: 'Code Mode', newLine: 2 },
                  ],
                },
              ],
              rawDiff: '@@ -1,1 +1,2 @@\n # Brulion\n+Code Mode\n',
            };
          case 'code_git_stage':
            return sampleStatus;
          case 'code_git_discard':
            return { ok: true };
          case 'code_git_commit':
            return { ok: true, commitSha: '1234567890abcdef', summary: 'Ship Wave 12A' };
          case 'code_git_switch_branch':
            return { ok: true, branch: 'feat/terminal' };
          case 'code_git_checkpoint':
            return {
              ok: true,
              checkpoints: [
                {
                  stashRef: 'stash@{0}',
                  index: 0,
                  oid: 'fedcba0987654321',
                  time: 1_765_100_500,
                  branch: 'main',
                  message: 'On main: before-refactor',
                },
              ],
              message: 'Saved working directory',
            };
          case 'code_files_list':
            return {
              files: [
                {
                  path: 'src/lib.rs',
                  name: 'lib.rs',
                  language: 'rust',
                  score: 1120,
                  sizeBytes: 2048,
                },
              ],
              totalCount: 42,
              truncated: false,
            };
          case 'code_file_read':
            return {
              relativePath: 'src/lib.rs',
              content: 'pub fn hello() {}\n',
              lineCount: 1,
              language: 'rust',
              truncated: false,
            };
          case 'code_terminal_exec':
            return {
              exitCode: 0,
              outputLines: ['hello world'],
              cwd: '/home/jan/brulion',
              durationMs: 18,
              truncated: false,
            };
          default:
            return undefined;
        }
      });

      const projects = await codeProjectsList();
      expect(projects).toHaveLength(1);
      expect(projects[0]!.currentBranch).toBe('main');
      expect(harness.invoke).toHaveBeenCalledWith('code_projects_list', {}, undefined);

      const added = await codeProjectsAdd('/home/jan/brulion', 'brulion');
      expect(added.id).toBe('proj_abc123');
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_projects_add',
        { rootPath: '/home/jan/brulion', name: 'brulion' },
        undefined,
      );

      const status = await codeGitStatus('proj_abc123');
      expect(status.staged).toHaveLength(1);
      expect(status.recentCommits[0]!.shortOid).toBe('abcdef1');
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_git_status',
        { projectId: 'proj_abc123' },
        undefined,
      );

      const diff = await codeGitDiff('proj_abc123', 'README.md', false);
      expect(diff.hunks[0]!.lines[1]).toMatchObject({ kind: 'add', text: 'Code Mode' });
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_git_diff',
        { projectId: 'proj_abc123', filePath: 'README.md', staged: false },
        undefined,
      );

      await codeGitStage('proj_abc123', ['README.md'], false);
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_git_stage',
        { projectId: 'proj_abc123', paths: ['README.md'], unstage: false },
        undefined,
      );

      expect(await codeGitDiscard('proj_abc123', ['README.md'])).toEqual({ ok: true });
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_git_discard',
        { projectId: 'proj_abc123', paths: ['README.md'] },
        undefined,
      );

      const committed = await codeGitCommit('proj_abc123', 'Ship Wave 12A');
      expect(committed).toMatchObject({ ok: true, summary: 'Ship Wave 12A' });
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_git_commit',
        { projectId: 'proj_abc123', message: 'Ship Wave 12A' },
        undefined,
      );

      const switched = await codeGitSwitchBranch('proj_abc123', 'feat/terminal', true);
      expect(switched).toEqual({ ok: true, branch: 'feat/terminal' });
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_git_switch_branch',
        { projectId: 'proj_abc123', branch: 'feat/terminal', create: true },
        undefined,
      );

      const cp = await codeGitCheckpoint('proj_abc123', {
        action: 'create',
        label: 'before-refactor',
      });
      expect(cp.checkpoints[0]!.stashRef).toBe('stash@{0}');
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_git_checkpoint',
        { projectId: 'proj_abc123', action: 'create', label: 'before-refactor' },
        undefined,
      );

      const files = await codeFilesList('proj_abc123', { query: '@lib', limit: 50 });
      expect(files.totalCount).toBe(42);
      expect(files.files[0]!.language).toBe('rust');
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_files_list',
        { projectId: 'proj_abc123', query: '@lib', limit: 50 },
        undefined,
      );
      expect(files.files[0]!.isFolder).toBe(false);
      await codeFilesList('proj_abc123', { query: 'src', limit: 8, folders: true });
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_files_list',
        { projectId: 'proj_abc123', query: 'src', limit: 8, folders: true },
        undefined,
      );

      const content = await codeFileRead('proj_abc123', 'src/lib.rs');
      expect(content.content).toContain('pub fn hello');
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_file_read',
        { projectId: 'proj_abc123', relativePath: 'src/lib.rs' },
        undefined,
      );

      const term = await codeTerminalExec('proj_abc123', 'echo hello world', {
        cols: 100,
        rows: 30,
      });
      expect(term).toMatchObject({ exitCode: 0, outputLines: ['hello world'] });
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_terminal_exec',
        { projectId: 'proj_abc123', command: 'echo hello world', cols: 100, rows: 30 },
        undefined,
      );

      expect(await codeProjectsRemove('proj_abc123')).toEqual({ ok: true });
      expect(harness.invoke).toHaveBeenCalledWith(
        'code_projects_remove',
        { projectId: 'proj_abc123' },
        undefined,
      );
    });
  });

  describe('Wave 12B: ACP Agents, Usage, Limits, Secret Drop & Tailscale Pairing bridge', () => {
    it('returns safe fallbacks outside Tauri without calling IPC', async () => {
      expect(await acpDiscoverAgents()).toEqual({ agents: [] });
      await expect(
        acpSessionStart({ agentId: 'claude', workingDir: '/tmp/proj' }),
      ).rejects.toThrow(/Tauri/);
      await expect(acpSessionSend('acp_1', 'hello')).rejects.toThrow(/Tauri/);
      expect(await acpSessionRespondPermission('acp_1', 'perm_1', true)).toEqual({ ok: false });
      expect(await acpSessionStop('acp_1')).toEqual({ ok: false });
      expect(await acpSessionPoll('acp_1')).toMatchObject({
        sessionId: 'acp_1',
        status: 'stopped',
        messages: [],
        pendingApprovals: [],
      });
      expect(await agentUsageSummary(7)).toEqual({ ...DEFAULT_AGENT_USAGE_SUMMARY, days: 7 });
      expect(await agentLimitsStatus()).toEqual({ accounts: [] });
      await expect(
        secretDropCreate({ owner: 'acp_1', label: 'Token', secretValue: 'secret' }),
      ).rejects.toThrow(/Tauri/);
      expect(await secretDropListOrDiscard('list')).toEqual({ drops: [], discardedCount: 0 });
      expect(await acpDevicesManage({ action: 'status' })).toEqual(DEFAULT_ACP_DEVICES_MANAGE);
      const unsub = await subscribeAcpEvents(() => {});
      expect(() => unsub()).not.toThrow();
    });

    it('invokes all 11 Wave 12B Tauri commands and streams acp.event notifications', async () => {
      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'acp_discover_agents':
            return {
              agents: [
                {
                  id: 'claude',
                  name: 'Claude Code',
                  command: 'claude',
                  args: [],
                  installed: true,
                  resolvedPath: '/usr/local/bin/claude',
                  protocol: 'acp',
                },
                {
                  id: 'codex',
                  name: 'Codex',
                  command: 'codex',
                  args: [],
                  installed: false,
                  protocol: 'acp',
                },
              ],
            };
          case 'acp_session_start':
            return {
              sessionId: 'acp_1_abcd1234',
              agentId: 'claude',
              workingDir: '/home/jan/repo',
              capabilities: {
                agentName: 'Claude Code',
                agentVersion: '2.1.0',
                images: true,
                embeddedContext: true,
                resumes: true,
                protocolVersion: 1,
              },
              status: 'ready',
            };
          case 'acp_session_send':
            return { ok: true, turnId: 'turn_1_aaaa1111' };
          case 'acp_session_respond_permission':
            return { ok: true };
          case 'acp_session_stop':
            return { ok: true };
          case 'acp_session_poll':
            return {
              sessionId: 'acp_1_abcd1234',
              acpSessionId: 'proto_s_1',
              agentId: 'claude',
              agentName: 'Claude Code',
              workingDir: '/home/jan/repo',
              status: 'waiting_approval',
              capabilities: {
                agentName: 'Claude Code',
                agentVersion: '2.1.0',
                images: true,
                embeddedContext: true,
                resumes: true,
                protocolVersion: 1,
              },
              messages: [
                {
                  id: 'm1',
                  role: 'user',
                  text: 'Run tests',
                  timestampMs: 1_765_000_000_000,
                },
              ],
              pendingApprovals: [
                {
                  requestId: 'perm_1',
                  title: 'Run git status',
                  kind: 'execute',
                  details: 'git status',
                  plan: '',
                  options: [
                    { id: 'allow_once', name: 'Allow once', kind: 'allow_once' },
                    { id: 'reject_once', name: 'Reject', kind: 'reject_once' },
                  ],
                  diffs: [],
                },
              ],
              events: [],
            };
          case 'agent_usage_summary':
            return {
              days: 14,
              pricesAsOf: '2026-11-24',
              inputTokens: 12000,
              outputTokens: 3000,
              cachedTokens: 5000,
              cacheReadTokens: 4000,
              cacheWriteTokens: 1000,
              reasoningTokens: 500,
              totalTokens: 20000,
              requests: 4,
              estimatedCostUsd: 0.145,
              costKnown: true,
              providers: [
                {
                  provider: 'claude',
                  found: true,
                  files: 2,
                  inputTokens: 12000,
                  outputTokens: 3000,
                  cacheReadTokens: 4000,
                  cacheWriteTokens: 1000,
                  totalTokens: 20000,
                  requests: 4,
                  estimatedCostUsd: 0.145,
                },
              ],
              models: [
                {
                  model: 'claude-sonnet-4-5',
                  normalizedModel: 'claude-sonnet-4-5',
                  provider: 'claude',
                  inputTokens: 12000,
                  outputTokens: 3000,
                  cacheReadTokens: 4000,
                  cacheWriteTokens: 1000,
                  reasoningTokens: 500,
                  totalTokens: 20000,
                  requests: 4,
                  estimatedCostUsd: 0.145,
                  costKnown: true,
                },
              ],
              daily: [{ date: '2026-12-08', totalTokens: 20000, requests: 4, estimatedCostUsd: 0.145 }],
            };
          case 'agent_limits_status':
            return {
              accounts: [
                {
                  provider: 'claude',
                  accountLabel: 'Claude Code (max)',
                  plan: 'max',
                  signedIn: true,
                  status: 'ok',
                  windows: [
                    {
                      id: 'five_hour',
                      label: '5h Session',
                      kind: 'session',
                      usedPercent: 42.5,
                      level: 'normal',
                      resetsAt: '2026-12-08T17:00:00Z',
                      resetsAtMs: 1_796_749_200_000,
                    },
                  ],
                },
              ],
            };
          case 'secret_drop_create':
            return {
              id: 'drop_1',
              owner: 'acp_1_abcd1234',
              label: 'Deploy Token',
              filePath: '/tmp/secret-drops/run-abc/secret-def',
              createdAtMs: 1_765_000_000_000,
              expiresAtMs: 1_765_000_300_000,
              maskedPreview: 'gh•••••• (28 chars)',
            };
          case 'secret_drop_list_or_discard':
            return {
              drops: [],
              discardedCount: 1,
            };
          case 'acp_devices_manage':
            return {
              ok: true,
              action: 'pair',
              tailscale: {
                available: true,
                running: true,
                backendState: 'Running',
                dnsName: 'laptop.tail1ea20e.ts.net',
                hostName: 'laptop',
                ipv4: '100.98.93.10',
                login: 'jan@github',
                displayName: 'Jan',
                tailnet: 'jan.github',
                peers: [],
              },
              devices: [
                {
                  id: 'dev_1',
                  name: 'Workstation',
                  host: 'nixos.tail1ea20e.ts.net',
                  url: 'https://nixos.tail1ea20e.ts.net:8790',
                  hasToken: true,
                  tailnetTrusted: true,
                  trustReason: 'a device of jan@github in the tailnet',
                  deviceKind: 'computer',
                  scopes: ['see', 'steer', 'start'],
                  agents: ['claude', 'codex'],
                  pairedAt: '2026-12-08T10:00:00Z',
                },
              ],
              notebookOffers: [],
              inspectedOffer: {
                valid: true,
                url: 'https://nixos.tail1ea20e.ts.net:8790',
                host: 'nixos.tail1ea20e.ts.net',
                displayName: 'Workstation',
                isTailnetHost: true,
                askWhois: true,
                serveHeader: false,
                trusted: true,
                trustReason: 'a device of jan@github in the tailnet',
                hasPairingCode: true,
                hasToken: false,
                agents: ['claude', 'codex'],
              },
              message: "Paired remote ACP host 'Workstation'",
            };
          default:
            return undefined;
        }
      });

      const discovered = await acpDiscoverAgents();
      expect(discovered.agents).toHaveLength(2);
      expect(discovered.agents[0]!.installed).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith('acp_discover_agents', {}, undefined);

      const started = await acpSessionStart({
        agentId: 'claude',
        workingDir: '/home/jan/repo',
        customCommand: '/usr/local/bin/claude',
        customArgs: ['--acp'],
      });
      expect(started.sessionId).toBe('acp_1_abcd1234');
      expect(started.status).toBe('ready');
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_start',
        {
          agentId: 'claude',
          workingDir: '/home/jan/repo',
          customCommand: '/usr/local/bin/claude',
          customArgs: ['--acp'],
        },
        undefined,
      );

      const receivedEvents: unknown[] = [];
      const unsub = await subscribeAcpEvents((ev) => receivedEvents.push(ev));
      harness.emitEvent(ACP_EVENT, {
        sessionId: 'acp_1_abcd1234',
        kind: 'delta',
        delta: 'Hello',
        text: 'Hello',
        timestampMs: 1_765_000_001_000,
      });
      expect(receivedEvents).toHaveLength(1);
      unsub();

      const sent = await acpSessionSend('acp_1_abcd1234', 'Fix tests', 'code');
      expect(sent).toEqual({ ok: true, turnId: 'turn_1_aaaa1111' });
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_send',
        { sessionId: 'acp_1_abcd1234', prompt: 'Fix tests', mode: 'code' },
        undefined,
      );

      const polled = await acpSessionPoll('acp_1_abcd1234');
      expect(polled.status).toBe('waiting_approval');
      expect(polled.pendingApprovals).toHaveLength(1);
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_poll',
        { sessionId: 'acp_1_abcd1234' },
        undefined,
      );

      const perm = await acpSessionRespondPermission('acp_1_abcd1234', 'perm_1', true, 'allow_once');
      expect(perm).toEqual({ ok: true });
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_respond_permission',
        { sessionId: 'acp_1_abcd1234', requestId: 'perm_1', approved: true, optionId: 'allow_once' },
        undefined,
      );

      const stopped = await acpSessionStop('acp_1_abcd1234');
      expect(stopped).toEqual({ ok: true });
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_stop',
        { sessionId: 'acp_1_abcd1234' },
        undefined,
      );

      const usage = await agentUsageSummary(14);
      expect(usage.totalTokens).toBe(20000);
      expect(usage.estimatedCostUsd).toBeCloseTo(0.145);
      expect(harness.invoke).toHaveBeenCalledWith('agent_usage_summary', { days: 14 }, undefined);

      const limits = await agentLimitsStatus();
      expect(limits.accounts[0]!.windows[0]!.usedPercent).toBe(42.5);
      expect(harness.invoke).toHaveBeenCalledWith('agent_limits_status', {}, undefined);

      const drop = await secretDropCreate({
        owner: 'acp_1_abcd1234',
        label: 'Deploy Token',
        secretValue: 'ghp_secret_value_1234567890',
        lifetimeSeconds: 300,
      });
      expect(drop.filePath).toContain('secret-def');
      expect(drop.maskedPreview).toContain('••••••');
      expect(harness.invoke).toHaveBeenCalledWith(
        'secret_drop_create',
        {
          owner: 'acp_1_abcd1234',
          label: 'Deploy Token',
          secretValue: 'ghp_secret_value_1234567890',
          lifetimeSeconds: 300,
        },
        undefined,
      );

      const discarded = await secretDropListOrDiscard('discard', 'acp_1_abcd1234');
      expect(discarded.discardedCount).toBe(1);
      expect(harness.invoke).toHaveBeenCalledWith(
        'secret_drop_list_or_discard',
        { action: 'discard', owner: 'acp_1_abcd1234' },
        undefined,
      );

      const paired = await acpDevicesManage({
        action: 'pair',
        offerOrUrl: 'brulion://pair?url=https://nixos.tail1ea20e.ts.net:8790&code=ABCD-EFGH',
        name: 'Workstation',
      });
      expect(paired.ok).toBe(true);
      expect(paired.tailscale.running).toBe(true);
      expect(paired.devices[0]!.hasToken).toBe(true);
      expect(paired.devices[0]!.tailnetTrusted).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_devices_manage',
        {
          action: 'pair',
          offerOrUrl: 'brulion://pair?url=https://nixos.tail1ea20e.ts.net:8790&code=ABCD-EFGH',
          name: 'Workstation',
        },
        undefined,
      );
    });
  });

  describe('Wave 12C: PDF, Media, WebPicture, DocScan & Semantic Search bridge', () => {
    it('returns safe fallbacks outside a Tauri runtime', async () => {
      expect(await pdfInspect('assets/spec.pdf')).toBeNull();
      expect((await pdfAddAnnotation({ relativePath: 'assets/spec.pdf', page: 1, text: 'Note' })).ok).toBe(false);
      expect(await mediaInspect('assets/audio.m4a', '#t=1:23')).toBeNull();
      expect(
        (
          await mediaSaveTranscript({
            relativePath: 'assets/audio.m4a',
            pageId: 'pages/Note.md',
            transcriptText: 'Hello',
          })
        ).ok,
      ).toBe(false);
      expect((await webpictureDownload({ url: 'https://example.com/a.png' })).ok).toBe(false);
      expect((await docscanToPdf({ sourceImagePaths: ['/tmp/p1.jpg'] })).ok).toBe(false);
      expect(await pickScanImageFiles()).toEqual([]);
      expect(await semanticStatus()).toEqual(DEFAULT_SEMANTIC_STATUS);
      expect((await semanticReindex()).ok).toBe(false);
      const searchOut = await semanticSearch('rust');
      expect(searchOut.hits).toEqual([]);
      expect(searchOut.error).toBeTruthy();
    });

    it('invokes all 9 Wave 12C commands and multi-file image picker on Tauri', async () => {
      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'pdf_inspect':
            return {
              path: 'assets/spec.pdf',
              sizeBytes: 4200,
              outline: [{ title: 'Chapter 1', level: 0, page: 1, top: 0.1 }],
              annotations: [
                {
                  page: 2,
                  index: 0,
                  kind: 'Text',
                  text: 'Review figures',
                  author: 'Jan',
                  left: 0.1,
                  top: 0.2,
                  width: 0.1,
                  height: 0.05,
                },
              ],
            };
          case 'pdf_add_annotation':
            return { ok: true, annotationsCount: 2 };
          case 'media_inspect':
            return {
              path: 'assets/standup.m4a',
              kind: 'audio',
              startSeconds: 83,
              formattedTime: '1:23',
              markdownSnippet: '![[assets/standup.m4a#t=83]]',
              existingTranscript: 'Discussed semantic search.',
            };
          case 'media_save_transcript':
            return { ok: true, pageId: 'pages/Standup.md' };
          case 'webpicture_download':
            return {
              ok: true,
              savedPath: 'assets/diagram.png',
              sizeBytes: 12345,
              mimeType: 'image/png',
              markdownEmbed: '![[assets/diagram.png]]',
            };
          case 'docscan_to_pdf':
            return {
              ok: true,
              savedPath: 'assets/Scan.pdf',
              pageCount: 2,
              sizeBytes: 54321,
              markdownEmbed: '![[assets/Scan.pdf]]',
            };
          case 'plugin:dialog|open':
            return ['/tmp/page1.jpg', '/tmp/page2.jpeg'];
          case 'semantic_status':
            return {
              indexedNotes: 14,
              indexedChunks: 38,
              lastIndexedAt: '2026-12-08 02:15:00',
              vectorDim: 256,
              available: true,
            };
          case 'semantic_reindex':
            return {
              ok: true,
              indexedNotes: 14,
              indexedChunks: 38,
              elapsedMs: 42,
            };
          case 'semantic_search':
            return {
              query: 'architektura rust',
              indexedChunks: 38,
              hits: [
                {
                  pageId: 'pages/Architektura.md',
                  path: 'pages/Architektura.md',
                  title: 'Architektura Tauri',
                  snippet: 'Pure Rust backend and local semantic vector index.',
                  score: 0.91,
                  semanticScore: 0.87,
                  lexicalScore: 0.95,
                },
              ],
            };
          default:
            return undefined;
        }
      });

      const pdf = await pdfInspect('assets/spec.pdf');
      expect(pdf?.outline).toHaveLength(1);
      expect(pdf?.annotations[0]!.text).toBe('Review figures');
      expect(harness.invoke).toHaveBeenCalledWith(
        'pdf_inspect',
        { relativePath: 'assets/spec.pdf' },
        undefined,
      );

      const added = await pdfAddAnnotation({
        relativePath: 'assets/spec.pdf',
        page: 2,
        text: 'Check totals',
        author: 'Jan',
      });
      expect(added).toEqual({ ok: true, annotationsCount: 2 });
      expect(harness.invoke).toHaveBeenCalledWith(
        'pdf_add_annotation',
        { relativePath: 'assets/spec.pdf', page: 2, text: 'Check totals', author: 'Jan' },
        undefined,
      );

      const media = await mediaInspect('assets/standup.m4a', '#t=1:23');
      expect(media?.formattedTime).toBe('1:23');
      expect(media?.markdownSnippet).toBe('![[assets/standup.m4a#t=83]]');
      expect(harness.invoke).toHaveBeenCalledWith(
        'media_inspect',
        { relativePath: 'assets/standup.m4a', fragment: '#t=1:23' },
        undefined,
      );

      const savedTr = await mediaSaveTranscript({
        relativePath: 'assets/standup.m4a',
        pageId: 'pages/Standup.md',
        transcriptText: 'Summary line',
        timestampSeconds: 83,
      });
      expect(savedTr).toEqual({ ok: true, pageId: 'pages/Standup.md' });
      expect(harness.invoke).toHaveBeenCalledWith(
        'media_save_transcript',
        {
          relativePath: 'assets/standup.m4a',
          pageId: 'pages/Standup.md',
          transcriptText: 'Summary line',
          timestampSeconds: 83,
        },
        undefined,
      );

      const webPic = await webpictureDownload({
        url: 'https://example.com/diagram.png',
        targetName: 'diagram',
        insertIntoPageId: 'pages/Notes.md',
      });
      expect(webPic.ok).toBe(true);
      expect(webPic.savedPath).toBe('assets/diagram.png');
      expect(harness.invoke).toHaveBeenCalledWith(
        'webpicture_download',
        {
          url: 'https://example.com/diagram.png',
          targetName: 'diagram',
          insertIntoPageId: 'pages/Notes.md',
        },
        undefined,
      );

      const picked = await pickScanImageFiles({ title: 'Pick scans' });
      expect(picked).toEqual(['/tmp/page1.jpg', '/tmp/page2.jpeg']);

      const scan = await docscanToPdf({
        sourceImagePaths: picked,
        outputName: 'Scan',
        insertIntoPageId: 'pages/Notes.md',
      });
      expect(scan.ok).toBe(true);
      expect(scan.pageCount).toBe(2);
      expect(harness.invoke).toHaveBeenCalledWith(
        'docscan_to_pdf',
        {
          sourceImagePaths: ['/tmp/page1.jpg', '/tmp/page2.jpeg'],
          outputName: 'Scan',
          insertIntoPageId: 'pages/Notes.md',
        },
        undefined,
      );

      const status = await semanticStatus();
      expect(status.indexedNotes).toBe(14);
      expect(status.vectorDim).toBe(256);

      const reindexed = await semanticReindex();
      expect(reindexed.ok).toBe(true);
      expect(reindexed.indexedChunks).toBe(38);

      const searched = await semanticSearch('architektura rust', 10);
      expect(searched.hits).toHaveLength(1);
      expect(searched.hits[0]!.pageId).toBe('pages/Architektura.md');
      expect(harness.invoke).toHaveBeenCalledWith(
        'semantic_search',
        { query: 'architektura rust', limit: 10 },
        undefined,
      );
    });
  });

  describe('Native desktop reminders, sounds, test notifications & Android channel shortcuts', () => {
    it('attaches clamped ringMinutes only on alarms in buildAndroidRemindersFromCalendar', () => {
      const nowMs = new Date(2026, 11, 9, 10, 0, 0).getTime();
      const built = buildAndroidRemindersFromCalendar(
        [
          {
            id: 'rem-1',
            date: '2026-12-09',
            time: '14:30',
            title: 'Zadzwoń',
            kind: 'reminder',
            pageId: 'Zadania.md',
          },
          {
            id: 'alarm-1',
            date: '2026-12-09',
            time: '15:00',
            title: 'Ważny alarm',
            kind: 'alarm',
            pageId: 'Zadania.md',
          },
        ],
        nowMs,
        99,
      );
      expect(built).toHaveLength(2);
      expect(built[0]!.ringMinutes).toBeUndefined();
      expect(built[1]!.ringMinutes).toBe(60);
    });

    it('invokes reminders_status, reminders_preview_sound, reminders_send_test, reminders_dismiss_missed, sound picker, and Android channel shortcut on Tauri', async () => {
      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'reminders_status':
            return {
              backend: 'dbus',
              canShow: true,
              remindersEnabled: true,
              snoozeMinutes: 15,
              alarmRingMinutes: 5,
              notifyMissed: true,
              backgroundCheckMinutes: 30,
              reminderSound: { mode: 'custom', uri: 'bell', title: 'Bell' },
              alarmSound: { mode: 'default', uri: '', title: '' },
              offeredSoundModes: ['default', 'custom', 'silent'],
              supportsSoundFiles: true,
              themeSounds: ['bell', 'alarm-clock-elapsed'],
              hasSystemSoundPicker: false,
              hasSystemSoundSettings: false,
              upcomingCount: 1,
              ringingCount: 0,
              nextFireAt: '2026-12-09 17:30',
              upcoming: [],
              missed: [
                {
                  id: 'm1',
                  title: 'Spotkanie',
                  body: 'Dziennik',
                  at: '2026-12-09 08:00',
                  date: '2026-12-09',
                  time: '08:00',
                  alarm: false,
                  path: 'journals/2026-12-09.md',
                  line: 2,
                },
              ],
            };
          case 'reminders_preview_sound':
            return { ok: true, message: 'Preview played.' };
          case 'reminders_send_test':
            return { ok: true, backend: 'dbus', message: 'Test reminder sent (dbus).' };
          case 'reminders_dismiss_missed':
            return {
              backend: 'dbus',
              canShow: true,
              remindersEnabled: true,
              snoozeMinutes: 15,
              alarmRingMinutes: 5,
              notifyMissed: true,
              backgroundCheckMinutes: 30,
              reminderSound: { mode: 'custom', uri: 'bell', title: 'Bell' },
              alarmSound: { mode: 'default', uri: '', title: '' },
              offeredSoundModes: ['default', 'custom', 'silent'],
              supportsSoundFiles: true,
              themeSounds: ['bell'],
              hasSystemSoundPicker: false,
              hasSystemSoundSettings: false,
              upcomingCount: 1,
              ringingCount: 0,
              upcoming: [],
              missed: [],
            };
          case 'plugin:dialog|open':
            return '/usr/share/sounds/bell.oga';
          case `plugin:${ANDROID_PLUGIN_NAME}|open_notification_channel`:
            return null;
          default:
            return null;
        }
      });

      const status = await getRemindersStatus();
      expect(status.backend).toBe('dbus');
      expect(status.snoozeMinutes).toBe(15);
      expect(status.missed).toHaveLength(1);

      const preview = await previewReminderSound('reminder', {
        mode: 'custom',
        uri: 'bell',
        title: 'Bell',
      });
      expect(preview.ok).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        'reminders_preview_sound',
        { kind: 'reminder', sound: { mode: 'custom', uri: 'bell', title: 'Bell' } },
        undefined,
      );

      const sent = await sendTestReminderNotification(true);
      expect(sent.ok).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        'reminders_send_test',
        { alarm: true },
        undefined,
      );

      const afterDismiss = await dismissMissedReminder('m1');
      expect(afterDismiss?.missed).toEqual([]);
      expect(harness.invoke).toHaveBeenCalledWith(
        'reminders_dismiss_missed',
        { id: 'm1' },
        undefined,
      );

      const picked = await pickReminderSoundFile('Pick sound');
      expect(picked).toBe('/usr/share/sounds/bell.oga');

      const opened = await openAndroidNotificationChannel('alarms');
      expect(opened).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        `plugin:${ANDROID_PLUGIN_NAME}|open_notification_channel`,
        { channel: 'alarms' },
        undefined,
      );
    });
  });

  describe('Wave 2 Worker B: AI streaming payload & codeGitDiff truncation', () => {
    it('sends ONLY modelOverride (never duplicate model key) to ai_send_message_stream', async () => {
      const harness = installMockTauri((cmd, args) => {
        if (cmd === 'ai_send_message_stream') {
          const payload = (args as { args: Record<string, unknown> }).args;
          expect(payload).not.toHaveProperty('model');
          expect(payload.modelOverride).toBe('lfm3:1.7b-bf16');
          return {
            ok: true,
            streamId: 'stream-1',
            text: 'Streamed response',
            thinking: '',
            model: 'lfm3:1.7b-bf16',
            inputTokens: 12,
            outputTokens: 8,
            workLog: 'lfm3:1.7b-bf16',
            proposedChanges: [],
            drawings: [],
          };
        }
        throw new Error(`Unexpected command ${cmd}`);
      });

      const res = await aiSendMessageStream({
        streamId: 'stream-1',
        messages: [{ role: 'user', text: 'Hello' }],
        activePageId: 'page-1',
        mode: 'notes',
        model: 'lfm3:1.7b-bf16',
        enableTools: true,
      });

      expect(res.ok).toBe(true);
      expect(res.text).toBe('Streamed response');
      expect(harness.invoke).toHaveBeenCalledTimes(1);
    });

    it('surfaces unexpected ai_send_message_stream errors instead of silently falling back to ai_send_message', async () => {
      const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
      const harness = installMockTauri((cmd) => {
        if (cmd === 'ai_send_message_stream') {
          throw new Error('duplicate field `model_override`');
        }
        if (cmd === 'ai_send_message') {
          return { ok: true, text: 'Should not be called', model: 'fallback', inputTokens: 1, outputTokens: 1 };
        }
        return undefined;
      });

      const res = await aiSendMessageStream({
        streamId: 'stream-err',
        messages: [{ role: 'user', text: 'Test' }],
        model: 'mimo-v2.6:latest',
      });

      expect(res.ok).toBe(false);
      expect(res.error).toContain('duplicate field');
      expect(errSpy).toHaveBeenCalled();
      expect(harness.invoke).not.toHaveBeenCalledWith('ai_send_message', expect.anything(), undefined);
      errSpy.mockRestore();
    });

    it('falls back to ai_send_message when ai_send_message_stream command is unavailable', async () => {
      const harness = installMockTauri((cmd) => {
        if (cmd === 'ai_send_message_stream') {
          throw new Error('Command ai_send_message_stream not found');
        }
        if (cmd === 'ai_send_message') {
          return { ok: true, text: 'Plain reply', model: 'ollama', inputTokens: 5, outputTokens: 5 };
        }
        return undefined;
      });

      const res = await aiSendMessageStream({
        streamId: 'stream-fallback-test',
        messages: [{ role: 'user', text: 'Hi' }],
      });

      expect(res.ok).toBe(true);
      expect(res.text).toBe('Plain reply');
      expect(harness.invoke).toHaveBeenCalledWith('ai_send_message', expect.anything(), undefined);
    });

    it('normalizes truncated flag in codeGitDiff', async () => {
      installMockTauri((cmd) => {
        if (cmd === 'code_git_diff') {
          return {
            filePath: 'big.txt',
            staged: false,
            isBinary: false,
            hunks: [],
            rawDiff: '',
            truncated: true,
          };
        }
        return undefined;
      });

      const diff = await codeGitDiff('proj-1', 'big.txt', false);
      expect(diff.truncated).toBe(true);
    });
  });

  describe('Wave 2 ACP-first bridge commands', () => {
    it('returns safe fallbacks outside Tauri', async () => {
      expect(await acpAgentsManage({ action: 'list' })).toEqual({ agents: [], customAgents: [] });
      expect(await acpSessionSetOption('s1', 'effort', 'high')).toEqual({ ok: false });
      expect(await acpSessionQueue('s1', 'hello')).toEqual({
        ok: false,
        queuedPrompts: [],
        queueHeld: false,
        status: 'stopped',
      });
      expect(await acpSessionResumeQueue('s1')).toEqual({
        ok: false,
        queuedPrompts: [],
        queueHeld: false,
        status: 'stopped',
      });
      expect(await acpThreadSetNotesAccess('t1', true)).toEqual({
        ok: false,
        threadId: 't1',
        notesAccess: true,
        restarted: false,
      });
      expect(
        await acpThreadDelegate({
          parentThreadId: 'p1',
          targetAgentId: 'codex',
          prompt: 'delegate',
        }),
      ).toEqual({ routed: false });
    });

    it('invokes acp_agents_manage, session options, queue, notes access, enriched thread send/session, and delegate', async () => {
      const sampleSessionInfo = {
        title: 'Refactor',
        options: [
          {
            id: 'effort',
            name: 'Effort',
            boolean: false,
            currentValue: 'high',
            choices: [{ value: 'high', name: 'High' }],
            via: 'configOption',
          },
        ],
        commands: [{ name: '/test', description: 'Run tests' }],
        usage: { used: 1200, size: 128000, cost: 0.02, currency: 'USD' },
      };

      const harness = installMockTauri((cmd) => {
        switch (cmd) {
          case 'acp_agents_manage':
            return {
              agents: [
                {
                  id: 'my-acp',
                  name: 'Mój Agent ACP',
                  command: '/usr/local/bin/my-acp',
                  args: ['--stdio'],
                  installed: true,
                  protocol: 'acp',
                },
              ],
              customAgents: [
                {
                  id: 'my-acp',
                  name: 'Mój Agent ACP',
                  command: '/usr/local/bin/my-acp',
                  args: ['--stdio'],
                },
              ],
              message: 'Added custom ACP agent',
            };
          case 'acp_session_start':
            return {
              sessionId: 'acp_w2_1',
              agentId: 'claude',
              workingDir: '/repo',
              notesAccess: true,
              capabilities: {
                agentName: 'Claude Code',
                agentVersion: '2.1.0',
                images: true,
                embeddedContext: true,
                resumes: true,
                protocolVersion: 1,
              },
              status: 'ready',
              targetDeviceId: 'dev_1',
              targetDeviceName: 'Workstation',
            };
          case 'acp_session_set_option':
            return { ok: true, sessionInfo: sampleSessionInfo };
          case 'acp_session_queue':
            return {
              ok: true,
              queuedPrompts: ['Następne zadanie ąćę'],
              queueHeld: false,
              status: 'working',
            };
          case 'acp_session_resume_queue':
            return {
              ok: true,
              queuedPrompts: [],
              queueHeld: false,
              status: 'working',
            };
          case 'acp_session_poll':
            return {
              sessionId: 'acp_w2_1',
              agentId: 'claude',
              agentName: 'Claude Code',
              workingDir: '/repo',
              status: 'working',
              notesAccess: true,
              capabilities: {
                agentName: 'Claude Code',
                agentVersion: '2.1.0',
                images: true,
                embeddedContext: true,
                resumes: true,
                protocolVersion: 1,
              },
              messages: [],
              pendingApprovals: [],
              events: [],
              sessionInfo: sampleSessionInfo,
              queuedPrompts: ['Queued 1'],
              queueHeld: true,
            };
          case 'acp_thread_session':
            return {
              linked: true,
              sessionId: 'acp_w2_1',
              threadId: 'th-w2',
              agentId: 'claude',
              agentName: 'Claude Code',
              status: 'working',
              notesAccess: true,
              workingDir: '/repo-wt',
              worktreePath: '/repo-wt',
              branch: 'feat/acp',
              acpSessionId: 'proto_w2',
              sessionInfo: sampleSessionInfo,
              queuedPrompts: ['Queued 1'],
              queueHeld: false,
              pendingApprovals: [],
            };
          case 'acp_message_take_back':
            return true;
          case 'acp_message_delivery':
            return { givenBack: true, reason: 'Nie udało się połączyć z „Laptop”.', order: 7 };
          case 'acp_thread_send':
            return {
              routed: true,
              sessionId: 'acp_w2_1',
              threadId: 'th-w2',
              agentId: 'claude',
              agentName: 'Claude Code',
              status: 'working',
              notesAccess: true,
              workingDir: '/repo-wt',
              worktreePath: '/repo-wt',
              branch: 'feat/acp',
              envMode: 'worktree',
              acpSessionId: 'proto_w2',
              queued: true,
              queuedPrompts: ['Prompt żółć'],
              deliveryId: 'delivery-7',
              sessionInfo: sampleSessionInfo,
            };
          case 'acp_thread_set_notes_access':
            return {
              ok: true,
              threadId: 'th-w2',
              notesAccess: false,
              sessionId: 'acp_w2_2',
              restarted: true,
            };
          case 'acp_thread_delegate':
            return {
              routed: true,
              sessionId: 'acp_child_1',
              threadId: 'th-child-1',
              agentId: 'codex',
              agentName: 'Codex',
              status: 'working',
              notesAccess: false,
              envMode: 'worktree',
              worktreePath: '/repo-child-wt',
              branch: 'agent/child-1',
            };
          default:
            return undefined;
        }
      });

      const managed = await acpAgentsManage({
        action: 'add',
        id: 'my-acp',
        name: 'Mój Agent ACP',
        command: '/usr/local/bin/my-acp',
        args: ['--stdio'],
      });
      expect(managed.customAgents).toHaveLength(1);
      expect(managed.message).toBe('Added custom ACP agent');
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_agents_manage',
        {
          action: 'add',
          id: 'my-acp',
          name: 'Mój Agent ACP',
          command: '/usr/local/bin/my-acp',
          args: ['--stdio'],
        },
        undefined,
      );

      const started = await acpSessionStart({
        agentId: 'claude',
        workingDir: '/repo',
        notesAccess: true,
        resumeSessionId: 'proto_prev',
        project: 'pantry',
        branch: 'main',
      });
      expect(started.notesAccess).toBe(true);
      expect(started.targetDeviceId).toBe('dev_1');
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_start',
        {
          agentId: 'claude',
          workingDir: '/repo',
          notesAccess: true,
          resumeSessionId: 'proto_prev',
          project: 'pantry',
          branch: 'main',
        },
        undefined,
      );

      const opt = await acpSessionSetOption('acp_w2_1', 'effort', 'high');
      expect(opt.ok).toBe(true);
      expect(opt.sessionInfo?.title).toBe('Refactor');
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_set_option',
        { sessionId: 'acp_w2_1', optionId: 'effort', value: 'high' },
        undefined,
      );

      const queued = await acpSessionQueue('acp_w2_1', 'Następne zadanie ąćę', true);
      expect(queued.queuedPrompts).toEqual(['Następne zadanie ąćę']);
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_queue',
        { sessionId: 'acp_w2_1', prompt: 'Następne zadanie ąćę', steer: true },
        undefined,
      );

      const resumed = await acpSessionResumeQueue('acp_w2_1');
      expect(resumed.ok).toBe(true);
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_session_resume_queue',
        { sessionId: 'acp_w2_1' },
        undefined,
      );

      const polled = await acpSessionPoll('acp_w2_1');
      expect(polled.notesAccess).toBe(true);
      expect(polled.queueHeld).toBe(true);
      expect(polled.queuedPrompts).toEqual(['Queued 1']);
      expect(polled.sessionInfo?.usage?.used).toBe(1200);

      const threadSession = await acpThreadSession({ threadId: 'th-w2', sync: false });
      expect(threadSession.notesAccess).toBe(true);
      expect(threadSession.worktreePath).toBe('/repo-wt');
      expect(threadSession.branch).toBe('feat/acp');
      expect(threadSession.acpSessionId).toBe('proto_w2');
      expect(threadSession.sessionInfo?.commands).toHaveLength(1);

      const sent = await acpThreadSend({
        threadId: 'th-w2',
        prompt: 'Prompt żółć',
        project: 'pantry',
        mode: 'build',
        agentId: 'claude',
        notesAccess: true,
        envMode: 'worktree',
        baseBranch: 'main',
        targetDeviceId: 'dev_1',
        deliveryMode: 'queue',
        autoStart: true,
        sessionOptions: { effort: 'high' },
      });
      expect(sent.queued).toBe(true);
      expect(sent.envMode).toBe('worktree');
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_send',
        {
          threadId: 'th-w2',
          prompt: 'Prompt żółć',
          project: 'pantry',
          mode: 'build',
          agentId: 'claude',
          notesAccess: true,
          envMode: 'worktree',
          baseBranch: 'main',
          targetDeviceId: 'dev_1',
          deliveryMode: 'queue',
          autoStart: true,
          sessionOptions: { effort: 'high' },
        },
        undefined,
      );

      expect(sent.deliveryId).toBe('delivery-7');
      expect(await acpMessageDelivery('delivery-7')).toEqual({
        givenBack: true,
        reason: 'Nie udało się połączyć z „Laptop”.',
        order: 7,
      });

      const notesRes = await acpThreadSetNotesAccess('th-w2', false);
      expect(notesRes).toEqual({
        ok: true,
        threadId: 'th-w2',
        notesAccess: false,
        sessionId: 'acp_w2_2',
        restarted: true,
      });
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_set_notes_access',
        { threadId: 'th-w2', notesAccess: false },
        undefined,
      );

      const delegated = await acpThreadDelegate({
        parentThreadId: 'th-w2',
        fromMessageId: 'm-1',
        targetAgentId: 'codex',
        prompt: 'Review PR',
        notesAccess: false,
        envMode: 'worktree',
        baseBranch: 'main',
      });
      expect(delegated.threadId).toBe('th-child-1');
      expect(delegated.branch).toBe('agent/child-1');
      expect(harness.invoke).toHaveBeenCalledWith(
        'acp_thread_delegate',
        {
          parentThreadId: 'th-w2',
          fromMessageId: 'm-1',
          targetAgentId: 'codex',
          prompt: 'Review PR',
          notesAccess: false,
          envMode: 'worktree',
          baseBranch: 'main',
        },
        undefined,
      );

      harness.invoke.mockResolvedValueOnce({
        routed: false,
        needsAcpSetup: true,
        setupReason: 'No ACP agent installed',
      });
      const setupNeeded = await acpThreadSend({ prompt: 'Hi' });
      expect(setupNeeded).toEqual({
        routed: false,
        needsAcpSetup: true,
        setupReason: 'No ACP agent installed',
      });
    });
  });

  describe('extension timers & notifications wrappers', () => {
    it('returns empty timer lists outside Tauri runtime', async () => {
      expect(await extVmListTimers()).toEqual({ timers: [] });
      expect(await extVmStopTimer('ext:silownia')).toEqual({ timers: [] });
      const unsubTimers = subscribeExtensionTimers(() => {});
      const unsubNotify = subscribeExtensionNotify(() => {});
      unsubTimers();
      unsubNotify();
    });

    it('invokes ext_vm_list_timers and ext_vm_stop_timer and subscribes to live events', async () => {
      const harness = installMockTauri((cmd, args) => {
        if (cmd === 'ext_vm_list_timers') {
          return {
            timers: [
              {
                id: 'ext:herbata',
                extensionId: 'herbata',
                timerId: 'default',
                extensionTitle: 'Herbata ąćęłńóśźż',
                label: 'Zielona herbata żółć',
                message: 'Gotowa!',
                totalSeconds: 180,
                remainingSeconds: 120,
                startedAtMs: 1_790_000_000_000,
                endAtMs: 1_790_000_180_000,
                nativeArmed: false,
              },
            ],
          };
        }
        if (cmd === 'ext_vm_stop_timer') {
          expect(args).toEqual({ id: 'ext:herbata' });
          return { timers: [] };
        }
        return undefined;
      });

      const listed = await extVmListTimers();
      expect(listed.timers).toHaveLength(1);
      expect(listed.timers[0]?.label).toBe('Zielona herbata żółć');
      expect(harness.invoke).toHaveBeenCalledWith('ext_vm_list_timers', {}, undefined);

      const stopped = await extVmStopTimer('ext:herbata');
      expect(stopped.timers).toEqual([]);
      expect(harness.invoke).toHaveBeenCalledWith(
        'ext_vm_stop_timer',
        { id: 'ext:herbata' },
        undefined,
      );

      const timerEvents: unknown[] = [];
      const notifyEvents: unknown[] = [];
      const stopTimers = subscribeExtensionTimers((ev) => timerEvents.push(ev));
      const stopNotify = subscribeExtensionNotify((ev) => notifyEvents.push(ev));
      await flushMicrotasks();

      harness.emitEvent(EXTENSION_TIMERS_EVENT, {
        timers: [],
        ended: [
          {
            id: 'ext:herbata',
            extensionId: 'herbata',
            timerId: 'default',
            extensionTitle: 'Herbata ąćęłńóśźż',
            label: 'Zielona herbata żółć',
            message: 'Gotowa!',
            seconds: 180,
            endedAtMs: 1_790_000_180_000,
            late: false,
          },
        ],
      });
      harness.emitEvent(EXTENSION_NOTIFY_EVENT, {
        id: 'ext-notify-1',
        extensionId: 'page:Powiadamiacz.md',
        extensionTitle: 'Powiadamiacz',
        title: 'Temat żółć',
        text: 'Treść ąćęłńóśźż',
        page: 'Łódź',
        pagePath: 'Żółć/Łódź.md',
        timestampMs: 1_790_000_000_000,
        deliveredOs: true,
      });

      expect(timerEvents).toHaveLength(1);
      expect(notifyEvents).toHaveLength(1);
      expect((notifyEvents[0] as { pagePath?: string }).pagePath).toBe('Żółć/Łódź.md');

      stopTimers();
      stopNotify();
      await flushMicrotasks();
      expect(harness.unregisterListener).toHaveBeenCalledWith(
        EXTENSION_TIMERS_EVENT,
        expect.any(Number),
      );
      expect(harness.unregisterListener).toHaveBeenCalledWith(
        EXTENSION_NOTIFY_EVENT,
        expect.any(Number),
      );
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:event|unlisten',
        expect.objectContaining({ event: EXTENSION_TIMERS_EVENT }),
        undefined,
      );
      expect(harness.invoke).toHaveBeenCalledWith(
        'plugin:event|unlisten',
        expect.objectContaining({ event: EXTENSION_NOTIFY_EVENT }),
        undefined,
      );
    });
  });
});
