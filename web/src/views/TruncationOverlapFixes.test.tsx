import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';

/** Regression tests for the v0.44.0 walkthrough's truncation, overlap and polish bugs. */

function readCss(name: string): string {
  return readStylesheet(name);
}

/** Every declaration block whose selector list contains exactly `selector`, joined. */
function rulesFor(css: string, selector: string): string {
  const blocks: string[] = [];
  const pattern = /([^{}]+)\{([^{}]*)\}/g;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(css)) !== null) {
    const selectors = match[1]!
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .split(',')
      .map((s) => s.replace(/\s+/g, ' ').trim());
    if (selectors.includes(selector)) blocks.push(match[2]!);
  }
  return blocks.join('\n');
}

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

  it('keeps phone sub-tabs and the thread picker unclipped', () => {
    const mobile = readCss('android-mobile.css');
    const tabs = rulesFor(
      mobile,
      ":root[data-mobile-shell='true'] .agents-layout--mobile .agents-tabs-bar",
    );
    expect(tabs).toMatch(/overflow-x:\s*auto/);
    expect(tabs).toMatch(/flex-wrap:\s*nowrap/);
    expect(
      rulesFor(
        mobile,
        ":root[data-mobile-shell='true'] .agents-layout--mobile .agents-tabs-bar .b-segmented__item",
      ),
    ).toMatch(/flex-shrink:\s*0/);
    expect(
      rulesFor(
        mobile,
        ":root[data-mobile-shell='true'] .agents-layout--mobile .agents-tabs-bar .b-segmented",
      ),
    ).toMatch(/flex:\s*0 0 auto/);

    const picker = rulesFor(mobile, ":root[data-mobile-shell='true'] .agents-mobile-bar__thread-btn");
    expect(picker).toMatch(/min-width:\s*144px/);
    expect(rulesFor(mobile, ":root[data-mobile-shell='true'] .agents-mobile-bar")).toMatch(
      /flex-wrap:\s*wrap/,
    );
  });
});

describe('HabitsView — table columns and the New habit modal', () => {
  it('lays the header and the rows out on one shared grid template', async () => {
    await renderAppWithMock();
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'habits' });
    });
    const view = await screen.findByTestId('habits-view');
    const list = await within(view).findByTestId('habits-list');

    const head = list.querySelector('.habits-table__head')!;
    const row = list.querySelector('.habit-row')!;
    expect(head.classList.contains('habit-row--with-edit')).toBe(true);
    expect(row.classList.contains('habit-row--with-edit')).toBe(true);
    // Habit, heatmap, weekly, streak, edit — the same five cells in the header and in a row.
    expect(head.children).toHaveLength(5);
    expect(row.children).toHaveLength(5);
    expect(row.children[3]!.classList.contains('habit-row__streak')).toBe(true);

    const css = readCss('productivity-suite.css');
    // One rule sets the template for the header and for the rows together.
    expect(css).toMatch(
      /\.habits-table__head\.habit-row--with-edit,\s*\.habit-row\.habit-row--with-edit \{\s*grid-template-columns:\s*var\(--habits-cols\);\s*\}/,
    );
    const cols = rulesFor(css, '.habits-table').match(/--habits-cols:\s*([^;]+);/)?.[1] ?? '';
    // No content-sized (`auto`) track: it would resolve differently in the header and in a row.
    expect(cols).not.toMatch(/\bauto\b|max-content|min-content/);
    expect(cols.trim().split(/\s+(?![^(]*\))/)).toHaveLength(5);
    expect(rulesFor(css, '.habit-row__streak')).toMatch(/white-space:\s*nowrap/);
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
    expect(head.children[0]!.classList.contains('suite-modal__title')).toBe(true);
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
    expect(within(modal).getByTestId('habit-form-name').classList.contains('b-field')).toBe(true);

    const css = readCss('productivity-suite.css');
    const headCss = rulesFor(css, '.suite-modal__head');
    expect(headCss).toMatch(/display:\s*flex/);
    expect(headCss).toMatch(/justify-content:\s*space-between/);
    expect(headCss).toMatch(/align-items:\s*center/);
    // `.b-field` looks the same in a suite dialog as everywhere (styles/fieldEdge.test.ts).
    const field = rulesFor(readCss('app.css'), '.b-field');
    expect(field).toMatch(/border:\s*1px solid var\(--brulion-border-control\)/);
    expect(field).toMatch(/background:\s*var\(--brulion-bg-sunken\)/);
    // Radio-group segmented controls mark the choice with aria-checked, not aria-selected.
    expect(rulesFor(css, ".b-segmented__item[aria-checked='true']")).toMatch(/background:/);
    expect(rulesFor(css, ".suite-modal .b-segmented__item[aria-checked='true']")).toMatch(
      /background:\s*var\(--brulion-bg-elevated2\)/,
    );
  });
});

describe('GymView — quick-log labels and catalog filter pills', () => {
  it('titles the Sets / Reps / Weight labels and aligns their inputs on one baseline', async () => {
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
      expect(label.classList.contains('suite-field-label')).toBe(true);
      expect(label.getAttribute('title')).toBe(label.textContent);
      expect(label.parentElement!.classList.contains('suite-field-group')).toBe(true);
    }
    expect(form.querySelector('label[for="gym-log-reps"]')!.textContent).toBe('Wiederholungen');

    const css = readCss('productivity-suite.css');
    const gridCss = rulesFor(css, '.gym-log-form__grid');
    expect(gridCss).toMatch(/align-items:\s*end/);
    expect(gridCss).toMatch(/minmax\(128px, 1fr\)/);
    expect(rulesFor(css, '.gym-log-form__grid > *')).toMatch(/min-width:\s*0/);
    const label = rulesFor(css, '.gym-log-form__grid .suite-field-label');
    expect(label).toMatch(/white-space:\s*nowrap/);
    expect(label).toMatch(/text-overflow:\s*ellipsis/);
    expect(rulesFor(css, '.suite-field-group')).toMatch(/flex-direction:\s*column/);
  });

  it('wraps the catalog filter pills instead of clipping the last one', () => {
    const source = readFileSync(resolve(process.cwd(), 'src/views/GymView.tsx'), 'utf8');
    expect(source.match(/className="suite-toolbar gym-catalog__chips"/g)).toHaveLength(2);

    const css = readCss('productivity-suite.css');
    const chips = rulesFor(css, '.gym-catalog__chips');
    expect(chips).toMatch(/flex-wrap:\s*wrap/);
    expect(chips).toMatch(/overflow-x:\s*visible/);
    const pill = rulesFor(css, '.gym-catalog__chips > .b-chip');
    expect(pill).toMatch(/flex-shrink:\s*0/);
    expect(pill).toMatch(/white-space:\s*nowrap/);
    // The rule must come after the base toolbar rule it overrides.
    expect(css.indexOf('.gym-catalog__chips {')).toBeGreaterThan(css.indexOf('.suite-toolbar {'));
  });
});

describe('AllPagesView — row layout', () => {
  it('gives the title and the folder name shrinkable cells beside the badges', async () => {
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

    const css = readCss('rich-blocks-views.css');
    expect(rulesFor(css, '.ap-row')).toMatch(/grid-template-columns:\s*24px minmax\(0, 1fr\) auto/);
    for (const selector of ['.ap-row__title', '.ap-row__folder']) {
      const rule = rulesFor(css, selector);
      expect(rule).toMatch(/min-width:\s*0/);
      expect(rule).toMatch(/text-overflow:\s*ellipsis/);
    }
    const metaCss = rulesFor(css, '.ap-row__meta');
    expect(metaCss).toMatch(/flex-shrink:\s*0/);
    expect(metaCss).toMatch(/position:\s*static/);
    expect(metaCss).toMatch(/gap:/);
  });
});

describe('TagsView — tree tools above the tree', () => {
  it('stacks the list as a column on the desktop and on the phone', () => {
    const desktop = rulesFor(readCss('rich-blocks-views.css'), '.tags-layout__list');
    expect(desktop).toMatch(/display:\s*flex/);
    expect(desktop).toMatch(/flex-direction:\s*column/);
    expect(desktop).toMatch(/align-items:\s*stretch/);

    const mobileCss = readCss('android-mobile.css');
    const selector = ":root[data-mobile-shell='true'] .tags-layout__list";
    // The last declaration wins: the old horizontal chip strip must stay overridden.
    const last = mobileCss.slice(mobileCss.lastIndexOf(`${selector} {`));
    const block = last.slice(0, last.indexOf('}'));
    expect(block).toMatch(/flex-direction:\s*column/);
    expect(block).toMatch(/align-items:\s*stretch/);
    expect(block).toMatch(/overflow-x:\s*visible/);

    const source = readFileSync(resolve(process.cwd(), 'src/views/TagsView.tsx'), 'utf8');
    expect(source.indexOf('className="tg-tree-tools"')).toBeGreaterThan(
      source.indexOf('tags-layout__list'),
    );
    expect(source.indexOf('className="tg-tree"')).toBeGreaterThan(
      source.indexOf('className="tg-tree-tools"'),
    );
  });
});

describe('CalendarView — phone current-time label and day panel', () => {
  it('keeps the current-time label inside the hour gutter on a solid background', () => {
    const base = rulesFor(
      readCss('productivity-suite.css'),
      '.calendar-timeline__hours .calendar-now__gutter',
    );
    expect(base).toMatch(/left:\s*0/);
    expect(base).toMatch(/right:\s*0/);
    expect(base).toMatch(/background:\s*var\(--brulion-bg-well, var\(--brulion-bg\)\)/);
    expect(base).toMatch(/z-index:\s*var\(--brulion-z-raised\)/);

    const phone = rulesFor(
      readCss('android-mobile.css'),
      ":root[data-mobile-shell='true'] .calendar-timeline__hours .calendar-now__gutter",
    );
    expect(phone).toMatch(/left:\s*0/);
    expect(phone).toMatch(/font-size:\s*10px/);
  });

  it('stacks the day panel chips under the title on the phone', async () => {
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

    const css = readCss('android-mobile.css');
    for (const prefix of [":root[data-mobile-shell='true'] ", '']) {
      const row = rulesFor(css, `${prefix}.calendar-day-panel .sheet-row`);
      expect(row).toMatch(/flex-direction:\s*column/);
      expect(row).toMatch(/align-items:\s*flex-start/);
      expect(row).toMatch(/gap:\s*4px/);
      expect(rulesFor(css, `${prefix}.calendar-day-panel .calendar-day-view__row-lead`)).toMatch(
        /width:\s*100%/,
      );
    }
    expect(css).toMatch(/@media \(max-width: 640px\) \{\s*\.calendar-day-panel \.sheet-row/);
  });
});
