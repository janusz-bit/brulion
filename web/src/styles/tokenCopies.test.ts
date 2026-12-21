import { describe, expect, it } from 'vitest';
import { NOCNY2_CSS_VARS, PAPIER2_CSS_VARS } from '@/rpc';
import { applyThemeCssVars, resolveTokenColorForSvg } from '@/styles/theme';
import { parseStylesheet } from '@/test/cssRules';
import { readRawStylesheet } from '@/test/stylesheets';

const PALETTE_ONLY_KEYS = [
  '--brulion-primary',
  '--brulion-primary-fg',
  '--brulion-primary-hover',
  '--brulion-primary-pressed',
];

const SVG_FALLBACK_TOKENS = [
  '--brulion-fg',
  '--brulion-accent',
  '--brulion-link',
  '--brulion-success',
  '--brulion-danger',
  '--brulion-agent',
  '--brulion-warning-text',
];

function blockMap(selector: string): Map<string, string> {
  const parsed = parseStylesheet(readRawStylesheet('tokens.css'));
  const rule = parsed.rules.find((r) => r.atRules.length === 0 && r.selector === selector);
  if (!rule) throw new Error(`Missing block ${selector} in tokens.css`);
  return new Map(rule.declarations.map((d) => [d.property, d.value.toLowerCase()]));
}

describe('Secondary token copies stay aligned with tokens.css', () => {
  it('keeps the mock palettes equal to tokens.css', () => {
    const base = blockMap(":root, :root[data-theme='dark']");
    const light = blockMap(":root[data-theme='light']");

    for (const [label, mockVars, block] of [
      ['NOCNY2_CSS_VARS', NOCNY2_CSS_VARS, base],
      ['PAPIER2_CSS_VARS', PAPIER2_CSS_VARS, light],
    ] as const) {
      const undeclared: string[] = [];
      const mismatches: string[] = [];
      for (const [key, value] of Object.entries(mockVars)) {
        const cssVal = block.get(key);
        if (cssVal === undefined) {
          undeclared.push(key);
        } else if (cssVal !== value.toLowerCase()) {
          mismatches.push(`${label} ${key}: "${value}" != tokens.css "${cssVal}"`);
        }
      }
      expect(undeclared.sort()).toEqual(PALETTE_ONLY_KEYS);
      expect(mismatches).toEqual([]);
    }
  });

  it('derives the accent tint and the margin rule that tokens.css states', () => {
    const base = blockMap(":root, :root[data-theme='dark']");
    const light = blockMap(":root[data-theme='light']");
    const root = document.documentElement;

    for (const [isDark, mockVars, block] of [
      [true, NOCNY2_CSS_VARS, base],
      [false, PAPIER2_CSS_VARS, light],
    ] as const) {
      root.removeAttribute('style');
      const stripped = { ...mockVars };
      delete stripped['--brulion-accent-bg'];
      delete stripped['--brulion-margin-rule'];

      applyThemeCssVars(stripped, { dark: isDark });
      expect(root.style.getPropertyValue('--brulion-accent-bg').trim().toLowerCase()).toBe(
        block.get('--brulion-accent-bg'),
      );
      expect(root.style.getPropertyValue('--brulion-margin-rule').trim().toLowerCase()).toBe(
        block.get('--brulion-margin-rule'),
      );
    }
    root.removeAttribute('style');
  });

  it('keeps the SVG fallbacks equal to the base block', () => {
    const base = blockMap(":root, :root[data-theme='dark']");
    document.documentElement.removeAttribute('style');

    for (const token of SVG_FALLBACK_TOKENS) {
      expect(resolveTokenColorForSvg(`var(${token})`).toLowerCase()).toBe(base.get(token));
    }
  });
});
