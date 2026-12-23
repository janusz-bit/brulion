import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock, RichDiagramBlock, RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { detectInlineRichBlock, InlineRichBlock } from './InlineRichBlock';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { MathRenderer } from './MathRenderer';
import { DiagramBlockCard } from './RichPageBlocks';

const STYLES_DIR = resolve(dirname(fileURLToPath(import.meta.url)), '..', 'styles');
const readCss = (name: string) => readFileSync(resolve(STYLES_DIR, name), 'utf8');

function extractRuleBody(source: string, selector: string): string {
  const idx = source.indexOf(selector);
  expect(idx, `expected CSS selector ${selector}`).toBeGreaterThanOrEqual(0);
  const open = source.indexOf('{', idx);
  const close = source.indexOf('}', open);
  return source.slice(open + 1, close);
}

describe('Mobile Polish Wave 4 — Note, Rich Blocks, Inspector & Journal', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'pl' });
  });

  it('1. eliminates dead right margin on mobile rich blocks and hides block-actions-btn on .irb rows', () => {
    const outlinerCss = readCss('editor-outliner.css');
    const mobileCss = readCss('android-mobile.css');

    expect(extractRuleBody(outlinerCss, ":root[data-mobile-shell='true'] .block-body--has-rich {")).toMatch(
      /padding-right:\s*0/,
    );
    expect(extractRuleBody(outlinerCss, ":root[data-mobile-shell='true'] .block-actions-btn {")).toMatch(
      /display:\s*none/,
    );
    expect(
      extractRuleBody(
        outlinerCss,
        ":root[data-mobile-shell='true'] .block-body--has-rich .block-actions-btn,",
      ),
    ).toMatch(/display:\s*none/);
    expect(outlinerCss).toContain(":root[data-mobile-shell='true'] .block-row:has(.irb) .block-actions-btn");

    const docBodyRule = extractRuleBody(
      mobileCss,
      ":root[data-mobile-shell='true'] .block-outliner--document .block-body {",
    );
    expect(docBodyRule).toMatch(/padding-left:\s*0/);
    expect(docBodyRule).toMatch(/padding-right:\s*0/);

    const irbMobileRule = extractRuleBody(mobileCss, ":root[data-mobile-shell='true'] .irb {");
    expect(irbMobileRule).toMatch(/margin-inline:\s*0/);
    expect(irbMobileRule).toMatch(/width:\s*100%/);
  });

  it('2. renders LaTeX display math inside a non-wrapping horizontally scrollable inner span', () => {
    const tex =
      '\\sum_{i=1}^{3} c_i \\cdot q_i = 185 \\cdot 4 + 65 \\cdot 3 + 120 \\cdot 32 = 4775\\text{ PLN}';
    render(<MathRenderer tex={tex} display />);

    const displayEl = screen.getByTestId('ofm-math-display');
    expect(displayEl).toHaveClass('ofm-math', 'ofm-math--display');
    expect(displayEl).toHaveAttribute('role', 'math');

    const inner = screen.getByTestId('ofm-math-inner');
    expect(inner).toHaveClass('ofm-math__inner');
    expect(displayEl).toContainElement(inner);
    expect(inner).toHaveTextContent('4775 PLN');

    const viewsCss = readCss('views-polish.css');
    const displayRule = extractRuleBody(viewsCss, '.ofm-math--display {');
    expect(displayRule).toMatch(/display:\s*block/);
    expect(displayRule).toMatch(/overflow-x:\s*auto/);
    expect(displayRule).toMatch(/max-width:\s*100%/);
    expect(displayRule).toMatch(/text-align:\s*center/);

    const innerRule = extractRuleBody(viewsCss, '.ofm-math__inner {');
    expect(innerRule).toMatch(/white-space:\s*nowrap/);
    const childRule = extractRuleBody(viewsCss, '.ofm-math__inner > * {');
    expect(childRule).toMatch(/flex-shrink:\s*0/);
    expect(childRule).toMatch(/white-space:\s*nowrap/);
  });

  it('3. wraps .irb__edit text in .irb__edit-label with accessible aria-label/title for mobile icon-only collapse', () => {
    const calloutText = '> [!tip] Wskazówka budżetowa\n> Zawsze dodaj 10% rezerwy na materiały.';
    const detected = detectInlineRichBlock(calloutText, null)!;
    expect(detected.kind).toBe('callout');

    const block: EditorBlock = {
      id: 'blk-callout-1',
      indent: 0,
      text: calloutText,
      isTask: false,
      done: false,
      tags: [],
      hasChildren: false,
    };

    const onEditSource = vi.fn();
    render(<InlineRichBlock block={block} detected={detected} onEditSource={onEditSource} />);

    const editBtn = screen.getByTestId('inline-rich-edit-blk-callout-1');
    expect(editBtn).toHaveAccessibleName('Edytuj źródło');
    expect(editBtn).toHaveAttribute('title', 'Edytuj źródło');

    const label = editBtn.querySelector('.irb__edit-label');
    expect(label).not.toBeNull();
    expect(label).toHaveTextContent('Edytuj źródło');

    const titleEl = screen.getByTestId('inline-rich-block-blk-callout-1').querySelector('.irb__title');
    expect(titleEl).toHaveTextContent('Wskazówka budżetowa');

    const mobileCss = readCss('android-mobile.css');
    expect(
      extractRuleBody(mobileCss, ":root[data-mobile-shell='true'] .irb__edit-label {"),
    ).toMatch(/display:\s*none/);
    const editMobileRule = extractRuleBody(
      mobileCss,
      ":root[data-mobile-shell='true'] .irb__edit {",
    );
    expect(editMobileRule).toMatch(/width:\s*28px/);
    expect(editMobileRule).toMatch(/height:\s*28px/);
    expect(
      extractRuleBody(mobileCss, ":root[data-mobile-shell='true'] .irb__title {"),
    ).toMatch(/min-width:\s*0/);
  });

  it('4. tracks active focus state on InteractiveTableBlock and keeps mobile tables compact & unobstructed', () => {
    const table: RichTableBlock = {
      index: 0,
      startLine: 0,
      headers: ['Materiał', 'Cena', 'Ilość', 'Razem'],
      alignments: ['left', 'right', 'right', 'right'],
      rows: [
        ['Farba biała 10L', '185', '4', '=B1*C1'],
        ['Panele dębowe', '120', '32', '=B2*C2'],
      ],
      evaluatedCells: [
        [
          { value: 'Farba biała 10L', isFormula: false },
          { value: '185', isFormula: false },
          { value: '4', isFormula: false },
          { value: '740', isFormula: true },
        ],
        [
          { value: 'Panele dębowe', isFormula: false },
          { value: '120', isFormula: false },
          { value: '32', isFormula: false },
          { value: '3840', isFormula: true },
        ],
      ],
      hasFormulas: true,
    };

    render(
      <div>
        <button type="button" data-testid="outside-target">
          Outside
        </button>
        <InteractiveTableBlock table={table} pageId="Budzet.md" embedded />
      </div>,
    );

    const itb = screen.getByTestId('itable-0');
    expect(itb).toHaveAttribute('data-active', 'false');

    fireEvent.click(screen.getByTestId('itable-cell-0-2'));
    expect(itb).toHaveAttribute('data-active', 'true');

    fireEvent.click(screen.getByTestId('outside-target'));
    expect(itb).toHaveAttribute('data-active', 'false');

    const mobileCss = readCss('android-mobile.css');
    expect(
      extractRuleBody(
        mobileCss,
        ":root[data-mobile-shell='true'] .itb:not([data-active='true']):not(:has(.itb__toolbar:focus-within)) .itb__toolbar {",
      ),
    ).toMatch(/display:\s*none/);
    expect(
      extractRuleBody(
        mobileCss,
        ":root[data-mobile-shell='true'] .itb:not([data-active='true']):not(:has(.itb__toolbar:focus-within)) .itb__add-col {",
      ),
    ).toMatch(/display:\s*none/);
    const cellRule = extractRuleBody(mobileCss, ":root[data-mobile-shell='true'] .itb__cell {");
    expect(cellRule).toMatch(/padding:\s*6px 8px/);
    expect(cellRule).toMatch(/min-width:\s*0/);
  });

  it('5. marks wide Mermaid diagrams for crisp scrollable mobile rendering without microscopic scaling', () => {
    const wideDiagram: RichDiagramBlock = {
      index: 0,
      startLine: 0,
      source: 'graph LR\n  A[Łódź] --> B[Żółć] --> C[Kraków] --> D[Odbiór końcowy]',
      svg: '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 680 110" width="680" height="110"><text x="10" y="50">Łódź</text></svg>',
    };

    render(<DiagramBlockCard block={wideDiagram} embedded />);

    const card = screen.getByTestId('rich-diagram-block-0');
    const svgFrame = card.querySelector('.rich-diagram-svg');
    expect(svgFrame).not.toBeNull();
    expect(svgFrame).toHaveAttribute('data-wide', 'true');

    const mobileCss = readCss('android-mobile.css');
    expect(
      extractRuleBody(mobileCss, ":root[data-mobile-shell='true'] .rich-diagram-viewport {"),
    ).toMatch(/overflow-x:\s*auto/);
    expect(
      extractRuleBody(mobileCss, ":root[data-mobile-shell='true'] .rich-diagram-svg svg {"),
    ).toMatch(/max-width:\s*none/);
    expect(
      extractRuleBody(
        mobileCss,
        ":root[data-mobile-shell='true'] .rich-diagram-svg[data-wide='true'] svg {",
      ),
    ).toMatch(/min-width:\s*460px/);
  });

  it('6. expands right mobile inspector to 100% width with a symmetric 3x2 tab grid', () => {
    const mobileCss = readCss('android-mobile.css');

    const inspectorRule = extractRuleBody(mobileCss, '.mobile-inspector-drawer .shell-inspector {');
    expect(inspectorRule).toMatch(/width:\s*100%/);
    expect(inspectorRule).toMatch(/min-width:\s*0/);
    expect(inspectorRule).toMatch(/max-width:\s*none/);
    expect(inspectorRule).toMatch(/border-left:\s*none/);

    const tabsRule = extractRuleBody(
      mobileCss,
      '.mobile-inspector-drawer .shell-inspector__tabs,',
    );
    expect(tabsRule).toMatch(/display:\s*grid/);
    expect(tabsRule).toMatch(/grid-template-columns:\s*repeat\(3,\s*minmax\(0,\s*1fr\)\)/);
  });

  it('7. aligns mobile journal headers flush left and keeps >= 100px bottom clearance above mobile-pill', () => {
    const mobileCss = readCss('android-mobile.css');

    const journalInsetRule = extractRuleBody(mobileCss, '.note-canvas--mobile.journal-stream {');
    expect(journalInsetRule).toMatch(/--journal-text-inset:\s*0px/);

    expect(extractRuleBody(mobileCss, '.note-canvas--mobile .journal-day__head {')).toMatch(
      /padding-left:\s*0/,
    );
    expect(extractRuleBody(mobileCss, '.note-canvas--mobile .journal-stream__meta {')).toMatch(
      /padding-left:\s*0/,
    );

    const canvasRule = extractRuleBody(mobileCss, '.note-canvas--mobile {');
    const canvasBottomMatch = /calc\((\d+)px[^\n]*safe-area-inset-bottom/.exec(canvasRule);
    expect(Number(canvasBottomMatch?.[1] ?? 0)).toBeGreaterThanOrEqual(100);

    const shellMainRule = extractRuleBody(mobileCss, ":root[data-mobile-shell='true'] .shell-main {");
    const shellMainBottomMatch = /calc\((\d+)px[^\n]*safe-area-inset-bottom/.exec(shellMainRule);
    expect(Number(shellMainBottomMatch?.[1] ?? 0)).toBeGreaterThanOrEqual(100);

    const viewRule = extractRuleBody(
      mobileCss,
      ":root[data-mobile-shell='true'] .view-container {",
    );
    const viewBottomMatch = /calc\((\d+)px[^\n]*safe-area-inset-bottom/.exec(viewRule);
    expect(Number(viewBottomMatch?.[1] ?? 0)).toBeGreaterThanOrEqual(100);
  });
});
