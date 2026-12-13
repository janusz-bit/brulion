import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type TaskItem } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { Inspector } from './Inspector';

// The inspector's Day tab: short lists of what the day needs. A list that is cut says how many
// more there are, a task opens where it is written, and a view without a page shows the day
// instead of an empty outline.

const PAGE = 'journals/2026-12-12.md';

function task(index: number, overrides: Partial<TaskItem> = {}): TaskItem {
  return {
    id: `${PAGE}#L${index}`,
    text: `Zaległe zadanie ${index}: zażółć gęślą jaźń`,
    done: false,
    overdue: true,
    dueDate: '2026-12-10',
    dueLabel: 'czw 10 gru',
    pageId: PAGE,
    pageTitle: '2026-12-12',
    section: 'overdue',
    status: 'todo',
    tags: [],
    ...overrides,
  };
}

async function showDay(items: TaskItem[]) {
  await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
  useAppStore.setState({
    inspectorTab: 'day',
    calendarToday: '2026-12-13',
    todaySummary: {
      date: '2026-12-13',
      nextAlarm: null,
      overdueCount: items.length,
      waitingAgentsCount: 0,
    },
    taskSections: [{ key: 'overdue', items }],
  });
  render(<Inspector />);
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  useAppStore.getState().dispose();
});

describe("the inspector's Day tab", () => {
  it('says how many more tasks a cut list has, and its count is the whole list', async () => {
    await showDay([0, 1, 2, 3, 4].map((index) => task(index)));
    const overdue = screen.getByTestId('inspector-day-overdue');
    // The badge counts all five; three are listed and the row under them names the other two.
    expect(within(overdue).getByText('5')).toBeInTheDocument();
    expect(overdue.querySelectorAll('.inspector-link-card')).toHaveLength(3);
    const more = within(overdue).getByTestId('inspector-day-overdue-more');
    expect(more).toHaveTextContent('+2 więcej');

    await act(async () => {
      fireEvent.click(more);
    });
    expect(useAppStore.getState().activeDestination).toBe('tasks');
  });

  it('has no "more" row under a list that shows everything', async () => {
    await showDay([task(0), task(1)]);
    expect(screen.queryByTestId('inspector-day-overdue-more')).toBeNull();
  });

  it('opens a task where it is written, at its line', async () => {
    await showDay([task(7)]);
    const openPage = vi.fn(async () => undefined);
    useAppStore.setState({ openPage: openPage as never });

    cleanup();
    render(<Inspector />);
    fireEvent.click(screen.getByText('Zaległe zadanie 7: zażółć gęślą jaźń'));
    expect(openPage).toHaveBeenCalledWith(PAGE, { line: 7 });
  });
});

describe('the inspector off a page', () => {
  it.each(['tasks', 'calendar', 'search'] as const)(
    'shows the day on %s after a page had it on the outline',
    async (destination) => {
      await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
      const pageId = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!.id;
      await useAppStore.getState().openPage(pageId);
      // The tab a page leaves behind (the start's own navigation may still be on its way).
      for (const tab of ['outline', 'links', 'comments'] as const) {
        act(() => useAppStore.getState().setInspectorTab(tab));
        await act(async () => {
          await useAppStore.getState().navigate({ destination });
        });
        expect(useAppStore.getState().inspectorTab).toBe('day');
      }
    },
  );

  it('keeps a tab that needs no page', async () => {
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    useAppStore.getState().setInspectorTab('graph');
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    expect(useAppStore.getState().inspectorTab).toBe('graph');
  });
});
