import { act, fireEvent, render, screen } from '@testing-library/react';
import { useRef, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { handleAndroidBack } from '@/shell/androidBack';
import { hasBlockingOverlay, resetOverlayStackForTests } from '@/shell/overlayStack';
import { Button } from './Button';
import { Modal } from './Modal';
import { Popover } from './Popover';

function setViewport(width: number, height = 800) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: height });
  fireEvent(window, new Event('resize'));
}

function Harness({ initiallyOpen = false }: { initiallyOpen?: boolean }) {
  const [open, setOpen] = useState(initiallyOpen);
  const [triggerShown, setTriggerShown] = useState(true);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  return (
    <div>
      {/* Stands for a list that drops the trigger's row while the popover is open. */}
      <button type="button" hidden data-testid="drop-trigger" onClick={() => setTriggerShown(false)} />
      {!triggerShown ? null : (
        <Button ref={triggerRef} data-testid="trigger" onClick={() => setOpen((v) => !v)}>
          Otwórz
        </Button>
      )}
      <Button data-testid="outside">Poza</Button>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchor={{ element: triggerRef.current }}
        triggerRef={triggerRef}
        aria-label="Wybór źdźbła"
        testId="popover"
      >
        <button type="button" data-testid="inside-first">
          Zażółć
        </button>
        <button type="button" data-testid="inside-second">
          Gęślą
        </button>
      </Popover>
    </div>
  );
}

describe('Popover', () => {
  beforeEach(() => {
    resetOverlayStackForTests();
    setViewport(1280, 800);
  });
  afterEach(() => {
    resetOverlayStackForTests();
  });

  it('portals out of its parent, moves the focus to its first control and gives it back to the trigger on Escape', () => {
    const { container } = render(<Harness />);
    const trigger = screen.getByTestId('trigger');
    trigger.focus();
    fireEvent.click(trigger);

    const surface = screen.getByRole('dialog', { name: 'Wybór źdźbła' });
    expect(container.contains(surface)).toBe(false);
    expect(surface.parentElement).toBe(document.body);
    expect(surface).not.toHaveAttribute('aria-modal');
    expect(screen.getByTestId('inside-first')).toHaveFocus();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('popover')).toBeNull();
    expect(trigger).toHaveFocus();
  });

  it('is non-blocking: global shortcuts stay alive while it is open', () => {
    render(<Harness initiallyOpen />);
    expect(screen.getByTestId('popover')).toBeInTheDocument();
    expect(hasBlockingOverlay()).toBe(false);
  });

  it('closes on a press outside, not on a press inside or on its trigger', () => {
    render(<Harness />);
    fireEvent.click(screen.getByTestId('trigger'));
    fireEvent.pointerDown(screen.getByTestId('inside-second'));
    expect(screen.getByTestId('popover')).toBeInTheDocument();
    fireEvent.pointerDown(screen.getByTestId('trigger'));
    expect(screen.getByTestId('popover')).toBeInTheDocument();
    fireEvent.pointerDown(screen.getByTestId('outside'));
    expect(screen.queryByTestId('popover')).toBeNull();
  });

  it('closes when the focus moves to something outside it (a keyboard shortcut, a Tab out)', () => {
    render(<Harness />);
    fireEvent.click(screen.getByTestId('trigger'));
    act(() => screen.getByTestId('outside').focus());
    expect(screen.queryByTestId('popover')).toBeNull();
    expect(screen.getByTestId('outside')).toHaveFocus();
  });

  it("closes on Android's Back before a Modal under it, and Escape closes it alone", () => {
    function InModal() {
      const [modalOpen, setModalOpen] = useState(true);
      return (
        <Modal open={modalOpen} onClose={() => setModalOpen(false)} ariaLabel="Okno">
          <Harness />
        </Modal>
      );
    }
    render(<InModal />);
    fireEvent.click(screen.getByTestId('trigger'));
    const surface = screen.getByTestId('popover');
    // Portalled into the dialog that holds its trigger: inside the focus trap, above its content.
    expect(screen.getByRole('dialog', { name: 'Okno' }).contains(surface)).toBe(true);

    let consumed = false;
    act(() => {
      consumed = handleAndroidBack();
    });
    expect(consumed).toBe(true);
    expect(screen.queryByTestId('popover')).toBeNull();
    expect(screen.getByRole('dialog', { name: 'Okno' })).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('trigger'));
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('popover')).toBeNull();
    expect(screen.getByRole('dialog', { name: 'Okno' })).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: 'Okno' })).toBeNull();
  });

  it('keeps its keys from the component that renders it; Escape typed in it closes it alone', () => {
    const outerKeys = vi.fn();
    function Editor() {
      const [modalOpen, setModalOpen] = useState(true);
      return (
        <Modal open={modalOpen} onClose={() => setModalOpen(false)} ariaLabel="Edytor">
          <div onKeyDown={(event) => outerKeys(event.key)}>
            <Harness />
          </div>
        </Modal>
      );
    }
    render(<Editor />);
    fireEvent.click(screen.getByTestId('trigger'));
    outerKeys.mockClear();
    const inside = screen.getByTestId('inside-first');
    fireEvent.keyDown(inside, { key: 'ArrowDown' });
    fireEvent.keyDown(inside, { key: 'ż' });
    expect(outerKeys).not.toHaveBeenCalled();
    fireEvent.keyDown(inside, { key: 'k', ctrlKey: true });
    expect(outerKeys).toHaveBeenCalledWith('k');
    fireEvent.keyDown(inside, { key: 'Escape' });
    expect(screen.queryByTestId('popover')).toBeNull();
    expect(outerKeys).not.toHaveBeenCalledWith('Escape');
    expect(screen.getByRole('dialog', { name: 'Edytor' })).toBeInTheDocument();
  });

  it('gives the focus back to returnFocusTo when given (the right-clicked row)', () => {
    function RowMenu() {
      const [open, setOpen] = useState(false);
      const rowRef = useRef<HTMLDivElement | null>(null);
      return (
        <>
          <div ref={rowRef} tabIndex={0} data-testid="row" onContextMenu={() => setOpen(true)}>
            Wiersz
          </div>
          <Popover
            open={open}
            onClose={() => setOpen(false)}
            anchor={{ x: 40, y: 40 }}
            returnFocusTo={rowRef.current}
            aria-label="Menu wiersza"
          >
            <button type="button">Zmień nazwę</button>
          </Popover>
        </>
      );
    }
    render(<RowMenu />);
    fireEvent.contextMenu(screen.getByTestId('row'));
    expect(screen.getByRole('button', { name: 'Zmień nazwę' })).toHaveFocus();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.getByTestId('row')).toHaveFocus();
  });

  it('closes, and refocuses nothing detached, when its trigger is unmounted while open', () => {
    render(<Harness />);
    const trigger = screen.getByTestId('trigger');
    trigger.focus();
    fireEvent.click(trigger);
    expect(screen.getByTestId('popover')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('drop-trigger'));
    expect(trigger.isConnected).toBe(false);
    expect(screen.queryByTestId('popover')).toBeNull();
    expect(document.activeElement === trigger).toBe(false);
  });

  it('is a full-width bottom sheet over a scrim in the phone shell, with a grabber, closed by the scrim', () => {
    setViewport(412, 915);
    render(<Harness />);
    fireEvent.click(screen.getByTestId('trigger'));
    const sheet = screen.getByTestId('popover');
    expect(sheet).toHaveClass('eo-sheet', 'b-popover-sheet');
    expect(sheet).not.toHaveClass('eo-popover');
    expect(sheet).toHaveAttribute('data-placement', 'sheet');
    expect(sheet.querySelector('.eo-sheet__grabber')).not.toBeNull();
    const backdrop = sheet.parentElement!;
    expect(backdrop).toHaveClass('eo-sheet-backdrop', 'b-popover-backdrop');
    fireEvent.click(backdrop);
    expect(screen.queryByTestId('popover')).toBeNull();
  });

  it('stays a popover in the phone shell when asked (phone="popover")', () => {
    setViewport(412, 915);
    render(
      <Popover open onClose={() => {}} anchor={{ x: 20, y: 20 }} phone="popover" aria-label="Mały" testId="p">
        <span>Treść</span>
      </Popover>,
    );
    expect(screen.getByTestId('p')).toHaveClass('eo-popover', 'b-popover');
    expect(screen.getByTestId('p').style.position).toBe('fixed');
  });

  it('draws in place, open and unpositioned, with strategy="inline" (the gallery)', () => {
    const { container } = render(
      <Popover open onClose={() => {}} anchor={null} strategy="inline" aria-label="W miejscu" testId="p">
        <span>Treść</span>
      </Popover>,
    );
    const surface = screen.getByTestId('p');
    expect(container.contains(surface)).toBe(true);
    expect(surface).toHaveClass('b-popover--inline');
    expect(surface.getAttribute('style')).toBeNull();
    expect(hasBlockingOverlay()).toBe(false);
  });
});
