import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { longPress, rightClick, setViewport, useLongPressTimers } from '@/test/contextMenuUtils';
import { resetOverlayStackForTests } from './overlayStack';
import { TabStrip } from './TabStrip';

const calls: { method: string; params: unknown }[] = [];

function recordingTransport(): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
}

async function openTabs(destinations: ('tasks' | 'calendar')[] = ['tasks', 'calendar']) {
  await act(async () => {
    await useAppStore.getState().bootstrap(new BrulionClient(recordingTransport()));
  });
  for (const destination of destinations) {
    await act(async () => {
      await useAppStore.getState().navigate({ destination }, { newTab: true });
    });
  }
}

function tabElements(): HTMLElement[] {
  return within(screen.getByRole('tablist')).getAllByRole('tab');
}

describe('TabStrip context menu', () => {
  beforeEach(() => {
    window.localStorage.clear();
    calls.length = 0;
    resetOverlayStackForTests();
    setViewport(1280, 900);
  });
  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
  });

  it('opens at the pointer on a right-click, with Pin and Close, without changing the selected tab', async () => {
    await openTabs();
    render(<TabStrip />);
    const tabs = tabElements();
    const activeBefore = useAppStore.getState().activeTabId;
    const first = tabs[0]!;
    expect(first).toHaveAttribute('aria-selected', 'false');

    const event = rightClick(first, 120, 40);

    expect(event.defaultPrevented).toBe(true);
    const menu = screen.getByTestId('tab-context-menu');
    expect(menu).toHaveAttribute('role', 'menu');
    expect(menu.style.left).toBe('120px');
    expect(menu.style.top).toBe('40px');
    expect(screen.getByTestId('tab-ctx-pin')).toHaveTextContent('Pin tab');
    expect(screen.getByTestId('tab-ctx-close')).toHaveTextContent('Close tab');
    // Right-clicking a tab is not selecting it.
    expect(useAppStore.getState().activeTabId).toBe(activeBefore);
  });

  it('offers the same actions as the inline buttons: a pinned tab has Unpin and no Close', async () => {
    await openTabs();
    const first = useAppStore.getState().tabs[0]!;
    const next = await useAppStore.getState().client!.call('tabs.pin', { tabId: first.id, pinned: true });
    act(() => useAppStore.setState({ tabs: next.tabs, activeTabId: next.activeTabId }));
    render(<TabStrip />);
    const pinned = tabElements().find((el) => el.dataset.tabId === first.id)!;
    expect(within(pinned).queryByRole('button', { name: /^Close tab/ })).toBeNull();

    rightClick(pinned);

    expect(screen.getByTestId('tab-ctx-pin')).toHaveTextContent('Unpin tab');
    expect(screen.queryByTestId('tab-ctx-close')).toBeNull();
  });

  it('has no Close for the only tab, as the strip draws no close button for it', async () => {
    await openTabs([]);
    while (useAppStore.getState().tabs.length > 1) {
      await act(async () => {
        await useAppStore.getState().closeTab(useAppStore.getState().tabs[0]!.id);
      });
    }
    render(<TabStrip />);
    const only = tabElements();
    expect(only).toHaveLength(1);
    expect(within(only[0]!).queryByRole('button', { name: /^Close tab/ })).toBeNull();

    rightClick(only[0]!);

    expect(screen.getByTestId('tab-ctx-pin')).toBeInTheDocument();
    expect(screen.queryByTestId('tab-ctx-close')).toBeNull();
  });

  it('Pin runs tabs.pin exactly as the inline pin button does, and closes the menu', async () => {
    await openTabs();
    render(<TabStrip />);
    const target = tabElements()[1]!;
    const id = target.dataset.tabId!;
    rightClick(target);
    calls.length = 0;

    fireEvent.click(screen.getByTestId('tab-ctx-pin'));

    await waitFor(() => expect(calls).toContainEqual({ method: 'tabs.pin', params: { tabId: id, pinned: true } }));
    expect(screen.queryByTestId('tab-context-menu')).toBeNull();
    await waitFor(() => expect(useAppStore.getState().tabs.find((tab) => tab.id === id)?.pinned).toBe(true));
  });

  it('Close closes that tab', async () => {
    await openTabs();
    render(<TabStrip />);
    const before = useAppStore.getState().tabs.length;
    const target = tabElements()[0]!;
    const id = target.dataset.tabId!;
    rightClick(target);

    fireEvent.click(screen.getByTestId('tab-ctx-close'));

    await waitFor(() => expect(useAppStore.getState().tabs).toHaveLength(before - 1));
    expect(useAppStore.getState().tabs.some((tab) => tab.id === id)).toBe(false);
  });

  it('closes on Escape and gives the focus back to the tab', async () => {
    await openTabs();
    render(<TabStrip />);
    const target = tabElements()[0]!;
    const titleButton = target.querySelector<HTMLElement>('.shell-tab__title')!;
    rightClick(target);
    expect(screen.getByTestId('tab-context-menu')).toBeInTheDocument();

    fireEvent.keyDown(screen.getByTestId('tab-ctx-pin'), { key: 'Escape' });

    expect(screen.queryByTestId('tab-context-menu')).toBeNull();
    expect(titleButton).toHaveFocus();
  });

  it('opens from the keyboard: the ContextMenu key and Shift+F10 on the focused tab', async () => {
    await openTabs();
    render(<TabStrip />);
    const titleButton = tabElements()[0]!.querySelector<HTMLElement>('.shell-tab__title')!;
    titleButton.focus();

    fireEvent.keyDown(titleButton, { key: 'ContextMenu' });
    expect(screen.getByTestId('tab-context-menu')).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('tab-ctx-pin'), { key: 'Escape' });
    expect(screen.queryByTestId('tab-context-menu')).toBeNull();
    expect(titleButton).toHaveFocus();

    fireEvent.keyDown(titleButton, { key: 'F10', shiftKey: true });
    expect(screen.getByTestId('tab-context-menu')).toBeInTheDocument();
    // F10 without Shift is not the key.
    fireEvent.keyDown(screen.getByTestId('tab-ctx-pin'), { key: 'Escape' });
    fireEvent.keyDown(titleButton, { key: 'F10' });
    expect(screen.queryByTestId('tab-context-menu')).toBeNull();
  });

  it('opens on a touch long-press as a sheet on the phone, and the release click does not select the tab', async () => {
    setViewport(390, 844);
    await openTabs();
    render(<TabStrip />);
    const target = tabElements()[0]!;
    const titleButton = target.querySelector<HTMLElement>('.shell-tab__title')!;
    const activeBefore = useAppStore.getState().activeTabId;
    useLongPressTimers();

    longPress(target);
    fireEvent.click(titleButton);

    const menu = screen.getByTestId('tab-context-menu');
    expect(menu).toHaveAttribute('data-placement', 'sheet');
    expect(useAppStore.getState().activeTabId).toBe(activeBefore);
  });

  it('leaves the system menu over a selected piece of text', async () => {
    await openTabs();
    render(<TabStrip />);
    const target = tabElements()[0]!;
    const selection = vi.spyOn(window, 'getSelection').mockReturnValue({
      isCollapsed: false,
      toString: () => 'Zażółć gęślą jaźń',
    } as unknown as Selection);

    const event = rightClick(target);

    expect(event.defaultPrevented).toBe(false);
    expect(screen.queryByTestId('tab-context-menu')).toBeNull();
    selection.mockRestore();
  });
});
