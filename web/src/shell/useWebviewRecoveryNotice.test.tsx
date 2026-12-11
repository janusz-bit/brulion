import { act, cleanup, render, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { useWebviewRecoveryNotice } from './useWebviewRecoveryNotice';

function Shell({ ready }: { ready: boolean }) {
  useWebviewRecoveryNotice(ready);
  return null;
}

/** Stands in for the app: answers `webview_recovery_take` with each of `notices`, once each. */
function nativeApp(notices: unknown[]) {
  const invoke = vi.fn(async (command: unknown) =>
    command === 'webview_recovery_take' ? (notices.shift() ?? null) : undefined,
  );
  window.__TAURI_INTERNALS__ = { invoke, transformCallback: vi.fn(() => 0) };
  return invoke;
}

const asked = (invoke: ReturnType<typeof nativeApp>) =>
  invoke.mock.calls.filter(([command]) => command === 'webview_recovery_take').length;

describe('the notice after the app loaded the page again', () => {
  beforeEach(() => {
    useAppStore.getState().dispose();
    useAppStore.setState({ toasts: [], language: 'pl' });
  });

  afterEach(() => {
    cleanup();
    delete window.__TAURI_INTERNALS__;
    useAppStore.getState().dispose();
    useAppStore.setState({ toasts: [] });
  });

  it('says in the user\'s language that the view was loaded again, and stays until dismissed', async () => {
    const invoke = nativeApp([{ reason: 'crashed', times: 1 }]);
    render(<Shell ready />);
    await waitFor(() => expect(useAppStore.getState().toasts).toHaveLength(1));
    const [toast] = useAppStore.getState().toasts;
    expect(toast?.message).toBe(
      'Widok przestał działać i został wczytany ponownie. To, co było właśnie wpisywane, mogło przepaść.',
    );
    expect(toast?.tone).toBe('warning');
    expect(toast?.durationMs).toBe(0);
    expect(asked(invoke)).toBe(1);
  });

  it('names the memory when the WebView ended the process for it', async () => {
    useAppStore.setState({ language: 'en' });
    nativeApp([{ reason: 'memory', times: 2 }]);
    render(<Shell ready />);
    await waitFor(() => expect(useAppStore.getState().toasts).toHaveLength(1));
    expect(useAppStore.getState().toasts[0]?.message).toBe(
      'The view used too much memory and was loaded again. What you were typing at that moment may be lost.',
    );
  });

  it('is given once: a change of language asks again and hears nothing', async () => {
    const invoke = nativeApp([{ reason: 'crashed', times: 1 }]);
    render(<Shell ready />);
    await waitFor(() => expect(useAppStore.getState().toasts).toHaveLength(1));
    act(() => useAppStore.getState().dismissToast('webview-recovered'));
    expect(useAppStore.getState().toasts).toHaveLength(0);

    act(() => useAppStore.setState({ language: 'de' }));
    await waitFor(() => expect(asked(invoke)).toBe(2));
    await Promise.resolve();
    expect(useAppStore.getState().toasts).toHaveLength(0);
  });

  it('says nothing after an ordinary start', async () => {
    const invoke = nativeApp([]);
    render(<Shell ready />);
    await waitFor(() => expect(asked(invoke)).toBe(1));
    await Promise.resolve();
    expect(useAppStore.getState().toasts).toHaveLength(0);
  });

  it('does not ask before the app is ready, nor in a browser', async () => {
    const invoke = nativeApp([{ reason: 'crashed', times: 1 }]);
    const view = render(<Shell ready={false} />);
    await Promise.resolve();
    expect(asked(invoke)).toBe(0);
    view.unmount();

    // No native side at all (the WebAssembly build in a browser).
    delete window.__TAURI_INTERNALS__;
    render(<Shell ready />);
    await Promise.resolve();
    await Promise.resolve();
    expect(useAppStore.getState().toasts).toHaveLength(0);
  });

  it('keeps quiet when the app\'s answer cannot be read', async () => {
    window.__TAURI_INTERNALS__ = {
      invoke: vi.fn(async () => {
        throw new Error('no such command');
      }),
      transformCallback: vi.fn(() => 0),
    };
    render(<Shell ready />);
    await Promise.resolve();
    await Promise.resolve();
    expect(useAppStore.getState().toasts).toHaveLength(0);
  });
});
