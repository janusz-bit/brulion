import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BrulionClient, createMockTransport, type TreeFolder } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { PageView } from '@/views/PageView';
import { buildBreadcrumbSegments, FolderBreadcrumbs } from './FolderBreadcrumbs';

const SAMPLE_FOLDERS: TreeFolder[] = [
  {
    id: 'pages',
    name: 'Pages',
    systemKind: 'pages',
    pageCount: 1,
    pages: [
      {
        id: 'Start',
        title: 'Start',
        folderId: 'pages',
        folderName: 'Pages',
        openTasks: 0,
        overdueTasks: 0,
        updatedAt: '2026-12-30',
      },
    ],
  },
  {
    id: 'journals',
    name: 'Journal',
    systemKind: 'journals',
    pageCount: 1,
    pages: [
      {
        id: 'journals/2026-12-30',
        title: '2026-12-30',
        folderId: 'journals',
        folderName: 'Journal',
        isJournal: true,
        openTasks: 0,
        overdueTasks: 0,
        updatedAt: '2026-12-30',
      },
    ],
  },
  {
    id: 'Praca/Książki',
    name: 'Praca/Książki',
    pageCount: 2,
    pages: [
      {
        id: 'Praca/Książki/Lektury',
        title: 'Lektury',
        folderId: 'Praca/Książki',
        folderName: 'Praca/Książki',
        openTasks: 0,
        overdueTasks: 0,
        updatedAt: '2026-12-30',
      },
      {
        id: 'Praca/Książki/Recenzje',
        title: 'Recenzje',
        folderId: 'Praca/Książki',
        folderName: 'Praca/Książki',
        openTasks: 0,
        overdueTasks: 0,
        updatedAt: '2026-12-30',
      },
    ],
  },
  {
    id: 'Praca',
    name: 'Praca',
    pageCount: 1,
    pages: [
      {
        id: 'Praca/Plan',
        title: 'Plan',
        folderId: 'Praca',
        folderName: 'Praca',
        openTasks: 0,
        overdueTasks: 0,
        updatedAt: '2026-12-30',
      },
    ],
  },
];

describe('FolderBreadcrumbs', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'en' });
  });

  it('builds root, nested Polish, journal, and fallback breadcrumb segments', () => {
    const localize = (f: TreeFolder) => f.name;

    const rootSegs = buildBreadcrumbSegments(
      { id: 'Start', folderId: 'pages', folderName: 'Pages' },
      SAMPLE_FOLDERS,
      'Vault',
      localize,
      'en',
    );
    expect(rootSegs.map((s) => s.label)).toEqual(['Vault']);
    expect(rootSegs[0]?.createFolderId).toBeUndefined();
    expect(rootSegs[0]?.allowCreate).toBe(true);
    expect(rootSegs[0]?.notes.map((n) => n.id)).toEqual(['Start']);
    expect(rootSegs[0]?.subfolders.map((f) => f.leafName)).toEqual(['Journal', 'Praca']);

    const nestedSegs = buildBreadcrumbSegments(
      {
        id: 'Praca/Książki/Lektury',
        folderId: 'Praca/Książki',
        folderName: 'Praca/Książki',
      },
      SAMPLE_FOLDERS,
      'Vault',
      localize,
      'en',
    );
    expect(nestedSegs.map((s) => s.label)).toEqual(['Vault', 'Praca', 'Książki']);
    expect(nestedSegs[1]?.createFolderId).toBe('Praca');
    expect(nestedSegs[1]?.subfolders.map((f) => f.leafName)).toEqual(['Książki']);
    expect(nestedSegs[1]?.notes.map((n) => n.id)).toEqual(['Praca/Plan']);
    expect(nestedSegs[2]?.createFolderId).toBe('Praca/Książki');
    expect(nestedSegs[2]?.notes.map((n) => n.id)).toEqual([
      'Praca/Książki/Lektury',
      'Praca/Książki/Recenzje',
    ]);

    const journalSegs = buildBreadcrumbSegments(
      { id: 'journals/2026-12-30', folderId: 'journals', folderName: 'Journal' },
      SAMPLE_FOLDERS,
      'Vault',
      localize,
      'en',
    );
    expect(journalSegs.map((s) => s.label)).toEqual(['Vault', 'Journal']);
    expect(journalSegs[1]?.allowCreate).toBe(false);

    const fallbackSegs = buildBreadcrumbSegments(
      { id: 'Nowy/Folder/Notatka', folderId: 'Nowy/Folder', folderName: 'Nowy/Folder' },
      [],
      'Vault',
      localize,
      'en',
    );
    expect(fallbackSegs.map((s) => s.label)).toEqual(['Vault', 'Nowy', 'Folder']);
    expect(fallbackSegs[2]?.createFolderId).toBe('Nowy/Folder');
  });

  it('opens sibling popover, drills into subfolders, opens sibling notes, and creates a note in folder', () => {
    const onOpenPage = vi.fn();
    const onCreatePageInFolder = vi.fn();

    render(
      <FolderBreadcrumbs
        page={{
          id: 'Praca/Książki/Lektury',
          title: 'Lektury',
          folderId: 'Praca/Książki',
          folderName: 'Praca/Książki',
        }}
        folders={SAMPLE_FOLDERS}
        onOpenPage={onOpenPage}
        onCreatePageInFolder={onCreatePageInFolder}
      />,
    );

    const nav = screen.getByTestId('page-breadcrumbs');
    expect(within(nav).getByTestId('page-breadcrumb-seg-0')).toHaveTextContent('Vault');
    expect(within(nav).getByTestId('page-breadcrumb-seg-1')).toHaveTextContent('Praca');
    expect(within(nav).getByTestId('page-breadcrumb-seg-2')).toHaveTextContent('Książki');
    expect(within(nav).getByTestId('page-breadcrumb-seg-2')).toHaveAttribute('data-current', 'true');

    // Open popover for intermediate folder `Praca`
    fireEvent.click(within(nav).getByTestId('page-breadcrumb-seg-1'));
    const popover = screen.getByTestId('page-breadcrumb-popover');
    expect(popover).toHaveAttribute('role', 'dialog');
    expect(within(popover).getByTestId('page-breadcrumb-folder-Praca/Książki')).toBeInTheDocument();
    expect(within(popover).getByTestId('page-breadcrumb-note-Praca/Plan')).toBeInTheDocument();

    // Drill into subfolder `Książki` and navigate back
    fireEvent.click(within(popover).getByTestId('page-breadcrumb-folder-Praca/Książki'));
    expect(within(popover).getByTestId('page-breadcrumb-note-Praca/Książki/Lektury')).toHaveAttribute(
      'data-active',
      'true',
    );
    expect(within(popover).getByTestId('page-breadcrumb-note-Praca/Książki/Recenzje')).toBeInTheDocument();
    fireEvent.click(within(popover).getByTestId('page-breadcrumb-back-btn'));
    expect(within(popover).getByTestId('page-breadcrumb-note-Praca/Plan')).toBeInTheDocument();

    // Create note in `Praca`
    fireEvent.click(within(popover).getByTestId('page-breadcrumb-new-note-btn'));
    expect(onCreatePageInFolder).toHaveBeenCalledWith('Praca');
    expect(screen.queryByTestId('page-breadcrumb-popover')).not.toBeInTheDocument();

    // Jump to sibling note from `Książki`
    fireEvent.click(within(nav).getByTestId('page-breadcrumb-seg-2'));
    const leafPopover = screen.getByTestId('page-breadcrumb-popover');
    fireEvent.click(within(leafPopover).getByTestId('page-breadcrumb-note-Praca/Książki/Recenzje'));
    expect(onOpenPage).toHaveBeenCalledWith('Praca/Książki/Recenzje');
    expect(screen.queryByTestId('page-breadcrumb-popover')).not.toBeInTheDocument();

    // Create note at Vault root passes `undefined`
    fireEvent.click(within(nav).getByTestId('page-breadcrumb-seg-0'));
    fireEvent.click(within(screen.getByTestId('page-breadcrumb-popover')).getByTestId('page-breadcrumb-new-note-btn'));
    expect(onCreatePageInFolder).toHaveBeenLastCalledWith(undefined);
  });

  it('shows breadcrumbs in PageView with sidebar collapsed and hides them in focusMode and compact mode', async () => {
    Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
    window.dispatchEvent(new Event('resize'));

    const baseTransport = createMockTransport({ language: 'en' });
    const client = new BrulionClient({
      ...baseTransport,
      call: async (method, params) => {
        if (method === 'stats.summary') {
          return {
            words: 1,
            characters: 7,
            blocks: 1,
            tasksOpen: 0,
            tasksDone: 0,
            tasksOverdue: 0,
            readingMinutes: 1,
            backlinks: 0,
            outlinks: 0,
          } as never;
        }
        return baseTransport.call(method, params);
      },
    });
    useAppStore.setState({
      client,
      language: 'en',
      sidebarOpen: false,
      tree: {
        folders: SAMPLE_FOLDERS,
        favorites: [],
        recent: [],
        openTasks: 0,
        overdueTasks: 0,
        totalPages: 4,
      },
      activePage: {
        id: 'Praca/Książki/Lektury',
        title: 'Lektury',
        folderId: 'Praca/Książki',
        folderName: 'Praca/Książki',
        mode: 'outline',
        favorite: false,
        tags: [],
        properties: [],
        blocks: [{ id: 'b1', text: 'Notatka', indent: 0, kind: 'listItem' }],
        content: '- Notatka',
        updatedAt: '2026-12-30',
      },
    });

    const { rerender } = render(<PageView />);
    await waitFor(() => {
      expect(screen.getByTestId('page-breadcrumbs')).toBeInTheDocument();
    });
    expect(screen.getByTestId('page-breadcrumb-seg-1')).toHaveTextContent('Praca');
    expect(screen.getByTestId('page-breadcrumb-seg-2')).toHaveTextContent('Książki');

    rerender(<PageView focusMode />);
    expect(screen.queryByTestId('page-breadcrumbs')).not.toBeInTheDocument();

    rerender(<PageView compact />);
    expect(screen.queryByTestId('page-breadcrumbs')).not.toBeInTheDocument();

    rerender(<PageView isStandaloneWindow />);
    expect(screen.queryByTestId('page-breadcrumbs')).not.toBeInTheDocument();

    act(() => {
      useAppStore.setState({ sidebarOpen: true });
    });
  });
});
