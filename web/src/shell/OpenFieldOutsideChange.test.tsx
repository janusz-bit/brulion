import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useEffect, useLayoutEffect, useState, type ReactElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcCallError, type PageProperty, type RichTableBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { flushActiveEdits } from './draftFlush';
import { detectInlineRichBlock } from './InlineRichBlock';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { FrontmatterEditor, TypedPropertyRow } from './TypedPropertyRow';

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
    [conflict(), 'This changed in the file while you were typing, and stays as it is there. Your text: źdźbło'],
    [new RpcCallError('disk full', 'io_error'), 'Could not save your text (źdźbło): disk full'],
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
      expect(onRenameKey.mock.calls).toEqual([['stan', 'świeże', NEW.value, 'text']]);
    } else {
      expect(onSave.mock.calls).toEqual([['stan', 'świeże', 'text', OLD.value]]);
    }
  });

  it('shows the typed value when the note kept its own', async () => {
    onSave.mockRejectedValue(conflict());
    render(rowUi()(false));
    openValue();
    fireEvent.change(value(), { target: { value: 'świeże' } });
    await act(async () => fireEvent.blur(value()));
    expect(value()).toHaveTextContent('otwarte');
    expect(toasts()).toEqual([
      'This changed in the file while you were typing, and stays as it is there. Your text: stan: świeże',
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
    expect(toasts()).toEqual([expect.stringContaining('stan: dużo')]);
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
      <FrontmatterEditor content={content} onApplyContent={onApplyContent} />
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

  it('keeps the text and says why when it could not be written', async () => {
    render(
      <FrontmatterEditor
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
