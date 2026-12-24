import { act, fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react';
import { useEffect, useLayoutEffect, useState, type ReactElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcCallError, type PageProperty, type RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { flushActiveEdits } from './draftFlush';
import { detectInlineRichBlock } from './InlineRichBlock';
import { lastToasts } from './ipcToastLog';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { FrontmatterEditor, TypedPropertyRow } from './TypedPropertyRow';
import { useTypedField } from './typedField';

// Another program (Syncthing, an editor) changes a note while a field of it is open: a table
// cell, the formula bar, a property's value or key. A field nothing was typed into writes nothing,
// and what is typed goes with the value it was typed over.

/**
 * A field that gets another value (`ui(true)`), and what happens in the first moments after that
 * render: a parent's effects run after its children's, in the same pass, before any other render.
 */
function Harness({
  ui,
  changed,
  beforeEffects,
  atOnce,
}: {
  ui: (changed: boolean) => ReactElement;
  changed: boolean;
  /** Before the passive effects of that render. */
  beforeEffects?: () => void;
  /** Right after them. */
  atOnce?: (close: () => void) => void;
}) {
  const [open, setOpen] = useState(true);
  useLayoutEffect(() => {
    if (changed) beforeEffects?.();
  }, [changed, beforeEffects]);
  useEffect(() => {
    if (changed) atOnce?.(() => setOpen(false));
  }, [changed, atOnce]);
  return open ? ui(changed) : null;
}

type When = 'beforeEffects' | 'atOnce' | 'later';
const WHEN: When[] = ['beforeEffects', 'atOnce', 'later'];

/** Renders `ui`, runs `open` on it, gives it the other value and runs `then` at the moment `when`. */
async function changeUnder(
  ui: (changed: boolean) => ReactElement,
  open: () => void,
  when: When,
  then: (close: () => void) => void,
) {
  let closeLater = () => {};
  const moments =
    when === 'later'
      ? { atOnce: (close: () => void) => void (closeLater = close) }
      : { [when]: when === 'atOnce' ? then : () => then(() => {}) };
  const { rerender } = render(<Harness ui={ui} changed={false} {...moments} />);
  open();
  await act(async () => rerender(<Harness ui={ui} changed {...moments} />));
  if (when === 'later') await act(async () => then(closeLater));
}

const toasts = () => useAppStore.getState().toasts.map((toast) => toast.message);
const conflict = () =>
  new RpcCallError('changed', 'conflict', { pageId: 'Żółw.md', currentContent: '' });

beforeEach(() => {
  useAppStore.setState({ toasts: [], language: 'en' });
});
afterEach(() => {
  vi.restoreAllMocks();
});

function tableOf(headers: string[], ...rows: string[][]): RichTableBlock {
  return {
    index: 0,
    startLine: 0,
    headers,
    alignments: headers.map(() => 'left'),
    rows,
    evaluatedCells: rows.map((row) => row.map((value) => ({ value, isFormula: false }))),
    hasFormulas: false,
  };
}

const HEAD = ['Rzecz', 'Ile'];
const SHOWN = tableOf(HEAD, ['Kawa', '12'], ['Żółty ser', '5']);
const CELL_CHANGED = tableOf(HEAD, ['Kawa', '20'], ['Żółty ser', '5']);
const ROW_ABOVE = tableOf(HEAD, ['Źdźbło', '1'], ['Kawa', '12'], ['Żółty ser', '5']);

describe('a table another program changes', () => {
  let mutateTable: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    mutateTable = vi.fn().mockResolvedValue({});
    useAppStore.setState({ mutateTable });
  });

  const tableUi = (after: RichTableBlock) => (changed: boolean) => (
    <InteractiveTableBlock table={changed ? after : SHOWN} pageId="Żółw.md" />
  );
  const cellInput = () => screen.getByTestId('itable-cell-input');
  const formula = () => screen.getByTestId('itable-formula-input');
  const openCell = () => fireEvent.click(screen.getByTestId('itable-cell-0-1'));
  const openFormula = () => {
    openCell();
    act(() => formula().focus());
  };
  const cellWrites = () => mutateTable.mock.calls.map(([, , op]) => op).filter((op) => op.type === 'setCell');

  const leaving: Array<[string, () => void, (close: () => void) => void]> = [
    ['cell, blur', openCell, () => fireEvent.blur(cellInput())],
    ['cell, Tab', openCell, () => fireEvent.keyDown(cellInput(), { key: 'Tab' })],
    ['cell, Enter', openCell, () => fireEvent.keyDown(cellInput(), { key: 'Enter' })],
    ['cell, view closed', openCell, (close) => close()],
    ['cell, quit', openCell, () => void flushActiveEdits()],
    ['formula bar, blur', openFormula, () => fireEvent.blur(formula())],
    ['formula bar, Enter', openFormula, () => fireEvent.keyDown(formula(), { key: 'Enter' })],
    ['formula bar, view closed', openFormula, (close) => close()],
  ];

  it.each(
    leaving.flatMap(([name, open, leave]) =>
      WHEN.flatMap((when) =>
        (['cell changed', 'row above'] as const).map((what) => [name, what, when, open, leave] as const),
      ),
    ),
  )('writes nothing when nothing was typed (%s; %s; %s)', async (_name, what, when, open, leave) => {
    const after = what === 'row above' ? ROW_ABOVE : CELL_CHANGED;
    await changeUnder(tableUi(after), open, when, leave);
    expect(cellWrites()).toEqual([]);
  });

  it.each(leaving)(
    'gives what was typed with the table it was typed in, once (%s)',
    async (_name, open, leave) => {
      const type = () => {
        open();
        const input = screen.queryByTestId('itable-cell-input') ?? formula();
        fireEvent.change(input, { target: { value: '15' } });
      };
      await changeUnder(tableUi(ROW_ABOVE), type, 'later', leave);
      expect(cellWrites()).toEqual([
        {
          type: 'setCell',
          row: 0,
          col: 1,
          value: '15',
          base: { headers: HEAD, rows: SHOWN.rows },
        },
      ]);
      expect(mutateTable.mock.calls[0]!.slice(0, 2)).toEqual(['Żółw.md', 0]);
    },
  );

  it.each(WHEN)('follows its cell while nothing is typed (%s)', async (when) => {
    await changeUnder(tableUi(CELL_CHANGED), openCell, when, () => {
      expect(cellInput()).toHaveValue('20');
      fireEvent.change(cellInput(), { target: { value: '201' } });
    });
    fireEvent.blur(cellInput());
    expect(cellWrites()).toMatchObject([{ row: 0, value: '201', base: { rows: CELL_CHANGED.rows } }]);
  });

  it.each(WHEN)('stays with the row it was opened on when that row moves (%s)', async (when) => {
    await changeUnder(tableUi(ROW_ABOVE), openCell, when, () => {
      // Not the "1" of the row that is at its place now.
      expect(cellInput()).toHaveValue('12');
      fireEvent.change(cellInput(), { target: { value: '125' } });
    });
    fireEvent.blur(cellInput());
    expect(cellWrites()).toMatchObject([{ row: 0, value: '125', base: { rows: SHOWN.rows } }]);
  });

  it('says that the typed text is in a row of its own', async () => {
    mutateTable.mockResolvedValue({ draftKeptBeside: true });
    render(tableUi(SHOWN)(false));
    openCell();
    fireEvent.change(cellInput(), { target: { value: '15' } });
    await act(async () => fireEvent.blur(cellInput()));
    expect(toasts()).toEqual([
      'This table changed in the file while you were typing in it. What you typed is in a row of its own.',
    ]);
  });

  it.each([
    [
      conflict(),
      '“Ile” changed in the file while you were typing, and stays as it is there. Your text: źdźbło',
    ],
    [
      new RpcCallError('disk full', 'io_error'),
      'Could not save your text in “Ile” (źdźbło): disk full',
    ],
  ])('shows the typed text when it could not be written (%s)', async (err, message) => {
    mutateTable.mockRejectedValue(err);
    render(tableUi(SHOWN)(false));
    openCell();
    fireEvent.change(cellInput(), { target: { value: 'źdźbło' } });
    await act(async () => fireEvent.blur(cellInput()));
    expect(toasts()).toEqual([message]);
  });

  it('says that a row could not be added', async () => {
    mutateTable.mockRejectedValue(new RpcCallError('disk full', 'io_error'));
    render(tableUi(SHOWN)(false));
    await act(async () => fireEvent.click(screen.getByTestId('itable-add-row')));
    expect(toasts()).toEqual(['Could not change the table: disk full']);
  });

  it('keeps what Enter in the last row wrote, and goes on in the new row', async () => {
    let shown = SHOWN;
    const view = render(<InteractiveTableBlock table={shown} pageId="Żółw.md" />);
    // The shell's part: the table as it is after each call.
    mutateTable.mockImplementation(async (_page, _index, op) => {
      const rows = shown.rows.map((row) => [...row]);
      if (op.type === 'setCell') rows[op.row]![op.col] = op.value;
      if (op.type === 'addRow') rows.push(['', '']);
      shown = tableOf(HEAD, ...rows);
      view.rerender(<InteractiveTableBlock table={shown} pageId="Żółw.md" />);
      return {};
    });
    fireEvent.click(screen.getByTestId('itable-cell-1-1'));
    fireEvent.change(cellInput(), { target: { value: '7' } });
    fireEvent.keyDown(cellInput(), { key: 'Enter' });
    await waitFor(() => expect(screen.getByTestId('itable-cellref')).toHaveTextContent('B3'));
    expect(cellInput()).toHaveValue('');
    await act(async () => fireEvent.blur(cellInput()));
    expect(shown.rows).toEqual([['Kawa', '12'], ['Żółty ser', '7'], ['', '']]);
  });

  describe('when the row typed in goes away without a blur', () => {
    const THREE = tableOf(HEAD, ['Kawa', '12'], ['Ser', '5'], ['Masło', '3']);
    const ui = (table: RichTableBlock) => <InteractiveTableBlock table={table} pageId="Żółw.md" />;
    const typed = (row: number, value: string, table: RichTableBlock) => ({
      type: 'setCell',
      row,
      col: 1,
      value,
      base: { headers: HEAD, rows: table.rows },
    });

    it('gives the text over at once when the row is removed, and the next cell its own', async () => {
      const after = tableOf(HEAD, ['Kawa', '12'], ['Ser', '5']);
      const { rerender } = render(ui(THREE));
      fireEvent.click(screen.getByTestId('itable-cell-2-1'));
      fireEvent.change(cellInput(), { target: { value: '8' } });
      await act(async () => rerender(ui(after)));
      expect(cellWrites()).toEqual([typed(2, '8', THREE)]);
      expect(screen.queryByTestId('itable-formula-bar')).toBeNull();

      fireEvent.click(screen.getByTestId('itable-cell-0-1'));
      fireEvent.change(cellInput(), { target: { value: '129' } });
      expect(cellInput()).toHaveValue('129');
      await act(async () => fireEvent.blur(cellInput()));
      expect(cellWrites()).toEqual([typed(2, '8', THREE), typed(0, '129', after)]);
    });

    it('gives the text over at once when a filter hides the changed row', async () => {
      const { rerender } = render(ui(THREE));
      fireEvent.click(screen.getByTestId('itable-col-menu-0'));
      fireEvent.change(screen.getByTestId('itable-filter-input'), { target: { value: 'ma' } });
      fireEvent.keyDown(screen.getByTestId('itable-filter-input'), { key: 'Escape' });
      fireEvent.click(screen.getByTestId('itable-cell-2-1'));
      fireEvent.change(cellInput(), { target: { value: '8' } });
      expect(cellWrites()).toEqual([]);
      await act(async () =>
        rerender(ui(tableOf(HEAD, ['Kawa', '12'], ['Ser', '5'], ['Olej', '3']))),
      );
      expect(cellWrites()).toEqual([typed(2, '8', THREE)]);
    });

    it('gives the text over when a click outside clears the selection', async () => {
      render(ui(THREE));
      fireEvent.click(screen.getByTestId('itable-cell-2-1'));
      fireEvent.change(cellInput(), { target: { value: '8' } });
      await act(async () => fireEvent.click(document.body));
      expect(cellWrites()).toEqual([typed(2, '8', THREE)]);
    });
  });

  it('makes what is typed right after Enter in the formula bar from the text just sent', async () => {
    let answer: (() => void) | undefined;
    mutateTable.mockReturnValue(new Promise((resolve) => (answer = () => resolve({}))));
    const { rerender } = render(<InteractiveTableBlock table={SHOWN} pageId="Żółw.md" />);
    openFormula();
    fireEvent.change(formula(), { target: { value: '15' } });
    fireEvent.keyDown(formula(), { key: 'Enter' });
    expect(formula()).toHaveValue('15');
    fireEvent.change(formula(), { target: { value: '157' } });
    const written = [['Kawa', '15'], SHOWN.rows[1]];
    rerender(<InteractiveTableBlock table={tableOf(HEAD, ...(written as string[][]))} pageId="Żółw.md" />);
    await act(async () => answer!());
    expect(formula()).toHaveValue('157');
    await act(async () => fireEvent.blur(formula()));
    expect(cellWrites().map((op) => [op.value, op.base.rows])).toEqual([
      ['15', SHOWN.rows],
      ['157', written],
    ]);
  });

  it('opens the formula bar on the table that came back when Enter kept both rows', async () => {
    const back = tableOf(HEAD, ['Kawa', '20'], ['Kawa', '15'], ['Żółty ser', '5']);
    const view = render(<InteractiveTableBlock table={SHOWN} pageId="Żółw.md" />);
    mutateTable.mockImplementation(async () => {
      view.rerender(<InteractiveTableBlock table={back} pageId="Żółw.md" />);
      return { draftKeptBeside: true };
    });
    openFormula();
    fireEvent.change(formula(), { target: { value: '15' } });
    fireEvent.keyDown(formula(), { key: 'Enter' });
    await waitFor(() => expect(formula()).toHaveValue('20'));
    fireEvent.change(formula(), { target: { value: '21' } });
    await act(async () => fireEvent.blur(formula()));
    expect(cellWrites()[1]).toMatchObject({ row: 0, value: '21', base: { rows: back.rows } });
  });

  it('shows the note\'s own value again when the cell could not be written', async () => {
    mutateTable.mockRejectedValue(new RpcCallError('disk full', 'io_error'));
    render(tableUi(SHOWN)(false));
    openFormula();
    fireEvent.change(formula(), { target: { value: '15' } });
    fireEvent.keyDown(formula(), { key: 'Enter' });
    await waitFor(() => expect(formula()).toHaveValue('12'));
  });

  it('reads an escaped pipe as the shell does, also to tell two tables apart', () => {
    const one = tableOf(HEAD, ['[[Kawa|kawa]]', '1']);
    const two = { ...tableOf(HEAD, ['[[Ser|ser]]', '2 | 3']), index: 1 };
    const text = '| Rzecz | Ile |\n| --- | --- |\n| [[Ser\\|ser]] | 2 \\| 3 |';
    expect(detectInlineRichBlock(text, null)?.tableBlock?.rows).toEqual(two.rows);
    expect(detectInlineRichBlock(text, { tables: [one, two] } as never, 0)?.tableBlock).toBe(two);
  });

  it('takes the table of the block for its own among tables with the same header', () => {
    const first = SHOWN;
    const second = { ...CELL_CHANGED, index: 1 };
    const richBlocks = { tables: [first, second] } as never;
    const text = (table: RichTableBlock) =>
      [table.headers, ['---', '---'], ...table.rows].map((row) => `| ${row.join(' | ')} |`).join('\n');
    expect(detectInlineRichBlock(text(second), richBlocks, 1)?.tableBlock).toBe(second);
    expect(detectInlineRichBlock(text(first), richBlocks, 0)?.tableBlock).toBe(first);
    // A table outside the outline's blocks above them moves the places.
    expect(detectInlineRichBlock(text(second), richBlocks, 0)?.tableBlock).toBe(second);
  });
});

describe('a property another program changes', () => {
  const OLD: PageProperty = { key: 'stan', value: 'otwarte' };
  const NEW: PageProperty = { key: 'stan', value: 'zamknięte — żółw' };
  let onSave: ReturnType<typeof vi.fn>;
  let onRenameKey: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    onSave = vi.fn().mockResolvedValue(undefined);
    onRenameKey = vi.fn().mockResolvedValue(undefined);
  });

  const rowUi =
    (before: PageProperty = OLD, after: PageProperty = NEW) =>
    (changed: boolean) => (
      <TypedPropertyRow
        pageId="Żółw.md"
        property={changed ? after : before}
        onSave={onSave}
        onRenameKey={onRenameKey}
        onDelete={vi.fn()}
      />
    );
  const value = () => screen.getByTestId('typed-prop-input-stan');
  const key = () => screen.getByLabelText('Rename stan');
  const openValue = () => fireEvent.click(value());
  const openKey = () => fireEvent.doubleClick(screen.getByTestId('typed-prop-key-stan'));

  const leaving: Array<[string, () => void, (close: () => void) => void]> = [
    ['value, blur', openValue, () => fireEvent.blur(value())],
    ['value, Enter', openValue, () => fireEvent.submit(value().closest('form')!)],
    ['value, view closed', openValue, (close) => close()],
    ['value, quit', openValue, () => void flushActiveEdits()],
    ['key, blur', openKey, () => fireEvent.blur(key())],
    ['key, Enter', openKey, () => fireEvent.keyDown(key(), { key: 'Enter' })],
    ['key, view closed', openKey, (close) => close()],
  ];

  it.each(leaving.flatMap(([name, open, leave]) => WHEN.map((when) => [name, when, open, leave] as const)))(
    'writes nothing when nothing was typed (%s; %s)',
    async (_name, when, open, leave) => {
      await changeUnder(rowUi(), open, when, leave);
      expect(onSave).not.toHaveBeenCalled();
      expect(onRenameKey).not.toHaveBeenCalled();
    },
  );

  it.each(leaving)('hands over what was typed, once (%s)', async (name, open, leave) => {
    const isKey = name.startsWith('key');
    await changeUnder(
      rowUi(),
      () => {
        open();
        fireEvent.change(isKey ? key() : value(), { target: { value: 'świeże' } });
      },
      'later',
      leave,
    );
    if (isKey) {
      // The value goes over as it is now, not as it was when the key was opened.
      expect(onRenameKey.mock.calls).toEqual([['stan', 'świeże', NEW.value, 'text', NEW.value]]);
    } else {
      expect(onSave.mock.calls).toEqual([['stan', 'świeże', 'text', OLD.value]]);
    }
  });

  it('gives the text over when the property gets another type, and shows that one', async () => {
    const done = (value: string, valueType?: string): PageProperty => ({ key: 'stan', value, valueType });
    const { rerender } = render(rowUi(done('czeka'))(false));
    openValue();
    fireEvent.change(value(), { target: { value: 'później' } });
    await act(async () => rerender(rowUi(done('true', 'checkbox'))(false)));
    expect(onSave.mock.calls).toEqual([['stan', 'później', 'text', 'czeka']]);
    const toggle = screen.getByTestId('typed-prop-switch-stan');
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    await act(async () => fireEvent.click(toggle));
    expect(onSave.mock.lastCall).toEqual(['stan', 'false', 'checkbox', 'true']);
  });

  it('says that a name is taken', async () => {
    onRenameKey.mockRejectedValue(new RpcCallError('taken', 'exists'));
    render(rowUi()(false));
    openKey();
    fireEvent.change(key(), { target: { value: 'autor' } });
    await act(async () => fireEvent.blur(key()));
    expect(toasts()).toEqual([
      '“stan” was not renamed: the page already has a property with the new name.',
    ]);
  });

  it('shows the typed value when the note kept its own', async () => {
    onSave.mockRejectedValue(conflict());
    render(rowUi()(false));
    openValue();
    fireEvent.change(value(), { target: { value: 'świeże' } });
    await act(async () => fireEvent.blur(value()));
    expect(value()).toHaveTextContent('otwarte');
    expect(toasts()).toEqual([
      '“stan” changed in the file while you were typing, and stays as it is there. Your text: świeże',
    ]);
  });

  it('keeps a number that is not one in the field, and names it when the view is closed', async () => {
    const number: PageProperty = { key: 'stan', value: '1', valueType: 'number' };
    const view = render(rowUi(number)(false));
    openValue();
    fireEvent.change(value(), { target: { value: 'dużo' } });
    fireEvent.blur(value());
    expect(value()).toHaveValue('dużo');
    await act(async () => view.unmount());
    expect(onSave).not.toHaveBeenCalled();
    expect(toasts()).toEqual([expect.stringContaining('“stan” (dużo)')]);
  });

  it.each(WHEN)('adds a tag to the list as it is now (%s)', async (when) => {
    const tags = (list: string): PageProperty => ({ key: 'stan', value: list, valueType: 'list' });
    await changeUnder(rowUi(tags('dom'), tags('dom, łąka')), () => {}, when, () => {
      const input = screen.getByTestId('typed-prop-chip-input-stan');
      fireEvent.change(input, { target: { value: 'żuraw' } });
    });
    await act(async () =>
      fireEvent.keyDown(screen.getByTestId('typed-prop-chip-input-stan'), { key: 'Enter' }),
    );
    expect(onSave.mock.calls).toEqual([['stan', 'dom, łąka, żuraw', 'list', 'dom, łąka']]);
  });

  it('builds the second of two quick changes on the first', async () => {
    onSave.mockReturnValue(new Promise(() => {}));
    render(rowUi({ key: 'stan', value: 'dom', valueType: 'list' })(false));
    const input = screen.getByTestId('typed-prop-chip-input-stan');
    for (const item of ['łąka', 'żuraw']) {
      fireEvent.change(input, { target: { value: item } });
      await act(async () => fireEvent.keyDown(input, { key: 'Enter' }));
    }
    expect(onSave.mock.calls).toEqual([
      ['stan', 'dom, łąka', 'list', 'dom'],
      ['stan', 'dom, łąka, żuraw', 'list', 'dom, łąka'],
    ]);
  });
});

describe('the front matter as YAML', () => {
  const note = (yaml: string) => `---\n${yaml}\n---\n- blok\n`;
  const editor = () => screen.getByTestId('properties-frontmatter-editor');

  it('keeps what is typed when the note changes, and applies it to the note it was typed over', async () => {
    const onApplyContent = vi.fn().mockResolvedValue(undefined);
    const ui = (content: string) => (
      <FrontmatterEditor pageId="Żółw.md" content={content} onApplyContent={onApplyContent} />
    );
    const { rerender } = render(ui(note('stan: otwarte')));
    fireEvent.change(editor(), { target: { value: 'stan: świeże' } });
    rerender(ui(note('stan: otwarte\nkolor: żółty')));
    expect(editor()).toHaveValue('stan: świeże');
    await act(async () => fireEvent.click(screen.getByTestId('properties-frontmatter-apply')));
    expect(onApplyContent.mock.calls).toEqual([[note('stan: świeże'), note('stan: otwarte')]]);
    // Applied: the field shows the note's own front matter again.
    expect(editor()).toHaveValue('stan: otwarte\nkolor: żółty');
  });

  it.each([
    ['the view is closed', (close: () => void) => close()],
    ['the app quits or locks', () => void flushActiveEdits()],
  ])('hands over what is typed once when %s', async (_name, leave) => {
    const onApplyContent = vi.fn().mockResolvedValue(undefined);
    const view = render(
      <FrontmatterEditor
        pageId="Żółw.md"
        content={note('stan: otwarte')}
        onApplyContent={onApplyContent}
      />,
    );
    fireEvent.change(editor(), { target: { value: 'stan: świeże' } });
    await act(async () => leave(view.unmount));
    view.unmount();
    expect(onApplyContent.mock.calls).toEqual([[note('stan: świeże'), note('stan: otwarte')]]);
  });

  it('never writes text that is not YAML, and says so when the view is closed', async () => {
    const onApplyContent = vi.fn();
    const view = render(
      <FrontmatterEditor
        pageId="Żółw.md"
        content={note('stan: otwarte')}
        onApplyContent={onApplyContent}
      />,
    );
    fireEvent.change(editor(), { target: { value: 'żółw bez klucza' } });
    await act(async () => view.unmount());
    expect(onApplyContent).not.toHaveBeenCalled();
    expect(toasts()).toEqual([expect.stringContaining('(żółw bez klucza)')]);
  });

  it('keeps the text and says why when it could not be written', async () => {
    render(
      <FrontmatterEditor
        pageId="Żółw.md"
        content={note('stan: otwarte')}
        onApplyContent={vi.fn().mockRejectedValue(new Error('disk full'))}
      />,
    );
    fireEvent.change(editor(), { target: { value: 'stan: świeże' } });
    await act(async () => fireEvent.click(screen.getByTestId('properties-frontmatter-apply')));
    expect(editor()).toHaveValue('stan: świeże');
    expect(screen.getByRole('alert')).toHaveTextContent('disk full');
  });
});

describe('the front matter as YAML while it is being saved', () => {
  const note = (yaml: string) => `---\n${yaml}\n---\n- blok\n`;
  const editor = () => screen.getByTestId('properties-frontmatter-editor');
  const type = (value: string) => fireEvent.change(editor(), { target: { value } });
  const apply = () => fireEvent.click(screen.getByTestId('properties-frontmatter-apply'));

  /** An editor over a note whose saves are answered by the test, in turn. */
  function openHeld() {
    let shown = note('stan: otwarte');
    const answers: Array<(err?: Error) => Promise<void>> = [];
    const onApplyContent = vi.fn(
      (next: string) =>
        new Promise<void>((resolve, reject) => {
          answers.push((err) =>
            act(async () => {
              if (err) return reject(err);
              shown = next;
              if (screen.queryByTestId('properties-frontmatter-editor')) view.rerender(ui());
              resolve();
            }),
          );
        }),
    );
    const ui = () => (
      <FrontmatterEditor pageId="Żółw.md" content={shown} onApplyContent={onApplyContent} />
    );
    const view = render(ui());
    return { view, onApplyContent, answer: (nth: number, err?: Error) => answers[nth]!(err) };
  }

  it('keeps what is typed until the answer, made from the text just sent', async () => {
    const { onApplyContent, answer } = openHeld();
    type('stan: świeże');
    apply();
    expect(editor()).toHaveValue('stan: świeże');
    type('stan: świeże\nkolor: żółty');
    await answer(0);
    expect(editor()).toHaveValue('stan: świeże\nkolor: żółty');
    // The newer text is not written yet, so nothing says so.
    expect(screen.queryByTestId('properties-frontmatter-status')).toBeNull();
    await act(async () => apply());
    expect(onApplyContent.mock.lastCall).toEqual([
      note('stan: świeże\nkolor: żółty'),
      note('stan: świeże'),
    ]);
  });

  it('gives the text over once when the editor goes away before the answer', async () => {
    const { view, onApplyContent, answer } = openHeld();
    type('stan: świeże');
    apply();
    view.unmount();
    await answer(0);
    expect(onApplyContent.mock.calls).toEqual([[note('stan: świeże'), note('stan: otwarte')]]);
    expect(toasts()).toEqual([]);
  });

  it('says the text when the editor is gone and the save fails', async () => {
    const { view, answer } = openHeld();
    type('stan: świeże');
    apply();
    view.unmount();
    await answer(0, new Error('disk full'));
    expect(toasts()).toEqual([expect.stringMatching(/\(stan: świeże\): disk full$/)]);
  });

  it('gives the text back when the save fails, with the note it was typed over', async () => {
    const { onApplyContent, answer } = openHeld();
    type('stan: świeże');
    apply();
    await answer(0, new Error('disk full'));
    expect(editor()).toHaveValue('stan: świeże');
    expect(screen.getByRole('alert')).toHaveTextContent('disk full');
    apply();
    expect(onApplyContent.mock.lastCall).toEqual([note('stan: świeże'), note('stan: otwarte')]);
    await answer(1);
    expect(screen.getByRole('status')).toBeInTheDocument();
  });

  it('keeps the newer text when the save fails, and makes it from the note as it is', async () => {
    const { onApplyContent, answer } = openHeld();
    type('stan: świeże');
    apply();
    type('stan: świeże\nkolor: żółty');
    await answer(0, new Error('disk full'));
    expect(editor()).toHaveValue('stan: świeże\nkolor: żółty');
    await act(async () => apply());
    expect(onApplyContent.mock.lastCall).toEqual([
      note('stan: świeże\nkolor: żółty'),
      note('stan: otwarte'),
    ]);
  });

  it.each([
    ['fails', new Error('disk full'), 'stan: otwarte'],
    ['lands', undefined, 'stan: świeże'],
  ])('saves the newer text of a closed editor after the first save %s', async (_name, err, base) => {
    const { view, onApplyContent, answer } = openHeld();
    type('stan: świeże');
    apply();
    type('stan: świeże\nkolor: żółty');
    await act(async () => view.unmount());
    expect(onApplyContent).toHaveBeenCalledTimes(1);
    await answer(0, err);
    expect(onApplyContent.mock.lastCall).toEqual([note('stan: świeże\nkolor: żółty'), note(base)]);
    await answer(1);
    // The first text is in the newer one, which is written: nothing was lost, nothing is said.
    expect(toasts()).toEqual([]);
  });

  it('says only the newer text of a closed editor when neither save went through', async () => {
    const { view, answer } = openHeld();
    type('stan: świeże');
    apply();
    type('stan: świeże\nkolor: żółty');
    await act(async () => view.unmount());
    await answer(0, new Error('disk full'));
    await answer(1, new Error('disk full'));
    expect(toasts()).toEqual([expect.stringMatching(/\(stan: świeże\s+kolor: żółty\): disk full$/)]);
  });
});

describe('useTypedField', () => {
  it('hands over what waits from one field before another is typed into', () => {
    const handOver = vi.fn();
    const { result } = renderHook(() =>
      useTypedField<number>({
        pageId: 'Żółw.md',
        shown: 'B1',
        handOver,
        keep: () => null,
        isInNote: () => false,
      }),
    );
    act(() => {
      result.current.type('ósm', 3);
      result.current.type('ósma', 4);
      result.current.type('dwunasta', 12, 'B2');
    });
    // Its own base, the one of its first key.
    const handed = handOver.mock.calls.map(([typed]) => typed as unknown);
    expect(handed).toEqual([{ text: 'ósma', base: 3, field: 'B1', secret: false }]);
  });
});

describe('a text that was not written', () => {
  const state = useAppStore.getState;
  const say = async (texts: string[], pageId = 'Żółw.md') => {
    function Row({ name }: { name: string }) {
      return (
        <TypedPropertyRow
          pageId={pageId}
          property={{ key: name, value: '' }}
          onSave={vi.fn().mockRejectedValue(new RpcCallError('locked', 'note_locked'))}
          onDelete={vi.fn()}
        />
      );
    }
    const view = render(
      <>
        {texts.map((text) => (
          <Row key={text} name={`pole ${text}`} />
        ))}
      </>,
    );
    for (const text of texts) {
      fireEvent.click(screen.getByTestId(`typed-prop-input-pole ${text}`));
      fireEvent.change(screen.getByTestId(`typed-prop-input-pole ${text}`), { target: { value: text } });
    }
    return view;
  };

  it('stays until it is closed, each on its own, with "Copy"', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal('navigator', Object.assign(Object.create(navigator), { clipboard: { writeText } }));
    const texts = ['jeden', 'dwa', 'trzy', 'cztery'];
    const view = await say(texts);
    await act(async () => view.unmount());
    for (let i = 0; i < 5; i += 1) state().pushToast({ id: `zwykły-${i}`, message: `Zwykły ${i}` });
    for (const text of texts) {
      expect(toasts().filter((message) => message.includes(`(${text})`))).toHaveLength(1);
    }
    // Routine ones still give way to each other.
    expect(toasts().filter((message) => message.startsWith('Zwykły'))).toEqual(['Zwykły 4']);
    const toast = state().toasts.find((item) => item.message.includes('(dwa)'))!;
    expect(toast.actionLabel).toBe('Copy');
    await act(async () => toast.onAction!());
    expect(writeText).toHaveBeenCalledWith('dwa');
    expect(toasts()).toContain('Copied to clipboard');
    vi.unstubAllGlobals();
  });

  it('is not in the message when the note is encrypted, also once the app is locked', async () => {
    const { lockStatus, pagesMeta } = state();
    const NOTE = 'Prywatne/Żółty zeszyt.mdenc';
    useAppStore.setState({ pagesMeta: [{ id: NOTE, encrypted: true } as never] });
    try {
      const view = await say(['tajne 9999'], NOTE);
      useAppStore.setState({ lockStatus: { ...lockStatus, locked: true } });
      await act(async () => view.unmount());
      expect(JSON.stringify(lastToasts(20))).not.toContain('(tajne');
      const [toast] = state().toasts;
      expect(toast!.message).toBe(
        'Your text in “pole tajne 9999” on the page “Żółty zeszyt” was not saved. The page is encrypted, so the text is not shown here.',
      );
      expect(toast!.onAction).toBeUndefined();
    } finally {
      useAppStore.setState({ lockStatus, pagesMeta });
    }
  });
});

describe('a lock', () => {
  const locks: Array<[string, string, () => Promise<unknown>]> = [
    ['of the app', 'lock.lock', () => useAppStore.getState().lockVault()],
    ['of the note', 'encryption.lockNote', () => useAppStore.getState().lockEncryptedNote('Żółw.md')],
    ['in the background', 'lock.activity', () => useAppStore.getState().reportLockActivity('background')],
  ];
  it.each(locks)('waits for what is typed (%s)', async (_name, method, lock) => {
    const { client, lockStatus } = useAppStore.getState();
    const order: string[] = [];
    const call = vi.fn(async (name: string) => {
      order.push(name);
      return { ...lockStatus, locked: true, keyringCount: 0 };
    });
    useAppStore.setState({
      client: { call } as never,
      lockStatus: { ...lockStatus, lockOnBackground: true },
    });
    try {
      const onSave = async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
        order.push('saved');
      };
      render(
        <TypedPropertyRow
          pageId="Żółw.md"
          property={{ key: 'pin', value: '' }}
          onSave={onSave}
          onDelete={vi.fn()}
        />,
      );
      fireEvent.click(screen.getByTestId('typed-prop-input-pin'));
      fireEvent.change(screen.getByTestId('typed-prop-input-pin'), { target: { value: '9999' } });
      await act(async () => {
        await lock();
      });
      expect(order.slice(0, 2)).toEqual(['saved', method]);
    } finally {
      useAppStore.setState({ client, lockStatus });
    }
  });

  it('that is not due yet leaves the typing alone', async () => {
    const { client, lockStatus } = useAppStore.getState();
    const status = {
      ...lockStatus,
      locked: false,
      idleTimeoutMinutes: 5,
      lockOnBackground: false,
      unlocked: true,
    };
    useAppStore.setState({ client: { call: async () => status } as never, lockStatus: status });
    const now = vi.spyOn(Date, 'now').mockReturnValue(1_000_000);
    const onSave = vi.fn();
    try {
      render(
        <TypedPropertyRow
          pageId="Żółw.md"
          property={{ key: 'pin', value: '' }}
          onSave={onSave}
          onDelete={vi.fn()}
        />,
      );
      fireEvent.click(screen.getByTestId('typed-prop-input-pin'));
      fireEvent.change(screen.getByTestId('typed-prop-input-pin'), { target: { value: '9999' } });
      const { reportLockActivity, unlockVault } = useAppStore.getState();
      const after = async (minutes: number, step: () => Promise<unknown>) => {
        now.mockReturnValue(Date.now() + minutes * 60_000);
        await act(async () => void (await step()));
      };
      await after(0, () => reportLockActivity('activity'));
      await after(1, () => reportLockActivity('tick'));
      // Another window in front, and no lock for that.
      await after(1, () => reportLockActivity('background'));
      // The user is here again after more than the idle time: it counts anew.
      await after(9, () => reportLockActivity('foreground'));
      await after(1, () => reportLockActivity('tick'));
      await after(9, () => unlockVault(''));
      await after(1, () => reportLockActivity('tick'));
      expect(onSave).not.toHaveBeenCalled();
      await after(4, () => reportLockActivity('tick'));
      expect(onSave).toHaveBeenCalledTimes(1);
    } finally {
      useAppStore.setState({ client, lockStatus });
    }
  });
});
