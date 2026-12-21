import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const VIEWS = resolve(dirname(fileURLToPath(import.meta.url)), 'views');
const viewSheet = (name: string) => readFileSync(resolve(VIEWS, name), 'utf8');

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

/** The declarations of every rule whose selector list is exactly `selector`, joined. */
function declarationsOf(source: string, selector: string): string {
  const plain = stripComments(source);
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/\s+/g, '\\s+');
  const matches = [
    ...plain.matchAll(new RegExp(`(?:^|\\}|\\{)\\s*${escaped}\\s*\\{([^}]*)\\}`, 'g')),
  ];
  expect(matches.length, `expected a CSS rule for ${selector}`).toBeGreaterThan(0);
  return matches.map((m) => m[1]!).join('\n');
}

describe('live QA P1 CSS', () => {
  it('BUG-M6: the floating ink dock wraps on phones instead of clipping tools in a hidden scroller', () => {
    const css = viewSheet('InkControls.css');
    const dock = declarationsOf(css, '.ink-dock:not(.ink-dock--inline)');
    expect(dock).toMatch(/flex-wrap:\s*wrap/);
    expect(dock).toMatch(/overflow(-x)?:\s*visible/);
    const groups = declarationsOf(
      css,
      '.ink-dock:not(.ink-dock--inline) .ink-dock__tools,\n  .ink-dock:not(.ink-dock--inline) .ink-dock__trailing',
    );
    expect(groups).toMatch(/display:\s*contents/);
    // The rule sits in the phone-width block, so the desktop dock stays a single scrolling row.
    expect(css).toMatch(
      /@media \(max-width: 599px\)\s*\{[^@]*\.ink-dock:not\(\.ink-dock--inline\)\s*\{/,
    );
  });

  it('BUG-M8: the flashcards filter row wraps and its type-answer chip may shrink', () => {
    const css = viewSheet('FlashcardsView.css');
    const row = declarationsOf(css, '.filter-row.flashcards-filter-row');
    expect(row).toMatch(/flex-wrap:\s*wrap/);
    expect(row).toMatch(/overflow-x:\s*visible/);
    const mobile = declarationsOf(
      css,
      ":root[data-mobile-shell='true'] .filter-row.flashcards-filter-row",
    );
    expect(mobile).toMatch(/mask-image:\s*none/);
    expect(mobile).toMatch(/padding-right:\s*0/);
    const chip = declarationsOf(css, '.flashcards-type-toggle');
    expect(chip).toMatch(/min-width:\s*0/);
    expect(chip).toMatch(/max-width:\s*100%/);
  });
});
