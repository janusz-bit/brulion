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
});
