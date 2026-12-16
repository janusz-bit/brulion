import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ChatSidePane } from './ChatSidePane';
import { CommandPalette } from './CommandPalette';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { QuickSwitcher } from './QuickSwitcher';

// An Enter that confirms an IME composition (Polish/German dead keys, CJK, Gboard suggestions)
// belongs to the composition: it must not send, commit, execute or open anything. Chromium marks
// it with `isComposing`; WebKit (Safari, WebKitGTK under Tauri on Linux) fires the confirming
// Enter with `keyCode` 229 after `compositionend`, when `isComposing` is already false.
const POLISH = 'Zażółć gęślą jaźń ąćęłńóśźż';

const COMPOSING_ENTERS: Array<[string, Record<string, unknown>]> = [
  ['isComposing', { key: 'Enter', isComposing: true }],
  ['keyCode 229', { key: 'Enter', keyCode: 229 }],
];

beforeEach(async () => {
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
  });
});

describe('ChatSidePane: Enter during an IME composition', () => {
  function renderPane() {
    const sendAgentMessage = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({ sendAgentMessage, activeAiStream: null });
    useAppStore.getState().setChatSidePaneOpen(true);
    render(<ChatSidePane />);
    const input = screen.getByTestId('chat-pane-input');
    fireEvent.change(input, { target: { value: POLISH } });
    return { input, sendAgentMessage };
  }

  it.each(COMPOSING_ENTERS)('does not send on a composing Enter (%s)', (_label, init) => {
    const { input, sendAgentMessage } = renderPane();
    fireEvent.keyDown(input, init);
    expect(sendAgentMessage).not.toHaveBeenCalled();
    expect(input).toHaveValue(POLISH);
  });

  it('does not close the pane on Escape that cancels a composition', () => {
    const { input } = renderPane();
    fireEvent.keyDown(input, { key: 'Escape', isComposing: true });
    expect(useAppStore.getState().chatSidePaneOpen).toBe(true);
  });

  it('still sends Polish text on a plain Enter', async () => {
    const { input, sendAgentMessage } = renderPane();
    await act(async () => {
      fireEvent.keyDown(input, { key: 'Enter', isComposing: false });
    });
    expect(sendAgentMessage).toHaveBeenCalledTimes(1);
    expect(sendAgentMessage).toHaveBeenCalledWith(expect.objectContaining({ message: POLISH }));
  });
});

describe('InteractiveTableBlock: Enter during an IME composition', () => {
  const table: RichTableBlock = {
    index: 0,
    startLine: 0,
    headers: ['Rzecz', 'Opis'],
    alignments: ['left', 'left'],
    rows: [
      ['Jabłko', 'czerwone'],
      ['Gruszka', 'żółta'],
    ],
    evaluatedCells: [
      [
        { value: 'Jabłko', isFormula: false },
        { value: 'czerwone', isFormula: false },
      ],
      [
        { value: 'Gruszka', isFormula: false },
        { value: 'żółta', isFormula: false },
      ],
    ],
    hasFormulas: false,
  };

  function renderTable() {
    const mutateTable = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({ mutateTable });
    render(<InteractiveTableBlock table={table} pageId="page-ime" />);
    fireEvent.click(screen.getByTestId('itable-cell-0-1'));
    return { mutateTable };
  }

  function openCellEditor() {
    const cell = screen.getByTestId('itable-cell-0-1');
    fireEvent.keyDown(cell, { key: 'Enter' });
    const input = cell.querySelector('input');
    expect(input).not.toBeNull();
    fireEvent.change(input!, { target: { value: POLISH } });
    return input!;
  }

  it.each(COMPOSING_ENTERS)(
    'does not commit the cell editor on a composing Enter (%s)',
    async (_label, init) => {
      const { mutateTable } = renderTable();
      const input = openCellEditor();
      await act(async () => {
        fireEvent.keyDown(input, init);
      });
      expect(mutateTable).not.toHaveBeenCalled();
      expect(input).toBeInTheDocument();
      expect(input).toHaveValue(POLISH);
    },
  );

  it('still commits Polish text from the cell editor on a plain Enter', async () => {
    const { mutateTable } = renderTable();
    const input = openCellEditor();
    await act(async () => {
      fireEvent.keyDown(input, { key: 'Enter', isComposing: false });
    });
    expect(mutateTable).toHaveBeenCalledWith('page-ime', 0, {
      type: 'setCell',
      row: 0,
      col: 1,
      value: POLISH,
    });
  });

  it.each(COMPOSING_ENTERS)(
    'does not commit the formula bar on a composing Enter (%s)',
    async (_label, init) => {
      const { mutateTable } = renderTable();
      const input = screen.getByTestId('itable-formula-input');
      fireEvent.change(input, { target: { value: POLISH } });
      await act(async () => {
        fireEvent.keyDown(input, init);
      });
      expect(mutateTable).not.toHaveBeenCalled();
      expect(input).toHaveValue(POLISH);
    },
  );

  it('still commits Polish text from the formula bar on a plain Enter', async () => {
    const { mutateTable } = renderTable();
    const input = screen.getByTestId('itable-formula-input');
    fireEvent.change(input, { target: { value: POLISH } });
    await act(async () => {
      fireEvent.keyDown(input, { key: 'Enter', isComposing: false });
    });
    expect(mutateTable).toHaveBeenCalledWith('page-ime', 0, {
      type: 'setCell',
      row: 0,
      col: 1,
      value: POLISH,
    });
  });
});

describe('CommandPalette: Enter during an IME composition', () => {
  function renderPalette() {
    const runCommand = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({
      runCommand,
      commands: [{ id: 'cmd-ime-pl', title: POLISH, group: 'actions' }],
      recentCommandIds: [],
    });
    act(() => useAppStore.getState().setPaletteOpen(true));
    render(<CommandPalette />);
    const input = screen.getByRole('textbox', { name: /command/i });
    fireEvent.change(input, { target: { value: POLISH } });
    return { input, runCommand };
  }

  it.each(COMPOSING_ENTERS)('does not execute on a composing Enter (%s)', (_label, init) => {
    const { input, runCommand } = renderPalette();
    fireEvent.keyDown(input, init);
    expect(runCommand).not.toHaveBeenCalled();
    expect(useAppStore.getState().paletteOpen).toBe(true);
  });

  it('still executes the Polish-titled command on a plain Enter', () => {
    const { input, runCommand } = renderPalette();
    fireEvent.keyDown(input, { key: 'Enter', isComposing: false });
    expect(runCommand).toHaveBeenCalledWith('cmd-ime-pl', undefined);
  });
});

describe('QuickSwitcher: Enter during an IME composition', () => {
  function renderSwitcher(query: string) {
    const openPage = vi.fn().mockResolvedValue(undefined);
    const createPage = vi.fn().mockResolvedValue(undefined);
    useAppStore.setState({ openPage, createPage });
    act(() => useAppStore.getState().setSwitcherOpen(true));
    render(<QuickSwitcher />);
    const input = screen.getByRole('textbox');
    fireEvent.change(input, { target: { value: query } });
    return { input, openPage, createPage };
  }

  function existingPageTitle() {
    const page = useAppStore.getState().tree?.folders.flatMap((f) => f.pages)[0];
    expect(page).toBeDefined();
    return page!;
  }

  it.each(COMPOSING_ENTERS)(
    'does not create a page on a composing Enter (%s)',
    async (_label, init) => {
      const { input, openPage, createPage } = renderSwitcher(POLISH);
      await act(async () => {
        fireEvent.keyDown(input, init);
      });
      expect(createPage).not.toHaveBeenCalled();
      expect(openPage).not.toHaveBeenCalled();
      expect(useAppStore.getState().switcherOpen).toBe(true);
    },
  );

  it.each(COMPOSING_ENTERS)(
    'does not open the chosen page on a composing Enter (%s)',
    async (_label, init) => {
      const page = existingPageTitle();
      const { input, openPage } = renderSwitcher(page.title);
      await act(async () => {
        fireEvent.keyDown(input, init);
      });
      expect(openPage).not.toHaveBeenCalled();
      expect(useAppStore.getState().switcherOpen).toBe(true);
    },
  );

  it('still creates a Polish-titled page on a plain Enter', async () => {
    const { input, createPage } = renderSwitcher(POLISH);
    await act(async () => {
      fireEvent.keyDown(input, { key: 'Enter', isComposing: false });
    });
    expect(createPage).toHaveBeenCalledTimes(1);
    expect(createPage).toHaveBeenCalledWith(POLISH);
  });

  it('still opens the chosen page on a plain Enter', async () => {
    const page = existingPageTitle();
    const { input, openPage } = renderSwitcher(page.title);
    await act(async () => {
      fireEvent.keyDown(input, { key: 'Enter', isComposing: false });
    });
    expect(openPage).toHaveBeenCalledWith(page.id);
  });
});
