import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Menu } from '@/components';
import { longPress, rightClick, setViewport, useLongPressTimers } from '@/test/contextMenuUtils';
import { isContextMenuKey, MenuEventShield, useItemContextMenu } from './itemContextMenu';
import { resetOverlayStackForTests } from './overlayStack';

const ITEMS = [
  { id: 'a', title: 'Zażółć', menu: true },
  { id: 'b', title: 'Gęślą', menu: false },
];

function List({ onRowClick = () => {} }: { onRowClick?: () => void }) {
  const menu = useItemContextMenu<(typeof ITEMS)[number]>((item) => item.menu);
  return (
    <div>
      {ITEMS.map((item) => (
        <div key={item.id} role="presentation" data-testid={`row-${item.id}`} {...menu.bind(item)}>
          <button type="button" data-testid={`btn-${item.id}`} onClick={onRowClick}>
            {item.title}
          </button>
          <input aria-label={`field-${item.id}`} />
        </div>
      ))}
      <Menu
        open={menu.menuState !== null}
        onClose={menu.close}
        anchor={menu.menuState ? { x: menu.menuState.x, y: menu.menuState.y } : null}
        returnFocusTo={menu.menuState?.returnFocusTo ?? null}
        aria-label="Menu"
        entries={[{ id: 'go', label: menu.menuState?.payload.title ?? '', run: () => {} }]}
        itemTestIdPrefix="item-"
        testId="menu"
      />
    </div>
  );
}

describe('useItemContextMenu', () => {
  beforeEach(() => {
    resetOverlayStackForTests();
    setViewport(1280, 900);
  });
  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    resetOverlayStackForTests();
  });

  it('opens at the pointer with the payload of the row that was clicked, replacing an open menu', () => {
    render(<List />);
    rightClick(screen.getByTestId('row-a'), 30, 40);
    expect(screen.getByTestId('item-go')).toHaveTextContent('Zażółć');
    expect(screen.getByTestId('menu').style.left).toBe('30px');
  });

  it('binds nothing for an item without a menu: its right-click is not prevented and not opened', () => {
    render(<List />);
    const event = rightClick(screen.getByTestId('row-b'));
    expect(event.defaultPrevented).toBe(false);
    expect(screen.queryByTestId('menu')).toBeNull();
    // Nor does the key do anything there.
    fireEvent.keyDown(screen.getByTestId('btn-b'), { key: 'ContextMenu' });
    expect(screen.queryByTestId('menu')).toBeNull();
  });

  it('keeps the system menu over an editable field of the row', () => {
    render(<List />);
    const event = rightClick(screen.getByLabelText('field-a'));
    expect(event.defaultPrevented).toBe(false);
    expect(screen.queryByTestId('menu')).toBeNull();
  });

  it('stops the event so an outer row’s menu does not open as well', () => {
    const outer = vi.fn();
    render(
      <div role="presentation" onContextMenu={outer}>
        <List />
      </div>,
    );
    rightClick(screen.getByTestId('row-a'));
    expect(outer).not.toHaveBeenCalled();
  });

  it('opens from the key at the row’s lower left corner and returns the focus to the focused control', () => {
    render(<List />);
    const button = screen.getByTestId('btn-a');
    button.focus();
    vi.spyOn(screen.getByTestId('row-a'), 'getBoundingClientRect').mockReturnValue({
      left: 10,
      bottom: 90,
      top: 50,
      right: 200,
      width: 190,
      height: 40,
      x: 10,
      y: 50,
      toJSON: () => ({}),
    });

    const notPrevented = fireEvent.keyDown(button, { key: 'ContextMenu' });

    expect(notPrevented).toBe(false);
    const menu = screen.getByTestId('menu');
    expect(menu.style.left).toBe('10px');
    expect(menu.style.top).toBe('90px');
    fireEvent.keyDown(screen.getByTestId('item-go'), { key: 'Escape' });
    expect(button).toHaveFocus();
  });

  it('ignores the key inside an editable field and other keys', () => {
    render(<List />);
    fireEvent.keyDown(screen.getByLabelText('field-a'), { key: 'ContextMenu' });
    fireEvent.keyDown(screen.getByTestId('btn-a'), { key: 'F10' });
    fireEvent.keyDown(screen.getByTestId('btn-a'), { key: 'Enter' });
    expect(screen.queryByTestId('menu')).toBeNull();
  });

  it('opens on a touch held, swallows its release click and ignores the contextmenu Android sends after it', () => {
    const onRowClick = vi.fn();
    render(<List onRowClick={onRowClick} />);
    useLongPressTimers();

    longPress(screen.getByTestId('row-a'), 50, 60);
    fireEvent.click(screen.getByTestId('btn-a'));
    const event = rightClick(screen.getByTestId('row-a'), 300, 300);

    expect(screen.getByTestId('menu').style.left).toBe('50px');
    expect(onRowClick).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(true);
  });

  it('opens nothing on a long press over an editable field', () => {
    render(<List />);
    useLongPressTimers();
    longPress(screen.getByLabelText('field-a'));
    expect(screen.queryByTestId('menu')).toBeNull();
  });

  it('lets touch pointerdown bubble to window so AppLock inactivity tracking still sees touches', () => {
    const windowPointerDown = vi.fn();
    window.addEventListener('pointerdown', windowPointerDown);
    try {
      render(<List />);
      useLongPressTimers();
      longPress(screen.getByTestId('row-a'), 50, 60);
      expect(screen.getByTestId('menu')).toBeInTheDocument();
      expect(windowPointerDown).toHaveBeenCalledTimes(1);
    } finally {
      window.removeEventListener('pointerdown', windowPointerDown);
    }
  });

  it('does not open on right-click, keyboard, or long press while a pointer drag is active', () => {
    document.documentElement.dataset.dndActive = 'true';
    try {
      const outer = vi.fn();
      render(
        <div role="presentation" onContextMenu={outer}>
          <List />
        </div>,
      );
      useLongPressTimers();

      const event = rightClick(screen.getByTestId('row-a'));
      expect(event.defaultPrevented).toBe(true);
      expect(outer).not.toHaveBeenCalled();
      expect(screen.queryByTestId('menu')).toBeNull();

      fireEvent.keyDown(screen.getByTestId('btn-a'), { key: 'ContextMenu' });
      fireEvent.keyDown(screen.getByTestId('btn-a'), { key: 'F10', shiftKey: true });
      expect(screen.queryByTestId('menu')).toBeNull();

      longPress(screen.getByTestId('row-a'), 50, 60);
      expect(screen.queryByTestId('menu')).toBeNull();
    } finally {
      delete document.documentElement.dataset.dndActive;
    }
  });
});

describe('isContextMenuKey', () => {
  it('is the ContextMenu key and Shift+F10 only (without extra modifiers)', () => {
    expect(isContextMenuKey({ key: 'ContextMenu', shiftKey: false })).toBe(true);
    expect(isContextMenuKey({ key: 'F10', shiftKey: true })).toBe(true);
    expect(isContextMenuKey({ key: 'F10', shiftKey: false })).toBe(false);
    expect(isContextMenuKey({ key: 'Enter', shiftKey: true })).toBe(false);
    expect(isContextMenuKey({ key: 'F10', shiftKey: true, ctrlKey: true })).toBe(false);
    expect(isContextMenuKey({ key: 'F10', shiftKey: true, altKey: true })).toBe(false);
    expect(isContextMenuKey({ key: 'ContextMenu', shiftKey: false, metaKey: true })).toBe(false);
  });
});

describe('MenuEventShield', () => {
  it('keeps clicks, right-clicks, and ContextMenu/Shift+F10 keys from reaching the row around it', () => {
    const rowClick = vi.fn();
    const rowMenu = vi.fn();
    const rowKey = vi.fn();
    render(
      <div role="presentation" onClick={rowClick} onContextMenu={rowMenu} onKeyDown={rowKey}>
        <MenuEventShield>
          <button type="button">item</button>
        </MenuEventShield>
      </div>,
    );
    const btn = screen.getByRole('button', { name: 'item' });
    fireEvent.click(btn);
    fireEvent.contextMenu(btn);
    fireEvent.keyDown(btn, { key: 'ContextMenu' });
    fireEvent.keyDown(btn, { key: 'F10', shiftKey: true });
    expect(rowClick).not.toHaveBeenCalled();
    expect(rowMenu).not.toHaveBeenCalled();
    expect(rowKey).not.toHaveBeenCalled();
  });
});
