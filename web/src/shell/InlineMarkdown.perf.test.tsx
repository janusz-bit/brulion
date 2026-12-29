import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TaskItem, TreeFolder, TreeListResult, TreePageRef } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { longPress, rightClick, setViewport, useLongPressTimers } from '@/test/contextMenuUtils';
import { TasksView } from '@/views/TasksView';
import { InlineMarkdown } from './InlineMarkdown';
import { resetOverlayStackForTests } from './overlayStack';

let menuMountCount = 0;

vi.mock('@/components', async (importOriginal) => {
  const mod = await importOriginal<typeof import('@/components')>();
  const RealMenu = mod.Menu;
  const SpyMenu = (props: Parameters<typeof RealMenu>[0]) => {
    menuMountCount += 1;
    return <RealMenu {...props} />;
  };
  return { ...mod, Menu: SpyMenu };
});

function buildTrackedTree(pageCount: number) {
  const pages: TreePageRef[] = [
    {
      id: 'Żółw i gęś.md',
      title: 'Żółw i gęś',
      folderId: 'Strony',
      folderName: 'Strony',
      openTasks: 0,
      overdueTasks: 0,
      updatedAt: '2026-12-29',
    },
    {
      id: 'Katalog/Ścieżka ąęółńśźż.md',
      title: 'Ścieżka ąęółńśźż',
      folderId: 'Katalog',
      folderName: 'Katalog',
      openTasks: 0,
      overdueTasks: 0,
      updatedAt: '2026-12-29',
    },
  ];
  for (let i = 0; i < pageCount; i += 1) {
    pages.push({
      id: `Strona-${i}.md`,
      title: `Strona ${i}`,
      folderId: 'Strony',
      folderName: 'Strony',
      openTasks: 0,
      overdueTasks: 0,
      updatedAt: '2026-12-29',
    });
  }

  const rawFolders: TreeFolder[] = [
    { id: 'Strony', name: 'Strony', pageCount: pages.length, pages },
  ];

  let folderAccessCount = 0;
  const tree: TreeListResult = {
    favorites: [],
    recent: [],
    openTasks: 0,
    overdueTasks: 0,
    totalPages: pages.length,
    folders: rawFolders,
  };
  Object.defineProperty(tree, 'folders', {
    enumerable: true,
    configurable: true,
    get() {
      folderAccessCount += 1;
      return rawFolders;
    },
  });

  return {
    tree,
    getFolderAccessCount: () => folderAccessCount,
    resetFolderAccessCount: () => {
      folderAccessCount = 0;
    },
  };
}

describe('InlineMarkdown & TasksView O(1) wikilink lookup and lazy Menu mounting', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    menuMountCount = 0;
    resetOverlayStackForTests();
    setViewport(1280, 900);
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
    useAppStore.setState(initialState, true);
    resetOverlayStackForTests();
    vi.restoreAllMocks();
  });

  it('resolves 60+ wikilinks (including Polish diacritics) with 1 tree flatten and 0 closed Menu mounts', () => {
    const { tree, getFolderAccessCount } = buildTrackedTree(80);
    const openPage = vi.fn(async () => {});
    const pushToSidebarStack = vi.fn(async () => {});
    const openInSplitPane = vi.fn(async () => {});

    useAppStore.setState({
      language: 'en',
      tree,
      openPage,
      pushToSidebarStack,
      openInSplitPane,
    });

    const links = [
      '[[Żółw i gęś]]',
      '[[zolw i ges#Wstęp|żółwik]]',
      '[[Katalog/Ścieżka ąęółńśźż]]',
      '[[Brakująca strona]]',
      ...Array.from({ length: 56 }, (_, i) => `[[Strona ${i}]]`),
    ].join(' ');

    const blockMenu = vi.fn();
    const { container } = render(
      <div role="presentation" onContextMenu={blockMenu}>
        <InlineMarkdown text={links} />
      </div>,
    );

    // O(1) lookup built ONCE per tree reference (not 60×2 = 120 times).
    expect(getFolderAccessCount()).toBe(1);

    // ZERO closed <Menu> instances and ZERO MenuEventShield wrappers mounted while closed!
    expect(menuMountCount).toBe(0);
    expect(container.querySelectorAll('[style*="contents"]')).toHaveLength(0);

    // Polish diacritic targets resolved accurately; missing target flagged as unresolved.
    const polishLink = screen.getByRole('button', { name: 'Żółw i gęś' });
    expect(polishLink).not.toHaveAttribute('data-unresolved');
    const aliasLink = screen.getByRole('button', { name: 'żółwik' });
    expect(aliasLink).not.toHaveAttribute('data-unresolved');
    const pathLink = screen.getByRole('button', { name: 'Katalog/Ścieżka ąęółńśźż' });
    expect(pathLink).not.toHaveAttribute('data-unresolved');
    const missingLink = screen.getByRole('button', { name: 'Brakująca strona' });
    expect(missingLink).toHaveAttribute('data-unresolved', 'true');

    // Unresolved link still lets right-click bubble to the block menu.
    rightClick(missingLink);
    expect(blockMenu).toHaveBeenCalledTimes(1);
    expect(screen.queryByTestId('link-context-menu')).toBeNull();

    // Right-clicking a resolved Polish link lazily mounts and opens the full link menu.
    rightClick(polishLink, 100, 80);
    expect(screen.getByTestId('link-context-menu')).toBeInTheDocument();
    expect(screen.getByTestId('link-ctx-open')).toBeInTheDocument();
    expect(screen.getByTestId('link-ctx-side-panel')).toBeInTheDocument();
    expect(screen.getByTestId('link-ctx-split')).toBeInTheDocument();
    expect(screen.getByTestId('link-ctx-copy-link')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('link-ctx-open'));
    expect(openPage).toHaveBeenCalledWith('Żółw i gęś.md', undefined);
    // Closing unmounts the lazy Menu again.
    expect(screen.queryByTestId('link-context-menu')).toBeNull();
  });

  it('still opens the lazy wikilink context menu on phone long-press', () => {
    setViewport(390, 844);
    const { tree } = buildTrackedTree(10);
    useAppStore.setState({ language: 'en', tree });
    const onOpenLink = vi.fn();

    render(<InlineMarkdown text="Zobacz [[Żółw i gęś]]" onOpenLink={onOpenLink} />);
    expect(menuMountCount).toBe(0);

    const link = screen.getByRole('button', { name: 'Żółw i gęś' });
    useLongPressTimers();
    longPress(link);
    fireEvent.click(link);

    expect(screen.getByTestId('link-context-menu')).toHaveAttribute('data-placement', 'sheet');
    expect(onOpenLink).not.toHaveBeenCalled();
  });

  it('flattens tree.folders at most once across 60 TasksView rows with wikilinks and mounts 0 closed link menus', () => {
    const { tree, getFolderAccessCount } = buildTrackedTree(60);
    const tasks: TaskItem[] = Array.from({ length: 60 }, (_, i) => ({
      id: `task-${i}`,
      pageId: `Strona-${i}.md`,
      pageTitle: `Strona ${i}`,
      text: `Sprawdź [[Żółw i gęś]] oraz [[Strona ${i}]]`,
      done: false,
      status: 'todo',
      tags: [],
      section: 'today',
      line: i + 1,
    }));

    useAppStore.setState({
      language: 'en',
      tree,
      taskSections: [{ key: 'today', label: 'Today', items: tasks }],
      taskCounts: { all: 60, open: 60, today: 60, overdue: 0, reminder: 0, done: 0 },
      taskAvailableTags: [],
      taskAvailablePages: [],
      loadTasks: vi.fn(async () => {}),
      loadSavedTaskQueries: vi.fn(async () => {}),
      loadCaldavConfig: vi.fn(async () => {}),
    });

    render(<TasksView />);

    // 120 wikilinks across 60 task rows must flatten tree.folders ONCE (not 240 times!).
    expect(getFolderAccessCount()).toBe(1);
    expect(screen.queryByTestId('link-context-menu')).toBeNull();
    // Only TasksView's own TaskStatusMenu (if any) — zero per-link menus.
    expect(menuMountCount).toBe(0);
  });
});
