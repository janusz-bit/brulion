import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type RpcTransport, type SearchResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { SearchView, splitSnippetBreadcrumb } from '@/views/SearchView';
import { InlineMarkdown } from './InlineMarkdown';
import { Inspector } from './Inspector';
import { PageTree } from './PageTree';

describe('Wave 3: Logseq Stacked Sidebar, Shift/Alt Click & Search Breadcrumbs', () => {
  beforeEach(async () => {
    window.localStorage.clear();
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  describe('appStore stacked sidebar & swapSplitPane', () => {
    it('pushes pages to the right-sidebar stack, opens Inspector to stack tab, deduplicates, toggles, removes, caps at 8, and clears', async () => {
      useAppStore.setState({ inspectorOpen: false, inspectorTab: 'day' });

      // Push by exact id
      await useAppStore.getState().pushToSidebarStack('page-nocny2');
      let state = useAppStore.getState();
      expect(state.inspectorOpen).toBe(true);
      expect(state.inspectorTab).toBe('stack');
      expect(state.stackedPages).toHaveLength(1);
      expect(state.stackedPages[0]?.id).toBe('page-nocny2');
      expect(state.stackedPages[0]?.collapsed).toBe(false);

      // Push by case-insensitive title
      await useAppStore.getState().pushToSidebarStack('architektura tauri');
      state = useAppStore.getState();
      expect(state.stackedPages.map((p) => p.id)).toEqual(['page-tauri', 'page-nocny2']);

      // Collapse page-nocny2, then re-push it: moves to top and expands
      useAppStore.getState().toggleStackCard('page-nocny2');
      expect(
        useAppStore.getState().stackedPages.find((p) => p.id === 'page-nocny2')?.collapsed,
      ).toBe(true);

      await useAppStore.getState().pushToSidebarStack('Nocny 2 — założenia');
      state = useAppStore.getState();
      expect(state.stackedPages.map((p) => p.id)).toEqual(['page-nocny2', 'page-tauri']);
      expect(state.stackedPages[0]?.collapsed).toBe(false);

      // Remove one card
      useAppStore.getState().removeFromSidebarStack('page-tauri');
      expect(useAppStore.getState().stackedPages.map((p) => p.id)).toEqual(['page-nocny2']);

      // Clear stack
      useAppStore.getState().clearSidebarStack();
      expect(useAppStore.getState().stackedPages).toEqual([]);

      // Cap at 8 cards (dropping oldest)
      const baseTransport = createMockTransport();
      const syntheticTransport: RpcTransport = {
        kind: baseTransport.kind,
        async call(method, params) {
          if (method === 'page.read') {
            const { pageId } = params as { pageId: string };
            if (pageId.startsWith('cap-')) {
              return {
                id: pageId,
                title: `Card ${pageId}`,
                folderId: 'root',
                folderName: 'Notatki',
                path: `${pageId}.md`,
                content: `Content of ${pageId}`,
                tags: [],
                properties: [],
                blocks: [],
                favorite: false,
                updatedAt: '2026-12-13',
              } as Awaited<ReturnType<RpcTransport['call']>>;
            }
          }
          return baseTransport.call(method, params);
        },
        subscribe: baseTransport.subscribe.bind(baseTransport),
      };
      await useAppStore.getState().bootstrap(new BrulionClient(syntheticTransport));

      for (let i = 1; i <= 10; i += 1) {
        await useAppStore.getState().pushToSidebarStack(`cap-${i}`);
      }
      const cappedIds = useAppStore.getState().stackedPages.map((p) => p.id);
      expect(cappedIds).toHaveLength(8);
      expect(cappedIds).toEqual([
        'cap-10',
        'cap-9',
        'cap-8',
        'cap-7',
        'cap-6',
        'cap-5',
        'cap-4',
        'cap-3',
      ]);
    });

    it('swaps main active page and split pane cleanly with swapSplitPane', async () => {
      await useAppStore.getState().openPage('page-nocny2');
      await useAppStore.getState().openInSplitPane('page-tauri');

      expect(useAppStore.getState().activePage?.id).toBe('page-nocny2');
      expect(useAppStore.getState().splitPageId).toBe('page-tauri');

      await useAppStore.getState().swapSplitPane();

      expect(useAppStore.getState().activePage?.id).toBe('page-tauri');
      expect(useAppStore.getState().activePageId).toBe('page-tauri');
      expect(useAppStore.getState().splitPageId).toBe('page-nocny2');
      expect(useAppStore.getState().splitPage?.id).toBe('page-nocny2');

      // No-op if splitPageId is cleared
      useAppStore.getState().closeSplitPane();
      await useAppStore.getState().swapSplitPane();
      expect(useAppStore.getState().activePage?.id).toBe('page-tauri');
      expect(useAppStore.getState().splitPageId).toBeNull();
    });
  });

  describe('Inspector stacked sidebar tab', () => {
    it('renders empty state, stacked cards with stripped frontmatter & clickable wiki-links, collapse/expand, open-as-main, remove, and clear', async () => {
      useAppStore.setState({ inspectorTab: 'stack', stackedPages: [] });
      render(<Inspector />);

      const panel = screen.getByTestId('inspector-stack-panel');
      expect(within(panel).queryByTestId('inspector-stack-clear')).not.toBeInTheDocument();

      // Seed two stacked cards (one with YAML frontmatter + nested bullets + [[wiki-link]])
      act(() => {
        useAppStore.setState({
          stackedPages: [
            {
              id: 'page-nocny2',
              title: 'Nocny 2 — założenia',
              content: [
                '---',
                'status: aktywny',
                'author: Janusz',
                '---',
                '',
                '# Założenia',
                '- Zobacz [[Architektura Tauri]] po szczegóły',
                '  - Podpunkt zagnieżdżony',
              ].join('\n'),
              tags: ['design', 'nocny2'],
              collapsed: false,
            },
            {
              id: 'page-release',
              title: 'Plan wydania 0.35',
              content: '- Sprawdzić listę zadań',
              tags: ['release'],
              collapsed: false,
            },
          ],
        });
      });

      // Tab bar reflects stacked count badge
      const tabs = screen.getByTestId('inspector-tabs');
      expect(tabs.textContent).toContain('(2)');

      const card = screen.getByTestId('inspector-stack-card-page-nocny2');
      expect(card).toHaveTextContent('Nocny 2 — założenia');
      expect(card).toHaveTextContent('#design');
      expect(card).toHaveTextContent('#nocny2');
      expect(card).toHaveTextContent('Założenia');
      expect(card).toHaveTextContent('Podpunkt zagnieżdżony');
      // YAML frontmatter must be skipped
      expect(card.textContent).not.toContain('status: aktywny');

      // Shift+Click on [[Architektura Tauri]] inside stacked card pushes it onto the stack
      const nestedLink = within(card).getByRole('button', { name: 'Architektura Tauri' });
      fireEvent.click(nestedLink, { shiftKey: true });
      await waitFor(() => {
        expect(useAppStore.getState().stackedPages[0]?.id).toBe('page-tauri');
      });

      // Collapse & expand card
      const toggleBtn = screen.getByTestId('inspector-stack-toggle-page-nocny2');
      expect(toggleBtn).toHaveAttribute('aria-expanded', 'true');
      fireEvent.click(toggleBtn);
      expect(toggleBtn).toHaveAttribute('aria-expanded', 'false');
      expect(within(card).queryByText('Podpunkt zagnieżdżony')).not.toBeInTheDocument();
      fireEvent.click(toggleBtn);
      expect(toggleBtn).toHaveAttribute('aria-expanded', 'true');
      expect(within(card).getByText('Podpunkt zagnieżdżony')).toBeInTheDocument();

      // Open-as-main button (↗) opens page in main pane while keeping the stack tab active
      fireEvent.click(screen.getByTestId('inspector-stack-open-page-release'));
      await waitFor(() => {
        expect(useAppStore.getState().activePage?.id).toBe('page-release');
      });
      expect(useAppStore.getState().inspectorTab).toBe('stack');

      // Remove single card (×)
      fireEvent.click(screen.getByTestId('inspector-stack-remove-page-release'));
      expect(screen.queryByTestId('inspector-stack-card-page-release')).not.toBeInTheDocument();
      expect(screen.getByTestId('inspector-stack-card-page-nocny2')).toBeInTheDocument();

      // Clear entire stack
      fireEvent.click(screen.getByTestId('inspector-stack-clear'));
      expect(useAppStore.getState().stackedPages).toEqual([]);
      expect(screen.queryByTestId('inspector-stack-clear')).not.toBeInTheDocument();
    });
  });

  describe('InlineMarkdown & PageTree Shift+Click and Alt+Click', () => {
    it('handles Shift+Click to stack and Alt+Click to split on InlineMarkdown wiki-links without replacing main page', async () => {
      await useAppStore.getState().openPage('page-nocny2');
      const onOpenLink = vi.fn();
      const onParentClick = vi.fn();

      render(
        <div role="presentation" onClick={onParentClick}>
          <InlineMarkdown
            text="Zobacz [[Architektura Tauri]] oraz [[Plan wydania 0.35|Plan 0.35]]."
            onOpenLink={onOpenLink}
          />
        </div>,
      );

      // Shift+Click -> pushes to sidebar stack without invoking onOpenLink or changing main page
      fireEvent.click(screen.getByRole('button', { name: 'Architektura Tauri' }), {
        shiftKey: true,
      });
      await waitFor(() => {
        expect(useAppStore.getState().stackedPages[0]?.id).toBe('page-tauri');
      });
      expect(useAppStore.getState().inspectorOpen).toBe(true);
      expect(useAppStore.getState().inspectorTab).toBe('stack');
      expect(useAppStore.getState().activePage?.id).toBe('page-nocny2');
      expect(onOpenLink).not.toHaveBeenCalled();
      expect(onParentClick).not.toHaveBeenCalled();

      // Alt+Click -> opens resolved page in split pane without invoking onOpenLink
      fireEvent.click(screen.getByRole('button', { name: 'Plan 0.35' }), {
        altKey: true,
      });
      await waitFor(() => {
        expect(useAppStore.getState().splitPageId).toBe('page-release');
      });
      expect(useAppStore.getState().activePage?.id).toBe('page-nocny2');
      expect(onOpenLink).not.toHaveBeenCalled();
      expect(onParentClick).not.toHaveBeenCalled();

      // Normal click preserves existing behavior
      fireEvent.click(screen.getByRole('button', { name: 'Architektura Tauri' }));
      expect(onOpenLink).toHaveBeenCalledWith('Architektura Tauri');
      expect(onParentClick).not.toHaveBeenCalled();
    });

    it('handles Shift+Click to stack and Alt+Click to split on PageTree rows without replacing main page', async () => {
      await useAppStore.getState().openPage('page-nocny2');
      render(<PageTree />);

      const treeEl = screen.getByTestId('page-tree');
      const tauriRows = within(treeEl)
        .getAllByRole('button')
        .filter((el) => el.classList.contains('shell-tree__row') && el.textContent?.includes('Architektura Tauri'));
      expect(tauriRows.length).toBeGreaterThan(0);
      const tauriRow = tauriRows[tauriRows.length - 1]!;

      // Shift+Click -> stacks page in Inspector without changing main page
      fireEvent.click(tauriRow, { shiftKey: true });
      await waitFor(() => {
        expect(useAppStore.getState().stackedPages[0]?.id).toBe('page-tauri');
      });
      expect(useAppStore.getState().activePage?.id).toBe('page-nocny2');

      // Alt+Click -> opens page in split pane without changing main page
      const releaseRows = within(treeEl)
        .getAllByRole('button')
        .filter((el) => el.classList.contains('shell-tree__row') && el.textContent?.includes('Plan wydania 0.35'));
      expect(releaseRows.length).toBeGreaterThan(0);
      fireEvent.click(releaseRows[releaseRows.length - 1]!, { altKey: true });
      await waitFor(() => {
        expect(useAppStore.getState().splitPageId).toBe('page-release');
      });
      expect(useAppStore.getState().activePage?.id).toBe('page-nocny2');

      // Normal click opens page as main
      fireEvent.click(tauriRow);
      await waitFor(() => {
        expect(useAppStore.getState().activePage?.id).toBe('page-tauri');
      });
    });
  });

  describe('SearchView parent-block breadcrumbs & Polish folded highlight', () => {
    it('splits ancestor chains with splitSnippetBreadcrumb cleanly', () => {
      expect(
        splitSnippetBreadcrumb('Poranny przegląd dnia › Sprawdzić budżet w Remont domu'),
      ).toEqual({
        ancestors: ['Poranny przegląd dnia'],
        body: 'Sprawdzić budżet w Remont domu',
      });

      expect(splitSnippetBreadcrumb('Projekt › Faza 1 › Zadanie z żółwiem')).toEqual({
        ancestors: ['Projekt', 'Faza 1'],
        body: 'Zadanie z żółwiem',
      });

      expect(splitSnippetBreadcrumb('Zwykły wynik bez rodzica')).toEqual({
        ancestors: [],
        body: 'Zwykły wynik bez rodzica',
      });
    });

    it('renders .search-result__breadcrumb above nested results and highlights folded Polish terms in body', () => {
      const results: SearchResult[] = [
        {
          id: 'res-nested',
          kind: 'journal',
          pageId: 'journal/2026-12-07',
          pageTitle: 'poniedziałek, 7 grudnia 2026',
          folderName: 'Dziennik',
          snippet: 'Poranny przegląd dnia › Plan finansowy › Sprawdzić budżet w Remont domu',
          matchedTerms: ['budzet'],
          tags: ['dom'],
          extraMatches: 0,
        },
        {
          id: 'res-flat',
          kind: 'page',
          pageId: 'page-nocny2',
          pageTitle: 'Nocny 2 — założenia',
          folderName: 'Projekty',
          snippet: 'Budżet kolorów i założenia kontrastu',
          matchedTerms: ['budzet'],
          tags: [],
          extraMatches: 0,
        },
      ];

      useAppStore.setState({
        searchQuery: 'budzet',
        searchSemantic: false,
        searchResults: results,
      });

      render(<SearchView />);

      // Nested result shows breadcrumb with ancestors and highlights folded Polish term in body
      const nestedCard = screen.getByTestId('search-result-journal/2026-12-07');
      const breadcrumb = within(nestedCard).getByTestId('search-result-breadcrumb');
      expect(breadcrumb).toHaveClass('search-result__breadcrumb');
      expect(breadcrumb).toHaveTextContent('Poranny przegląd dnia');
      expect(breadcrumb).toHaveTextContent('Plan finansowy');
      expect(breadcrumb.textContent).not.toContain('Sprawdzić budżet');

      const nestedMarks = nestedCard.querySelectorAll('mark.search-mark');
      expect(nestedMarks).toHaveLength(1);
      expect(nestedMarks[0]?.textContent).toBe('budżet');

      // Flat result has no breadcrumb and still highlights folded Polish term cleanly
      const flatCard = screen.getByTestId('search-result-page-nocny2');
      expect(within(flatCard).queryByTestId('search-result-breadcrumb')).not.toBeInTheDocument();
      const flatMarks = flatCard.querySelectorAll('mark.search-mark');
      expect(flatMarks).toHaveLength(1);
      expect(flatMarks[0]?.textContent).toBe('Budżet');
    });
  });
});
