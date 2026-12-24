import { act, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { Modal, ToastStack } from '@/components';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ToastSlot, useToastSlot } from './toastSlot';

const MESSAGE = 'Zapisano rysunek „Żółw na łące”';
const SAMPLE = 'Wzór komunikatu';

const state = useAppStore.getState;

/** The messages as the window draws them, and a list of messages that is part of the page. */
function Messages() {
  const slot = useToastSlot();
  const rest = { onDismiss: vi.fn(), closeLabel: 'Zamknij' };
  return (
    <>
      <ToastStack toasts={[{ id: 'zapis', message: MESSAGE }]} slot={slot} {...rest} />
      <ToastStack toasts={[{ id: 'wzor', message: SAMPLE }]} {...rest} />
    </>
  );
}

beforeEach(() => {
  window.localStorage.clear();
  state().dispose();
});

afterEach(() => {
  cleanup();
  state().dispose();
  useAppStore.setState(useAppStore.getInitialState(), true);
});

describe('A message, while a dialog fills the window', () => {
  it('stands on the surface of the dialog opened last, and in the corner of the window without one', () => {
    /** The dialogs, opened one after another, each with a work surface. */
    const withDialogs = (names: string[]) => (
      <>
        {names.map((name) => (
          <Modal key={name} open onClose={vi.fn()} ariaLabel={name}>
            <ToastSlot />
          </Modal>
        ))}
        <Messages />
      </>
    );
    const holding = (text: string) =>
      screen
        .queryAllByRole('dialog')
        .filter((dialog) => within(dialog).queryByText(text))
        .map((dialog) => dialog.getAttribute('aria-label'));

    const { rerender } = render(withDialogs([]));
    expect(screen.getByText(MESSAGE)).toBeInTheDocument();
    for (const [names, expected] of [
      [['Tablica'], ['Tablica']],
      [['Tablica', 'Skaner'], ['Skaner']],
      [['Tablica'], ['Tablica']],
      [[], []],
    ]) {
      rerender(withDialogs(names!));
      expect(holding(MESSAGE)).toEqual(expected);
      expect(screen.getAllByText(MESSAGE)).toHaveLength(1);
      expect(holding(SAMPLE)).toEqual([]);
    }
  });

  it.each([
    ['the drawing board', 'drawing-ink-stage', () => state().openDrawingBoard(), () => state().closeDrawingBoard()],
    ['the scanner', 'scan-stage', () => state().openScanView(), () => state().closeScanView()],
  ])('is on the canvas of %s, and stays when that is closed', async (_name, canvas, open, close) => {
    render(<App client={new BrulionClient(createMockTransport({ language: 'pl' }))} />);
    await screen.findByTestId('journal-view');
    await waitFor(() => expect(state().ready).toBe(true));
    act(() => {
      state().pushToast({ id: 'zapis', message: MESSAGE, durationMs: 0 });
      open();
    });
    const surface = await screen.findByTestId(canvas);
    await waitFor(() => expect(within(surface).getByText(MESSAGE)).toBeInTheDocument());

    act(close);
    await waitFor(() => expect(screen.queryByTestId(canvas)).toBeNull());
    expect(screen.getAllByText(MESSAGE)).toHaveLength(1);
  });
});
