import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const css = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), 'views-polish.css'), 'utf8')
  .replace(/\/\*[\s\S]*?\*\//g, '');

/** Every `@media` / `@container` block that contains `selector`, with its condition. */
function atBlocksWith(selector: string): string[] {
  const blocks: string[] = [];
  for (const match of css.matchAll(/(@(?:media|container)[^{]*)\{/g)) {
    let depth = 1;
    let i = match.index + match[0].length;
    while (i < css.length && depth > 0) {
      if (css[i] === '{') depth += 1;
      if (css[i] === '}') depth -= 1;
      i += 1;
    }
    const body = css.slice(match.index + match[0].length, i - 1);
    if (body.includes(selector)) blocks.push(`${match[1]!.trim()} { ${body} }`);
  }
  return blocks;
}

describe('the Tasks list and its detail card share the centre column, not the window', () => {
  it('stacks into one column through a container query of the workspace, not a window media query', () => {
    const queries = atBlocksWith('.tasks-workspace--with-detail');
    expect(queries).toHaveLength(1);
    const [query] = queries;
    // The centre column loses width to the page tree and the inspector, so the window says nothing.
    expect(query).toMatch(/^@container tasks-workspace \(max-width: 759\.98px\)/);
    // One column that is no grid any more: a sticky card stays within its grid area, which is only
    // its own row, so it could not dock to the bottom of the window.
    expect(query).toMatch(/\.tasks-workspace--with-detail\s*\{\s*display:\s*block;/);
  });

  it('docks the stacked card to the bottom of the window, not below the whole list', () => {
    const [query] = atBlocksWith('.tasks-workspace--with-detail');
    const card = /\.task-detail-card\s*\{([^}]*)\}/.exec(query!)?.[1] ?? '';
    expect(card).toMatch(/position:\s*sticky;/);
    expect(card).toMatch(/bottom:\s*calc\(\s*var\(--mobile-pill-clearance, 0px\)/);
    // Less than both the window's share and the pane's share (a top-and-bottom split pane is
    // shorter than the window); it scrolls inside itself.
    expect(card).toMatch(
      /max-height:\s*min\(\s*calc\(\(100vh - var\(--brulion-ime-bottom, 0px\)\) \* 0\.46\),\s*calc\(\(var\(--tasks-pane-height, 100vh\) - var\(--task-card-below\)\) \* 0\.46\),\s*26rem\s*\);/,
    );
  });

  it('keeps the docked card clear of the system’s bar and, with the keyboard open, drops the pill’s room', () => {
    const [query] = atBlocksWith('.tasks-workspace--with-detail');
    const card = /\.task-detail-card\s*\{([^}]*)\}/.exec(query!)?.[1] ?? '';
    // The pill's clearance leaves the safe-area inset out (android-mobile.css).
    expect(card).toMatch(/max\(env\(safe-area-inset-bottom, 0px\), var\(--brulion-safe-bottom, 0px\)\)/);
    // The keyboard hides the pill, and the app's shell already ends above the keyboard
    // (`--brulion-ime-bottom` as its padding), so only the gap is left.
    expect(query).toMatch(
      /:root\.mobile-keyboard-open \.task-detail-card\s*\{\s*bottom:\s*var\(--brulion-space-2\);/,
    );
  });

  it('gives the card beside the list a height of its own and a scroll, for every low window and split pane', () => {
    const card = /\n\.task-detail-card\s*\{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(card).toMatch(/position:\s*sticky;/);
    expect(card).toMatch(/--task-card-below:\s*calc\(\s*var\(--mobile-pill-clearance, 0px\)/);
    expect(card).toMatch(
      /max-height:\s*min\(\s*calc\(\s*100vh[^;]*-\s+var\(--task-card-below\) - var\(--brulion-ime-bottom, 0px\) - var\(--task-card-bars\)\s*\),\s*calc\(var\(--tasks-pane-height, 100vh\) - var\(--task-card-below\) - var\(--brulion-space-8\)\)\s*\);/,
    );
    expect(card).toMatch(/overflow-y:\s*auto;/);
  });

  it('leaves the card beside the list room on a phone on its side, also with the keyboard open', () => {
    // 390 px high with a keyboard of 200 px: the pill (hidden then), the system's bar (under the
    // keyboard) and the bars of an upright phone taken off as well left a strip of 26 px.
    const rem = (selector: RegExp) => Number(selector.exec(css)?.[1]) * 16;
    const upright = rem(/\n\.task-detail-card\s*\{[^}]*--task-card-bars:\s*([\d.]+)rem;/);
    const onItsSide = rem(
      /\n:root\[data-landscape-phone='true'\] \.task-detail-card\s*\{\s*--task-card-bars:\s*([\d.]+)rem;/,
    );
    expect(onItsSide).toBeLessThan(upright);
    expect(390 - 200 - onItsSide).toBeGreaterThanOrEqual(100);
    expect(css).toMatch(
      /\n:root\.mobile-keyboard-open \.task-detail-card\s*\{\s*--task-card-below:\s*0px;\s*\}/,
    );
  });

  it('opens a date popover in the flow of the card, which scrolls in both layouts', () => {
    expect(css).toMatch(/\n\.task-detail-card \.task-date-popover\s*\{[^}]*position:\s*static;/);
    expect(css).toMatch(/\n\.task-detail-card \.task-detail-card__value-wrap\s*\{[^}]*flex-wrap:\s*wrap;/);
  });

  it('makes the wrapper of the workspace the container the query reads', () => {
    expect(css).toMatch(
      /\.tasks-workspace-host\s*\{\s*container:\s*tasks-workspace\s*\/\s*inline-size;\s*\}/,
    );
  });

  it('keeps two columns, the list and a 310 px card, above the threshold', () => {
    expect(css).toMatch(
      /\.tasks-workspace--with-detail\s*\{\s*grid-template-columns:\s*minmax\(0, 1fr\) 310px;/,
    );
  });
});
