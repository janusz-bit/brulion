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
    expect(query).toMatch(/\.tasks-workspace--with-detail\s*\{\s*grid-template-columns:\s*minmax\(0, 1fr\);/);
    expect(query).toMatch(/\.task-detail-card\s*\{\s*position:\s*static;/);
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
