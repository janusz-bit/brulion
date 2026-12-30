import { describe, expect, it } from 'vitest';
import { readStylesheet } from '@/test/stylesheets';

const css = (name: string) => readStylesheet(name);

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

/** Concatenates declarations from all rules matching `selector` verbatim. */
function rulesFor(source: string, selector: string): string {
  const plain = stripComments(source);
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const matches = [...plain.matchAll(new RegExp(`(?:^|\\}|\\{)\\s*${escaped}\\s*\\{([^}]*)\\}`, 'g'))];
  expect(matches.length, `expected CSS rule for ${selector}`).toBeGreaterThan(0);
  return matches.map((m) => m[1]!).join('\n');
}

describe('QA UI/UX CSS & Harness Regression Suite', () => {
  it('P1-6: widens desktop framed margin gutter to fit PL/EN/DE labels without left-edge clipping', () => {
    const app = css('app.css');
    const blockRow = rulesFor(app, '.block-row,\n.block-append-row');
    expect(blockRow).toMatch(/grid-template-columns:\s*108px\s+minmax\(0,\s*1fr\)/);

    const marginLabel = rulesFor(app, '.margin-label');
    expect(marginLabel).toMatch(/white-space:\s*normal/);
    expect(marginLabel).toMatch(/text-align:\s*right/);
    expect(marginLabel).toMatch(/min-width:\s*0/);

    const eo = css('editor-outliner.css');
    expect(rulesFor(eo, '.block-list')).toMatch(/--eo-gutter:\s*108px/);
  });
});
