import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { copySecretText } from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';
import { copySecret } from './copySecret';

const KEY = 'żółw-abcd-efgh-ijkl-mnop';

/** Stands in for the app's native side; `fail` names the commands that are refused. */
function nativeSide(fail: string[] = []) {
  const invoke = vi.fn(async (command: string) => {
    if (fail.includes(command)) {
      throw new Error(`${command} refused`);
    }
    return undefined;
  });
  window.__TAURI_INTERNALS__ = { invoke, transformCallback: vi.fn(() => 0) };
  return invoke;
}

/** The page's own clipboard; `null` takes it away. */
function pageClipboard(present = true) {
  const writeText = vi.fn(async () => {});
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: present ? { writeText } : undefined,
  });
  return writeText;
}

describe('copying a secret', () => {
  let writeText: ReturnType<typeof pageClipboard>;

  beforeEach(() => {
    writeText = pageClipboard();
  });

  afterEach(() => {
    delete window.__TAURI_INTERNALS__;
    pageClipboard(false);
    useAppStore.getState().dispose();
  });

  it('goes through the desktop app, which marks it for clipboard managers', async () => {
    for (const platform of ['linux', 'macos', 'windows'] as const) {
      const invoke = nativeSide();
      await copySecretText(KEY, platform);
      expect(invoke.mock.calls).toEqual([['clipboard_copy_secret', { text: KEY }, undefined]]);
    }
    expect(writeText).not.toHaveBeenCalled();
  });

  it('goes through the Android plugin, which marks it sensitive', async () => {
    const invoke = nativeSide();
    await copySecretText(KEY, 'android');
    expect(invoke.mock.calls).toEqual([
      ['plugin:brulion-android|copy_sensitive_clipboard', { text: KEY }, undefined],
    ]);
    expect(writeText).not.toHaveBeenCalled();
  });

  it('is an ordinary copy in a browser', async () => {
    await copySecretText(KEY, 'web');
    expect(writeText).toHaveBeenCalledWith(KEY);

    // A browser build's page inside some other shell: still the page's own clipboard.
    const invoke = nativeSide();
    await copySecretText(KEY, 'web');
    expect(invoke).not.toHaveBeenCalled();
    expect(writeText).toHaveBeenCalledTimes(2);
  });

  it('is an ordinary copy when the app cannot do it: better than none', async () => {
    nativeSide(['clipboard_copy_secret', 'plugin:brulion-android|copy_sensitive_clipboard']);
    await copySecretText(KEY, 'linux');
    await copySecretText(KEY, 'android');
    expect(writeText.mock.calls).toEqual([[KEY], [KEY]]);
  });

  it('says so when nothing could be copied at all', async () => {
    nativeSide(['clipboard_copy_secret']);
    pageClipboard(false);
    await expect(copySecretText(KEY, 'linux')).rejects.toThrow('Clipboard API unavailable');
    await expect(copySecretText(KEY, 'web')).rejects.toThrow('Clipboard API unavailable');
  });

  it('takes the platform from the app for the views that copy secrets', async () => {
    const invoke = nativeSide();
    useAppStore.setState({ platform: 'android' });
    await copySecret(KEY);
    useAppStore.setState({ platform: 'linux' });
    await copySecret(KEY);
    expect(invoke.mock.calls.map(([command]) => command)).toEqual([
      'plugin:brulion-android|copy_sensitive_clipboard',
      'clipboard_copy_secret',
    ]);
  });
});
