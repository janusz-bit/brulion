import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CleanupScanResult, CleanupTrashResult, BrulionClient } from '@/rpc';
import type { UiLanguage } from '@/rpc';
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
  blocked: false,
};

const initial = useAppStore.getState();

/** The clean-up of a shell that finds `scan` and answers a move with `trashed`. */
async function show(
  scan: Partial<CleanupScanResult>,
  trashed: CleanupTrashResult = { trashedCount: 0, trashedPaths: [], keptPaths: [] },
  language: UiLanguage = 'pl',
) {
  const call = vi.fn(async (method: string) => {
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
        { path: 'Plany/Ogród.canvas', reason: 'damaged' },
        { path: 'Stara łąka.md', reason: 'notUtf8' },
        { path: '', reason: 'unreadable' },
      ],
      withheld: 2,
    });
    const note = screen.getByTestId('cleanup-unread');
    expect(note).toHaveTextContent('Na liście nie ma tego, czego mogą używać.');
    expect(within(note).getAllByRole('listitem').map((li) => li.textContent)).toEqual([
      'Plany/Ogród.canvas · Uszkodzony albo ze znacznikami konfliktu',
      'Stara łąka.md · Nie jest zapisany jako tekst UTF-8',
      'Folder notatnika · Nie udało się otworzyć',
    ]);
    expect(screen.getByTestId('cleanup-items-list')).toHaveTextContent('żółw.png');
  });

  it('does not claim there is nothing while the list is held back', async () => {
    await show({
      unread: [{ path: 'Plany/Ogród.canvas', reason: 'cutShort' }],
      lockedNotes: 2,
      withheld: 4,
      blocked: true,
    });
    const note = screen.getByTestId('cleanup-unread');
    expect(note).toHaveTextContent('2 notatki mają zablokowany zaszyfrowany tekst.');
    expect(note).toHaveTextContent('lista pozostaje pusta, dopóki nie da się ich odczytać');
    expect(note).toHaveTextContent('Brakuje jego części');
    expect(screen.queryByText(/Brak nieużywanych załączników/)).toBeNull();
  });

  it('says nothing of it when all was read', async () => {
    await show({});
    expect(screen.queryByTestId('cleanup-unread')).toBeNull();
    expect(screen.getByText(/Brak nieużywanych załączników/)).toBeInTheDocument();
  });

  it('counts the files of a long list instead of naming them all', async () => {
    const unread = Array.from({ length: 25 }, (_, i) => ({
      path: `Stare/${i}.md`,
      reason: 'notUtf8' as const,
    }));
    await show({ unread, withheld: 1 }, undefined, 'en');
    const rows = within(screen.getByTestId('cleanup-unread')).getAllByRole('listitem');
    expect(rows).toHaveLength(21);
    expect(rows[20]).toHaveTextContent('and 5 more files');
  });

  it('tells which files stayed when something uses them by now', async () => {
    const call = await show(
      { items: [ORPHAN] },
      { trashedCount: 0, trashedPaths: [], keptPaths: [ORPHAN.path] },
    );
    fireEvent.click(screen.getByRole('checkbox'));
    await act(async () => {
      fireEvent.click(screen.getByTestId('cleanup-trash-selected-btn'));
    });
    expect(call).toHaveBeenCalledWith('cleanup.trash', { paths: [ORPHAN.path] });
    await vi.waitFor(() => expect(toasts()).toEqual(['1 plik zostaje: coś może go używać']));
  });
});
