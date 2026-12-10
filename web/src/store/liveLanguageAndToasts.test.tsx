import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ToastStack } from '@/components';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type TasksListParams,
  type UiLanguage,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { JournalView } from '@/views/JournalView';

interface LocaleTestTransportOptions {
  initialLanguage?: UiLanguage;
}

function createLocaleAwareTransport(options?: LocaleTestTransportOptions) {
  let lang: UiLanguage = options?.initialLanguage ?? 'en';
  const base = createMockTransport({ language: lang });
  const failSet = new Set<RpcMethodName>();
  const calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  const lastTasksParams: TasksListParams[] = [];

  const treeFolderName = (l: UiLanguage) => (l === 'de' ? 'Seiten' : l === 'pl' ? 'Strony' : 'Pages');
  const journalHeading = (l: UiLanguage) =>
    l === 'de'
      ? 'Donnerstag, 10. Dezember 2026'
      : l === 'pl'
        ? 'czwartek, 10 grudnia 2026'
        : 'Thursday, December 10, 2026';
  const reminderCountdown = (l: UiLanguage) =>
    l === 'de' ? 'in 6 Std.' : l === 'pl' ? 'za 6 godz.' : 'in 6h';
  const taskSectionTitle = (l: UiLanguage) =>
    l === 'de' ? 'Heute' : l === 'pl' ? 'Dziś' : 'Today';
  const taskDueChip = (l: UiLanguage) =>
    l === 'de' ? 'Do., 10. Dez.' : l === 'pl' ? 'czw., 10 gru' : 'Thu, Dec 10';
  const weeklyLabel = (l: UiLanguage) =>
    l === 'de'
      ? 'Woche 50 (7.–13. Dez. 2026)'
      : l === 'pl'
        ? 'Tydzień 50 (7–13 grudnia 2026)'
        : 'Week 50 (Dec 7–13, 2026)';
  const monthlyLabel = (l: UiLanguage) =>
    l === 'de' ? 'Dezember 2026' : l === 'pl' ? 'Grudzień 2026' : 'December 2026';
  const tabTitle = (dest: 'journal' | 'settings', l: UiLanguage) => {
    if (dest === 'journal') {
      return l === 'de' ? 'Tagebuch' : l === 'pl' ? 'Dziennik' : 'Journal';
    }
    return l === 'de' ? 'Einstellungen' : l === 'pl' ? 'Ustawienia' : 'Settings';
  };

  const transport: RpcTransport = {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });

      if (failSet.has(method)) {
        throw new Error(`Simulated failure for ${method}`);
      }

      if (method === 'settings.set') {
        const p = params as RpcParams<'settings.set'>;
        if (p.patch.language) {
          lang = p.patch.language;
        }
        return base.call(method, params);
      }

      if (method === 'tree.list') {
        const res = (await base.call(method, params)) as RpcResult<'tree.list'>;
        return {
          ...res,
          folders: res.folders.map((folder, idx) =>
            idx === 0 ? { ...folder, name: treeFolderName(lang) } : folder,
          ),
        } as RpcResult<M>;
      }

      if (method === 'journal.list') {
        const res = (await base.call(method, params)) as RpcResult<'journal.list'>;
        return {
          ...res,
          days: res.days.map((day, idx) =>
            idx === 0 ? { ...day, isToday: true, date: '2026-12-10', heading: journalHeading(lang) } : day,
          ),
          todaySummary: {
            ...res.todaySummary,
            date: '2026-12-10',
            nextAlarm: {
              id: 'rem-1800',
              title: 'Standup',
              time: '18:00',
              countdown: reminderCountdown(lang),
              isAlarm: true,
              pageId: 'journals/2026-12-10.md',
            },
          },
        } as RpcResult<M>;
      }

      if (method === 'tasks.list') {
        const p = params as RpcParams<'tasks.list'>;
        lastTasksParams.push({ ...p });
        const res = (await base.call(method, params)) as RpcResult<'tasks.list'>;
        return {
          ...res,
          sections: [
            {
              key: 'today',
              label: taskSectionTitle(lang),
              items: [
                {
                  id: 'task-1',
                  text: 'Ship release',
                  done: false,
                  section: 'today',
                  dueLabel: taskDueChip(lang),
                  dueDate: '2026-12-10',
                  overdue: false,
                  priority: 'normal',
                  tags: [],
                  pageId: 'journals/2026-12-10.md',
                  pageTitle: '2026-12-10',
                },
              ],
            },
          ],
        } as RpcResult<M>;
      }

      if (method === 'tabs.state') {
        return {
          activeTabId: 'tab-settings',
          tabs: [
            {
              id: 'tab-journal',
              title: tabTitle('journal', lang),
              target: { destination: 'journal' },
            },
            {
              id: 'tab-settings',
              title: tabTitle('settings', lang),
              target: { destination: 'settings' },
            },
          ],
        } as RpcResult<M>;
      }

      if (method === 'periodic.list') {
        const res = (await base.call(method, params)) as RpcResult<'periodic.list'>;
        return {
          ...res,
          currentWeekly: {
            ...res.currentWeekly,
            label: weeklyLabel(lang),
          },
          currentMonthly: {
            ...res.currentMonthly,
            label: monthlyLabel(lang),
          },
        } as RpcResult<M>;
      }

      if (method === 'journal.dayContext') {
        const res = (await base.call(method, params)) as RpcResult<'journal.dayContext'>;
        return {
          ...res,
          date: '2026-12-10',
          dayPlan: [
            {
              id: `plan-${lang}`,
              time: '18:00',
              title: lang === 'de' ? 'Tagesrückblick' : lang === 'pl' ? 'Podsumowanie dnia' : 'Daily review',
              kind: 'reminder',
              pageId: 'journals/2026-12-10.md',
              pageTitle: '2026-12-10',
              done: false,
              alarm: true,
            },
          ],
        } as RpcResult<M>;
      }

      return base.call(method, params);
    },
    subscribe: base.subscribe?.bind(base),
    dispose: base.dispose?.bind(base),
  };

  return { transport, calls, lastTasksParams, failSet };
}

describe('live UI language switching (m2)', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('refreshes backend-localized slices when switching EN -> DE -> PL and preserves task filters', async () => {
    const { transport, lastTasksParams } = createLocaleAwareTransport({ initialLanguage: 'en' });
    const client = new BrulionClient(transport);

    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().loadTasks('today', 'ship', { sortBy: 'due' });

    expect(useAppStore.getState().tree?.folders[0]?.name).toBe('Pages');
    expect(useAppStore.getState().journalDays[0]?.heading).toBe('Thursday, December 10, 2026');
    expect(useAppStore.getState().upcomingReminder?.countdown).toBe('in 6h');
    expect(useAppStore.getState().taskSections[0]?.label).toBe('Today');
    expect(useAppStore.getState().taskSections[0]?.items[0]?.dueLabel).toBe('Thu, Dec 10');
    expect(useAppStore.getState().tabs.map((t) => t.title)).toEqual(['Journal', 'Settings']);

    // Switch live EN -> DE
    await useAppStore.getState().updateSettings({ language: 'de' });

    const deState = useAppStore.getState();
    expect(deState.language).toBe('de');
    expect(deState.tree?.folders[0]?.name).toBe('Seiten');
    expect(deState.journalDays[0]?.heading).toBe('Donnerstag, 10. Dezember 2026');
    expect(deState.todaySummary?.nextAlarm?.countdown).toBe('in 6 Std.');
    expect(deState.upcomingReminder?.countdown).toBe('in 6 Std.');
    expect(deState.taskSections[0]?.label).toBe('Heute');
    expect(deState.taskSections[0]?.items[0]?.dueLabel).toBe('Do., 10. Dez.');
    expect(deState.tabs.map((t) => t.title)).toEqual(['Tagebuch', 'Einstellungen']);
    expect(deState.periodicNotes?.currentWeekly.label).toBe('Woche 50 (7.–13. Dez. 2026)');
    expect(deState.periodicNotes?.currentMonthly.label).toBe('Dezember 2026');

    // Verify tasks.list preserved active filter/query/sort
    expect(lastTasksParams.at(-1)).toMatchObject({
      filter: 'today',
      query: 'ship',
      sortBy: 'due',
    });

    // Switch live DE -> PL
    await useAppStore.getState().updateSettings({ language: 'pl' });

    const plState = useAppStore.getState();
    expect(plState.language).toBe('pl');
    expect(plState.tree?.folders[0]?.name).toBe('Strony');
    expect(plState.journalDays[0]?.heading).toBe('czwartek, 10 grudnia 2026');
    expect(plState.upcomingReminder?.countdown).toBe('za 6 godz.');
    expect(plState.taskSections[0]?.label).toBe('Dziś');
    expect(plState.taskSections[0]?.items[0]?.dueLabel).toBe('czw., 10 gru');
    expect(plState.tabs.map((t) => t.title)).toEqual(['Dziennik', 'Ustawienia']);
    expect(plState.periodicNotes?.currentWeekly.label).toBe('Tydzień 50 (7–13 grudnia 2026)');
    expect(plState.periodicNotes?.currentMonthly.label).toBe('Grudzień 2026');
  });

  it('does not throw when optional backend slices fail during live language switch', async () => {
    const { transport, failSet } = createLocaleAwareTransport({
      initialLanguage: 'en',
    });
    const client = new BrulionClient(transport);

    await useAppStore.getState().bootstrap(client);
    failSet.add('gym.summary');
    failSet.add('periodic.list');
    failSet.add('flashcards.due');
    failSet.add('pages.listMeta');

    await expect(useAppStore.getState().updateSettings({ language: 'de' })).resolves.toBeUndefined();

    expect(useAppStore.getState().language).toBe('de');
    expect(useAppStore.getState().tree?.folders[0]?.name).toBe('Seiten');
    expect(useAppStore.getState().tabs.map((t) => t.title)).toEqual(['Tagebuch', 'Einstellungen']);
  });

  it('re-fetches JournalView day context and periodic notes when language switches live', async () => {
    const { transport, calls } = createLocaleAwareTransport({ initialLanguage: 'en' });
    const client = new BrulionClient(transport);

    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    render(<JournalView />);

    await waitFor(() => {
      expect(screen.getByText('Thursday, December 10, 2026')).toBeInTheDocument();
      expect(screen.getByText('Week 50 (Dec 7–13, 2026)')).toBeInTheDocument();
      expect(screen.getByText('Daily review')).toBeInTheDocument();
    });

    const periodicCallsBefore = calls.filter((c) => c.method === 'periodic.list').length;
    const dayCtxCallsBefore = calls.filter((c) => c.method === 'journal.dayContext').length;

    await act(async () => {
      await useAppStore.getState().updateSettings({ language: 'de' });
    });

    await waitFor(() => {
      expect(screen.getByText('Donnerstag, 10. Dezember 2026')).toBeInTheDocument();
      expect(screen.getByText('Woche 50 (7.–13. Dez. 2026)')).toBeInTheDocument();
      expect(screen.getByText('Dezember 2026')).toBeInTheDocument();
      expect(screen.getByText('Tagesrückblick')).toBeInTheDocument();
    });

    expect(calls.filter((c) => c.method === 'periodic.list').length).toBeGreaterThan(
      periodicCallsBefore,
    );
    expect(calls.filter((c) => c.method === 'journal.dayContext').length).toBeGreaterThan(
      dayCtxCallsBefore,
    );
  });
});

describe('toast deduplication and auto-dismiss (m6)', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
    vi.useRealTimers();
  });

  it('deduplicates identical toasts with different IDs and refreshes the auto-dismiss timer', () => {
    vi.useFakeTimers();

    // Simulate backend ShellEvent::Toast followed by frontend pushToast with a different ID
    useAppStore.getState().pushToast({
      id: 'toast-1',
      message: 'Backup created: vault-2026-12-10.zip',
      tone: 'success',
    });
    vi.advanceTimersByTime(100);
    useAppStore.getState().pushToast({
      id: 'backup-1700000100',
      message: 'Backup created: vault-2026-12-10.zip',
      tone: 'success',
    });

    expect(useAppStore.getState().toasts).toHaveLength(1);
    expect(useAppStore.getState().toasts[0]?.id).toBe('backup-1700000100');

    // Push again after 2000ms -> still 1 toast, timer refreshed to 4500ms from now
    vi.advanceTimersByTime(2000);
    useAppStore.getState().pushToast({
      id: 'backup-1700002100',
      message: 'Backup created: vault-2026-12-10.zip',
      tone: 'success',
    });
    expect(useAppStore.getState().toasts).toHaveLength(1);

    // At +4000ms (past original 4500ms), refreshed toast is still visible
    vi.advanceTimersByTime(4000);
    expect(useAppStore.getState().toasts).toHaveLength(1);

    // At +500ms (4500ms since refresh), it auto-dismisses
    vi.advanceTimersByTime(500);
    expect(useAppStore.getState().toasts).toHaveLength(0);
  });

  it('auto-dismisses standard toasts after 4.5s, action toasts after 7s, and persists durationMs: 0', () => {
    vi.useFakeTimers();

    useAppStore.getState().pushToast({
      id: 'std-1',
      message: 'Habit saved',
      tone: 'success',
    });
    useAppStore.getState().pushToast({
      id: 'act-1',
      message: 'Deleted 3 blocks',
      tone: 'neutral',
      actionLabel: 'Undo',
      onAction: () => {},
    });
    useAppStore.getState().pushToast({
      id: 'pin-1',
      message: 'Persistent notice',
      tone: 'warning',
      durationMs: 0,
    });

    expect(useAppStore.getState().toasts.map((t) => t.id)).toEqual(['std-1', 'act-1', 'pin-1']);

    // Just before 4500ms: all three are still visible
    vi.advanceTimersByTime(4499);
    expect(useAppStore.getState().toasts).toHaveLength(3);

    // At 4500ms: standard toast dismisses, action & persistent remain
    vi.advanceTimersByTime(1);
    expect(useAppStore.getState().toasts.map((t) => t.id)).toEqual(['act-1', 'pin-1']);

    // At 6999ms: action toast still visible
    vi.advanceTimersByTime(2499);
    expect(useAppStore.getState().toasts.map((t) => t.id)).toEqual(['act-1', 'pin-1']);

    // At 7000ms: action toast dismisses, persistent remains
    vi.advanceTimersByTime(1);
    expect(useAppStore.getState().toasts.map((t) => t.id)).toEqual(['pin-1']);

    // Even much later, durationMs: 0 persists until manual dismiss
    vi.advanceTimersByTime(60_000);
    expect(useAppStore.getState().toasts.map((t) => t.id)).toEqual(['pin-1']);
  });

  it('cancels pending timers cleanly on manual dismiss and max-3 eviction', () => {
    vi.useFakeTimers();
    const clearSpy = vi.spyOn(globalThis, 'clearTimeout');

    useAppStore.getState().pushToast({ id: 't1', message: 'One' });
    useAppStore.getState().dismissToast('t1');
    expect(useAppStore.getState().toasts).toHaveLength(0);
    expect(clearSpy).toHaveBeenCalled();

    // Re-pushing same message after explicit manual dismiss succeeds immediately
    useAppStore.getState().pushToast({ id: 't1-again', message: 'One' });
    expect(useAppStore.getState().toasts.map((t) => t.id)).toEqual(['t1-again']);

    // Push 3 more distinct toasts so the oldest is evicted from the max-3 cap
    useAppStore.getState().pushToast({ id: 't2', message: 'Two' });
    useAppStore.getState().pushToast({ id: 't3', message: 'Three' });
    const clearsBeforeEvict = clearSpy.mock.calls.length;
    useAppStore.getState().pushToast({ id: 't4', message: 'Four' });

    expect(useAppStore.getState().toasts.map((t) => t.id)).toEqual(['t2', 't3', 't4']);
    expect(clearSpy.mock.calls.length).toBeGreaterThan(clearsBeforeEvict);

    vi.advanceTimersByTime(4500);
    expect(useAppStore.getState().toasts).toHaveLength(0);
    clearSpy.mockRestore();
  });

  it('renders accessible role="status" pills in ToastStack and wires dismiss', () => {
    const onDismiss = vi.fn();
    render(
      <ToastStack
        toasts={[{ id: 'toast-a', message: 'Personal record logged', tone: 'success' }]}
        onDismiss={onDismiss}
        closeLabel="Close notification"
      />,
    );

    const status = screen.getByRole('status');
    expect(status).toHaveTextContent('Personal record logged');
    fireEvent.click(screen.getByRole('button', { name: 'Close notification' }));
    expect(onDismiss).toHaveBeenCalledWith('toast-a');
  });
});
