import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

/** The declarations of the first rule whose selector list is exactly `selector`. */
function ruleBody(css: string, selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = new RegExp(`(?:^|\\})\\s*${escaped}\\s*\\{([^}]*)\\}`, 'm').exec(css);
  const body = match?.[1];
  if (body === undefined) throw new Error(`no CSS rule for ${selector}`);
  return body;
}

async function openSketch() {
  setViewportWidth(1280);
  const client = new BrulionClient(createMockTransport());
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Tablica' }));
  const view = await screen.findByTestId('canvas-view');
  fireEvent.click(within(view).getByRole('tab', { name: 'Szkic / Rysunek' }));
  const board = await within(view).findByTestId('drawing-board');
  return { view, board };
}

describe('Canvas view: Sketch / Drawing layout (M5)', () => {
  it('puts the drawing tools in a toolbar row inside the board, above the stage', async () => {
    const { view, board } = await openSketch();

    const header = view.querySelector('.view-header') as HTMLElement;
    const toolbar = within(board).getByTestId('drawing-toolbar');
    const dock = within(board).getByRole('toolbar', { name: 'Narzędzia rysunkowe' });
    const workspace = board.querySelector('.ink-workspace') as HTMLElement;
    const stage = board.querySelector('.ink-stage') as HTMLElement;

    // The board follows the view's header; neither holds a piece of the other.
    expect(board.parentElement).toBe(view);
    expect(header.compareDocumentPosition(board) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(header.contains(dock)).toBe(false);

    // Tools, then the strokes/Undo/Clear group, both in the toolbar row before the workspace.
    expect(toolbar.parentElement).toBe(board);
    expect(toolbar.contains(dock)).toBe(true);
    expect(dock).toHaveClass('ink-dock', 'ink-dock--inline');
    const history = toolbar.querySelector('.ink-toolbar__history') as HTMLElement;
    expect(within(history).getByTestId('drawing-stroke-count')).toBeInTheDocument();
    expect(dock.contains(history)).toBe(false);
    expect(dock.compareDocumentPosition(history) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(toolbar.compareDocumentPosition(workspace) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(stage.contains(dock)).toBe(false);

    // Every tool stays reachable by its name, and no inline style moves the dock.
    for (const id of ['select', 'hand', 'freedraw', 'highlighter', 'rect', 'ellipse', 'line', 'arrow', 'text', 'eraser']) {
      expect(within(dock).getByTestId(`drawing-tool-${id}`)).toHaveAccessibleName();
    }
    expect(dock.getAttribute('style')).toBeNull();
    expect(toolbar.getAttribute('style')).toBeNull();

    // The zoom pill lives inside the stage, which is what clips and positions it.
    expect(stage.contains(within(board).getByTestId('drawing-zoom-pill'))).toBe(true);
  });

  it('styles the inline dock in normal flow, with no absolute or negative positioning', () => {
    const css = readFileSync(resolve(process.cwd(), 'src/styles/views-parity-m10a.css'), 'utf8');

    const dock = ruleBody(css, '.ink-dock.ink-dock--inline');
    expect(dock).toMatch(/position:\s*static/);
    expect(dock).toMatch(/transform:\s*none/);
    expect(dock).toMatch(/overflow-x:\s*auto/);
    expect(dock).toMatch(/max-width:\s*100%/);
    expect(dock).not.toMatch(/(?:top|left|right|bottom|margin[a-z-]*):\s*-/);

    const toolbar = ruleBody(css, '.ink-toolbar');
    expect(toolbar).toMatch(/flex-wrap:\s*wrap/);
    expect(toolbar).not.toMatch(/position:\s*(?:absolute|fixed)/);

    // The stage takes the height the view has left instead of a fixed share of the window.
    const workspace = ruleBody(css, '.canvas-view > .drawing-board--sketch .ink-workspace');
    expect(workspace).toMatch(/flex:\s*1 1 auto/);
    expect(workspace).toMatch(/height:\s*auto/);
  });

  it('keeps the Canvas / Sketch switch on one line', () => {
    const css = readFileSync(resolve(process.cwd(), 'src/styles/app.css'), 'utf8');
    expect(ruleBody(css, '.canvas-header-controls .b-segmented__item')).toMatch(/white-space:\s*nowrap/);
  });
});
