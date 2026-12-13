import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  buildAndroidRemindersFromCalendar,
  createMockTransport,
  type CalendarItem,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { stripRenderedTaskMetadata } from '@/shell/BlockItem';
import { useAppStore } from '@/store/appStore';
import { CalendarDayView } from './CalendarDayView';
import { deduplicateCalendarItems } from './calendarHelpers';
import { JournalView } from './JournalView';
import { computeOneHourAheadSpec, TasksView } from './TasksView';

function createSpyClient(
  override?: (
    method: RpcMethodName,
    params: unknown,
    base: RpcTransport,
  ) => Promise<unknown> | undefined,
) {
  const calls: Array<{ method: string; params: unknown }> = [];
  const base = createMockTransport({ language: 'pl' });
  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method: String(method), params });
      const custom = override ? await override(method, params, base) : undefined;
      if (custom !== undefined) {
        return custom as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe: (l) => base.subscribe(l),
    dispose: () => base.dispose?.(),
  };
  return { client: new BrulionClient(transport), calls };
}

describe('Journal missed-reminders banner regressions', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('uses real taskId for Done, real 0-based line + truthful duration for Snooze, omits Done on non-task reminders, opens source note, and persists dismiss', async () => {
    const dismissed = new Set<string>();
    let snoozeResult = true;
    const { client, calls } = createSpyClient(async (method, params, base) => {
      if (method === 'journal.dayContext') {
        const res = (await base.call(method, params as RpcParams<'journal.dayContext'>)) as RpcResult<'journal.dayContext'>;
        return {
          ...res,
          missedReminders: [
            {
              id: 'missed:journals/2026-12-13.md:L5:2026-12-13T09:00',
              text: 'Zadzwonić do przychodni',
              when: 'dziś 09:00',
              alarm: true,
              pageId: 'journals/2026-12-13.md',
              pageTitle: '2026-12-13',
              line: 5,
              taskId: 'task-1',
            },
            {
              id: 'missed:journals/2026-12-13.md:L8:2026-12-13T14:00',
              text: 'Spotkanie bez zadania',
              when: 'dziś 14:00',
              alarm: false,
              pageId: 'journals/2026-12-13.md',
              pageTitle: '2026-12-13',
              line: 8,
            },
          ].filter((m) => !dismissed.has(m.id)),
        };
      }
      if (method === 'reminders.snooze') {
        return { snoozed: snoozeResult };
      }
      if (method === 'reminders.dismissMissed') {
        const p = (params ?? {}) as { id?: string; ids?: string[] };
        if (p.id) dismissed.add(p.id);
        for (const id of p.ids ?? []) dismissed.add(id);
        return { dismissed: 1 };
      }
      return undefined;
    });

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      const current = useAppStore.getState().settings;
      if (current) {
        useAppStore.setState({ settings: { ...current, snoozeMinutes: 15 } });
      }
    });

    const { unmount } = render(<JournalView />);
    fireEvent.click(await screen.findByTestId('journal-missed-review'));

    const taskId = 'missed:journals/2026-12-13.md:L5:2026-12-13T09:00';
    const nonTaskId = 'missed:journals/2026-12-13.md:L8:2026-12-13T14:00';

    // Non-task reminder MUST NOT render a broken Done button.
    expect(screen.queryByTestId(`journal-missed-done-${nonTaskId}`)).toBeNull();
    expect(screen.getByTestId(`journal-missed-done-${taskId}`)).toBeInTheDocument();

    // Snooze button displays truthful configured duration ("Odłóż o 15 min"), NOT "Odłóż o 1 h".
    const snoozeBtn = screen.getByTestId(`journal-missed-snooze-${taskId}`);
    expect(snoozeBtn).toHaveTextContent('Odłóż o 15 min');

    // If reminders.snooze returns { snoozed: false }, item stays visible and error toast appears.
    snoozeResult = false;
    fireEvent.click(snoozeBtn);
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.method === 'reminders.snooze' &&
            JSON.stringify(c.params) ===
              JSON.stringify({ pageId: 'journals/2026-12-13.md', line: 5, minutes: 15 }),
        ),
      ).toBe(true);
    });
    expect(screen.getByTestId(`journal-missed-item-${taskId}`)).toBeInTheDocument();
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'danger')).toBe(true);

    // Clicking Done passes item.taskId ("task-1") + done: true, NOT item.id ("missed:...").
    fireEvent.click(screen.getByTestId(`journal-missed-done-${taskId}`));
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.method === 'tasks.toggle' &&
            JSON.stringify(c.params) === JSON.stringify({ taskId: 'task-1', done: true }),
        ),
      ).toBe(true);
    });

    // Clicking title opens source note and sets pendingJumpLine to the exact 0-based line.
    fireEvent.click(screen.getByTestId(`journal-missed-open-${nonTaskId}`));
    await waitFor(() => {
      expect(useAppStore.getState().pendingJumpLine).toEqual({
        pageId: 'journals/2026-12-13.md',
        line: 8,
      });
    });

    // Dismissing the remaining item calls reminders.dismissMissed and persists across remount.
    fireEvent.click(screen.getByTestId(`journal-missed-dismiss-${nonTaskId}`));
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.method === 'reminders.dismissMissed' &&
            JSON.stringify(c.params) === JSON.stringify({ id: nonTaskId }),
        ),
      ).toBe(true);
    });

    unmount();
    render(<JournalView />);
    await waitFor(() => {
      expect(screen.queryByTestId(`journal-missed-item-${nonTaskId}`)).toBeNull();
    });
  });
});

describe('TasksView, CalendarDayView, BlockItem, and Android reminder regressions', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('computes +1h reminder spec across midnight with tomorrow date', () => {
    const lateNight = new Date(2026, 11, 13, 23, 30, 0, 0).getTime();
    expect(computeOneHourAheadSpec(lateNight)).toBe('2026-12-14 00:30');
  });

  it('keeps TasksView reminder popover open while editing time/date/alarm and commits on Save', async () => {
    const { client, calls } = createSpyClient(async (method, params, base) => {
      if (method === 'tasks.list') {
        const res = (await base.call(method, params as RpcParams<'tasks.list'>)) as RpcResult<'tasks.list'>;
        return {
          ...res,
          sections: [
            {
              key: 'today',
              items: [
                {
                  id: 'Zadania.md#L1',
                  text: 'Zadanie z alarmem',
                  done: false,
                  status: 'todo',
                  section: 'today',
                  dueDate: '2026-12-13',
                  dueLabel: 'dziś',
                  reminderLabel: '11:30',
                  reminderDate: '2026-12-13',
                  reminderTime: '11:30',
                  reminderAlarm: true,
                  tags: [],
                  pageId: 'Zadania.md',
                  pageTitle: 'Zadania',
                },
              ],
            },
          ],
        };
      }
      if (method === 'tasks.update') {
        return {
          task: {
            id: 'Zadania.md#L1',
            text: 'Zadanie z alarmem',
            done: false,
            status: 'todo',
            section: 'today',
            reminderLabel: 'jutro 19:45',
            reminderDate: '2026-12-14',
            reminderTime: '19:45',
            reminderAlarm: true,
            tags: [],
            pageId: 'Zadania.md',
            pageTitle: 'Zadania',
          },
          counts: { all: 1, open: 1, overdue: 0, today: 1, reminder: 1, done: 0 },
        };
      }
      return undefined;
    });

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    render(<TasksView />);
    fireEvent.click(await screen.findByText('Zadanie z alarmem'));
    fireEvent.click(await screen.findByTestId('task-detail-reminder-btn'));

    // Popover initializes from existing task reminder fields.
    const dateInput = screen.getByTestId('task-reminder-date-input') as HTMLInputElement;
    const timeInput = screen.getByTestId('task-time-input') as HTMLInputElement;
    const alarmToggle = screen.getByTestId('task-reminder-alarm-toggle') as HTMLInputElement;
    expect(dateInput.value).toBe('2026-12-13');
    expect(timeInput.value).toBe('11:30');
    expect(alarmToggle.checked).toBe(true);

    // Changing time/date does NOT close the popover or send premature RPCs.
    fireEvent.change(dateInput, { target: { value: '2026-12-14' } });
    fireEvent.change(timeInput, { target: { value: '19:45' } });
    expect(screen.getByTestId('task-date-popover')).toBeInTheDocument();
    expect(calls.some((c) => c.method === 'tasks.update')).toBe(false);

    // Clicking Save commits the combined date + time + alarm flag.
    fireEvent.click(screen.getByTestId('task-reminder-apply-btn'));
    await waitFor(() => {
      expect(
        calls.some(
          (c) =>
            c.method === 'tasks.update' &&
            JSON.stringify(c.params) ===
              JSON.stringify({
                taskId: 'Zadania.md#L1',
                reminder: '2026-12-14 19:45',
                alarm: true,
              }),
        ),
      ).toBe(true);
    });
  });

  it('deduplicateCalendarItems preserves hasTask/taskId on merged task+reminders and CalendarDayView toggles real taskId', () => {
    const raw: CalendarItem[] = [
      {
        id: 'cal-2026-12-13-0',
        date: '2026-12-13',
        title: 'Opłacić rachunek',
        kind: 'alarm',
        pageId: 'journals/2026-12-13.md',
        line: 3,
        done: false,
        hasReminder: true,
        isAlarm: true,
        taskId: 'journals/2026-12-13.md#L2',
      },
    ];
    const merged = deduplicateCalendarItems(raw);
    expect(merged).toHaveLength(1);
    expect(merged[0]?.hasTask).toBe(true);
    expect(merged[0]?.hasReminder).toBe(true);
    expect(merged[0]?.isAlarm).toBe(true);
    expect(merged[0]?.taskId).toBe('journals/2026-12-13.md#L2');

    const onToggleTask = vi.fn();
    render(
      <CalendarDayView
        date="2026-12-13"
        today="2026-12-13"
        items={merged}
        externalEvents={[]}
        isMobileShell={false}
        activeEventId={null}
        onOpenPage={() => {}}
        onOpenJournalDay={() => {}}
        onToggleTask={onToggleTask}
        onSelectEvent={() => {}}
        onCreateAtSlot={() => {}}
        onSwipeDay={() => {}}
      />,
    );

    const checkBtn = screen.getByRole('button', { name: /zrobione|done|erledigt/i });
    fireEvent.click(checkBtn);
    expect(onToggleTask).toHaveBeenCalledWith('journals/2026-12-13.md#L2');
  });

  it('stripRenderedTaskMetadata strips ISO T reminders, dated due times, and 🔺 highest priority', () => {
    expect(
      stripRenderedTaskMetadata('Wizyta ⏰ 2026-12-13T14:00 📅 2026-12-14 09:30 🔺'),
    ).toBe('Wizyta');
    expect(stripRenderedTaskMetadata('Zachowaj `⏰ 2026-12-13T14:00` w kodzie 🔺')).toBe(
      'Zachowaj `⏰ 2026-12-13T14:00` w kodzie',
    );
  });

  it('buildAndroidRemindersFromCalendar uses stable IDs, real 0-based line, and includes overdue reminders', () => {
    const nowMs = new Date(2026, 11, 13, 10, 0, 0, 0).getTime();
    const first: CalendarItem = {
      id: 'cal-2026-12-13-0',
      date: '2026-12-13',
      time: '15:00',
      title: 'Zadzwonić do banku',
      kind: 'overdue',
      hasReminder: true,
      isAlarm: true,
      pageId: 'journals/2026-12-13.md',
      line: 4,
      done: false,
    };
    const shifted: CalendarItem = {
      ...first,
      id: 'cal-2026-12-13-7',
    };

    const a = buildAndroidRemindersFromCalendar([first], nowMs, 5);
    const b = buildAndroidRemindersFromCalendar([shifted], nowMs, 5);
    expect(a).toHaveLength(1);
    expect(a[0]?.id).toBe(b[0]?.id);
    expect(a[0]?.line).toBe(3);
    expect(a[0]?.alarm).toBe(true);
    expect(a[0]?.ringMinutes).toBe(5);
  });
});
