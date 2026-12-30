import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BrulionClient, ExtViewResultDto } from '@/rpc';
import * as rpc from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { bareVmCommandId } from './extensionCommandId';
import { ExtensionHostView } from './ExtensionHostView';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeView(viewId: string, title: string, text: string): ExtViewResultDto {
  return {
    extensionId: 'demo-ext',
    viewId,
    title,
    root: { type: 'text', text, icon: '', tone: '', muted: false },
    logs: [],
    elapsedMs: 1,
  };
}

describe('ExtensionHostView', () => {
  beforeEach(() => {
    useAppStore.setState({
      client: null,
      language: 'pl',
      dark: true,
      vaultPath: '/vault',
      toasts: [],
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('drops stale out-of-order renders and stale rejections when viewId changes', async () => {
    const first = deferred<ExtViewResultDto>();
    const second = deferred<ExtViewResultDto>();
    const pushToast = vi.fn();
    useAppStore.setState({ pushToast });

    vi.spyOn(rpc, 'isTauriRuntime').mockReturnValue(true);
    const renderSpy = vi
      .spyOn(rpc, 'extVmRenderView')
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);

    const { rerender } = render(<ExtensionHostView extensionId="demo-ext" viewId="first" title="Demo" />);
    rerender(<ExtensionHostView extensionId="demo-ext" viewId="second" title="Demo" />);
    expect(renderSpy).toHaveBeenCalledTimes(2);

    await act(async () => {
      second.resolve(makeView('second', 'Nowy', 'Nowszy widok: zażółć gęślą jaźń'));
      await Promise.resolve();
    });
    expect(screen.getByText('Nowszy widok: zażółć gęślą jaźń')).toBeTruthy();

    await act(async () => {
      first.resolve(makeView('first', 'Stary', 'Stary widok nie może wrócić'));
      await Promise.resolve();
    });
    expect(screen.getByText('Nowszy widok: zażółć gęślą jaźń')).toBeTruthy();
    expect(screen.queryByText('Stary widok nie może wrócić')).toBeNull();
    expect(pushToast).not.toHaveBeenCalled();

    // Also verify a stale rejection does not show an error toast.
    const third = deferred<ExtViewResultDto>();
    const fourth = deferred<ExtViewResultDto>();
    renderSpy.mockReturnValueOnce(third.promise).mockReturnValueOnce(fourth.promise);
    rerender(<ExtensionHostView extensionId="demo-ext" viewId="third" title="Demo" />);
    rerender(<ExtensionHostView extensionId="demo-ext" viewId="fourth" title="Demo" />);

    await act(async () => {
      fourth.resolve(makeView('fourth', 'Czwarty', 'Czwarty widok: łąka'));
      third.reject(new Error('Stary błąd nie powinien się pojawić'));
      await Promise.resolve();
    });
    expect(screen.getByText('Czwarty widok: łąka')).toBeTruthy();
    expect(pushToast).not.toHaveBeenCalled();
  });

  it('opens the question a button of a browser view asks', async () => {
    const view = {
      ok: true,
      extensionId: 'nawyki',
      viewId: 'main',
      title: 'Nawyki',
      runtime: 'wasm-sandbox',
      root: {
        type: 'button',
        label: 'Odznacz nawyk',
        actionId: 'quick_checkin',
        payload: {},
        primary: true,
        tone: '',
        icon: '',
        hint: '',
        key: '',
      },
      logs: [],
      durationMs: 1,
    };
    const question = {
      serial: 4,
      extensionId: 'nawyki',
      extensionTitle: 'Nawyki',
      kind: 'choose',
      title: 'Co odhaczyć?',
      details: '',
      placeholder: '',
      options: ['Żółw i jaźń'],
      fields: [],
    };
    const call = vi.fn(async (_method: string, params: { action?: string }) =>
      params.action ? { ...view, question } : view,
    );
    useAppStore.setState({
      client: { call, dispose: vi.fn() } as unknown as BrulionClient,
      extensionQuestion: null,
    });
    render(<ExtensionHostView extensionId="nawyki" title="Nawyki" />);
    fireEvent.click(await screen.findByRole('button', { name: 'Odznacz nawyk' }));
    await waitFor(() => expect(useAppStore.getState().extensionQuestion).toEqual(question));
    act(() => useAppStore.setState({ extensionQuestion: null }));
  });

  it('a render that fails after the view is gone still shows its toast', async () => {
    const pending = deferred<ExtViewResultDto>();
    const pushToast = vi.fn();
    useAppStore.setState({ pushToast, client: null as unknown as BrulionClient });

    vi.spyOn(rpc, 'isTauriRuntime').mockReturnValue(true);
    vi.spyOn(rpc, 'extVmRenderView').mockReturnValueOnce(pending.promise);

    const { unmount } = render(<ExtensionHostView extensionId="demo-ext" viewId="main" title="Demo" />);
    unmount();

    await act(async () => {
      pending.reject(new Error('Błąd rozszerzenia: żółw'));
      await Promise.resolve();
    });

    expect(pushToast).toHaveBeenCalledWith(
      expect.objectContaining({
        message: 'Błąd rozszerzenia: żółw',
        tone: 'danger',
      }),
    );
  });
});

describe('bareVmCommandId', () => {
  it('strips the <extensionId>/ prefix', () => {
    expect(bareVmCommandId('silownia', 'silownia/log-workout')).toBe('log-workout');
  });

  it("keeps a bare id and another extension's prefix", () => {
    expect(bareVmCommandId('silownia', 'start')).toBe('start');
    expect(bareVmCommandId('silownia', 'nawyki/start')).toBe('nawyki/start');
    expect(bareVmCommandId('silownia', 'silownia')).toBe('silownia');
  });

  it('strips only one leading prefix and handles Polish ids', () => {
    expect(bareVmCommandId('ćwiczenia', 'ćwiczenia/ćwiczenia/żółć')).toBe('ćwiczenia/żółć');
  });
});
