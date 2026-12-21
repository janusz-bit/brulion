import { act, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { Button } from './Button';
import { Modal } from './Modal';
import { Tooltip } from './Tooltip';

/** jsdom has no PointerEvent: a MouseEvent carrying the pointer's type. */
function pointerEnter(target: Element, pointerType: string) {
  const event = new MouseEvent('pointerover', { bubbles: true });
  Object.defineProperty(event, 'pointerType', { value: pointerType });
  fireEvent(target, event);
}

function Icon({ delayMs }: { delayMs?: number }) {
  return (
    <Tooltip label="Otwórz kalendarz" shortcut="Ctrl+Shift+C" delayMs={delayMs}>
      <Button variant="icon" aria-label="Kalendarz" data-testid="icon">
        K
      </Button>
    </Tooltip>
  );
}

describe('Tooltip', () => {
  beforeEach(() => {
    resetOverlayStackForTests();
    document.documentElement.dataset.inputModality = 'keyboard';
  });
  afterEach(() => {
    vi.useRealTimers();
    delete document.documentElement.dataset.inputModality;
    resetOverlayStackForTests();
  });

  it('shows at once on keyboard focus and describes the control only while shown', () => {
    render(<Icon />);
    const icon = screen.getByTestId('icon');
    expect(icon).not.toHaveAttribute('aria-describedby');
    act(() => icon.focus());
    const tip = screen.getByRole('tooltip');
    expect(tip).toHaveTextContent('Otwórz kalendarzCtrl+Shift+C');
    expect(icon).toHaveAttribute('aria-describedby', tip.id);
    // It never replaces the control's own name.
    expect(screen.getByRole('button', { name: 'Kalendarz' })).toBe(icon);
    act(() => icon.blur());
    expect(screen.queryByRole('tooltip')).toBeNull();
    expect(icon).not.toHaveAttribute('aria-describedby');
  });

  it('does not show on a focus that came from a press (pointer modality)', () => {
    document.documentElement.dataset.inputModality = 'pointer';
    render(<Icon />);
    act(() => screen.getByTestId('icon').focus());
    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  it('shows after the delay on mouse hover, never on touch, and hides on leave', () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    render(<Icon delayMs={500} />);
    const icon = screen.getByTestId('icon');
    pointerEnter(icon, 'touch');
    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(screen.queryByRole('tooltip')).toBeNull();

    pointerEnter(icon, 'mouse');
    act(() => {
      vi.advanceTimersByTime(499);
    });
    expect(screen.queryByRole('tooltip')).toBeNull();
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.getByRole('tooltip')).toBeInTheDocument();
    const leave = new MouseEvent('pointerout', { bubbles: true });
    fireEvent(icon, leave);
    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  it('hides on Escape without closing the dialog under it', () => {
    function InModal() {
      const [open, setOpen] = useState(true);
      return (
        <Modal open={open} onClose={() => setOpen(false)} ariaLabel="Okno z ikoną">
          <Icon />
        </Modal>
      );
    }
    render(<InModal />);
    act(() => screen.getByTestId('icon').focus());
    const tip = screen.getByRole('tooltip');
    // Portalled into the dialog that holds the control, not under it.
    expect(screen.getByRole('dialog', { name: 'Okno z ikoną' }).contains(tip)).toBe(true);
    fireEvent.keyDown(screen.getByTestId('icon'), { key: 'Escape' });
    expect(screen.queryByRole('tooltip')).toBeNull();
    expect(screen.getByRole('dialog', { name: 'Okno z ikoną' })).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('icon'), { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: 'Okno z ikoną' })).toBeNull();
  });

  it('hides on any press', () => {
    render(<Icon />);
    act(() => screen.getByTestId('icon').focus());
    expect(screen.getByRole('tooltip')).toBeInTheDocument();
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  it('dismisses a mouse-hovered Tooltip on Escape without closing a Modal under it', () => {
    function InModal() {
      const [open, setOpen] = useState(true);
      return (
        <Modal open={open} onClose={() => setOpen(false)} ariaLabel="Okno z podpowiedzią">
          <Icon delayMs={0} />
        </Modal>
      );
    }
    render(<InModal />);
    // Hover without focusing the trigger (focus stays on the Modal itself).
    pointerEnter(screen.getByTestId('icon'), 'mouse');
    expect(screen.getByRole('tooltip')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('tooltip')).toBeNull();
    expect(screen.getByRole('dialog', { name: 'Okno z podpowiedzią' })).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: 'Okno z podpowiedzią' })).toBeNull();
  });

  it('clears a shown Tooltip when disabled becomes true and does not resurface on re-enable', () => {
    function Toggleable() {
      const [disabled, setDisabled] = useState(false);
      return (
        <>
          <button type="button" data-testid="toggle-disabled" onClick={() => setDisabled((v) => !v)}>
            Przełącz
          </button>
          <Tooltip label="Podpowiedź" delayMs={0} disabled={disabled}>
            <Button variant="icon" aria-label="Ikona" data-testid="icon">
              I
            </Button>
          </Tooltip>
        </>
      );
    }
    render(<Toggleable />);
    pointerEnter(screen.getByTestId('icon'), 'mouse');
    expect(screen.getByRole('tooltip')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('toggle-disabled'));
    expect(screen.queryByRole('tooltip')).toBeNull();
    fireEvent.click(screen.getByTestId('toggle-disabled'));
    expect(screen.queryByRole('tooltip')).toBeNull();
  });
});
