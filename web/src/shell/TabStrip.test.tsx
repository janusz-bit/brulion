import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import type { DestinationKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { TabStrip } from './TabStrip';

const TAB_WIDTH = 120;
const LIST_WIDTH = 444;

const DESTINATIONS: DestinationKind[] = [
  'tasks',
  'calendar',
  'flashcards',
  'habits',
  'gym',
  'canvas',
  'bases',
  'graph',
];

/** jsdom lays nothing out: give the tab list and its tabs the geometry of a strip that overflows. */
function mockTabGeometry() {
  const saved = (['offsetLeft', 'offsetWidth', 'scrollWidth', 'clientWidth'] as const).map(
    (name) => [name, Object.getOwnPropertyDescriptor(HTMLElement.prototype, name)] as const,
  );
  const isTab = (el: HTMLElement) => el.classList.contains('shell-tab');
  const isList = (el: Element) => el.classList.contains('shell-tabs__list');
  Object.defineProperty(HTMLElement.prototype, 'offsetLeft', {
    configurable: true,
    get(this: HTMLElement) {
      return isTab(this) ? Array.from(this.parentElement?.children ?? []).indexOf(this) * TAB_WIDTH : 0;
    },
  });
  Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
    configurable: true,
    get(this: HTMLElement) {
      return isTab(this) ? TAB_WIDTH : 0;
    },
  });
  Object.defineProperty(HTMLElement.prototype, 'scrollWidth', {
    configurable: true,
    get(this: HTMLElement) {
      return isList(this) ? this.children.length * TAB_WIDTH : 0;
    },
  });
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', {
    configurable: true,
    get(this: HTMLElement) {
      return isList(this) ? LIST_WIDTH : 0;
    },
  });
  return () => {
    for (const [name, descriptor] of saved) {
      if (descriptor) Object.defineProperty(HTMLElement.prototype, name, descriptor);
      else delete (HTMLElement.prototype as unknown as Record<string, unknown>)[name];
    }
  };
}

function tabIdAt(index: number): string {
  const tab = useAppStore.getState().tabs[index];
  if (!tab) throw new Error(`no tab at ${index}`);
  return tab.id;
}

async function openManyTabs() {
  const client = new BrulionClient(createMockTransport());
  await useAppStore.getState().bootstrap(client);
  for (const destination of DESTINATIONS) {
    // Plain navigation stays in the active tab (as in v0.38); these are opened as new tabs.
    await useAppStore.getState().navigate({ destination }, { newTab: true });
  }
}

describe('TabStrip with more tabs than fit (M13)', () => {
  let restoreGeometry: () => void = () => undefined;

  beforeEach(() => {
    window.localStorage.clear();
    restoreGeometry = mockTabGeometry();
  });

  afterEach(() => {
    restoreGeometry();
    useAppStore.getState().dispose();
  });

  it('keeps the tools outside the scrolling tab list', async () => {
    await openManyTabs();
    render(<TabStrip />);

    const strip = screen.getByTestId('tab-strip');
    const list = within(strip).getByRole('tablist');
    const tools = strip.querySelector('.shell-tabs__tools');
    const scroller = strip.querySelector('.shell-tabs__scroller');
    expect(within(list).getAllByRole('tab').length).toBeGreaterThanOrEqual(8);
    expect(tools).not.toBeNull();
    expect(scroller).not.toBeNull();
    expect(list.contains(tools)).toBe(false);
    expect(scroller?.contains(tools ?? null)).toBe(false);
    expect(scroller?.contains(list)).toBe(true);
    expect(tools?.parentElement).toBe(strip);
    expect(within(tools as HTMLElement).getByTestId('tabstrip-stacked-btn')).toBeInTheDocument();
  });

  it('scrolls the active tab into view when the tab changes', async () => {
    await openManyTabs();
    render(<TabStrip />);
    const list = screen.getByRole('tablist');
    const tabs = within(list).getAllByRole('tab');
    const count = tabs.length;

    // The last tab is the active one: the list ends at it.
    expect(tabs[count - 1]).toHaveAttribute('aria-selected', 'true');
    await waitFor(() => expect(list.scrollLeft).toBeGreaterThanOrEqual(count * TAB_WIDTH - LIST_WIDTH));
    expect(screen.getByTestId('tabstrip-scroll-left')).toBeInTheDocument();
    expect(screen.queryByTestId('tabstrip-scroll-right')).not.toBeInTheDocument();

    // Choosing the first tab scrolls back to the start.
    await act(async () => {
      await useAppStore.getState().selectTab(tabIdAt(0));
    });
    await waitFor(() => expect(list.scrollLeft).toBe(0));
    expect(screen.queryByTestId('tabstrip-scroll-left')).not.toBeInTheDocument();
    expect(screen.getByTestId('tabstrip-scroll-right')).toBeInTheDocument();

    // A tab in the middle that is hidden on the right comes fully into view.
    const middle = 5;
    await act(async () => {
      await useAppStore.getState().selectTab(tabIdAt(middle));
    });
    await waitFor(() => {
      expect(list.scrollLeft).toBeGreaterThan(0);
      expect(list.scrollLeft).toBeLessThanOrEqual(middle * TAB_WIDTH);
      expect(list.scrollLeft + LIST_WIDTH).toBeGreaterThanOrEqual((middle + 1) * TAB_WIDTH);
    });
    expect(screen.getByTestId('tabstrip-scroll-left')).toBeInTheDocument();
    expect(screen.getByTestId('tabstrip-scroll-right')).toBeInTheDocument();
  });

  it('shows ‹ › only on the sides that hide tabs and scrolls the strip with them', async () => {
    await openManyTabs();
    await useAppStore.getState().selectTab(tabIdAt(0));
    render(<TabStrip />);
    const list = screen.getByRole('tablist');
    const max = within(list).getAllByRole('tab').length * TAB_WIDTH - LIST_WIDTH;

    expect(list.scrollLeft).toBe(0);
    expect(screen.queryByTestId('tabstrip-scroll-left')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('tabstrip-scroll-right'));
    expect(list.scrollLeft).toBeGreaterThan(0);
    expect(screen.getByTestId('tabstrip-scroll-left')).toBeInTheDocument();

    // To the end: › goes away, ‹ stays.
    for (let i = 0; i < 10 && screen.queryByTestId('tabstrip-scroll-right'); i += 1) {
      fireEvent.click(screen.getByTestId('tabstrip-scroll-right'));
    }
    expect(list.scrollLeft).toBe(max);
    expect(screen.queryByTestId('tabstrip-scroll-right')).not.toBeInTheDocument();

    // Scrolling by hand (a wheel, a drag) updates the buttons as well.
    list.scrollLeft = 0;
    fireEvent.scroll(list);
    expect(screen.queryByTestId('tabstrip-scroll-left')).not.toBeInTheDocument();
    expect(screen.getByTestId('tabstrip-scroll-right')).toBeInTheDocument();
  });

  it('shows no scroll buttons when every tab fits, also with stacked tabs', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().navigate({ destination: 'tasks' });
    render(<TabStrip />);

    expect(screen.queryByTestId('tabstrip-scroll-left')).not.toBeInTheDocument();
    expect(screen.queryByTestId('tabstrip-scroll-right')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('tabstrip-stacked-btn'));
    expect(screen.getByTestId('tab-strip')).toHaveClass('shell-tabs--stacked');
    expect(screen.queryByTestId('tabstrip-scroll-left')).not.toBeInTheDocument();
    expect(screen.queryByTestId('tabstrip-scroll-right')).not.toBeInTheDocument();
  });
});

describe('Navigation and tabs (pre-Rust behaviour)', () => {
  it('replaces the active tab when navigating and opens a tab only when asked', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    const before = useAppStore.getState().tabs.length;
    for (const destination of DESTINATIONS) {
      await useAppStore.getState().navigate({ destination });
    }
    expect(useAppStore.getState().tabs.length).toBe(Math.max(1, before));

    await useAppStore.getState().navigate({ destination: 'journal' }, { newTab: true });
    expect(useAppStore.getState().tabs.length).toBe(Math.max(1, before) + 1);
  });
});
