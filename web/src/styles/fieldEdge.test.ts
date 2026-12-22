import { describe, expect, it } from 'vitest';
import { contrastRatio, type Rgba } from '@/shell/layoutMetrics';
import { parseStylesheet } from '@/test/cssRules';
import { readRawStylesheet, listStylesheets } from '@/test/stylesheets';

/** DESIGN.md "Fields": the edge is what an empty field is seen by, ≥ 3:1 in both themes. */
const BLOCKS = {
  'Nocny 2': ":root, :root[data-theme='dark']",
  'Papier 2': ":root[data-theme='light']",
} as const;
/** The page, a rail, a pane, a card or a popover, a popup over them, and the field's own track. */
const AROUND = ['bg', 'bg-rail', 'bg-pane', 'bg-sunken', 'bg-elevated', 'bg-elevated2'] as const;

function colour(selector: string, name: string): Rgba {
  const rule = parseStylesheet(readRawStylesheet('tokens.css')).rules.find(
    (r) => r.atRules.length === 0 && r.selector === selector,
  );
  const value = rule?.declarations.find((d) => d.property === `--brulion-${name}`)?.value.trim();
  const hex = /^#([0-9a-f]{6})$/i.exec(value ?? '')?.[1];
  if (!hex) throw new Error(`--brulion-${name} is no #rrggbb in ${selector}: ${value}`);
  const byte = (at: number) => Number.parseInt(hex.slice(at, at + 2), 16);
  return { r: byte(0), g: byte(2), b: byte(4), a: 1 };
}

describe('the edge of a field', () => {
  for (const [theme, selector] of Object.entries(BLOCKS)) {
    for (const surface of AROUND) {
      it(`is at least 3:1 on --brulion-${surface} in ${theme}`, () => {
        const ratio = contrastRatio(colour(selector, 'border-control'), colour(selector, surface));
        expect(ratio).toBeGreaterThanOrEqual(3);
      });
    }
  }

  it('is drawn by .b-field itself, and no stylesheet takes it or the track away', () => {
    const base = parseStylesheet(readRawStylesheet('app.css')).rules.find((r) => r.selector === '.b-field');
    expect(base?.declarations).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ property: 'border', value: '1px solid var(--brulion-border-control)' }),
        expect.objectContaining({ property: 'background', value: 'var(--brulion-bg-sunken)' }),
      ]),
    );
    const allowed = {
      border: '1px solid var(--brulion-border-control)',
      background: 'var(--brulion-bg-sunken)',
    } as const;
    const others = listStylesheets().flatMap((file) =>
      parseStylesheet(readRawStylesheet(file)).rules.flatMap((rule) =>
        /\.b-field(?![\w-])/.test(rule.selector)
          ? rule.declarations
              .filter((d) => d.property in allowed && d.value !== allowed[d.property as keyof typeof allowed])
              .map((d) => `${file}: ${rule.selector} { ${d.property}: ${d.value} }`)
          : [],
      ),
    );
    expect(others).toEqual([]);
  });
});
