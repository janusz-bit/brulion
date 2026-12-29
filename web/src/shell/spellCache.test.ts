import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { useAppStore } from '@/store/appStore';
import {
  clearSpellCheckCache,
  EMPTY_SPELL_MARKS,
  getCachedSpellMarks,
  getSpellCheckCacheSize,
  MAX_SPELL_CACHE_ENTRIES,
  setCachedSpellMarks,
  type SpellCacheScope,
} from './spellCache';

const BASE_SCOPE: SpellCacheScope = {
  vaultPath: '/vault/one',
  spellLanguages: ['pl', 'en'],
  spellRevision: 1,
  spellDictionary: [],
};

describe('spellCache bounded LRU & security invalidation', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    clearSpellCheckCache();
    useAppStore.setState({
      vaultPath: '/vault/one',
      spellEnabled: true,
      spellLanguages: ['pl', 'en'],
      spellRevision: 1,
      spellDictionary: [],
      lockStatus: { ...initialState.lockStatus, locked: false },
      encryptionLockRevision: 0,
    });
  });

  afterEach(() => {
    clearSpellCheckCache();
    useAppStore.setState(initialState, true);
  });

  it('returns canonical EMPTY_SPELL_MARKS for clean blocks and preserves LRU ordering under bound', () => {
    const stored = setCachedSpellMarks(BASE_SCOPE, 'Żółw idzie przez łąkę', []);
    expect(stored).toBe(EMPTY_SPELL_MARKS);
    expect(getCachedSpellMarks(BASE_SCOPE, 'Żółw idzie przez łąkę')).toBe(EMPTY_SPELL_MARKS);

    // Fill to MAX_SPELL_CACHE_ENTRIES + 5 and refresh the first entry before overflow.
    setCachedSpellMarks(BASE_SCOPE, 'entry-keep', [{ from: 0, to: 5, word: 'entry' }]);
    setCachedSpellMarks(BASE_SCOPE, 'entry-evict', [{ from: 0, to: 5, word: 'entry' }]);
    // Touch entry-keep so it becomes more recent than entry-evict.
    expect(getCachedSpellMarks(BASE_SCOPE, 'entry-keep')).toBeDefined();

    for (let i = 0; i < MAX_SPELL_CACHE_ENTRIES - 1; i += 1) {
      setCachedSpellMarks(BASE_SCOPE, `filler-${i}`, []);
    }

    expect(getSpellCheckCacheSize()).toBeLessThanOrEqual(MAX_SPELL_CACHE_ENTRIES);
    expect(getCachedSpellMarks(BASE_SCOPE, 'entry-evict')).toBeUndefined();
    expect(getCachedSpellMarks(BASE_SCOPE, 'entry-keep')).toBeDefined();
  });

  it('immediately clears cache on App Lock, encrypted note lock, and refuses to cache while locked', () => {
    setCachedSpellMarks(BASE_SCOPE, 'Tajne hasło żółwia', [{ from: 0, to: 5, word: 'Tajne' }]);
    expect(getSpellCheckCacheSize()).toBe(1);

    // Encrypted note lock (even with no BlockOutliner mounted) wipes the cache.
    useAppStore.setState({ encryptionLockRevision: 1 });
    expect(getSpellCheckCacheSize()).toBe(0);
    expect(getCachedSpellMarks(BASE_SCOPE, 'Tajne hasło żółwia')).toBeUndefined();

    // App Lock wipes cache and blocks writes until unlocked.
    setCachedSpellMarks(BASE_SCOPE, 'Drugi sekret ąęółńśźż', []);
    expect(getSpellCheckCacheSize()).toBe(1);

    useAppStore.setState({ lockStatus: { ...useAppStore.getState().lockStatus, locked: true } });
    expect(getSpellCheckCacheSize()).toBe(0);

    setCachedSpellMarks(BASE_SCOPE, 'Nie wolno zapisać', []);
    expect(getSpellCheckCacheSize()).toBe(0);
    expect(getCachedSpellMarks(BASE_SCOPE, 'Nie wolno zapisać')).toBeUndefined();
  });

  it('invalidates cache on vault, language, or dictionary change', () => {
    setCachedSpellMarks(BASE_SCOPE, 'Słowo z blędem', [{ from: 8, to: 14, word: 'blędem' }]);
    expect(getSpellCheckCacheSize()).toBe(1);

    useAppStore.setState({ vaultPath: '/vault/two' });
    expect(getSpellCheckCacheSize()).toBe(0);

    const scopeTwo = { ...BASE_SCOPE, vaultPath: '/vault/two' };
    setCachedSpellMarks(scopeTwo, 'Słowo', []);
    useAppStore.setState({ spellLanguages: ['de'] });
    expect(getSpellCheckCacheSize()).toBe(0);

    const scopeDe = { ...scopeTwo, spellLanguages: ['de'] };
    setCachedSpellMarks(scopeDe, 'Wort', []);
    useAppStore.setState({ spellDictionary: ['Wort'] });
    expect(getSpellCheckCacheSize()).toBe(0);
  });
});
