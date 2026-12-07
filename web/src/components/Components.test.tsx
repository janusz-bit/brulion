import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { Button, Chip, EmptyState, Modal, SegmentedControl, ToastStack } from './index';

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
});
