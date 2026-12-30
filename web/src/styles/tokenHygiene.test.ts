import { readdirSync, readFileSync } from 'node:fs';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { NOCNY2_CSS_VARS, PAPIER2_CSS_VARS } from '@/rpc';

const STYLES_DIR = dirname(fileURLToPath(import.meta.url));
const SRC_ROOT = resolve(STYLES_DIR, '..');
const TOKENS_CSS_PATH = resolve(STYLES_DIR, 'tokens.css');
const APP_CSS_PATH = resolve(STYLES_DIR, 'app.css');

const isMockFixture = (rel: string): boolean =>
  rel === 'rpc/transports/mock.ts' || rel.startsWith('rpc/transports/mock/');

const HEX_COLOR_ALLOWLIST = new Set([
  'styles/tokens.css',
  'styles/theme.ts',
]);

function walkSourceFiles(dir: string): string[] {
  const results: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const fullPath = resolve(dir, entry.name);
    if (entry.isDirectory()) {
      if (dir === SRC_ROOT && entry.name === 'wasm') continue;
      results.push(...walkSourceFiles(fullPath));
    } else if (/\.(tsx?|css)$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name)) {
      results.push(fullPath);
    }
  }
  return results.sort();
}

function toPosixRelative(filePath: string): string {
  return relative(SRC_ROOT, filePath).replaceAll('\\', '/');
}

describe('CSS design token hygiene (Nocny 2 & Papier 2)', () => {
  it('forbids raw hex color literals in component TSX/TS/CSS files outside theme.ts, tokens.css, and mock.ts fixtures', () => {
    const hexPattern = /#[0-9a-fA-F]{3,8}\b/g;
    const violations: string[] = [];

    for (const filePath of walkSourceFiles(SRC_ROOT)) {
      const rel = toPosixRelative(filePath);
      if (HEX_COLOR_ALLOWLIST.has(rel) || isMockFixture(rel)) continue;

      const lines = readFileSync(filePath, 'utf8').split('\n');
      lines.forEach((line, idx) => {
        const matches = line.match(hexPattern);
        if (matches) {
          violations.push(`${rel}:${idx + 1} (${matches.join(', ')})`);
        }
      });
    }

    expect(violations).toEqual([]);
  });

  it('forbids raw rgb()/rgba()/hsl() color literals in app.css and component TSX files', () => {
    const rawColorFnPattern = /\b(?:rgba?|hsla?)\s*\(/g;
    const violations: string[] = [];

    for (const filePath of walkSourceFiles(SRC_ROOT)) {
      const rel = toPosixRelative(filePath);
      if (rel === 'styles/tokens.css' || isMockFixture(rel)) continue;

      const lines = readFileSync(filePath, 'utf8').split('\n');
      lines.forEach((line, idx) => {
        const matches = line.match(rawColorFnPattern);
        if (matches) {
          violations.push(`${rel}:${idx + 1} (${line.trim()})`);
        }
      });
    }

    expect(violations).toEqual([]);
  });

  it('resolves every var(--brulion-*) reference in app.css and components to a token defined in tokens.css', () => {
    const tokensCss = readFileSync(TOKENS_CSS_PATH, 'utf8');
    const definedTokens = new Set(
      [...tokensCss.matchAll(/(--brulion-[a-z0-9-]+)\s*:/g)].map((m) => m[1]!),
    );
    expect(definedTokens.size).toBeGreaterThanOrEqual(120);

    const missing: string[] = [];
    for (const filePath of walkSourceFiles(SRC_ROOT)) {
      const rel = toPosixRelative(filePath);
      const source = readFileSync(filePath, 'utf8');
      for (const match of source.matchAll(/var\((--brulion-[a-z0-9-]+)\)/g)) {
        const tokenName = match[1]!;
        if (!definedTokens.has(tokenName)) {
          missing.push(`${rel} -> ${tokenName}`);
        }
      }
    }

    expect(missing).toEqual([]);
    // Confirm app.css actively consumes --brulion-* variables
    const appCss = readFileSync(APP_CSS_PATH, 'utf8');
    expect(appCss).toContain('var(--brulion-bg)');
    expect(appCss).toContain('var(--brulion-accent)');
  });

  it("leaves the system's font scale to the Android plugin and writes the user's zoom in one place", () => {
    const writers = (name: string) =>
      walkSourceFiles(SRC_ROOT).flatMap((filePath) => {
        const writes = readFileSync(filePath, 'utf8').matchAll(new RegExp(`setProperty\\(\\s*'${name}'`, 'g'));
        return [...writes].map(() => toPosixRelative(filePath));
      });
    // (AndroidInsetsObserverTest.kt holds the plugin to its variable.)
    expect(writers('--brulion-font-scale')).toEqual([]);
    expect(writers('--brulion-ui-zoom')).toEqual(['styles/theme.ts']);
  });

  it('keeps dark (Nocny 2) and light (Papier 2) color token coverage 100% symmetric across tokens.css and mock CSS vars', () => {
    const tokensCss = readFileSync(TOKENS_CSS_PATH, 'utf8');
    const lightIdx = tokensCss.indexOf(":root[data-theme='light']");
    const motionIdx = tokensCss.indexOf('@media (prefers-reduced-motion');
    expect(lightIdx).toBeGreaterThan(0);
    expect(motionIdx).toBeGreaterThan(lightIdx);

    const darkBlock = tokensCss.slice(0, lightIdx);
    const lightBlock = tokensCss.slice(lightIdx, motionIdx);

    const darkColorTokens = [
      ...darkBlock.matchAll(/(--brulion-[a-z0-9-]+)\s*:\s*(?:#|rgba?\()/g),
    ]
      .map((m) => m[1]!)
      .filter((name) => !name.startsWith('--brulion-preview-'));
    const lightTokens = new Set(
      [...lightBlock.matchAll(/(--brulion-[a-z0-9-]+)\s*:/g)].map((m) => m[1]!),
    );

    const missingInLight = darkColorTokens.filter((token) => !lightTokens.has(token));
    expect(darkColorTokens.length).toBeGreaterThanOrEqual(70);
    expect(missingInLight).toEqual([]);

    // Runtime theme payloads emitted by mock transport also keep identical keys
    expect(Object.keys(PAPIER2_CSS_VARS).sort()).toEqual(Object.keys(NOCNY2_CSS_VARS).sort());
  });
});
