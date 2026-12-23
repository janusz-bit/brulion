import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport, type RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InteractiveTableBlock } from './InteractiveTableBlock';

/**
 * A press gives a cell the focus before it is a click. What comes up above the table meanwhile (the
 * formula bar, on the phone the toolbar too) moves the cell from under the finger, the browser then
 * sends the click to another element, and the first tap on a cell opened nothing.
 */

const TABLE: RichTableBlock = {
  index: 0,
  startLine: 0,
  headers: ['Rzecz', 'Ile'],
  alignments: ['left', 'right'],
  rows: [['Żółta kawa', '12']],
  evaluatedCells: [
    [
      { value: 'Żółta kawa', isFormula: false },
      { value: '12', isFormula: false },
    ],
  ],
  hasFormulas: false,
};

/** What the browser does at a press: `mousedown`, then the focus. */
function press(el: HTMLElement) {
  fireEvent.mouseDown(el);
  act(() => el.focus());
}

describe('a press on a cell of a table', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    await act(async () => {
      await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'en' })));
    });
  });
  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
  });

  it('moves nothing until it is a click, and the click opens the cell', () => {
    render(<InteractiveTableBlock table={TABLE} pageId="page-nocny2" />);
    const cell = screen.getByTestId('itable-cell-0-1');

    press(cell);
    expect(screen.queryByTestId('itable-formula-bar')).toBeNull();
    expect(screen.getByTestId('itable-0')).toHaveAttribute('data-active', 'false');

    fireEvent.click(cell);
    expect(screen.getByTestId('itable-cell-input')).toHaveFocus();
    expect(screen.getByTestId('itable-cell-input')).toHaveValue('12');
  });

  it('leaves the focus from the keyboard selecting the cell, also after a press', () => {
    render(<InteractiveTableBlock table={TABLE} pageId="page-nocny2" />);
    const [first, second] = [
      screen.getByTestId('itable-cell-0-0'),
      screen.getByTestId('itable-cell-0-1'),
    ];

    press(first);
    // Pressed again with the focus in it: no focus comes, and none is waited for.
    press(first);
    expect(screen.queryByTestId('itable-formula-bar')).toBeNull();

    act(() => second.focus());
    expect(screen.getByTestId('itable-cellref')).toHaveTextContent('B1');
  });

  it('leaves the focus from the keyboard selecting the cell after a press that gave none', async () => {
    render(<InteractiveTableBlock table={TABLE} pageId="page-nocny2" />);

    // A press can end without the focus, as a finger that goes on to scroll does.
    fireEvent.mouseDown(screen.getByTestId('itable-cell-0-0'));
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));

    act(() => screen.getByTestId('itable-cell-0-1').focus());
    expect(screen.getByTestId('itable-cellref')).toHaveTextContent('B1');
  });
});
