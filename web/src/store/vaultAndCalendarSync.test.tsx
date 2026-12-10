import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CalendarItem,
  type JournalDayContextResult,
  type NotificationItem,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type UpcomingReminder,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

interface StatefulSyncTransportOptions {
  today?: string;
}

function createStatefulSyncTransport(options?: StatefulSyncTransportOptions): RpcTransport {
  const today = options?.today ?? '2026-12-10';
  const base = createMockTransport({ language: 'en' });

  let activeVaultPath = '/vault-seeded';
  let activeVaultName = 'Seeded Vault';

  const seededAlarm: UpcomingReminder = {
    id: 'rem-1800',
    title: 'Explore outliner shortcuts',
    time: '18:00',
    countdown: 'in 6h',
    isAlarm: true,
    pageId: `journals/${today}.md`,
  };

  let seededCalendarItems: CalendarItem[] = [
    {
      id: 'cal-seeded-alarm',
      date: today,
      time: '18:00',
      title: 'Explore outliner shortcuts',
      kind: 'alarm',
      pageId: `journals/${today}.md`,
      done: false,
    },
  ];

  let seededNextAlarm: UpcomingReminder | null = seededAlarm;

  let seededNotifications: NotificationItem[] = [
    {
      id: 'notif-seeded-1',
      kind: 'reminder',
      title: 'Explore outliner shortcuts',
      body: '18:00 alarm',
      timestamp: '18:00',
      read: false,
      target: { destination: 'journal' },
    },
  ];

  let seededDayContext: JournalDayContextResult = {
    date: today,
    yearAgo: [],
    dayPlan: [
      {
        id: 'plan-1800',
        time: '18:00',
        title: 'Explore outliner shortcuts',
        kind: 'reminder',
        pageId: `journals/${today}.md`,
        pageTitle: today,
        done: false,
        alarm: true,
      },
    ],
    dayTasks: [
      {
        id: 'task-seeded-1',
        text: 'Explore outliner shortcuts',
        done: false,
        overdue: false,
        pageId: `journals/${today}.md`,
        pageTitle: today,
      },
      {
        id: 'task-seeded-2',
        text: 'Review weekly goals',
        done: false,
        overdue: false,
        pageId: `journals/${today}.md`,
        pageTitle: today,
      },
    ],
    missedReminders: [],
  };

  const isEmptyVault = () => activeVaultPath !== '/vault-seeded';

  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      if (method === 'app.bootstrap') {
        const res = (await base.call(method, params)) as RpcResult<'app.bootstrap'>;
        return {
          ...res,
          platform: 'web',
          vaultPath: activeVaultPath,
          vaultName: activeVaultName,
        } as RpcResult<M>;
      }

      if (method === 'vault.create') {
        const p = params as RpcParams<'vault.create'>;
        activeVaultPath = p.path;
        activeVaultName = p.name;
        return {
          open: true,
          path: activeVaultPath,
          name: activeVaultName,
          pageCount: 0,
          recentVaults: [
            { name: activeVaultName, path: activeVaultPath, lastOpened: today },
            { name: 'Seeded Vault', path: '/vault-seeded', lastOpened: today },
          ],
        } as RpcResult<M>;
      }

      if (method === 'vault.open') {
        const p = params as RpcParams<'vault.open'>;
        activeVaultPath = p.path;
        activeVaultName = p.path === '/vault-seeded' ? 'Seeded Vault' : 'Pusty Brulion ąćęłńóśźż';
        return {
          open: true,
          path: activeVaultPath,
          name: activeVaultName,
          pageCount: isEmptyVault() ? 0 : 2,
          recentVaults: [
            { name: activeVaultName, path: activeVaultPath, lastOpened: today },
            { name: 'Seeded Vault', path: '/vault-seeded', lastOpened: today },
          ],
        } as RpcResult<M>;
      }

      if (method === 'tasks.add') {
        const p = params as RpcParams<'tasks.add'>;
        const itemDate = p.due === 'today' || !p.due ? today : p.due;
        const reminderTime = p.reminder?.includes(' ')
          ? p.reminder.split(' ')[1]
          : p.reminder;

        if (!isEmptyVault()) {
          if (reminderTime) {
            seededCalendarItems = [
              ...seededCalendarItems,
              {
                id: `cal-rem-${seededCalendarItems.length + 1}`,
                date: itemDate,
                time: reminderTime,
                title: p.text,
                kind: p.alarm ? 'alarm' : 'reminder',
                pageId: `journals/${itemDate}.md`,
                done: false,
              },
            ];
            if (!seededNextAlarm || reminderTime < seededNextAlarm.time) {
              seededNextAlarm = {
                id: `rem-${reminderTime}`,
                title: p.text,
                time: reminderTime,
                countdown: reminderTime === '12:00' ? 'in 18 min' : 'in 1h',
                isAlarm: Boolean(p.alarm),
                pageId: `journals/${itemDate}.md`,
              };
            }
            seededNotifications = [
              {
                id: `notif-${reminderTime}`,
                kind: 'reminder',
                title: p.text,
                body: `${reminderTime} reminder`,
                timestamp: reminderTime,
                read: false,
                target: { destination: 'journal' },
              },
              ...seededNotifications,
            ];
            seededDayContext = {
              ...seededDayContext,
              dayPlan: [
                {
                  id: `plan-${reminderTime}`,
                  time: reminderTime,
                  title: p.text,
                  kind: 'reminder',
                  pageId: `journals/${itemDate}.md`,
                  pageTitle: itemDate,
                  done: false,
                  alarm: Boolean(p.alarm),
                },
                ...seededDayContext.dayPlan,
              ],
            };
          } else {
            seededCalendarItems = [
              ...seededCalendarItems,
              {
                id: `cal-task-${seededCalendarItems.length + 1}`,
                date: itemDate,
                title: p.text,
                kind: 'task',
                pageId: `journals/${itemDate}.md`,
                done: false,
              },
            ];
            seededDayContext = {
              ...seededDayContext,
              dayTasks: [
                ...seededDayContext.dayTasks,
                {
                  id: `task-new-${seededDayContext.dayTasks.length + 1}`,
                  text: p.text,
                  done: false,
                  overdue: false,
                  pageId: `journals/${itemDate}.md`,
                  pageTitle: itemDate,
                },
              ],
            };
          }
        }
        return base.call(method, params);
      }

      if (method === 'journal.list') {
        const res = (await base.call(method, params)) as RpcResult<'journal.list'>;
        const todayEntry = {
          date: today,
          pageId: `journals/${today}.md`,
          heading: 'Thursday, 10 December 2026',
          shortDate: '10 Dec',
          isToday: true,
          blocks: [],
        };
        if (isEmptyVault()) {
          return {
            days: [todayEntry],
            totalDaysWithNotes: 0,
            todaySummary: {
              date: today,
              nextAlarm: null,
              overdueCount: 0,
              waitingAgentsCount: 0,
            },
          } as RpcResult<M>;
        }
        return {
          ...res,
          days: [todayEntry],
          todaySummary: {
            date: today,
            nextAlarm: seededNextAlarm,
            overdueCount: 0,
            waitingAgentsCount: 0,
          },
        } as RpcResult<M>;
      }

      if (method === 'journal.dayContext') {
        if (isEmptyVault()) {
          return {
            date: today,
            yearAgo: [],
            dayPlan: [],
            dayTasks: [],
            missedReminders: [],
          } as RpcResult<M>;
        }
        return seededDayContext as RpcResult<M>;
      }

      if (method === 'notifications.list') {
        if (isEmptyVault()) {
          return { items: [], unreadCount: 0 } as RpcResult<M>;
        }
        return {
          items: seededNotifications,
          unreadCount: seededNotifications.filter((n) => !n.read).length,
        } as RpcResult<M>;
      }

      if (method === 'calendar.range') {
        const p = params as RpcParams<'calendar.range'>;
        if (isEmptyVault()) {
          return {
            start: p.start,
            end: p.end,
            today,
            items: [],
          } as RpcResult<M>;
        }
        return {
          start: p.start,
          end: p.end,
          today,
          items: seededCalendarItems.filter((it) => it.date >= p.start && it.date <= p.end),
        } as RpcResult<M>;
      }

      if (method === 'tree.list' && isEmptyVault()) {
        return {
          folders: [],
          favorites: [],
          recent: [],
          totalPages: 0,
          openTasks: 0,
          overdueTasks: 0,
        } as RpcResult<M>;
      }

      if (method === 'tasks.list' && isEmptyVault()) {
        return {
          sections: [],
          counts: { all: 0, open: 0, overdue: 0, today: 0, reminder: 0, done: 0 },
          availableTags: [],
          availablePages: [],
          queryText: 'type:tasks status:open',
        } as RpcResult<M>;
      }

      if (method === 'habits.summary' && isEmptyVault()) {
        return { today, habits: [] } as RpcResult<M>;
      }

      if (method === 'flashcards.due' && isEmptyVault()) {
        return { cards: [], dueCount: 0, reviewedToday: 0 } as RpcResult<M>;
      }

      return base.call(method, params);
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
  vi.restoreAllMocks();
});

describe('Vault switching (M1) and Calendar / Alarm sync (M8)', () => {
  it('M1: creating or switching to an empty vault resets journalDayContext, notifications, calendarItems, upcomingReminder, and other vault-scoped slices', async () => {
    const client = new BrulionClient(createStatefulSyncTransport());
    render(<App client={client} />);

    const journalView = await screen.findByTestId('journal-view');
    await waitFor(() => {
      expect(within(journalView).getByTestId('journal-day-plan')).toHaveTextContent(
        'Explore outliner shortcuts',
      );
      expect(within(journalView).getByTestId('journal-day-tasks')).toHaveTextContent(
        'Review weekly goals',
      );
      expect(useAppStore.getState().notificationsUnreadCount).toBe(1);
      expect(useAppStore.getState().upcomingReminder?.time).toBe('18:00');
      expect(useAppStore.getState().calendarItems.length).toBeGreaterThan(0);
    });

    // Populate searchResults and activePage state to ensure they are also wiped on vault switch.
    useAppStore.setState({
      searchQuery: 'outliner',
      searchResults: [
        {
          id: 'sr-1',
          pageId: 'journals/2026-12-10.md',
          pageTitle: '2026-12-10',
          folderName: 'journals',
          kind: 'journal',
          snippet: 'Explore outliner shortcuts',
          matchedTerms: ['outliner'],
          tags: [],
          extraMatches: 0,
        },
      ],
    });

    await useAppStore.getState().createVault('Pusty Brulion ąćęłńóśźż', '/vault-empty');

    await waitFor(() => {
      const state = useAppStore.getState();
      expect(state.vaultName).toBe('Pusty Brulion ąćęłńóśźż');
      expect(state.journalDayContext?.dayPlan).toEqual([]);
      expect(state.journalDayContext?.dayTasks).toEqual([]);
      expect(state.notifications).toEqual([]);
      expect(state.notificationsUnreadCount).toBe(0);
      expect(state.upcomingReminder).toBeNull();
      expect(state.calendarItems).toEqual([]);
      expect(state.searchResults).toEqual([]);
      expect(state.searchQuery).toBe('');
      expect(state.habits).toEqual([]);
      expect(state.flashcards).toEqual([]);
      expect(state.activePage).toBeNull();
    });

    // UI must no longer display stale seeded notebook entries or alarm.
    expect(within(screen.getByTestId('journal-day-plan')).queryByText('Explore outliner shortcuts')).not.toBeInTheDocument();
    expect(within(screen.getByTestId('journal-day-tasks')).queryByText('Review weekly goals')).not.toBeInTheDocument();
    expect(within(screen.getByTestId('status-bar')).queryByText('18:00')).not.toBeInTheDocument();
  });

  it('M8: adding a task due today and a nearer 12:00 reminder refreshes CalendarView and StatusBar alarm on web platform', async () => {
    const client = new BrulionClient(createStatefulSyncTransport({ today: '2026-12-10' }));
    render(<App client={client} />);

    await screen.findByTestId('journal-view');
    const statusBar = screen.getByTestId('status-bar');
    await waitFor(() => {
      expect(within(statusBar).getByText('18:00')).toBeInTheDocument();
      expect(within(statusBar).getByText('in 6h')).toBeInTheDocument();
    });

    // 1. Add a due-today task (as TasksView does) while not on CalendarView.
    await useAppStore.getState().addTask('Przygotować raport kwartalny ąćęłńóśźż', 'today');

    await waitFor(() => {
      expect(
        useAppStore
          .getState()
          .calendarItems.some((item) => item.title === 'Przygotować raport kwartalny ąćęłńóśźż'),
      ).toBe(true);
    });

    // Navigate to Calendar -> the new task is visible immediately.
    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Calendar' }),
    );
    const calendarView = await screen.findByTestId('calendar-view');
    await waitFor(() => {
      expect(
        within(calendarView).getByTestId('calendar-day-panel'),
      ).toHaveTextContent('Przygotować raport kwartalny ąćęłńóśźż');
    });

    // 2. Click "+ Add" in Calendar, add a Reminder at nearer time 12:00, and submit.
    fireEvent.click(within(calendarView).getByTestId('calendar-add-btn'));
    const addDialog = await screen.findByTestId('calendar-add-dialog');

    fireEvent.change(within(addDialog).getByTestId('calendar-add-title-input'), {
      target: { value: 'Zadzwonić do klienta ąćęłńóśźż' },
    });
    const vaultKind = within(addDialog).getByTestId('calendar-add-vault-kind');
    fireEvent.click(within(vaultKind).getByRole('tab', { name: /Reminder/i }));

    const timeInput = addDialog.querySelector('#cal-add-vault-time') as HTMLInputElement;
    expect(timeInput).not.toBeNull();
    fireEvent.change(timeInput, { target: { value: '12:00' } });

    fireEvent.click(within(addDialog).getByTestId('calendar-add-submit-btn'));

    // Both CalendarView and StatusBar alarm immediately reflect the new 12:00 reminder!
    await waitFor(() => {
      expect(useAppStore.getState().upcomingReminder?.time).toBe('12:00');
      expect(useAppStore.getState().upcomingReminder?.countdown).toBe('in 18 min');
      expect(within(statusBar).getByText('12:00')).toBeInTheDocument();
      expect(within(statusBar).getByText('in 18 min')).toBeInTheDocument();
      expect(within(calendarView).getByTestId('calendar-day-panel')).toHaveTextContent(
        'Zadzwonić do klienta ąćęłńóśźż',
      );
      expect(within(calendarView).getByTestId('calendar-day-panel')).toHaveTextContent(
        'Przygotować raport kwartalny ąćęłńóśźż',
      );
    });
  });
});
