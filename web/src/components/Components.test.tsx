import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import {
  BRULION_ICONS,
  BrulionIcon,
  Button,
  Chip,
  type BrulionIconName,
  type ChipKind,
  EmptyState,
  Modal,
  SegmentedControl,
  ToastStack,
} from './index';

describe('UI primitives', () => {
  it('supports Button loading and disabled states', () => {
    const onClick = vi.fn();
    render(
      <Button variant="primary" loading onClick={onClick}>
        Zapisz
      </Button>,
    );
    const btn = screen.getByRole('button', { name: 'Zapisz' });
    expect(btn).toBeDisabled();
    fireEvent.click(btn);
    expect(onClick).not.toHaveBeenCalled();
  });

  it('supports keyboard arrow navigation in SegmentedControl', () => {
    const onChange = vi.fn();
    render(
      <SegmentedControl
        ariaLabel="Inspector"
        value="outline"
        onChange={onChange}
        options={[
          { value: 'outline', label: 'Konspekt' },
          { value: 'links', label: 'Linki' },
          { value: 'day', label: 'Dzień' },
        ]}
      />,
    );

    const first = screen.getByRole('tab', { name: 'Konspekt' });
    fireEvent.keyDown(first, { key: 'ArrowRight' });
    expect(onChange).toHaveBeenCalledWith('links');

    fireEvent.keyDown(first, { key: 'ArrowLeft' });
    expect(onChange).toHaveBeenCalledWith('day');
  });

  it('supports radiogroup role, disabled options, block layout, and testIdPrefix in SegmentedControl', () => {
    const onChange = vi.fn();
    render(
      <SegmentedControl
        ariaLabel="Tryb widoku żółć"
        role="radiogroup"
        block
        testIdPrefix="mode"
        data-testid="mode-group"
        value="list"
        onChange={onChange}
        options={[
          { value: 'list', label: 'Lista', title: 'Widok listy' },
          { value: 'board', label: 'Tablica łąka', disabled: true },
          { value: 'month', label: 'Miesiąc' },
        ]}
      />,
    );

    const group = screen.getByRole('radiogroup', { name: 'Tryb widoku żółć' });
    expect(group).toHaveClass('b-segmented--block');
    expect(group).toHaveAttribute('data-testid', 'mode-group');

    const listRadio = screen.getByTestId('mode-list');
    const boardRadio = screen.getByTestId('mode-board');
    const monthRadio = screen.getByTestId('mode-month');

    expect(listRadio).toHaveAttribute('role', 'radio');
    expect(listRadio).toHaveAttribute('aria-checked', 'true');
    expect(listRadio).toHaveAttribute('data-active', 'true');
    expect(listRadio).toHaveAttribute('tabindex', '0');

    expect(boardRadio).toBeDisabled();
    expect(boardRadio).toHaveAttribute('aria-checked', 'false');
    expect(boardRadio).toHaveAttribute('tabindex', '-1');
    fireEvent.click(boardRadio);
    expect(onChange).not.toHaveBeenCalled();

    fireEvent.click(monthRadio);
    expect(onChange).toHaveBeenCalledWith('month');
  });

  it('renders interactive Chip, EmptyState, Modal (Esc closes), and ToastStack dismiss', () => {
    const onChip = vi.fn();
    const onCloseModal = vi.fn();
    const onDismissToast = vi.fn();

    render(
      <>
        <Chip kind="overdue" onClick={onChip}>
          nd 6 gru, zaległe
        </Chip>
        <EmptyState message="Brak wpisów" />
        <Modal open onClose={onCloseModal} ariaLabel="Dialog testowy">
          <p>Treść okna</p>
        </Modal>
        <ToastStack
          toasts={[{ id: 't1', message: 'Synchronizacja zakończona', tone: 'success' }]}
          onDismiss={onDismissToast}
          closeLabel="Zamknij"
        />
      </>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'nd 6 gru, zaległe' }));
    expect(onChip).toHaveBeenCalledTimes(1);

    expect(screen.getByText('Brak wpisów')).toBeInTheDocument();
    expect(screen.getByRole('dialog', { name: 'Dialog testowy' })).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onCloseModal).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Zamknij' }));
    expect(onDismissToast).toHaveBeenCalledWith('t1');
  });

  it('announces aria-pressed only for a Chip that is a toggle, and reads ariaLabel', () => {
    render(
      <>
        <Chip onClick={() => {}} ariaLabel="Czeka na „Żółw”">
          Żółw
        </Chip>
        <Chip onClick={() => {}} active={false} data-testid="off">
          filtr
        </Chip>
        <Chip onClick={() => {}} ariaPressed data-testid="on">
          wybór
        </Chip>
        <Chip ariaLabel="Brak zadania x">x?</Chip>
      </>,
    );
    expect(screen.getByRole('button', { name: 'Czeka na „Żółw”' })).not.toHaveAttribute(
      'aria-pressed',
    );
    expect(screen.getByTestId('off')).toHaveAttribute('aria-pressed', 'false');
    expect(screen.getByTestId('on')).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('img', { name: 'Brak zadania x' })).toHaveTextContent('x?');
  });

  it('renders static and interactive Chip across semantic kinds with aria-pressed and icons', () => {
    const kinds: ChipKind[] = [
      'neutral',
      'due',
      'reminder',
      'overdue',
      'scheduled',
      'recurrence',
      'done',
      'tag',
      'agent',
      'accent',
    ];
    const onClick = vi.fn();
    render(
      <>
        {kinds.map((kind) => (
          <Chip key={kind} kind={kind} data-testid={`static-${kind}`} title={`Tip ${kind}`}>
            {kind}
          </Chip>
        ))}
        <Chip
          kind="tag"
          active
          icon={<span data-testid="chip-icon">#</span>}
          onClick={onClick}
          data-testid="active-tag"
        >
          zażółć
        </Chip>
      </>,
    );

    for (const kind of kinds) {
      const el = screen.getByTestId(`static-${kind}`);
      expect(el.tagName).toBe('SPAN');
      expect(el).toHaveClass('b-chip', `b-chip--${kind}`);
      expect(el).not.toHaveClass('b-chip--interactive');
    }

    const activeBtn = screen.getByTestId('active-tag');
    expect(activeBtn.tagName).toBe('BUTTON');
    expect(activeBtn).toHaveClass('b-chip--interactive', 'b-chip--active', 'b-chip--tag');
    expect(activeBtn).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('chip-icon')).toBeInTheDocument();
    fireEvent.click(activeBtn);
    expect(onClick).toHaveBeenCalledTimes(1);
  });

  it('renders ToastStack empty as null, supports all tones, action buttons, and multiple dismisses', () => {
    const onDismiss = vi.fn();
    const onAction = vi.fn();
    const { container, rerender } = render(
      <ToastStack toasts={[]} onDismiss={onDismiss} closeLabel="Zamknij" />,
    );
    expect(container.firstChild).toBeNull();

    rerender(
      <ToastStack
        toasts={[
          { id: 'n1', message: 'Neutralna wiadomość ąćę', tone: 'neutral' },
          {
            id: 'w1',
            message: 'Uwaga na żółć',
            tone: 'warning',
            actionLabel: 'Cofnij',
            onAction,
          },
          { id: 'd1', message: 'Błąd krytyczny gęślą', tone: 'danger' },
        ]}
        onDismiss={onDismiss}
        closeLabel="Zamknij powiadomienie"
      />,
    );

    const statuses = screen.getAllByRole('status');
    expect(statuses).toHaveLength(3);
    expect(statuses[0]).toHaveClass('b-toast--neutral');
    expect(statuses[0]!.querySelector('.b-toast__mark')).toBeNull();
    expect(statuses[1]).toHaveClass('b-toast--warning');
    expect(statuses[1]!.querySelector('.b-toast__mark')).not.toBeNull();
    expect(statuses[2]).toHaveClass('b-toast--danger');
    expect(statuses[2]!.querySelector('.b-toast__mark')).not.toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Cofnij' }));
    expect(onAction).toHaveBeenCalledTimes(1);

    const closeBtns = screen.getAllByRole('button', { name: 'Zamknij powiadomienie' });
    fireEvent.click(closeBtns[2]!);
    expect(onDismiss).toHaveBeenCalledWith('d1');
  });

  it('restores focus to the prior element when a focused toast is closed via keyboard or auto-dismisses', () => {
    const opener = document.createElement('button');
    opener.textContent = 'Otwórz notatkę';
    document.body.appendChild(opener);
    try {
      // 1. Closing a toast via its button after focusing it from `opener` restores focus to `opener`.
      const onDismiss = vi.fn();
      const toast = {
        id: 't-zolc',
        message: 'Zapisano notatkę „Żółć”',
        tone: 'success' as const,
        actionLabel: 'Cofnij',
        onAction: vi.fn(),
      };
      const { rerender } = render(
        <ToastStack toasts={[toast]} onDismiss={onDismiss} closeLabel="Zamknij komunikat" />,
      );
      opener.focus();
      expect(opener).toHaveFocus();
      const actionBtn = screen.getByRole('button', { name: 'Cofnij' });
      const closeBtn = screen.getByRole('button', { name: 'Zamknij komunikat' });
      // Tab from opener -> action -> close inside the same toast.
      actionBtn.focus();
      closeBtn.focus();
      fireEvent.click(closeBtn);
      expect(onDismiss).toHaveBeenCalledWith('t-zolc');
      rerender(<ToastStack toasts={[]} onDismiss={onDismiss} closeLabel="Zamknij komunikat" />);
      expect(opener).toHaveFocus();

      // 2. Auto-dismiss while a toast button has focus restores focus to `opener` (not document.body).
      rerender(
        <ToastStack toasts={[toast]} onDismiss={onDismiss} closeLabel="Zamknij komunikat" />,
      );
      opener.focus();
      screen.getByRole('button', { name: 'Cofnij' }).focus();
      rerender(<ToastStack toasts={[]} onDismiss={onDismiss} closeLabel="Zamknij komunikat" />);
      expect(opener).toHaveFocus();

      // 3. Moving focus outside the toast stack before dismissal leaves focus on the new element.
      const other = document.createElement('button');
      other.textContent = 'Inny przycisk';
      document.body.appendChild(other);
      try {
        rerender(
          <ToastStack toasts={[toast]} onDismiss={onDismiss} closeLabel="Zamknij komunikat" />,
        );
        opener.focus();
        screen.getByRole('button', { name: 'Zamknij komunikat' }).focus();
        other.focus();
        rerender(<ToastStack toasts={[]} onDismiss={onDismiss} closeLabel="Zamknij komunikat" />);
        expect(other).toHaveFocus();
      } finally {
        other.remove();
      }

      // 4. Detached prior element does not throw when the focused toast disappears.
      const temp = document.createElement('button');
      document.body.appendChild(temp);
      rerender(
        <ToastStack toasts={[toast]} onDismiss={onDismiss} closeLabel="Zamknij komunikat" />,
      );
      temp.focus();
      screen.getByRole('button', { name: 'Zamknij komunikat' }).focus();
      temp.remove();
      expect(() =>
        rerender(<ToastStack toasts={[]} onDismiss={onDismiss} closeLabel="Zamknij komunikat" />),
      ).not.toThrow();
    } finally {
      opener.remove();
    }
  });

  it('renders BrulionIcon SVG primitives, default/custom strokeWidth, and accessible labels', () => {
    const { container } = render(
      <>
        <BrulionIcon name="alarm-clock" />
        <BrulionIcon name="chevron-right-bold" size={24} className="custom-cls" />
        <BrulionIcon name="calculator" strokeWidth={2.5} aria-label="Kalkulator żółć" />
      </>,
    );

    const svgs = container.querySelectorAll('svg');
    expect(svgs).toHaveLength(3);

    // Decorative icon defaults to size 19, strokeWidth 1.85, aria-hidden true.
    expect(svgs[0]).toHaveAttribute('data-brulion-icon', 'alarm-clock');
    expect(svgs[0]).toHaveAttribute('width', '19');
    expect(svgs[0]).toHaveAttribute('height', '19');
    expect(svgs[0]).toHaveAttribute('stroke-width', '1.85');
    expect(svgs[0]).toHaveAttribute('aria-hidden', 'true');
    expect(svgs[0]!.querySelectorAll('circle, path').length).toBeGreaterThan(0);

    // Icon with custom defaultStrokeWidth (3) uses it when strokeWidth prop is omitted.
    expect(svgs[1]).toHaveAttribute('stroke-width', '3');
    expect(svgs[1]).toHaveAttribute('width', '24');
    expect(svgs[1]).toHaveClass('brulion-icon', 'custom-cls');

    // Labelled icon clears default aria-hidden and honors explicit strokeWidth.
    expect(svgs[2]).toHaveAttribute('aria-label', 'Kalkulator żółć');
    expect(svgs[2]).not.toHaveAttribute('aria-hidden');
    expect(svgs[2]).toHaveAttribute('stroke-width', '2.5');
    expect(svgs[2]!.querySelectorAll('rect, line, path').length).toBeGreaterThan(0);

    // Every registered primitive tag present in BRULION_ICONS renders cleanly without throwing.
    const seenTags = new Set<string>();
    const sampleIcons = new Set<BrulionIconName>();
    for (const [name, def] of Object.entries(BRULION_ICONS) as Array<
      [BrulionIconName, (typeof BRULION_ICONS)[BrulionIconName]]
    >) {
      for (const prim of def.primitives) {
        if (!seenTags.has(prim.tag)) {
          seenTags.add(prim.tag);
          sampleIcons.add(name);
        }
      }
    }
    expect(sampleIcons.size).toBeGreaterThan(0);
    const { container: allContainer } = render(
      <>
        {[...sampleIcons].map((name) => (
          <BrulionIcon key={name} name={name} />
        ))}
      </>,
    );
    for (const tag of seenTags) {
      expect(allContainer.querySelector(tag)).not.toBeNull();
    }
  });
});
