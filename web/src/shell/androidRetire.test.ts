import { beforeEach, describe, expect, it, vi } from 'vitest';

const core = vi.hoisted(() => ({ invoke: vi.fn(async (..._args: unknown[]) => null) }));
vi.mock('@tauri-apps/api/core', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tauri-apps/api/core')>()),
  invoke: core.invoke,
}));

type RetiringWindow = Window & {
  __TAURI_INTERNALS__?: unknown;
  __BRULION_RETIRE_PAGE__?: () => void;
};
const win = window as RetiringWindow;

describe('the page of a window Android made anew', () => {
  let bridge: typeof import('@/rpc/nativeBridge');

  beforeEach(async () => {
    // Fresh modules: the test setup has loaded the real ones, and a retired page stays retired.
    vi.resetModules();
    core.invoke.mockClear();
    win.__TAURI_INTERNALS__ = {};
    bridge = await import('@/rpc/nativeBridge');
    const { installAndroidRetire } = await import('./androidRetire');
    const uninstall = installAndroidRetire();
    return () => {
      uninstall();
      expect(win.__BRULION_RETIRE_PAGE__).toBeUndefined();
      delete win.__TAURI_INTERNALS__;
    };
  });

  it('has the editors send their text at once', async () => {
    const { FLUSH_ACTIVE_EDIT_EVENT } = await import('./draftFlush');
    const sent = vi.fn();
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, sent);
    try {
      win.__BRULION_RETIRE_PAGE__!();
      expect(sent).toHaveBeenCalledTimes(1);
    } finally {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, sent);
    }
  });

  it('sends the text that waits behind a save without an answer', async () => {
    const { sentIsSaved } = await import('./androidRetire');
    const sent: string[] = [];
    const save = sentIsSaved((text: string) => {
      sent.push(text);
      return new Promise<void>(() => {});
    });
    // An editor's queue: the next save goes when the last one is done.
    let queue = save('pierwsze');
    queue = queue.then(() => save('pierwsze i drugie'));
    await new Promise((resolve) => setTimeout(resolve, 10));
    expect(sent).toEqual(['pierwsze']);

    win.__BRULION_RETIRE_PAGE__!();
    await queue;
    expect(sent).toEqual(['pierwsze', 'pierwsze i drugie']);
  });

  it('still reports a save that fails while the page has its window', async () => {
    const { sentIsSaved } = await import('./androidRetire');
    await expect(sentIsSaved(() => Promise.reject(new Error('conflict')))()).rejects.toThrow('conflict');
  });

  it('leaves the plugin to the new page, and only the plugin', async () => {
    void bridge.setAndroidBackHandlerEnabled(true);
    void bridge.publishAndroidWidgetSnapshot('{}');
    expect(core.invoke).toHaveBeenCalledTimes(2);

    win.__BRULION_RETIRE_PAGE__!();
    void bridge.setAndroidBackHandlerEnabled(false);
    void bridge.setAndroidSystemBars(true);
    void bridge.setAndroidSecureWindow(false, false);
    void bridge.publishAndroidWidgetSnapshot('{}');
    expect(core.invoke).toHaveBeenCalledTimes(2);

    void bridge.diagGetLogs({ limit: 1 });
    expect(core.invoke).toHaveBeenCalledTimes(3);
  });
});
