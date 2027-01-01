import type {
  ExtensionAppOverlayDto,
  ExtensionDecoratorDto,
  ExtensionSummary,
  SlotCardinality,
} from '@/rpc';
import { canonicalExtensionId } from './destinations';

export type { ExtensionDecoratorDto, SlotCardinality };

/** Hard ceiling for nested `wrap` decorators around a built-in UI surface. */
export const MAX_WRAP_DEPTH = 4;

/**
 * Built-in destinations that plugins are NEVER allowed to decorate, wrap, or replace
 * so a faulty or malicious plugin can never lock the user out of Settings or Extensions.
 */
export const PROTECTED_SLOTS = new Set<string>(['settings', 'extensions']);

/**
 * Fenced code languages reserved for built-in rich blocks; `note.blockRenderer`
 * plugins must never hijack them.
 */
export const BUILTIN_RESERVED_BLOCK_LANGS = new Set<string>([
  'calc',
  'dataview',
  'query',
  'mermaid',
  'chart',
  'base',
  'database',
  'view',
  'math',
  'latex',
  'tex',
]);

/**
 * Per-extension and total item caps for UI slots (`docs/EXTENSIONS.md` + `docs/PLUGIN-KERNEL.md`).
 * Slots not listed here fall back to `DEFAULT_SLOT_LIMIT` (16 per extension / 64 total).
 */
export const SLOT_LIMITS: Record<string, { perExtension: number; total: number }> = {
  bottomNav: { perExtension: 2, total: 2 },
  keyboardToolbar: { perExtension: 4, total: 8 },
  mobileBar: { perExtension: 4, total: 8 },
  share: { perExtension: 4, total: 8 },
  'page.header': { perExtension: 4, total: 12 },
  'page.footer': { perExtension: 4, total: 12 },
  'agents.composer.controls': { perExtension: 2, total: 6 },
  'agents.composer.below': { perExtension: 2, total: 4 },
  'agents.toolCard': { perExtension: 4, total: 16 },
  'note.blockRenderer': { perExtension: 8, total: 32 },
  'agents.mentionProvider': { perExtension: 4, total: 16 },
};

export const DEFAULT_SLOT_LIMIT = { perExtension: 16, total: 64 };

/** Alias for `ExtensionDecoratorDto` used across the frontend slot host. */
export type SlotDecoratorEntry = ExtensionDecoratorDto;

export interface SlotResolveOptions {
  extensions: readonly ExtensionSummary[];
  overlay?: ExtensionAppOverlayDto | null;
  restrictedMode: boolean;
  excludeExtensions?: readonly string[];
}

export interface WrapSlotResolution {
  /** Decorators ordered outer-to-inner, deduplicated and capped at `MAX_WRAP_DEPTH`. */
  chain: SlotDecoratorEntry[];
  /** True when one or more valid decorators were dropped due to `MAX_WRAP_DEPTH`. */
  truncated: boolean;
  /** Number of duplicate `(extension, view)` entries skipped by the cycle guard. */
  cyclesSkipped: number;
}

/** True when `slot` names a protected built-in screen (`settings` or `extensions`). */
export function isProtectedSlot(slot: string): boolean {
  return PROTECTED_SLOTS.has(slot.trim().toLowerCase());
}

/** True when a fenced code language is reserved for a built-in rich block renderer. */
export function isReservedBlockLang(lang: string): boolean {
  return BUILTIN_RESERVED_BLOCK_LANGS.has(lang.trim().toLowerCase());
}

/** Match two slot names, honoring legacy aliases (`mobileBar` ↔ `keyboardToolbar`, `journals` ↔ `journal`). */
export function matchesSlotName(candidateSlot: string, targetSlot: string): boolean {
  const a = candidateSlot.trim();
  const b = targetSlot.trim();
  if (a === b) return true;
  if (
    (a === 'mobileBar' && b === 'keyboardToolbar') ||
    (a === 'keyboardToolbar' && b === 'mobileBar')
  ) {
    return true;
  }
  if ((a === 'journals' && b === 'journal') || (a === 'journal' && b === 'journals')) {
    return true;
  }
  return false;
}

function compareLex(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function compareByPriority(a: SlotDecoratorEntry, b: SlotDecoratorEntry): number {
  return (
    (b.priority ?? 0) - (a.priority ?? 0) ||
    compareLex(a.extension, b.extension) ||
    compareLex(a.id, b.id)
  );
}

function compareByOrder(a: SlotDecoratorEntry, b: SlotDecoratorEntry): number {
  return (
    (a.order ?? 100) - (b.order ?? 100) ||
    (b.priority ?? 0) - (a.priority ?? 0) ||
    compareLex(a.extension, b.extension) ||
    compareLex(a.id, b.id)
  );
}

/** Read `decorators` from `ExtensionAppOverlayDto`. */
export function getOverlayDecorators(
  overlay: ExtensionAppOverlayDto | null | undefined,
): readonly SlotDecoratorEntry[] {
  return overlay?.decorators ?? [];
}

/**
 * Determine whether `extensionId` is allowed to contribute to a UI slot under the current
 * extension enablement, approval, live-load, and Restricted Mode state.
 */
export function isExtensionAllowedForSlot(
  extensionId: string,
  options: SlotResolveOptions,
): boolean {
  const cid = canonicalExtensionId(extensionId);
  if (options.excludeExtensions?.some((ex) => canonicalExtensionId(ex) === cid)) {
    return false;
  }
  const found = options.extensions.find((ext) => canonicalExtensionId(ext.id) === cid);
  const isLive = Boolean(
    options.overlay?.live?.some((id) => id === extensionId || canonicalExtensionId(id) === cid),
  );
  const isReplacedBuiltin = Boolean(
    options.overlay?.replaced?.some((id) => id === extensionId || canonicalExtensionId(id) === cid),
  );

  if (options.restrictedMode) {
    return Boolean(found?.builtIn && found.enabled && !isReplacedBuiltin);
  }
  if (isLive) {
    return found ? found.enabled : true;
  }
  if (found) {
    return found.enabled && found.trusted !== false;
  }
  return true;
}

function filterEligible(
  decorators: readonly SlotDecoratorEntry[],
  slot: string,
  cardinality: SlotCardinality,
  options: SlotResolveOptions,
): SlotDecoratorEntry[] {
  if (isProtectedSlot(slot)) return [];
  return decorators.filter((dec) => {
    if (dec.cardinality !== cardinality) return false;
    if (isProtectedSlot(dec.slot)) return false;
    if (!matchesSlotName(dec.slot, slot)) return false;
    return isExtensionAllowedForSlot(dec.extension, options);
  });
}

/** `single` cardinality: highest `priority` wins, tie-break `extension` ASC then `id` ASC. */
export function resolveSingleSlot(
  decorators: readonly SlotDecoratorEntry[],
  slot: string,
  options: SlotResolveOptions,
): SlotDecoratorEntry | null {
  const eligible = filterEligible(decorators, slot, 'single', options).sort(compareByPriority);
  return eligible[0] ?? null;
}

/**
 * `list` cardinality: sorted by `order` ASC (default 100), `priority` DESC, `extension` ASC, `id` ASC,
 * capped by `SLOT_LIMITS[slot] ?? DEFAULT_SLOT_LIMIT`.
 */
export function resolveListSlot(
  decorators: readonly SlotDecoratorEntry[],
  slot: string,
  options: SlotResolveOptions,
): SlotDecoratorEntry[] {
  const eligible = filterEligible(decorators, slot, 'list', options).sort(compareByOrder);
  const limit = SLOT_LIMITS[slot] ?? DEFAULT_SLOT_LIMIT;
  const perExtension = new Map<string, number>();
  const out: SlotDecoratorEntry[] = [];
  for (const item of eligible) {
    if (out.length >= limit.total) break;
    const cid = canonicalExtensionId(item.extension);
    const count = perExtension.get(cid) ?? 0;
    if (count >= limit.perExtension) continue;
    perExtension.set(cid, count + 1);
    out.push(item);
  }
  return out;
}

/**
 * `keyed` cardinality: exact case-insensitive `entryKey` match wins over `"*"` wildcard fallback;
 * tie-break `priority` DESC, `extension` ASC, `id` ASC.
 */
export function resolveKeyedSlot(
  decorators: readonly SlotDecoratorEntry[],
  slot: string,
  entryKey: string,
  options: SlotResolveOptions,
): SlotDecoratorEntry | null {
  const eligible = filterEligible(decorators, slot, 'keyed', options);
  if (eligible.length === 0) return null;

  const needle = entryKey.trim().toLowerCase();
  if (needle.length > 0) {
    const exact = eligible
      .filter((dec) => (dec.entryKey ?? '').trim().toLowerCase() === needle)
      .sort(compareByPriority);
    if (exact.length > 0) return exact[0]!;
  }

  const wildcards = eligible
    .filter((dec) => (dec.entryKey ?? '').trim() === '*')
    .sort(compareByPriority);
  return wildcards[0] ?? null;
}

/**
 * Return all active `keyed` decorators registered for `slot` (e.g. `agents.mentionProvider`),
 * ordered deterministically and capped by `SLOT_LIMITS`.
 */
export function resolveKeyedSlotEntries(
  decorators: readonly SlotDecoratorEntry[],
  slot: string,
  options: SlotResolveOptions,
): SlotDecoratorEntry[] {
  const eligible = filterEligible(decorators, slot, 'keyed', options).sort(compareByOrder);
  const limit = SLOT_LIMITS[slot] ?? DEFAULT_SLOT_LIMIT;
  const perExtension = new Map<string, number>();
  const out: SlotDecoratorEntry[] = [];
  for (const item of eligible) {
    if (out.length >= limit.total) break;
    const cid = canonicalExtensionId(item.extension);
    const count = perExtension.get(cid) ?? 0;
    if (count >= limit.perExtension) continue;
    perExtension.set(cid, count + 1);
    out.push(item);
  }
  return out;
}

/** `chain` cardinality: ordered candidate list (`priority` DESC, `extension` ASC, `id` ASC). */
export function resolveChainSlot(
  decorators: readonly SlotDecoratorEntry[],
  slot: string,
  options: SlotResolveOptions,
): SlotDecoratorEntry[] {
  return filterEligible(decorators, slot, 'chain', options).sort(compareByPriority);
}

/** Evaluate a resolved `chain` synchronously, returning the first non-nullish result. */
export function evalChainSlot<T>(
  candidates: readonly SlotDecoratorEntry[],
  evaluate: (decorator: SlotDecoratorEntry) => T | null | undefined,
): { decorator: SlotDecoratorEntry; value: T } | null {
  for (const decorator of candidates) {
    const value = evaluate(decorator);
    if (value !== null && value !== undefined) {
      return { decorator, value };
    }
  }
  return null;
}

/** Evaluate a resolved `chain` asynchronously, returning the first non-nullish result. */
export async function evalChainSlotAsync<T>(
  candidates: readonly SlotDecoratorEntry[],
  evaluate: (decorator: SlotDecoratorEntry) => Promise<T | null | undefined>,
): Promise<{ decorator: SlotDecoratorEntry; value: T } | null> {
  for (const decorator of candidates) {
    const value = await evaluate(decorator);
    if (value !== null && value !== undefined) {
      return { decorator, value };
    }
  }
  return null;
}

/**
 * `wrap` cardinality: outer-to-inner chain (`priority` DESC, `extension` ASC, `id` ASC),
 * with `(extension, view)` cycle guard and hard truncation at `MAX_WRAP_DEPTH = 4`.
 */
export function resolveWrapSlot(
  decorators: readonly SlotDecoratorEntry[],
  slot: string,
  options: SlotResolveOptions,
): WrapSlotResolution {
  const eligible = filterEligible(decorators, slot, 'wrap', options).sort(compareByPriority);
  const visited = new Set<string>();
  const chain: SlotDecoratorEntry[] = [];
  let truncated = false;
  let cyclesSkipped = 0;

  for (const dec of eligible) {
    const cycleKey = `${canonicalExtensionId(dec.extension)}\0${dec.view.trim()}`;
    if (visited.has(cycleKey)) {
      cyclesSkipped += 1;
      continue;
    }
    if (chain.length >= MAX_WRAP_DEPTH) {
      truncated = true;
      break;
    }
    visited.add(cycleKey);
    chain.push(dec);
  }

  return { chain, truncated, cyclesSkipped };
}
