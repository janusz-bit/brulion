// The floating bottom pill (Dziennik / Zadania / Szukaj / Agenci) stays on the phone's Agents and
// Projects screens; it hides only with the soft keyboard ("one bar at the bottom"), and the
// composer and the docks under it clear it.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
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

const stylesheet = (relative: string) =>
  readFileSync(resolve(process.cwd(), 'src/styles', relative), 'utf8');

/** The declarations of the first rule whose selector is exactly `selector` (comments dropped). */
function declarationsOf(source: string, selector: string): string {
  const plain = source.replace(/\/\*[\s\S]*?\*\//g, '');
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = new RegExp(`(?:^|[}{])\\s*${escaped}\\s*\\{([^}]*)\\}`).exec(plain);
  expect(match, `expected a CSS rule for ${selector}`).not.toBeNull();
  return match![1]!;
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

describe('mobile pill clearance (CSS contract)', () => {
  it('hides the pill wrap with the soft keyboard', () => {
    const polish = stylesheet('views-polish.css');
    expect(polish).toMatch(/:root\.mobile-keyboard-open \.mobile-pill-wrap[^{]*\{\s*display:\s*none/);
  });

  it('defines the pill footprint once, smaller on a phone on its side', () => {
    const android = stylesheet('android-mobile.css');
    expect(declarationsOf(android, ":root[data-mobile-shell='true']")).toMatch(
      /--mobile-pill-clearance:\s*86px/,
    );
    expect(declarationsOf(android, ":root[data-landscape-phone='true']")).toMatch(
      /--mobile-pill-clearance:\s*52px/,
    );
  });

  it('keeps the Agents composer, docks and draft hero above the pill, flush with the inset under the keyboard', () => {
    const agents = stylesheet('views/AgentsView.css');
    expect(declarationsOf(agents, ":root[data-mobile-shell='true'] .agents-unified")).toMatch(
      /--agents-pill-clearance:\s*calc\(\s*var\(--mobile-pill-clearance\)\s*\+\s*max\(env\(safe-area-inset-bottom, 0px\), var\(--brulion-safe-bottom\)\)\s*\)/,
    );
    expect(
      declarationsOf(agents, ":root[data-mobile-shell='true'] .agents-layout--mobile .t3-draft-hero"),
    ).toMatch(/padding-bottom:\s*var\(--agents-pill-clearance\)/);
    expect(
      declarationsOf(agents, ":root[data-mobile-shell='true'] .agents-layout--mobile .t3-composer-shell"),
    ).toMatch(/padding:\s*6px 10px var\(--agents-pill-clearance\)/);
    // With the keyboard up the pill is gone: no room kept for it
    expect(
      declarationsOf(agents, ":root[data-mobile-shell='true'].mobile-keyboard-open .agents-unified"),
    ).toMatch(/--agents-pill-clearance:\s*max\(10px,/);
    expect(
      declarationsOf(agents, ":root[data-mobile-shell='true'][data-android-ime='open'] .agents-unified"),
    ).toMatch(/--agents-pill-clearance:\s*8px/);
  });

  it('keeps the remote thread composer above the pill, and collapses that room under the keyboard', () => {
    const rtc = stylesheet('views/RemoteThreadCanvas.css');
    expect(declarationsOf(rtc, ":root[data-mobile-shell='true'] .rtc-canvas")).toMatch(
      /--rtc-pill-clearance:\s*var\(--mobile-pill-clearance\)/,
    );
    expect(declarationsOf(rtc, ":root[data-mobile-shell='true'] .rtc-canvas .rtc-composer-dock")).toMatch(
      /var\(--rtc-pill-clearance\)/,
    );
    expect(declarationsOf(rtc, ":root[data-mobile-shell='true'].mobile-keyboard-open .rtc-canvas")).toMatch(
      /--rtc-pill-clearance:\s*0px/,
    );
    expect(
      declarationsOf(rtc, ":root[data-mobile-shell='true'][data-android-ime='open'] .rtc-canvas"),
    ).toMatch(/--rtc-pill-clearance:\s*0px/);
  });
});
