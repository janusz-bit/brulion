import { afterEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

describe('appStore folder creation, page move, and M9/M10 commands', () => {
  afterEach(() => {
    useAppStore.getState().dispose();
  });

  it('creates an empty folder with Polish diacritics, lists it in tree, and moves the active page into it', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'pl' }));
    await useAppStore.getState().bootstrap(client);

    const created = await useAppStore.getState().createFolder('Projekty ąćęłńóśźż');
    expect(created).toEqual({
      folderId: 'Projekty ąćęłńóśźż',
      folderName: 'Projekty ąćęłńóśźż',
      path: 'Projekty ąćęłńóśźż',
    });

    const treeAfterCreate = useAppStore.getState().tree;
    expect(
      treeAfterCreate?.folders.some((f) => f.id === 'Projekty ąćęłńóśźż' && f.pageCount === 0),
    ).toBe(true);
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'success')).toBe(true);

    // Open a page, then move it into the newly created folder.
    await useAppStore.getState().openPage('page-nocny2');
    expect(useAppStore.getState().activePageId).toBe('page-nocny2');

    const moved = await useAppStore
      .getState()
      .movePage('page-nocny2', 'Projekty ąćęłńóśźż');
    expect(moved).not.toBeNull();
    expect(moved?.folderId).toBe('Projekty ąćęłńóśźż');
    expect(moved?.folderName).toBe('Projekty ąćęłńóśźż');
    expect(useAppStore.getState().activePage?.folderId).toBe('Projekty ąćęłńóśźż');

    const targetFolder = useAppStore
      .getState()
      .tree?.folders.find((f) => f.id === 'Projekty ąćęłńóśźż');
    expect(targetFolder?.pageCount).toBe(1);
    expect(targetFolder?.pages[0]?.id).toBe('page-nocny2');

    // Reject path traversal cleanly with a danger toast and null return.
    const invalid = await useAppStore.getState().createFolder('../escape');
    expect(invalid).toBeNull();
    expect(useAppStore.getState().toasts.some((t) => t.tone === 'danger')).toBe(true);
  });

  it('handles new-tab, new-folder, and move-page commands and aligns Ctrl+T shortcut metadata', async () => {
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await useAppStore.getState().bootstrap(client);

    const commands = useAppStore.getState().commands;
    expect(commands.find((c) => c.id === 'go-tasks')?.shortcut).toBeUndefined();
    expect(commands.find((c) => c.id === 'new-tab')?.shortcut).toBe('Ctrl+T');
    expect(commands.find((c) => c.id === 'new-folder')?.title).toBe('New folder');
    expect(commands.find((c) => c.id === 'move-page')?.title).toBe('Move page to folder…');

    // Running new-folder without an argument opens the create-folder modal.
    await useAppStore.getState().runCommand('new-folder');
    expect(useAppStore.getState().folderModal).toEqual({ mode: 'create-folder' });
    useAppStore.getState().setFolderModal(null);
    expect(useAppStore.getState().folderModal).toBeNull();

    // Running new-folder with an argument creates the folder directly.
    await useAppStore.getState().runCommand('new-folder', 'Projects/2026');
    expect(useAppStore.getState().tree?.folders.some((f) => f.id === 'Projects/2026')).toBe(true);

    // Running move-page when a page is open opens the move-page modal for that page.
    await useAppStore.getState().openPage('page-nocny2');
    await useAppStore.getState().runCommand('move-page');
    expect(useAppStore.getState().folderModal).toEqual({
      mode: 'move-page',
      pageId: 'page-nocny2',
    });

    // Running new-tab opens a new tab and switches destination.
    const tabsBefore = useAppStore.getState().tabs.length;
    await useAppStore.getState().runCommand('new-tab');
    expect(useAppStore.getState().tabs.length).toBeGreaterThanOrEqual(tabsBefore);
    expect(useAppStore.getState().activeDestination).toBe('allPages');
  });
});
