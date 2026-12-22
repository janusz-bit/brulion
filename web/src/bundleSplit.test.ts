import { existsSync, readFileSync } from 'node:fs';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

/**
 * What the entry chunk is made of: every module `main.tsx` reaches through static imports (a
 * type-only import is erased; `import()` starts a chunk of its own). Modules a Tauri start does not
 * need must stay out of it (docs/PERFORMANCE.md "Cold start"); `scripts/bundle-check.mjs` checks
 * the built bundle itself.
 */

const SRC = dirname(fileURLToPath(import.meta.url));
const STATIC_IMPORT =
  /(?:^|\n)[ \t]*(?:import|export)[ \t]+(type[ \t]+)?(?:[^'";]*?[\s}]from[ \t]*)?['"]([^'"\n]+)['"]/g;
const DYNAMIC_IMPORT = /\bimport\(\s*['"]([^'"\n]+)['"]\s*\)/g;

function resolveModule(from: string, specifier: string): string | null {
  let base: string;
  if (specifier.startsWith('@/')) {
    base = resolve(SRC, specifier.slice(2));
  } else if (specifier.startsWith('.')) {
    base = resolve(dirname(from), specifier);
  } else {
    return null; // a package
  }
  for (const candidate of [base, `${base}.ts`, `${base}.tsx`, `${base}/index.ts`, `${base}/index.tsx`]) {
    if (existsSync(candidate) && !candidate.endsWith('/') && /\.(tsx?|css|json)$/.test(candidate)) {
      return candidate;
    }
  }
  return null;
}

interface Graph {
  /** Modules reached through static imports, relative to `src/`. */
  statics: Set<string>;
  /** Modules named by an `import()` of a statically reached module, relative to `src/`. */
  dynamics: Set<string>;
}

function entryGraph(entry: string): Graph {
  const statics = new Set<string>();
  const dynamics = new Set<string>();
  const queue = [resolve(SRC, entry)];
  while (queue.length > 0) {
    const file = queue.pop()!;
    const key = relative(SRC, file);
    if (statics.has(key)) continue;
    statics.add(key);
    if (!/\.tsx?$/.test(file)) continue;
    const text = readFileSync(file, 'utf8');
    for (const match of text.matchAll(STATIC_IMPORT)) {
      if (match[1]) continue; // `import type` / `export type`
      const target = resolveModule(file, match[2]!);
      if (target) queue.push(target);
    }
    for (const match of text.matchAll(DYNAMIC_IMPORT)) {
      const target = resolveModule(file, match[1]!);
      if (target) dynamics.add(relative(SRC, target));
    }
  }
  return { statics, dynamics };
}

describe('the entry chunk', () => {
  const graph = entryGraph('main.tsx');

  it('is found the way the bundler finds it', () => {
    expect(graph.statics).toContain('rpc/nativeBridge.ts');
    expect(graph.statics).toContain('shell/AppShell.tsx');
    expect(graph.statics).toContain('shell/useNativeAppEvents.ts');
    expect(graph.statics).not.toContain('views/SettingsView.tsx');
    expect(graph.dynamics).toContain('views/SettingsView.tsx');
  });

  it('holds the command palette, whose field takes what is typed right after its shortcut', () => {
    expect(graph.statics).toContain('shell/CommandPalette.tsx');
  });

  it('leaves out the browser-only parity layer, loaded on the WASM path', () => {
    expect(graph.statics).not.toContain('rpc/browserParity.ts');
    expect(graph.dynamics).toContain('rpc/browserParity.ts');
  });

  it("leaves out the browser build's tab coordination and its paused-saving dialog", () => {
    expect(graph.statics).not.toContain('rpc/wasmTabs.ts');
    expect(graph.dynamics).toContain('rpc/wasmTabs.ts');
    expect(graph.statics).not.toContain('shell/WasmPersistenceDialog.tsx');
    expect(graph.statics).not.toContain('styles/wasm-persistence.css');
    expect(graph.dynamics).toContain('shell/WasmPersistenceDialog.tsx');
    // The gate that decides whether to load the dialog is in the entry chunk.
    expect(graph.statics).toContain('shell/WasmPersistenceGate.tsx');
  });

  it('leaves out the component gallery, a developer page loaded when it opens', () => {
    expect(graph.statics).not.toContain('components/gallery/ComponentGallery.tsx');
    expect(graph.statics).not.toContain('styles/views/ComponentGallery.css');
    expect(graph.dynamics).toContain('components/gallery/ComponentGallery.tsx');
  });

  it("leaves out the remote control's DOM bridge, loaded with its first request", () => {
    expect(graph.statics).not.toContain('shell/ipcDomBridge.ts');
    expect(graph.statics).not.toContain('shell/ipcDomInput.ts');
    expect(graph.dynamics).toContain('shell/ipcDomBridge.ts');
    expect(graph.statics).toContain('shell/ipcToastLog.ts');
    expect(graph.statics).toContain('shell/jsErrorLog.ts');
  });
});
