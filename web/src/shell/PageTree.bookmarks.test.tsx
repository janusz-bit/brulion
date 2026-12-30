import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  RpcCallError,
  type BookmarkItemDto,
  type BrulionClient,
  type ShellEvent,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { PageTree } from './PageTree';

const PRISTINE = useAppStore.getState();

const DAMAGED_PL =
  'Plik „.brulion/bookmarks.json” jest uszkodzony. Nic w nim nie zmieniono. Przywróć go z kopii zapasowej albo zmień jego nazwę, aby zacząć od pustego.';
const STILL_UNREAD_PL = 'Nadal nie udało się odczytać pliku';

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeFakeClient(options: {
  onList: (vaultPath: string) => Promise<{ items: BookmarkItemDto[] }>;
  onSave: (
    vaultPath: string,
    params: { items: BookmarkItemDto[]; baseItems?: BookmarkItemDto[] },
  ) => Promise<{ items: BookmarkItemDto[] }>;
}) {
  const listeners = new Map<string, Set<(ev: ShellEvent) => void>>();
  const saveCalls: Array<{
    vaultPath: string;
    items: BookmarkItemDto[];
    baseItems?: BookmarkItemDto[];
  }> = [];

  const client = {
    call: vi.fn((method: string, params: unknown) => {
      const activeVault = useAppStore.getState().vaultPath ?? '';
      if (method === 'bookmarks.list') {
        return options.onList(activeVault);
      }
      if (method === 'bookmarks.save') {
        const p = params as { items: BookmarkItemDto[]; baseItems?: BookmarkItemDto[] };
        saveCalls.push({ vaultPath: activeVault, items: p.items, baseItems: p.baseItems });
        return options.onSave(activeVault, p);
      }
      return Promise.resolve({});
    }),
    on: vi.fn((eventType: string, handler: (ev: ShellEvent) => void) => {
      let set = listeners.get(eventType);
      if (!set) {
        set = new Set();
        listeners.set(eventType, set);
      }
      set.add(handler);
      return () => {
        set?.delete(handler);
      };
    }),
  } as unknown as BrulionClient;

  const emit = (ev: ShellEvent) => {
    for (const fn of listeners.get(ev.type) ?? []) {
      fn(ev);
    }
  };

  return { client, saveCalls, emit };
}

function seedStore(client: BrulionClient, vaultPath: string, vaultName = 'Notatnik') {
  useAppStore.setState({
    client,
    language: 'pl',
    vaultPath,
    vaultName,
    activeDestination: 'page',
    activePageId: 'Start.md',
    activePage: {
      id: 'Start.md',
      title: 'Start',
      folderId: '',
      content: '# Start\n',
      blocks: [],
      tags: [],
      links: [],
      backlinks: [],
      outline: [],
      properties: [],
      favorite: false,
      pinned: false,
      encrypted: false,
      locked: false,
      updatedAt: 'teraz',
      wordCount: 1,
      charCount: 5,
    } as never,
    tree: { folders: [], favorites: [], recent: [], openTasks: 0, overdueTasks: 0, totalPages: 0 },
    agentThreads: [],
    toasts: [],
    lockStatus: {
      ...PRISTINE.lockStatus,
      enabled: false,
      locked: false,
      pinConfigured: false,
    },
  });
}

beforeEach(() => {
  useAppStore.setState(PRISTINE, true);
});

afterEach(() => {
  cleanup();
  useAppStore.setState(PRISTINE, true);
  vi.restoreAllMocks();
});

describe('PageTree bookmarks safety', () => {
  it('clears bookmarks on vault switch and refuses add/new-group before bookmarks.list answers', async () => {
    const firstList = deferred<{ items: BookmarkItemDto[] }>();
    const secondList = deferred<{ items: BookmarkItemDto[] }>();
    const { client, saveCalls } = makeFakeClient({
      onList: (vp) => (vp === '/vault-1' ? firstList.promise : secondList.promise),
      onSave: (_vp, p) => Promise.resolve({ items: p.items }),
    });

    seedStore(client, '/vault-1', 'Pierwszy');
    render(<PageTree />);
    fireEvent.click(screen.getByTestId('pagetree-tab-bookmarks'));

    // Before the very first bookmarks.list answers, add & new-group must not save an empty list.
    fireEvent.click(screen.getByTestId('bookmarks-add-current-btn'));
    fireEvent.click(screen.getByTestId('bookmarks-add-group-btn'));
    expect(saveCalls).toHaveLength(0);

    // Vault 1 bookmarks arrive.
    const v1Bookmark: BookmarkItemDto = {
      id: 'bm-v1',
      kind: 'file',
      title: 'Zakładka pierwszego',
      path: 'Start.md',
    };
    await act(async () => {
      firstList.resolve({ items: [v1Bookmark] });
    });
    await waitFor(() =>
      expect(screen.getByTestId('pagetree-bookmarks')).toHaveTextContent('Zakładka pierwszego'),
    );

    // Switch to Vault 2 while Vault 2's bookmarks.list is still pending.
    act(() => {
      useAppStore.setState({ vaultPath: '/vault-2', vaultName: 'Drugi' });
    });

    // Vault 1's bookmarks must disappear immediately, and clicking add/new-group must NOT write
    // Vault 1's bookmarks (or an empty list) into Vault 2.
    expect(screen.getByTestId('pagetree-bookmarks')).not.toHaveTextContent('Zakładka pierwszego');
    fireEvent.click(screen.getByTestId('bookmarks-add-current-btn'));
    fireEvent.click(screen.getByTestId('bookmarks-add-group-btn'));
    expect(saveCalls).toHaveLength(0);

    // Once Vault 2's bookmarks.list answers, saving uses Vault 2's list and passes baseItems.
    const v2Bookmark: BookmarkItemDto = {
      id: 'bm-v2',
      kind: 'file',
      title: 'Zakładka drugiego',
      path: 'Inna.md',
    };
    await act(async () => {
      secondList.resolve({ items: [v2Bookmark] });
    });
    await waitFor(() =>
      expect(screen.getByTestId('pagetree-bookmarks')).toHaveTextContent('Zakładka drugiego'),
    );

    fireEvent.click(screen.getByTestId('bookmarks-add-group-btn'));
    await waitFor(() => expect(saveCalls).toHaveLength(1));
    expect(saveCalls[0]!.vaultPath).toBe('/vault-2');
    expect(saveCalls[0]!.baseItems).toEqual([v2Bookmark]);
    expect(saveCalls[0]!.items.map((i) => i.title)).toEqual(['Zakładka drugiego', 'Nowa grupa 1']);
  });

  it('surfaces store_unreadable, blocks saves until readable again, and recovers on retry', async () => {
    let damaged = true;
    const validItem: BookmarkItemDto = {
      id: 'bm-ok',
      kind: 'file',
      title: 'Źdźbło',
      path: 'Źdźbło.md',
    };
    const { client, saveCalls } = makeFakeClient({
      onList: () =>
        damaged
          ? Promise.reject(new RpcCallError(DAMAGED_PL, 'store_unreadable'))
          : Promise.resolve({ items: [validItem] }),
      onSave: (_vp, p) =>
        damaged
          ? Promise.reject(new RpcCallError(DAMAGED_PL, 'store_unreadable'))
          : Promise.resolve({ items: p.items }),
    });

    seedStore(client, '/vault-1', 'Brulion');
    render(<PageTree />);
    fireEvent.click(screen.getByTestId('pagetree-tab-bookmarks'));

    const problem = await screen.findByTestId('bookmarks-file-problem');
    expect(problem).toHaveTextContent(DAMAGED_PL);
    expect(screen.getByTestId('pagetree-bookmarks')).not.toHaveTextContent('Brak zakładek.');

    // Clicking add / new-group while unreadable must NOT call bookmarks.save.
    fireEvent.click(screen.getByTestId('bookmarks-add-current-btn'));
    fireEvent.click(screen.getByTestId('bookmarks-add-group-btn'));
    expect(saveCalls).toHaveLength(0);

    // Retry while still damaged reports that the file is still unreadable.
    fireEvent.click(screen.getByTestId('bookmarks-file-retry-btn'));
    await waitFor(() =>
      expect(useAppStore.getState().toasts.map((toast) => toast.message)).toContain(STILL_UNREAD_PL),
    );
    expect(screen.getByTestId('bookmarks-file-problem')).toHaveTextContent(DAMAGED_PL);

    // Once mended on disk, retry loads bookmarks and clears the error.
    damaged = false;
    fireEvent.click(screen.getByTestId('bookmarks-file-retry-btn'));
    await waitFor(() => expect(screen.queryByTestId('bookmarks-file-problem')).toBeNull());
    expect(screen.getByTestId('pagetree-bookmarks')).toHaveTextContent('Źdźbło');
  });

  it('shows the error and does not keep an unsaved group when bookmarks.save is refused as store_unreadable', async () => {
    let damagedOnDisk = false;
    const initial: BookmarkItemDto = {
      id: 'bm-1',
      kind: 'file',
      title: 'Start',
      path: 'Start.md',
    };
    const { client, saveCalls } = makeFakeClient({
      onList: () =>
        damagedOnDisk
          ? Promise.reject(new RpcCallError(DAMAGED_PL, 'store_unreadable'))
          : Promise.resolve({ items: [initial] }),
      onSave: () =>
        damagedOnDisk
          ? Promise.reject(new RpcCallError(DAMAGED_PL, 'store_unreadable'))
          : Promise.resolve({ items: [initial] }),
    });

    seedStore(client, '/vault-1', 'Brulion');
    render(<PageTree />);
    fireEvent.click(screen.getByTestId('pagetree-tab-bookmarks'));
    await waitFor(() =>
      expect(screen.getByTestId('pagetree-bookmarks')).toHaveTextContent('Start'),
    );

    // File becomes truncated on disk right before user clicks "New group".
    damagedOnDisk = true;
    fireEvent.click(screen.getByTestId('bookmarks-add-group-btn'));
    await waitFor(() => expect(saveCalls).toHaveLength(1));

    const problem = await screen.findByTestId('bookmarks-file-problem');
    expect(problem).toHaveTextContent(DAMAGED_PL);
    expect(useAppStore.getState().toasts.map((toast) => toast.message)).toContain(DAMAGED_PL);
    expect(screen.getByTestId('pagetree-bookmarks')).not.toHaveTextContent('Nowa grupa 1');
  });

  it('preserves externally added "Źdźbło" via baseItems merge and reloads on vault.changed', async () => {
    const startItem: BookmarkItemDto = {
      id: 'bm-start',
      kind: 'file',
      title: 'Start',
      path: 'Start.md',
    };
    const externalItem: BookmarkItemDto = {
      id: 'bm-zdzblo',
      kind: 'file',
      title: 'Źdźbło',
      path: 'Źdźbło.md',
    };
    let disk: BookmarkItemDto[] = [startItem];

    const { client, saveCalls, emit } = makeFakeClient({
      onList: () => Promise.resolve({ items: [...disk] }),
      onSave: (_vp, p) => {
        // Simulate server 3-way merge: preserve items on disk not present in baseItems.
        if (p.baseItems) {
          const baseIds = new Set(p.baseItems.map((i) => i.id));
          const nextIds = new Set(p.items.map((i) => i.id));
          const externalOnly = disk.filter((i) => !baseIds.has(i.id) && !nextIds.has(i.id));
          const addedLocally = p.items.filter((i) => !baseIds.has(i.id));
          const kept = disk.filter((i) => nextIds.has(i.id));
          disk = [...kept, ...externalOnly, ...addedLocally];
        } else {
          disk = [...p.items];
        }
        return Promise.resolve({ items: [...disk] });
      },
    });

    seedStore(client, '/vault-1', 'Brulion');
    render(<PageTree />);
    fireEvent.click(screen.getByTestId('pagetree-tab-bookmarks'));
    await waitFor(() =>
      expect(screen.getByTestId('pagetree-bookmarks')).toHaveTextContent('Start'),
    );

    // Another program adds "Źdźbło" to `.brulion/bookmarks.json` before any reload event.
    disk = [startItem, externalItem];

    // User clicks "New group" with the panel's older list.
    fireEvent.click(screen.getByTestId('bookmarks-add-group-btn'));
    await waitFor(() => expect(saveCalls).toHaveLength(1));
    expect(saveCalls[0]!.baseItems).toEqual([startItem]);
    await waitFor(() => {
      const text = screen.getByTestId('pagetree-bookmarks').textContent ?? '';
      expect(text).toContain('Źdźbło');
      expect(text).toContain('Nowa grupa 1');
    });

    // External sync adds another bookmark and emits `vault.changed` — panel reloads automatically.
    const syncedItem: BookmarkItemDto = {
      id: 'bm-ges',
      kind: 'file',
      title: 'Gęś',
      path: 'Gęś.md',
    };
    disk = [...disk, syncedItem];
    act(() => {
      emit({ type: 'vault.changed', vaultPath: '/vault-1', reason: 'opened' });
    });
    await waitFor(() =>
      expect(screen.getByTestId('pagetree-bookmarks')).toHaveTextContent('Gęś'),
    );
  });
});
