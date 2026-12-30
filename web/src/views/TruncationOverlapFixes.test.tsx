import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

/** Behavioral regression tests for Agents, Habits, Gym, AllPages, and Calendar layout contracts. */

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

async function openAgents(language: 'en' | 'pl' | 'de') {
  const ctx = await renderAppWithMock();
  await act(async () => {
    useAppStore.setState({ language, activeProjectFilter: null });
    await useAppStore.getState().navigate({ destination: 'agents' });
  });
  await screen.findByTestId('agents-new-note-thread-btn');
  return ctx;
}

describe('AgentsView — localized Notes project and the empty-projects notice', () => {
  it.each([
    ['en', 'Notes'],
    ['de', 'Notizen'],
    ['pl', 'Notatki'],
  ] as const)('starts a note thread in the "%s" UI under the project "%s"', async (language, name) => {
    const { callSpy } = await openAgents(language);
    await act(async () => {
      useAppStore.setState({ agentThreads: [] });
    });

    fireEvent.click(screen.getByTestId('agents-new-note-thread-btn'));

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'agents.send',
        expect.objectContaining({ project: name, mode: 'notes' }),
      );
    });
  });

  it('shows the legacy "Notatki" project of stored threads in the UI language', async () => {
    await openAgents('en');
    const noteThread = useAppStore
      .getState()
      .agentThreads.find((thread) => thread.project === 'Notatki');
    expect(noteThread).toBeDefined();

    const row = screen.getByTestId(`agents-thread-row-${noteThread!.id}`);
    const meta = row.querySelector('.agents-unified-thread__meta')!;
    expect(meta.textContent).toContain('Notes');
    expect(meta.textContent).not.toContain('Notatki');
  });

  it('hides "No projects yet" while project threads are listed, and shows it when there are none', async () => {
    await openAgents('en');
    const threads = useAppStore.getState().agentThreads;
    const projectThreads = threads.filter((thread) => thread.mode !== 'notes');
    expect(projectThreads.length).toBeGreaterThan(0);

    await act(async () => {
      useAppStore.setState({ projects: [] });
    });
    expect(screen.queryByTestId('agents-projects-empty')).toBeNull();
    expect(screen.queryByText('No projects yet. Add a Git repository in Code mode.')).toBeNull();

    await act(async () => {
      useAppStore.setState({
        agentThreads: threads.filter((thread) => thread.mode === 'notes'),
      });
    });
    expect(screen.getByTestId('agents-projects-empty').textContent).toBe(
      'No projects yet. Add a Git repository in Code mode.',
    );
  });
});

describe('HabitsView — table columns and the New habit modal', () => {
  it('lays the header and the rows out with the same five cells', async () => {
    await renderAppWithMock();
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'habits' });
    });
    const view = await screen.findByTestId('habits-view');
    const list = await within(view).findByTestId('habits-list');

    const head = list.querySelector('.habits-table__head')!;
    const row = list.querySelector('.habit-row')!;
    expect(head.children).toHaveLength(5);
    expect(row.children).toHaveLength(5);
  });

  it('puts the close button beside the title and marks the active Schedule / Tracking option', async () => {
    await renderAppWithMock();
    await act(async () => {
      useAppStore.setState({ language: 'en' });
      await useAppStore.getState().navigate({ destination: 'habits' });
    });
    const view = await screen.findByTestId('habits-view');
    fireEvent.click(within(view).getByTestId('habits-add-btn'));
    const modal = await screen.findByTestId('habit-form-modal');

    const head = modal.querySelector('.suite-modal__head')!;
    expect(head.children).toHaveLength(2);
    expect(head.children[1]!.tagName).toBe('BUTTON');
    expect(head.children[1]!.getAttribute('aria-label')).toBe('Close');

    const daily = within(modal).getByTestId('habit-form-schedule-daily');
    const weekly = within(modal).getByTestId('habit-form-schedule-weekly');
    expect(daily.getAttribute('aria-checked')).toBe('true');
    fireEvent.click(weekly);
    expect(weekly.getAttribute('aria-checked')).toBe('true');
    expect(daily.getAttribute('aria-checked')).toBe('false');
    expect(within(modal).getByTestId('habit-form-tracking-numeric').getAttribute('aria-checked')).toBe(
      'false',
    );
  });
});

describe('GymView — quick-log labels', () => {
  it('titles the Sets / Reps / Weight labels in German', async () => {
    await renderAppWithMock();
    await act(async () => {
      useAppStore.setState({ language: 'de' });
      await useAppStore.getState().navigate({ destination: 'gym' });
    });
    const view = await screen.findByTestId('gym-view');
    const form = await within(view).findByTestId('gym-log-form');

    const grid = form.querySelector('.gym-log-form__grid')!;
    expect(grid.children).toHaveLength(3);
    for (const id of ['gym-log-weight', 'gym-log-reps', 'gym-log-sets']) {
      const label = form.querySelector(`label[for="${id}"]`)!;
      expect(label.getAttribute('title')).toBe(label.textContent);
    }
    expect(form.querySelector('label[for="gym-log-reps"]')!.textContent).toBe('Wiederholungen');
  });
});

describe('AllPagesView — row layout', () => {
  it('separates row main title from metadata badges', async () => {
    await renderAppWithMock();
    fireEvent.click(screen.getByRole('button', { name: 'Wszystkie strony' }));
    const view = await screen.findByTestId('all-pages-view');
    const row = await waitFor(() => {
      const found = view.querySelector<HTMLElement>('.ap-row');
      expect(found).not.toBeNull();
      return found!;
    });

    const main = row.querySelector('.ap-row__main')!;
    expect(main.querySelector('.ap-row__title')!.textContent).not.toBe('');
    const meta = row.querySelector('.ap-row__meta')!;
    expect(meta.parentElement).toBe(row);
    expect(main.contains(meta)).toBe(false);
    expect(meta.querySelector('.ap-row__badges')).not.toBeNull();
  });
});

describe('CalendarView — day panel structure', () => {
  it('renders a lead element and chip container per day panel row', async () => {
    await renderAppWithMock();
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'calendar' });
    });
    const panel = await screen.findByTestId('calendar-day-panel');
    const rows = panel.querySelectorAll('.sheet-row');
    for (const row of rows) {
      expect(row.querySelector('.calendar-day-view__row-lead')).not.toBeNull();
      expect(row.children).toHaveLength(2);
    }
  });
});
