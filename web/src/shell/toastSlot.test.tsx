import { act, cleanup, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Modal, ToastStack } from '@/components';
import { createAutoClient } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ScanView } from '@/views/m10a/scan/ScanView';
import { DrawingBoardModal } from './DrawingBoardModal';
import { ToastSlot } from './toastSlot';

const MESSAGE = 'Zapisano rysunek „Żółw na łące”';

const messages = (
  <ToastStack toasts={[{ id: 'zapis', message: MESSAGE }]} onDismiss={vi.fn()} closeLabel="Zamknij" />
);

/** The dialogs, opened one after another, each with a work surface. */
function Dialogs({ names }: { names: string[] }) {
  return (
    <>
      {names.map((name) => (
        <Modal key={name} open onClose={vi.fn()} ariaLabel={name}>
          <ToastSlot />
        </Modal>
      ))}
      {messages}
    </>
  );
}

describe('A message, while a dialog fills the window', () => {
  beforeEach(() => {
    useAppStore.setState({ client: createAutoClient() });
  });

  afterEach(() => {
    cleanup();
    act(() => {
      useAppStore.getState().closeDrawingBoard();
      useAppStore.getState().closeScanView();
    });
  });

  it('stands on the surface of the dialog opened last, and in the corner of the window without one', () => {
    const { rerender } = render(<Dialogs names={[]} />);
    const inDialogs = () =>
      screen
        .queryAllByRole('dialog')
        .filter((dialog) => within(dialog).queryByText(MESSAGE))
        .map((dialog) => dialog.getAttribute('aria-label'));
    expect(screen.getByText(MESSAGE)).toBeInTheDocument();

    for (const [names, expected] of [
      [['Tablica'], ['Tablica']],
      [['Tablica', 'Skaner'], ['Skaner']],
      [['Tablica'], ['Tablica']],
      [[], []],
    ]) {
      rerender(<Dialogs names={names!} />);
      expect(inDialogs()).toEqual(expected);
      expect(screen.getAllByText(MESSAGE)).toHaveLength(1);
    }
  });

  it.each([
    ['the drawing board', () => useAppStore.getState().openDrawingBoard(), 'drawing-ink-stage'],
    ['the scanner', () => useAppStore.getState().openScanView(), 'scan-stage'],
  ])('is off the buttons of %s', async (_name, open, surface) => {
    act(open);
    render(
      <>
        <DrawingBoardModal />
        <ScanView />
        {messages}
      </>,
    );
    expect(within(await screen.findByTestId(surface)).getByText(MESSAGE)).toBeInTheDocument();
  });
});
