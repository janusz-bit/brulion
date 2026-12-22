import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type TaskItem,
  type UiLanguage,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

const PAGE_ID = 'Projekty/Żółw.md';

interface Row {
  text: string;
  id?: string;
  waitsFor?: string[];
  done?: boolean;
}

/**
 * A tiny backend for the dependency state of a note: what `VaultIndex::task_dependency_overview`
 * works out, in the same words (docs/SYNTAX.md "Dependencies"), recomputed on every `tasks.list` so
 * a toggle is seen by the tasks that wait for the one toggled.
 */
function createDependencyBackend(initial: Row[], language: UiLanguage = 'pl') {
  const base = createMockTransport({ language });
  const rows = initial.map((row) => ({ ...row }));
  const listCalls: number[] = [];

  const project = (): TaskItem[] =>
    rows.map((row, line) => {
      const carriers = (id: string) =>
        rows.map((r, i) => ({ r, i })).filter(({ r, i }) => r.id === id && i !== line);
      const depends = (row.waitsFor ?? []).map((id) => {
        const others = carriers(id);
        if (others.length === 0 && !rows.some((r) => r.id === id)) {
          return { id, state: 'missing' as const };
        }
        const open = others.find(({ r }) => !r.done);
        const shown = open ?? others[0];
        return {
          id,
          state: open ? ('open' as const) : ('closed' as const),
          ...(shown ? { text: shown.r.text, taskId: `${PAGE_ID}#L${shown.i}` } : {}),
        };
      });
      const open = !row.done;
      const waitsForOpen = open && depends.some((d) => d.state === 'open');
      const missing = open && depends.some((d) => d.state === 'missing');
      // A cycle of two (the test's data has no longer one): it waits for a task that waits for it.
      const cycle =
        open &&
        (row.waitsFor ?? []).some((id) =>
          rows.some((r, i) => i !== line && r.id === id && !r.done && (r.waitsFor ?? []).includes(row.id ?? '')),
        );
      const blocking =
        open && row.id
          ? rows.filter((r, i) => i !== line && !r.done && (r.waitsFor ?? []).includes(row.id!)).length
          : 0;
      return {
        id: `${PAGE_ID}#L${line}`,
        text: row.text,
        done: Boolean(row.done),
        status: row.done ? 'done' : 'todo',
        section: 'later',
        tags: [],
        pageId: PAGE_ID,
        pageTitle: 'Żółw',
        ...(row.id ? { dependencyId: row.id } : {}),
        ...(depends.length ? { dependsOn: depends } : {}),
        ...(waitsForOpen ? { blocked: true } : {}),
        ...(blocking ? { blockingCount: blocking } : {}),
        ...(missing ? { dependencyMissing: true } : {}),
        ...(cycle ? { dependencyCycle: true } : {}),
      } as TaskItem;
    });

  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'tasks.list') {
        listCalls.push(Date.now());
        const items = project();
        return {
          sections: [{ key: 'later', items }],
          counts: { all: items.length, done: 0, open: items.length, overdue: 0, reminder: 0, today: 0 },
          availableTags: [],
          availablePages: [],
          queryText: '',
        } as RpcResult<M>;
      }
      if (method === 'tasks.toggle') {
        const { taskId } = params as RpcParams<'tasks.toggle'>;
        const row = rows[Number(taskId.slice(taskId.lastIndexOf('#L') + 2))];
        if (row) row.done = !row.done;
        return {
          task: project()[Number(taskId.slice(taskId.lastIndexOf('#L') + 2))],
          counts: { all: rows.length, done: 0, open: rows.length, overdue: 0, reminder: 0, today: 0 },
        } as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
  return { transport, rows, listCalls };
}

const DATA: Row[] = [
  { text: 'Wylać fundament', id: 'fund' },
  { text: 'Postawić ściany', id: 'sciany', waitsFor: ['fund'] },
  { text: 'Dach — łódź żółwia', waitsFor: ['fund', 'sciany', 'brak'] },
  { text: 'Kura', id: 'kura', waitsFor: ['jajko'] },
  { text: 'Jajko', id: 'jajko', waitsFor: ['kura'] },
  { text: 'Projekt gotowy', id: 'proj', done: true },
  { text: 'Pozwolenie', waitsFor: ['proj'] },
];

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
}

async function openTasksView(transport: RpcTransport) {
  setDesktopViewport();
  render(<App client={new BrulionClient(transport)} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().navigate({ destination: 'tasks' });
  });
  return screen.findByTestId('tasks-view');
}

/** The chip of the `⛔ id` of task `line`, whatever its state (the state is in its test id). */
const chip = (view: HTMLElement, line: number, id: string) => {
  const found = view.querySelector<HTMLElement>(
    `[data-testid^="task-dep-"][data-testid$="${PAGE_ID}#L${line}-${id}"]`,
  );
  if (!found) throw new Error(`no chip for ${id} of task ${line}`);
  return found;
};

const chipState = (element: HTMLElement) =>
  /^task-dep-(open|closed|missing)-/.exec(element.getAttribute('data-testid') ?? '')?.[1];

describe('TasksView shows the dependencies of its tasks', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('draws a ⛔ chip per id: the blocker’s text, red while open; the id with a ? when no task has it; a cycle', async () => {
    const { transport } = createDependencyBackend(DATA);
    const view = await openTasksView(transport);

    // Open blocker: its text, red (the overdue chip), the `Waiting for …` title.
    const wall = chip(view, 1, 'fund');
    expect(wall).toHaveTextContent('Wylać fundament');
    expect(wall).toHaveClass('b-chip--overdue');
    expect(chipState(wall)).toBe('open');
    expect(wall).toHaveAttribute('title', 'Czeka na „Wylać fundament”');

    // Two ids, one chip each; the unknown one says so.
    expect(chip(view, 2, 'fund')).toHaveTextContent('Wylać fundament');
    expect(chip(view, 2, 'sciany')).toHaveTextContent('Postawić ściany');
    const missing = chip(view, 2, 'brak');
    expect(missing).toHaveTextContent('brak?');
    expect(chipState(missing)).toBe('missing');
    expect(missing).toHaveAttribute(
      'title',
      'Brakująca zależność: żadne zadanie nie ma identyfikatora brak',
    );

    // A blocker that is done is green and said to be finished.
    const permit = chip(view, 6, 'proj');
    expect(permit).toHaveClass('b-chip--done');
    expect(chipState(permit)).toBe('closed');
    expect(permit).toHaveAttribute('title', 'Zakończone: „Projekt gotowy”');

    // The cycle is flagged on both of its tasks, and only on them.
    expect(within(view).getByTestId(`task-dep-cycle-${PAGE_ID}#L3`)).toHaveTextContent('Cykl zależności');
    expect(within(view).getByTestId(`task-dep-cycle-${PAGE_ID}#L4`)).toBeInTheDocument();
    expect(within(view).queryByTestId(`task-dep-cycle-${PAGE_ID}#L2`)).not.toBeInTheDocument();
    // A task with no dependencies has no chip.
    expect(view.querySelector(`[data-testid$="${PAGE_ID}#L0-fund"]`)).toBeNull();
  });

  it('leads a chip to the task it waits for, and the card lists the ids, the problem and what the task blocks', async () => {
    const { transport } = createDependencyBackend(DATA);
    const view = await openTasksView(transport);

    fireEvent.click(chip(view, 1, 'fund'));
    const card = await screen.findByTestId('task-detail-card');
    expect(within(card).getByTestId('task-detail-text')).toHaveTextContent('Wylać fundament');
    // Two open tasks wait for it.
    expect(within(card).getByTestId('task-detail-blocks')).toHaveTextContent('2');

    fireEvent.click(within(view).getByTestId(`task-row-text-${PAGE_ID}#L2`));
    const roof = await screen.findByTestId('task-detail-card');
    const waits = within(roof).getByTestId('task-detail-dependencies');
    expect(within(waits).getByText('Postawić ściany')).toBeInTheDocument();
    expect(within(waits).getByText('brak?')).toBeInTheDocument();
    expect(within(roof).getByTestId('task-detail-dependency-missing')).toHaveTextContent(
      'Brakująca zależność',
    );
  });

  it('is right after a task is done: the chip of the task that waited turns finished, with no reload', async () => {
    const { transport, listCalls } = createDependencyBackend(DATA);
    const view = await openTasksView(transport);
    expect(chip(view, 1, 'fund')).toHaveClass('b-chip--overdue');
    const before = listCalls.length;

    // Done the foundation (the first task).
    fireEvent.click(
      within(view).getByRole('checkbox', { name: /Wylać fundament/ }),
    );
    await waitFor(() => expect(chip(view, 1, 'fund')).toHaveClass('b-chip--done'));
    expect(chip(view, 1, 'fund')).toHaveAttribute('title', 'Zakończone: „Wylać fundament”');
    expect(chip(view, 2, 'fund')).toHaveClass('b-chip--done');
    // The other id of the roof is open still.
    expect(chip(view, 2, 'sciany')).toHaveClass('b-chip--overdue');
    expect(listCalls.length).toBeGreaterThan(before);

    // Reopened: waiting again.
    fireEvent.click(within(view).getByRole('checkbox', { name: /Wylać fundament/ }));
    await waitFor(() => expect(chip(view, 1, 'fund')).toHaveClass('b-chip--overdue'));
  });

  it.each([
    ['en', 'Waiting for “Wylać fundament”', 'Finished: “Projekt gotowy”', 'Dependency cycle', 'Missing dependency: no task has the ID brak', 'Missing dependency'],
    ['pl', 'Czeka na „Wylać fundament”', 'Zakończone: „Projekt gotowy”', 'Cykl zależności', 'Brakująca zależność: żadne zadanie nie ma identyfikatora brak', 'Brakująca zależność'],
    ['de', 'Wartet auf „Wylać fundament“', 'Abgeschlossen: „Projekt gotowy“', 'Zyklische Abhängigkeit', 'Fehlende Abhängigkeit: keine Aufgabe hat die ID brak', 'Fehlende Abhängigkeit'],
  ] as const)('says it in %s', async (language, open, closed, cycle, missingTitle, problem) => {
    useAppStore.setState({ language });
    const { transport } = createDependencyBackend(DATA, language);
    const view = await openTasksView(transport);
    await waitFor(() => expect(chip(view, 1, 'fund')).toHaveAttribute('title', open));
    expect(chip(view, 6, 'proj')).toHaveAttribute('title', closed);
    expect(within(view).getByTestId(`task-dep-cycle-${PAGE_ID}#L3`)).toHaveTextContent(cycle);
    expect(chip(view, 2, 'brak')).toHaveAttribute('title', missingTitle);
    fireEvent.click(within(view).getByTestId(`task-row-text-${PAGE_ID}#L2`));
    expect(await screen.findByTestId('task-detail-dependency-missing')).toHaveTextContent(problem);
  });
});
