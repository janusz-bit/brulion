import type { BrulionClient, EditorBlock, TaskSection, TasksUpdateParams } from '@/rpc';
import { markdownToPreviewText } from '@/shell/plainText';
import type { MergedCalendarItem } from './calendarHelpers';

/** Returns true when a vault calendar item (task, overdue, reminder, or alarm) can be rescheduled. */
export function isCalendarItemReschedulable(item: MergedCalendarItem): boolean {
  const isJournal = item.kind === 'event' && !item.time && !item.hasTask && !item.hasReminder;
  if (isJournal) return false;
  return Boolean(item.taskId || (item.pageId && typeof item.line === 'number' && item.line > 0));
}

export type CalendarRescheduleUndoAction =
  | {
      kind: 'task';
      taskId: string;
      title: string;
      fromDate: string;
      toDate: string;
      params: TasksUpdateParams;
      startBlock?: { pageId: string; blockId: string; date: string };
      undone?: boolean;
    }
  | {
      kind: 'block-reminder';
      pageId: string;
      blockId: string;
      title: string;
      fromDate: string;
      toDate: string;
      time?: string;
      alarm?: boolean;
      undone?: boolean;
    };

export interface CalendarRescheduleDeps {
  client: BrulionClient;
  updateTask: (params: TasksUpdateParams) => Promise<unknown>;
  taskSections: TaskSection[];
}

/**
 * Reschedules a vault task or standalone reminder/alarm to `targetDate` (`YYYY-MM-DD`) via existing
 * RPC methods (`tasks.update` for tasks, `editor.command` `setBlockDate` for standalone reminders
 * and start-only tasks), preserving any time/alarm metadata and returning an exact Undo action.
 */
export async function rescheduleCalendarItemViaRpc(
  deps: CalendarRescheduleDeps,
  item: MergedCalendarItem,
  targetDate: string,
): Promise<CalendarRescheduleUndoAction | null> {
  if (!targetDate || targetDate === item.date || !isCalendarItemReschedulable(item)) {
    return null;
  }

  const displayTitle = markdownToPreviewText(item.title);
  const zeroLine = typeof item.line === 'number' && item.line > 0 ? Math.floor(item.line) - 1 : -1;

  let matchedBlock: EditorBlock | undefined;
  if (item.pageId) {
    try {
      const state = await deps.client.call('editor.blocks', { pageId: item.pageId });
      matchedBlock = state.blocks.find(
        (b) =>
          (item.taskId && b.taskId === item.taskId) ||
          (zeroLine >= 0 && b.line === zeroLine),
      );
    } catch {
      // Some lightweight mock transports may not populate editor.blocks for every pageId.
    }
  }

  if (item.hasTask && item.taskId) {
    const matchedTask = deps.taskSections
      .flatMap((sec) => sec.items)
      .find((t) => t.id === item.taskId);

    let updateDue = matchedBlock?.dueIso === item.date || matchedTask?.dueDate === item.date;
    const updateScheduled =
      matchedBlock?.scheduledIso === item.date || matchedTask?.scheduledDate === item.date;
    const updateStart = !updateDue && !updateScheduled && matchedBlock?.startIso === item.date;
    const updateReminder =
      item.hasReminder ||
      matchedBlock?.reminderIso === item.date ||
      matchedTask?.reminderDate === item.date;

    if (!updateDue && !updateScheduled && !updateStart && !updateReminder) {
      updateDue = true;
    }

    const remTime =
      matchedBlock?.reminderTime ?? matchedTask?.reminderTime ?? item.reminderTime ?? item.time;
    const remAlarm =
      matchedBlock?.reminderAlarm ??
      matchedTask?.reminderAlarm ??
      (item.isAlarm ? true : undefined);

    let startBlockUndo: { pageId: string; blockId: string; date: string } | undefined;
    if (updateStart && item.pageId && matchedBlock) {
      await deps.client.call('editor.command', {
        pageId: item.pageId,
        command: {
          type: 'setBlockDate',
          blockId: matchedBlock.id,
          kind: 'start',
          date: targetDate,
        },
      });
      startBlockUndo = { pageId: item.pageId, blockId: matchedBlock.id, date: item.date };
    }

    const forwardParams: TasksUpdateParams = {
      taskId: item.taskId,
      ...(updateDue ? { due: targetDate } : {}),
      ...(updateScheduled ? { scheduled: targetDate } : {}),
      ...(updateReminder
        ? {
            reminder: remTime ? `${targetDate} ${remTime}` : targetDate,
            ...(remAlarm !== undefined ? { alarm: remAlarm } : {}),
          }
        : {}),
    };

    const undoParams: TasksUpdateParams = {
      taskId: item.taskId,
      ...(updateDue ? { due: item.date } : {}),
      ...(updateScheduled ? { scheduled: item.date } : {}),
      ...(updateReminder
        ? {
            reminder: remTime ? `${item.date} ${remTime}` : item.date,
            ...(remAlarm !== undefined ? { alarm: remAlarm } : {}),
          }
        : {}),
    };

    if (updateDue || updateScheduled || updateReminder) {
      await deps.updateTask(forwardParams);
    }

    return {
      kind: 'task',
      taskId: item.taskId,
      title: displayTitle,
      fromDate: item.date,
      toDate: targetDate,
      params: undoParams,
      ...(startBlockUndo ? { startBlock: startBlockUndo } : {}),
    };
  }

  // Standalone non-task reminder or alarm on a specific note line.
  if (item.pageId && zeroLine >= 0) {
    const blockId = matchedBlock?.id ?? `line-${zeroLine}`;
    const remTime = matchedBlock?.reminderTime ?? item.reminderTime ?? item.time;
    const remAlarm = matchedBlock?.reminderAlarm ?? (item.isAlarm ? true : undefined);

    await deps.client.call('editor.command', {
      pageId: item.pageId,
      command: {
        type: 'setBlockDate',
        blockId,
        kind: 'reminder',
        date: targetDate,
        ...(remTime ? { time: remTime } : {}),
        ...(remAlarm !== undefined ? { alarm: remAlarm } : {}),
      },
    });

    return {
      kind: 'block-reminder',
      pageId: item.pageId,
      blockId,
      title: displayTitle,
      fromDate: item.date,
      toDate: targetDate,
      ...(remTime ? { time: remTime } : {}),
      ...(remAlarm !== undefined ? { alarm: remAlarm } : {}),
    };
  }

  return null;
}

/** Restores the previous date of a rescheduled calendar item via existing RPC methods. */
export async function undoCalendarRescheduleViaRpc(
  deps: Pick<CalendarRescheduleDeps, 'client' | 'updateTask'>,
  action: CalendarRescheduleUndoAction,
): Promise<void> {
  if (action.kind === 'task') {
    if (action.startBlock) {
      await deps.client.call('editor.command', {
        pageId: action.startBlock.pageId,
        command: {
          type: 'setBlockDate',
          blockId: action.startBlock.blockId,
          kind: 'start',
          date: action.startBlock.date,
        },
      });
    }
    if (action.params.due || action.params.scheduled || action.params.reminder) {
      await deps.updateTask(action.params);
    }
    return;
  }

  await deps.client.call('editor.command', {
    pageId: action.pageId,
    command: {
      type: 'setBlockDate',
      blockId: action.blockId,
      kind: 'reminder',
      date: action.fromDate,
      ...(action.time ? { time: action.time } : {}),
      ...(action.alarm !== undefined ? { alarm: action.alarm } : {}),
    },
  });
}
