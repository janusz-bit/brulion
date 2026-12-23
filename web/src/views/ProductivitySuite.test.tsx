import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

beforeEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute('data-theme');
  document.documentElement.removeAttribute('data-mobile-shell');
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  vi.restoreAllMocks();
});

async function renderAppWithMock() {
  const client = new BrulionClient(createMockTransport());
  const callSpy = vi.spyOn(client, 'call');
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  return { client, callSpy };
}

describe('Milestone 3 — Productivity Suite (Tasks, Habits, Flashcards FSRS & Gym)', () => {
  it('persists TasksView Move to tomorrow via tasks.update, filters, saves queries, and shows time summary', async () => {
    const { callSpy } = await renderAppWithMock();

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' });
    });
    const view = await screen.findByTestId('tasks-view');

    // Locate first open task row
    const firstRow = view.querySelector<HTMLElement>('[data-testid^="task-row-"]');
    expect(firstRow).not.toBeNull();
    const taskId = firstRow!.getAttribute('data-testid')!.replace(/^task-row-/, '');

    // Open detail card and trigger Move to tomorrow -> persists via tasks.update RPC
    fireEvent.click(firstRow!);
    const detail = await screen.findByTestId('task-detail-card');
    fireEvent.click(within(detail).getByTestId('task-detail-tomorrow-btn'));

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'tasks.update',
        expect.objectContaining({
          taskId,
          due: 'tomorrow',
        }),
      );
    });

    // Toggle advanced filter panel and filter by High priority
    fireEvent.click(within(view).getByTestId('tasks-filter-toggle'));
    const panel = await screen.findByTestId('tasks-filter-panel');
    fireEvent.click(within(panel).getByTestId('tasks-filter-priority-high'));

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'tasks.list',
        expect.objectContaining({ priorities: ['high'] }),
      );
    });

    // Open Query dialog and save a named query
    fireEvent.click(within(view).getByTestId('tasks-query-btn'));
    const queryDialog = await screen.findByTestId('tasks-query-dialog');
    expect(within(queryDialog).getByTestId('tasks-query-code')).toBeInTheDocument();
    fireEvent.change(within(queryDialog).getByTestId('tasks-query-save-input'), {
      target: { value: 'Urgent' },
    });
    fireEvent.click(within(queryDialog).getByTestId('tasks-query-save-btn'));

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'tasks.saveQuery',
        expect.objectContaining({ name: 'Urgent' }),
      );
    });
    fireEvent.click(within(queryDialog).getByTestId('tasks-query-close'));

    // Saved query chip renders in strip
    const savedStrip = await screen.findByTestId('tasks-saved-queries');
    expect(savedStrip).toHaveTextContent('Urgent');

    // Open Time summary dialog
    fireEvent.click(within(view).getByTestId('tasks-time-btn'));
    const timeDialog = await screen.findByTestId('tasks-time-dialog');
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'tasks.timeSummary',
        expect.objectContaining({ range: expect.any(String), group: expect.any(String) }),
      );
    });
    expect(within(timeDialog).getByTestId('tasks-time-total')).toBeInTheDocument();
    fireEvent.click(within(timeDialog).getByTestId('tasks-time-close'));
  });

  it('creates, logs, edits, switches Month/Year views, and deletes habits in HabitsView', async () => {
    const { callSpy } = await renderAppWithMock();

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'habits' });
    });
    const view = await screen.findByTestId('habits-view');

    // Create a new numeric habit with specific weekdays
    fireEvent.click(within(view).getByTestId('habits-add-btn'));
    const modal = await screen.findByTestId('habit-form-modal');
    fireEvent.change(within(modal).getByTestId('habit-form-name'), {
      target: { value: 'Hydration' },
    });
    fireEvent.click(within(modal).getByTestId('habit-form-schedule-days'));
    fireEvent.click(within(modal).getByTestId('habit-form-tracking-numeric'));
    fireEvent.change(within(modal).getByTestId('habit-form-goal'), { target: { value: '2' } });
    fireEvent.change(within(modal).getByTestId('habit-form-unit'), { target: { value: 'L' } });
    fireEvent.click(within(modal).getByTestId('habit-form-save'));

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'habits.create',
        expect.objectContaining({
          name: 'Hydration',
          scheduleKind: 'weekdays',
          kind: 'numeric',
          targetValue: 2,
          unit: 'L',
        }),
      );
    });

    // Newly created numeric habit appears with numeric stepper
    const createdHabit = useAppStore.getState().habits.find((h) => h.name === 'Hydration');
    expect(createdHabit).toBeDefined();
    const incBtn = await screen.findByTestId(`habit-numeric-inc-${createdHabit!.id}`);
    fireEvent.click(incBtn);
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'habits.log',
        expect.objectContaining({ habitId: createdHabit!.id, state: 'done' }),
      );
    });

    // Switch to Month view and verify calendar grid
    fireEvent.click(within(view).getByTestId('habits-mode-month'));
    const monthView = await screen.findByTestId('habits-month-view');
    expect(
      within(monthView).getByTestId(`habit-month-card-${createdHabit!.id}`),
    ).toBeInTheDocument();

    // Switch to Year view and verify 53-week heatmap + stats
    fireEvent.click(within(view).getByTestId('habits-mode-year'));
    const yearView = await screen.findByTestId('habits-year-view');
    expect(
      within(yearView).getByTestId(`habit-year-best-streak-${createdHabit!.id}`),
    ).toBeInTheDocument();
    expect(
      within(yearView).getByTestId(`habit-year-rate30-${createdHabit!.id}`),
    ).toBeInTheDocument();

    // Open edit modal and perform 2-step delete
    fireEvent.click(within(yearView).getByTestId(`habit-edit-${createdHabit!.id}`));
    const editModal = await screen.findByTestId('habit-form-modal');
    fireEvent.click(within(editModal).getByTestId('habit-form-delete'));
    fireEvent.click(within(editModal).getByTestId('habit-form-delete-confirm'));

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('habits.delete', { habitId: createdHabit!.id });
    });
  });

  it('supports type-answer diff, FSRS interval previews, stats charts, and FSRS optimizer settings in FlashcardsView', async () => {
    const { callSpy } = await renderAppWithMock();

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'flashcards' });
    });
    const view = await screen.findByTestId('flashcards-view');

    // Enable type-answer mode
    fireEvent.click(within(view).getByTestId('flashcards-type-toggle'));
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'flashcards.saveSettings',
        expect.objectContaining({ typeAnswer: true }),
      );
    });

    const typedInput = await screen.findByTestId('flashcard-typed-input');
    fireEvent.change(typedInput, { target: { value: 'wrong guess' } });
    fireEvent.click(within(view).getByTestId('flashcard-check-btn'));

    // Comparison block with diff + score and FSRS interval previews render
    const compare = await screen.findByTestId('flashcard-compare');
    expect(within(compare).getByTestId('flashcard-compare-score')).toBeInTheDocument();
    expect(within(view).getByTestId('flashcard-interval-1')).toBeInTheDocument();
    expect(within(view).getByTestId('flashcard-interval-3')).toBeInTheDocument();

    // Switch to Statistics tab
    fireEvent.click(within(view).getByTestId('flashcards-tab-stats'));
    const statsPanel = await screen.findByTestId('flashcards-stats');
    expect(within(statsPanel).getByTestId('flashcards-kpi-retention')).toBeInTheDocument();
    expect(within(statsPanel).getByTestId('flashcards-activity-chart')).toBeInTheDocument();
    expect(within(statsPanel).getByTestId('flashcards-forecast-chart')).toBeInTheDocument();
    expect(within(statsPanel).getByTestId('fsrs-card')).toBeInTheDocument();

    // Open Settings modal and run FSRS optimizer
    fireEvent.click(within(view).getByTestId('flashcards-settings-btn'));
    const settingsModal = await screen.findByTestId('flashcards-settings-modal');
    const fitBtn = within(settingsModal).getByTestId('fsrs-fit-btn');
    if (!fitBtn.hasAttribute('disabled')) {
      fireEvent.click(fitBtn);
      await waitFor(() => {
        expect(callSpy).toHaveBeenCalledWith('flashcards.fitFsrs', { fromDefaults: false });
      });
      expect(await within(settingsModal).findByTestId('fsrs-result-banner')).toBeInTheDocument();
    }
    fireEvent.click(within(settingsModal).getByTestId('flashcards-settings-close'));
  });

  it('navigates to dedicated GymView from the sidebar and exercises Today, Rest Timer, Progress, Volume, Weight, and Catalog', async () => {
    const { callSpy } = await renderAppWithMock();

    // Click Gym directly in desktop Rail
    const gymRailItem = document.querySelector<HTMLButtonElement>('[data-destination="gym"]');
    expect(gymRailItem).not.toBeNull();
    fireEvent.click(gymRailItem!);

    const view = await screen.findByTestId('gym-view');
    expect(useAppStore.getState().activeDestination).toBe('gym');
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('gym.summary', expect.any(Object));
    });

    // Switch unit to lb
    fireEvent.click(within(view).getByTestId('gym-unit-lb'));
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('extensions.setSetting', {
        extensionId: 'silownia',
        key: 'unit',
        value: 'lb',
      });
      expect(useAppStore.getState().gymSummary?.unit).toBe('lb');
    });

    // Add a set or check a set to trigger the sticky Rest Timer bar
    const firstSetCheck = view.querySelector<HTMLButtonElement>('[data-testid^="gym-set-check-"]');
    if (firstSetCheck) {
      fireEvent.click(firstSetCheck);
      const restBar = await screen.findByTestId('gym-rest-bar');
      expect(within(restBar).getByTestId('gym-rest-time')).toBeInTheDocument();
      fireEvent.click(within(restBar).getByTestId('gym-rest-add30'));
      fireEvent.click(within(restBar).getByTestId('gym-rest-reset'));
      expect(screen.queryByTestId('gym-rest-bar')).not.toBeInTheDocument();
    }

    // Progress tab
    fireEvent.click(within(view).getByTestId('gym-tab-progress'));
    const progressTab = await screen.findByTestId('gym-progress');
    expect(within(progressTab).getByTestId('gym-progress-1rm')).toBeInTheDocument();

    // Volume tab
    fireEvent.click(within(view).getByTestId('gym-tab-volume'));
    const volumeTab = await screen.findByTestId('gym-volume');
    expect(within(volumeTab).getByTestId('gym-volume-grid')).toBeInTheDocument();

    // Weight tab + log new weigh-in
    fireEvent.click(within(view).getByTestId('gym-tab-weight'));
    const weightTab = await screen.findByTestId('gym-weight');
    expect(within(weightTab).getByTestId('gym-weight-chart')).toBeInTheDocument();
    fireEvent.change(within(weightTab).getByTestId('gym-weighin-weight'), {
      target: { value: '80.5' },
    });
    fireEvent.click(within(weightTab).getByTestId('gym-weighin-submit'));
    // If today already had a weigh-in, confirm replacement; otherwise logWeight fired immediately
    const confirmBtn = within(weightTab).queryByTestId('gym-weighin-replace-confirm');
    if (confirmBtn) {
      fireEvent.click(confirmBtn);
    }
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'gym.logWeight',
        expect.objectContaining({ weight: 80.5 }),
      );
    });

    // Catalog tab + filter + expand + add to today's workout
    fireEvent.click(within(view).getByTestId('gym-tab-catalog'));
    const catalogTab = await screen.findByTestId('gym-catalog');
    fireEvent.change(within(catalogTab).getByTestId('gym-catalog-search'), {
      target: { value: 'Chest' },
    });
    // The shell searches the full catalog (`gym.exercises`): wait for its answer.
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'gym.exercises',
        expect.objectContaining({ query: 'Chest' }),
      );
      expect(catalogTab.querySelector('[data-testid="gym-catalog-row-bench-press"]')).not.toBeNull();
    });
    const firstCatalogRow = catalogTab.querySelector<HTMLElement>('[data-testid^="gym-catalog-row-"]');
    expect(firstCatalogRow).not.toBeNull();
    const rowId = firstCatalogRow!.getAttribute('data-testid')!.replace(/^gym-catalog-row-/, '');
    fireEvent.click(firstCatalogRow!.querySelector('button')!);
    const addTodayBtn = await within(catalogTab).findByTestId(`gym-catalog-add-${rowId}`);
    fireEvent.click(addTodayBtn);
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'gym.logSet',
        expect.objectContaining({ exercise: expect.any(String) }),
      );
    });
  });
});
