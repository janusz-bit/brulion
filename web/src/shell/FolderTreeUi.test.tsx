import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type TreeListResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewport(width: number, height: number) {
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

function buildDeepNestedTree(): TreeListResult {
  const existing = useAppStore.getState().tree;
  const baseFolders = existing?.folders ?? [];
  return {
    ...(existing ?? {
      folders: [],
      favorites: [],
      recent: [],
      totalPages: 0,
      openTasks: 0,
      overdueTasks: 0,
    }),
    folders: [
      ...baseFolders,
      {
        id: 'Import',
        name: 'Import',
        pageCount: 0,
        pages: [],
      },
      {
        id: 'Import/Trilium',
        name: 'Import/Trilium',
        pageCount: 1,
        pages: [
          {
            id: 'Import/Trilium/Spis treści.md',
            title: 'Spis treści',
            folderId: 'Import/Trilium',
            folderName: 'Import/Trilium',
            openTasks: 0,
            overdueTasks: 0,
            updatedAt: '2026-12-20',
          },
        ],
      },
      {
        id: 'Import/Trilium/Notatki dzienne',
        name: 'Import/Trilium/Notatki dzienne',
        pageCount: 0,
        pages: [],
      },
      {
        id: 'Import/Trilium/Notatki dzienne/2024',
        name: 'Import/Trilium/Notatki dzienne/2024',
        pageCount: 1,
        pages: [
          {
            id: 'Import/Trilium/Notatki dzienne/2024/Drink Mileny.md',
            title: 'Drink Mileny',
            folderId: 'Import/Trilium/Notatki dzienne/2024',
            folderName: 'Import/Trilium/Notatki dzienne/2024',
            openTasks: 0,
            overdueTasks: 0,
            updatedAt: '2026-12-19',
          },
        ],
      },
      {
        id: 'Import/Trilium/OSM Piątnica',
        name: 'Import/Trilium/OSM Piątnica',
        pageCount: 2,
        pages: [
          {
            id: 'Import/Trilium/OSM Piątnica/Numery telefonów.md',
            title: 'Numery telefonów',
            folderId: 'Import/Trilium/OSM Piątnica',
            folderName: 'Import/Trilium/OSM Piątnica',
            openTasks: 0,
            overdueTasks: 0,
            updatedAt: '2026-12-18',
          },
          {
            id: 'Import/Trilium/OSM Piątnica/Oferty pracy.md',
            title: 'Oferty pracy',
            folderId: 'Import/Trilium/OSM Piątnica',
            folderName: 'Import/Trilium/OSM Piątnica',
            openTasks: 0,
            overdueTasks: 0,
            updatedAt: '2026-12-17',
          },
        ],
      },
    ],
  };
}

describe('Nested folder tree (Variant A) and single-tap mobile toggle', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  it('nests folders inside folders in the mobile drawer and toggles expand/collapse on a single tap', async () => {
    setViewport(390, 844);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    act(() => {
      useAppStore.setState({ tree: buildDeepNestedTree() });
    });

    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    const treeEl = within(drawer).getByTestId('mobile-drawer-tree');

    // 1. An initially expanded folder ("Projekty") MUST collapse on the VERY FIRST tap (never 2 taps).
    const projectsFolder = treeEl.querySelector<HTMLElement>(
      '[data-folder-id="folder-projects"] > button.mobile-drawer__tree-row--folder',
    )!;
    expect(projectsFolder).not.toBeNull();
    expect(projectsFolder).toHaveAttribute('aria-expanded', 'true');
    expect(within(treeEl).getByRole('button', { name: 'Nocny 2 — założenia' })).toBeInTheDocument();

    fireEvent.click(projectsFolder);
    expect(projectsFolder).toHaveAttribute('aria-expanded', 'false');
    expect(
      within(treeEl).queryByRole('button', { name: 'Nocny 2 — założenia' }),
    ).not.toBeInTheDocument();

    // And re-expand on the next single tap.
    fireEvent.click(projectsFolder);
    expect(projectsFolder).toHaveAttribute('aria-expanded', 'true');
    expect(within(treeEl).getByRole('button', { name: 'Nocny 2 — założenia' })).toBeInTheDocument();

    // 2. Nested folders appear inside their parent — NEVER flat "Import/Trilium/..." siblings.
    expect(within(treeEl).queryByText('Import/Trilium')).not.toBeInTheDocument();
    expect(within(treeEl).queryByText('Import/Trilium/Notatki dzienne')).not.toBeInTheDocument();

    const importWrapper = treeEl.querySelector<HTMLElement>('[data-folder-id="Import"]')!;
    expect(importWrapper).not.toBeNull();
    expect(importWrapper).toHaveAttribute('data-depth', '0');

    const importBtn = importWrapper.querySelector<HTMLButtonElement>(
      ':scope > button.mobile-drawer__tree-row--folder',
    )!;
    expect(importBtn).toHaveAttribute('aria-expanded', 'false');
    // Recursive total count: 1 (Spis treści) + 1 (Drink Mileny) + 2 (OSM Piątnica) = 4, NOT 0.
    expect(importBtn.querySelector('.mobile-drawer__folder-count')).toHaveTextContent('4');

    // 3. Single tap on Import expands and nests Trilium inside Import's group.
    fireEvent.click(importBtn);
    expect(importBtn).toHaveAttribute('aria-expanded', 'true');
    const importGroup = importWrapper.querySelector<HTMLElement>(':scope > .mobile-drawer__folder-children')!;
    expect(importGroup).not.toBeNull();

    const triliumWrapper = importGroup.querySelector<HTMLElement>(
      '[data-folder-id="Import/Trilium"]',
    )!;
    expect(triliumWrapper).not.toBeNull();
    expect(triliumWrapper).toHaveAttribute('data-depth', '1');
    const triliumBtn = triliumWrapper.querySelector<HTMLButtonElement>(
      ':scope > button.mobile-drawer__tree-row--folder',
    )!;
    expect(triliumBtn).toHaveTextContent('Trilium');
    expect(triliumBtn).not.toHaveTextContent('Import/Trilium');
    expect(triliumBtn.querySelector('.mobile-drawer__folder-count')).toHaveTextContent('4');

    // Expand Trilium -> reveals Notatki dzienne, OSM Piątnica (subfolders first), and Spis treści.
    fireEvent.click(triliumBtn);
    expect(triliumBtn).toHaveAttribute('aria-expanded', 'true');
    const triliumGroup = triliumWrapper.querySelector<HTMLElement>(
      ':scope > .mobile-drawer__folder-children',
    )!;
    expect(
      triliumGroup.querySelector('[data-folder-id="Import/Trilium/Notatki dzienne"]'),
    ).toHaveAttribute('data-depth', '2');
    expect(
      triliumGroup.querySelector('[data-folder-id="Import/Trilium/OSM Piątnica"]'),
    ).toHaveAttribute('data-depth', '2');
    expect(within(triliumGroup).getByRole('button', { name: 'Spis treści' })).toBeInTheDocument();

    // 4. Single tap on Import collapses the entire nested hierarchy at once.
    fireEvent.click(importBtn);
    expect(importBtn).toHaveAttribute('aria-expanded', 'false');
    expect(treeEl.querySelector('[data-folder-id="Import/Trilium"]')).toBeNull();
  });

  it('auto-expands ancestors of the active nested page on mobile and still collapses on a single tap', async () => {
    setViewport(390, 844);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    act(() => {
      useAppStore.setState({
        tree: buildDeepNestedTree(),
        activeDestination: 'page',
        activePageId: 'Import/Trilium/Notatki dzienne/2024/Drink Mileny.md',
      });
    });

    fireEvent.click(screen.getByTestId('mobile-avatar-btn'));
    const drawer = await screen.findByTestId('mobile-drawer');
    const treeEl = within(drawer).getByTestId('mobile-drawer-tree');

    // Entire ancestor chain is auto-expanded so the active nested page is visible.
    expect(within(treeEl).getByRole('button', { name: 'Drink Mileny' })).toBeInTheDocument();

    // Tapping Import ONCE collapses it immediately even while Drink Mileny remains active.
    const importBtn = treeEl.querySelector<HTMLButtonElement>(
      '[data-folder-id="Import"] > button.mobile-drawer__tree-row--folder',
    )!;
    expect(importBtn).toHaveAttribute('aria-expanded', 'true');
    fireEvent.click(importBtn);
    expect(importBtn).toHaveAttribute('aria-expanded', 'false');
    expect(within(treeEl).queryByRole('button', { name: 'Drink Mileny' })).not.toBeInTheDocument();
  });

  it('renders nested Variant A tree with recursive totals and working collapse-all on desktop PageTree', async () => {
    setViewport(1280, 800);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    act(() => {
      const nested = buildDeepNestedTree();
      // Also verify real Rust backend journal folder ID ("journals") collapses by default.
      nested.folders = nested.folders.map((f) =>
        f.systemKind === 'journals' ? { ...f, id: 'journals' } : f,
      );
      useAppStore.setState({ tree: nested });
    });

    const treeEl = screen.getByTestId('page-tree');

    // Journals folder with real Rust id="journals" starts collapsed.
    const journalsBtn = treeEl.querySelector<HTMLButtonElement>(
      '[data-folder-id="journals"] > button.shell-tree__folder-head',
    )!;
    expect(journalsBtn).toHaveAttribute('aria-expanded', 'false');

    // Import starts expanded on desktop (top-level user folder) with recursive total count 4.
    const importWrapper = treeEl.querySelector<HTMLElement>('[data-folder-id="Import"]')!;
    const importBtn = importWrapper.querySelector<HTMLButtonElement>(
      ':scope > button.shell-tree__folder-head',
    )!;
    expect(importBtn).toHaveAttribute('aria-expanded', 'true');
    expect(importBtn.querySelector('.shell-tree__folder-count')).toHaveTextContent('4');

    // Trilium is nested inside Import's `.shell-tree__folder-children` group.
    const importChildren = importWrapper.querySelector<HTMLElement>(
      ':scope > .shell-tree__folder-children',
    )!;
    expect(importChildren).not.toBeNull();
    const triliumWrapper = importChildren.querySelector<HTMLElement>(
      '[data-folder-id="Import/Trilium"]',
    )!;
    expect(triliumWrapper).toHaveAttribute('data-depth', '1');
    const triliumBtn = triliumWrapper.querySelector<HTMLButtonElement>(
      ':scope > button.shell-tree__folder-head',
    )!;
    // Nested depth >= 1 starts collapsed by default until clicked.
    expect(triliumBtn).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(triliumBtn);
    expect(triliumBtn).toHaveAttribute('aria-expanded', 'true');

    // Inside Trilium, subfolders come BEFORE direct pages ("Spis treści").
    const triliumGroup = triliumWrapper.querySelector<HTMLElement>(
      ':scope > .shell-tree__folder-children',
    )!;
    const directChildren = Array.from(triliumGroup.children);
    expect(directChildren[0]).toHaveAttribute('data-folder-id', 'Import/Trilium/Notatki dzienne');
    expect(directChildren[1]).toHaveAttribute('data-folder-id', 'Import/Trilium/OSM Piątnica');
    expect(directChildren[2]?.textContent).toContain('Spis treści');

    // Collapse all button collapses every folder, then expands every folder on second click.
    const collapseAllBtn = within(treeEl).getByTestId('pagetree-collapse-all-btn');
    fireEvent.click(collapseAllBtn);
    await waitFor(() => {
      expect(importBtn).toHaveAttribute('aria-expanded', 'false');
      expect(treeEl.querySelector('[data-folder-id="Import/Trilium"]')).toBeNull();
    });

    fireEvent.click(collapseAllBtn);
    await waitFor(() => {
      expect(importBtn).toHaveAttribute('aria-expanded', 'true');
      expect(
        treeEl.querySelector<HTMLButtonElement>(
          '[data-folder-id="Import/Trilium/Notatki dzienne/2024"] > button.shell-tree__folder-head',
        ),
      ).toHaveAttribute('aria-expanded', 'true');
    });
  });

  it('guards mobile drawer tree row :hover inside @media (hover: hover) to prevent sticky touch highlights', () => {
    const css = readFileSync(resolve(process.cwd(), 'src/styles/android-mobile.css'), 'utf8');
    expect(css).toMatch(
      /@media\s*\(hover:\s*hover\)\s*\{[^}]*\.mobile-drawer__tree-row:hover\s*\{/,
    );
    expect(css).toMatch(/\.mobile-drawer__tree-row:active\s*\{/);
    expect(css).toMatch(/touch-action:\s*manipulation;/);
  });
});
