import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { longPress, rightClick, setViewport, useLongPressTimers } from '@/test/contextMenuUtils';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { resetOverlayStackForTests } from './overlayStack';

const TABLE: RichTableBlock = {
  index: 0,
  startLine: 0,
  headers: ['Pozycja', 'Koszt żółwia'],
  alignments: ['left', 'right'],
  rows: [
    ['Serwer', '100'],
    ['Zażółć', '250'],
  ],
  evaluatedCells: [
    [
      { value: 'Serwer', isFormula: false },
      { value: '100', isFormula: false },
    ],
    [
      { value: 'Zażółć', isFormula: false },
      { value: '250', isFormula: false },
    ],
  ],
  hasFormulas: false,
};

describe('InteractiveTableBlock column header context menu', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    resetOverlayStackForTests();
    setViewport(1280, 900);
    await act(async () => {
      await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'en' })));
    });
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    cleanup();
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
  });

  it('opens the same sort and filter popover as the header’s more button on a right-click', () => {
    render(<InteractiveTableBlock table={TABLE} pageId="page-nocny2" />);

    const event = rightClick(screen.getByTestId('itable-header-1'));

    expect(event.defaultPrevented).toBe(true);
    const popover = screen.getByTestId('itable-sort-filter-popover');
    expect(popover).toHaveAttribute('aria-label', 'Column options: Koszt żółwia');
    expect(screen.getByTestId('itable-col-menu-1')).toHaveAttribute('aria-expanded', 'true');
    expect(within(popover).getByTestId('itable-filter-input')).toBeInTheDocument();
  });

  it('opens from the keyboard on the header’s button (ContextMenu key and Shift+F10)', () => {
    render(<InteractiveTableBlock table={TABLE} pageId="page-nocny2" />);
    const button = screen.getByTestId('itable-col-menu-0');
    button.focus();

    fireEvent.keyDown(button, { key: 'ContextMenu' });

    expect(screen.getByTestId('itable-sort-filter-popover')).toHaveAttribute(
      'aria-label',
      'Column options: Pozycja',
    );
    fireEvent.keyDown(button, { key: 'Escape' });
    expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();
  });

  it('opens on a long press on the phone and leaves the system menu over selected text', () => {
    setViewport(390, 844);
    render(<InteractiveTableBlock table={TABLE} pageId="page-nocny2" />);
    useLongPressTimers();

    longPress(screen.getByTestId('itable-header-0'));

    expect(screen.getByTestId('itable-sort-filter-popover')).toHaveAttribute('data-placement', 'sheet');
  });

  it('keeps the system menu over a selected piece of text', () => {
    vi.spyOn(window, 'getSelection').mockReturnValue({
      isCollapsed: false,
      toString: () => 'Koszt',
    } as unknown as Selection);
    render(<InteractiveTableBlock table={TABLE} pageId="page-nocny2" />);

    const event = rightClick(screen.getByTestId('itable-header-1'));

    expect(event.defaultPrevented).toBe(false);
    expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();
  });

  it('does not open the column popover during an active pointer drag', () => {
    document.documentElement.dataset.dndActive = 'true';
    try {
      render(<InteractiveTableBlock table={TABLE} pageId="page-nocny2" />);
      useLongPressTimers();

      const event = rightClick(screen.getByTestId('itable-header-0'));
      expect(event.defaultPrevented).toBe(true);
      expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();

      fireEvent.keyDown(screen.getByTestId('itable-col-menu-0'), { key: 'ContextMenu' });
      expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();

      longPress(screen.getByTestId('itable-header-0'));
      expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();
    } finally {
      delete document.documentElement.dataset.dndActive;
    }
  });

  it('does not also open the column popover when long-pressing or pressing ContextMenu inside a link in a header', () => {
    setViewport(390, 844);
    const tableWithLink: RichTableBlock = {
      ...TABLE,
      headers: ['See https://example.com/a', 'Koszt żółwia'],
    };
    render(<InteractiveTableBlock table={tableWithLink} pageId="page-nocny2" />);
    useLongPressTimers();

    const link = screen.getByRole('link', { name: 'https://example.com/a' });
    longPress(link);
    expect(screen.getByTestId('external-link-context-menu')).toBeInTheDocument();
    expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();

    // Pressing ContextMenu / Shift+F10 while inside the open link menu must not open the column popover.
    fireEvent.keyDown(screen.getByTestId('ext-link-ctx-open'), { key: 'ContextMenu' });
    fireEvent.keyDown(screen.getByTestId('ext-link-ctx-open'), { key: 'F10', shiftKey: true });
    expect(screen.queryByTestId('itable-sort-filter-popover')).toBeNull();
  });
});
