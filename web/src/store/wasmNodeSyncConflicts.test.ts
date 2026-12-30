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

const CONFLICT_LOCAL = 'Notatki/Plan.sync-conflict-20261222-101500-ABCDEFG.md';
const CONFLICT_REMOTE = 'Notatki/Zakupy.sync-conflict-20261222-102000-HIJKLMN.md';
const CONFLICT_BOTH = 'Notatki/Budżet.sync-conflict-20261222-102500-OPQRSTU.md';
const CONFLICT_MERGED = 'Notatki/Podsumowanie.sync-conflict-20261222-103000-VWXYZ12.md';

const INITIAL_SNAPSHOT = buildMinimalSnapshot({
  vaultPath: '/brulion-web',
  files: {
    'Notatki/Plan.md': '# Plan\n- Wersja lokalna z komputera: żółć.\n',
    [CONFLICT_LOCAL]: '# Plan\n- Wersja zdalna z telefonu: łąka.\n',

    'Notatki/Zakupy.md': '# Zakupy\n- Jabłka lokalne.\n',
    [CONFLICT_REMOTE]: '# Zakupy\n- Śliwki zdalne ąćęłńóśźż.\n',

    'Notatki/Budżet.md': '# Budżet\n- Farba biała: 185 PLN (lokalna).\n',
    [CONFLICT_BOTH]: '# Budżet\n- Panele dębowe: 3840 PLN (zdalna).\n',

    'Notatki/Podsumowanie.md': '# Podsumowanie\n- Linia A lokalna.\n',
    [CONFLICT_MERGED]: '# Podsumowanie\n- Linia B zdalna.\n',
  },
});

const PRISTINE = useAppStore.getState();

describeWithNodeWasm('Node brulion-wasm integration: appStore & Sync Conflicts resolution', () => {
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

  it('detects all conflict copies and resolves local, remote, both, and merged without losing edits', async () => {
    const h = requireHarness();
    const store = useAppStore.getState;

    await store().loadConflicts();
    expect(store().conflicts).toHaveLength(4);
    expect((await h.client.call('sync.status', {})).conflictCount).toBe(4);

    const findConflict = (originalPath: string) => {
      const hit = store().conflicts.find((c) => c.path === originalPath);
      expect(hit, `expected conflict for ${originalPath}`).toBeDefined();
      return hit!;
    };

    // 1. Keep local: preserves local Polish text and removes conflict copy.
    const localEntry = findConflict('Notatki/Plan.md');
    expect(localEntry.localContent).toContain('Wersja lokalna z komputera: żółć');
    expect(localEntry.remoteContent).toContain('Wersja zdalna z telefonu: łąka');
    const resLocal = await h.client.call('conflicts.resolve', {
      conflictId: localEntry.id,
      choice: 'local',
    });
    expect(resLocal).toEqual({ resolved: true, remaining: 3 });
    expect(h.readVaultText('Notatki/Plan.md')).toContain('Wersja lokalna z komputera: żółć');
    expect(h.readVaultText(CONFLICT_LOCAL)).toBeNull();

    // 2. Keep remote: replaces target note with remote Polish diacritics and removes conflict copy.
    const remoteEntry = findConflict('Notatki/Zakupy.md');
    const resRemote = await h.client.call('conflicts.resolve', {
      conflictId: remoteEntry.id,
      choice: 'remote',
    });
    expect(resRemote).toEqual({ resolved: true, remaining: 2 });
    expect(h.readVaultText('Notatki/Zakupy.md')).toContain('Śliwki zdalne ąćęłńóśźż');
    expect(h.readVaultText(CONFLICT_REMOTE)).toBeNull();

    // 3. Keep both: preserves BOTH local and remote edits without silent data loss.
    const bothEntry = findConflict('Notatki/Budżet.md');
    const resBoth = await h.client.call('conflicts.resolve', {
      conflictId: bothEntry.id,
      choice: 'both',
    });
    expect(resBoth).toEqual({ resolved: true, remaining: 1 });
    const budgetText = h.readVaultText('Notatki/Budżet.md') ?? '';
    expect(budgetText).toContain('Farba biała: 185 PLN (lokalna)');
    expect(budgetText).toContain('Panele dębowe: 3840 PLN (zdalna)');
    expect(h.readVaultText(CONFLICT_BOTH)).toBeNull();

    // 4. Custom 3-way merge (`merged`) via appStore clears remaining conflicts and sync status.
    const mergedEntry = findConflict('Notatki/Podsumowanie.md');
    const mergedText = '# Podsumowanie\n- Linia A lokalna.\n- Linia B zdalna.\n- Scalono: ąćęłńóśźż.\n';
    await store().resolveConflict(mergedEntry.id, 'merged', mergedText);

    expect(h.readVaultText('Notatki/Podsumowanie.md')).toBe(mergedText);
    expect(h.readVaultText(CONFLICT_MERGED)).toBeNull();
    expect((await h.client.call('conflicts.list', {})).conflicts).toEqual([]);
    expect((await h.client.call('sync.status', {})).conflictCount).toBe(0);
    expect(store().conflicts).toEqual([]);
  });
});
