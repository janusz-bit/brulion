import { beforeEach, describe, expect, it, vi } from 'vitest';

const core = vi.hoisted(() => ({ invoke: vi.fn(async (..._args: unknown[]) => null) }));
vi.mock('@tauri-apps/api/core', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tauri-apps/api/core')>()),
  invoke: core.invoke,
}));

type RetiringWindow = Window & {
  __TAURI_INTERNALS__?: unknown;
  __BRULION_RETIRE_PAGE__?: () => void;
  __BRULION_ANDROID_AUTOMATION__?: { pageSaved: () => void };
};
const win = window as RetiringWindow;

describe('the page of a window Android made anew', () => {
  const pageSaved = vi.fn();
  let bridge: typeof import('@/rpc/nativeBridge');

  beforeEach(async () => {
    // Fresh modules: the test setup has loaded the real ones, and a retired page stays retired.
    vi.resetModules();
    core.invoke.mockClear();
    pageSaved.mockReset();
    win.__TAURI_INTERNALS__ = {};
    win.__BRULION_ANDROID_AUTOMATION__ = { pageSaved };
    bridge = await import('@/rpc/nativeBridge');
    const { installAndroidRetire } = await import('./androidRetire');
    const uninstall = installAndroidRetire();
    return () => {
      uninstall();
      expect(win.__BRULION_RETIRE_PAGE__).toBeUndefined();
      delete win.__TAURI_INTERNALS__;
      delete win.__BRULION_ANDROID_AUTOMATION__;
    };
  });

  it('says that it is done only when every save has answered, a refused one too', async () => {
    const { FLUSH_ACTIVE_EDIT_EVENT } = await import('./draftFlush');
    let saved = () => {};
    const editor = (event: Event) => {
      const { promises } = (event as CustomEvent<{ promises: Promise<unknown>[] }>).detail;
      promises.push(new Promise<void>((resolve) => (saved = resolve)));
      promises.push(Promise.reject(new Error('conflict')));
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, editor);
    try {
      win.__BRULION_RETIRE_PAGE__!();
      await new Promise((resolve) => setTimeout(resolve, 20));
      expect(pageSaved).not.toHaveBeenCalled();
      saved();
      await vi.waitFor(() => expect(pageSaved).toHaveBeenCalledTimes(1));
    } finally {
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, editor);
    }
  });

  it('leaves Back, the bars and the secure flag to the new page', async () => {
    const commands = async () => {
      await bridge.setAndroidBackHandlerEnabled(true);
      await bridge.setAndroidSystemBars(true);
      await bridge.setAndroidSecureWindow(false, false);
    };
    await commands();
    expect(core.invoke).toHaveBeenCalledTimes(3);
    win.__BRULION_RETIRE_PAGE__!();
    await commands();
    expect(core.invoke).toHaveBeenCalledTimes(3);
  });
});
