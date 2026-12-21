import { readdirSync, readFileSync } from 'node:fs';
import { dirname, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { parseStylesheet } from '@/test/cssRules';
import { readRawStylesheet } from '@/test/stylesheets';

const STYLES_DIR = dirname(fileURLToPath(import.meta.url));
const SRC_ROOT = resolve(STYLES_DIR, '..');

function listNonTestSources(dir: string): string[] {
  const results: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = resolve(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...listNonTestSources(full));
    } else if (/\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name)) {
      results.push(full);
    }
  }
  return results.sort();
}

describe('m10a-banner modifiers in TSX and CSS', () => {
  it('gives every m10a-banner modifier used in TSX a CSS rule', () => {
    const usedModifiers = new Map<string, string[]>();
    for (const file of listNonTestSources(SRC_ROOT)) {
      const rel = relative(SRC_ROOT, file).replaceAll('\\', '/');
      const source = readFileSync(file, 'utf8');
      for (const match of source.matchAll(/\bm10a-banner--([a-z0-9-]+)\b/g)) {
        const mod = match[1]!;
        const list = usedModifiers.get(mod) ?? [];
        list.push(rel);
        usedModifiers.set(mod, list);
      }
    }

    expect(usedModifiers.size).toBeGreaterThan(0);

    const parsed = parseStylesheet(readRawStylesheet('views-parity-m10a.css'));
    const missing: string[] = [];
    for (const [mod, files] of usedModifiers) {
      const classRe = new RegExp(`\\.m10a-banner--${mod}(?![a-z0-9-])`);
      const hasRule = parsed.rules.some((rule) => classRe.test(rule.selector));
      if (!hasRule) {
        missing.push(`m10a-banner--${mod} (used in ${[...new Set(files)].join(', ')})`);
      }
    }
    expect(missing).toEqual([]);
  });

  it('refuses a computed modifier', () => {
    const violations: string[] = [];
    const computedRe = /m10a-banner--\$\{|['"]m10a-banner--['"]\s*\+/;
    for (const file of listNonTestSources(SRC_ROOT)) {
      const rel = relative(SRC_ROOT, file).replaceAll('\\', '/');
      const source = readFileSync(file, 'utf8');
      if (computedRe.test(source)) {
        violations.push(`${rel}: write the modifier as a literal so that the test can see it`);
      }
    }
    expect(violations).toEqual([]);
  });

  it('gives the danger banner the danger tokens', () => {
    const parsed = parseStylesheet(readRawStylesheet('views-parity-m10a.css'));
    const dangerRule = parsed.rules.find((r) => r.selector === '.m10a-banner--danger');
    expect(dangerRule).toBeDefined();
    expect(dangerRule!.declarations).toContainEqual({
      property: 'background',
      value: 'var(--brulion-danger-bg)',
      important: false,
    });
    expect(dangerRule!.declarations).toContainEqual({
      property: 'color',
      value: 'var(--brulion-danger-text)',
      important: false,
    });

    const iconRule = parsed.rules.find((r) => r.selector === '.m10a-banner--danger > svg');
    expect(iconRule).toBeDefined();
    expect(iconRule!.declarations).toContainEqual({
      property: 'color',
      value: 'var(--brulion-danger-text)',
      important: false,
    });
  });
});
