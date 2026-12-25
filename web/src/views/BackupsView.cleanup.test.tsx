import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CleanupScanResult, CleanupTrashResult, BrulionClient } from '@/rpc';
import type { UiLanguage } from '@/rpc';
import { FLUSH_ACTIVE_EDIT_EVENT } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';
import { BackupsView } from './BackupsView';

const ORPHAN = {
  path: 'assets/żółw.png',
  title: 'żółw.png',
  kind: 'attachment',
  sizeBytes: 2048,
} as const;

const NOTHING: CleanupScanResult = {
  items: [],
  totalBytes: 0,
  unread: [],
  lockedNotes: 0,
  withheld: 0,
  uncertain: false,
};

const initial = useAppStore.getState();

/** The clean-up of a shell that finds `scan` and answers a move with `trashed`. */
async function show(
  scan: Partial<CleanupScanResult>,
  trashed: CleanupTrashResult = { trashedCount: 0, trashedPaths: [], keptPaths: [], failedPaths: [], needsConfirmation: false },
  language: UiLanguage = 'pl',
  answer?: () => Promise<CleanupScanResult>,
) {
  const call = vi.fn(async (method: string) => {
    if (method === 'cleanup.scan' && answer) return answer();
    if (method === 'cleanup.scan') return { ...NOTHING, ...scan };
    if (method === 'cleanup.trash') return trashed;
    if (method === 'trash.list') return { items: [] };
    return {};
  });
  useAppStore.setState({
    client: { call } as unknown as BrulionClient,
    language,
    cleanupScan: null,
    maintenanceModalTab: 'cleanup',
    toasts: [],
    refreshCoreData: async () => {},
  });
  await act(async () => {
    render(<BackupsView initialTab="cleanup" embedded />);
  });
  return call;
}

const toasts = () => useAppStore.getState().toasts.map((toast) => toast.message);

describe('the clean-up says what it could not read', () => {
  beforeEach(() => useAppStore.setState(initial, true));
  afterEach(() => useAppStore.setState(initial, true));

  it('names the files with the reason, beside what is offered all the same', async () => {
    await show({
      items: [ORPHAN],
      unread: [
        { path: 'Plany/Ogród.canvas', reason: 'damaged', namesUnknown: false },
        { path: 'Stara łąka.md', reason: 'notUtf8', namesUnknown: false },
        { path: '', reason: 'unreadable', namesUnknown: true },
      ],
      withheld: 2,
    });
    const note = screen.getByTestId('cleanup-unread');
    expect(note).toHaveTextContent('2 plików nie udało się odczytać. Na liście nie ma tego, co wymienia ich tekst.');
    expect(within(note).getAllByRole('listitem').map((li) => li.textContent)).toEqual([
      'Folder notatnika · Nie udało się otworzyć',
      'Plany/Ogród.canvas · Uszkodzony albo ze znacznikami konfliktu',
      'Stara łąka.md · Nie jest zapisany jako tekst UTF-8',
    ]);
    expect(screen.getByTestId('cleanup-items-list')).toHaveTextContent('żółw.png');
  });

  it('says that listed files may be used where it could not read, and asks once more', async () => {
    const call = await show({
      items: [ORPHAN],
      unread: [{ path: 'Plany/Ogród.canvas', reason: 'cutShort', namesUnknown: true }],
      lockedNotes: 2,
      uncertain: true,
    });
    const note = screen.getByTestId('cleanup-unread');
    expect(note).toHaveTextContent('2 notatki zawierają zaszyfrowany tekst, który jest zablokowany.');
    expect(note).toHaveTextContent('Pliki z tej listy mogą być w nim używane.');
    expect(note).toHaveTextContent('Brakuje jego części');
    expect(screen.getByRole('checkbox')).not.toBeChecked();

    fireEvent.click(screen.getByRole('checkbox'));
    fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    expect(screen.getByTestId('cleanup-trash-confirm')).toHaveTextContent(
      'Nie wszystko udało się odczytać, więc ten plik może być nadal używany.',
    );
    expect(call).not.toHaveBeenCalledWith('cleanup.trash', expect.anything());
    await act(async () => {
      fireEvent.click(screen.getByTestId('cleanup-trash-confirm-btn'));
    });
    expect(call).toHaveBeenCalledWith('cleanup.trash', { paths: [ORPHAN.path], evenIfUncertain: true });
  });

  it('asks when something became unreadable only after the scan', async () => {
    let scans = 0;
    const later = { ...NOTHING, items: [ORPHAN], lockedNotes: 1, uncertain: true };
    await show(
      {},
      { trashedCount: 0, trashedPaths: [], keptPaths: [], failedPaths: [], needsConfirmation: true },
      'pl',
      async () => (scans++ === 0 ? { ...NOTHING, items: [ORPHAN] } : later),
    );
    fireEvent.click(screen.getByRole('checkbox'));
    await act(async () => {
      fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    });
    expect(await screen.findByTestId('cleanup-trash-confirm')).toBeInTheDocument();
    expect(toasts()).toEqual([]);
    // Another scan is another list: it has to be asked for again.
    await act(async () => {
      fireEvent.click(screen.getByTestId('cleanup-scan-btn'));
    });
    expect(screen.queryByTestId('cleanup-trash-confirm')).toBeNull();
  });

  it('moves at once what the list is certain of by the time it was asked about', async () => {
    let moves = 0;
    const answers = [
      { trashedCount: 0, trashedPaths: [], keptPaths: [], failedPaths: [], needsConfirmation: true },
      { trashedCount: 1, trashedPaths: [ORPHAN.path], keptPaths: [], failedPaths: [], needsConfirmation: false },
    ];
    const call = await show({ items: [ORPHAN] });
    call.mockImplementation(async (method: string) => {
      if (method === 'cleanup.trash') return answers[moves++]!;
      if (method === 'cleanup.scan') return { ...NOTHING, items: moves > 1 ? [] : [ORPHAN] };
      return { items: [] } as never;
    });
    fireEvent.click(screen.getByRole('checkbox'));
    await act(async () => {
      fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    });
    await vi.waitFor(() => expect(moves).toBe(2));
    expect(call).not.toHaveBeenCalledWith('cleanup.trash', expect.objectContaining({ evenIfUncertain: true }));
    await vi.waitFor(() => expect(toasts()).toEqual(['Przeniesiono do kosza: 1']));
    expect(screen.queryByTestId('cleanup-trash-confirm')).toBeNull();
  });

  it('asks when the move is not certain again, though the list is', async () => {
    await show(
      { items: [ORPHAN] },
      { trashedCount: 0, trashedPaths: [], keptPaths: [], failedPaths: [], needsConfirmation: true },
    );
    fireEvent.click(screen.getByRole('checkbox'));
    await act(async () => {
      fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    });
    expect(await screen.findByTestId('cleanup-trash-confirm')).toBeInTheDocument();
  });

  it('does not ask by itself about another choice', async () => {
    const other = { ...ORPHAN, path: 'assets/ćma.png', title: 'ćma.png' };
    let scans = 0;
    await show(
      {},
      { trashedCount: 0, trashedPaths: [], keptPaths: [], failedPaths: [], needsConfirmation: true },
      'pl',
      async () => ({ ...NOTHING, items: [scans++ === 0 ? ORPHAN : other], lockedNotes: 1, uncertain: scans > 1 }),
    );
    fireEvent.click(screen.getByRole('checkbox'));
    await act(async () => {
      fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    });
    expect(await screen.findByText('ćma.png')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('checkbox'));
    expect(screen.getByRole('checkbox')).toBeChecked();
    expect(screen.queryByTestId('cleanup-trash-confirm')).toBeNull();
  });

  it('moves nothing in a notebook that was opened while the save was awaited', async () => {
    const call = await show({ items: [ORPHAN] });
    const held: Array<() => void> = [];
    const hold = (event: Event) => {
      const { detail } = event as CustomEvent<{ promises: Promise<void>[] }>;
      detail.promises.push(new Promise((resolve) => held.push(resolve)));
    };
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, hold);
    fireEvent.click(screen.getByRole('checkbox'));
    fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, hold);
    expect(held).toHaveLength(1);
    await act(async () => {
      useAppStore.setState({ vaultPath: '/inny notatnik' });
      held[0]!();
      await new Promise((r) => setTimeout(r, 0));
    });
    expect(call).not.toHaveBeenCalledWith('cleanup.trash', expect.anything());
  });

  it('does not claim there is nothing while some is held back', async () => {
    await show({
      unread: [{ path: 'Plany/Ogród.canvas', reason: 'damaged', namesUnknown: false }],
      withheld: 4,
    });
    expect(screen.queryByText(/Brak nieużywanych załączników/)).toBeNull();
  });

  it('says nothing of it when all was read', async () => {
    await show({});
    expect(screen.getByTestId('cleanup-unread')).toHaveTextContent(/^$/);
    expect(screen.getByText(/Brak nieużywanych załączników/)).toBeInTheDocument();
  });

  it('counts the files of a long list instead of naming them all', async () => {
    const unread = Array.from({ length: 25 }, (_, i) => ({
      path: `Stare/${i}.md`,
      reason: 'notUtf8' as const,
      namesUnknown: false,
    }));
    await show({ unread, withheld: 1 }, undefined, 'en');
    const rows = within(screen.getByTestId('cleanup-unread')).getAllByRole('listitem');
    expect(rows).toHaveLength(21);
    expect(rows[20]).toHaveTextContent('and 5 more files');
  });

  it('claims nothing before the scan has answered, nor when it failed', async () => {
    let fail: (error: Error) => void = () => {};
    await show({}, undefined, 'pl', () => new Promise((_, reject) => (fail = reject)));
    expect(screen.getByRole('status', { name: 'Ładowanie…' })).toBeInTheDocument();
    expect(screen.queryByText(/Brak nieużywanych załączników/)).toBeNull();
    await act(async () => fail(new Error('dysk')));
    expect(screen.queryByText(/Brak nieużywanych załączników/)).toBeNull();
    expect(toasts()).toEqual(['Error: dysk']);
  });

  it('drops an answer about the notebook that was open before', async () => {
    let answer: (scan: CleanupScanResult) => void = () => {};
    await show({}, undefined, 'pl', () => new Promise((resolve) => (answer = resolve)));
    act(() => useAppStore.setState({ vaultPath: '/inny notatnik' }));
    await act(async () => answer({ ...NOTHING, items: [ORPHAN] }));
    expect(useAppStore.getState().cleanupScan).toBeNull();
  });

  it('tells which files stayed when something uses them by now', async () => {
    const call = await show(
      { items: [ORPHAN] },
      { trashedCount: 0, trashedPaths: [], keptPaths: [ORPHAN.path], failedPaths: ['assets/ćma.png'], needsConfirmation: false },
    );
    fireEvent.click(screen.getByRole('checkbox'));
    await act(async () => {
      fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    });
    expect(call).toHaveBeenCalledWith('cleanup.trash', { paths: [ORPHAN.path], evenIfUncertain: false });
    await vi.waitFor(() => expect(toasts()).toEqual(['1 pliku nie udało się przenieść do kosza', '1 plik zostaje: coś może go używać']));
  });
});
