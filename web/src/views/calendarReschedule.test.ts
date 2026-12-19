import { describe, expect, it, vi } from 'vitest';
import type { BrulionClient, EditorBlock, TaskSection, TasksUpdateParams } from '@/rpc';
import type { MergedCalendarItem } from './calendarHelpers';
import {
  isCalendarItemReschedulable,
  rescheduleCalendarItemViaRpc,
  undoCalendarRescheduleViaRpc,
} from './calendarReschedule';

function makeItem(overrides: Partial<MergedCalendarItem> = {}): MergedCalendarItem {
  return {
    id: 'cal-1',
    date: '2026-12-19',
    title: 'Spotkanie — **zażółć gęślą jaźń**',
    kind: 'task',
    hasTask: true,
    hasReminder: false,
    isOverdue: false,
    isAlarm: false,
    mergedIds: ['cal-1'],
    taskId: 'task-1',
    pageId: 'Dziennik/2026-12-19.md',
    line: 4,
    ...overrides,
  };
}

function makeDeps(options: {
  blocks?: EditorBlock[];
  blocksError?: Error;
  taskSections?: TaskSection[];
} = {}) {
  const call = vi.fn(async (method: string) => {
    if (method === 'editor.blocks') {
      if (options.blocksError) throw options.blocksError;
      return { blocks: options.blocks ?? [] };
    }
    return { ok: true };
  });
  const updateTask = vi.fn(async (_params: TasksUpdateParams) => ({ ok: true }));
  const client = { call } as unknown as BrulionClient;
  return {
    client,
    call,
    updateTask,
    taskSections: options.taskSections ?? [],
  };
}

function makeBlock(overrides: Partial<EditorBlock> = {}): EditorBlock {
  return {
    id: 'blk-1',
    line: 3,
    indent: 0,
    text: '- [ ] Zadanie żółć',
    raw: '- [ ] Zadanie żółć',
    hasChildren: false,
    collapsed: false,
    ...overrides,
  } as EditorBlock;
}

describe('calendarReschedule', () => {
  describe('isCalendarItemReschedulable', () => {
    it('rejects plain all-day journal entries without tasks or reminders', () => {
      const journal = makeItem({
        kind: 'event',
        time: undefined,
        hasTask: false,
        hasReminder: false,
        taskId: undefined,
        pageId: 'Dziennik/2026-12-19.md',
        line: 1,
      });
      expect(isCalendarItemReschedulable(journal)).toBe(false);
    });

    it('accepts timed events, tasks with taskId, and standalone reminders with valid line numbers', () => {
      expect(
        isCalendarItemReschedulable(
          makeItem({
            kind: 'event',
            time: '14:30',
            hasTask: false,
            hasReminder: false,
            taskId: undefined,
            pageId: 'Spotkania/Plan.md',
            line: 2,
          }),
        ),
      ).toBe(true);

      expect(
        isCalendarItemReschedulable(
          makeItem({ taskId: 't-only', pageId: undefined, line: undefined }),
        ),
      ).toBe(true);

      expect(
        isCalendarItemReschedulable(
          makeItem({
            kind: 'reminder',
            hasTask: false,
            hasReminder: true,
            taskId: undefined,
            pageId: 'Notatki/Żółć.md',
            line: 7,
          }),
        ),
      ).toBe(true);
    });

    it('rejects items lacking both taskId and a positive line on a page', () => {
      expect(
        isCalendarItemReschedulable(
          makeItem({ hasTask: false, hasReminder: true, taskId: undefined, pageId: 'A.md', line: 0 }),
        ),
      ).toBe(false);
      expect(
        isCalendarItemReschedulable(
          makeItem({ hasTask: false, hasReminder: true, taskId: undefined, pageId: 'A.md', line: -3 }),
        ),
      ).toBe(false);
      expect(
        isCalendarItemReschedulable(
          makeItem({ hasTask: false, hasReminder: true, taskId: undefined, pageId: '', line: 5 }),
        ),
      ).toBe(false);
    });
  });

  describe('rescheduleCalendarItemViaRpc & undoCalendarRescheduleViaRpc', () => {
    it('returns null for empty targetDate, same date, or non-reschedulable item', async () => {
      const deps = makeDeps();
      const item = makeItem();
      expect(await rescheduleCalendarItemViaRpc(deps, item, '')).toBeNull();
      expect(await rescheduleCalendarItemViaRpc(deps, item, '2026-12-19')).toBeNull();

      const journal = makeItem({
        kind: 'event',
        time: undefined,
        hasTask: false,
        hasReminder: false,
        taskId: undefined,
      });
      expect(await rescheduleCalendarItemViaRpc(deps, journal, '2026-12-20')).toBeNull();
      expect(deps.call).not.toHaveBeenCalled();
      expect(deps.updateTask).not.toHaveBeenCalled();
    });

    it('reschedules a task with due, scheduled, and reminder+alarm metadata and restores cleanly on undo', async () => {
      const deps = makeDeps({
        blocks: [
          makeBlock({
            id: 'blk-42',
            taskId: 'task-pl',
            dueIso: '2026-12-19',
            scheduledIso: '2026-12-19',
            reminderIso: '2026-12-19',
            reminderTime: '08:45',
            reminderAlarm: true,
          }),
        ],
      });
      const item = makeItem({
        taskId: 'task-pl',
        title: 'Kupić **żurek** i [[gęś]] na święta',
        hasTask: true,
        hasReminder: true,
        isAlarm: true,
      });

      const undo = await rescheduleCalendarItemViaRpc(deps, item, '2026-12-24');
      expect(undo).toEqual({
        kind: 'task',
        taskId: 'task-pl',
        title: 'Kupić żurek i gęś na święta',
        fromDate: '2026-12-19',
        toDate: '2026-12-24',
        params: {
          taskId: 'task-pl',
          due: '2026-12-19',
          scheduled: '2026-12-19',
          reminder: '2026-12-19 08:45',
          alarm: true,
        },
      });
      expect(deps.updateTask).toHaveBeenCalledWith({
        taskId: 'task-pl',
        due: '2026-12-24',
        scheduled: '2026-12-24',
        reminder: '2026-12-24 08:45',
        alarm: true,
      });

      deps.updateTask.mockClear();
      await undoCalendarRescheduleViaRpc(deps, undo!);
      expect(deps.updateTask).toHaveBeenCalledWith({
        taskId: 'task-pl',
        due: '2026-12-19',
        scheduled: '2026-12-19',
        reminder: '2026-12-19 08:45',
        alarm: true,
      });
    });

    it('reschedules a start-only multi-day task via editor.command without calling tasks.update', async () => {
      const deps = makeDeps({
        blocks: [
          makeBlock({
            id: 'blk-start',
            taskId: 'task-multi',
            startIso: '2026-12-19',
            dueIso: '2026-12-25',
          }),
        ],
      });
      const item = makeItem({
        taskId: 'task-multi',
        date: '2026-12-19',
        pageId: 'Projekty/Łąka.md',
        line: 4,
      });

      const undo = await rescheduleCalendarItemViaRpc(deps, item, '2026-12-21');
      expect(deps.updateTask).not.toHaveBeenCalled();
      expect(deps.call).toHaveBeenCalledWith('editor.command', {
        pageId: 'Projekty/Łąka.md',
        command: {
          type: 'setBlockDate',
          blockId: 'blk-start',
          kind: 'start',
          date: '2026-12-21',
        },
      });
      expect(undo).toMatchObject({
        kind: 'task',
        taskId: 'task-multi',
        startBlock: {
          pageId: 'Projekty/Łąka.md',
          blockId: 'blk-start',
          date: '2026-12-19',
        },
      });

      deps.call.mockClear();
      await undoCalendarRescheduleViaRpc(deps, undo!);
      expect(deps.call).toHaveBeenCalledWith('editor.command', {
        pageId: 'Projekty/Łąka.md',
        command: {
          type: 'setBlockDate',
          blockId: 'blk-start',
          kind: 'start',
          date: '2026-12-19',
        },
      });
      expect(deps.updateTask).not.toHaveBeenCalled();
    });

    it('falls back gracefully to taskSections and dueDate when editor.blocks fails', async () => {
      const deps = makeDeps({
        blocksError: new Error('offline transport'),
        taskSections: [
          {
            id: 'sec-1',
            label: 'Zaplanowane',
            items: [
              {
                id: 'task-fallback',
                text: 'Zadanie z sekcji',
                pageId: 'A.md',
                pageTitle: 'A',
                line: 2,
                status: 'todo',
                scheduledDate: '2026-12-19',
              },
            ],
          } as unknown as TaskSection,
        ],
      });
      const item = makeItem({ taskId: 'task-fallback', date: '2026-12-19' });
      const undo = await rescheduleCalendarItemViaRpc(deps, item, '2026-12-22');
      expect(deps.updateTask).toHaveBeenCalledWith({
        taskId: 'task-fallback',
        scheduled: '2026-12-22',
      });
      expect(undo?.kind).toBe('task');

      // When neither block nor section has a matching date, defaults to due date.
      const depsEmpty = makeDeps({ blocksError: new Error('unavailable') });
      const undoDefault = await rescheduleCalendarItemViaRpc(
        depsEmpty,
        makeItem({ taskId: 'task-unmatched', date: '2026-12-19' }),
        '2026-12-28',
      );
      expect(depsEmpty.updateTask).toHaveBeenCalledWith({
        taskId: 'task-unmatched',
        due: '2026-12-28',
      });
      expect(undoDefault).toMatchObject({
        kind: 'task',
        params: { taskId: 'task-unmatched', due: '2026-12-19' },
      });
    });

    it('reschedules a standalone reminder/alarm via editor.command and falls back to synthetic line blockId', async () => {
      const deps = makeDeps({
        blocksError: new Error('no blocks'),
      });
      const item = makeItem({
        kind: 'reminder',
        hasTask: false,
        hasReminder: true,
        isAlarm: true,
        taskId: undefined,
        pageId: 'Notatki/Ćwiczenia.md',
        line: 5.9,
        time: '07:15',
        title: 'Poranny alarm ąćęłńóśźż',
      });

      const undo = await rescheduleCalendarItemViaRpc(deps, item, '2026-12-31');
      expect(deps.call).toHaveBeenCalledWith('editor.command', {
        pageId: 'Notatki/Ćwiczenia.md',
        command: {
          type: 'setBlockDate',
          blockId: 'line-4',
          kind: 'reminder',
          date: '2026-12-31',
          time: '07:15',
          alarm: true,
        },
      });
      expect(undo).toEqual({
        kind: 'block-reminder',
        pageId: 'Notatki/Ćwiczenia.md',
        blockId: 'line-4',
        title: 'Poranny alarm ąćęłńóśźż',
        fromDate: '2026-12-19',
        toDate: '2026-12-31',
        time: '07:15',
        alarm: true,
      });

      deps.call.mockClear();
      await undoCalendarRescheduleViaRpc(deps, undo!);
      expect(deps.call).toHaveBeenCalledWith('editor.command', {
        pageId: 'Notatki/Ćwiczenia.md',
        command: {
          type: 'setBlockDate',
          blockId: 'line-4',
          kind: 'reminder',
          date: '2026-12-19',
          time: '07:15',
          alarm: true,
        },
      });
    });

    it('matches standalone reminder block by zero-based line and returns null if non-task lacks pageId', async () => {
      const deps = makeDeps({
        blocks: [
          makeBlock({
            id: 'real-block-id',
            line: 2,
            reminderTime: '19:00',
            reminderAlarm: false,
          }),
        ],
      });
      const item = makeItem({
        kind: 'reminder',
        hasTask: false,
        hasReminder: true,
        taskId: undefined,
        pageId: 'Dom.md',
        line: 3,
      });

      const undo = await rescheduleCalendarItemViaRpc(deps, item, '2026-12-25');
      expect(undo).toMatchObject({
        kind: 'block-reminder',
        blockId: 'real-block-id',
        time: '19:00',
        alarm: false,
      });

      // Defensive path: taskId set, hasTask false, no pageId -> returns null.
      const malformed = makeItem({
        hasTask: false,
        hasReminder: true,
        taskId: 'orphan-id',
        pageId: undefined,
        line: undefined,
      });
      expect(await rescheduleCalendarItemViaRpc(deps, malformed, '2026-12-25')).toBeNull();
    });
  });
});
