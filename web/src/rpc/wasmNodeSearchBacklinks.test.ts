import { afterEach, beforeEach, expect, it } from 'vitest';
import {
  buildMinimalSnapshot,
  createNodeWasmHarness,
  describeWithNodeWasm,
  type NodeWasmHarness,
} from '@/test/wasmNodeTransport';

// 2026-12-22T12:00:00Z in Europe/Warsaw (UTC+1).
const FIXED_UTC_MS = Date.UTC(2026, 11, 22, 12, 0, 0);
const FIXED_TZ = 'Europe/Warsaw';

const INITIAL_SNAPSHOT = buildMinimalSnapshot({
  vaultPath: '/brulion-web',
  files: {
    'Notatki/Źródła.md': [
      '# Źródła',
      '',
      '## Sekcja główna',
      'Kluczowa fraza: Zażółć gęślą jaźń ąćęłńóśźż.',
      '',
    ].join('\n'),
    'Notatki/Projekt Łódź.md': [
      '# Projekt Łódź',
      '',
      '- Odniesienie bezpośrednie: [[Źródła]]',
      '- Cytat z sekcji: [[Źródła#Sekcja główna|materiały źródłowe]]',
      '',
    ].join('\n'),
    'Notatki/Wzmianka.md': [
      '# Wzmianka bez linku',
      '',
      'W tym akapicie pojawiają się Źródła jako zwykły tekst.',
      '',
    ].join('\n'),
    'Archiwum/Inne.md': [
      '# Archiwum',
      '',
      'Starszy wpis oznaczony #archiwum z wyrazem Żółw.',
      '',
    ].join('\n'),
  },
});

describeWithNodeWasm('Node brulion-wasm integration: Search, wikilinks & backlinks', () => {
  let harness: NodeWasmHarness | undefined;

  beforeEach(async () => {
    harness = await createNodeWasmHarness({
      language: 'pl',
      fixedClockUtcMs: FIXED_UTC_MS,
      fixedClockTz: FIXED_TZ,
      snapshot: INITIAL_SNAPSHOT,
    });
  });

  afterEach(() => {
    harness?.dispose();
    harness = undefined;
  });

  const requireHarness = (): NodeWasmHarness => {
    if (!harness) throw new Error('NodeWasmHarness not initialized');
    return harness;
  };

  it('runs full-text, case-sensitive, regex, and operator search with Polish UTF-8 diacritics and saved searches', async () => {
    const h = requireHarness();

    const diacritics = await h.client.call('search.query', { query: 'Zażółć gęślą jaźń' });
    expect(diacritics.results.some((r) => r.pageId === 'Notatki/Źródła.md')).toBe(true);

    // Case-sensitive search distinguishes 'Żółw' vs 'żółw'.
    const csHit = await h.client.call('search.query', { query: 'Żółw', caseSensitive: true });
    expect(csHit.results.some((r) => r.pageId === 'Archiwum/Inne.md')).toBe(true);

    const csMiss = await h.client.call('search.query', { query: 'żółw', caseSensitive: true });
    expect(csMiss.results.some((r) => r.pageId === 'Archiwum/Inne.md')).toBe(false);

    // Tag & path operators filter cleanly.
    const byTag = await h.client.call('search.query', { query: 'tag:#archiwum' });
    expect(byTag.results.map((r) => r.pageId)).toEqual(['Archiwum/Inne.md']);

    const byRegex = await h.client.call('search.query', { query: 'ąćęłń[óśźż]+', regex: true });
    expect(byRegex.results.some((r) => r.pageId === 'Notatki/Źródła.md')).toBe(true);

    // Saved search CRUD round-trip.
    const saved = await h.client.call('search.save', {
      name: 'Polskie źródła',
      query: 'path:Notatki/ Źródła',
    });
    const entry = saved.items.find((item) => item.name === 'Polskie źródła');
    expect(entry).toBeDefined();

    const listed = await h.client.call('search.savedList', {});
    expect(listed.items.some((item) => item.id === entry!.id)).toBe(true);

    await h.client.call('search.delete', { id: entry!.id });
    expect((await h.client.call('search.savedList', {})).items.some((i) => i.id === entry!.id)).toBe(
      false,
    );
  });

  it('resolves wikilinks via page.followLink and preserves backlinks across edits and page.rename', async () => {
    const h = requireHarness();

    // 1. Existing target with heading & alias resolves without creating a duplicate.
    const followedExisting = await h.client.call('page.followLink', {
      fromPageId: 'Notatki/Projekt Łódź.md',
      target: 'Źródła#Sekcja główna|materiały źródłowe',
    });
    expect(followedExisting.created).toBe(false);
    expect(followedExisting.pageId).toBe('Notatki/Źródła.md');

    // 2. Missing target creates a new empty page and reuses it case-insensitively on repeat follow.
    const followedNew = await h.client.call('page.followLink', {
      fromPageId: 'Notatki/Projekt Łódź.md',
      target: 'Nowy cel ąćęłńóśźż',
    });
    expect(followedNew.created).toBe(true);
    expect(h.readVaultText(followedNew.pageId)).not.toBeNull();

    const followedRepeat = await h.client.call('page.followLink', {
      fromPageId: 'Notatki/Projekt Łódź.md',
      target: 'nowy cel ĄĆĘŁŃÓŚŹŻ',
    });
    expect(followedRepeat.created).toBe(false);
    expect(followedRepeat.pageId).toBe(followedNew.pageId);

    // 3. Initial backlinks separate linked (Projekt Łódź) and unlinked (Wzmianka) mentions.
    const beforeRename = await h.client.call('page.backlinks', { pageId: 'Notatki/Źródła.md' });
    expect(beforeRename.linked.some((b) => b.pageId === 'Notatki/Projekt Łódź.md')).toBe(true);
    expect(beforeRename.unlinked.some((b) => b.pageId === 'Notatki/Wzmianka.md')).toBe(true);

    // 4. Adding a new wikilink via page.write updates backlinks immediately.
    await h.client.call('page.write', {
      pageId: 'Archiwum/Inne.md',
      content: '# Archiwum\n\nDodano link do [[Źródła]] #archiwum.\n',
    });
    const afterEdit = await h.client.call('page.backlinks', { pageId: 'Notatki/Źródła.md' });
    expect(afterEdit.linked.some((b) => b.pageId === 'Archiwum/Inne.md')).toBe(true);

    // 5. Renaming `Notatki/Źródła.md` updates wikilinks in referencing notes and keeps backlinks intact.
    const renamed = await h.client.call('page.rename', {
      pageId: 'Notatki/Źródła.md',
      title: 'Źródła główne',
    });
    expect(renamed.title).toBe('Źródła główne');
    expect(renamed.id).toBe('Notatki/Źródła główne.md');
    expect(h.readVaultText('Notatki/Źródła.md')).toBeNull();

    const updatedRef = h.readVaultText('Notatki/Projekt Łódź.md') ?? '';
    expect(updatedRef).toContain('[[Źródła główne');

    const afterRename = await h.client.call('page.backlinks', { pageId: renamed.id });
    expect(afterRename.linked.some((b) => b.pageId === 'Notatki/Projekt Łódź.md')).toBe(true);
    expect(afterRename.linked.some((b) => b.pageId === 'Archiwum/Inne.md')).toBe(true);
  });
});
