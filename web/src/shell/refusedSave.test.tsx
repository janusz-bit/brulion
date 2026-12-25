import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type PageRichBlocksResult,
  type RichBaseBlock,
  type RpcMethodName,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  activeField,
  closeOutliner,
  openBlock,
  openOutliner,
  OutlinerShell,
  PAGE,
  press,
  shown,
  type,
} from '@/test/outlinerShell';
import { BaseBlockRenderer } from '@/views/BasesView';
import { installAndroidRetire } from './androidRetire';
import { flushActiveEdits, saveOpenFields, unsavedTexts } from './draftFlush';
import { detectInlineRichBlock, InlineRichBlock } from './InlineRichBlock';
import { RichPageBlocks } from './RichPageBlocks';

/**
 * A save that the shell refuses is no base for the next one: what is typed on is made from the text
 * the note has. So the next save carries the whole text and lands where it was typed.
 */

const state = useAppStore.getState;
/** What a refused save of a block says: why. */
const told = (refused: boolean) => (refused ? ['outliner-err'] : []);
const toastIds = () => state().toasts.map((toast) => toast.id.replace(/-\d+$/, ''));

describe('a block typed on after a save that was refused', () => {
  afterEach(closeOutliner);

  /** "żółw" typed into the second block, and the app left with Home; the answer waits. */
  async function start(refused: boolean) {
    const app = await openOutliner(['ala', 'mały', 'koń']);
    let left = refused ? 1 : 0;
    app.shell.refuses = ({ type: kind }) => kind === 'updateBlock' && left-- > 0;
    openBlock(1);
    type(' żółw');
    act(() => void saveOpenFields());
    return app.shell;
  }
  /** Another program writes into the second block, and the window does not know of it yet. */
  const changeElsewhere = (shell: OutlinerShell) =>
    shell.base.call('editor.command', {
      pageId: PAGE,
      command: { type: 'updateBlock', blockId: `${PAGE}-b2`, text: 'cudzy' },
    });
  const ways: Array<[string, () => unknown]> = [
    ['Home', () => void saveOpenFields()],
    ['a lock', () => void flushActiveEdits()],
    ['a blur', () => fireEvent.blur(activeField()!)],
    ['Tab', () => press('Tab')],
    ['another block', () => void openBlock(0)],
  ];
  const cases = ways.flatMap(([way, go]) =>
    ['before', 'after'].flatMap((when) => [true, false].map((refused) => ({ way, go, when, refused }))),
  );

  it.each(cases)(
    'is saved by $way $when the answer as one text in its block (refused: $refused)',
    async ({ go, when, refused }) => {
      const shell = await start(refused);
      if (when === 'after') await shell.settle();
      type(' i ryś');
      act(() => void go());
      await shell.settle();
      expect((await shell.note()).map((line) => line.trim())).toEqual(['ala', 'mały żółw i ryś', 'koń']);
      expect(toastIds()).toEqual(told(refused));
    },
  );

  it.each(cases)(
    'saved by $way $when the answer writes over nothing another program wrote meanwhile (refused: $refused)',
    async ({ go, when, refused }) => {
      const shell = await start(refused);
      if (when === 'after') await shell.settle();
      await changeElsewhere(shell);
      type(' i ryś');
      act(() => void go());
      await shell.settle();
      expect((await shell.note()).map((line) => line.trim())).toEqual([
        'ala',
        'cudzy',
        'mały żółw i ryś',
        'koń',
      ]);
      expect(toastIds()).toEqual([...told(refused), 'draft-kept-beside']);
    },
  );

  it.each([
    ['the end of the view', (app: { unmount: () => void }) => app.unmount()],
    ['a blur', () => void fireEvent.blur(activeField()!)],
    ['another block', () => void openBlock(0)],
    ['Home', () => void saveOpenFields()],
  ])('is saved by %s when it is typed back to the first of two that were refused', async (_name, go) => {
    const app = await openOutliner(['ala', 'mały']);
    let left = 2;
    app.shell.refuses = ({ type: kind }) => kind === 'updateBlock' && left-- > 0;
    openBlock(1);
    type(' żółw');
    act(() => void saveOpenFields());
    type('!');
    act(() => void saveOpenFields());
    await app.shell.settle();
    press('Backspace');
    act(() => void go(app));
    await app.shell.settle();
    expect(await app.shell.note()).toEqual(['ala', 'mały żółw']);
  });

  it('is typed back to what it was', async () => {
    const shell = await start(false);
    for (let i = 0; i < ' żółw'.length; i += 1) press('Backspace');
    expect(shown()).toBe('mały|');
    fireEvent.blur(activeField()!);
    await shell.settle();
    expect(await shell.note()).toEqual(['ala', 'mały', 'koń']);
  });

  it('is on the screen, and known as unsaved, while the first save has no answer', async () => {
    const shell = await start(true);
    type(' i ryś');
    act(() => void saveOpenFields());
    await act(async () => {});
    expect(shown()).toBe('mały żółw i ryś|');
    expect(unsavedTexts()).toEqual(['mały żółw i ryś']);
    expect(shell.commands).toHaveLength(1);
    await shell.settle();
  });

  it('is told when its view is closed and the last save is refused too', async () => {
    const app = await openOutliner(['ala', 'mały']);
    app.shell.refuses = ({ type: kind }) => kind === 'updateBlock';
    openBlock(1);
    type(' żółw');
    act(() => void saveOpenFields());
    type('!');
    app.unmount();
    await app.shell.settle();
    expect(app.shell.commands).toMatchObject([
      { text: 'mały żółw', baseText: 'mały' },
      { text: 'mały żółw!', baseText: 'mały' },
    ]);
    expect(state().toasts.at(-1)?.message).toContain('mały żółw!');
  });
});

describe('a cell of a base typed on before its first save is answered', () => {
  afterEach(() => {
    cleanup();
    state().dispose();
  });

  const ROW = 'Projekty/Zażółć.md';
  const cellOf = (text: string) => ({ text, empty: text === '', markdown: text, error: false });
  const base: RichBaseBlock = {
    index: 0,
    startLine: 0,
    title: 'Projekty',
    kind: 'table',
    activeView: 0,
    views: [{ index: 0, name: 'Table', kind: 'table' }],
    columns: [
      { id: 'note.status', label: 'Status', property: 'status', typeName: 'text', editable: true },
    ],
    rows: [{ path: ROW, title: 'Zażółć', cells: [cellOf('Nowe')] }],
    groups: [],
    total: 1,
    limited: false,
  };
  const rich: PageRichBlocksResult = {
    pageId: 'panel.md',
    calcBlocks: [],
    inlineCalcs: [],
    tables: [],
    dataviews: [],
    bases: [base],
    diagrams: [],
    charts: [],
    transclusions: [],
  };
  const source = '```base\nviews:\n  - type: table\n    name: Table\n```';

  /** The saves of the cell; the test answers each. */
  class Cells {
    sent: string[] = [];
    value = 'Nowe';
    answers: Array<(ok: boolean) => void> = [];
    save = (value: string) => {
      this.sent.push(value);
      return new Promise<boolean>((resolve) => {
        this.answers.push((ok) => {
          if (ok) this.value = value;
          resolve(ok);
        });
      });
    };
    async answer(ok: boolean) {
      const pause = () => new Promise((resolve) => setTimeout(resolve, 5));
      await act(async () => {
        await pause();
        this.answers.shift()?.(ok);
        await pause();
      });
    }
    transport(): RpcTransport {
      const mock = createMockTransport({ language: 'en' });
      return {
        ...mock,
        call: (async (method: RpcMethodName, params: { cells: Array<{ value: string }> }) => {
          if (method !== 'bases.saveCells') return mock.call(method, params as never);
          return { results: [{ ok: await this.save(params.cells[0]!.value) }] };
        }) as RpcTransport['call'],
      };
    }
  }

  const views: Array<[string, (cells: Cells) => React.ReactElement]> = [
    [
      'the view of a base',
      (cells) => (
        <BaseBlockRenderer
          block={base}
          onCellsSave={async ([change]) => [await cells.save(change!.value)]}
        />
      ),
    ],
    [
      'a base in a block',
      () => (
        <InlineRichBlock
          block={{ id: 'blk-base', indent: 0, text: source }}
          detected={detectInlineRichBlock(source, rich)!}
          pageId="panel.md"
          onEditSource={vi.fn()}
          onRichBlocksReload={vi.fn()}
        />
      ),
    ],
    [
      'a base below its page',
      () => <RichPageBlocks richBlocks={rich} pageId="panel.md" onRichBlocksReload={vi.fn()} />,
    ],
  ];

  async function openCell(view: (cells: Cells) => React.ReactElement) {
    const cells = new Cells();
    useAppStore.setState({ client: new BrulionClient(cells.transport()) });
    render(view(cells));
    const cell = await screen.findByTestId(`base-cell-${ROW}-note.status`);
    fireEvent.click(within(cell).getByRole('button'));
    const input = screen.getByTestId<HTMLInputElement>('base-cell-input');
    act(() => input.focus());
    const write = (value: string) => fireEvent.change(input, { target: { value } });
    return { cells, input, write };
  }

  const asks: Array<[string, () => unknown]> = [
    ['Home', () => void saveOpenFields()],
    ['a lock', () => void flushActiveEdits()],
  ];
  const cases = views.flatMap(([view, draw]) =>
    asks.flatMap(([ask, save]) => [true, false].map((lands) => ({ view, draw, ask, save, lands }))),
  );

  it.each(cases)('is written whole: $view, saved by $ask (lands: $lands)', async ({ draw, save, lands }) => {
    const { cells, input, write } = await openCell(draw);
    write('W toku');
    act(() => void save());
    write('W toku — żółty');
    fireEvent.blur(input);
    await cells.answer(lands);
    await cells.answer(true);
    expect(cells.value).toBe('W toku — żółty');
    expect(cells.sent).toEqual(['W toku', 'W toku — żółty']);
  });

  it.each(cases.filter(({ lands }) => !lands))(
    'is written also when it is typed back to the text that was refused: $view, saved by $ask',
    async ({ draw, save }) => {
      for (const isLeftFirst of [true, false]) {
        const { cells, input, write } = await openCell(draw);
        write('W toku');
        act(() => void save());
        write('W toku!');
        write('W toku');
        if (isLeftFirst) fireEvent.blur(input);
        await cells.answer(false);
        if (!isLeftFirst) fireEvent.blur(input);
        await cells.answer(true);
        expect(cells.value).toBe('W toku');
        expect(cells.sent).toEqual(['W toku', 'W toku']);
        cleanup();
      }
    },
  );
});

// Last: from here on this page gets no answers any more.
describe('a block typed on when Android takes its page away', () => {
  afterEach(closeOutliner);

  it('is sent at once, made from the text just sent', async () => {
    const { shell } = await openOutliner(['mały']);
    openBlock(0);
    type(' żółw');
    act(() => void saveOpenFields());
    type('!');
    const uninstall = installAndroidRetire();
    await act(async () => {
      (window as Window & { __BRULION_RETIRE_PAGE__?: () => void }).__BRULION_RETIRE_PAGE__!();
    });
    expect(shell.commands).toMatchObject([
      { text: 'mały żółw', baseText: 'mały' },
      { text: 'mały żółw!', baseText: 'mały żółw' },
    ]);
    uninstall();
  });
});
