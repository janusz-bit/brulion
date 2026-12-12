import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

/** The mock notebook, with every call written down. */
function recordingTransport() {
  const base = createMockTransport();
  const calls: Array<[RpcMethodName, unknown]> = [];
  const transport: RpcTransport = {
    kind: base.kind,
    call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push([method, params]);
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { transport, calls };
}

async function startApp() {
  const { transport, calls } = recordingTransport();
  render(<App client={new BrulionClient(transport)} />);
  await screen.findByTestId('journal-view');
  return calls;
}

/** The journal's "Przejdź do dnia…" with `date` typed into its date field. */
async function goToDay(date: string) {
  fireEvent.click(within(screen.getByTestId('journal-view')).getByTestId('journal-jump-btn'));
  const dialog = await screen.findByTestId('journal-jump-dialog');
  fireEvent.change(within(dialog).getByTestId('journal-jump-date-input'), {
    target: { value: date },
  });
  fireEvent.click(within(dialog).getByTestId('journal-jump-go'));
  await waitFor(() => expect(screen.queryByTestId('journal-jump-dialog')).not.toBeInTheDocument());
}

beforeEach(() => {
  window.localStorage.clear();
  useAppStore.getState().dispose();
  setViewportWidth(1280);
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  useAppStore.getState().dispose();
});

describe('a day of the journal opened by its date', () => {
  it('shows a day without a note as its page and makes nothing', async () => {
    const calls = await startApp();
    await goToDay('2026-11-20');

    const page = await screen.findByTestId('page-view');
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe('journal-2026-11-20'));
    expect(useAppStore.getState().activePage?.unwritten).toBe(true);

    // Asked of the shell (it knows the journal's file names), and nothing was created.
    expect(calls).toContainEqual(['journal.dayPage', { date: '2026-11-20' }]);
    const methods = () => calls.map(([method]) => method);
    expect(methods()).not.toContain('page.create');
    expect(methods()).not.toContain('page.write');
    expect(methods()).not.toContain('editor.command');

    // The day's page: its date, the empty outline to start writing in — and, with no file
    // yet, nothing to rename, to keep among the favourites or to delete.
    const title = within(page).getByLabelText('Tytuł strony');
    expect(title).toHaveValue('2026-11-20');
    expect(title).toHaveAttribute('readonly');
    expect(within(page).getByTestId('outliner-append-trigger')).toBeInTheDocument();
    expect(within(page).queryByRole('button', { name: 'Dodaj do ulubionych' })).toBeNull();
    fireEvent.click(within(page).getByTestId('page-desktop-more-btn'));
    const menu = within(page).getByTestId('page-desktop-more-menu');
    expect(within(menu).queryByTestId('page-delete-btn')).toBeNull();
    fireEvent.click(within(page).getByTestId('page-desktop-more-btn'));

    // The journal is where the user came from.
    expect(useAppStore.getState().navigationOrigin?.target.destination).toBe('journal');
  });

  it('writes the day with the first block typed into it', async () => {
    const calls = await startApp();
    await goToDay('2026-11-20');
    const page = await screen.findByTestId('page-view');
    await waitFor(() => expect(useAppStore.getState().activePage?.unwritten).toBe(true));

    fireEvent.click(within(page).getByTestId('outliner-append-trigger'));
    const draft = await within(page).findByTestId('outliner-append-input');
    fireEvent.change(draft, { target: { value: 'Kupić żółty ser' } });
    fireEvent.keyDown(draft, { key: 'Enter' });

    await waitFor(() =>
      expect(useAppStore.getState().activePage?.blocks.map((b) => b.text)).toEqual([
        'Kupić żółty ser',
      ]),
    );
    expect(calls).toContainEqual([
      'editor.command',
      expect.objectContaining({
        pageId: 'journal-2026-11-20',
        command: expect.objectContaining({ type: 'appendBlock', text: 'Kupić żółty ser' }),
      }),
    ]);
    // Written now: an ordinary page, with everything a page has.
    await waitFor(() => expect(useAppStore.getState().activePage?.unwritten).toBeUndefined());
    await waitFor(() =>
      expect(within(page).getByRole('button', { name: 'Dodaj do ulubionych' })).toBeInTheDocument(),
    );
    expect(within(page).getByLabelText('Tytuł strony')).not.toHaveAttribute('readonly');
  });

  it('opens a day that has its note as that note', async () => {
    const calls = await startApp();
    await goToDay('2026-12-04');

    await screen.findByTestId('page-view');
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe('journal-2026-12-04'));
    expect(useAppStore.getState().activePage?.unwritten).toBeUndefined();
    expect(useAppStore.getState().activePage?.blocks.length).toBeGreaterThan(0);
    expect(calls).toContainEqual(['journal.dayPage', { date: '2026-12-04' }]);
  });

  it('opens today as a page before anything is written in it', async () => {
    // The journal's top entry stands for a day that may have no file yet: its date and "Open as
    // page" must lead to the day, not to an empty screen.
    await startApp();
    await act(async () => {
      await useAppStore.getState().openPage('journal-2026-12-09', {
        title: 'Dziennik',
        target: { destination: 'journal' },
      });
    });
    const page = await screen.findByTestId('page-view');
    expect(within(page).getByLabelText('Tytuł strony')).toHaveValue('2026-12-09');
    expect(useAppStore.getState().activePage?.unwritten).toBe(true);
  });

  it('opens yesterday and tomorrow from the command palette as those days', async () => {
    vi.useFakeTimers({ toFake: ['Date'], now: new Date(2026, 11, 7, 12, 0, 0) });
    const calls = await startApp();

    for (const [command, date] of [
      ['Wczorajszy dziennik', '2026-12-06'],
      ['Jutrzejszy dziennik', '2026-12-08'],
    ] as const) {
      act(() => useAppStore.getState().setPaletteOpen(true));
      fireEvent.change(await screen.findByLabelText('Wpisz polecenie lub nazwę strony…'), {
        target: { value: command },
      });
      fireEvent.click(await screen.findByRole('option', { name: new RegExp(command) }));

      await waitFor(() =>
        expect(useAppStore.getState().activePage?.id).toBe(`journal-${date}`),
      );
      expect(useAppStore.getState().activeDestination).toBe('page');
      expect(calls).toContainEqual(['journal.dayPage', { date }]);
    }
    // Yesterday has its note in this notebook, tomorrow has none: both are shown, none made.
    expect(useAppStore.getState().activePage?.unwritten).toBe(true);
    expect(calls.map(([method]) => method)).not.toContain('page.create');
  });

  it("opens this week's note from the palette without making it, and writes it with the first block", async () => {
    const calls = await startApp();
    act(() => useAppStore.getState().setPaletteOpen(true));
    fireEvent.change(await screen.findByLabelText('Wpisz polecenie lub nazwę strony…'), {
      target: { value: 'Ten tydzień' },
    });
    fireEvent.click(await screen.findByRole('option', { name: /Ten tydzień/ }));

    const page = await screen.findByTestId('page-view');
    await waitFor(() => expect(useAppStore.getState().activePage?.id).toBe('journals/2026-W50.md'));
    expect(useAppStore.getState().activePage?.unwritten).toBe(true);
    expect(calls).toContainEqual(['periodic.open', { period: 'weekly' }]);
    // Looked at: the week still has no note.
    expect(useAppStore.getState().periodicNotes?.currentWeekly.exists).toBe(false);
    expect(calls.map(([method]) => method)).not.toContain('editor.command');

    fireEvent.click(within(page).getByTestId('outliner-append-trigger'));
    const draft = await within(page).findByTestId('outliner-append-input');
    fireEvent.change(draft, { target: { value: 'Przegląd tygodnia: żółw' } });
    fireEvent.keyDown(draft, { key: 'Enter' });
    await waitFor(() => expect(useAppStore.getState().activePage?.unwritten).toBeUndefined());
    await act(async () => {
      await useAppStore.getState().loadPeriodicNotes();
    });
    expect(useAppStore.getState().periodicNotes?.currentWeekly.exists).toBe(true);
  });

  it('says so when the shell cannot name the day', async () => {
    await startApp();
    await act(async () => {
      await useAppStore.getState().openJournalDay('nie data');
    });
    expect(useAppStore.getState().activeDestination).toBe('journal');
    expect(useAppStore.getState().toasts.at(-1)?.message).toMatch(/Not a date/);
  });
});
