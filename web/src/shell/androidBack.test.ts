import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';

const native = vi.hoisted(() => ({ setAndroidBackHandlerEnabled: vi.fn() }));
vi.mock('@/rpc/nativeBridge', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/rpc/nativeBridge')>()),
  ...native,
}));

// The test setup has loaded the store, and with it the module and the real bridge.
let tellNativeBack: (enabled: boolean) => Promise<void>;
beforeAll(async () => {
  vi.resetModules();
  ({ tellNativeBack } = await import('./androidBack'));
});

/** The plugin's side: a command takes effect when `arrive` lets it, in any order. */
function slowPlugin() {
  const onTheWay: Array<() => void> = [];
  const state = { enabled: false, onTheWay };
  native.setAndroidBackHandlerEnabled.mockImplementation(
    (enabled: boolean) =>
      new Promise<void>((resolve) => {
        onTheWay.push(() => {
          state.enabled = enabled;
          resolve();
        });
      }),
  );
  return state;
}

/** Lets everything sent arrive, the newest command first. */
async function arriveNewestFirst(onTheWay: Array<() => void>) {
  while (onTheWay.length > 0) {
    onTheWay.pop()!();
    await Promise.resolve();
    await Promise.resolve();
  }
}

afterEach(() => {
  native.setAndroidBackHandlerEnabled.mockReset();
});

describe('tellNativeBack', () => {
  it('leaves the plugin with the last answer, however the commands travel', async () => {
    const plugin = slowPlugin();
    // The window takes the focus back, and the shared text opens its sheet.
    void tellNativeBack(false);
    void tellNativeBack(true);
    await arriveNewestFirst(plugin.onTheWay);
    expect(plugin.enabled).toBe(true);

    void tellNativeBack(true);
    void tellNativeBack(false);
    await arriveNewestFirst(plugin.onTheWay);
    expect(plugin.enabled).toBe(false);
  });

  it('skips answers that were replaced while a command was on its way', async () => {
    const plugin = slowPlugin();
    void tellNativeBack(true);
    void tellNativeBack(false);
    void tellNativeBack(true);
    void tellNativeBack(false);
    await arriveNewestFirst(plugin.onTheWay);
    expect(native.setAndroidBackHandlerEnabled.mock.calls).toEqual([[true], [false]]);
  });

  it('goes on after a command that failed', async () => {
    native.setAndroidBackHandlerEnabled.mockRejectedValueOnce(new Error('no plugin'));
    await expect(tellNativeBack(true)).rejects.toThrow('no plugin');
    native.setAndroidBackHandlerEnabled.mockResolvedValue(undefined);
    await tellNativeBack(true);
    expect(native.setAndroidBackHandlerEnabled.mock.calls).toEqual([[true], [true]]);
  });
});
