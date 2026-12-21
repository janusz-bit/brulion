import { describe, expect, it } from 'vitest';
import { readStylesheet } from '@/test/stylesheets';

/** The Source editor's backdrop and textarea, and the block's ⋯ button, as the stylesheets state them. */

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

/** The declarations of every rule whose selector list is exactly `selectors` (any order). */
function bodiesOf(source: string, selectors: string[]): string[] {
  const wanted = [...selectors].sort().join('|');
  const found: string[] = [];
  for (const m of stripComments(source).matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const list = m[1]!
      .split(',')
      .map((s) => s.trim().replace(/\s+/g, ' '))
      .filter(Boolean)
      .sort()
      .join('|');
    if (list === wanted) found.push(m[2]!);
  }
  return found;
}

const declaration = (body: string, prop: string) =>
  new RegExp(`(?:^|[;\\s])${prop}\\s*:\\s*([^;]+);`).exec(body)?.[1]?.trim();

describe('Source editor: backdrop and textarea never part ways', () => {
  const outliner = readStylesheet('editor-outliner.css');
  const app = readStylesheet('app.css');
  const shared = bodiesOf(outliner, ['.source-highlight', '.page-source-editor.source-editor--highlighted']);

  it('gives the highlight and the textarea one rule for every metric that places a glyph', () => {
    expect(shared).toHaveLength(1);
    const body = shared[0]!;
    for (const prop of [
      'padding',
      'border',
      'font-family',
      'font-size',
      'line-height',
      'white-space',
      'overflow-wrap',
      'tab-size',
      'overflow-x',
      'overflow-y',
      'box-sizing',
    ]) {
      expect(declaration(body, prop), prop).toBeTruthy();
    }
    expect(declaration(body, 'font-size')).toBe('var(--brulion-text-body)');
    expect(declaration(body, 'overflow-x')).toBe('hidden');
    expect(declaration(body, 'overflow-y')).toBe('scroll');
  });

  it('does not make the wrap taller than the textarea (the ghost text below it)', () => {
    const wrap = bodiesOf(outliner, ['.source-editor-wrap']);
    expect(wrap).toHaveLength(1);
    expect(declaration(wrap[0]!, 'min-height')).toBeUndefined();
    expect(declaration(wrap[0]!, 'height')).toBeUndefined();
  });

  it('keeps the highlight inside the wrap with a matching hidden-paint scroll gutter and block textarea', () => {
    const highlight = bodiesOf(outliner, ['.source-highlight']).join('\n');
    expect(declaration(highlight, 'position')).toBe('absolute');
    expect(declaration(highlight, 'inset')).toBe('0');
    // Must not revert `overflow` to `hidden`, which would drop the classic scrollbar gutter.
    expect(declaration(highlight, 'overflow')).toBeUndefined();
    expect(declaration(highlight, 'scrollbar-color')).toBe('transparent transparent');
    expect(declaration(shared[0]!, 'display')).toBe('block');
    expect(declaration(shared[0]!, 'width')).toBe('100%');
  });

  it('does not set a size of its own on the page source textarea (it takes the highlight\'s)', () => {
    const textarea = bodiesOf(app, ['.page-source-editor']).join('\n');
    expect(declaration(textarea, 'font-size')).toBe('var(--brulion-text-body)');
    expect(declaration(textarea, 'line-height')).toBe('1.65');
    expect(/font-size:\s*\d+px/.test(textarea)).toBe(false);
  });
});

describe('Block ⋯ button: the text keeps clear of it on a desktop', () => {
  const app = readStylesheet('app.css');
  const outliner = readStylesheet('editor-outliner.css');

  it('reserves the button\'s width on the right of every block body outside the phone shell', () => {
    const rule = bodiesOf(app, [":root:not([data-mobile-shell='true']) .block-body"]);
    expect(rule).toHaveLength(1);
    const reserved = Number.parseInt(declaration(rule[0]!, 'padding-right') ?? '0', 10);
    const button = bodiesOf(outliner, ['.block-actions-btn']).join('\n');
    const width = Number.parseInt(declaration(button, 'width') ?? '0', 10);
    const right = Number.parseInt(declaration(button, 'right') ?? '0', 10);
    expect(width).toBe(24);
    expect(reserved).toBeGreaterThanOrEqual(width + right);
  });

  it('leaves the phone shell to its own rules (the button shows on the focused row only)', () => {
    expect(stripComments(app)).not.toMatch(/:root\[data-mobile-shell='true'\]\s+\.block-body\s*\{[^}]*padding-right:\s*32px/);
    expect(stripComments(outliner)).toMatch(
      /:root\[data-mobile-shell='true'\] \.block-row\[data-focused='true'\] \.block-body:not\(\.block-body--has-rich\)\s*\{\s*padding-right:\s*44px/,
    );
  });
});
