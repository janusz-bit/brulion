import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CalendarItem,
  type CanvasDocument,
  type JournalDayPlanItem,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type UiLanguage,
} from '@/rpc';
import { MobileKeyboardBar } from '@/shell/MobileKeyboardBar';
import { useAppStore } from '@/store/appStore';
import { CanvasView } from './CanvasView';
import { JournalView } from './JournalView';

const stylesDir = join(dirname(fileURLToPath(import.meta.url)), '..', 'styles');
const css = (name: string) => readFileSync(join(stylesDir, name), 'utf8');

/** The declarations of the first rule whose selector list is exactly `selector`. */
function ruleBody(source: string, selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = new RegExp(`(?:^|\\}|\\*/)\\s*${escaped}\\s*\\{([^}]*)\\}`, 'm').exec(source);
  const body = match?.[1];
  if (body === undefined) throw new Error(`no CSS rule for ${selector}`);
  return body;
}

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

interface Overrides {
  dayPlan?: JournalDayPlanItem[];
  canvas?: Pick<CanvasDocument, 'nodes' | 'edges'>;
  calendarItems?: CalendarItem[];
}

function transportWith(language: UiLanguage, overrides: Overrides): RpcTransport {
  const base = createMockTransport({ language });
  return {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'journal.dayContext' && overrides.dayPlan) {
        return { ...(res as RpcResult<'journal.dayContext'>), dayPlan: overrides.dayPlan } as RpcResult<M>;
      }
      if (method === 'canvas.read' && overrides.canvas) {
        return { ...(res as RpcResult<'canvas.read'>), ...overrides.canvas } as RpcResult<M>;
      }
      if (method === 'calendar.range' && overrides.calendarItems) {
        return {
          ...(res as RpcResult<'calendar.range'>),
          items: overrides.calendarItems,
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function planItems(count: number): JournalDayPlanItem[] {
  return Array.from({ length: count }, (_, i) => ({
    id: `plan-${i}`,
    time: `0${i + 1}:00`,
    title: `Zażółć gęślą jaźń ${i + 1}`,
    kind: 'reminder',
    pageId: 'journals/2026-12-10.md',
    pageTitle: '2026-12-10',
    done: false,
    alarm: false,
  }));
}

function canvasWith(nodes: number, edges: number): Pick<CanvasDocument, 'nodes' | 'edges'> {
  return {
    nodes: Array.from({ length: nodes }, (_, i) => ({
      id: `n${i}`,
      x: i * 40,
      y: 0,
      width: 120,
      height: 60,
      text: `Karta ${i + 1}`,
    })),
    edges: Array.from({ length: edges }, (_, i) => ({
      id: `e${i}`,
      fromNode: 'n0',
      toNode: `n${(i % Math.max(nodes - 1, 1)) + 1}`,
    })),
  };
}

async function bootstrap(language: UiLanguage, overrides: Overrides) {
  const client = new BrulionClient(transportWith(language, overrides));
  await act(async () => {
    await useAppStore.getState().bootstrap(client);
  });
}

afterEach(() => {
  cleanup();
});

describe('plural forms (c2)', () => {
  const journalCases: Array<[UiLanguage, number, string]> = [
    ['en', 0, '0 items'],
    ['en', 1, '1 item'],
    ['en', 2, '2 items'],
    ['en', 5, '5 items'],
    ['de', 0, '0 Einträge'],
    ['de', 1, '1 Eintrag'],
    ['de', 2, '2 Einträge'],
    ['de', 5, '5 Einträge'],
    ['pl', 0, '0 pozycji'],
    ['pl', 1, '1 pozycja'],
    ['pl', 2, '2 pozycje'],
    ['pl', 5, '5 pozycji'],
  ];

  it.each(journalCases)('Journal plan for the day, %s, %i → "%s"', async (language, count, text) => {
    await bootstrap(language, { dayPlan: planItems(count) });
    render(<JournalView />);
    await waitFor(() => {
      const pill = screen.getByTestId('journal-day-plan').querySelector('.jv-section__count');
      expect(pill?.textContent).toBe(text);
    });
  });

  const canvasCases: Array<[UiLanguage, number, number, string]> = [
    ['en', 0, 0, '0 cards · 0 links'],
    ['en', 1, 0, '1 card · 0 links'],
    ['en', 2, 1, '2 cards · 1 link'],
    ['en', 5, 2, '5 cards · 2 links'],
    ['de', 1, 0, '1 Karte · 0 Verbindungen'],
    ['de', 2, 1, '2 Karten · 1 Verbindung'],
    ['de', 5, 5, '5 Karten · 5 Verbindungen'],
    ['pl', 0, 0, '0 kart · 0 połączeń'],
    ['pl', 1, 0, '1 karta · 0 połączeń'],
    ['pl', 2, 1, '2 karty · 1 połączenie'],
    ['pl', 5, 2, '5 kart · 2 połączenia'],
    ['pl', 22, 5, '22 karty · 5 połączeń'],
    ['pl', 12, 12, '12 kart · 12 połączeń'],
  ];

  it.each(canvasCases)('Canvas stats, %s, %i cards and %i links → "%s"', async (language, nodes, edges, text) => {
    await bootstrap(language, { canvas: canvasWith(nodes, edges) });
    render(<CanvasView />);
    await waitFor(() => {
      const summary = screen.getByTestId('canvas-view').querySelector('.view-count-summary');
      expect(summary?.textContent).toBe(text);
    });
  });
});

describe('Calendar agenda (c2)', () => {
  const items: CalendarItem[] = [
    { id: 'j1', date: '2026-12-09', title: '2026-12-09', kind: 'event', pageId: 'journals/2026-12-09.md' },
    { id: 'j2', date: '2026-12-10', title: '2026-12-10', kind: 'event', pageId: 'journals/2026-12-10.md' },
    {
      id: 'r1',
      date: '2026-12-10',
      time: '18:00',
      title: 'Podlać paprotkę',
      kind: 'alarm',
      pageId: 'journals/2026-12-10.md',
    },
  ];

  async function openAgenda(language: UiLanguage, railLabel: string) {
    setViewportWidth(1280);
    const client = new BrulionClient(transportWith(language, { calendarItems: items }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');
    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: railLabel }));
    const view = await screen.findByTestId('calendar-view');
    fireEvent.keyDown(window, { key: 'a' });
    const list = await within(view).findByTestId('calendar-agenda-list');
    return { view, list };
  }

  it.each<[UiLanguage, string, RegExp]>([
    ['en', 'Calendar', /^Agenda · [A-Z][a-z]+ \d{4}$/],
    ['de', 'Kalender', /^Agenda · [A-ZÄÖÜ][a-zäöü]+ \d{4}$/],
  ])('capitalizes the month in the %s Agenda title', async (language, railLabel, pattern) => {
    const { view } = await openAgenda(language, railLabel);
    expect(within(view).getByTestId('calendar-title').textContent).toMatch(pattern);
  });

  it('shows a journal entry with the Journal icon and badge, not an alarm or "event"', async () => {
    const { list } = await openAgenda('en', 'Calendar');
    const rows = await within(list).findAllByTestId('calendar-agenda-entry');
    const journalRows = rows.filter((row) => /2026-12-(09|10)$/.test(row.textContent?.replace('Journal', '') ?? ''));
    expect(journalRows).toHaveLength(2);
    for (const row of journalRows) {
      expect(within(row).getByTestId('calendar-journal-icon')).toHaveClass('lucide-book-open');
      expect(within(row).getByTestId('calendar-journal-badge')).toHaveTextContent('Journal');
      expect(row.querySelector('.lucide-alarm-clock')).toBeNull();
      expect(row.textContent).not.toContain('event');
    }

    // The alarm keeps its own look.
    const alarmRow = rows.find((row) => row.textContent?.includes('Podlać paprotkę'));
    expect(alarmRow?.querySelector('.lucide-alarm-clock')).not.toBeNull();
    expect(within(alarmRow as HTMLElement).queryByTestId('calendar-journal-badge')).toBeNull();
  });

  it('labels the journal badge in the UI language', async () => {
    const { list } = await openAgenda('de', 'Kalender');
    const badges = await within(list).findAllByTestId('calendar-journal-badge');
    expect(badges[0]).toHaveTextContent('Tagebuch');
  });
});

describe('mobile keyboard bar icons (c2)', () => {
  it('gives multi-select an icon of its own, distinct from the task checkbox', () => {
    setViewportWidth(390);
    render(
      <div>
        <textarea className="block-input" defaultValue="zażółć" />
        <MobileKeyboardBar />
      </div>,
    );
    const ta = document.querySelector('textarea.block-input') as HTMLTextAreaElement;
    fireEvent.focusIn(ta);
    fireEvent.focus(ta);

    const selectIcon = screen.getByTestId('mkb-select').querySelector('svg');
    const taskIcon = screen.getByTestId('mkb-task').querySelector('svg');
    expect(selectIcon).toHaveClass('lucide-list-checks');
    expect(taskIcon).not.toBeNull();
    expect(selectIcon?.innerHTML).not.toBe(taskIcon?.innerHTML);
  });
});

describe('spacing and single-line pills (c2)', () => {
  it('keeps segmented labels on one line', () => {
    expect(ruleBody(css('app.css'), '.b-segmented__item,\n.b-segmented__btn')).toMatch(
      /white-space:\s*nowrap/,
    );
    expect(ruleBody(css('automation-macros-plugins.css'), '.ext-top-tabs .b-segmented__item')).toMatch(
      /white-space:\s*nowrap/,
    );
    expect(ruleBody(css('productivity-suite.css'), '.habits-view-switch .b-segmented__item')).toMatch(
      /white-space:\s*nowrap/,
    );
    expect(ruleBody(css('productivity-suite.css'), '.habits-view-switch')).toMatch(/flex-shrink:\s*0/);
  });

  it('puts a gap between the runtime badge icon and its label', () => {
    const body = ruleBody(css('automation-macros-plugins.css'), '.ext-runtime-badge');
    expect(body).toMatch(/display:\s*inline-flex/);
    expect(body).toMatch(/align-items:\s*center/);
    expect(body).toMatch(/gap:\s*6px/);
    expect(body).toMatch(/white-space:\s*nowrap/);
  });

  it('leaves the vault name room next to compact header actions', () => {
    const app = css('app.css');
    expect(ruleBody(app, '.shell-tree__head-actions')).toMatch(/gap:\s*2px/);
    const compact = ruleBody(
      app,
      ":root:not([data-mobile-shell='true']) .shell-tree__head-actions .b-btn--icon",
    );
    expect(compact).toMatch(/width:\s*26px/);
    expect(compact).toMatch(/height:\s*26px/);
    const vault = ruleBody(app, '.shell-tree__vault-btn');
    expect(vault).toMatch(/flex:\s*1 1 auto/);
    expect(vault).toMatch(/min-width:\s*0/);
  });

  it('renders the header actions in their own group beside the vault button', async () => {
    setViewportWidth(1280);
    render(<App client={new BrulionClient(createMockTransport({ language: 'en' }))} />);
    const tree = await screen.findByTestId('page-tree');
    const actions = tree.querySelector('.shell-tree__head-actions') as HTMLElement;
    expect(actions.querySelectorAll('button')).toHaveLength(4);
    expect(actions.previousElementSibling).toBe(within(tree).getByTestId('pagetree-vault-btn'));
  });
});
