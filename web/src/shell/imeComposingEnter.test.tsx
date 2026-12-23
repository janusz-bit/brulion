import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { ChatSidePane } from './ChatSidePane';
import { CommandPalette } from './CommandPalette';
import { FindBar } from './FindBar';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { QuickSwitcher } from './QuickSwitcher';
import { TypedPropertyRow } from './TypedPropertyRow';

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

  it('starts a new line on Enter in the phone shell, where the button sends', async () => {
    const width = window.innerWidth;
    window.innerWidth = 412;
    try {
      // Its line breaks are kept in the sent message (`.agent-msg-user`).
      expect(readStylesheet('app.css')).toMatch(/\n\.agent-msg-user \{[^}]*white-space: pre-wrap;/);
      const { input, sendAgentMessage } = renderPane();
      expect(fireEvent.keyDown(input, { key: 'Enter' })).toBe(true);
      expect(sendAgentMessage).not.toHaveBeenCalled();
      await act(async () => {
        fireEvent.click(screen.getByTestId('chat-send'));
      });
      expect(sendAgentMessage).toHaveBeenCalledTimes(1);
    } finally {
      window.innerWidth = width;
    }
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
      base: { headers: table.headers, rows: table.rows },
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
      base: { headers: table.headers, rows: table.rows },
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

describe('FindBar: Enter during an IME composition', () => {
  function renderBar() {
    const props = {
      onNext: vi.fn(),
      onPrev: vi.fn(),
      onReplaceOne: vi.fn(),
      onReplaceAll: vi.fn(),
      onClose: vi.fn(),
    };
    render(
      <FindBar
        query={POLISH}
        replaceText={POLISH}
        caseSensitive={false}
        useRegex={false}
        wholeWord={false}
        matchCount={3}
        activeMatchIndex={0}
        onChangeQuery={() => {}}
        onChangeReplace={() => {}}
        onToggleCase={() => {}}
        onToggleRegex={() => {}}
        onToggleWholeWord={() => {}}
        {...props}
      />,
    );
    return {
      find: screen.getByTestId('in-file-find-input'),
      replace: screen.getByTestId('in-file-replace-input'),
      ...props,
    };
  }

  it.each(COMPOSING_ENTERS)('find input does not step on a composing Enter (%s)', (_label, init) => {
    const { find, onNext, onPrev } = renderBar();
    fireEvent.keyDown(find, init);
    fireEvent.keyDown(find, { ...init, shiftKey: true });
    expect(onNext).not.toHaveBeenCalled();
    expect(onPrev).not.toHaveBeenCalled();
  });

  it.each(COMPOSING_ENTERS)(
    'replace input does not replace on a composing Enter (%s)',
    (_label, init) => {
      const { replace, onReplaceOne, onReplaceAll } = renderBar();
      fireEvent.keyDown(replace, init);
      fireEvent.keyDown(replace, { ...init, ctrlKey: true });
      expect(onReplaceOne).not.toHaveBeenCalled();
      expect(onReplaceAll).not.toHaveBeenCalled();
    },
  );

  it('does not close the bar on Escape that cancels a composition', () => {
    const { find, replace, onClose } = renderBar();
    fireEvent.keyDown(find, { key: 'Escape', isComposing: true });
    fireEvent.keyDown(replace, { key: 'Escape', keyCode: 229 });
    expect(onClose).not.toHaveBeenCalled();
  });

  it('still steps and replaces on a plain Enter with Polish text', () => {
    const { find, replace, onNext, onPrev, onReplaceOne, onReplaceAll, onClose } = renderBar();
    fireEvent.keyDown(find, { key: 'Enter' });
    fireEvent.keyDown(find, { key: 'Enter', shiftKey: true });
    fireEvent.keyDown(replace, { key: 'Enter' });
    fireEvent.keyDown(replace, { key: 'Enter', ctrlKey: true });
    expect(onNext).toHaveBeenCalledTimes(1);
    expect(onPrev).toHaveBeenCalledTimes(1);
    expect(onReplaceOne).toHaveBeenCalledTimes(1);
    expect(onReplaceAll).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(find, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});

describe('TypedPropertyRow: Enter during an IME composition', () => {
  function renderRow(valueType: 'tags' | 'list') {
    const onSave = vi.fn();
    const onRenameKey = vi.fn();
    render(
      <TypedPropertyRow
        pageId="Żółw.md"
        property={{ key: 'etykiety', value: 'jabłko', valueType }}
        onSave={onSave}
        onRenameKey={onRenameKey}
        onDelete={() => {}}
      />,
    );
    const chipInput = screen.getByTestId('typed-prop-chip-input-etykiety');
    fireEvent.change(chipInput, { target: { value: POLISH } });
    return { chipInput, onSave, onRenameKey };
  }

  function startRename(onRenameKeyHolder: { onRenameKey: ReturnType<typeof vi.fn> }) {
    fireEvent.doubleClick(screen.getByTestId('typed-prop-key-etykiety'));
    const input = screen.getByRole('textbox', { name: /etykiety/ });
    fireEvent.change(input, { target: { value: POLISH } });
    return { input, ...onRenameKeyHolder };
  }

  it.each(COMPOSING_ENTERS)(
    'chip input with suggestions open does not add a chip on a composing Enter (%s)',
    (_label, init) => {
      const { chipInput, onSave } = renderRow('tags');
      expect(screen.getByTestId('typed-prop-suggest')).toBeInTheDocument();
      fireEvent.keyDown(chipInput, init);
      expect(onSave).not.toHaveBeenCalled();
      expect(chipInput).toHaveValue(POLISH);
    },
  );

  it.each(COMPOSING_ENTERS)(
    'chip input without suggestions does not add a chip on a composing Enter (%s)',
    (_label, init) => {
      const { chipInput, onSave } = renderRow('list');
      expect(screen.queryByTestId('typed-prop-suggest')).toBeNull();
      fireEvent.keyDown(chipInput, init);
      fireEvent.keyDown(chipInput, { ...init, key: ',' });
      expect(onSave).not.toHaveBeenCalled();
      expect(chipInput).toHaveValue(POLISH);
    },
  );

  it('chip input keeps its suggestions on Escape that cancels a composition', () => {
    const { chipInput } = renderRow('tags');
    fireEvent.keyDown(chipInput, { key: 'Escape', isComposing: true });
    expect(screen.getByTestId('typed-prop-suggest')).toBeInTheDocument();
  });

  it.each(COMPOSING_ENTERS)(
    'key rename input does not commit on a composing Enter (%s)',
    (_label, init) => {
      const row = renderRow('list');
      const { input, onRenameKey } = startRename(row);
      fireEvent.keyDown(input, init);
      expect(onRenameKey).not.toHaveBeenCalled();
      expect(input).toHaveValue(POLISH);
      fireEvent.keyDown(input, { key: 'Escape', keyCode: 229 });
      expect(input).toBeInTheDocument();
    },
  );

  it('still adds a Polish chip on a plain Enter with suggestions open', () => {
    const tags = renderRow('tags');
    fireEvent.keyDown(tags.chipInput, { key: 'Enter' });
    expect(tags.onSave).toHaveBeenCalledWith('etykiety', `jabłko, ${POLISH}`, 'tags', 'jabłko');
  });

  it('still adds a Polish chip on a plain Enter without suggestions', () => {
    const list = renderRow('list');
    fireEvent.keyDown(list.chipInput, { key: 'Enter' });
    expect(list.onSave).toHaveBeenCalledWith('etykiety', `jabłko, ${POLISH}`, 'list', 'jabłko');
  });

  it('still commits a Polish key rename on a plain Enter', () => {
    const row = renderRow('list');
    const { input, onRenameKey } = startRename(row);
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onRenameKey).toHaveBeenCalledWith('etykiety', POLISH, 'jabłko', 'list', 'jabłko');
  });
});
