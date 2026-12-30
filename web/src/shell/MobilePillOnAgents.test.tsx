// The floating bottom pill (Dziennik / Zadania / Szukaj / Agenci) stays on the phone's Agents and
// Projects screens; it hides only with the soft keyboard ("one bar at the bottom"), and the
// composer and the docks under it clear it.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewport(width: number, height = 915) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: height });
  window.dispatchEvent(new Event('resize'));
}

async function renderPhone() {
  setViewport(412, 915);
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
}

beforeEach(() => {
  window.localStorage.clear();
  document.documentElement.classList.remove('mobile-keyboard-open');
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  document.documentElement.classList.remove('mobile-keyboard-open');
});

describe('mobile pill on Agents and Projects', () => {
  it('renders the pill on Agents with its Agents tab current, and on Projects too', async () => {
    await renderPhone();
    fireEvent.click(
      within(screen.getByTestId('mobile-pill')).getByRole('button', { name: /Agents/ }),
    );
    await screen.findByTestId('agents-view', {}, { timeout: 10_000 });

    let pill = screen.getByTestId('mobile-pill');
    expect(pill.closest('.mobile-pill-wrap')).not.toBeNull();
    expect(within(pill).getAllByRole('button').map((b) => b.getAttribute('data-destination'))).toEqual([
      'journal',
      'tasks',
      'search',
      'agents',
    ]);
    const agentsTab = within(pill).getByRole('button', { name: /Agents/ });
    expect(agentsTab).toHaveAttribute('aria-current', 'page');
    expect(agentsTab).toHaveClass('mobile-pill__item--active');
    expect(within(pill).getByRole('button', { name: /Journal/ })).not.toHaveAttribute('aria-current');

    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'projects' });
    });
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('projects');
    });
    pill = await screen.findByTestId('mobile-pill');
    const projectsTab = within(pill).getByRole('button', { name: /Agents/ });
    expect(projectsTab).toHaveAttribute('aria-current', 'page');
    expect(projectsTab).toHaveClass('mobile-pill__item--active');
  });

  it('leaves Agents straight from the pill: Journal and Tasks are one tap away', async () => {
    await renderPhone();
    fireEvent.click(
      within(screen.getByTestId('mobile-pill')).getByRole('button', { name: /Agents/ }),
    );
    await screen.findByTestId('agents-view', {}, { timeout: 10_000 });

    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: /Tasks/ }));
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('tasks');
    });
    expect(
      within(screen.getByTestId('mobile-pill')).getByRole('button', { name: /Tasks/ }),
    ).toHaveAttribute('aria-current', 'page');

    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: /Agents/ }));
    await screen.findByTestId('agents-view', {}, { timeout: 10_000 });
    fireEvent.click(
      within(screen.getByTestId('mobile-pill')).getByRole('button', { name: /Journal/ }),
    );
    await screen.findByTestId('journal-view');
    expect(useAppStore.getState().activeDestination).toBe('journal');
  });

  it('marks the root with mobile-keyboard-open while the Agents composer is focused (the pill hides)', async () => {
    await renderPhone();
    fireEvent.click(
      within(screen.getByTestId('mobile-pill')).getByRole('button', { name: /Agents/ }),
    );
    await screen.findByTestId('agents-view', {}, { timeout: 10_000 });
    expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(false);

    const composer = await waitFor(() => {
      const field = document.querySelector<HTMLTextAreaElement>(
        '[data-testid="remote-composer-input"], [data-testid="chat-composer-input"], .t3-composer__input',
      );
      expect(field).not.toBeNull();
      return field!;
    });
    act(() => {
      composer.focus();
    });
    await waitFor(() => {
      expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(true);
    });

    act(() => {
      composer.blur();
    });
    await waitFor(() => {
      expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(false);
    });
  });
});
