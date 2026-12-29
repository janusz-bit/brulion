import type { SpellMarkDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';

/** Shared empty frozen array so zero-mark blocks keep a stable `spellMarks` prop reference. */
export const EMPTY_SPELL_MARKS: SpellMarkDto[] = Object.freeze([]) as unknown as SpellMarkDto[];

/** Upper bound on cached block texts so memory stays strictly bounded across large vaults. */
export const MAX_SPELL_CACHE_ENTRIES = 2048;

export interface SpellCacheScope {
  vaultPath: string;
  spellLanguages: readonly string[];
  spellRevision: number;
  spellDictionary: readonly string[];
}

function sameStringList(a: readonly string[], b: readonly string[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function buildScopeKey(scope: SpellCacheScope): string {
  return [
    scope.vaultPath,
    String(scope.spellRevision),
    scope.spellLanguages.join(','),
    `${scope.spellDictionary.length}:${scope.spellDictionary.join('\u001f')}`,
  ].join('\0');
}

const spellCache = new Map<string, SpellMarkDto[]>();
let activeScopeKey: string | null = null;

/** Drops all cached spell-check results immediately (App Lock, note lock, vault/dict change). */
export function clearSpellCheckCache(): void {
  spellCache.clear();
  activeScopeKey = null;
}

export function getSpellCheckCacheSize(): number {
  return spellCache.size;
}

function ensureScope(scope: SpellCacheScope): string {
  const key = buildScopeKey(scope);
  if (activeScopeKey !== key) {
    spellCache.clear();
    activeScopeKey = key;
  }
  return key;
}

/**
 * Returns cached spell marks for `text` under `scope`, refreshing LRU recency on hit.
 * Never returns cached entries while App Lock is active.
 */
export function getCachedSpellMarks(
  scope: SpellCacheScope,
  text: string,
): SpellMarkDto[] | undefined {
  if (useAppStore.getState().lockStatus.locked) {
    clearSpellCheckCache();
    return undefined;
  }
  ensureScope(scope);
  const hit = spellCache.get(text);
  if (hit === undefined) return undefined;
  // Refresh LRU order (oldest at head, most recent at tail).
  spellCache.delete(text);
  spellCache.set(text, hit);
  return hit;
}

/**
 * Stores spell marks for `text` under `scope` in the bounded LRU cache and returns the canonical
 * array reference to reuse across renders. Refuses to cache while App Lock is active.
 */
export function setCachedSpellMarks(
  scope: SpellCacheScope,
  text: string,
  marks: SpellMarkDto[],
): SpellMarkDto[] {
  const normalized = marks.length === 0 ? EMPTY_SPELL_MARKS : marks;
  if (useAppStore.getState().lockStatus.locked) {
    clearSpellCheckCache();
    return normalized;
  }
  ensureScope(scope);
  if (spellCache.has(text)) {
    spellCache.delete(text);
  }
  spellCache.set(text, normalized);
  while (spellCache.size > MAX_SPELL_CACHE_ENTRIES) {
    const oldest = spellCache.keys().next().value;
    if (oldest === undefined) break;
    spellCache.delete(oldest);
  }
  return normalized;
}

// Keep cache strictly synchronized with security and dictionary boundaries even when no
// `BlockOutliner` is mounted (e.g. App Lock triggered from another view or test teardown).
useAppStore.subscribe((state, prev) => {
  if (
    state.lockStatus.locked ||
    state.encryptionLockRevision !== prev.encryptionLockRevision ||
    state.vaultPath !== prev.vaultPath ||
    (!state.spellEnabled && prev.spellEnabled) ||
    state.spellRevision !== prev.spellRevision ||
    state.checkSpelling !== prev.checkSpelling ||
    state.checkSpellingBatch !== prev.checkSpellingBatch ||
    !sameStringList(state.spellLanguages, prev.spellLanguages) ||
    !sameStringList(state.spellDictionary, prev.spellDictionary)
  ) {
    clearSpellCheckCache();
  }
});
