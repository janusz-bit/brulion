import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcCallError, type RichTableBlock, type TableOp } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { flushActiveEdits, saveOpenFields } from './draftFlush';
import { InteractiveTableBlock } from './InteractiveTableBlock';
import { FrontmatterEditor, TypedPropertyRow } from './TypedPropertyRow';

const settle = () =>
  act(async () => {
    for (let i = 0; i < 4; i += 1) await new Promise((resolve) => setTimeout(resolve, 5));
  });

/** A value store where every write is held until `answer()` resolves or rejects it. */
function heldNote(initial = 'Kawa') {
  const answers: Array<(err?: Error) => void> = [];
  const note = { value: initial, sent: [] as string[], answer };
  const write = (text: string, base: string | undefined) => {
    note.sent.push(text);
    return new Promise<void>((resolve, reject) => {
      answers.push((err) => {
        if (err) reject(err);
        else if (base !== note.value) reject(new RpcCallError('changed meanwhile', 'conflict'));
        else {
          note.value = text;
          resolve();
        }
      });
    });
  };
  async function answer(err?: Error) {
    const next = answers.shift();
    if (!next) throw new Error('no pending write to answer');
    act(() => next(err));
    await settle();
  }
  return { note, write, pendingCount: () => answers.length };
}

describe('useTypedField & FrontmatterEditor: chained saves and Escape-then-retype during Home', () => {
  beforeEach(() => {
    window.localStorage.clear();
    useAppStore.getState().dispose();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('lock/quit flush waits for the chained second save started by leave() between save #1 and save #2', async () => {
    const { note, write, pendingCount } = heldNote('Kawa');
    render(
      <TypedPropertyRow
        pageId="Żółw.md"
        property={{ key: 'pole', value: 'Kawa', valueType: 'text' }}
        onSave={(_key, value, _type, base) => write(value, base)}
        onDelete={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByTestId('typed-prop-input-pole'));
    const input = screen.getByTestId<HTMLInputElement>('typed-prop-input-pole');
    fireEvent.change(input, { target: { value: 'Żółty tekst 1' } });

    // Home starts save #1.
    act(() => {
      void saveOpenFields();
    });
    expect(note.sent).toEqual(['Żółty tekst 1']);
    expect(pendingCount()).toBe(1);

    // User types more and blurs (leave()) while save #1 is still in flight.
    fireEvent.change(input, { target: { value: 'Żółty tekst 2' } });
    fireEvent.blur(input);

    // Save #1 finishes; chained save #2 starts and is still in flight.
    await note.answer();
    expect(note.sent).toEqual(['Żółty tekst 1', 'Żółty tekst 2']);
    expect(pendingCount()).toBe(1);

    // A lock or quit arrives between save #1 and save #2: it MUST wait for save #2!
    let flushResolved = false;
    let flushPromise!: Promise<void>;
    act(() => {
      flushPromise = Promise.all(flushActiveEdits()).then(() => {
        flushResolved = true;
      });
    });
    await settle();
    expect(flushResolved).toBe(false);

    // Once save #2 finishes, the lock/quit flush resolves with the latest text on disk.
    await note.answer();
    await act(async () => {
      await flushPromise;
    });
    expect(flushResolved).toBe(true);
    expect(note.value).toBe('Żółty tekst 2');
    expect(useAppStore.getState().toasts).toEqual([]);
  });

  it('lock/quit flush waits for FrontmatterEditor Apply chained second save between save #1 and save #2', async () => {
    const noteOf = (yaml: string) => `---\n${yaml}\n---\nTreść\n`;
    const { note, write, pendingCount } = heldNote(noteOf('autor: Jan'));
    render(<FrontmatterEditor pageId="Żółw.md" content={note.value} onApplyContent={write} />);

    const editor = screen.getByTestId<HTMLTextAreaElement>('properties-frontmatter-editor');
    fireEvent.change(editor, { target: { value: 'autor: Adam' } });

    // Home starts save #1.
    act(() => {
      void saveOpenFields();
    });
    expect(note.sent).toEqual([noteOf('autor: Adam')]);
    expect(pendingCount()).toBe(1);

    // User types more and clicks Apply while save #1 is still in flight.
    fireEvent.change(editor, { target: { value: 'autor: Adam Żółw' } });
    fireEvent.click(screen.getByTestId('properties-frontmatter-apply'));

    // Save #1 finishes; Apply's chained save #2 is now in flight.
    await note.answer();
    expect(note.sent).toEqual([noteOf('autor: Adam'), noteOf('autor: Adam Żółw')]);
    expect(pendingCount()).toBe(1);

    // Lock or quit arrives between save #1 and save #2: MUST wait for save #2!
    let flushResolved = false;
    const flushPromise = Promise.all(flushActiveEdits()).then(() => {
      flushResolved = true;
    });
    await settle();
    expect(flushResolved).toBe(false);

    await note.answer();
    await flushPromise;
    expect(flushResolved).toBe(true);
    expect(note.value).toBe(noteOf('autor: Adam Żółw'));
    expect(useAppStore.getState().toasts).toEqual([]);
  });

  it.each([
    ['lands', undefined],
    ['fails', new Error('dysk pełny')],
  ])(
    'Escape after Home and retyping before Home save %s causes no false external-change conflict (property & table cell)',
    async (_outcome, firstErr) => {
      // 1. TypedPropertyRow scalar value: Home -> Escape -> reopen & retype before save #1 answers.
      {
        const { note, write } = heldNote('Kawa');
        render(
          <TypedPropertyRow
            pageId="Żółw.md"
            property={{ key: 'pole', value: 'Kawa', valueType: 'text' }}
            onSave={(_key, value, _type, base) => write(value, base)}
            onDelete={vi.fn()}
          />,
        );

        fireEvent.click(screen.getByTestId('typed-prop-input-pole'));
        let input = screen.getByTestId<HTMLInputElement>('typed-prop-input-pole');
        fireEvent.change(input, { target: { value: 'Żywa kawa' } });
        act(() => {
          void saveOpenFields();
        });
        expect(note.sent).toEqual(['Żywa kawa']);

        // Give up with Escape, then reopen and type anew before Home's save answers.
        fireEvent.keyDown(input, { key: 'Escape' });
        fireEvent.click(screen.getByTestId('typed-prop-input-pole'));
        input = screen.getByTestId<HTMLInputElement>('typed-prop-input-pole');
        fireEvent.change(input, { target: { value: 'Świeża kawa źdźbło' } });

        // Home's save answers, then user leaves the field.
        await note.answer(firstErr);
        fireEvent.blur(input);
        await note.answer();

        expect(note.value).toBe('Świeża kawa źdźbło');
        expect(useAppStore.getState().toasts).toEqual([]);
        cleanup();
        useAppStore.getState().dispose();
      }

      // 2. InteractiveTableBlock cell: Home -> Escape -> reopen & retype -> blur BEFORE save #1 answers.
      {
        const { note, write } = heldNote('Kawa');
        const mutateTable = vi.fn(async (_page: string, _index: number, op: TableOp) => {
          if (op.type === 'setCell') await write(op.value, op.base?.rows[0]![0]);
          return {};
        });
        useAppStore.setState({ mutateTable: mutateTable as never });
        const table: RichTableBlock = {
          index: 0,
          startLine: 0,
          headers: ['Rzecz'],
          alignments: ['left'],
          rows: [['Kawa']],
          evaluatedCells: [[{ value: 'Kawa', isFormula: false }]],
          hasFormulas: false,
        };
        render(<InteractiveTableBlock table={table} pageId="Żółw.md" />);

        fireEvent.click(screen.getByTestId('itable-cell-0-0'));
        let input = screen.getByTestId<HTMLInputElement>('itable-cell-input');
        fireEvent.change(input, { target: { value: 'Żywa kawa' } });
        act(() => {
          void saveOpenFields();
        });
        expect(note.sent).toEqual(['Żywa kawa']);

        fireEvent.keyDown(input, { key: 'Escape' });
        fireEvent.click(screen.getByTestId('itable-cell-0-0'));
        input = screen.getByTestId<HTMLInputElement>('itable-cell-input');
        fireEvent.change(input, { target: { value: 'Świeża kawa źdźbło' } });
        fireEvent.blur(input);

        await note.answer(firstErr);
        await note.answer();

        expect(note.value).toBe('Świeża kawa źdźbło');
        expect(useAppStore.getState().toasts).toEqual([]);
        cleanup();
        useAppStore.getState().dispose();
      }

      // 3. TypedPropertyRow key rename (no optimistic sent state): Home -> Escape -> reopen & retype
      // before save #1 answers. On success, reference comparison in keptOf misses the new base object
      // and leaves the old key as base, causing a conflict!
      {
        const { note, write } = heldNote('stan');
        render(
          <TypedPropertyRow
            pageId="Żółw.md"
            property={{ key: 'stan', value: 'otwarte', valueType: 'text' }}
            onSave={vi.fn()}
            onRenameKey={(oldKey, newKey) => write(newKey, oldKey)}
            onDelete={vi.fn()}
          />,
        );

        fireEvent.doubleClick(screen.getByTestId('typed-prop-key-stan'));
        let input = screen.getByRole<HTMLInputElement>('textbox');
        fireEvent.change(input, { target: { value: 'postęp' } });
        act(() => {
          void saveOpenFields();
        });
        expect(note.sent).toEqual(['postęp']);

        fireEvent.keyDown(input, { key: 'Escape' });
        fireEvent.doubleClick(screen.getByTestId('typed-prop-key-stan'));
        input = screen.getByRole<HTMLInputElement>('textbox');
        fireEvent.change(input, { target: { value: 'postęp prac' } });

        await note.answer(firstErr);
        fireEvent.blur(input);
        await note.answer();

        expect(note.value).toBe('postęp prac');
        expect(useAppStore.getState().toasts).toEqual([]);
      }
    },
  );

  it('still reports a genuine external disk change after Escape + retype during Home', async () => {
    const { note, write } = heldNote('Kawa');
    render(
      <TypedPropertyRow
        pageId="Żółw.md"
        property={{ key: 'pole', value: 'Kawa', valueType: 'text' }}
        onSave={(_key, value, _type, base) => write(value, base)}
        onDelete={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByTestId('typed-prop-input-pole'));
    let input = screen.getByTestId<HTMLInputElement>('typed-prop-input-pole');
    fireEvent.change(input, { target: { value: 'Żywa kawa' } });
    act(() => {
      void saveOpenFields();
    });

    fireEvent.keyDown(input, { key: 'Escape' });
    fireEvent.click(screen.getByTestId('typed-prop-input-pole'));
    input = screen.getByTestId<HTMLInputElement>('typed-prop-input-pole');
    fireEvent.change(input, { target: { value: 'Świeża kawa' } });

    await note.answer();
    // Another program edits the file externally before blur.
    note.value = 'Zmiana z telefonu';
    fireEvent.blur(input);
    await note.answer();

    expect(note.value).toBe('Zmiana z telefonu');
    expect(useAppStore.getState().toasts).toContainEqual(
      expect.objectContaining({
        tone: 'warning',
        message: expect.stringContaining('Świeża kawa') as string,
      }),
    );
  });
});
