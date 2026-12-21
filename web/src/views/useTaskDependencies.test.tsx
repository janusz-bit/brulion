import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BrulionClient, EditorBlock, EditorCommand, TaskItem } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { findTaskBlock, useTaskDependencies } from './useTaskDependencies';

const PAGE = 'Projekty/Żółw.md';
const OTHER_PAGE = 'Zakupy.md';

function block(line: number, text: string, extra: Partial<EditorBlock> = {}): EditorBlock {
  return { id: `blk-${line}`, indent: 0, text, isTask: true, taskText: text, line, ...extra };
}

function task(pageId: string, line: number, text: string): TaskItem {
  return {
    id: `${pageId}#L${line}`,
    text,
    done: false,
    status: 'todo',
    section: 'later',
    tags: [],
    pageId,
    pageTitle: pageId.replace('.md', ''),
  };
}

/** A promise settled from outside. */
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const REPORT = task(PAGE, 0, 'Przygotować raport');
const SHOPPING = task(OTHER_PAGE, 0, 'Kupić mąkę');
const REPORT_BLOCKS = [
  block(0, 'Przygotować raport', { taskId: 'raport' }),
  block(1, 'Zażółcić gęślą jaźń', { taskId: 'jazn' }),
  block(2, 'Odebrać żółwia', { taskId: 'zolw' }),
];
const SHOPPING_BLOCKS = [block(0, 'Kupić mąkę', { dependsOn: ['lista'] })];

describe('useTaskDependencies', () => {
  const original = useAppStore.getState();
  const pushToast = vi.fn();
  let blocksOf: (pageId: string) => Promise<EditorBlock[]>;

  const show = (first: TaskItem | null) =>
    renderHook(({ menu }: { menu: TaskItem | null }) => useTaskDependencies(menu, () => {}), {
      initialProps: { menu: first },
    });

  beforeEach(() => {
    pushToast.mockReset();
    const client = {
      call: async (_method: string, params: { pageId: string }) => ({
        blocks: await blocksOf(params.pageId),
      }),
    } as unknown as BrulionClient;
    useAppStore.setState({ client, pushToast });
  });

  afterEach(() => {
    cleanup();
    useAppStore.setState({
      client: original.client,
      pushToast: original.pushToast,
      runEditorCommand: original.runEditorCommand,
    });
  });

  it('drops the dialog of the first task when the menu of another one opens before its page is read', async () => {
    const reads: Array<ReturnType<typeof deferred<EditorBlock[]>>> = [];
    blocksOf = (pageId) => {
      if (pageId === OTHER_PAGE) return Promise.resolve(SHOPPING_BLOCKS);
      const read = deferred<EditorBlock[]>();
      reads.push(read);
      return read.promise;
    };
    const { result, rerender } = show(REPORT);
    let opening!: Promise<void>;
    act(() => {
      opening = result.current.openDependencies();
    });
    rerender({ menu: null });
    rerender({ menu: SHOPPING });
    await waitFor(() => expect(result.current.menuDependencyCount).toBe(1));

    await act(async () => {
      for (const read of reads) read.resolve(REPORT_BLOCKS);
      await opening;
    });

    expect(result.current.dialogProps.open).toBe(false);
    expect(result.current.menuDependencyCount).toBe(1);
  });

  it('says nothing about a page that could not be read once the view is gone', async () => {
    const read = deferred<EditorBlock[]>();
    blocksOf = () => read.promise;
    const { result, unmount } = show(REPORT);
    let opening!: Promise<void>;
    act(() => {
      opening = result.current.openDependencies();
    });
    unmount();
    read.reject(new Error('nie ma takiej strony'));
    await opening;

    expect(pushToast).not.toHaveBeenCalled();
  });

  it('keeps both of two blockers added quickly when the first answer is the slower one', async () => {
    blocksOf = () => Promise.resolve(REPORT_BLOCKS);
    const answers = [deferred<void>(), deferred<void>()];
    let sent = 0;
    let onDisk: string[] = [];
    useAppStore.setState({
      runEditorCommand: (async (_pageId: string, command: EditorCommand) => {
        if (command.type !== 'setBlockDependency') throw new Error('unexpected command');
        const mine = answers[sent];
        sent += 1;
        onDisk = [...onDisk, command.dependencyId];
        const blocks = REPORT_BLOCKS.map((b) => (b.line === 0 ? { ...b, dependsOn: onDisk } : b));
        await mine?.promise;
        return { pageId: PAGE, mode: 'outline', blocks, source: '' };
      }) as unknown as ReturnType<typeof useAppStore.getState>['runEditorCommand'],
    });
    const { result } = show(REPORT);
    await act(() => result.current.openDependencies());
    expect(result.current.dialogProps.open).toBe(true);
    const [, jazn, zolw] = result.current.dialogProps.candidates;

    act(() => {
      result.current.dialogProps.onAddBlocker(jazn!);
      result.current.dialogProps.onAddBlocker(zolw!);
    });
    await act(async () => answers[1]!.resolve());
    await act(async () => answers[0]!.resolve());

    await waitFor(() =>
      expect(result.current.dialogProps.currentBlockerIds).toEqual(['jazn', 'zolw']),
    );
    expect(sent).toBe(2);
  });

  it('reports an edit that was not written also after the dialog closed', async () => {
    blocksOf = () => Promise.resolve(REPORT_BLOCKS);
    const answer = deferred<never>();
    useAppStore.setState({ runEditorCommand: () => answer.promise });
    const { result } = show(REPORT);
    await act(() => result.current.openDependencies());
    act(() => {
      result.current.dialogProps.onAddBlocker(result.current.dialogProps.candidates[1]!);
    });
    act(() => result.current.dialogProps.onClose?.());
    await act(async () => answer.reject(new Error('plik jest tylko do odczytu')));

    await waitFor(() =>
      expect(pushToast).toHaveBeenCalledWith(
        expect.objectContaining({ message: 'plik jest tylko do odczytu', tone: 'danger' }),
      ),
    );
    expect(result.current.dialogProps.open).toBe(false);
  });

  it('opens nothing when another task moved onto the listed line', async () => {
    // The list says line 0; meanwhile the line above went away and the next task took its place.
    blocksOf = () => Promise.resolve([block(0, 'Zażółcić gęślą jaźń', { dependsOn: ['a', 'b'] })]);
    const { result } = show(REPORT);
    await act(() => result.current.openDependencies());

    expect(result.current.menuDependencyCount).toBe(0);
    expect(result.current.dialogProps.open).toBe(false);
    expect(pushToast).toHaveBeenCalledTimes(1);
  });
});

describe('findTaskBlock', () => {
  it('finds the block by its line and the words the parser read on it', () => {
    expect(findTaskBlock(REPORT_BLOCKS, REPORT)?.id).toBe('blk-0');
    expect(findTaskBlock(REPORT_BLOCKS, task(PAGE, 1, 'Przygotować raport'))).toBeNull();
    expect(findTaskBlock(REPORT_BLOCKS, { ...REPORT, id: 'bez-linii' })).toBeNull();
  });

  it.each([
    ['Podlać kwiaty SCHEDULED: <2026-10-15 Thu>', 'Podlać kwiaty'],
    ['Napisać %%o tym w mailu%% w poniedziałek', 'Napisać w poniedziałek'],
    ['Zadzwonić📅 2026-10-15', 'Zadzwonić'],
    ['📅 2026-12-24', ''],
  ])('finds the task of the line %j, whatever its metadata looks like', (text, taskText) => {
    const blocks = [block(0, text, { taskText })];
    expect(findTaskBlock(blocks, task(PAGE, 0, taskText))?.id).toBe('blk-0');
  });

  it.each([
    'Napisać — nowy artykuł o ogrodzie',
    'Napisać (pilne) sprawozdanie',
    'Napisać **inny** list',
  ])('is not taken in by another task that begins with the same word: %j', (text) => {
    expect(findTaskBlock([block(0, text)], task(PAGE, 0, 'Napisać'))).toBeNull();
  });

  it('knows no task on a line that is none', () => {
    const plain: EditorBlock = { id: 'blk-0', indent: 0, text: 'Kupić mąkę', line: 0 };
    expect(findTaskBlock([plain], task(PAGE, 0, 'Kupić mąkę'))).toBeNull();
  });
});
