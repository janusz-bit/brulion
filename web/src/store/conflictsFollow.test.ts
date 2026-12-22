import { act, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type ConflictEntry,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * A conflict copy that a sync writes while the app runs is announced without a sync of ours: the
 * shell tells `vault.changed` and then `sync.status`, and the banner's list and the bell follow.
 * A changed note alone reads no conflicts, also while one is open (a notebook may hold ten
 * thousand notes): the shell knows which files are in conflict and says it when one of them is
 * changed. An answer for the notebook that was left is never shown in the next one.
 */

const PRISTINE = useAppStore.getState();

function conflict(path: string, localContent = 'Wersja z komputera\n'): ConflictEntry {
  return {
    id: path.replace('.md', '.sync-conflict-20261222-101500-ABCDEFG.md'),
    path,
    localUpdatedAt: '10:15',
    remoteUpdatedAt: '10:20',
    localPreview: localContent,
    remotePreview: 'Wersja z telefonu\n',
    localContent,
    remoteContent: 'Wersja z telefonu\n',
    hunks: [],
  } as unknown as ConflictEntry;
}

/** A notebook on disk beside the shell: conflicts appear in it and the shell tells it. */
function notebook() {
  const base = createMockTransport();
  let conflicts: ConflictEntry[] = [];
  const listeners = new Set<(event: ShellEvent) => void>();
  const calls: string[] = [];
  let holdNext = false;
  const held: Array<() => void> = [];
  let treeGate: Promise<void> | null = null;
  let pageGate: { id: string; open: Promise<void> } | null = null;
  let heldPages = 0;
  const status = () => ({
    state: conflicts.length > 0 ? ('conflict' as const) : ('local' as const),
    provider: 'Local',
    lastSyncedAt: '',
    conflictCount: conflicts.length,
  });
  const transport: RpcTransport = {
    kind: 'mock',
    call: ((method: string, params: never) => {
      calls.push(method);
      if (method === 'conflicts.list') {
        const answer = { conflicts: [...conflicts] };
        if (holdNext) {
          holdNext = false;
          return new Promise((resolve) => held.push(() => resolve(answer)));
        }
        return Promise.resolve(answer);
      }
      if (method === 'tree.list' && treeGate) {
        return treeGate.then(() => base.call(method, params));
      }
      if (method === 'page.read' && (params as { pageId: string }).pageId === pageGate?.id) {
        heldPages += 1;
        return pageGate.open.then(() => base.call(method, params));
      }
      if (method === 'sync.status') return Promise.resolve(status());
      if (method === 'notifications.list') {
        const items = conflicts.map((c) => ({
          id: `notif-conflict-${c.id}`,
          kind: 'sync',
          title: `Konflikt synchronizacji: ${c.path}`,
          body: c.id,
          timestamp: '10:20',
          read: false,
        }));
        return Promise.resolve({
          items,
          unreadCount: items.length,
        } as unknown as RpcResult<'notifications.list'>);
      }
      return base.call(method as never, params);
    }) as RpcTransport['call'],
    subscribe: (listener) => {
      listeners.add(listener);
      const off = base.subscribe(listener);
      return () => {
        listeners.delete(listener);
        off();
      };
    },
  };
  const emit = (event: ShellEvent) => listeners.forEach((listener) => listener(event));
  const changed = () =>
    emit({ type: 'vault.changed', vaultPath: useAppStore.getState().vaultPath, reason: 'pages' });
  return {
    client: new BrulionClient(transport),
    calls,
    /** Another program changed notes; the shell tells the conflicts only when they are others. */
    noteChanged: changed,
    setConflicts(next: ConflictEntry[]) {
      conflicts = next;
      changed();
      emit({ type: 'sync.status', status: status() });
    },
    /** Without a word from the shell. */
    replaceConflicts(next: ConflictEntry[]) {
      conflicts = next;
    },
    holdNextList() {
      holdNext = true;
    },
    release(index: number) {
      held[index]!();
    },
    heldLists: () => held.length,
    /** The page tree is not read until the function given back is called. */
    holdTree() {
      let open = () => {};
      treeGate = new Promise((resolve) => {
        open = () => {
          treeGate = null;
          resolve();
        };
      });
      return () => open();
    },
    /** That note is not read until the function given back is called. */
    holdPage(id: string) {
      let open = () => {};
      pageGate = {
        id,
        open: new Promise((resolve) => {
          open = () => {
            pageGate = null;
            resolve();
          };
        }),
      };
      return () => open();
    },
    heldPages: () => heldPages,
  };
}

const paths = () => useAppStore.getState().conflicts.map((c) => c.path);

afterEach(() => {
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
});

describe('conflicts that appear while the app runs', () => {
  it('shows a conflict copy written by another program, and takes it away when it goes', async () => {
    const disk = notebook();
    await useAppStore.getState().bootstrap(disk.client);
    await waitFor(() => expect(disk.calls).toContain('conflicts.list'));
    expect(paths()).toEqual([]);

    disk.setConflicts([conflict('Remont łazienki.md')]);
    await waitFor(() => expect(paths()).toEqual(['Remont łazienki.md']));
    expect(useAppStore.getState().syncStatus.conflictCount).toBe(1);
    await waitFor(() =>
      expect(useAppStore.getState().notifications.map((n) => n.title)).toEqual([
        'Konflikt synchronizacji: Remont łazienki.md',
      ]),
    );
    expect(useAppStore.getState().notificationsUnreadCount).toBe(1);

    disk.setConflicts([]);
    await waitFor(() => expect(paths()).toEqual([]));
    await waitFor(() => expect(useAppStore.getState().notificationsUnreadCount).toBe(0));
    expect(useAppStore.getState().syncStatus.state).toBe('local');
  });

  it('reads no conflicts for a changed note while there are none', async () => {
    const disk = notebook();
    await useAppStore.getState().bootstrap(disk.client);
    await waitFor(() => expect(disk.calls).toContain('conflicts.list'));
    disk.calls.length = 0;
    for (let i = 0; i < 5; i += 1) disk.noteChanged();
    await waitFor(() => expect(disk.calls).toContain('tree.list'));
    await act(async () => {
      await useAppStore.getState().refreshCoreData();
    });
    expect(disk.calls).not.toContain('conflicts.list');
  });

  it('reads the conflicts shown again only when the shell says that one of them changed', async () => {
    const disk = notebook();
    await useAppStore.getState().bootstrap(disk.client);
    disk.setConflicts([conflict('Plan.md')]);
    await waitFor(() => expect(paths()).toEqual(['Plan.md']));
    await waitFor(() => expect(useAppStore.getState().notificationsUnreadCount).toBe(1));

    disk.calls.length = 0;
    disk.noteChanged();
    await act(async () => {
      await useAppStore.getState().refreshCoreData();
    });
    expect(disk.calls).not.toContain('conflicts.list');

    disk.setConflicts([conflict('Plan.md', 'Dopisane: źdźbło\n')]);
    await waitFor(() =>
      expect(useAppStore.getState().conflicts[0]?.localContent).toBe('Dopisane: źdźbło\n'),
    );
    expect(disk.calls.filter((method) => method === 'conflicts.list')).toHaveLength(1);
  });

  it('follows after the unlock what came and went behind the app lock', async () => {
    const disk = notebook();
    const app = useAppStore.getState;
    await app().bootstrap(disk.client);
    await waitFor(() => expect(disk.calls).toContain('conflicts.list'));
    const behindTheLock = async (next: ConflictEntry[]) => {
      await act(() => app().lockVault());
      disk.calls.length = 0;
      disk.setConflicts(next);
      await waitFor(() => expect(app().syncStatus.conflictCount).toBe(next.length));
      // A locked shell answers no `conflicts.list`.
      expect(disk.calls).not.toContain('conflicts.list');
      await act(async () => expect((await app().unlockVault('brulion')).unlocked).toBe(true));
    };

    await behindTheLock([conflict('Remont łazienki.md')]);
    await waitFor(() => expect(paths()).toEqual(['Remont łazienki.md']));
    await waitFor(() => expect(app().notificationsUnreadCount).toBe(1));

    await behindTheLock([]);
    await waitFor(() => expect(paths()).toEqual([]));
    await waitFor(() => expect(app().notificationsUnreadCount).toBe(0));

    // Nothing in conflict before or after: nothing to read.
    await behindTheLock([]);
    expect(disk.calls).not.toContain('conflicts.list');
  });

  it('reads the notebook again after the unlock, and asks a locked shell for nothing', async () => {
    const disk = notebook();
    const app = useAppStore.getState;
    await app().bootstrap(disk.client);
    await waitFor(() => expect(disk.calls).toContain('conflicts.list'));
    await act(() => app().lockVault());
    disk.calls.length = 0;
    // (Each change on the disk comes with a `vault.changed`.)
    disk.setConflicts([]);
    await act(async () => void (await new Promise((resolve) => setTimeout(resolve, 20))));
    expect(disk.calls).not.toContain('tree.list');
    await act(async () => expect((await app().unlockVault('brulion')).unlocked).toBe(true));
    await waitFor(() => expect(disk.calls).toContain('tree.list'));
  });

  it('reads the notebook on after a reading that waited came to a locked shell and was refused', async () => {
    const disk = notebook();
    const app = useAppStore.getState;
    await app().bootstrap(disk.client);
    await waitFor(() => expect(disk.calls).toContain('conflicts.list'));

    // One reading is on its way and a second waits for it when the app is locked.
    const readTree = disk.holdTree();
    const first = app().refreshCoreData().catch(() => 'refused');
    void app().refreshCoreData();
    await act(() => app().lockVault());
    readTree();
    await act(async () => expect(await first).toBe('refused'));

    disk.calls.length = 0;
    await act(async () => expect((await app().unlockVault('brulion')).unlocked).toBe(true));
    await waitFor(() => expect(disk.calls).toContain('tree.list'));
    // What waits for a reading gets one, as "New note" does.
    await act(() => app().refreshCoreData());
    disk.calls.length = 0;
    disk.noteChanged();
    await waitFor(() => expect(disk.calls).toContain('tree.list'));
  });

  it('keeps the note beside the page when the app is locked while the notebook is being read', async () => {
    const disk = notebook();
    const app = useAppStore.getState;
    await app().bootstrap(disk.client);
    await waitFor(() => expect(disk.calls).toContain('conflicts.list'));
    const beside = app().tree!.folders.flatMap((f) => f.pages)[1]!.id;
    await act(() => app().openInSplitPane(beside));
    expect(app().splitPageId).toBe(beside);

    // The lock comes after the notebook's lists were read and before that note is.
    const readPage = disk.holdPage(beside);
    const reading = app().refreshCoreData();
    await waitFor(() => expect(disk.heldPages()).toBe(1));
    await act(() => app().lockVault());
    readPage();
    await act(() => reading);
    expect(app().splitPageId).toBe(beside);

    await act(async () => expect((await app().unlockVault('brulion')).unlocked).toBe(true));
    await act(() => app().refreshCoreData());
    expect(app().splitPage?.id).toBe(beside);
  });

  it('keeps the newest of two answers that come in the wrong order', async () => {
    const disk = notebook();
    await useAppStore.getState().bootstrap(disk.client);
    await waitFor(() => expect(disk.calls).toContain('conflicts.list'));
    disk.holdNextList();
    disk.setConflicts([conflict('Plan.md')]);
    await waitFor(() => expect(disk.heldLists()).toBe(1));
    disk.setConflicts([conflict('Plan.md'), conflict('Żółw.md')]);
    await waitFor(() => expect(paths()).toEqual(['Plan.md', 'Żółw.md']));
    await act(async () => disk.release(0));
    expect(paths()).toEqual(['Plan.md', 'Żółw.md']);
  });

  it('never shows a late answer for the notebook that was left in the next one', async () => {
    const disk = notebook();
    await useAppStore.getState().bootstrap(disk.client);
    await waitFor(() => expect(disk.calls).toContain('conflicts.list'));
    disk.holdNextList();
    disk.setConflicts([conflict('Tajny plan.md')]);
    await waitFor(() => expect(disk.heldLists()).toBe(1));

    // It comes while the next notebook is still being read, before its own conflicts are.
    disk.replaceConflicts([]);
    const readTree = disk.holdTree();
    const opening = useAppStore.getState().openVault('~/Notatki prywatne');
    await waitFor(() => expect(useAppStore.getState().vaultPath).toBe('~/Notatki prywatne'));
    await act(async () => disk.release(0));
    expect(paths()).toEqual([]);
    await act(async () => {
      readTree();
      await opening;
    });
    expect(paths()).toEqual([]);
  });
});
