import { act, fireEvent, render, screen } from '@testing-library/react';
import { useRef, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { handleAndroidBack } from '@/shell/androidBack';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { Button } from './Button';
import { LONG_PRESS_MS, Menu, useContextMenu, type MenuEntry } from './Menu';

/** jsdom has no PointerEvent: a MouseEvent carrying the pointer's id and type, as the browser sends. */
function pointer(
  type: 'pointerdown' | 'pointermove' | 'pointerup',
  target: Element,
  init: { pointerId: number; pointerType: string; clientX?: number; clientY?: number },
) {
  const event = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    clientX: init.clientX ?? 0,
    clientY: init.clientY ?? 0,
  });
  Object.defineProperty(event, 'pointerId', { value: init.pointerId });
  Object.defineProperty(event, 'pointerType', { value: init.pointerType });
  fireEvent(target, event);
}

function setViewport(width: number, height = 800) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: height });
  fireEvent(window, new Event('resize'));
}

function entries(run: (id: string) => void, checked = { hidden: false, sort: 'name' }): MenuEntry[] {
  return [
    { id: 'rename', label: 'Zmień nazwę', shortcut: 'F2', run: () => run('rename') },
    { id: 'copy', label: 'Kopiuj link', disabled: true, run: () => run('copy') },
    { id: 'zazolc', label: 'Zażółć gęślą jaźń', run: () => run('zazolc') },
    { kind: 'separator', id: 'sep' },
    {
      kind: 'checkbox',
      id: 'hidden',
      label: 'Pokazuj ukryte',
      checked: checked.hidden,
      keepOpen: true,
      run: () => run('hidden'),
    },
    {
      kind: 'group',
      id: 'sort',
      label: 'Sortuj według',
      entries: [
        { kind: 'radio', id: 'name', label: 'Nazwa', checked: checked.sort === 'name', run: () => run('name') },
        { kind: 'radio', id: 'date', label: 'Data', checked: checked.sort === 'date', run: () => run('date') },
      ],
    },
    { id: 'delete', label: 'Usuń', danger: true, run: () => run('delete') },
  ];
}

function MenuHarness({ run = () => {} }: { run?: (id: string) => void }) {
  const [open, setOpen] = useState(false);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  return (
    <>
      <Button ref={triggerRef} data-testid="trigger" onClick={() => setOpen((v) => !v)}>
        Działania
      </Button>
      <Button data-testid="after">Dalej</Button>
      <Menu
        open={open}
        onClose={() => setOpen(false)}
        anchor={{ element: triggerRef.current }}
        triggerRef={triggerRef}
        aria-label="Działania na stronie"
        entries={entries(run)}
        itemTestIdPrefix="m-"
        testId="menu"
      />
    </>
  );
}

function openMenu() {
  const trigger = screen.getByTestId('trigger');
  trigger.focus();
  fireEvent.click(trigger);
  return screen.getByRole('menu', { name: 'Działania na stronie' });
}

describe('Menu', () => {
  beforeEach(() => {
    resetOverlayStackForTests();
    setViewport(1280, 800);
  });
  afterEach(() => resetOverlayStackForTests());

  it('renders menu roles: items, a checkbox item, radio items in a labelled group, separators', () => {
    render(<MenuHarness />);
    const menu = openMenu();
    expect(menu).toHaveClass('eo-popover', 'b-menu');
    expect(screen.getAllByRole('menuitem').map((el) => el.textContent)).toEqual([
      'Zmień nazwęF2',
      'Kopiuj link',
      'Zażółć gęślą jaźń',
      'Usuń',
    ]);
    expect(screen.getByRole('menuitemcheckbox', { name: 'Pokazuj ukryte' })).toHaveAttribute(
      'aria-checked',
      'false',
    );
    expect(screen.getByRole('menuitemradio', { name: 'Nazwa' })).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByRole('group', { name: 'Sortuj według' })).toBeInTheDocument();
    expect(menu.querySelector('.eo-menu__sep[aria-hidden="true"]')).not.toBeNull();
    expect(screen.getByTestId('m-delete')).toHaveClass('eo-menu__item--danger');
    // A disabled item is announced, not removed.
    expect(screen.getByTestId('m-copy')).toHaveAttribute('aria-disabled', 'true');
  });

  it('moves a roving focus with the arrows (wrapping, skipping a disabled item), Home and End', () => {
    render(<MenuHarness />);
    openMenu();
    expect(screen.getByTestId('m-rename')).toHaveFocus();
    expect(screen.getByTestId('m-rename')).toHaveAttribute('tabindex', '0');
    const menu = screen.getByTestId('menu');
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(screen.getByTestId('m-zazolc')).toHaveFocus();
    expect(screen.getByTestId('m-copy')).toHaveAttribute('tabindex', '-1');
    fireEvent.keyDown(menu, { key: 'End' });
    expect(screen.getByTestId('m-delete')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowDown' });
    expect(screen.getByTestId('m-rename')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'ArrowUp' });
    expect(screen.getByTestId('m-delete')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'Home' });
    expect(screen.getByTestId('m-rename')).toHaveFocus();
  });

  it('jumps to the next item starting with a typed letter, Polish letters included', () => {
    render(<MenuHarness />);
    openMenu();
    const menu = screen.getByTestId('menu');
    fireEvent.keyDown(menu, { key: 'z' });
    expect(screen.getByTestId('m-zazolc')).toHaveFocus();
    fireEvent.keyDown(menu, { key: 'U' });
    expect(screen.getByTestId('m-delete')).toHaveFocus();
  });

  it('runs an item and closes on a click; a keepOpen item stays open', () => {
    const run = vi.fn();
    render(<MenuHarness run={run} />);
    openMenu();
    fireEvent.click(screen.getByTestId('m-hidden'));
    expect(run).toHaveBeenCalledWith('hidden');
    expect(screen.getByTestId('menu')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('m-copy'));
    expect(run).not.toHaveBeenCalledWith('copy');
    expect(screen.getByTestId('menu')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('m-zazolc'));
    expect(run).toHaveBeenCalledWith('zazolc');
    expect(screen.queryByTestId('menu')).toBeNull();
    expect(screen.getByTestId('trigger')).toHaveFocus();
  });

  it('closes on Escape, on Tab and on Android Back, giving the focus back to its trigger', () => {
    render(<MenuHarness />);
    openMenu();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('menu')).toBeNull();
    expect(screen.getByTestId('trigger')).toHaveFocus();

    openMenu();
    fireEvent.keyDown(screen.getByTestId('menu'), { key: 'Tab' });
    expect(screen.queryByTestId('menu')).toBeNull();
    expect(screen.getByTestId('trigger')).toHaveFocus();

    openMenu();
    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(screen.queryByTestId('menu')).toBeNull();
    expect(screen.getByTestId('trigger')).toHaveFocus();
  });

  it('starts its roving focus on the checked radio item', () => {
    render(
      <Menu
        open
        onClose={() => {}}
        anchor={{ x: 10, y: 10 }}
        aria-label="Sortowanie"
        entries={[
          { kind: 'radio', id: 'a', label: 'Nazwa', checked: false, run: () => {} },
          { kind: 'radio', id: 'b', label: 'Data zmiany', checked: true, run: () => {} },
        ]}
      />,
    );
    expect(screen.getByRole('menuitemradio', { name: 'Data zmiany' })).toHaveFocus();
  });

  it('draws the m10a look with its own item classes', () => {
    render(
      <Menu
        open
        onClose={() => {}}
        anchor={{ x: 10, y: 10 }}
        look="m10a"
        aria-label="Powiększenie"
        testId="zoom"
        entries={[{ id: '100', label: '100%', run: () => {} }]}
      />,
    );
    expect(screen.getByTestId('zoom')).toHaveClass('m10a-popover', 'm10a-menu', 'b-menu');
    expect(screen.getByRole('menuitem', { name: '100%' })).toHaveClass('m10a-menu__item');
  });

  it('is a bottom sheet in the phone shell', () => {
    setViewport(412, 915);
    render(<MenuHarness />);
    const menu = openMenu();
    expect(menu).toHaveClass('eo-sheet', 'b-popover-sheet');
    expect(menu).not.toHaveClass('m10a-popover');
  });

  it('syncs DOM focus with hover so pressing Enter/Space runs the highlighted item', () => {
    render(<MenuHarness />);
    openMenu();
    expect(screen.getByTestId('m-rename')).toHaveFocus();
    const zazolc = screen.getByTestId('m-zazolc');
    fireEvent.mouseEnter(zazolc);
    expect(zazolc).toHaveFocus();
    expect(zazolc).toHaveAttribute('tabindex', '0');
    expect(screen.getByTestId('m-rename')).toHaveAttribute('tabindex', '-1');
  });
});

function ContextHarness({ onToggle }: { onToggle: () => void }) {
  const ctx = useContextMenu();
  return (
    <>
      <button type="button" data-testid="row" onClick={onToggle} {...ctx.triggerProps}>
        Zażółć
      </button>
      <Menu
        open={ctx.menuState !== null}
        onClose={ctx.close}
        anchor={ctx.menuState}
        returnFocusTo={ctx.menuState?.returnFocusTo ?? null}
        aria-label="Menu wiersza"
        testId="ctx"
        entries={[{ id: 'a', label: 'Zmień nazwę', run: () => {} }]}
      />
    </>
  );
}

describe('useContextMenu', () => {
  beforeEach(() => {
    resetOverlayStackForTests();
    setViewport(1280, 800);
  });
  afterEach(() => {
    vi.useRealTimers();
    resetOverlayStackForTests();
  });

  it('opens at the pointer on a right-click, prevents the browser menu and returns the focus to the row', () => {
    render(<ContextHarness onToggle={() => {}} />);
    const row = screen.getByTestId('row');
    row.focus();
    const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 120, clientY: 140 });
    act(() => {
      row.dispatchEvent(event);
    });
    expect(event.defaultPrevented).toBe(true);
    const menu = screen.getByTestId('ctx');
    expect(menu.style.left).toBe('120px');
    expect(menu.style.top).toBe('140px');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(row).toHaveFocus();
  });

  it(`opens on a touch held ${LONG_PRESS_MS} ms and swallows the click its release sends`, () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
    const onToggle = vi.fn();
    render(<ContextHarness onToggle={onToggle} />);
    const row = screen.getByTestId('row');
    pointer('pointerdown', row, { pointerType: 'touch', pointerId: 7, clientX: 50, clientY: 60 });
    act(() => {
      vi.advanceTimersByTime(LONG_PRESS_MS - 1);
    });
    expect(screen.queryByTestId('ctx')).toBeNull();
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.getByTestId('ctx')).toBeInTheDocument();
    pointer('pointerup', row, { pointerType: 'touch', pointerId: 7 });
    fireEvent.click(row);
    expect(onToggle).not.toHaveBeenCalled();
    // Android's own contextmenu for the same press does not open it a second time elsewhere.
    fireEvent.contextMenu(row, { clientX: 300, clientY: 300 });
    expect(screen.getByTestId('ctx').style.left).toBe('50px');
  });

  it('does not open when the finger moves (a scroll) or for a mouse press held down', () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
    render(<ContextHarness onToggle={() => {}} />);
    const row = screen.getByTestId('row');
    pointer('pointerdown', row, { pointerType: 'touch', pointerId: 1, clientX: 50, clientY: 60 });
    pointer('pointermove', row, { pointerType: 'touch', pointerId: 1, clientX: 50, clientY: 90 });
    act(() => {
      vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    });
    expect(screen.queryByTestId('ctx')).toBeNull();
    pointer('pointerdown', row, { pointerType: 'mouse', pointerId: 2, clientX: 50, clientY: 60 });
    act(() => {
      vi.advanceTimersByTime(LONG_PRESS_MS * 2);
    });
    expect(screen.queryByTestId('ctx')).toBeNull();
  });

  it('still swallows the release click and contextmenu when the finger is held past the settle window', () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
    const onToggle = vi.fn();
    render(<ContextHarness onToggle={onToggle} />);
    const row = screen.getByTestId('row');
    pointer('pointerdown', row, { pointerType: 'touch', pointerId: 9, clientX: 50, clientY: 60 });
    act(() => {
      vi.advanceTimersByTime(LONG_PRESS_MS);
    });
    expect(screen.getByTestId('ctx')).toBeInTheDocument();
    // Hold the finger down for another 2 seconds before lifting it.
    act(() => {
      vi.advanceTimersByTime(2000);
    });
    fireEvent.contextMenu(row, { clientX: 300, clientY: 300 });
    expect(screen.getByTestId('ctx').style.left).toBe('50px');
    pointer('pointerup', row, { pointerType: 'touch', pointerId: 9 });
    fireEvent.click(row);
    expect(onToggle).not.toHaveBeenCalled();
  });
});
