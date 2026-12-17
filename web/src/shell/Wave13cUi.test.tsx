import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type CalendarItem,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BORDERLESS_SHEET_STORAGE_KEY } from '@/styles/theme';
import { deduplicateCalendarItems } from '@/views/CalendarView';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createCalendarDuplicateTransport(): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  const extraItems: CalendarItem[] = [
    {
      id: 'dup-task-1',
      date: '2026-12-09',
      title: 'Pick up the baseboards from the store',
      kind: 'task',
      pageId: 'page-release',
      done: false,
    },
    {
      id: 'dup-rem-1',
      date: '2026-12-09',
      time: '16:00',
      title: 'Pick up the baseboards from the store',
      kind: 'alarm',
      pageId: 'page-release',
    },
  ];
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'calendar.range') {
        const rangeRes = res as RpcResult<'calendar.range'>;
        return {
          ...rangeRes,
          items: [...rangeRes.items, ...extraItems],
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

beforeEach(() => {
  window.localStorage.clear();
  document.documentElement.classList.remove('mobile-keyboard-open');
  delete document.documentElement.dataset.borderlessSheet;
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
  document.documentElement.classList.remove('mobile-keyboard-open');
  vi.restoreAllMocks();
});

describe('Wave 13C: Settings Search & Pills, Graph Cockpit, Calendar/Tasks/Search Polish & Mobile Keyboard Bar', () => {
  it('filters Settings sections/rows across PL/EN/DE keywords, renders grouped nav + live status pills, and persists borderless sheet toggle', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Settings' }));
    const settings = await screen.findByTestId('settings-view');

    // Grouped rounded-card sidebar navigation: Connections, Core, Integrations & Tools, and About
    const connectionsGroup = within(settings).getByTestId('settings-group-connections');
    const coreGroup = within(settings).getByTestId('settings-group-core');
    const integrationsGroup = within(settings).getByTestId('settings-group-integrations');
    const aboutGroup = within(settings).getByTestId('settings-group-about');
    expect(within(connectionsGroup).getByTestId('settings-nav-vault')).toBeInTheDocument();
    expect(within(connectionsGroup).getByTestId('settings-nav-sync')).toBeInTheDocument();
    expect(within(connectionsGroup).getByTestId('settings-nav-reminders')).toBeInTheDocument();
    expect(within(coreGroup).getByTestId('settings-nav-appearance')).toBeInTheDocument();
    expect(within(coreGroup).getByTestId('settings-nav-security')).toBeInTheDocument();
    expect(within(coreGroup).queryByTestId('settings-nav-about')).not.toBeInTheDocument();
    expect(within(integrationsGroup).getByTestId('settings-nav-ai')).toBeInTheDocument();
    expect(within(integrationsGroup).getByTestId('settings-nav-integrations')).toBeInTheDocument();
    expect(within(integrationsGroup).getByTestId('settings-nav-automation')).toBeInTheDocument();
    expect(within(integrationsGroup).getByTestId('settings-nav-publish')).toBeInTheDocument();
    expect(within(integrationsGroup).getByTestId('settings-nav-extensions')).toBeInTheDocument();
    expect(within(aboutGroup).getByTestId('settings-nav-about')).toBeInTheDocument();

    // Live status pills
    expect(within(settings).getByTestId('settings-status-pill-appearance')).toHaveTextContent(
      'Nocny 2',
    );
    expect(within(settings).getByTestId('settings-status-pill-security')).toHaveTextContent('PIN');
    expect(within(settings).getByTestId('settings-status-pill-sync')).toBeInTheDocument();

    // Switching to Light theme updates Appearance status pill live to Papier 2
    fireEvent.click(within(settings).getByRole('radio', { name: 'Light' }));
    await waitFor(() => {
      expect(within(settings).getByTestId('settings-status-pill-appearance')).toHaveTextContent(
        'Papier 2',
      );
    });

    // Clean borderless sheet toggle defaults to On (true) and writes localStorage + data attribute
    const borderlessToggle = within(settings).getByTestId('settings-borderless-sheet-toggle');
    expect(borderlessToggle).toHaveAttribute('role', 'switch');
    expect(borderlessToggle).toHaveAttribute('aria-checked', 'true');
    expect(document.documentElement.dataset.borderlessSheet).toBe('true');

    fireEvent.click(borderlessToggle);
    expect(borderlessToggle).toHaveAttribute('aria-checked', 'false');
    expect(window.localStorage.getItem(BORDERLESS_SHEET_STORAGE_KEY)).toBe('false');
    expect(document.documentElement.dataset.borderlessSheet).toBe('false');

    fireEvent.click(borderlessToggle);
    expect(window.localStorage.getItem(BORDERLESS_SHEET_STORAGE_KEY)).toBe('true');
    expect(document.documentElement.dataset.borderlessSheet).toBe('true');

    // Multilingual search: "szyfrowanie" filters to Sync / Security / Publish and displays matches
    const searchInput = within(settings).getByTestId('settings-search-input');
    fireEvent.change(searchInput, { target: { value: 'szyfrowanie' } });
    const matchesPanel = within(settings).getByTestId('settings-search-matches');
    expect(within(matchesPanel).getByTestId('settings-search-match-sync-e2e')).toBeInTheDocument();
    expect(within(matchesPanel).getByTestId('settings-search-match-security-pin')).toBeInTheDocument();
    expect(within(settings).queryByTestId('settings-nav-backups')).not.toBeInTheDocument();

    // Search "claude" auto-focuses AI Assistant section
    fireEvent.change(searchInput, { target: { value: 'claude' } });
    expect(within(settings).getByTestId('settings-ai-section')).toBeInTheDocument();
    expect(within(settings).getByTestId('settings-nav-ai')).toBeInTheDocument();
    expect(within(settings).queryByTestId('settings-nav-appearance')).not.toBeInTheDocument();

    // Search "github", "caldav", and Polish diacritic "wygląd"
    fireEvent.change(searchInput, { target: { value: 'github' } });
    expect(within(settings).getByTestId('settings-nav-integrations')).toBeInTheDocument();
    fireEvent.change(searchInput, { target: { value: 'caldav' } });
    expect(within(settings).getByTestId('settings-nav-integrations')).toBeInTheDocument();
    fireEvent.change(searchInput, { target: { value: 'wygląd' } });
    expect(within(settings).getByTestId('settings-nav-appearance')).toBeInTheDocument();

    // Clear search restores full sidebar
    fireEvent.click(within(settings).getByTestId('settings-search-clear'));
    expect(within(settings).getByTestId('settings-nav-backups')).toBeInTheDocument();
  });

  it('hides the Android section in a browser session on a phone-width viewport', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport({ language: 'en', platform: 'web' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation drawer' }));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Settings' }));
    const settings = await screen.findByTestId('settings-view');

    expect(within(settings).getByTestId('settings-group-core')).toBeInTheDocument();
    expect(within(settings).getByTestId('settings-nav-appearance')).toBeInTheDocument();
    expect(within(settings).queryByTestId('settings-nav-android')).not.toBeInTheDocument();
    expect(settings.textContent).not.toContain('Android');

    // Searching for Android settings finds nothing to open either.
    fireEvent.click(screen.getByTestId('mobile-settings-search-btn'));
    fireEvent.change(within(settings).getByTestId('settings-search-input'), {
      target: { value: 'widgets' },
    });
    expect(within(settings).queryByTestId('settings-nav-android')).not.toBeInTheDocument();
  });

  it('renders mobile grouped Settings menu with drill-down, search toggle, Back return, and horizontal swipe between sections', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport({ language: 'en', platform: 'android' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation drawer' }));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Settings' }));
    const settings = await screen.findByTestId('settings-view');

    // Mobile opens on the grouped rounded-card Settings menu (no inline detail pane yet)
    expect(within(settings).getByTestId('settings-group-connections')).toBeInTheDocument();
    expect(within(settings).getByTestId('settings-group-core')).toBeInTheDocument();
    expect(within(settings).getByTestId('settings-group-integrations')).toBeInTheDocument();
    expect(within(settings).getByTestId('settings-nav-android')).toBeInTheDocument();
    expect(within(settings).queryByTestId('settings-content-pane')).not.toBeInTheDocument();

    // Tapping the app-bar Search icon toggles inline search on the mobile Settings menu
    const searchToggle = screen.getByTestId('mobile-settings-search-btn');
    expect(within(settings).queryByTestId('settings-search-input')).not.toBeInTheDocument();
    fireEvent.click(searchToggle);
    const mobileSearch = within(settings).getByTestId('settings-search-input');
    fireEvent.change(mobileSearch, { target: { value: 'claude' } });
    expect(within(settings).getByTestId('settings-nav-ai')).toBeInTheDocument();
    expect(within(settings).queryByTestId('settings-nav-appearance')).not.toBeInTheDocument();
    fireEvent.click(searchToggle);
    expect(within(settings).queryByTestId('settings-search-input')).not.toBeInTheDocument();

    // Tap Appearance row -> drills down into Appearance detail with breadcrumb in mobile appbar
    fireEvent.click(within(settings).getByTestId('settings-nav-appearance'));
    expect(within(settings).getByTestId('settings-appearance-section')).toBeInTheDocument();
    expect(screen.getByTestId('mobile-appbar-breadcrumb')).toHaveTextContent('Appearance');

    const contentPane = within(settings).getByTestId('settings-content-pane');

    // Swipe starting within 48px of left edge is ignored (preserves drawer/system gesture)
    fireEvent.touchStart(contentPane, { touches: [{ clientX: 20, clientY: 200 }] });
    fireEvent.touchEnd(contentPane, { changedTouches: [{ clientX: 160, clientY: 202 }] });
    expect(within(settings).getByTestId('settings-appearance-section')).toBeInTheDocument();

    // Swipe left from middle advances from Appearance -> Editor
    fireEvent.touchStart(contentPane, { touches: [{ clientX: 280, clientY: 220 }] });
    fireEvent.touchEnd(contentPane, { changedTouches: [{ clientX: 120, clientY: 225 }] });
    expect(within(settings).getByTestId('settings-section-editor')).toBeInTheDocument();
    expect(screen.getByTestId('mobile-appbar-breadcrumb')).toHaveTextContent('Editor');

    // Swipe right returns from Editor -> Appearance
    fireEvent.touchStart(contentPane, { touches: [{ clientX: 120, clientY: 220 }] });
    fireEvent.touchEnd(contentPane, { changedTouches: [{ clientX: 280, clientY: 222 }] });
    expect(within(settings).getByTestId('settings-appearance-section')).toBeInTheDocument();

    // System Back returns from section detail back to the Settings menu
    act(() => {
      expect(window.__BRULION_HANDLE_ANDROID_BACK__?.()).toBe(true);
    });
    expect(within(settings).getByTestId('settings-group-connections')).toBeInTheDocument();
    expect(within(settings).queryByTestId('settings-content-pane')).not.toBeInTheDocument();
  });

  it('powers Interactive Graph Cockpit: zoom/reset, search/tag/depth filters, live side preview via page.read, and Open page action', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Graph' }));
    const graphView = await screen.findByTestId('graph-view');

    // Zoom controls, wheel zoom, node dragging & live percentage indicator
    expect(within(graphView).getByTestId('graph-zoom-indicator')).toHaveTextContent('100%');
    fireEvent.click(within(graphView).getByTestId('graph-zoom-in'));
    expect(within(graphView).getByTestId('graph-zoom-indicator')).toHaveTextContent('125%');
    fireEvent.click(within(graphView).getByTestId('graph-zoom-out'));
    expect(within(graphView).getByTestId('graph-zoom-indicator')).toHaveTextContent('100%');
    const graphSvg = within(graphView).getByTestId('graph-svg');
    fireEvent.wheel(graphSvg, { deltaY: -100 });
    expect(within(graphView).getByTestId('graph-zoom-indicator')).toHaveTextContent('115%');
    fireEvent.click(within(graphView).getByTestId('graph-zoom-reset'));
    expect(within(graphView).getByTestId('graph-zoom-indicator')).toHaveTextContent('100%');

    // Dragging a node repositions it locally and Reset restores original coordinates
    const dragNode = within(graphView).getByTestId('graph-node-page-nocny2');
    const initialCx = dragNode.querySelector('circle')!.getAttribute('cx');
    fireEvent(
      dragNode,
      new MouseEvent('pointerdown', { bubbles: true, button: 0, clientX: 100, clientY: 100 }),
    );
    fireEvent(
      graphSvg,
      new MouseEvent('pointermove', { bubbles: true, clientX: 145, clientY: 120 }),
    );
    fireEvent(
      graphSvg,
      new MouseEvent('pointerup', { bubbles: true, clientX: 145, clientY: 120 }),
    );
    expect(dragNode.querySelector('circle')!.getAttribute('cx')).not.toBe(initialCx);
    fireEvent.click(within(graphView).getByTestId('graph-zoom-reset'));
    expect(dragNode.querySelector('circle')!.getAttribute('cx')).toBe(initialCx);

    // Search filter narrows graph nodes
    const searchInput = within(graphView).getByTestId('graph-search-input');
    fireEvent.change(searchInput, { target: { value: 'Nocny' } });
    expect(within(graphView).getByTestId('graph-node-page-nocny2')).toBeInTheDocument();
    expect(within(graphView).queryByTestId('graph-node-page-books')).not.toBeInTheDocument();
    fireEvent.change(searchInput, { target: { value: '' } });

    // Tag filter narrows graph nodes by tag
    const tagSelect = within(graphView).getByTestId('graph-tag-filter');
    fireEvent.change(tagSelect, { target: { value: 'design' } });
    expect(within(graphView).getByTestId('graph-node-page-nocny2')).toBeInTheDocument();
    fireEvent.change(tagSelect, { target: { value: '' } });

    // Clicking a node selects it and opens the side preview pane WITHOUT leaving GraphView
    fireEvent.click(within(graphView).getByTestId('graph-node-page-nocny2'));
    const preview = await within(graphView).findByTestId('graph-preview-pane');
    expect(screen.getByTestId('graph-view')).toBeInTheDocument();
    expect(within(preview).getByTestId('graph-preview-title')).toHaveTextContent(
      'Nocny 2 — założenia',
    );
    await waitFor(() => {
      expect(within(preview).getByTestId('graph-preview-excerpt').textContent?.trim().length).toBeGreaterThan(
        10,
      );
    });
    expect(within(preview).getByTestId('graph-preview-tags')).toHaveTextContent('#design');

    // Depth slider switches to 1-hop neighborhood cleanly
    fireEvent.click(within(graphView).getByTestId('graph-depth-1'));
    expect(within(graphView).getByTestId('graph-depth-1')).toHaveAttribute('aria-pressed', 'true');

    // Clicking "Open page" navigates from Graph Cockpit to PageView
    fireEvent.click(within(preview).getByTestId('graph-preview-open-btn'));
    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).getByLabelText('Page title')).toHaveValue('Nocny 2 — założenia');
  });

  it('deduplicates same-day task + reminder entries into one unified Calendar entry with amber time badge and full tooltip', async () => {
    // Pure unit check on deduplicateCalendarItems
    const merged = deduplicateCalendarItems([
      {
        id: 't1',
        date: '2026-12-09',
        title: 'Pick up the baseboards from the store',
        kind: 'task',
        pageId: 'p1',
        done: false,
      },
      {
        id: 'r1',
        date: '2026-12-09',
        time: '16:00',
        title: 'Pick up the baseboards from the store',
        kind: 'reminder',
        pageId: 'p1',
      },
    ]);
    expect(merged).toHaveLength(1);
    expect(merged[0]?.hasTask).toBe(true);
    expect(merged[0]?.hasReminder).toBe(true);
    expect(merged[0]?.reminderTime).toBe('16:00');

    // Full UI render check
    setViewportWidth(1280);
    const client = new BrulionClient(createCalendarDuplicateTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Calendar' }));
    const calView = await screen.findByTestId('calendar-view');

    // Month cell for 2026-12-09 shows exactly ONE merged pill with full title + time tooltip
    const dec9Cell = calView.querySelector<HTMLButtonElement>('[data-date="2026-12-09"]')!;
    const mergedPills = within(dec9Cell).getAllByTestId('calendar-merged-pill');
    expect(mergedPills).toHaveLength(1);
    expect(mergedPills[0]).toHaveAttribute(
      'title',
      'Pick up the baseboards from the store · 16:00',
    );
    expect(mergedPills[0]).toHaveTextContent('16:00');
    expect(mergedPills[0]).toHaveTextContent('Pick up the baseboards from the store');

    // Clicking Dec 9 opens Day Panel with ONE merged row showing task status + amber time chip
    fireEvent.click(dec9Cell);
    const dayPanel = within(calView).getByTestId('calendar-day-panel');
    const mergedEntries = within(dayPanel).getAllByTestId('calendar-merged-entry');
    expect(mergedEntries).toHaveLength(1);
    expect(mergedEntries[0]).toHaveTextContent('Pick up the baseboards from the store');
    expect(mergedEntries[0]).toHaveTextContent('16:00');
    expect(mergedEntries[0]).toHaveTextContent('Task · Reminder');
  });

  it('displays Search counts as "N notes · M matches" and expands "+K more in this note" inline', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Search' }));
    const searchView = await screen.findByTestId('search-view');

    const input = within(searchView).getByLabelText('Search notes, tasks, and tags…');
    fireEvent.change(input, { target: { value: 'Nocny' } });

    // Count badge displays "N notes · M matches"
    const countBadge = await within(searchView).findByTestId('search-results-count');
    expect(countBadge.textContent).toMatch(/\d+\s+notes\s+·\s+\d+\s+matches/);

    // Expand "+K more in this note" inline
    const moreBtn = await within(searchView).findByTestId('search-more-toggle-page-nocny2');
    expect(moreBtn).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(moreBtn);

    const extraContainer = await within(searchView).findByTestId('search-extra-matches-page-nocny2');
    expect(moreBtn).toHaveAttribute('aria-expanded', 'true');
    await waitFor(() => {
      expect(extraContainer.querySelectorAll('button').length).toBeGreaterThan(0);
    });

    // Clicking again collapses inline extra matches
    fireEvent.click(moreBtn);
    expect(within(searchView).queryByTestId('search-extra-matches-page-nocny2')).not.toBeInTheDocument();
  });

  it('shows neutral priority chips, opens Task Detail Inspector Card on desktop, and reveals swipe actions with haptic tick on mobile', async () => {
    // 1. Desktop: neutral priority chip + Task Detail Inspector Card
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Tasks' }));
    const tasksView = await screen.findByTestId('tasks-view');

    const highPriorityChip = within(tasksView).getAllByText('High')[0]!.closest('.b-chip')!;
    expect(highPriorityChip.className).toContain('task-priority-chip');
    expect(highPriorityChip.className).not.toContain('b-chip--overdue');

    const firstRow = within(tasksView).getByTestId('task-row-task-1');
    fireEvent.click(firstRow);

    const detailCard = await within(tasksView).findByTestId('task-detail-card');
    expect(within(detailCard).getByTestId('task-detail-source-link')).toBeInTheDocument();
    expect(within(detailCard).getByTestId('task-detail-tomorrow-btn')).toBeInTheDocument();
    expect(within(detailCard).getByTestId('task-detail-open-note-btn')).toBeInTheDocument();
    expect(within(detailCard).getByTestId('task-detail-toggle-btn')).toBeInTheDocument();

    // Move task to Tomorrow from Detail Card
    fireEvent.click(within(detailCard).getByTestId('task-detail-tomorrow-btn'));
    await waitFor(() => {
      expect(within(detailCard).getByTestId('task-detail-tomorrow-btn')).toBeDisabled();
    });

    // 2. Touch / Mobile: horizontal swipe-left reveals Tomorrow & Complete actions + haptic tick
    const vibrateMock = vi.fn(() => true);
    Object.defineProperty(navigator, 'vibrate', {
      configurable: true,
      value: vibrateMock,
    });
    setViewportWidth(390);

    const swipeTargetRow = within(tasksView).getByTestId('task-row-task-2');
    const swipeWrap = within(tasksView).getByTestId('task-swipe-task-2');
    expect(swipeWrap).toHaveAttribute('data-swiped', 'false');

    fireEvent.touchStart(swipeTargetRow, { touches: [{ clientX: 300, clientY: 160 }] });
    fireEvent.touchMove(swipeTargetRow, { touches: [{ clientX: 160, clientY: 162 }] });
    fireEvent.touchEnd(swipeTargetRow, { changedTouches: [{ clientX: 140, clientY: 162 }] });

    expect(swipeWrap).toHaveAttribute('data-swiped', 'true');
    expect(vibrateMock).toHaveBeenCalledWith(10);
    expect(within(swipeWrap).getByTestId('task-swipe-tomorrow-task-2')).toBeInTheDocument();
    expect(within(swipeWrap).getByTestId('task-swipe-complete-task-2')).toBeInTheDocument();
  });

  it('shows MobileKeyboardBar on mobile editor focus, sets mobile-keyboard-open to hide bottom pill, inserts syntax, and dismisses on Done', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Bottom pill present, keyboard bar absent before focus
    expect(screen.getByTestId('mobile-pill')).toBeInTheDocument();
    expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
    expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(false);

    // Click a block in JournalView to focus its .block-input textarea
    const firstBlock = document.querySelector<HTMLElement>('.block-content--clickable')!;
    fireEvent.click(firstBlock);

    const blockInput = await waitFor(() => {
      const el = document.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(el).not.toBeNull();
      return el!;
    });
    fireEvent.focusIn(blockInput);

    // MobileKeyboardBar renders with all quick tools and adds mobile-keyboard-open class
    const kbBar = await screen.findByTestId('mobile-keyboard-bar');
    expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(true);
    expect(within(kbBar).getByTestId('mkb-task')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-reminder')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-slash')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-link')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-tag')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-indent')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-outdent')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-done')).toBeInTheDocument();

    // Tapping #Tag inserts '#' into the active block editor
    fireEvent.click(within(kbBar).getByTestId('mkb-tag'));
    expect(blockInput.value).toContain('#');

    // Tapping Done blurs the editor, dismisses MobileKeyboardBar, and restores bottom pill
    fireEvent.click(within(kbBar).getByTestId('mkb-done'));
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
      expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(false);
    });

    // Switching to desktop viewport keeps MobileKeyboardBar hidden on editor focus
    setViewportWidth(1280);
    const desktopBlock = document.querySelector<HTMLElement>('.block-content--clickable')!;
    fireEvent.click(desktopBlock);
    const desktopInput = await waitFor(() => {
      const el = document.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(el).not.toBeNull();
      return el!;
    });
    fireEvent.focusIn(desktopInput);
    expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
    expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(false);
  });
});
