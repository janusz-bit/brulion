import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type EditorBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { groupReadingBlocks, readingTaskState } from './PageView';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

async function openPageInApp(pageId = 'page-nocny2') {
  setDesktopViewport();
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().openPage(pageId);
  });
  const pageView = await screen.findByTestId('page-view');
  return { client, pageView };
}

const block = (id: string, text: string, extra: Partial<EditorBlock> = {}): EditorBlock => ({
  id,
  indent: 0,
  text,
  ...extra,
});

/** Shows `blocks` as the open page's outline (the shape the backend hands over) in Reading mode. */
async function showBlocksInReadingMode(pageView: HTMLElement, blocks: EditorBlock[]) {
  await act(async () => {
    const state = useAppStore.getState();
    useAppStore.setState({ activePage: { ...state.activePage!, blocks } });
  });
  fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
  return within(pageView).findByTestId('page-reading-view');
}

describe('groupReadingBlocks', () => {
  it('joins a fence, a table and a callout stored as consecutive one-line blocks', () => {
    const grouped = groupReadingBlocks([
      block('a', '```typescript'),
      block('b', 'const żółw = 1;'),
      block('c', '```'),
      block('d', '| Pozycja | Kwota |'),
      block('e', '|---|---|'),
      block('f', '| **Suma** | 12 zł |'),
      block('g', '> [!note] Uwaga'),
      block('h', '> Zażółć gęślą jaźń'),
      block('i', 'Zwykły akapit'),
    ]);
    expect(grouped.map((b) => b.id)).toEqual(['a', 'd', 'g', 'i']);
    expect(grouped[0]!.text).toBe('```typescript\nconst żółw = 1;\n```');
    expect(grouped[1]!.text).toBe('| Pozycja | Kwota |\n|---|---|\n| **Suma** | 12 zł |');
    expect(grouped[2]!.text).toBe('> [!note] Uwaga\n> Zażółć gęślą jaźń');
  });

  it('closes an unterminated fence, keeps lone pipe rows and multi-line blocks as they are', () => {
    const multi = block('m', '```calc\n2 + 2\n```');
    const grouped = groupReadingBlocks([
      multi,
      block('p', '| nie tabela |'),
      block('q', '~~~'),
      block('r', 'ąćęłńóśźż'),
    ]);
    expect(grouped[0]).toBe(multi);
    expect(grouped[1]!.text).toBe('| nie tabela |');
    expect(grouped[2]!.text).toBe('~~~\nąćęłńóśźż\n~~~');
  });
});

describe('readingTaskState', () => {
  it('prefers the backend status and falls back to the checkbox marker', () => {
    expect(readingTaskState(block('1', 'x', { isTask: true, taskStatus: 'doing' }))).toBe('doing');
    expect(readingTaskState(block('2', '- [/] w toku', { isTask: true }))).toBe('doing');
    expect(readingTaskState(block('3', '- [-] odwołane', { isTask: true }))).toBe('cancelled');
    expect(readingTaskState(block('4', '- [>] później', { isTask: true }))).toBe('deferred');
    expect(readingTaskState(block('5', 'zrobione', { isTask: true, done: true }))).toBe('done');
    expect(readingTaskState(block('6', 'do zrobienia', { isTask: true }))).toBe('todo');
  });
});

describe('PageView Reading mode rich blocks (M3)', () => {
  it('renders multi-line callouts, tables, code, query and calc blocks instead of raw Markdown', async () => {
    const { pageView } = await openPageInApp('page-nocny2');
    await waitFor(() =>
      expect(useAppStore.getState().activePageRichBlocks?.pageId).toBe('page-nocny2'),
    );
    await act(async () => {
      useAppStore.setState({
        activePageRichBlocks: {
          pageId: 'page-nocny2',
          calcBlocks: [
            {
              index: 0,
              startLine: 0,
              source: 'cena = 12 zł\ncena * 2',
              lines: [
                { line: 1, expression: 'cena = 12 zł', result: '12 zł' },
                { line: 2, expression: 'cena * 2', result: '24 zł' },
              ],
            },
          ],
          inlineCalcs: [],
          tables: [],
          dataviews: [
            {
              index: 0,
              startLine: 0,
              source: 'TABLE status FROM #książki',
              kind: 'list',
              columns: [],
              rows: [],
              items: [{ text: 'Pan Tadeusz — żółć' }],
              total: 1,
            },
          ],
          diagrams: [],
          charts: [],
          transclusions: [],
          bases: [],
        },
      });
    });

    const reading = await showBlocksInReadingMode(pageView, [
      block('c1', '> [!note] Ważna uwaga\n> Pierwsza linia: zażółć\n> Druga linia: **gęślą** jaźń'),
      block('t1', '| Pozycja | Kwota |\n|---|---:|\n| Chleb | 5 zł |\n| **Suma** | 12 zł |'),
      block('k1', '```typescript\nconst żółw: string = "ąćę";\n```'),
      block('q1', '```query\nTABLE status FROM #książki\n```'),
      block('m1', '```calc\ncena = 12 zł\ncena * 2\n```'),
      block('p1', 'Zwykły akapit ąćęłńóśźż'),
    ]);

    // Callout: a card with the title and each body line as its own paragraph.
    const callout = within(reading).getByTestId('ofm-callout');
    expect(callout).toHaveAttribute('data-callout-tone', 'note');
    expect(callout).toHaveTextContent('Ważna uwaga');
    const calloutParagraphs = callout.querySelectorAll('.ofm-callout__p');
    expect(calloutParagraphs).toHaveLength(2);
    expect(calloutParagraphs[0]).toHaveTextContent('Pierwsza linia: zażółć');
    expect(calloutParagraphs[1]!.querySelector('strong')).toHaveTextContent('gęślą');
    expect(callout.textContent).not.toContain('[!note]');

    // Table: a real <table> with inline Markdown in its cells.
    const table = within(within(reading).getByTestId('reading-rich-table')).getByRole('table');
    expect(within(table).getAllByRole('columnheader').map((th) => th.textContent)).toEqual([
      'Pozycja',
      'Kwota',
    ]);
    expect(within(table).getAllByRole('row')).toHaveLength(3);
    expect(table.querySelector('td strong')).toHaveTextContent('Suma');
    expect(table.textContent).not.toContain('**');
    expect(table.textContent).not.toContain('|');

    // Code block: highlighted view, no fence characters.
    const code = within(reading).getByTestId('reading-rich-code');
    expect(code).toHaveTextContent('const żółw: string = "ąćę";');
    expect(code.textContent).not.toContain('```');

    // Query and calc blocks: evaluated cards in place.
    expect(within(reading).getByTestId('reading-rich-query')).toHaveTextContent(
      'Pan Tadeusz — żółć',
    );
    expect(within(reading).getByTestId('reading-rich-calc')).toHaveTextContent('24 zł');

    expect(reading).toHaveTextContent('Zwykły akapit ąćęłńóśźż');
    expect(reading.textContent).not.toContain('```');

    // The evaluated blocks are not repeated in the section under the text.
    expect(within(reading).queryByTestId('rich-page-blocks')).not.toBeInTheDocument();
  });

  it('renders the same blocks when the outline stores them line by line', async () => {
    const { pageView } = await openPageInApp('page-nocny2');
    const reading = await showBlocksInReadingMode(pageView, [
      block('a', '> [!warning]- Uwaga na żółwie'),
      block('b', '> Ukryta treść'),
      block('c', '| A | B |'),
      block('d', '| --- | --- |'),
      block('e', '| ą | ę |'),
      block('f', '```'),
      block('g', 'zwykły tekst w kodzie'),
      block('h', '```'),
    ]);

    const callout = within(reading).getByTestId('ofm-callout');
    expect(callout).toHaveAttribute('data-callout-tone', 'warning');
    expect(callout).toHaveAttribute('data-callout-open', 'false');
    expect(within(reading).getByRole('table')).toHaveTextContent('ą');
    expect(within(reading).getByTestId('reading-rich-code')).toHaveTextContent(
      'zwykły tekst w kodzie',
    );
    expect(reading.textContent).not.toContain('```');
    expect(reading.textContent).not.toContain('| A |');
  });

  it("draws a task's dates, rule and done date as chips, never as the note's raw tokens", async () => {
    const { pageView } = await openPageInApp('page-nocny2');
    const reading = await showBlocksInReadingMode(pageView, [
      block('t-rich', 'Opłacić czynsz 📅 2026-12-20 ⏰ 2026-12-19 09:00 🔁 every month #dom', {
        isTask: true,
        taskStatus: 'todo',
        due: 'Dec 20',
        reminder: 'Dec 19 09:00',
        recurrence: 'every month',
        recurrenceLabel: 'every month',
      }),
      block('t-closed', 'Zrobić zakupy ✅ 2026-12-12', {
        isTask: true,
        done: true,
        taskStatus: 'done',
        doneLabel: 'yesterday',
      }),
    ]);
    const rich = within(reading).getByTestId('reading-task-t-rich');
    expect(rich.textContent).not.toMatch(/📅|⏰|🔁|2026-12-20|2026-12-19/);
    expect(rich).toHaveTextContent('Opłacić czynsz');
    const chips = within(rich).getByTestId('reading-task-chips-t-rich');
    expect(chips).toHaveTextContent('Dec 19 09:00');
    expect(chips).toHaveTextContent('Dec 20');
    expect(chips).toHaveTextContent('every month');
    expect(chips.querySelectorAll('svg').length).toBe(3);

    const closed = within(reading).getByTestId('reading-task-t-closed');
    expect(closed.textContent).not.toMatch(/✅|2026-12-12/);
    expect(within(closed).getByTestId('reading-task-chips-t-closed')).toHaveTextContent(
      'yesterday',
    );
  });

  it('shows a doing task differently from an open one, with a readable state label', async () => {
    const { pageView } = await openPageInApp('page-nocny2');
    const reading = await showBlocksInReadingMode(pageView, [
      block('t-open', 'Kupić chleb', { isTask: true, taskStatus: 'todo' }),
      block('t-doing', 'Naprawić żółwia', { isTask: true, taskStatus: 'doing' }),
      block('t-cancelled', 'Odwołać wizytę', { isTask: true, taskStatus: 'cancelled' }),
      block('t-done', 'Zrobione', { isTask: true, done: true, taskStatus: 'done' }),
    ]);

    const open = within(reading).getByTestId('reading-task-t-open');
    const doing = within(reading).getByTestId('reading-task-t-doing');
    expect(open).toHaveAttribute('data-task-state', 'todo');
    expect(doing).toHaveAttribute('data-task-state', 'doing');
    expect(within(open).getByRole('img', { name: 'To do' })).toBeInTheDocument();
    const doingIcon = within(doing).getByRole('img', { name: 'In progress' });
    expect(doingIcon.querySelector('.task-state--doing')).not.toBeNull();
    expect(within(open).getByRole('img').innerHTML).not.toBe(doingIcon.innerHTML);

    expect(
      within(within(reading).getByTestId('reading-task-t-cancelled')).getByRole('img', {
        name: 'Cancelled',
      }),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(
        within(within(reading).getByTestId('reading-task-t-done')).getByRole('img', {
          name: 'Done',
        }),
      ).toBeInTheDocument(),
    );
  });
});
