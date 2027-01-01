import { describe, expect, it } from 'vitest';
import type { ExtensionAppOverlayDto, ExtensionSummary } from '@/rpc';
import {
  DEFAULT_SLOT_LIMIT,
  evalChainSlot,
  evalChainSlotAsync,
  isProtectedSlot,
  isReservedBlockLang,
  MAX_WRAP_DEPTH,
  resolveChainSlot,
  resolveKeyedSlot,
  resolveKeyedSlotEntries,
  resolveListSlot,
  resolveSingleSlot,
  resolveWrapSlot,
  SLOT_LIMITS,
  type SlotDecoratorEntry,
} from './slotResolver';

function ext(id: string, extra: Partial<ExtensionSummary> = {}): ExtensionSummary {
  return {
    id,
    name: id,
    description: '',
    enabled: true,
    builtIn: false,
    trusted: true,
    commands: [],
    ...extra,
  };
}

function dec(overrides: Partial<SlotDecoratorEntry> = {}): SlotDecoratorEntry {
  return {
    extension: 'wasm:alpha',
    extensionTitle: 'Alpha',
    generation: 1,
    id: 'dec-1',
    slot: 'page.footer',
    cardinality: 'wrap',
    priority: 10,
    order: 100,
    entryKey: '',
    view: 'footer_wrap',
    params: {},
    ...overrides,
  };
}

function emptyOverlay(extra: Partial<ExtensionAppOverlayDto> = {}): ExtensionAppOverlayDto {
  return {
    commands: [],
    contributions: [],
    destinations: [],
    inputRules: [],
    live: [],
    replaced: [],
    revision: 1,
    tagStyles: [],
    themeVars: {},
    viewReplacements: [],
    ...extra,
  };
}

describe('slotResolver — unified 5-cardinality Plugin Kernel slot resolution', () => {
  const baseExtensions: ExtensionSummary[] = [
    ext('wasm:alpha'),
    ext('wasm:beta'),
    ext('wasm:gamma'),
    ext('wasm:disabled', { enabled: false }),
    ext('wasm:untrusted', { trusted: false }),
    ext('nawyki', { builtIn: true }),
    ext('fiszki', { builtIn: true }),
  ];

  const baseOpts = {
    extensions: baseExtensions,
    overlay: emptyOverlay(),
    restrictedMode: false,
  };

  describe('single cardinality', () => {
    it('selects highest priority and tie-breaks deterministically by extension ASC then id ASC', () => {
      const decorators = [
        dec({ cardinality: 'single', slot: 'file.viewer', extension: 'wasm:beta', id: 'b', priority: 20 }),
        dec({ cardinality: 'single', slot: 'file.viewer', extension: 'wasm:alpha', id: 'z', priority: 20 }),
        dec({ cardinality: 'single', slot: 'file.viewer', extension: 'wasm:alpha', id: 'a', priority: 20 }),
        dec({ cardinality: 'single', slot: 'file.viewer', extension: 'wasm:gamma', id: 'g', priority: 10 }),
        dec({ cardinality: 'wrap', slot: 'file.viewer', extension: 'wasm:gamma', id: 'w', priority: 999 }),
      ];

      const winner = resolveSingleSlot(decorators, 'file.viewer', baseOpts);
      expect(winner?.extension).toBe('wasm:alpha');
      expect(winner?.id).toBe('a');
    });

    it('filters disabled and untrusted plugins', () => {
      const decorators = [
        dec({ cardinality: 'single', slot: 'file.viewer', extension: 'wasm:disabled', id: 'd', priority: 100 }),
        dec({ cardinality: 'single', slot: 'file.viewer', extension: 'wasm:untrusted', id: 'u', priority: 90 }),
        dec({ cardinality: 'single', slot: 'file.viewer', extension: 'wasm:beta', id: 'ok', priority: 5 }),
      ];
      expect(resolveSingleSlot(decorators, 'file.viewer', baseOpts)?.id).toBe('ok');
    });
  });

  describe('list cardinality & SLOT_LIMITS', () => {
    it('sorts by order ASC (default 100), priority DESC, extension ASC, id ASC', () => {
      const decorators = [
        dec({ cardinality: 'list', slot: 'page.header', extension: 'wasm:beta', id: 'b', order: 50, priority: 1 }),
        dec({ cardinality: 'list', slot: 'page.header', extension: 'wasm:alpha', id: 'a', order: undefined, priority: 5 }),
        dec({ cardinality: 'list', slot: 'page.header', extension: 'wasm:alpha', id: 'c', order: 50, priority: 20 }),
      ];
      const out = resolveListSlot(decorators, 'page.header', baseOpts);
      expect(out.map((d) => `${d.extension}:${d.id}`)).toEqual([
        'wasm:alpha:c',
        'wasm:beta:b',
        'wasm:alpha:a',
      ]);
    });

    it('enforces per-extension and total caps for all new Stage 3 slots', () => {
      expect(SLOT_LIMITS['page.header']).toEqual({ perExtension: 4, total: 12 });
      expect(SLOT_LIMITS['page.footer']).toEqual({ perExtension: 4, total: 12 });
      expect(SLOT_LIMITS['agents.composer.controls']).toEqual({ perExtension: 2, total: 6 });
      expect(SLOT_LIMITS['agents.composer.below']).toEqual({ perExtension: 2, total: 4 });
      expect(SLOT_LIMITS['agents.toolCard']).toEqual({ perExtension: 4, total: 16 });
      expect(SLOT_LIMITS['note.blockRenderer']).toEqual({ perExtension: 8, total: 32 });
      expect(SLOT_LIMITS['agents.mentionProvider']).toEqual({ perExtension: 4, total: 16 });
      expect(DEFAULT_SLOT_LIMIT).toEqual({ perExtension: 16, total: 64 });

      const manyBelow: SlotDecoratorEntry[] = [
        ...Array.from({ length: 4 }, (_, i) =>
          dec({ cardinality: 'list', slot: 'agents.composer.below', extension: 'wasm:alpha', id: `a${i}`, order: i }),
        ),
        ...Array.from({ length: 4 }, (_, i) =>
          dec({ cardinality: 'list', slot: 'agents.composer.below', extension: 'wasm:beta', id: `b${i}`, order: 10 + i }),
        ),
        ...Array.from({ length: 4 }, (_, i) =>
          dec({ cardinality: 'list', slot: 'agents.composer.below', extension: 'wasm:gamma', id: `g${i}`, order: 20 + i }),
        ),
      ];
      const resolved = resolveListSlot(manyBelow, 'agents.composer.below', baseOpts);
      expect(resolved).toHaveLength(4);
      expect(resolved.filter((d) => d.extension === 'wasm:alpha')).toHaveLength(2);
      expect(resolved.filter((d) => d.extension === 'wasm:beta')).toHaveLength(2);
      expect(resolved.filter((d) => d.extension === 'wasm:gamma')).toHaveLength(0);
    });
  });

  describe('keyed cardinality', () => {
    it('matches exact entryKey case-insensitively (including Polish UTF-8) before falling back to *', () => {
      const decorators = [
        dec({ cardinality: 'keyed', slot: 'note.blockRenderer', extension: 'wasm:alpha', id: 'wild', entryKey: '*', priority: 50 }),
        dec({ cardinality: 'keyed', slot: 'note.blockRenderer', extension: 'wasm:beta', id: 'smoke', entryKey: 'Smoke-Card', priority: 10 }),
        dec({ cardinality: 'keyed', slot: 'note.blockRenderer', extension: 'wasm:gamma', id: 'pl', entryKey: 'Żółw-Karta', priority: 10 }),
      ];

      expect(resolveKeyedSlot(decorators, 'note.blockRenderer', 'smoke-card', baseOpts)?.id).toBe('smoke');
      expect(resolveKeyedSlot(decorators, 'note.blockRenderer', 'żółw-karta', baseOpts)?.id).toBe('pl');
      expect(resolveKeyedSlot(decorators, 'note.blockRenderer', 'unknown-lang', baseOpts)?.id).toBe('wild');
    });

    it('returns null when neither exact nor wildcard matches', () => {
      const decorators = [
        dec({ cardinality: 'keyed', slot: 'agents.toolCard', extension: 'wasm:alpha', id: 'bash', entryKey: 'bash' }),
      ];
      expect(resolveKeyedSlot(decorators, 'agents.toolCard', 'read_file', baseOpts)).toBeNull();
    });

    it('lists all active keyed providers capped by SLOT_LIMITS for agents.mentionProvider', () => {
      const providers = Array.from({ length: 6 }, (_, i) =>
        dec({
          cardinality: 'keyed',
          slot: 'agents.mentionProvider',
          extension: 'wasm:alpha',
          id: `p${i}`,
          entryKey: `k${i}`,
          order: i,
        }),
      );
      expect(resolveKeyedSlotEntries(providers, 'agents.mentionProvider', baseOpts)).toHaveLength(4);
    });
  });

  describe('chain cardinality', () => {
    it('returns ordered candidates and evaluates first non-nullish match synchronously & asynchronously', async () => {
      const decorators = [
        dec({ cardinality: 'chain', slot: 'editor.pasteTransform', extension: 'wasm:alpha', id: 'low', priority: 1 }),
        dec({ cardinality: 'chain', slot: 'editor.pasteTransform', extension: 'wasm:beta', id: 'high', priority: 10 }),
        dec({ cardinality: 'chain', slot: 'editor.pasteTransform', extension: 'wasm:gamma', id: 'mid', priority: 5 }),
      ];
      const chain = resolveChainSlot(decorators, 'editor.pasteTransform', baseOpts);
      expect(chain.map((d) => d.id)).toEqual(['high', 'mid', 'low']);

      const syncHit = evalChainSlot(chain, (d) => (d.id === 'mid' ? 'transformed-ąćęłńóśźż' : null));
      expect(syncHit?.decorator.id).toBe('mid');
      expect(syncHit?.value).toBe('transformed-ąćęłńóśźż');

      const asyncHit = await evalChainSlotAsync(chain, async (d) =>
        d.id === 'low' ? 'async-winner' : undefined,
      );
      expect(asyncHit?.decorator.id).toBe('low');
      expect(asyncHit?.value).toBe('async-winner');
    });
  });

  describe('wrap cardinality, cycle guard, and MAX_WRAP_DEPTH = 4', () => {
    it('orders outer-to-inner, skips duplicate (extension, view) cycles, and truncates at MAX_WRAP_DEPTH = 4', () => {
      expect(MAX_WRAP_DEPTH).toBe(4);
      const decorators = [
        dec({ extension: 'wasm:alpha', id: 'w1', view: 'v1', priority: 60 }),
        dec({ extension: 'wasm:alpha', id: 'w1-dup', view: 'v1', priority: 55 }), // cycle duplicate
        dec({ extension: 'wasm:beta', id: 'w2', view: 'v2', priority: 50 }),
        dec({ extension: 'wasm:gamma', id: 'w3', view: 'v3', priority: 40 }),
        dec({ extension: 'wasm:alpha', id: 'w4', view: 'v4', priority: 30 }),
        dec({ extension: 'wasm:beta', id: 'w5', view: 'v5', priority: 20 }),
        dec({ extension: 'wasm:gamma', id: 'w6', view: 'v6', priority: 10 }),
      ];

      const res = resolveWrapSlot(decorators, 'page.footer', baseOpts);
      expect(res.chain.map((d) => d.id)).toEqual(['w1', 'w2', 'w3', 'w4']);
      expect(res.cyclesSkipped).toBe(1);
      expect(res.truncated).toBe(true);
    });

    it('matches journal and journals aliases symmetrically', () => {
      const decorators = [dec({ slot: 'journals', cardinality: 'wrap', id: 'j-wrap' })];
      const res = resolveWrapSlot(decorators, 'journal', baseOpts);
      expect(res.chain.map((d) => d.id)).toEqual(['j-wrap']);
    });
  });

  describe('security invariants — protected views, reserved langs, and Restricted Mode', () => {
    it('hard-forbids settings and extensions across all 5 cardinalities', () => {
      expect(isProtectedSlot('settings')).toBe(true);
      expect(isProtectedSlot('SETTINGS')).toBe(true);
      expect(isProtectedSlot('extensions')).toBe(true);
      expect(isProtectedSlot('journal')).toBe(false);

      for (const protectedSlot of ['settings', 'extensions']) {
        const all = [
          dec({ slot: protectedSlot, cardinality: 'single', id: 's' }),
          dec({ slot: protectedSlot, cardinality: 'list', id: 'l' }),
          dec({ slot: protectedSlot, cardinality: 'keyed', entryKey: '*', id: 'k' }),
          dec({ slot: protectedSlot, cardinality: 'chain', id: 'c' }),
          dec({ slot: protectedSlot, cardinality: 'wrap', id: 'w' }),
        ];
        expect(resolveSingleSlot(all, protectedSlot, baseOpts)).toBeNull();
        expect(resolveListSlot(all, protectedSlot, baseOpts)).toEqual([]);
        expect(resolveKeyedSlot(all, protectedSlot, 'any', baseOpts)).toBeNull();
        expect(resolveChainSlot(all, protectedSlot, baseOpts)).toEqual([]);
        expect(resolveWrapSlot(all, protectedSlot, baseOpts).chain).toEqual([]);
      }
    });

    it('suppresses all non-built-in and replaced built-in plugins in Restricted Mode across all 5 cardinalities', () => {
      const restrictedOpts = {
        extensions: baseExtensions,
        overlay: emptyOverlay({ live: ['wasm:alpha'], replaced: ['fiszki'] }),
        restrictedMode: true,
      };
      const all = [
        dec({ slot: 'page.footer', cardinality: 'single', extension: 'wasm:alpha', id: 's-ext' }),
        dec({ slot: 'page.footer', cardinality: 'single', extension: 'fiszki', id: 's-replaced' }),
        dec({ slot: 'page.footer', cardinality: 'single', extension: 'nawyki', id: 's-builtin' }),
        dec({ slot: 'page.footer', cardinality: 'list', extension: 'wasm:alpha', id: 'l-ext' }),
        dec({ slot: 'page.footer', cardinality: 'list', extension: 'nawyki', id: 'l-builtin' }),
        dec({ slot: 'note.blockRenderer', cardinality: 'keyed', entryKey: 'custom', extension: 'wasm:alpha', id: 'k-ext' }),
        dec({ slot: 'note.blockRenderer', cardinality: 'keyed', entryKey: 'custom', extension: 'nawyki', id: 'k-builtin' }),
        dec({ slot: 'editor.pasteTransform', cardinality: 'chain', extension: 'wasm:alpha', id: 'c-ext' }),
        dec({ slot: 'editor.pasteTransform', cardinality: 'chain', extension: 'nawyki', id: 'c-builtin' }),
        dec({ slot: 'page.footer', cardinality: 'wrap', extension: 'wasm:alpha', id: 'w-ext' }),
        dec({ slot: 'page.footer', cardinality: 'wrap', extension: 'nawyki', id: 'w-builtin' }),
      ];

      expect(resolveSingleSlot(all, 'page.footer', restrictedOpts)?.id).toBe('s-builtin');
      expect(resolveListSlot(all, 'page.footer', restrictedOpts).map((d) => d.id)).toEqual(['l-builtin']);
      expect(resolveKeyedSlot(all, 'note.blockRenderer', 'custom', restrictedOpts)?.id).toBe('k-builtin');
      expect(resolveChainSlot(all, 'editor.pasteTransform', restrictedOpts).map((d) => d.id)).toEqual(['c-builtin']);
      expect(resolveWrapSlot(all, 'page.footer', restrictedOpts).chain.map((d) => d.id)).toEqual(['w-builtin']);
    });

    it('protects built-in rich block code languages from note.blockRenderer hijacking', () => {
      for (const lang of ['calc', 'dataview', 'query', 'mermaid', 'chart', 'base', 'database', 'view', 'math', 'latex', 'tex']) {
        expect(isReservedBlockLang(lang)).toBe(true);
        expect(isReservedBlockLang(lang.toUpperCase())).toBe(true);
      }
      expect(isReservedBlockLang('smoke-card')).toBe(false);
      expect(isReservedBlockLang('rust')).toBe(false);
    });
  });
});
