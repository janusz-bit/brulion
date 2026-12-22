import { describe, expect, it } from 'vitest';
import { compositeOver, contrastRatio, type Rgba } from '@/shell/layoutMetrics';
import { parseStylesheet } from '@/test/cssRules';
import { readRawStylesheet } from '@/test/stylesheets';

/** WCAG AA for normal text (DESIGN.md "Do's and Don'ts": text ≥ 4.5:1). */
const AA = 4.5;

function lightTokens(): Map<string, string> {
  const parsed = parseStylesheet(readRawStylesheet('tokens.css'));
  const rule = parsed.rules.find(
    (r) => r.atRules.length === 0 && r.selector === ":root[data-theme='light']",
  );
  if (!rule) throw new Error("Missing :root[data-theme='light'] in tokens.css");
  return new Map(rule.declarations.map((d) => [d.property, d.value.trim().toLowerCase()]));
}

function colour(tokens: Map<string, string>, name: string): Rgba {
  const value = tokens.get(name);
  expect(value, `${name} is declared in the light block`).toBeDefined();
  const match = /^#([0-9a-f]{6})([0-9a-f]{2})?$/.exec(value!);
  expect(match, `${name} (${value}) is a #rrggbb or #rrggbbaa colour`).not.toBeNull();
  const hex = match![1]!;
  const byte = (at: number): number => Number.parseInt(hex.slice(at, at + 2), 16);
  return { r: byte(0), g: byte(2), b: byte(4), a: match![2] ? Number.parseInt(match![2], 16) / 255 : 1 };
}

// What a chip or a badge sits on: the note, its wells and cards, the rails, and the neutral chips'
// own fill (a tag next to a due chip on the same row).
const SURFACES = [
  '--brulion-bg',
  '--brulion-bg-sunken',
  '--brulion-bg-elevated',
  '--brulion-bg-rail',
  '--brulion-bg-pane',
  '--brulion-chip-due-bg',
] as const;
const CHIPS = [
  { fg: '--brulion-tag-fg', bg: '--brulion-tag-bg', what: 'a tag chip' },
  { fg: '--brulion-chip-reminder-fg', bg: '--brulion-chip-reminder-bg', what: 'a reminder badge' },
] as const;

describe('light theme (Papier 2) text contrast', () => {
  const tokens = lightTokens();

  for (const { fg, bg, what } of CHIPS) {
    for (const surface of SURFACES) {
      it(`${fg} on ${surface} is at least 4.5:1`, () => {
        const ratio = contrastRatio(colour(tokens, fg), colour(tokens, surface));
        expect(ratio).toBeGreaterThanOrEqual(AA);
      });

      it(`${fg} on ${what}'s tinted fill over ${surface} is at least 4.5:1`, () => {
        const base = { ...colour(tokens, surface), a: 1 };
        const fill = compositeOver(colour(tokens, bg), base);
        expect(contrastRatio(colour(tokens, fg), fill)).toBeGreaterThanOrEqual(AA);
      });
    }
  }
});

describe('.m10a-menu__item on the phone shell', () => {
  it("is at least the touch target under :root[data-mobile-shell='true'], not only in a sheet", () => {
    const parsed = parseStylesheet(readRawStylesheet('components.css'));
    const rule = parsed.rules.find(
      (r) =>
        r.atRules.length === 0 &&
        r.selector.replace(/\s+/g, ' ').includes(":root[data-mobile-shell='true'] .m10a-menu__item"),
    );
    expect(rule, 'a mobile-shell rule for .m10a-menu__item in components.css').toBeDefined();
    const minHeight = rule!.declarations.find((d) => d.property === 'min-height');
    expect(minHeight?.value).toBe('var(--brulion-touch-target)');
  });
});
