import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import pkg from '../../package.json';
import { App } from '@/App';
import { translate, translatePlural } from '@/i18n';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import { buildInspectorWeekDays } from '@/shell/Inspector';
import { classifyViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';

function setViewportSize(width: number, height: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  Object.defineProperty(window, 'innerHeight', {
    writable: true,
    configurable: true,
    value: height,
  });
  fireEvent(window, new Event('resize'));
}

beforeEach(() => {
  window.localStorage.clear();
  delete window.__BRULION_ANDROID_INSETS__;
  document.documentElement.classList.remove('mobile-keyboard-open');
  document.documentElement.style.removeProperty('--brulion-ime-bottom');
  document.documentElement.style.removeProperty('--brulion-font-scale');
  delete document.documentElement.dataset.androidIme;
  delete document.documentElement.dataset.androidNative;
  delete document.documentElement.dataset.mobileShell;
  delete document.documentElement.dataset.landscapePhone;
  setViewportSize(390, 844);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__BRULION_ANDROID_INSETS__;
  document.documentElement.classList.remove('mobile-keyboard-open');
  document.documentElement.style.removeProperty('--brulion-ime-bottom');
  document.documentElement.style.removeProperty('--brulion-font-scale');
  delete document.documentElement.dataset.androidIme;
  delete document.documentElement.dataset.androidNative;
  delete document.documentElement.dataset.mobileShell;
  delete document.documentElement.dataset.landscapePhone;
  vi.restoreAllMocks();
});

describe('Android / Mobile UI polish inspired by Brulion v0.38.3', () => {
  it('renders v0.38.3 top bar with vault initial avatar, contextual back button, breadcrumb on pages, and overflow menu', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const appbar = screen.getByTestId('mobile-appbar');
    const avatarBtn = within(appbar).getByTestId('mobile-avatar-btn');
    expect(avatarBtn).toHaveTextContent('B');
    // No back button on initial root screen
    expect(within(appbar).queryByTestId('mobile-back-btn')).not.toBeInTheDocument();

    // Open overflow menu and jump to Inspector
    fireEvent.click(within(appbar).getByTestId('mobile-overflow-btn'));
    const overflowMenu = await screen.findByTestId('mobile-overflow-menu');
    fireEvent.click(within(overflowMenu).getByRole('menuitem', { name: 'Otwórz inspektor' }));
    expect(screen.getByTestId('mobile-inspector')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });

    // Open left drawer: verify grouped places, hierarchical folder tree, and open a page
    fireEvent.click(avatarBtn);
    const drawer = await screen.findByTestId('mobile-drawer');
    expect(within(drawer).getByTestId('mobile-drawer-tree')).toBeInTheDocument();

    const firstPageBtn = drawer.querySelector<HTMLButtonElement>('.mobile-drawer__tree-row--page')!;
    expect(firstPageBtn).not.toBeNull();
    fireEvent.click(firstPageBtn);

    await screen.findByTestId('page-view');

    // Back button and folder breadcrumb now appear in the top bar
    expect(within(appbar).getByTestId('mobile-back-btn')).toBeInTheDocument();
    expect(within(appbar).getByTestId('mobile-appbar-breadcrumb')).toHaveTextContent('Projekty');

    // Tapping Back returns to Journal
    fireEvent.click(within(appbar).getByTestId('mobile-back-btn'));
    await screen.findByTestId('journal-view');
  });

  it('keeps Journal content above the fold on phone as in v0.38: meta row, eyebrow date, then the day’s blocks', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    const journal = await screen.findByTestId('journal-view');

    // Top utility row with days count + Go to day…
    const meta = within(journal).getByTestId('journal-stream-meta');
    expect(meta).toHaveTextContent(/dni z notatkami/i);
    expect(within(meta).getByRole('button', { name: /Przejdź do dnia/i })).toBeInTheDocument();

    // Today: "Dziś · <weekday>" above the date, an icon to open the day as a page.
    const today = journal.querySelector('.journal-day--today');
    expect(today).not.toBeNull();
    expect(today!.querySelector('.journal-day__eyebrow')).toHaveTextContent(/^Dziś · /);
    expect(within(today as HTMLElement).getByRole('button', { name: 'Otwórz jako stronę' })).toBeInTheDocument();

    // Nothing stands between the date and the day's blocks.
    expect(journal.querySelector('form.quick-capture')).toBeNull();
    expect(within(journal).queryByTestId('today-summary-strip')).not.toBeInTheDocument();
    expect(within(journal).queryByTestId('periodic-notes-strip')).not.toBeInTheDocument();
    expect(within(journal).queryByTestId('journal-day-plan')).not.toBeInTheDocument();
    expect(within(journal).queryByTestId('journal-day-tasks')).not.toBeInTheDocument();
    const head = today!.querySelector('.journal-day__head');
    expect(head?.nextElementSibling?.querySelector('.block-row')).not.toBeNull();
  });

  it('renders editorial v0.38.3 Note header on phone with collapsible Properties summary and overflow page actions menu', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Navigate to a note with properties via drawer
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Nocny 2 — założenia' }));

    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).getByTestId('page-mobile-top-row')).toBeInTheDocument();

    // Properties start collapsed behind "> Właściwości (3) status: aktywny"
    const propsToggle = within(pageView).getByTestId('page-mobile-props-toggle');
    expect(propsToggle).toHaveAttribute('aria-expanded', 'false');
    expect(propsToggle).toHaveTextContent('Właściwości');
    expect(propsToggle).toHaveTextContent('status: aktywny');
    expect(within(pageView).queryByTestId('page-properties')).not.toBeInTheDocument();

    fireEvent.click(propsToggle);
    expect(propsToggle).toHaveAttribute('aria-expanded', 'true');
    expect(within(pageView).getByTestId('page-properties')).toBeInTheDocument();

    // Page actions overflow menu holds mode switcher, history, QR, encrypt, delete
    fireEvent.click(within(pageView).getByTestId('page-mobile-actions-btn'));
    const menu = await within(pageView).findByTestId('page-mobile-menu');
    expect(within(menu).getByTestId('page-history-btn')).toBeInTheDocument();
    expect(within(menu).getByTestId('page-qr-btn')).toBeInTheDocument();
    expect(within(menu).getByTestId('page-encrypt-btn')).toBeInTheDocument();
  });

  it('renders v0.38.3 monochrome icon keyboard bar for note blocks, and hides bottom pill without note toolbar when focusing Agents composer', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Focus a journal block -> shows monochrome editing toolbar with move/date/undo/redo buttons
    const firstBlock = document.querySelector<HTMLElement>('.block-content--clickable')!;
    fireEvent.click(firstBlock);
    const blockInput = await waitFor(() => {
      const el = document.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(el).not.toBeNull();
      return el!;
    });
    fireEvent.focusIn(blockInput);

    const kbBar = await screen.findByTestId('mobile-keyboard-bar');
    expect(within(kbBar).getByTestId('mkb-outdent')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-indent')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-move-up')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-move-down')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-date')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-undo')).toBeInTheDocument();
    expect(within(kbBar).getByTestId('mkb-redo')).toBeInTheDocument();

    // Dismiss note toolbar
    fireEvent.click(within(kbBar).getByTestId('mkb-done'));
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
    });

    // Switch to Agents and focus chat composer: hides bottom pill without popping up Markdown toolbar
    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Agenci' }));
    const agentsView = await screen.findByTestId('agents-view');
    const composer = within(agentsView).getByLabelText('Napisz, co agent ma zrobić…');
    fireEvent.focusIn(composer);

    await waitFor(() => {
      expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(true);
    });
    expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
  });

  it('supports clear button in SearchView and renders compact dot indicators in CalendarView cells', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Search clear button
    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Szukaj' }));
    const searchView = await screen.findByTestId('search-view');
    const searchInput = within(searchView).getByLabelText('Szukaj w notatkach, zadaniach i tagach…');
    expect(within(searchView).queryByTestId('search-clear-btn')).not.toBeInTheDocument();

    fireEvent.change(searchInput, { target: { value: 'Brulion' } });
    const clearBtn = await within(searchView).findByTestId('search-clear-btn');
    fireEvent.click(clearBtn);
    expect(searchInput).toHaveValue('');

    // Calendar cell dot indicators
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Kalendarz' }));
    const calView = await screen.findByTestId('calendar-view');
    expect(calView.querySelectorAll('.calendar-cell__dots .calendar-dot').length).toBeGreaterThan(0);
  });

  it('computes dynamic localized Inspector week days from todayIso', () => {
    const plWeek = buildInspectorWeekDays('2026-12-08', 'pl');
    expect(plWeek).toHaveLength(7);
    expect(plWeek.map((d) => `${d.label} ${d.num}`)).toEqual([
      'Pn 7',
      'Wt 8',
      'Śr 9',
      'Cz 10',
      'Pt 11',
      'So 12',
      'Nd 13',
    ]);
    expect(plWeek.filter((d) => d.today).map((d) => d.date)).toEqual(['2026-12-08']);

    const enWeek = buildInspectorWeekDays('2026-12-08', 'en');
    expect(enWeek[1]).toEqual({ label: 'Tue', num: '8', date: '2026-12-08', today: true });

    const deWeek = buildInspectorWeekDays('2026-12-08', 'de');
    expect(deWeek[1]).toEqual({ label: 'Di', num: '8', date: '2026-12-08', today: true });
  });

  it('displays live package version in Settings About section instead of stale hardcoded version', async () => {
    setViewportSize(1280, 800);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
    );
    const settingsView = await screen.findByTestId('settings-view');
    fireEvent.click(within(settingsView).getByRole('button', { name: /O aplikacji/i }));

    const versionEl = await within(settingsView).findByTestId('settings-about-version');
    expect(versionEl).toHaveTextContent(`v${pkg.version}`);
  });

  it('renders Agents empty canvas with New Thread CTA on phone when no threads exist and creates a thread on tap', async () => {
    const baseTransport = createMockTransport();
    let created = false;
    const emptyAgentsTransport: RpcTransport = {
      kind: baseTransport.kind,
      async call(method, params) {
        if (method === 'agents.list' && !created) {
          return {
            threads: [],
            waitingCount: 0,
            runningCount: 0,
            devices: [],
          } as unknown as Awaited<ReturnType<RpcTransport['call']>>;
        }
        if (method === 'agents.send') {
          created = true;
        }
        return baseTransport.call(method, params);
      },
      subscribe: baseTransport.subscribe.bind(baseTransport),
      dispose: baseTransport.dispose?.bind(baseTransport),
    };

    const client = new BrulionClient(emptyAgentsTransport);
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Agenci' }));
    const agentsView = await screen.findByTestId('agents-view');

    const emptyCanvas = await within(agentsView).findByTestId('agents-empty-canvas');
    const newThreadBtn = within(emptyCanvas).getByTestId('agents-empty-new-thread-btn');
    fireEvent.click(newThreadBtn);

    await waitFor(() => {
      expect(within(agentsView).queryByTestId('agents-empty-canvas')).not.toBeInTheDocument();
      expect(
        within(agentsView).getByLabelText('Napisz, co agent ma zrobić…'),
      ).toBeInTheDocument();
    });
  });

  it('tracks native Android edge-to-edge IME insets to lift MobileKeyboardBar above the keyboard and restore bottom nav on dismiss', async () => {
    const emitAndroidInsets = (detail: {
      safeTop: number;
      safeBottom: number;
      imeBottom: number;
      imeVisible: boolean;
      imeAnimating: boolean;
    }) => {
      window.__BRULION_ANDROID_INSETS__ = detail;
      document.documentElement.style.setProperty('--brulion-safe-top', `${detail.safeTop}px`);
      document.documentElement.style.setProperty('--brulion-safe-bottom', `${detail.safeBottom}px`);
      document.documentElement.style.setProperty('--brulion-ime-bottom', `${detail.imeBottom}px`);
      document.documentElement.dataset.androidIme =
        detail.imeVisible || detail.imeBottom > 0 ? 'open' : 'closed';
      window.dispatchEvent(new CustomEvent('brulion:insets', { detail }));
    };

    emitAndroidInsets({
      safeTop: 40,
      safeBottom: 24,
      imeBottom: 0,
      imeVisible: false,
      imeAnimating: false,
    });

    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Focusing a block before native IME opens keeps bottom nav visible without premature bar flash
    const firstBlock = document.querySelector<HTMLElement>('.block-content--clickable')!;
    fireEvent.click(firstBlock);
    await waitFor(() => {
      const el = document.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(el).not.toBeNull();
      expect(document.activeElement).toBe(el);
    });

    expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
    expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(false);

    // Native Android keyboard opens (336dp overlap) -> bar lifts cleanly above keyboard and pill hides
    // (even without an extra focusin event, brulion:insets syncs with document.activeElement)
    act(() => {
      emitAndroidInsets({
        safeTop: 40,
        safeBottom: 24,
        imeBottom: 336,
        imeVisible: true,
        imeAnimating: false,
      });
    });

    const kbBar = await screen.findByTestId('mobile-keyboard-bar');
    expect(kbBar).toHaveAttribute('data-keyboard-lifted', 'true');
    expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(true);

    // Mid-slide keyboard dismissal keeps bar attached to the sliding keyboard top
    act(() => {
      emitAndroidInsets({
        safeTop: 40,
        safeBottom: 24,
        imeBottom: 140,
        imeVisible: false,
        imeAnimating: true,
      });
    });
    expect(screen.getByTestId('mobile-keyboard-bar')).toBeInTheDocument();

    // Keyboard finishes closing while textarea still has focus -> bar hides & bottom nav pill returns
    act(() => {
      emitAndroidInsets({
        safeTop: 40,
        safeBottom: 24,
        imeBottom: 0,
        imeVisible: false,
        imeAnimating: false,
      });
    });

    await waitFor(() => {
      expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
      expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(false);
    });

    // Re-opening keyboard on the still-focused block brings the lifted toolbar right back
    act(() => {
      emitAndroidInsets({
        safeTop: 40,
        safeBottom: 24,
        imeBottom: 336,
        imeVisible: true,
        imeAnimating: false,
      });
    });

    const restoredBar = await screen.findByTestId('mobile-keyboard-bar');
    expect(restoredBar).toHaveAttribute('data-keyboard-lifted', 'true');
    expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(true);
  });

  it('uses singular Polish days-with-notes label for 1 day and avoids duplicate empty ghost bullet beneath an empty root block', async () => {
    const baseTransport = createMockTransport();
    const singleEmptyDayTransport: RpcTransport = {
      kind: baseTransport.kind,
      async call(method, params) {
        if (method === 'journal.list') {
          return {
            days: [
              {
                date: '2026-12-08',
                pageId: 'journal/2026-12-08',
                heading: 'wtorek, 8 grudnia 2026',
                isToday: true,
                blocks: [
                  {
                    id: 'j-empty-1',
                    text: '',
                    indent: 0,
                    isTask: false,
                    done: false,
                    collapsed: false,
                    hasChildren: false,
                    ticks: [],
                  },
                ],
              },
            ],
            totalDaysWithNotes: 1,
            todaySummary: {
              date: '2026-12-08',
              overdueCount: 0,
              nextAlarm: null,
              waitingAgentsCount: 0,
            },
          } as unknown as Awaited<ReturnType<RpcTransport['call']>>;
        }
        if (method === 'tasks.list') {
          return {
            items: [],
            counts: { all: 0, overdue: 0, today: 0, reminder: 0, done: 0 },
          } as unknown as Awaited<ReturnType<RpcTransport['call']>>;
        }
        if (method === 'habits.summary') {
          return {
            today: '2026-12-08',
            habits: [],
          } as unknown as Awaited<ReturnType<RpcTransport['call']>>;
        }
        if (method === 'agents.list') {
          return {
            threads: [],
            waitingCount: 0,
            runningCount: 0,
            devices: [],
          } as unknown as Awaited<ReturnType<RpcTransport['call']>>;
        }
        return baseTransport.call(method, params);
      },
      subscribe: baseTransport.subscribe.bind(baseTransport),
      dispose: baseTransport.dispose?.bind(baseTransport),
    };

    const client = new BrulionClient(singleEmptyDayTransport);
    render(<App client={client} />);
    const journal = await screen.findByTestId('journal-view');

    expect(within(journal).getByTestId('journal-stream-meta')).toHaveTextContent(
      '1 dzień z notatkami',
    );
    expect(within(journal).queryByTestId('outliner-append-row')).not.toBeInTheDocument();

    // Empty vault with zero tasks/reminders/agents/habits hides the dead "Dziś" brief button completely
    expect(within(journal).queryByTestId('today-summary-strip')).not.toBeInTheDocument();
  });

  it('handles Android system Back in strict priority order: popover -> modal -> drawer -> navigation -> root exit', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const dispatchBack = () => {
      expect(typeof window.__BRULION_HANDLE_ANDROID_BACK__).toBe('function');
      return window.__BRULION_HANDLE_ANDROID_BACK__!();
    };

    // Root Journal with nothing open yields back to Android (allows native predictive-back exit)
    expect(dispatchBack()).toBe(false);

    // Navigate to a page via drawer -> opens page with historyBack = [journal]
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    const firstPageBtn = drawer.querySelector<HTMLButtonElement>('.mobile-drawer__tree-row--page')!;
    fireEvent.click(firstPageBtn);
    await screen.findByTestId('page-view');

    // Open mobile drawer, then open Command Palette modal, then open header overflow menu on top
    act(() => {
      useAppStore.getState().setMobileDrawerOpen(true);
      useAppStore.getState().setPaletteOpen(true);
    });
    expect(screen.getByTestId('mobile-drawer')).toBeInTheDocument();
    // The palette's chunk loads on first use.
    expect(await screen.findByRole('dialog', { name: 'Paleta poleceń' })).toBeInTheDocument();

    // 1st Back: closes Command Palette modal (priority 90)
    act(() => {
      expect(dispatchBack()).toBe(true);
    });
    expect(screen.queryByRole('dialog', { name: 'Paleta poleceń' })).not.toBeInTheDocument();
    expect(screen.getByTestId('mobile-drawer')).toBeInTheDocument();

    // 2nd Back: closes Mobile Drawer
    act(() => {
      expect(dispatchBack()).toBe(true);
    });
    expect(screen.queryByTestId('mobile-drawer')).not.toBeInTheDocument();
    expect(screen.getByTestId('page-view')).toBeInTheDocument();

    // 3rd Back: navigates back to Journal via historyBack
    act(() => {
      expect(dispatchBack()).toBe(true);
    });
    await screen.findByTestId('journal-view');

    // 4th Back on root Journal returns false so Android exits cleanly
    expect(dispatchBack()).toBe(false);

    // Non-root destination with empty history returns to Journal first, then exits
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tasks' }, { recordHistory: false });
    });
    await screen.findByTestId('tasks-view');
    act(() => {
      expect(dispatchBack()).toBe(true);
    });
    await screen.findByTestId('journal-view');
    expect(dispatchBack()).toBe(false);

    // Active App Lock screen must NEVER be dismissed by Android Back
    act(() => {
      useAppStore.setState((prev) => ({
        lockStatus: { ...prev.lockStatus, locked: true },
      }));
    });
    expect(dispatchBack()).toBe(false);
  });

  it('keeps phone rotated to landscape (e.g. Pixel 914×411) in mobile shell instead of 3-pane desktop', async () => {
    expect(classifyViewport(914, 411)).toEqual({
      width: 914,
      height: 411,
      mode: 'phone',
      usesPill: true,
      isLandscapePhone: true,
    });
    expect(classifyViewport(820, 1180)).toEqual({
      width: 820,
      height: 1180,
      mode: 'tablet',
      usesPill: false,
      isLandscapePhone: false,
    });
    expect(classifyViewport(1280, 800)).toEqual({
      width: 1280,
      height: 800,
      mode: 'desktop',
      usesPill: false,
      isLandscapePhone: false,
    });

    setViewportSize(914, 411);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const shell = screen.getByTestId('app-shell');
    expect(shell).toHaveAttribute('data-viewport', 'phone');
    expect(document.documentElement.dataset.mobileShell).toBe('true');
    expect(document.documentElement.dataset.landscapePhone).toBe('true');
    expect(screen.getByTestId('mobile-appbar')).toBeInTheDocument();
    expect(screen.getByTestId('mobile-pill')).toBeInTheDocument();

    // Desktop chrome must stay hidden on rotated phone
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    expect(screen.queryByTestId('page-tree')).not.toBeInTheDocument();
    expect(screen.queryByTestId('inspector')).not.toBeInTheDocument();
    expect(screen.queryByTestId('status-bar')).not.toBeInTheDocument();

    // MobileKeyboardBar still activates when editing a block in phone landscape
    const firstBlock = document.querySelector<HTMLElement>('.block-content--clickable')!;
    fireEvent.click(firstBlock);
    const blockInput = await waitFor(() => {
      const el = document.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(el).not.toBeNull();
      return el!;
    });
    fireEvent.focusIn(blockInput);
    expect(await screen.findByTestId('mobile-keyboard-bar')).toBeInTheDocument();

    // Pressing Android Back blurs active mobile block editor cleanly
    act(() => {
      expect(window.__BRULION_HANDLE_ANDROID_BACK__!()).toBe(true);
    });
    await waitFor(() => {
      expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
    });
  });

  it('defines rem-based typography scale and --brulion-font-scale / horizontal safe-area tokens', async () => {
    const fs = await import('node:fs');
    const path = await import('node:path');
    const tokensPath = path.resolve(process.cwd(), 'src/styles/tokens.css');
    const tokensCss = fs.readFileSync(tokensPath, 'utf8');

    expect(tokensCss).toContain('--brulion-safe-left: 0px;');
    expect(tokensCss).toContain('--brulion-safe-right: 0px;');
    expect(tokensCss).toContain('--brulion-font-scale: 1;');
    expect(tokensCss).toContain('--brulion-text-body: 0.875rem;');
    expect(tokensCss).toContain('--brulion-text-reading: 1rem;');
    expect(tokensCss).toContain('--brulion-text-title: 1.0625rem;');
  });

  it('provides tappable close buttons in Command Palette, Quick Switcher, Page Actions sheet, and Agents Model Picker sheet', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Command Palette closes via tappable X button (not non-clickable Esc kbd)
    act(() => {
      useAppStore.getState().setPaletteOpen(true);
    });
    const paletteClose = await screen.findByTestId('palette-close-btn');
    fireEvent.click(paletteClose);
    expect(screen.queryByRole('dialog', { name: 'Paleta poleceń' })).not.toBeInTheDocument();

    // Quick Switcher closes via tappable X button
    act(() => {
      useAppStore.getState().setSwitcherOpen(true);
    });
    const switcherClose = await screen.findByTestId('switcher-close-btn');
    fireEvent.click(switcherClose);
    expect(
      screen.queryByRole('dialog', { name: 'Szybkie przejście do strony' }),
    ).not.toBeInTheDocument();

    // Page Actions opens as a bottom sheet with a close button
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    const firstPageBtn = drawer.querySelector<HTMLButtonElement>('.mobile-drawer__tree-row--page')!;
    fireEvent.click(firstPageBtn);
    const pageView = await screen.findByTestId('page-view');
    fireEvent.click(within(pageView).getByTestId('page-mobile-actions-btn'));
    const pageSheetClose = await within(pageView).findByTestId('page-mobile-menu-close');
    fireEvent.click(pageSheetClose);
    expect(within(pageView).queryByTestId('page-mobile-menu')).not.toBeInTheDocument();

    // Agents Model Picker opens as a bottom sheet with close button
    fireEvent.click(
      within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Agenci' }),
    );
    const agentsView = await screen.findByTestId('agents-view');
    fireEvent.click(within(agentsView).getByTestId('agents-model-picker-btn'));
    const modelClose = await within(agentsView).findByTestId('agents-model-picker-close');
    fireEvent.click(modelClose);
    expect(within(agentsView).queryByTestId('agents-model-picker')).not.toBeInTheDocument();

    // TagsView uses semantic responsive tags-layout classes instead of inline desktop grid
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer2 = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer2).getByRole('button', { name: 'Tagi' }));
    const tagsView = await screen.findByTestId('tags-view');
    expect(within(tagsView).getByTestId('tags-layout')).toHaveClass('tags-layout');
    expect(within(tagsView).getByTestId('tags-list')).toHaveClass('tags-layout__list');
    expect(within(tagsView).getByTestId('tags-pages')).toHaveClass('tags-layout__pages');
  });

  it('uses Android storage placeholder, human-readable app-private path, and localized Local badge in VaultSwitcherModal', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    act(() => {
      useAppStore.setState({
        platform: 'android',
        vaultPath: '/data/user/0/io.github.januszbit.brulion/Brulion',
        recentVaults: [
          {
            name: 'Brulion',
            path: '/data/user/0/io.github.januszbit.brulion/Brulion',
            syncLabel: 'Local',
            lastOpened: '2026-12-08',
          },
        ],
        vaultSwitcherOpen: true,
      });
    });

    const modal = await screen.findByTestId('vault-switcher-modal');
    expect(modal).toHaveTextContent('Pamięć wewnętrzna aplikacji');
    expect(modal).toHaveTextContent('Lokalny');
    expect(modal).not.toHaveTextContent('/data/user/0/io.github.januszbit.brulion');

    const pathInput = within(modal).getByLabelText('Ścieżka folderu');
    expect(pathInput).toHaveAttribute('placeholder', '/storage/emulated/0/Brulion/Projekty');
  });

  it('keeps root pill tabs back-free, replaces avatar with Back on deep screens, and adds accessible Inspector close without edge handle', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    const appbar = screen.getByTestId('mobile-appbar');
    const pill = screen.getByTestId('mobile-pill');

    // No right-edge gesture-conflicting handle
    expect(document.querySelector('.mobile-inspector-handle')).toBeNull();

    // Switching between root pill tabs does not pollute historyBack with a Back arrow
    fireEvent.click(within(pill).getByRole('button', { name: 'Zadania' }));
    await screen.findByTestId('tasks-view');
    expect(within(appbar).queryByTestId('mobile-back-btn')).not.toBeInTheDocument();
    expect(within(appbar).getByTestId('mobile-avatar-btn')).toBeInTheDocument();

    fireEvent.click(within(pill).getByRole('button', { name: 'Dziennik' }));
    await screen.findByTestId('journal-view');
    expect(within(appbar).queryByTestId('mobile-back-btn')).not.toBeInTheDocument();

    // Opening Inspector from visible top-bar button renders an accessible dialog with X close
    fireEvent.click(within(appbar).getByTestId('mobile-inspector-btn'));
    const inspector = await screen.findByTestId('mobile-inspector');
    expect(inspector).toHaveAttribute('role', 'dialog');
    expect(inspector).toHaveAttribute('aria-modal', 'true');
    fireEvent.click(within(inspector).getByTestId('mobile-inspector-close'));
    expect(screen.queryByTestId('mobile-inspector')).not.toBeInTheDocument();

    // Opening a deep page replaces avatar with Back (not side-by-side)
    fireEvent.click(within(appbar).getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    expect(drawer).toHaveAttribute('role', 'dialog');
    expect(drawer).toHaveAttribute('aria-modal', 'true');
    const firstPageBtn = drawer.querySelector<HTMLButtonElement>('.mobile-drawer__tree-row--page')!;
    fireEvent.click(firstPageBtn);
    await screen.findByTestId('page-view');
    expect(within(appbar).getByTestId('mobile-back-btn')).toBeInTheDocument();
    expect(within(appbar).queryByTestId('mobile-avatar-btn')).not.toBeInTheDocument();

    // Returning via Back restores the avatar menu trigger
    fireEvent.click(within(appbar).getByTestId('mobile-back-btn'));
    await screen.findByTestId('journal-view');
    expect(within(appbar).getByTestId('mobile-avatar-btn')).toBeInTheDocument();

    // Drawer sync footer button navigates straight to Settings -> Sync
    fireEvent.click(within(appbar).getByTestId('mobile-avatar-btn'));
    const drawer2 = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer2).getByTestId('mobile-drawer-sync-btn'));
    await screen.findByTestId('settings-view');
    expect(useAppStore.getState().activeDestination).toBe('settings');
  });

  it('streamlines mobile Agents header into a compact bar with Threads bottom sheet and localized project labels', async () => {
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Agenci' }),
    );
    const agents = await screen.findByTestId('agents-view');

    // Compact mobile bar replaces multi-row desktop header & automations strip
    expect(within(agents).getByTestId('agents-mobile-bar')).toBeInTheDocument();
    expect(within(agents).queryByTestId('agents-unified-head')).not.toBeInTheDocument();
    expect(within(agents).queryByTestId('agents-automations-strip')).not.toBeInTheDocument();

    // Open mobile Threads bottom sheet, verify dialog semantics, and close via X
    fireEvent.click(within(agents).getByTestId('agents-mobile-threads-btn'));
    const sheet = await within(agents).findByTestId('agents-mobile-threads-sheet');
    expect(sheet).toHaveAttribute('role', 'dialog');
    expect(sheet).toHaveAttribute('aria-modal', 'true');
    fireEvent.click(within(sheet).getByTestId('agents-mobile-threads-close'));
    expect(within(agents).queryByTestId('agents-mobile-threads-sheet')).not.toBeInTheDocument();
  });

  it('supports Tasks quick reminder picker, Journal empty brief hiding, Calendar swipe, Graph/Canvas collapsible tools, and Polish plurals', async () => {
    // Polish grammatical pluralization checks
    expect(translatePlural('pl', 'pageBacklinksCount', 0)).toBe('0 linków zwrotnych');
    expect(translatePlural('pl', 'pageBacklinksCount', 1)).toBe('1 link zwrotny');
    expect(translatePlural('pl', 'pageBacklinksCount', 2)).toBe('2 linki zwrotne');
    expect(translatePlural('pl', 'pageBacklinksCount', 5)).toBe('5 linków zwrotnych');
    expect(
      translate('pl', 'lifecycleStatsPagePill', {
        words: translatePlural('pl', 'countWords', 43),
        chars: translatePlural('pl', 'countChars', 222),
        minutes: 1,
      }),
    ).toBe('43 słowa · 222 znaki · ~1 min');
    expect(
      translate('pl', 'graphNodesCount', {
        nodes: translatePlural('pl', 'countNodes', 1),
        edges: translatePlural('pl', 'graphConnections', 1),
      }),
    ).toBe('1 węzeł · 1 połączenie');

    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    const journal = await screen.findByTestId('journal-view');

    // Empty daily brief (all zeros) must NOT render a dead "Dziś" button
    act(() => {
      useAppStore.setState({
        todaySummary: { date: '2026-12-07', overdueCount: 0, waitingAgentsCount: 0, nextAlarm: null },
        taskCounts: { all: 0, open: 0, overdue: 0, today: 0, reminder: 0, done: 0 },
        upcomingReminder: null,
        waitingAgentsCount: 0,
        runningAgentsCount: 0,
        habits: [],
      });
    });
    expect(within(journal).queryByTestId('today-summary-strip')).not.toBeInTheDocument();

    // Tasks quick reminder chip attaches a reminder time on submit
    fireEvent.click(
      within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Zadania' }),
    );
    const tasksView = await screen.findByTestId('tasks-view');
    fireEvent.click(within(tasksView).getByTestId('tasks-quick-reminder-btn'));
    const presets = await within(tasksView).findByTestId('tasks-reminder-presets');
    fireEvent.click(within(presets).getByRole('button', { name: '09:00' }));

    const taskInput = within(tasksView).getByLabelText('Dodaj zadanie…');
    fireEvent.change(taskInput, { target: { value: 'Zadzwonić do dentysty' } });
    fireEvent.submit(taskInput.closest('form')!);
    await within(tasksView).findByText('Zadzwonić do dentysty');
    expect(within(tasksView).getAllByText('09:00').length).toBeGreaterThan(0);

    // Calendar shows localized human-readable day heading & supports horizontal swipe to next month
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Kalendarz' }));
    const calView = await screen.findByTestId('calendar-view');
    const dayHeading = within(calView).getByTestId('calendar-day-heading');
    expect(dayHeading.textContent).toMatch(/grudnia/i);

    const grid = within(calView).getByTestId('calendar-grid');
    fireEvent.touchStart(grid, { touches: [{ clientX: 300, clientY: 220 }] });
    fireEvent.touchEnd(grid, { changedTouches: [{ clientX: 160, clientY: 222 }] });
    await waitFor(() => {
      expect(within(calView).getByRole('heading', { level: 1 })).toHaveTextContent(/styczeń 2027/i);
    });

    // Graph starts with collapsed mobile filters and expands on tap
    fireEvent.click(within(screen.getByTestId('mobile-appbar')).getByTestId('mobile-back-btn'));
    await screen.findByTestId('tasks-view');
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer2 = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer2).getByRole('button', { name: 'Graf' }));
    const graphView = await screen.findByTestId('graph-view');
    expect(within(graphView).queryByTestId('graph-cockpit-toolbar')).not.toBeInTheDocument();
    fireEvent.click(within(graphView).getByTestId('graph-mobile-filters-toggle'));
    expect(within(graphView).getByTestId('graph-cockpit-toolbar')).toBeInTheDocument();

    // Canvas starts with collapsed mobile tools and expands on tap
    fireEvent.click(within(screen.getByTestId('mobile-appbar')).getByTestId('mobile-back-btn'));
    await screen.findByTestId('tasks-view');
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer3 = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer3).getByRole('button', { name: 'Tablica' }));
    const canvasView = await screen.findByTestId('canvas-view');
    expect(within(canvasView).queryByTestId('canvas-zoom-value')).not.toBeInTheDocument();
    fireEvent.click(within(canvasView).getByTestId('canvas-mobile-tools-toggle'));
    expect(within(canvasView).getByTestId('canvas-zoom-value')).toBeInTheDocument();
  });

  it('stacks action-heavy and long-path Settings rows on mobile while keeping compact rows horizontal', async () => {
    setViewportSize(360, 800);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open Settings via mobile drawer
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Ustawienia' }));
    const settingsView = await screen.findByTestId('settings-view');
    expect(settingsView.className).toContain('settings-layout--mobile');

    // Security section: multi-button PIN row stacks on mobile, while compact E2E row stays horizontal
    fireEvent.click(within(settingsView).getByTestId('settings-nav-security'));
    const securitySection = await within(settingsView).findByTestId('settings-security-section');
    const pinRow = within(securitySection).getByTestId('settings-security-pin-row');
    expect(pinRow.className).toContain('settings-row--stack-mobile');
    expect(within(pinRow).getByTestId('settings-security-configure-btn')).toBeInTheDocument();
    expect(within(pinRow).getByTestId('settings-security-lock-now-btn')).toBeInTheDocument();
    const securityRows = securitySection.querySelectorAll('.sheet-row');
    expect(securityRows[1]?.className).not.toContain('settings-row--stack-mobile');

    // Return to Settings menu via top appbar Back button, then open Vault
    fireEvent.click(screen.getByTestId('mobile-back-btn'));
    fireEvent.click(within(settingsView).getByTestId('settings-nav-vault'));
    const vaultSection = await within(settingsView).findByTestId('settings-vault-section');
    expect(within(vaultSection).getByTestId('settings-vault-current-row').className).toContain(
      'settings-row--stack-mobile',
    );
    expect(within(vaultSection).getByTestId('settings-vault-docs-row').className).toContain(
      'settings-row--stack-mobile',
    );
    const recentVaultRows = vaultSection.querySelectorAll('.settings-vault-item > .sheet-row');
    expect(recentVaultRows.length).toBeGreaterThan(0);
    for (const row of recentVaultRows) {
      expect(row.className).toContain('settings-row--stack-mobile');
    }

    // Backups & Sync: action-heavy rows stack on mobile
    fireEvent.click(screen.getByTestId('mobile-back-btn'));
    fireEvent.click(within(settingsView).getByTestId('settings-nav-backups'));
    const backupsSection = await within(settingsView).findByTestId('settings-backups-section');
    expect(backupsSection.querySelector('.sheet-row')?.className).toContain(
      'settings-row--stack-mobile',
    );

    fireEvent.click(screen.getByTestId('mobile-back-btn'));
    fireEvent.click(within(settingsView).getByTestId('settings-nav-sync'));
    const syncSection = await within(settingsView).findByTestId('settings-sync-section');
    const syncRows = syncSection.querySelectorAll('.sheet-row');
    expect(syncRows[0]?.className).toContain('settings-row--stack-mobile');
    expect(syncRows[syncRows.length - 1]?.className).toContain('settings-row--stack-mobile');
  });

  it('keeps portrait phone & tablet out of landscape mode when IME shrinks WebView, scrolls focused form inputs into view, and localizes Sync status', async () => {
    // Portrait phone whose WebView shrank to 412×385 above a tall keyboard must NOT flip to landscape
    expect(
      classifyViewport(412, 385, { androidNative: true, unoccludedHeight: 892 }),
    ).toEqual({
      width: 412,
      height: 385,
      mode: 'phone',
      usesPill: true,
      isLandscapePhone: false,
    });
    // Even without native insets (mobile browser resizes-content), a <560px phone stays portrait
    expect(classifyViewport(412, 385)).toEqual({
      width: 412,
      height: 385,
      mode: 'phone',
      usesPill: true,
      isLandscapePhone: false,
    });
    // Portrait tablet whose WebView shrank to 768×474 above a keyboard stays tablet (not phone)
    expect(
      classifyViewport(768, 474, { androidNative: true, unoccludedHeight: 1024 }),
    ).toEqual({
      width: 768,
      height: 474,
      mode: 'tablet',
      usesPill: false,
      isLandscapePhone: false,
    });
    // Real landscape phone stays landscape phone even while keyboard is open
    expect(
      classifyViewport(914, 180, { androidNative: true, unoccludedHeight: 411 }),
    ).toEqual({
      width: 914,
      height: 180,
      mode: 'phone',
      usesPill: true,
      isLandscapePhone: true,
    });

    const baseTransport = createMockTransport();
    const localSyncTransport: RpcTransport = {
      kind: baseTransport.kind,
      async call(method, params) {
        if (method === 'sync.status') {
          return {
            state: 'local',
            provider: 'Local',
            lastSyncedAt: '',
            conflictCount: 0,
          } as unknown as Awaited<ReturnType<RpcTransport['call']>>;
        }
        return baseTransport.call(method, params);
      },
      subscribe: baseTransport.subscribe?.bind(baseTransport),
    };

    const client = new BrulionClient(localSyncTransport);
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    // Open Settings -> Sync from mobile drawer footer
    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Ustawienia' }));
    const settingsView = await screen.findByTestId('settings-view');
    fireEvent.click(within(settingsView).getByTestId('settings-nav-sync'));
    const syncSection = await within(settingsView).findByTestId('settings-sync-section');

    // Localized Polish provider ("Lokalnie", not raw "Local") and non-empty timestamp fallback ("—")
    expect(syncSection.textContent).toContain('Lokalnie');
    expect(syncSection.textContent).not.toContain('· Local ·');
    expect(syncSection.textContent).toContain('Ostatnia synchronizacja: —');

    // Return to Settings menu and open search, then simulate Android IME shrinking WebView
    fireEvent.click(screen.getByTestId('mobile-back-btn'));
    fireEvent.click(screen.getByTestId('mobile-settings-search-btn'));
    const searchInput = within(settingsView).getByRole('searchbox');
    const scrollIntoViewMock = vi.fn();
    Object.defineProperty(searchInput, 'scrollIntoView', {
      configurable: true,
      value: scrollIntoViewMock,
    });
    vi.spyOn(searchInput, 'getBoundingClientRect').mockReturnValue({
      x: 16,
      y: 620,
      top: 620,
      bottom: 660,
      left: 16,
      right: 374,
      width: 358,
      height: 40,
      toJSON: () => ({}),
    });

    const rafSpy = vi
      .spyOn(window, 'requestAnimationFrame')
      .mockImplementation((cb: FrameRequestCallback) => {
        cb(0);
        return 1;
      });
    const cancelRafSpy = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});

    try {
      searchInput.focus();
      fireEvent.focusIn(searchInput);

      act(() => {
        setViewportSize(390, 360);
        const detail = {
          safeTop: 40,
          safeBottom: 0,
          imeBottom: 0,
          imeVisible: true,
          imeAnimating: false,
          windowWidth: 390,
          windowHeight: 844,
        };
        window.__BRULION_ANDROID_INSETS__ = detail;
        document.documentElement.dataset.androidNative = 'true';
        document.documentElement.dataset.androidIme = 'open';
        document.documentElement.style.setProperty('--brulion-ime-bottom', '0px');
        window.dispatchEvent(new CustomEvent('brulion:insets', { detail }));
      });

      await waitFor(() => {
        expect(document.documentElement.classList.contains('mobile-keyboard-open')).toBe(true);
        expect(document.documentElement.dataset.landscapePhone).toBe('false');
        expect(scrollIntoViewMock).toHaveBeenCalledWith({
          block: 'center',
          behavior: 'smooth',
        });
      });
      // Non-note Settings input must NOT show the note-editing toolbar
      expect(screen.queryByTestId('mobile-keyboard-bar')).not.toBeInTheDocument();
    } finally {
      rafSpy.mockRestore();
      cancelRafSpy.mockRestore();
    }
  });
});
