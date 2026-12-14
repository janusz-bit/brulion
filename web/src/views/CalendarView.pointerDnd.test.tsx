import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type CalendarItem,
  type EditorBlock,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CalendarView } from './CalendarView';
import { CalendarWeekGrid } from './CalendarWeekGrid';
import type { MergedCalendarItem } from './calendarHelpers';

function makePointerEvent(
  type: string,
  options: {
    pointerType?: 'mouse' | 'touch' | 'pen';
    pointerId?: number;
    button?: number;
    buttons?: number;
    clientX?: number;
    clientY?: number;
    isPrimary?: boolean;
  } = {},
): MouseEvent {
  const {
    pointerType = 'mouse',
    pointerId = 1,
    button = 0,
    buttons = type === 'pointerup' || type === 'pointercancel' ? 0 : 1,
    clientX = 0,
    clientY = 0,
    isPrimary = true,
  } = options;
  const ev = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    button,
    buttons,
    clientX,
    clientY,
  });
  Object.defineProperty(ev, 'pointerType', { value: pointerType });
  Object.defineProperty(ev, 'pointerId', { value: pointerId });
  Object.defineProperty(ev, 'isPrimary', { value: isPrimary });
  return ev;
}

function mockRect(el: HTMLElement, rect: { left: number; top: number; width: number; height: number }) {
  vi.spyOn(el, 'getBoundingClientRect').mockReturnValue({
    x: rect.left,
    y: rect.top,
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
    right: rect.left + rect.width,
    bottom: rect.top + rect.height,
    toJSON: () => ({}),
  });
}

function createCalendarDndTransport() {
  const base = createMockTransport({ language: 'pl' });
  const rpcCalls: Array<{ method: RpcMethodName; params: unknown }> = [];

  let calItems: CalendarItem[] = [
    {
      id: 'cal-task-1',
      date: '2026-12-09',
      title: 'Zażółć gęślą jaźń — raport',
      kind: 'task',
      pageId: 'Journals/2026-12-09.md',
      line: 2,
      done: false,
      taskId: 'Journals/2026-12-09.md#L1',
    },
    {
      id: 'cal-rem-1',
      date: '2026-12-09',
      time: '14:30',
      title: 'Zadzwonić do Łucji',
      kind: 'reminder',
      hasReminder: true,
      pageId: 'Journals/2026-12-09.md',
      line: 3,
    },
    {
      id: 'cal-journal-1',
      date: '2026-12-09',
      title: '2026-12-09',
      kind: 'event',
      pageId: 'Journals/2026-12-09.md',
    },
  ];

  const blocksByPage: Record<string, EditorBlock[]> = {
    'Journals/2026-12-09.md': [
      {
        id: 'blk-1',
        indent: 0,
        text: 'Zażółć gęślą jaźń — raport 📅 2026-12-09',
        isTask: true,
        done: false,
        dueIso: '2026-12-09',
        taskId: 'Journals/2026-12-09.md#L1',
        line: 1,
      },
      {
        id: 'blk-2',
        indent: 0,
        text: 'Zadzwonić do Łucji ⏰ 2026-12-09 14:30',
        reminderIso: '2026-12-09',
        reminderTime: '14:30',
        line: 2,
      },
    ],
  };

  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      rpcCalls.push({ method, params });
      if (method === 'calendar.range') {
        const p = params as RpcParams<'calendar.range'>;
        return {
          start: p.start,
          end: p.end,
          today: '2026-12-09',
          items: calItems.filter((it) => it.date >= p.start && it.date <= p.end),
        } as RpcResult<M>;
      }
      if (method === 'editor.blocks') {
        const p = params as RpcParams<'editor.blocks'>;
        return {
          pageId: p.pageId,
          mode: 'outline',
          blocks: (blocksByPage[p.pageId] ?? []).map((b) => ({ ...b })),
          source: '',
        } as RpcResult<M>;
      }
      if (method === 'tasks.update') {
        const p = params as RpcParams<'tasks.update'>;
        const nextDate = p.due || p.scheduled || p.reminder?.slice(0, 10);
        if (nextDate) {
          calItems = calItems.map((it) =>
            it.taskId === p.taskId ? { ...it, date: nextDate } : it,
          );
          const pageBlocks = blocksByPage['Journals/2026-12-09.md']!;
          for (const b of pageBlocks) {
            if (b.taskId === p.taskId) {
              if (p.due) b.dueIso = p.due;
              if (p.scheduled) b.scheduledIso = p.scheduled;
            }
          }
        }
        return {
          task: {
            id: p.taskId,
            text: 'Zażółć gęślą jaźń — raport',
            done: false,
            section: 'thisWeek',
            dueDate: nextDate,
            pageId: 'Journals/2026-12-09.md',
            pageTitle: '2026-12-09',
          },
          counts: { overdue: 0, today: 1, tomorrow: 0, thisWeek: 1, later: 0, done: 0 },
        } as RpcResult<M>;
      }
      if (method === 'editor.command') {
        const p = params as RpcParams<'editor.command'>;
        const cmd = p.command;
        if (cmd.type === 'setBlockDate' && cmd.kind === 'reminder' && cmd.date) {
          calItems = calItems.map((it) =>
            it.id === 'cal-rem-1' ? { ...it, date: cmd.date!, ...(cmd.time ? { time: cmd.time } : {}) } : it,
          );
          const pageBlocks = blocksByPage[p.pageId] ?? [];
          for (const b of pageBlocks) {
            if (b.id === cmd.blockId) {
              b.reminderIso = cmd.date;
              if (cmd.time) b.reminderTime = cmd.time;
            }
          }
        }
        return {
          pageId: p.pageId,
          mode: 'outline',
          blocks: (blocksByPage[p.pageId] ?? []).map((b) => ({ ...b })),
          source: '',
        } as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };

  return { transport, rpcCalls };
}

describe('CalendarView & CalendarWeekGrid Pointer Events drag-to-reschedule', () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute('data-mobile-shell');
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    useAppStore.getState().dispose();
    document.documentElement.removeAttribute('data-mobile-shell');
    vi.restoreAllMocks();
  });

  it('drags a month-grid task pill to another day with mouse, updates via tasks.update, and restores via Undo', async () => {
    const { transport, rpcCalls } = createCalendarDndTransport();
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({ selectedCalendarDate: '2026-12-09', calendarToday: '2026-12-09' });

    render(<CalendarView />);
    const grid = await screen.findByTestId('calendar-grid');
    const pill = await within(grid).findByText('Zażółć gęślą jaźń — raport');
    const pillEl = pill.closest<HTMLElement>('.calendar-pill')!;
    const day12 = grid.querySelector<HTMLElement>('.calendar-cell[data-date="2026-12-12"]')!;

    mockRect(pillEl, { left: 200, top: 200, width: 100, height: 22 });
    mockRect(day12, { left: 500, top: 200, width: 120, height: 90 });

    rpcCalls.length = 0;
    fireEvent(pillEl, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 1, clientX: 220, clientY: 210 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 1, clientX: 540, clientY: 230 }));

    expect(day12).toHaveAttribute('data-drop-target', 'true');
    expect(screen.getByTestId('pointer-drag-ghost')).toHaveTextContent('Zażółć gęślą jaźń — raport');

    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'mouse', pointerId: 1, clientX: 540, clientY: 230 }));

    await waitFor(() => {
      expect(
        rpcCalls.some(
          (c) =>
            c.method === 'tasks.update' &&
            (c.params as RpcParams<'tasks.update'>).taskId === 'Journals/2026-12-09.md#L1' &&
            (c.params as RpcParams<'tasks.update'>).due === '2026-12-12',
        ),
      ).toBe(true);
    });
    await waitFor(() => {
      expect(within(day12).getByText('Zażółć gęślą jaźń — raport')).toBeInTheDocument();
    });

    // Undo restores previous date 2026-12-09 cleanly
    const toast = useAppStore.getState().toasts.at(-1);
    expect(toast?.actionLabel).toBe('Cofnij');
    rpcCalls.length = 0;
    act(() => {
      toast?.onAction?.();
    });

    await waitFor(() => {
      expect(
        rpcCalls.some(
          (c) =>
            c.method === 'tasks.update' &&
            (c.params as RpcParams<'tasks.update'>).taskId === 'Journals/2026-12-09.md#L1' &&
            (c.params as RpcParams<'tasks.update'>).due === '2026-12-09',
        ),
      ).toBe(true);
    });
    expect(useAppStore.getState().toasts.some((item) => item.id === toast?.id)).toBe(false);
  });

  it('supports touch long-press drag of a standalone reminder in month view and cancels on scroll > 8px', async () => {
    const { transport, rpcCalls } = createCalendarDndTransport();
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({ selectedCalendarDate: '2026-12-09', calendarToday: '2026-12-09' });

    render(<CalendarView />);
    const grid = await screen.findByTestId('calendar-grid');
    await within(grid).findByText('Zadzwonić do Łucji');

    vi.useFakeTimers();

    const remEl = within(grid).getByText('Zadzwonić do Łucji').closest<HTMLElement>('.calendar-pill')!;
    const day11 = grid.querySelector<HTMLElement>('.calendar-cell[data-date="2026-12-11"]')!;
    mockRect(remEl, { left: 200, top: 225, width: 100, height: 22 });
    mockRect(day11, { left: 400, top: 200, width: 120, height: 90 });

    // Scroll movement > 8px cancels touch long-press
    rpcCalls.length = 0;
    fireEvent(remEl, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 5, clientX: 220, clientY: 230 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'touch', pointerId: 5, clientX: 220, clientY: 245 }));
    act(() => {
      vi.advanceTimersByTime(450);
    });
    expect(screen.queryByTestId('pointer-drag-ghost')).toBeNull();
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 5, clientX: 430, clientY: 230 }));
    expect(rpcCalls.filter((c) => c.method === 'editor.command')).toHaveLength(0);

    // Stationary touch long-press >= 350ms drags standalone reminder onto 2026-12-11
    fireEvent(remEl, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 6, clientX: 220, clientY: 230 }));
    act(() => {
      vi.advanceTimersByTime(360);
    });
    expect(screen.getByTestId('pointer-drag-ghost')).toHaveTextContent('Zadzwonić do Łucji');
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'touch', pointerId: 6, clientX: 430, clientY: 230 }));
    expect(day11).toHaveAttribute('data-drop-target', 'true');
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 6, clientX: 430, clientY: 230 }));

    vi.useRealTimers();
    await waitFor(() => {
      expect(
        rpcCalls.some(
          (c) =>
            c.method === 'editor.command' &&
            (c.params as RpcParams<'editor.command'>).command.type === 'setBlockDate' &&
            ((c.params as RpcParams<'editor.command'>).command as { date?: string; time?: string }).date === '2026-12-11' &&
            ((c.params as RpcParams<'editor.command'>).command as { date?: string; time?: string }).time === '14:30',
        ),
      ).toBe(true);
    });
  });

  it('supports CalendarWeekGrid mouse and touch long-press drag across day columns while keeping click open intact', async () => {
    vi.useFakeTimers();
    const onReschedule = vi.fn().mockResolvedValue(undefined);
    const onOpenPage = vi.fn();
    const onSwipePeriod = vi.fn();

    const weekItems: MergedCalendarItem[] = [
      {
        id: 'w-task-1',
        date: '2026-12-08',
        title: 'Śledź postępy wdrożenia',
        kind: 'task',
        pageId: 'Projekty/Plan.md',
        line: 2,
        taskId: 'Projekty/Plan.md#L1',
        done: false,
        hasTask: true,
        hasReminder: false,
        isOverdue: false,
        isAlarm: false,
        mergedIds: ['w-task-1'],
      },
      {
        id: 'w-rem-1',
        date: '2026-12-09',
        time: '10:00',
        reminderTime: '10:00',
        title: 'Spotkanie z Łukaszem',
        kind: 'reminder',
        pageId: 'Journals/2026-12-09.md',
        line: 4,
        hasTask: false,
        hasReminder: true,
        isOverdue: false,
        isAlarm: false,
        mergedIds: ['w-rem-1'],
      },
    ];

    render(
      <CalendarWeekGrid
        weekDays={[
          '2026-12-07',
          '2026-12-08',
          '2026-12-09',
          '2026-12-10',
          '2026-12-11',
          '2026-12-12',
          '2026-12-13',
        ]}
        today="2026-12-09"
        selectedDate="2026-12-09"
        items={weekItems}
        externalEvents={[]}
        weekdayShortLabels={['Pn', 'Wt', 'Śr', 'Cz', 'Pt', 'So', 'Nd']}
        isMobileShell={false}
        activeEventId={null}
        onSelectDate={vi.fn()}
        onOpenDayView={vi.fn()}
        onOpenPage={onOpenPage}
        onSelectEvent={vi.fn()}
        onCreateAtSlot={vi.fn()}
        onSwipePeriod={onSwipePeriod}
        onRescheduleItem={onReschedule}
      />,
    );

    const grid = screen.getByTestId('calendar-week-grid');
    const allDayTask = within(grid).getByText('Śledź postępy wdrożenia').closest<HTMLElement>('button')!;
    const timedRem = within(grid).getByText('Spotkanie z Łukaszem').closest<HTMLElement>('button')!;
    const thuCol = grid.querySelector<HTMLElement>('.calendar-timeline__col[data-dnd-week-day="2026-12-10"]')!;
    const friCol = grid.querySelector<HTMLElement>('.calendar-timeline__col[data-dnd-week-day="2026-12-11"]')!;

    expect(thuCol).not.toBeNull();
    expect(friCol).not.toBeNull();
    mockRect(allDayTask, { left: 120, top: 80, width: 100, height: 22 });
    mockRect(timedRem, { left: 240, top: 500, width: 100, height: 32 });
    mockRect(thuCol, { left: 360, top: 100, width: 110, height: 900 });
    mockRect(friCol, { left: 480, top: 100, width: 110, height: 900 });

    // Normal click still opens the page
    fireEvent.click(allDayTask);
    expect(onOpenPage).toHaveBeenCalledWith('Projekty/Plan.md');

    // Mouse drag all-day task to Thursday column (2026-12-10)
    fireEvent(allDayTask, makePointerEvent('pointerdown', { pointerType: 'mouse', pointerId: 30, clientX: 140, clientY: 90 }));
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'mouse', pointerId: 30, clientX: 400, clientY: 200 }));
    expect(thuCol).toHaveAttribute('data-drop-target', 'true');
    expect(screen.getByTestId('pointer-drag-ghost')).toHaveTextContent('Śledź postępy wdrożenia');
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'mouse', pointerId: 30, clientX: 400, clientY: 200 }));
    expect(onReschedule).toHaveBeenCalledWith(weekItems[0], '2026-12-10');

    // Touch long-press drag timed reminder to Friday column (2026-12-11)
    onReschedule.mockClear();
    fireEvent(timedRem, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 31, clientX: 260, clientY: 510 }));
    act(() => {
      vi.advanceTimersByTime(360);
    });
    expect(timedRem).toHaveAttribute('data-dragging', 'true');
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'touch', pointerId: 31, clientX: 520, clientY: 510 }));
    expect(friCol).toHaveAttribute('data-drop-target', 'true');
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 31, clientX: 520, clientY: 510 }));
    expect(onReschedule).toHaveBeenCalledWith(weekItems[1], '2026-12-11');
    expect(onSwipePeriod).not.toHaveBeenCalled();
  });

  it('reschedules scheduled-only tasks via scheduled field, supports mobile day-panel touch drag, Ctrl+Z Undo, Escape cancel, and ignores journal entries', async () => {
    const base = createMockTransport({ language: 'pl' });
    const rpcCalls: Array<{ method: RpcMethodName; params: unknown }> = [];
    let calItems: CalendarItem[] = [
      {
        id: 'cal-sched-1',
        date: '2026-12-09',
        title: 'Zaplanować wyjazd w Góry Świętokrzyskie',
        kind: 'task',
        pageId: 'Projekty/Wyjazd.md',
        line: 2,
        done: false,
        taskId: 'Projekty/Wyjazd.md#L1',
      },
      {
        id: 'cal-journal-only',
        date: '2026-12-09',
        title: '2026-12-09',
        kind: 'event',
        pageId: 'Journals/2026-12-09.md',
      },
    ];
    const blocks: EditorBlock[] = [
      {
        id: 'blk-sched',
        indent: 0,
        text: 'Zaplanować wyjazd w Góry Świętokrzyskie ⏳ 2026-12-09',
        isTask: true,
        done: false,
        scheduledIso: '2026-12-09',
        taskId: 'Projekty/Wyjazd.md#L1',
        line: 1,
      },
    ];
    const transport: RpcTransport = {
      kind: 'mock',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        rpcCalls.push({ method, params });
        if (method === 'calendar.range') {
          const p = params as RpcParams<'calendar.range'>;
          return {
            start: p.start,
            end: p.end,
            today: '2026-12-09',
            items: calItems.filter((it) => it.date >= p.start && it.date <= p.end),
          } as RpcResult<M>;
        }
        if (method === 'editor.blocks') {
          return { pageId: 'Projekty/Wyjazd.md', mode: 'outline', blocks, source: '' } as RpcResult<M>;
        }
        if (method === 'tasks.update') {
          const p = params as RpcParams<'tasks.update'>;
          const nextDate = p.scheduled || p.due;
          if (nextDate) {
            calItems = calItems.map((it) =>
              it.taskId === p.taskId ? { ...it, date: nextDate } : it,
            );
            blocks[0]!.scheduledIso = nextDate;
          }
          return {
            task: {
              id: p.taskId,
              text: 'Zaplanować wyjazd w Góry Świętokrzyskie',
              done: false,
              section: 'thisWeek',
              scheduledDate: nextDate,
              pageId: 'Projekty/Wyjazd.md',
              pageTitle: 'Wyjazd',
            },
            counts: { overdue: 0, today: 1, tomorrow: 0, thisWeek: 1, later: 0, done: 0 },
          } as RpcResult<M>;
        }
        return base.call(method, params);
      },
      subscribe: base.subscribe.bind(base),
    };

    document.documentElement.setAttribute('data-mobile-shell', 'true');
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    useAppStore.setState({ selectedCalendarDate: '2026-12-09', calendarToday: '2026-12-09' });

    render(<CalendarView />);
    const grid = await screen.findByTestId('calendar-grid');
    const panel = await screen.findByTestId('calendar-day-panel');
    await within(panel).findByText('Zaplanować wyjazd w Góry Świętokrzyskie');

    // Journal entry row in day panel must NOT be draggable.
    const journalBtn = within(panel)
      .getByTestId('calendar-journal-badge')
      .closest<HTMLElement>('button')!;
    expect(journalBtn).not.toHaveAttribute('data-dnd-draggable', 'true');

    vi.useFakeTimers();

    const schedRow = within(panel)
      .getByText('Zaplanować wyjazd w Góry Świętokrzyskie')
      .closest<HTMLElement>('button')!;
    const day15 = grid.querySelector<HTMLElement>('.calendar-cell[data-date="2026-12-15"]')!;
    mockRect(schedRow, { left: 16, top: 500, width: 320, height: 48 });
    mockRect(day15, { left: 120, top: 200, width: 48, height: 52 });

    // Escape cancels active drag cleanly without calling tasks.update.
    rpcCalls.length = 0;
    fireEvent(schedRow, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 40, clientX: 80, clientY: 520 }));
    act(() => {
      vi.advanceTimersByTime(360);
    });
    expect(screen.getByTestId('pointer-drag-ghost')).toHaveTextContent('Zaplanować wyjazd');
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('pointer-drag-ghost')).toBeNull();
    expect(rpcCalls.filter((c) => c.method === 'tasks.update')).toHaveLength(0);

    // Touch long-press drag from mobile day panel up onto month cell 2026-12-15 updates `scheduled` (not `due`).
    fireEvent(schedRow, makePointerEvent('pointerdown', { pointerType: 'touch', pointerId: 41, clientX: 80, clientY: 520 }));
    act(() => {
      vi.advanceTimersByTime(360);
    });
    fireEvent(window, makePointerEvent('pointermove', { pointerType: 'touch', pointerId: 41, clientX: 140, clientY: 220 }));
    expect(day15).toHaveAttribute('data-drop-target', 'true');
    fireEvent(window, makePointerEvent('pointerup', { pointerType: 'touch', pointerId: 41, clientX: 140, clientY: 220 }));

    vi.useRealTimers();
    await waitFor(() => {
      expect(
        rpcCalls.some((c) => {
          if (c.method !== 'tasks.update') return false;
          const p = c.params as RpcParams<'tasks.update'>;
          return p.taskId === 'Projekty/Wyjazd.md#L1' && p.scheduled === '2026-12-15' && p.due === undefined;
        }),
      ).toBe(true);
    });

    // Ctrl+Z restores scheduled date back to 2026-12-09.
    rpcCalls.length = 0;
    fireEvent.keyDown(window, { key: 'z', ctrlKey: true });
    await waitFor(() => {
      expect(
        rpcCalls.some((c) => {
          if (c.method !== 'tasks.update') return false;
          const p = c.params as RpcParams<'tasks.update'>;
          return p.taskId === 'Projekty/Wyjazd.md#L1' && p.scheduled === '2026-12-09';
        }),
      ).toBe(true);
    });
  });
});
