import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type AgentThread,
  type TreeFolder,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from '@/views/AgentsView';
import { AgentsFilesPanel, noteVaultPath } from './AgentsFilesPanel';

const SAMPLE_FOLDERS: TreeFolder[] = [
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
        id: 'Praca/Książki/Żółć',
        title: 'Żółć',
        folderId: 'Praca/Książki',
        folderName: 'Praca/Książki',
        openTasks: 0,
        overdueTasks: 0,
        updatedAt: '2026-12-30',
      },
    ],
  },
  {
    id: 'Sekrety',
    name: 'Sekrety',
    pageCount: 1,
    pages: [
      {
        id: 'Sekrety/Hasła',
        title: 'Hasła',
        folderId: 'Sekrety',
        folderName: 'Sekrety',
        encrypted: true,
        openTasks: 0,
        overdueTasks: 0,
        updatedAt: '2026-12-30',
      },
    ],
  },
];

function makeThread(overrides: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'th-proj-1',
    title: 'Project thread without vault access',
    project: 'brulion',
    branch: 'main',
    model: 'Claude Code',
    acpAgentId: 'claude',
    mode: 'build',
    state: 'idle',
    updatedAgo: '12:00',
    updatedAtMs: 1_765_200_000_000,
    unread: false,
    changedFilesCount: 0,
    notesAccess: false,
    messages: [],
    ...overrides,
  };
}

describe('AgentsFilesPanel', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'en' });
  });

  it('formats vault paths cleanly for plain and encrypted notes', () => {
    expect(noteVaultPath({ id: 'Praca/Książki/Lektury' })).toBe('Praca/Książki/Lektury.md');
    expect(noteVaultPath({ id: 'Sekrety/Hasła', encrypted: true })).toBe('Sekrety/Hasła.mdenc');
    expect(noteVaultPath({ id: 'already.md' })).toBe('already.md');
  });

  it('filters Polish diacritics without colliding with pagetree-filter-input or role=searchbox', () => {
    render(
      <AgentsFilesPanel
        folders={SAMPLE_FOLDERS}
        notesAccess
        onInsertReference={vi.fn()}
        onOpenPage={vi.fn()}
      />,
    );

    const filterInput = screen.getByTestId('agents-files-filter-input');
    expect(screen.queryByTestId('pagetree-filter-input')).not.toBeInTheDocument();
    expect(screen.queryByRole('searchbox')).not.toBeInTheDocument();

    fireEvent.change(filterInput, { target: { value: 'zolc' } });
    expect(screen.getByTestId('agents-files-note-Praca/Książki/Żółć')).toBeInTheDocument();
    expect(screen.queryByTestId('agents-files-note-Praca/Książki/Lektury')).not.toBeInTheDocument();
  });

  it('strictly refuses @path insertion when notesAccess is false (Boundary 5)', () => {
    const onInsertReference = vi.fn();
    const onOpenPage = vi.fn();
    const onEnableNotesAccess = vi.fn();

    render(
      <AgentsFilesPanel
        folders={SAMPLE_FOLDERS}
        notesAccess={false}
        onInsertReference={onInsertReference}
        onOpenPage={onOpenPage}
        onEnableNotesAccess={onEnableNotesAccess}
      />,
    );

    expect(screen.getByTestId('agents-files-notes-access-banner')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('agents-files-folder-Praca/Książki'));
    const noteBtn = screen.getByTestId('agents-files-note-btn-Praca/Książki/Lektury');
    expect(noteBtn).toHaveAttribute('data-mode', 'open');
    fireEvent.click(noteBtn);
    expect(onInsertReference).not.toHaveBeenCalled();
    expect(onOpenPage).toHaveBeenCalledWith('Praca/Książki/Lektury');

    const actionBtn = screen.getByTestId('agents-files-note-action-Praca/Książki/Lektury');
    expect(actionBtn).toBeDisabled();
    fireEvent.click(actionBtn);
    expect(onInsertReference).not.toHaveBeenCalled();

    fireEvent.click(screen.getByTestId('agents-files-enable-access-btn'));
    expect(onEnableNotesAccess).toHaveBeenCalledTimes(1);
  });

  it('inserts @path when notesAccess is true and still lets users open the note', () => {
    const onInsertReference = vi.fn();
    const onOpenPage = vi.fn();

    render(
      <AgentsFilesPanel
        folders={SAMPLE_FOLDERS}
        notesAccess
        onInsertReference={onInsertReference}
        onOpenPage={onOpenPage}
      />,
    );

    expect(screen.queryByTestId('agents-files-notes-access-banner')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('agents-files-folder-Praca/Książki'));
    fireEvent.click(screen.getByTestId('agents-files-note-btn-Praca/Książki/Lektury'));
    expect(onInsertReference).toHaveBeenCalledWith('Praca/Książki/Lektury.md');

    fireEvent.click(screen.getByTestId('agents-files-note-open-Praca/Książki/Lektury'));
    expect(onOpenPage).toHaveBeenCalledWith('Praca/Książki/Lektury');
  });
});

describe('AgentsView sidebar Threads | Files toggle', () => {
  beforeEach(() => {
    Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
    window.dispatchEvent(new Event('resize'));
  });

  it('switches to Files tab, blocks @path injection when notesAccess is off, and inserts when notesAccess is on', async () => {
    const threadOff = makeThread({ id: 'th-off', notesAccess: false });
    const threadOn = makeThread({
      id: 'th-on',
      title: 'Project thread with vault access',
      notesAccess: true,
    });

    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    act(() => {
      useAppStore.setState({
        client,
        language: 'en',
        sidebarOpen: true,
        agentThreads: [threadOff, threadOn],
        activeThreadId: 'th-off',
        tree: {
          folders: SAMPLE_FOLDERS,
          favorites: [],
          recent: [],
          openTasks: 0,
          overdueTasks: 0,
          totalPages: 3,
        },
      });
    });

    render(<AgentsView />);
    const sidebar = await screen.findByTestId('agents-unified-sidebar');
    expect(within(sidebar).getByTestId('agents-sidebar-tabs')).toBeInTheDocument();
    expect(within(sidebar).getByTestId('agents-sidebar-tab-threads')).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(within(sidebar).getByTestId('agents-sidebar-tab-files')).toHaveAttribute(
      'aria-selected',
      'false',
    );

    // Switch left sidebar to Files tab
    fireEvent.click(within(sidebar).getByTestId('agents-sidebar-tab-files'));
    const filesPanel = within(sidebar).getByTestId('agents-files-panel');
    expect(within(filesPanel).getByTestId('agents-files-notes-access-banner')).toBeInTheDocument();

    // Expand nested Polish folder and verify clicking note with notesAccess=false does NOT inject @path
    fireEvent.click(within(filesPanel).getByTestId('agents-files-folder-Praca/Książki'));
    const composer = screen.getByTestId('chat-composer-input') as HTMLTextAreaElement;
    expect(composer.value).toBe('');
    fireEvent.click(within(filesPanel).getByTestId('agents-files-note-btn-Praca/Książki/Lektury'));
    expect(composer.value).toBe('');
    expect(useAppStore.getState().agentThreads.find((th) => th.id === 'th-off')?.notesAccess).toBe(
      false,
    );

    // Switch to a thread with notesAccess=true and insert @path reference
    act(() => {
      useAppStore.setState({ activeThreadId: 'th-on' });
    });
    await waitFor(() => {
      expect(within(filesPanel).queryByTestId('agents-files-notes-access-banner')).not.toBeInTheDocument();
    });

    fireEvent.click(within(filesPanel).getByTestId('agents-files-note-btn-Praca/Książki/Lektury'));
    await waitFor(() => {
      expect(composer.value).toContain('@Praca/Książki/Lektury.md');
    });

    // Switch back to Threads tab
    fireEvent.click(within(sidebar).getByTestId('agents-sidebar-tab-threads'));
    expect(within(sidebar).queryByTestId('agents-files-panel')).not.toBeInTheDocument();
  });
});
