import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type EditorBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type TaskItem,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

const PAGE_ID = 'Projekty/Żółw.md';
const PAGE_TITLE = 'Żółw — zażółć gęślą jaźń';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
}

function taskBlock(line: number, text: string, extra: Partial<EditorBlock> = {}): EditorBlock {
  return {
    id: `blk-${line}`,
    indent: 0,
    text,
    isTask: true,
    done: false,
    taskStatus: 'todo',
    taskText: text,
    line,
    ...extra,
  };
}

function taskItem(line: number, text: string): TaskItem {
  return {
    id: `${PAGE_ID}#L${line}`,
    text,
    done: false,
    status: 'todo',
    section: 'later',
    tags: [],
    pageId: PAGE_ID,
    pageTitle: PAGE_TITLE,
  };
}

/**
 * A note with three tasks (`#L0`, `#L1`, `#L2`) served by hand: the mock transport's task ids carry
 * no line, which is what ties a listed task to its block in the real shell. The second one waits for the
 * tasks with ids `c3` and `d4`.
 */
function createDependencyTransport(options: { hideBlocks?: boolean } = {}) {
  const base = createMockTransport({ language: 'pl' });
  const calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  let blocks: EditorBlock[] = [
    // No id yet: adding it as a blocker has to write one.
    taskBlock(0, 'Zażółcić gęślą jaźń'),
    taskBlock(1, 'Przygotować raport — łódź', { taskId: 'b2', dependsOn: ['c3', 'd4'] }),
    taskBlock(2, 'Wysłać paczkę do Łodzi', { taskId: 'c3' }),
    taskBlock(3, 'Odebrać książki', { taskId: 'd4' }),
  ];
  const items = [
    taskItem(0, 'Zażółcić gęślą jaźń'),
    taskItem(1, 'Przygotować raport — łódź'),
    taskItem(2, 'Wysłać paczkę do Łodzi'),
    taskItem(3, 'Odebrać książki'),
  ];

  const state = () => ({
    pageId: PAGE_ID,
    mode: 'outline' as const,
    blocks: options.hideBlocks ? [] : blocks.map((b) => ({ ...b })),
    source: '',
  });

  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      if (method === 'tasks.list') {
        return {
          sections: [{ key: 'later', items }],
          counts: { all: items.length, done: 0, open: items.length, overdue: 0, reminder: 0, today: 0 },
          availableTags: [],
          availablePages: [],
          queryText: '',
        } as RpcResult<M>;
      }
      if (method === 'editor.blocks') {
        return state() as RpcResult<M>;
      }
      if (method === 'editor.command') {
        const p = params as RpcParams<'editor.command'>;
        const cmd = p.command;
        if (cmd.type === 'setBlockDependency') {
          blocks = blocks.map((b) => {
            if (b.id === cmd.blockId) {
              const current = b.dependsOn ?? [];
              const dependsOn =
                cmd.action === 'add'
                  ? [...current, cmd.dependencyId]
                  : current.filter((d) => d !== cmd.dependencyId);
              return { ...b, dependsOn };
            }
            if (cmd.action === 'add' && b.id === cmd.targetBlockId && !b.taskId) {
              return { ...b, taskId: cmd.dependencyId };
            }
            return b;
          });
        }
        return state() as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
  return { transport, calls };
}

async function openTasksView(transport: RpcTransport) {
  setDesktopViewport();
  const client = new BrulionClient(transport);
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().navigate({ destination: 'tasks' });
  });
  return screen.findByTestId('tasks-view');
}

describe('TasksView task dependencies', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('shows the real blocker count and opens TaskDependencyDialog from "Dependencies…" without leaving the list', async () => {
    const { transport } = createDependencyTransport();
    const tasksView = await openTasksView(transport);
    const pageBefore = useAppStore.getState().activePageId;
    const checkbox = await within(tasksView).findByRole('checkbox', {
      name: /Przygotować raport — łódź/,
    });

    fireEvent.contextMenu(checkbox, { clientX: 120, clientY: 160 });
    const menu = await screen.findByTestId('task-status-menu');
    const depsItem = within(menu).getByTestId('task-status-dependencies');
    // `dependsOn` is two of the block, not the 0 the menu used to be handed.
    await waitFor(() =>
      expect(depsItem.querySelector('.task-status-menu__count')?.textContent).toBe('2'),
    );

    fireEvent.click(depsItem);
    const dialog = await screen.findByTestId('task-deps-dialog');
    expect(screen.queryByTestId('task-status-menu')).not.toBeInTheDocument();
    expect(within(dialog).getByTestId('task-deps-subject-id')).toHaveTextContent('b2');
    const current = within(dialog).getByTestId('task-deps-current');
    expect(within(current).getByText('Wysłać paczkę do Łodzi')).toBeInTheDocument();
    expect(within(current).getByText('Odebrać książki')).toBeInTheDocument();
    expect(dialog.querySelector('.task-deps__subject-title')?.textContent).toBe(
      'Przygotować raport — łódź',
    );
    // The task's own page is not opened any more, and the Tasks view stays where it is.
    expect(useAppStore.getState().activePageId).toBe(pageBefore);
    expect(useAppStore.getState().activeDestination).toBe('tasks');
    expect(screen.getByTestId('tasks-view')).toBeInTheDocument();
  });

  it('persists added and removed blockers through editor.command and gives the focus back to the task', async () => {
    const { transport, calls } = createDependencyTransport();
    const tasksView = await openTasksView(transport);
    const checkbox = await within(tasksView).findByRole('checkbox', {
      name: /Przygotować raport — łódź/,
    });

    fireEvent.contextMenu(checkbox, { clientX: 120, clientY: 160 });
    fireEvent.click(await screen.findByTestId('task-status-dependencies'));
    const dialog = await screen.findByTestId('task-deps-dialog');

    // Add the first task (it has no id yet, so the command names its block).
    fireEvent.click(within(dialog).getByTestId('task-deps-option-blk-0'));
    await waitFor(() =>
      expect(calls.filter((c) => c.method === 'editor.command')).toHaveLength(1),
    );
    const addCall = calls.find((c) => c.method === 'editor.command')!;
    expect(addCall.params).toEqual({
      pageId: PAGE_ID,
      command: expect.objectContaining({
        type: 'setBlockDependency',
        blockId: 'blk-1',
        action: 'add',
        targetBlockId: 'blk-0',
      }),
    });
    await waitFor(() =>
      expect(
        within(within(dialog).getByTestId('task-deps-current')).getByText('Zażółcić gęślą jaźń'),
      ).toBeInTheDocument(),
    );

    // Remove a blocker with its ×.
    fireEvent.click(within(dialog).getByTestId('task-deps-remove-c3'));
    await waitFor(() =>
      expect(
        within(within(dialog).getByTestId('task-deps-current')).queryByText(
          'Wysłać paczkę do Łodzi',
        ),
      ).not.toBeInTheDocument(),
    );
    const removeCall = calls.filter((c) => c.method === 'editor.command')[1]!;
    expect(removeCall.params).toEqual({
      pageId: PAGE_ID,
      command: { type: 'setBlockDependency', blockId: 'blk-1', action: 'remove', dependencyId: 'c3' },
    });

    // Closing returns the focus to the task's checkbox.
    fireEvent.click(within(dialog).getByTestId('task-deps-done'));
    await waitFor(() => expect(screen.queryByTestId('task-deps-dialog')).not.toBeInTheDocument());
    await waitFor(() =>
      expect(document.activeElement).toBe(
        within(tasksView).getByRole('checkbox', { name: /Przygotować raport — łódź/ }),
      ),
    );
  });

  it('promises no id for the task itself and says what is written: ⛔ here, 🆔 on a blocker that has none', async () => {
    const { transport } = createDependencyTransport();
    const tasksView = await openTasksView(transport);

    // A task with no id of its own: the dialog adds none to it (a blocker without one gets it).
    fireEvent.contextMenu(
      await within(tasksView).findByRole('checkbox', { name: /Zażółcić gęślą jaźń/ }),
      { clientX: 120, clientY: 160 },
    );
    fireEvent.click(await screen.findByTestId('task-status-dependencies'));
    let dialog = await screen.findByTestId('task-deps-dialog');
    expect(within(dialog).queryByTestId('task-deps-subject-id')).not.toBeInTheDocument();
    expect(dialog).not.toHaveTextContent('dostanie identyfikator');
    expect(dialog).not.toHaveTextContent('after::');
    expect(dialog.querySelector('.task-deps__hint')?.textContent).toBe(
      'Zapisywane w notatce: ⛔ przy tym zadaniu, 🆔 przy blokującym zadaniu, które go nie ma',
    );
    fireEvent.click(within(dialog).getByTestId('task-deps-done'));
    await waitFor(() => expect(screen.queryByTestId('task-deps-dialog')).not.toBeInTheDocument());

    // One that has an id shows it, and still no promise of a new one.
    fireEvent.contextMenu(
      within(tasksView).getByRole('checkbox', { name: /Przygotować raport — łódź/ }),
      { clientX: 120, clientY: 160 },
    );
    fireEvent.click(await screen.findByTestId('task-status-dependencies'));
    dialog = await screen.findByTestId('task-deps-dialog');
    expect(within(dialog).getByTestId('task-deps-subject-id')).toHaveTextContent('b2');
    expect(dialog).not.toHaveTextContent('dostanie identyfikator');
  });

  it('keeps the header, the scrolling body and the footer as the children of one column, with ten blockers', async () => {
    const { transport } = createDependencyTransport();
    const tasksView = await openTasksView(transport);
    fireEvent.contextMenu(
      await within(tasksView).findByRole('checkbox', { name: /Przygotować raport — łódź/ }),
      { clientX: 120, clientY: 160 },
    );
    fireEvent.click(await screen.findByTestId('task-status-dependencies'));
    const dialog = await screen.findByTestId('task-deps-dialog');
    // The wrapper between the modal's panel and these three is a flex column of its own
    // (`.task-deps`, editor-outliner.css), so the body is what scrolls and "Done" stays in view.
    expect(dialog).toHaveClass('task-deps');
    const parts = Array.from(dialog.children).map((child) => child.className);
    expect(parts[0]).toContain('modal-header');
    expect(parts[1]).toBe('task-deps__body');
    expect(parts[2]).toBe('task-deps__footer');
    expect(within(dialog).getByTestId('task-deps-done').closest('.task-deps__footer')?.parentElement).toBe(
      dialog,
    );
  });

  it('says so, and opens nothing, when the task is no longer in its note', async () => {
    const { transport } = createDependencyTransport({ hideBlocks: true });
    const tasksView = await openTasksView(transport);
    const checkbox = await within(tasksView).findByRole('checkbox', {
      name: /Przygotować raport — łódź/,
    });

    fireEvent.contextMenu(checkbox, { clientX: 120, clientY: 160 });
    fireEvent.click(await screen.findByTestId('task-status-dependencies'));

    await waitFor(() =>
      expect(useAppStore.getState().toasts.map((toast) => toast.message)).toContain(
        'Nie znaleziono tego zadania w jego notatce — odśwież listę i spróbuj ponownie',
      ),
    );
    expect(screen.queryByTestId('task-deps-dialog')).not.toBeInTheDocument();
  });
});
