import { describe, expect, it } from 'vitest';
import { readStylesheet } from '@/test/stylesheets';

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

/** Concatenates declarations from every rule matching `selector` verbatim. */
function declarationsOf(source: string, selector: string): string {
  const plain = stripComments(source);
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/\s+/g, '\\s+');
  const matches = [
    ...plain.matchAll(new RegExp(`(?:^|\\}|\\{)\\s*${escaped}\\s*\\{([^}]*)\\}`, 'g')),
  ];
  expect(matches.length, `expected a CSS rule for ${selector}`).toBeGreaterThan(0);
  return matches.map((m) => m[1]!).join('\n');
}

describe('Focus Mode (F8) block grid with borderless and framed sheets', () => {
  it('uses a single minmax(0, 1fr) track whenever Focus Mode hides .margin-gutter so .block-body never lands in a 0px track', () => {
    const appCss = readStylesheet('app.css');
    const cleanCss = readStylesheet('nocny2-clean.css');

    // Focus Mode hides `.margin-gutter` (`display: none`), leaving `.block-body` as the sole
    // rendered grid child of `.block-row` and `.block-append-row`. A two-column `0 minmax(0, 1fr)`
    // grid places `.block-body` into the 0px first track and collapses text blocks to ~22px wide.
    expect(declarationsOf(appCss, '.note-canvas--focus .margin-gutter')).toMatch(
      /display:\s*none/,
    );
    const focusGrid = declarationsOf(
      appCss,
      '.note-canvas--focus .block-row,\n.note-canvas--focus .block-append-row',
    );
    expect(focusGrid).toMatch(/grid-template-columns:\s*minmax\(0,\s*1fr\)\s*;/);
    expect(focusGrid).not.toMatch(/\b0\s+minmax\(/);

    // Focus Mode reading column matches the gutterless measure regardless of `data-borderless-sheet`.
    expect(declarationsOf(appCss, '.note-canvas--focus')).toMatch(
      /max-width:\s*calc\(var\(--brulion-measure\)\s*\+\s*64px\)/,
    );

    // Split-pane two-column override never clobbers Focus Mode's single-column grid.
    expect(stripComments(appCss)).toContain(
      '.note-canvas--split:not(.note-canvas--focus) .block-row',
    );

    // Borderless sheet mode keeps `.margin-gutter` hidden and `.block-row` single-column across
    // default, mobile, focus, and split canvases.
    expect(
      declarationsOf(
        cleanCss,
        ":root[data-borderless-sheet='true'] .margin-gutter,\n:root[data-borderless-sheet='true'] .margin-tick-btn,\n:root[data-borderless-sheet='true'] .margin-dot-edit",
      ),
    ).toMatch(/display:\s*none/);
    const borderlessGrid = declarationsOf(
      cleanCss,
      [
        ":root[data-borderless-sheet='true'] .block-row,",
        ":root[data-borderless-sheet='true'] .block-append-row,",
        ":root[data-borderless-sheet='true'] .note-canvas--mobile .block-row,",
        ":root[data-borderless-sheet='true'] .note-canvas--mobile .block-append-row,",
        ":root[data-borderless-sheet='true'] .note-canvas--focus .block-row,",
        ":root[data-borderless-sheet='true'] .note-canvas--focus .block-append-row,",
        ":root[data-borderless-sheet='true'] .note-canvas--split .block-row,",
        ":root[data-borderless-sheet='true'] .note-canvas--split .block-append-row",
      ].join('\n'),
    );
    expect(borderlessGrid).toMatch(/grid-template-columns:\s*minmax\(0,\s*1fr\)\s*;/);
  });
});
