import { readdirSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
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

const SRC = resolve(dirname(fileURLToPath(import.meta.url)), '..');

/** Every component's file with its text; the path relative to `src`, with `/`. */
function components(): [string, string][] {
  return readdirSync(SRC, { recursive: true, encoding: 'utf8' })
    .map((file) => file.replaceAll('\\', '/'))
    .filter((file) => file.endsWith('.tsx') && !file.endsWith('.test.tsx'))
    .sort()
    .map((file) => [file, readFileSync(resolve(SRC, file), 'utf8')]);
}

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

  it('is drawn by .b-field itself, and only .b-field--page takes it and the track away', () => {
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

  it('is not drawn on the page itself, but there too with the focus, an error or in a dialog', () => {
    const rules = parseStylesheet(readRawStylesheet('app.css')).rules;
    const at = (selector: string) => rules.findIndex((r) => r.selector === selector);
    const page = rules[at('.b-field--page')];
    expect(page?.atRules).toEqual([]);
    expect(page?.declarations.map((d) => `${d.property}: ${d.value}`)).toEqual([
      'border-color: transparent',
      'background: var(--brulion-bg-elevated)',
    ]);
    // One class each, so the order decides over `.b-field`; `:focus`, the group with an error and
    // `.b-modal .b-field` are more specific than both.
    expect(at('.b-field--page')).toBeGreaterThan(at('.b-field'));
    const elsewhere = listStylesheets().flatMap((file) =>
      parseStylesheet(readRawStylesheet(file)).rules.filter((r) => r.selector.includes('b-field--page')),
    );
    expect(elsewhere).toHaveLength(1);
  });

  it('is left out only for fields that lie on a page, one by one', () => {
    const uses = components()
      .map(([file, text]) => [file, text.split('b-field--page').length - 1] as const)
      .filter(([, count]) => count > 0);
    // Before a field is added here: what is under it is the page or a view's bar, never a popover, a
    // card or a dialog, where it could not be seen.
    expect(Object.fromEntries(uses)).toEqual({
      'shell/ObsidianSettingsPanels.tsx': 4,
      'views/AllPagesView.tsx': 1,
      'views/AttachmentsView.tsx': 1,
      'views/BasesView.tsx': 1,
      'views/GraphView.tsx': 2,
      'views/GymView.tsx': 2,
      'views/HabitsView.tsx': 1,
      'views/LogsView.tsx': 1,
      'views/PdfTabView.tsx': 1,
      'views/SearchView.tsx': 1,
      'views/SettingsShortcutsSection.tsx': 1,
      'views/SettingsView.tsx': 1,
      'views/TasksView.tsx': 1,
    });
  });
});
