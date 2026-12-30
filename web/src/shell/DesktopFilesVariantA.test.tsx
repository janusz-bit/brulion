import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type TreeFolder } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { clampSidebarWidth, DEFAULT_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH, MIN_SIDEBAR_WIDTH } from '@/styles/theme';
import { AppShell } from './AppShell';
import { buildFolderTree, filterFolderTree, foldForTreeFilter } from './folderTree';
import { PageTree } from './PageTree';

const PRISTINE = useAppStore.getState();

function setDesktopViewport(width = 1440, height = 900) {
  Object.defineProperty(window, 'innerWidth', {
    configurable: true,
    writable: true,
    value: width,
  });
  Object.defineProperty(window, 'innerHeight', {
    configurable: true,
    writable: true,
    value: height,
  });
  window.dispatchEvent(new Event('resize'));
}

function makeFoldersFixture(): TreeFolder[] {
  return [
    {
      id: 'Projekty',
      name: 'Projekty',
      pageCount: 0,
      pages: [],
    },
    {
      id: 'Projekty/Zółć',
      name: 'Projekty/Żółć',
      pageCount: 1,
      pages: [
        {
          id: 'Projekty/Żółć/Gęślą.md',
          title: 'Gęślą jaźń',
          folderId: 'Projekty/Zółć',
          folderName: 'Projekty/Żółć',
          updatedAt: '2026-12-30T10:00:00Z',
          openTasks: 0,
          overdueTasks: 0,
        },
      ],
    },
    {
      id: 'Miasta',
      name: 'Miasta',
      pageCount: 1,
      pages: [
        {
          id: 'Miasta/Łódź.md',
          title: 'Łódź',
          folderId: 'Miasta',
          folderName: 'Miasta',
          updatedAt: '2026-12-29T10:00:00Z',
          openTasks: 1,
          overdueTasks: 0,
        },
      ],
    },
  ];
}

describe('folderTree diacritic-insensitive filtering', () => {
  it('folds Polish diacritics including ł/Ł', () => {
    expect(foldForTreeFilter('Żółć gęślą jaźń Łódź')).toBe('zolc gesla jazn lodz');
  });

  it('filters matching nested pages bidirectionally and returns ancestor IDs to expand', () => {
    const nodes = buildFolderTree(makeFoldersFixture(), {
      localizeFolder: (f) => f.name,
    });

    const ascii = filterFolderTree(nodes, 'gesla');
    expect(ascii.matchCount).toBe(1);
    expect(ascii.nodes).toHaveLength(1);
    expect(ascii.nodes[0]!.leafName).toBe('Projekty');
    expect(ascii.expandedIds.has('Projekty')).toBe(true);
    expect(ascii.expandedIds.has('Projekty/Zółć')).toBe(true);

    const diacritic = filterFolderTree(nodes, 'Łódź');
    expect(diacritic.matchCount).toBe(1);
    expect(diacritic.nodes.map((n) => n.leafName)).toEqual(['Miasta']);

    const lodzAscii = filterFolderTree(nodes, 'lodz');
    expect(lodzAscii.matchCount).toBe(1);
    expect(lodzAscii.nodes[0]!.pages[0]!.title).toBe('Łódź');

    const empty = filterFolderTree(nodes, 'nieistniejacastrona');
    expect(empty.matchCount).toBe(0);
    expect(empty.nodes).toEqual([]);
  });
});

describe('Desktop Files Variant A (Rail + PageTree)', () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.style.removeProperty('--brulion-tree-width');
    setDesktopViewport();
    useAppStore.setState(PRISTINE, true);
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    useAppStore.setState(PRISTINE, true);
    document.documentElement.style.removeProperty('--brulion-tree-width');
    vi.restoreAllMocks();
  });

  it('pins Files button in desktop Rail, toggles PageTree even with showTabBar: false, and supports Ctrl+B', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    act(() => {
      const uiLayout = useAppStore.getState().uiLayout;
      if (uiLayout) {
        useAppStore.setState({ uiLayout: { ...uiLayout, tabBar: false }, sidebarOpen: true });
      }
    });

    render(<AppShell />);
    await screen.findByTestId('app-shell');

    // Tab bar is hidden, yet Rail Files button still controls PageTree.
    expect(screen.queryByTestId('tab-strip')).not.toBeInTheDocument();
    const filesBtn = screen.getByTestId('rail-files-btn');
    expect(filesBtn).toHaveAttribute('data-active', 'true');
    expect(filesBtn).toHaveAttribute('aria-pressed', 'true');
    expect(filesBtn).toHaveClass('shell-rail__files--active');
    expect(screen.getByTestId('page-tree')).toBeInTheDocument();

    fireEvent.click(filesBtn);
    expect(screen.queryByTestId('page-tree')).not.toBeInTheDocument();
    expect(filesBtn).toHaveAttribute('data-active', 'false');
    expect(filesBtn).toHaveAttribute('aria-pressed', 'false');
    expect(filesBtn).not.toHaveClass('shell-rail__files--active');

    // Ctrl+B opens PageTree again outside editable fields.
    fireEvent.keyDown(window, { key: 'b', ctrlKey: true });
    expect(await screen.findByTestId('page-tree')).toBeInTheDocument();
    expect(filesBtn).toHaveAttribute('data-active', 'true');

    // Ctrl+B inside an editable input on a non-agent view must not toggle the sidebar.
    const filterInput = screen.getByTestId('pagetree-filter-input');
    expect(filterInput).toHaveAttribute('type', 'text');
    expect(screen.queryByRole('searchbox')).not.toBeInTheDocument();
    fireEvent.keyDown(filterInput, { key: 'b', ctrlKey: true });
    expect(screen.getByTestId('page-tree')).toBeInTheDocument();

    // Navigating to settings disables Files button cleanly.
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'settings' });
    });
    expect(screen.getByTestId('rail-files-btn')).toBeDisabled();
  });

  it('honors uiLayout.sidebarSections visibility and falls back safely when active tab hides', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    render(<PageTree />);

    expect(screen.getByTestId('pagetree-tab-files')).toBeInTheDocument();
    expect(screen.getByTestId('pagetree-tab-bookmarks')).toBeInTheDocument();
    expect(screen.getByTestId('pagetree-tab-recent')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('pagetree-tab-recent'));
    expect(screen.getByTestId('pagetree-recent')).toBeInTheDocument();

    act(() => {
      const uiLayout = useAppStore.getState().uiLayout!;
      useAppStore.setState({
        uiLayout: {
          ...uiLayout,
          sidebarSections: [
            { id: 'pages', visible: true, separatorAfter: false },
            { id: 'favorites', visible: true, separatorAfter: false },
            { id: 'recent', visible: false, separatorAfter: false },
          ],
        },
      });
    });

    expect(screen.queryByTestId('pagetree-tab-recent')).not.toBeInTheDocument();
    // Safe fallback returns to Files tab.
    expect(screen.getByTestId('pagetree-files')).toBeInTheDocument();
  });

  it('filters inline with Polish diacritics, auto-expands ancestors, clears with button and Escape', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    const folders = makeFoldersFixture();
    act(() => {
      useAppStore.setState({
        tree: {
          folders,
          favorites: [],
          recent: [],
          openTasks: 1,
          overdueTasks: 0,
          totalPages: 2,
        },
      });
    });

    render(<PageTree />);
    // Collapse everything first.
    fireEvent.click(screen.getByTestId('pagetree-collapse-all-btn'));
    expect(screen.queryByText('Gęślą jaźń')).not.toBeInTheDocument();

    const input = screen.getByTestId('pagetree-filter-input');
    fireEvent.change(input, { target: { value: 'gesla' } });
    // Ancestors auto-expand and match appears.
    expect(screen.getByText('Gęślą jaźń')).toBeInTheDocument();
    expect(screen.queryByText('Łódź')).not.toBeInTheDocument();

    // Clear button clears the query.
    fireEvent.click(screen.getByTestId('pagetree-filter-clear-btn'));
    expect((input as HTMLInputElement).value).toBe('');

    // Non-matching query shows empty state; Escape clears it.
    fireEvent.change(input, { target: { value: 'zzzz-nie-ma' } });
    expect(screen.getByTestId('pagetree-filter-empty')).toBeInTheDocument();
    fireEvent.keyDown(input, { key: 'Escape' });
    expect((input as HTMLInputElement).value).toBe('');
    expect(screen.queryByTestId('pagetree-filter-empty')).not.toBeInTheDocument();
  });

  it('reveals active file across tabs, expands ancestors, clears filter, and calls scrollIntoView', async () => {
    const scrollSpy = vi.fn();
    Element.prototype.scrollIntoView = scrollSpy;

    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    const folders = makeFoldersFixture();
    act(() => {
      useAppStore.setState({
        activeDestination: 'page',
        activePageId: 'Projekty/Żółć/Gęślą.md',
        tree: {
          folders,
          favorites: [],
          recent: [],
          openTasks: 1,
          overdueTasks: 0,
          totalPages: 2,
        },
      });
    });

    render(<PageTree />);
    // Collapse all, apply non-matching filter, switch to Bookmarks tab.
    fireEvent.click(screen.getByTestId('pagetree-collapse-all-btn'));
    fireEvent.change(screen.getByTestId('pagetree-filter-input'), { target: { value: 'lodz' } });
    fireEvent.click(screen.getByTestId('pagetree-tab-bookmarks'));
    expect(screen.getByTestId('pagetree-bookmarks')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('pagetree-reveal-active-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('pagetree-files')).toBeInTheDocument();
      expect(screen.getByText('Gęślą jaźń')).toBeInTheDocument();
    });
    expect(scrollSpy).toHaveBeenCalled();
  });

  it('resizes sidebar via keyboard and pointer, clamps 200..=420, and persists via settings.set', async () => {
    const client = new BrulionClient(createMockTransport());
    const callSpy = vi.spyOn(client, 'call');
    await useAppStore.getState().bootstrap(client);
    render(<PageTree />);

    const sep = screen.getByTestId('page-tree-resizer');
    expect(sep).toHaveAttribute('role', 'separator');
    expect(sep).toHaveAttribute('aria-orientation', 'vertical');
    expect(sep).toHaveAttribute('aria-valuemin', String(MIN_SIDEBAR_WIDTH));
    expect(sep).toHaveAttribute('aria-valuemax', String(MAX_SIDEBAR_WIDTH));
    expect(sep).toHaveAttribute('aria-valuenow', String(DEFAULT_SIDEBAR_WIDTH));

    fireEvent.keyDown(sep, { key: 'ArrowRight' });
    expect(sep).toHaveAttribute('aria-valuenow', '256');
    expect(document.documentElement.style.getPropertyValue('--brulion-tree-width')).toBe('256px');

    fireEvent.keyDown(sep, { key: 'End' });
    expect(sep).toHaveAttribute('aria-valuenow', '420');
    fireEvent.keyDown(sep, { key: 'ArrowRight' });
    expect(sep).toHaveAttribute('aria-valuenow', '420');

    fireEvent.keyDown(sep, { key: 'Home' });
    expect(sep).toHaveAttribute('aria-valuenow', '200');
    fireEvent.keyDown(sep, { key: 'ArrowLeft' });
    expect(sep).toHaveAttribute('aria-valuenow', '200');

    // Pointer drag clamps at 420 (jsdom lacks PointerEvent, so carry clientX on MouseEvent).
    fireEvent(
      sep,
      new MouseEvent('pointerdown', { bubbles: true, cancelable: true, clientX: 200 }),
    );
    fireEvent(
      window,
      new MouseEvent('pointermove', { bubbles: true, cancelable: true, clientX: 800 }),
    );
    fireEvent(window, new MouseEvent('pointerup', { bubbles: true, cancelable: true, clientX: 800 }));
    expect(document.documentElement.style.getPropertyValue('--brulion-tree-width')).toBe('420px');
    expect(callSpy).toHaveBeenCalledWith('settings.set', {
      patch: { sidebarWidth: clampSidebarWidth(420) },
    });
  });

  it('preserves #1333 context menu items on desktop Tauri', async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    const folders = makeFoldersFixture();
    act(() => {
      useAppStore.setState({
        platform: 'linux',
        tree: {
          folders,
          favorites: [],
          recent: [],
          openTasks: 1,
          overdueTasks: 0,
          totalPages: 2,
        },
      });
    });

    render(<PageTree />);
    const row = screen.getByText('Łódź').closest('button')!;
    fireEvent.contextMenu(row);

    const menu = await screen.findByTestId('pagetree-context-menu');
    expect(within(menu).getByTestId('pagetree-ctx-copy-path')).toBeInTheDocument();
  });
});
