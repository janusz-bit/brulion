import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import { ConflictResolverModal } from '@/shell/ConflictResolverModal';
import { MobileChrome } from '@/shell/MobileChrome';
import { Rail } from '@/shell/Rail';
import { StatusBar } from '@/shell/StatusBar';
import { useAppStore } from '@/store/appStore';

interface TauriInternalsMock {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (fn: (event: { payload: unknown }) => void) => number;
}

function installTauriInvoke(
  handler: (cmd: string, args: Record<string, unknown>) => unknown | Promise<unknown>,
) {
  let nextCbId = 1;
  const internals: TauriInternalsMock = {
    invoke: async (cmd, args = {}) => {
      if (cmd === 'plugin:event|listen') return 1;
      if (cmd === 'plugin:event|unlisten') return undefined;
      return handler(cmd, args);
    },
    transformCallback: () => {
      const id = nextCbId;
      nextCbId += 1;
      return id;
    },
  };
  (window as unknown as { __TAURI_INTERNALS__?: TauriInternalsMock }).__TAURI_INTERNALS__ =
    internals;
}

function uninstallTauriInvoke() {
  delete (window as unknown as { __TAURI_INTERNALS__?: TauriInternalsMock }).__TAURI_INTERNALS__;
}

describe('Sync conflicts state cleanup (P0) & placement next to sync control (P1)', () => {
  afterEach(() => {
    uninstallTauriInvoke();
    useAppStore.getState().dispose();
    window.localStorage.clear();
  });

  describe('P0: stale conflict state with 0 conflicts never stays visible in main window', () => {
    it('hides StatusBar conflict badge and shows clean sync status when conflictCount is 0 even if syncStatus.state is stale "conflict"', () => {
      useAppStore.setState({
        language: 'pl',
        syncStatus: {
          state: 'conflict',
          provider: 'Nextcloud',
          lastSyncedAt: '14:20',
          conflictCount: 0,
        },
        conflicts: [],
        syncPendingDeletions: [],
      });

      render(<StatusBar />);

      expect(screen.queryByTestId('statusbar-conflicts-btn')).not.toBeInTheDocument();
      expect(screen.getByTestId('statusbar-sync-btn')).toHaveTextContent('Zsynchronizowano');
      expect(screen.getByTestId('statusbar-sync-btn')).not.toHaveTextContent(/konflikt/i);
    });

    it('hides Rail conflict trigger and never shows "0 konfliktów" when conflictCount is 0', () => {
      useAppStore.setState({
        language: 'pl',
        syncStatus: {
          state: 'conflict',
          provider: 'Nextcloud',
          lastSyncedAt: '14:20',
          conflictCount: 0,
        },
        conflicts: [],
      });

      render(<Rail />);

      expect(screen.queryByTestId('rail-conflicts-btn')).not.toBeInTheDocument();
      const syncBtn = screen.getByTestId('rail-sync-btn');
      expect(syncBtn).toHaveTextContent('Zsynchronizowano');
      expect(syncBtn).not.toHaveTextContent(/0 konflikt/i);
    });

    it('hides MobileChrome conflict trigger and never shows "0 konfliktów" when conflictCount is 0', () => {
      useAppStore.setState({
        language: 'pl',
        mobileDrawerOpen: true,
        syncStatus: {
          state: 'conflict',
          provider: 'Nextcloud',
          lastSyncedAt: '14:20',
          conflictCount: 0,
        },
        conflicts: [],
      });

      render(<MobileChrome title="Notatka-żółć" />);

      expect(screen.queryByTestId('mobile-conflicts-btn')).not.toBeInTheDocument();
      const syncBtn = screen.getByTestId('mobile-drawer-sync-btn');
      expect(syncBtn).toHaveTextContent('Zsynchronizowano');
      expect(syncBtn).not.toHaveTextContent(/0 konflikt/i);
    });

    it('resolveConflict clears stale backend conflict state, refreshes tree & active Polish page, and removes main-window conflict buttons immediately', async () => {
      const base = createMockTransport({ seedConflictStatus: true });
      const calledMethods: string[] = [];
      let conflictResolved = false;

      const polishNoteId = 'Notatka-żółć.md';
      const polishConflictId = 'Notatka-żółć.sync-conflict-20261219-140000-ABC.md';
      const polishConflict = {
        id: polishConflictId,
        path: polishNoteId,
        localUpdatedAt: '14:15',
        remoteUpdatedAt: '14:20',
        localPreview: '# Notatka-żółć\n- Wersja lokalna',
        remotePreview: '# Notatka-żółć\n- Wersja zdalna ąćęłńóśźż',
      };

      const transport: RpcTransport = {
        ...base,
        call: (async (method: string, params: unknown) => {
          calledMethods.push(method);
          if (method === 'conflicts.list') {
            return { conflicts: conflictResolved ? [] : [polishConflict] };
          }
          if (method === 'conflicts.resolve') {
            conflictResolved = true;
            return { resolved: true, remaining: 0 };
          }
          if (method === 'sync.status') {
            // Simulate a stale backend that still reports state: 'conflict' even after conflictCount drops to 0.
            return {
              state: 'conflict',
              provider: 'Nextcloud',
              lastSyncedAt: '14:20',
              conflictCount: conflictResolved ? 0 : 1,
            };
          }
          if (method === 'page.read' && (params as { pageId?: string })?.pageId === polishNoteId) {
            return {
              id: polishNoteId,
              title: 'Notatka-żółć',
              folderId: 'folder-notes',
              folderName: 'Notatki',
              mode: 'outline',
              favorite: false,
              content: conflictResolved
                ? '# Notatka-żółć\n- Wersja zdalna ąćęłńóśźż'
                : '# Notatka-żółć\n- Wersja lokalna',
              blocks: [
                {
                  id: 'b1',
                  text: conflictResolved ? 'Wersja zdalna ąćęłńóśźż' : 'Wersja lokalna',
                  indent: 0,
                },
              ],
              updatedAt: '14:20',
              properties: [],
              tags: [],
            };
          }
          if (
            method === 'page.backlinks' &&
            (params as { pageId?: string })?.pageId === polishNoteId
          ) {
            return { linked: [], unlinked: [] };
          }
          if (
            method === 'page.outline' &&
            (params as { pageId?: string })?.pageId === polishNoteId
          ) {
            return { items: [] };
          }
          return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
        }) as RpcTransport['call'],
      };

      const client = new BrulionClient(transport);
      await useAppStore.getState().bootstrap(client);
      useAppStore.setState({
        language: 'pl',
        activeDestination: 'page',
        activePageId: polishNoteId,
        mobileDrawerOpen: true,
      });

      render(
        <>
          <StatusBar />
          <Rail />
          <MobileChrome title="Notatka-żółć" />
        </>,
      );

      // Before resolution: all three surfaces show the 1 conflict trigger.
      expect(screen.getByTestId('statusbar-conflicts-btn')).toHaveTextContent('1 konflikt');
      expect(screen.getByTestId('rail-conflicts-btn')).toBeInTheDocument();
      expect(screen.getByTestId('mobile-conflicts-btn')).toBeInTheDocument();

      calledMethods.length = 0;

      await act(async () => {
        await useAppStore.getState().resolveConflict(polishConflictId, 'remote');
      });

      // Immediately after resolveConflict: store normalized out of 'conflict', tree & active page refreshed.
      const state = useAppStore.getState();
      expect(state.conflicts).toEqual([]);
      expect(state.syncStatus.conflictCount).toBe(0);
      expect(state.syncStatus.state).toBe('synced');
      expect(calledMethods).toContain('tree.list');
      expect(calledMethods).toContain('page.read');
      expect(state.activePage?.content).toContain('Wersja zdalna ąćęłńóśźż');

      // All conflict buttons in main window disappear immediately.
      await waitFor(() => {
        expect(screen.queryByTestId('statusbar-conflicts-btn')).not.toBeInTheDocument();
        expect(screen.queryByTestId('rail-conflicts-btn')).not.toBeInTheDocument();
        expect(screen.queryByTestId('mobile-conflicts-btn')).not.toBeInTheDocument();
      });
      expect(screen.getByTestId('statusbar-sync-btn')).toHaveTextContent('Zsynchronizowano');
      expect(screen.getByTestId('rail-sync-btn')).toHaveTextContent('Zsynchronizowano');
      expect(screen.getByTestId('mobile-drawer-sync-btn')).toHaveTextContent('Zsynchronizowano');
    });

    it('redirects safely to the original note and closes stale conflict tabs/split pane when resolving an open conflict copy', async () => {
      const base = createMockTransport({ seedConflictStatus: true });
      const closedTabIds: string[] = [];
      let conflictResolved = false;

      const originalPath = 'Notatka-żółć.md';
      const conflictCopyId = 'Notatka-żółć.sync-conflict-20261219-140000-ABC.md';
      const conflictEntry = {
        id: conflictCopyId,
        path: originalPath,
        localUpdatedAt: '14:15',
        remoteUpdatedAt: '14:20',
        localPreview: 'Lokalna',
        remotePreview: 'Zdalna',
      };

      const transport: RpcTransport = {
        ...base,
        call: (async (method: string, params: unknown) => {
          if (method === 'conflicts.list') {
            return { conflicts: conflictResolved ? [] : [conflictEntry] };
          }
          if (method === 'conflicts.resolve') {
            conflictResolved = true;
            return { resolved: true, remaining: 0 };
          }
          if (method === 'sync.status') {
            return {
              state: conflictResolved ? 'synced' : 'conflict',
              provider: 'Nextcloud',
              lastSyncedAt: '14:20',
              conflictCount: conflictResolved ? 0 : 1,
            };
          }
          if (method === 'tabs.close') {
            const tabId = (params as { tabId: string }).tabId;
            closedTabIds.push(tabId);
            return {
              tabs: [{ id: 'tab-journal', title: 'Dziennik', target: { destination: 'journal' } }],
              activeTabId: 'tab-journal',
            };
          }
          if (method === 'page.read' && (params as { pageId?: string })?.pageId === originalPath) {
            return {
              id: originalPath,
              title: 'Notatka-żółć',
              folderId: 'folder-notes',
              folderName: 'Notatki',
              mode: 'outline',
              favorite: false,
              content: '# Notatka-żółć\nPo rozwiązaniu konfliktu',
              blocks: [{ id: 'b1', text: 'Po rozwiązaniu konfliktu', indent: 0 }],
              updatedAt: '14:20',
              properties: [],
              tags: [],
            };
          }
          if (
            method === 'page.backlinks' &&
            (params as { pageId?: string })?.pageId === originalPath
          ) {
            return { linked: [], unlinked: [] };
          }
          if (
            method === 'page.outline' &&
            (params as { pageId?: string })?.pageId === originalPath
          ) {
            return { items: [] };
          }
          return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
        }) as RpcTransport['call'],
      };

      await useAppStore.getState().bootstrap(new BrulionClient(transport));
      useAppStore.setState({
        activeDestination: 'page',
        activePageId: conflictCopyId,
        splitPageId: conflictCopyId,
        tabs: [
          { id: 'tab-journal', title: 'Dziennik', target: { destination: 'journal' } },
          {
            id: 'tab-conflict-copy',
            title: 'Notatka-żółć.sync-conflict',
            target: { destination: 'page', pageId: conflictCopyId },
          },
        ],
        activeTabId: 'tab-conflict-copy',
      });

      await act(async () => {
        await useAppStore.getState().resolveConflict(conflictCopyId, 'local');
      });

      const state = useAppStore.getState();
      expect(closedTabIds).toContain('tab-conflict-copy');
      expect(state.splitPageId).toBeNull();
      expect(state.activePageId).toBe(originalPath);
      expect(state.activePage?.title).toBe('Notatka-żółć');
    });
  });

  describe('P1: sync conflicts icon placed directly next to sync control across StatusBar, Rail, and MobileChrome', () => {
    it('places StatusBar conflicts button immediately next to statusbar-sync-btn inside a sync cluster and before guard button', () => {
      const setConflictModalOpen = vi.fn();
      useAppStore.setState({
        language: 'pl',
        syncStatus: {
          state: 'conflict',
          provider: 'Nextcloud',
          lastSyncedAt: '14:20',
          conflictCount: 2,
        },
        conflicts: [
          {
            id: 'c1',
            path: 'Notatka-żółć.md',
            localUpdatedAt: '14:15',
            remoteUpdatedAt: '14:20',
            localPreview: 'a',
            remotePreview: 'b',
          },
          {
            id: 'c2',
            path: 'Projekty/Łódź.md',
            localUpdatedAt: '14:16',
            remoteUpdatedAt: '14:20',
            localPreview: 'c',
            remotePreview: 'd',
          },
        ],
        syncPendingDeletions: [{ path: 'Stara.md', direction: 'local' }],
        setConflictModalOpen,
      });

      render(<StatusBar />);

      const cluster = screen.getByTestId('statusbar-sync-cluster');
      const syncBtn = within(cluster).getByTestId('statusbar-sync-btn');
      const conflictsBtn = within(cluster).getByTestId('statusbar-conflicts-btn');
      const guardBtn = screen.getByTestId('statusbar-sync-guard-btn');

      // Direct DOM adjacency inside the sync cluster, before guard button
      expect(syncBtn.nextElementSibling).toBe(conflictsBtn);
      expect(
        Boolean(cluster.compareDocumentPosition(guardBtn) & Node.DOCUMENT_POSITION_FOLLOWING),
      ).toBe(true);
      expect(screen.getAllByTestId('statusbar-conflicts-btn')).toHaveLength(1);
      expect(conflictsBtn).toHaveTextContent('2 konflikty');

      fireEvent.click(conflictsBtn);
      expect(setConflictModalOpen).toHaveBeenCalledWith(true);
    });

    it('renders Rail conflicts button directly next to rail-sync-btn and opens ConflictResolverModal without triggering sync', () => {
      const triggerSync = vi.fn(async () => {});
      const setConflictModalOpen = vi.fn();
      useAppStore.setState({
        language: 'pl',
        syncStatus: {
          state: 'conflict',
          provider: 'Nextcloud',
          lastSyncedAt: '14:20',
          conflictCount: 2,
        },
        conflicts: [
          {
            id: 'c1',
            path: 'Notatka-żółć.md',
            localUpdatedAt: '14:15',
            remoteUpdatedAt: '14:20',
            localPreview: 'a',
            remotePreview: 'b',
          },
          {
            id: 'c2',
            path: 'Druga.md',
            localUpdatedAt: '14:16',
            remoteUpdatedAt: '14:20',
            localPreview: 'c',
            remotePreview: 'd',
          },
        ],
        triggerSync,
        setConflictModalOpen,
      });

      render(<Rail />);

      const cluster = screen.getByTestId('rail-sync-cluster');
      const syncBtn = within(cluster).getByTestId('rail-sync-btn');
      const conflictsBtn = within(cluster).getByTestId('rail-conflicts-btn');

      expect(syncBtn.nextElementSibling).toBe(conflictsBtn);
      expect(conflictsBtn).toHaveTextContent('2 konflikty');

      fireEvent.click(conflictsBtn);
      expect(setConflictModalOpen).toHaveBeenCalledWith(true);
      expect(triggerSync).not.toHaveBeenCalled();

      fireEvent.click(syncBtn);
      expect(triggerSync).toHaveBeenCalledTimes(1);
    });

    it('renders MobileChrome conflicts button directly next to mobile-drawer-sync-btn, closes drawer, and opens ConflictResolverModal', () => {
      const setConflictModalOpen = vi.fn();
      const setMobileDrawerOpen = vi.fn();
      useAppStore.setState({
        language: 'pl',
        mobileDrawerOpen: true,
        syncStatus: {
          state: 'conflict',
          provider: 'Nextcloud',
          lastSyncedAt: '14:20',
          conflictCount: 1,
        },
        conflicts: [
          {
            id: 'c1',
            path: 'Notatka-żółć.md',
            localUpdatedAt: '14:15',
            remoteUpdatedAt: '14:20',
            localPreview: 'a',
            remotePreview: 'b',
          },
        ],
        setConflictModalOpen,
        setMobileDrawerOpen,
      });

      render(<MobileChrome title="Dziennik" />);

      const conflictsBtn = screen.getByTestId('mobile-conflicts-btn');
      const syncBtn = screen.getByTestId('mobile-drawer-sync-btn');
      expect(conflictsBtn.nextElementSibling).toBe(syncBtn);
      expect(conflictsBtn).toHaveTextContent('1 konflikt');

      fireEvent.click(conflictsBtn);
      expect(setMobileDrawerOpen).toHaveBeenCalledWith(false);
      expect(setConflictModalOpen).toHaveBeenCalledWith(true);
    });
  });

  describe('Bonus: ACP fallback setup & queued messages localize in German (de)', () => {
    it('localizes default ACP setup notice and queued toast in German', async () => {
      let callNum = 0;
      installTauriInvoke((cmd) => {
        if (cmd === 'acp_thread_send') {
          callNum += 1;
          if (callNum === 1) {
            return { routed: false, needsAcpSetup: true };
          }
          return {
            routed: true,
            queued: true,
            sessionId: 'acp_de_1',
            agentName: 'Claude Code',
          };
        }
        return {};
      });

      await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
      useAppStore.setState({ language: 'de', toasts: [] });

      await expect(
        useAppStore.getState().sendAgentMessage({
          threadId: 'thread-de-1',
          message: 'Prüfe Notizen',
          project: 'pantry',
          mode: 'build',
        }),
      ).rejects.toThrow(/Noch kein lokaler ACP-Agent erkannt/);
      expect(useAppStore.getState().acpSetupNotice).toContain('Noch kein lokaler ACP-Agent erkannt');

      useAppStore.setState({ toasts: [] });
      await useAppStore.getState().sendAgentMessage({
        threadId: 'thread-de-1',
        message: 'Nachfrage',
        deliveryMode: 'queue',
      });
      expect(
        useAppStore
          .getState()
          .toasts.some((toast) => toast.message === 'Nachricht für Claude Code eingereiht'),
      ).toBe(true);
    });
  });
});

describe('ConflictResolverModal while the list changes under it', () => {
  const entry = (path: string, localLine: string) => ({
    id: `${path}.sync-conflict`,
    path,
    localUpdatedAt: '10:15',
    remoteUpdatedAt: '10:20',
    localPreview: localLine,
    remotePreview: 'Wersja z telefonu',
    localContent: `${localLine}\n`,
    remoteContent: 'Wersja z telefonu\n',
    hunks: [
      { kind: 'ok' as const, lines: ['# Plan'], base: [], local: [], remote: [] },
      {
        kind: 'conflict' as const,
        lines: [],
        base: [],
        local: [localLine],
        remote: ['Wersja z telefonu'],
      },
    ],
  });

  async function openModal(first: ReturnType<typeof entry>) {
    let conflicts = [first];
    const resolved: unknown[] = [];
    const base = createMockTransport();
    const client = new BrulionClient({
      ...base,
      call: (async (method: string, params: unknown) => {
        if (method === 'conflicts.list') return { conflicts };
        if (method === 'conflicts.resolve') {
          resolved.push(params);
          return { resolved: true, remaining: 0 };
        }
        return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
      }) as RpcTransport['call'],
    });
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({ language: 'pl', conflictModalOpen: true });
    render(<ConflictResolverModal />);
    await screen.findByTestId('conflict-active-path');
    return {
      resolved,
      async nowThereAre(next: ReturnType<typeof entry>[]) {
        conflicts = next;
        await act(async () => {
          await useAppStore.getState().loadConflicts();
        });
      },
    };
  }

  afterEach(() => {
    act(() => useAppStore.setState({ conflictModalOpen: false, conflicts: [] }));
    window.localStorage.removeItem('brulion.conflictResolverMode');
  });

  it('decides on the conflict looked at, not on one that was sorted before it', async () => {
    const seen = entry('Zakupy.md', 'Wersja z komputera');
    const modal = await openModal(seen);
    expect(screen.getByTestId('conflict-active-path')).toHaveTextContent('Zakupy.md');
    await modal.nowThereAre([entry('Adresy.md', 'Inna notatka'), seen]);
    expect(screen.getByTestId('conflict-active-path')).toHaveTextContent('Zakupy.md');
    fireEvent.click(screen.getByTestId('conflict-keep-local-btn'));
    await waitFor(() => expect(modal.resolved).toHaveLength(1));
    expect(modal.resolved[0]).toMatchObject({ conflictId: 'Zakupy.md.sync-conflict' });
  });

  it('drops the choices made for a text that is another one now', async () => {
    window.localStorage.setItem('brulion.conflictResolverMode', 'merge');
    const modal = await openModal(entry('Zakupy.md', 'Wersja z komputera'));
    expect(screen.getByTestId('conflict-merge-remaining')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('conflict-hunk-0-local'));
    expect(screen.queryByTestId('conflict-merge-remaining')).toBeNull();
    // The same texts read again keep them.
    await modal.nowThereAre([entry('Zakupy.md', 'Wersja z komputera')]);
    expect(screen.queryByTestId('conflict-merge-remaining')).toBeNull();
    await modal.nowThereAre([entry('Zakupy.md', 'Dopisane na komputerze')]);
    expect(screen.getByTestId('conflict-merge-remaining')).toBeInTheDocument();
  });
});
