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
    expect(card).toMatch(/bottom:\s*calc\(var\(--mobile-pill-clearance, 0px\)/);
    // It scrolls inside itself instead of growing past its share of the window.
    expect(card).toMatch(/max-height:\s*min\(46vh, 26rem\);/);
    expect(card).toMatch(/overflow-y:\s*auto;/);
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
