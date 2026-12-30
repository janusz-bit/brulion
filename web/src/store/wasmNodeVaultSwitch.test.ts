import { afterEach, beforeEach, expect, it } from 'vitest';
import {
  buildMinimalSnapshot,
  createNodeWasmHarness,
  describeWithNodeWasm,
  type NodeWasmHarness,
} from '@/test/wasmNodeTransport';
import { useAppStore } from './appStore';

// 2026-12-22T12:00:00Z in Europe/Warsaw (UTC+1).
const FIXED_UTC_MS = Date.UTC(2026, 11, 22, 12, 0, 0);
const FIXED_TZ = 'Europe/Warsaw';

const HOME_MARKER = 'TylkoWDomowymZażółć';
const WORK_MARKER = 'TylkoWSłużbowymŁódź';

const INITIAL_SNAPSHOT = buildMinimalSnapshot({
  vaultPath: '/brulion-web',
  files: {
    'Dom/Tajne.md': `# Domowy notatnik\n\n${HOME_MARKER} ąćęłńóśźż.\n- [ ] Zadanie domowe 📅 2026-12-22\n`,
    'Dom/Druga.md': '# Druga strona domowa\n\nTreść pomocnicza.\n',
    'Dom/Tajne.sync-conflict-20261222-101500-ABCDEFG.md': `# Domowy notatnik\n\nKonflikt ${HOME_MARKER}.\n`,
  },
  extraVaults: {
    '/brulion-praca': {
      'Praca/Projekt.md': `# Projekt służbowy\n\n${WORK_MARKER} ąćęłńóśźż.\n- [ ] Zadanie służbowe 📅 2026-12-22\n`,
    },
  },
});

const PRISTINE = useAppStore.getState();

function collectStoreLeaks(needle: string): string[] {
  const state = useAppStore.getState() as unknown as Record<string, unknown>;
  const leaks: string[] = [];
  for (const [key, value] of Object.entries(state)) {
    if (key === 'client' || key === 'recentVaults' || typeof value === 'function') continue;
    try {
      const json = JSON.stringify(value);
      if (json?.includes(needle)) {
        leaks.push(key);
      }
    } catch {
      // Ignore non-serializable fields.
    }
  }
  return leaks;
}

describeWithNodeWasm(
  'Node brulion-wasm integration: Notebook switching & real Rust tab identity',
  () => {
    let harness: NodeWasmHarness | undefined;

    beforeEach(async () => {
      harness = await createNodeWasmHarness({
        language: 'pl',
        fixedClockUtcMs: FIXED_UTC_MS,
        fixedClockTz: FIXED_TZ,
        snapshot: INITIAL_SNAPSHOT,
      });
      await useAppStore.getState().bootstrap(harness.client);
    });

    afterEach(() => {
      useAppStore.getState().dispose();
      useAppStore.setState(PRISTINE, true);
      harness?.dispose();
      harness = undefined;
    });

    const requireHarness = (): NodeWasmHarness => {
      if (!harness) throw new Error('NodeWasmHarness not initialized');
      return harness;
    };

    it('switches vaults cleanly without leaking pages, split pane, stack, conflicts, tasks, or search state across notebooks', async () => {
      const h = requireHarness();
      const store = useAppStore.getState;

      // 1. Populate rich state in Vault A (`/brulion-web`).
      await store().openPage('Dom/Tajne.md');
      await store().openInSplitPane('Dom/Druga.md');
      await store().pushToSidebarStack('Dom/Tajne.md');
      await store().loadConflicts();
      await store().loadTasks();

      expect(store().vaultPath).toBe('/brulion-web');
      expect(store().activePage?.content).toContain(HOME_MARKER);
      expect(store().splitPageId).toBe('Dom/Druga.md');
      expect(store().stackedPages.some((p) => p.id === 'Dom/Tajne.md')).toBe(true);
      expect(store().conflicts).toHaveLength(1);

      // 2. Switch to Vault B (`/brulion-praca`) via appStore.
      await store().openVault('/brulion-praca');
      expect(store().vaultPath).toBe('/brulion-praca');

      const workTreePages = (store().tree?.folders ?? []).flatMap((f) => f.pages);
      expect(workTreePages.map((p) => p.id)).toEqual(['Praca/Projekt.md']);
      expect(store().splitPageId).toBeNull();
      expect(store().stackedPages).toEqual([]);
      expect(store().conflicts).toEqual([]);

      // Zero state from Vault A may remain in Zustand store or backend search/tasks!
      expect(collectStoreLeaks(HOME_MARKER)).toEqual([]);
      const workSearch = await h.client.call('search.query', { query: HOME_MARKER });
      expect(workSearch.results).toEqual([]);

      const workTasks = await h.client.call('tasks.list', { filter: 'all' });
      const workTaskTexts = workTasks.sections.flatMap((s) => s.items).map((t) => t.text);
      expect(workTaskTexts).toContain('Zadanie służbowe');
      expect(workTaskTexts.some((t) => t.includes('Zadanie domowe'))).toBe(false);

      // 3. Create a brand-new third vault with Polish name and write a note to it.
      await store().createVault('Archiwum ąćęłń', '/brulion-archiwum');
      expect(store().vaultPath).toBe('/brulion-archiwum');
      expect(collectStoreLeaks(WORK_MARKER)).toEqual([]);

      const createdNote = await h.client.call('page.create', {
        title: 'Wpis archiwalny',
      });
      await h.client.call('page.write', {
        pageId: createdNote.id,
        content: '# Wpis archiwalny\n\nNowy notatnik: ąćęłńóśźż.\n',
      });

      // 4. Switching back to Vault A restores Vault A's original notes cleanly.
      await store().openVault('/brulion-web');
      expect(store().vaultPath).toBe('/brulion-web');
      const restored = await h.client.call('page.read', { pageId: 'Dom/Tajne.md' });
      expect(restored.content).toContain(HOME_MARKER);
      expect(collectStoreLeaks('Wpis archiwalny')).toEqual([]);
    });

    it('enforces real Rust tabs.open target identity, pinned tab close guard, and localized fallback tab', async () => {
      const h = requireHarness();

      // Opening distinct targets creates separate tabs; identical target reuses existing tab.
      const pdfA = { destination: 'pdf' as const, filePath: 'Załączniki/umowa-źródłowa.pdf' };
      const pdfB = { destination: 'pdf' as const, filePath: 'Załączniki/żółć.pdf' };
      await h.client.call('tabs.open', { target: pdfA, activate: true });
      await h.client.call('tabs.open', { target: pdfB, activate: true });
      const reopened = await h.client.call('tabs.open', { target: { ...pdfA }, activate: true });

      const pdfATabs = reopened.tabs.filter((t) => t.target.filePath === pdfA.filePath);
      expect(pdfATabs).toHaveLength(1);
      expect(reopened.activeTabId).toBe(pdfATabs[0]!.id);

      // Pinned tab cannot be closed until unpinned.
      const targetTabId = pdfATabs[0]!.id;
      const pinned = await h.client.call('tabs.pin', { tabId: targetTabId, pinned: true });
      const refusedClose = await h.client.call('tabs.close', { tabId: targetTabId });
      expect(refusedClose).toEqual(pinned);
      expect(refusedClose.tabs.some((t) => t.id === targetTabId && t.pinned)).toBe(true);

      await h.client.call('tabs.pin', { tabId: targetTabId, pinned: false });
      const closed = await h.client.call('tabs.close', { tabId: targetTabId });
      expect(closed.tabs.some((t) => t.id === targetTabId)).toBe(false);

      // Closing every remaining tab falls back to a localized Journal tab in the active language.
      await h.client.call('settings.set', { patch: { language: 'de' } });
      let state = await h.client.call('tabs.state', {});
      for (const tab of state.tabs) {
        state = await h.client.call('tabs.close', { tabId: tab.id });
      }
      expect(state.tabs).toHaveLength(1);
      expect(state.tabs[0]?.target.destination).toBe('journal');
      expect(state.tabs[0]?.title).toBe('Tagebuch');
    });
  },
);
