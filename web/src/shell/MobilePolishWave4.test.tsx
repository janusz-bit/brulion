import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { EditorBlock, RichDiagramBlock, RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { detectInlineRichBlock, InlineRichBlock } from './InlineRichBlock';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { MathRenderer } from './MathRenderer';
import { DiagramBlockCard } from './RichPageBlocks';

describe('Mobile Polish Wave 4 — Note, Rich Blocks, Inspector & Journal', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'pl' });
  });

  it('renders LaTeX display math inside a non-wrapping inner span with role=math', () => {
    const tex =
      '\\sum_{i=1}^{3} c_i \\cdot q_i = 185 \\cdot 4 + 65 \\cdot 3 + 120 \\cdot 32 = 4775\\text{ PLN}';
    render(<MathRenderer tex={tex} display />);

    const displayEl = screen.getByTestId('ofm-math-display');
    expect(displayEl).toHaveAttribute('role', 'math');

    const inner = screen.getByTestId('ofm-math-inner');
    expect(displayEl).toContainElement(inner);
    expect(inner).toHaveTextContent('4775 PLN');
  });

  it('exposes accessible aria-label/title on inline rich block source-edit button', () => {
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
  });

  it('tracks active focus state on InteractiveTableBlock on cell click and outside click', () => {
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
  });

  it('marks wide Mermaid diagrams with data-wide=true for scrollable mobile rendering', () => {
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
  });
});
