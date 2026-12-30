import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

const FOLDER = 'Projekty ąćęłńóśźż';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

async function startApp() {
  setDesktopViewport();
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  const callSpy = vi.spyOn(client, 'call');
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  return { client, callSpy };
}

/** A page row of the Pages section (not Recent or Favorites), by page id. */
function findPageRow(pageId: string): HTMLElement {
  const page = useAppStore
    .getState()
    .tree?.folders.flatMap((f) => f.pages)
    .find((p) => p.id === pageId);
  if (!page) throw new Error(`no page ${pageId} in the tree`);
  const rows = within(screen.getByTestId('page-tree'))
    .getAllByRole('button')
    .filter((el) => el.classList.contains('shell-tree__row') && el.textContent?.includes(page.title));
  const row = rows[rows.length - 1];
  if (!row) throw new Error(`no row for ${page.title}`);
  return row;
}

async function createFolderThroughModal(name: string) {
  fireEvent.click(screen.getByTestId('pagetree-new-folder-btn'));
  const modal = await screen.findByTestId('folder-create-modal');
  const input = within(modal).getByTestId('folder-name-input');
  fireEvent.change(input, { target: { value: name } });
  fireEvent.submit(modal);
  await waitFor(() => expect(screen.queryByTestId('folder-create-modal')).not.toBeInTheDocument());
}

describe('Page tree folders: context menu, New folder and Move page (M10)', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('right-clicking a page row opens the context menu and closes it on Escape and outside click', async () => {
    await startApp();
    expect(screen.queryByTestId('pagetree-context-menu')).not.toBeInTheDocument();

    fireEvent.contextMenu(findPageRow('page-nocny2'), { clientX: 40, clientY: 200 });
    const menu = await screen.findByTestId('pagetree-context-menu');
    const labels = within(menu)
      .getAllByRole('menuitem')
      .map((el) => el.textContent);
    expect(labels).toEqual([
      'Rename',
      'Move to…',
      'New folder…',
      'Copy link',
      'Copy path',
      'Delete',
    ]);

    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByTestId('pagetree-context-menu')).not.toBeInTheDocument());

    fireEvent.contextMenu(findPageRow('page-nocny2'), { clientX: 40, clientY: 200 });
    await screen.findByTestId('pagetree-context-menu');
    fireEvent.mouseDown(document.body);
    await waitFor(() => expect(screen.queryByTestId('pagetree-context-menu')).not.toBeInTheDocument());
  });

  it("closes on Android's Back and gives the focus back to the right-clicked row", async () => {
    await startApp();
    const row = findPageRow('page-nocny2');
    row.focus();
    fireEvent.contextMenu(row, { clientX: 40, clientY: 200 });
    const menu = await screen.findByTestId('pagetree-context-menu');
    expect(within(menu).getByTestId('pagetree-ctx-rename')).toHaveFocus();

    let consumed = false;
    act(() => {
      consumed = window.__BRULION_HANDLE_ANDROID_BACK__!();
    });
    expect(consumed).toBe(true);
    expect(screen.queryByTestId('pagetree-context-menu')).not.toBeInTheDocument();
    expect(findPageRow('page-nocny2')).toHaveFocus();

    // Escape gives it back too, and arrows wrap through the items.
    fireEvent.contextMenu(findPageRow('page-nocny2'), { clientX: 40, clientY: 200 });
    const again = await screen.findByTestId('pagetree-context-menu');
    fireEvent.keyDown(again, { key: 'ArrowUp' });
    expect(within(again).getByTestId('pagetree-ctx-delete')).toHaveFocus();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(findPageRow('page-nocny2')).toHaveFocus();
  });

  it('keeps the menu inside the window when opened at the bottom-right corner', async () => {
    await startApp();
    fireEvent.contextMenu(findPageRow('page-nocny2'), {
      clientX: window.innerWidth + 500,
      clientY: window.innerHeight + 500,
    });
    const menu = await screen.findByTestId('pagetree-context-menu');
    expect(parseFloat(menu.style.left)).toBeLessThanOrEqual(window.innerWidth);
    expect(parseFloat(menu.style.top)).toBeLessThanOrEqual(window.innerHeight);
  });

  it('copies the wiki link and deletes only after a second click', async () => {
    const { callSpy } = await startApp();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    const title = useAppStore
      .getState()
      .tree?.folders.flatMap((f) => f.pages)
      .find((p) => p.id === 'page-nocny2')?.title;

    fireEvent.contextMenu(findPageRow('page-nocny2'), { clientX: 40, clientY: 200 });
    fireEvent.click(await screen.findByTestId('pagetree-ctx-copy-link'));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(`[[${title}]]`));
    expect(screen.queryByTestId('pagetree-context-menu')).not.toBeInTheDocument();

    fireEvent.contextMenu(findPageRow('page-nocny2'), { clientX: 40, clientY: 200 });
    fireEvent.click(await screen.findByTestId('pagetree-ctx-delete'));
    // The first click only arms the action.
    expect(screen.getByTestId('pagetree-ctx-delete')).toHaveTextContent('Click again to delete');
    expect(callSpy).not.toHaveBeenCalledWith('page.delete', expect.anything());
    fireEvent.click(screen.getByTestId('pagetree-ctx-delete'));
    await waitFor(() =>
      expect(callSpy).toHaveBeenCalledWith('page.delete', { pageId: 'page-nocny2' }),
    );
    await waitFor(() =>
      expect(
        useAppStore.getState().tree?.folders.some((f) => f.pages.some((p) => p.id === 'page-nocny2')),
      ).toBe(false),
    );
  });

  it('creates a folder with Polish diacritics through the modal and lists it in the tree', async () => {
    const { callSpy } = await startApp();
    await createFolderThroughModal(FOLDER);

    expect(callSpy).toHaveBeenCalledWith('folder.create', { name: FOLDER });
    await waitFor(() =>
      expect(useAppStore.getState().tree?.folders.some((f) => f.id === FOLDER)).toBe(true),
    );
    expect(within(screen.getByTestId('page-tree')).getByText(FOLDER)).toBeInTheDocument();
  });

  it('shows the error in the modal when the folder name is empty or rejected', async () => {
    const { callSpy } = await startApp();
    fireEvent.click(screen.getByTestId('pagetree-new-folder-btn'));
    const modal = await screen.findByTestId('folder-create-modal');

    fireEvent.submit(modal);
    expect(await within(modal).findByTestId('folder-modal-error')).toHaveTextContent(
      'Enter a folder name.',
    );
    expect(callSpy).not.toHaveBeenCalledWith('folder.create', expect.anything());

    fireEvent.change(within(modal).getByTestId('folder-name-input'), {
      target: { value: '../escape' },
    });
    fireEvent.submit(modal);
    await waitFor(() => expect(callSpy).toHaveBeenCalledWith('folder.create', { name: '../escape' }));
    expect(await within(modal).findByTestId('folder-modal-error')).toBeInTheDocument();
    expect(screen.getByTestId('folder-create-modal')).toBeInTheDocument();

    // Escape closes the modal.
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByTestId('folder-create-modal')).not.toBeInTheDocument());
  });

  it('moves a page into the new folder through "Move to…" and closes the modal', async () => {
    const { callSpy } = await startApp();
    await createFolderThroughModal(FOLDER);

    fireEvent.contextMenu(findPageRow('page-nocny2'), { clientX: 40, clientY: 200 });
    fireEvent.click(await screen.findByTestId('pagetree-ctx-move'));
    const modal = await screen.findByTestId('page-move-modal');
    expect(screen.queryByTestId('pagetree-context-menu')).not.toBeInTheDocument();

    // The folder the page is in cannot be picked, and Move waits for a destination.
    const currentFolderId = useAppStore
      .getState()
      .tree?.folders.find((f) => f.pages.some((p) => p.id === 'page-nocny2'))?.id;
    expect(within(modal).getByTestId(`page-move-target-${currentFolderId}`)).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    expect(within(modal).getByTestId('folder-modal-submit')).toBeDisabled();

    fireEvent.click(within(modal).getByTestId(`page-move-target-${FOLDER}`));
    expect(within(modal).getByTestId(`page-move-target-${FOLDER}`)).toHaveAttribute(
      'aria-selected',
      'true',
    );
    fireEvent.submit(modal);

    await waitFor(() =>
      expect(callSpy).toHaveBeenCalledWith('page.move', { pageId: 'page-nocny2', folderId: FOLDER }),
    );
    await waitFor(() => expect(screen.queryByTestId('page-move-modal')).not.toBeInTheDocument());
    const target = useAppStore.getState().tree?.folders.find((f) => f.id === FOLDER);
    expect(target?.pages.map((p) => p.id)).toEqual(['page-nocny2']);
  });

  it('moves a page into a folder made on the spot with "New folder"', async () => {
    const { callSpy } = await startApp();
    fireEvent.contextMenu(findPageRow('page-nocny2'), { clientX: 40, clientY: 200 });
    fireEvent.click(await screen.findByTestId('pagetree-ctx-move'));
    const modal = await screen.findByTestId('page-move-modal');

    fireEvent.click(within(modal).getByTestId('page-move-new-folder'));
    fireEvent.change(within(modal).getByTestId('folder-name-input'), {
      target: { value: 'Źródła' },
    });
    fireEvent.submit(modal);

    await waitFor(() =>
      expect(callSpy).toHaveBeenCalledWith('page.move', { pageId: 'page-nocny2', folderId: 'Źródła' }),
    );
    expect(callSpy).toHaveBeenCalledWith('folder.create', { name: 'Źródła' });
    await waitFor(() => expect(screen.queryByTestId('page-move-modal')).not.toBeInTheDocument());
  });

  it('a folder row offers a new page and a subfolder inside it', async () => {
    const { callSpy } = await startApp();
    await createFolderThroughModal(FOLDER);

    fireEvent.contextMenu(within(screen.getByTestId('page-tree')).getByText(FOLDER), {
      clientX: 40,
      clientY: 200,
    });
    const menu = await screen.findByTestId('pagetree-context-menu');
    expect(within(menu).getAllByRole('menuitem').map((el) => el.textContent)).toEqual([
      'New page in folder',
      'New subfolder…',
      'Rename folder',
      'Move folder',
      'Copy path',
      'Delete folder',
    ]);

    fireEvent.click(within(menu).getByTestId('pagetree-ctx-new-subfolder'));
    const modal = await screen.findByTestId('folder-create-modal');
    expect(within(modal).getByTestId('folder-parent-select')).toHaveValue(FOLDER);
    fireEvent.change(within(modal).getByTestId('folder-name-input'), { target: { value: 'Żółw' } });
    fireEvent.submit(modal);
    await waitFor(() =>
      expect(callSpy).toHaveBeenCalledWith('folder.create', {
        name: 'Żółw',
        parentFolderId: FOLDER,
      }),
    );

    fireEvent.contextMenu(within(screen.getByTestId('page-tree')).getByText(FOLDER), {
      clientX: 40,
      clientY: 200,
    });
    fireEvent.click(await screen.findByTestId('pagetree-ctx-new-page'));
    await waitFor(() =>
      expect(callSpy).toHaveBeenCalledWith('page.create', { title: undefined, folderId: FOLDER }),
    );
  });

  it('the command palette runs "New folder" and "Move page to folder…" into the modal', async () => {
    await startApp();

    fireEvent.keyDown(window, { key: 'k', code: 'KeyK', ctrlKey: true });
    const paletteInput = await screen.findByRole('combobox');
    fireEvent.change(paletteInput, { target: { value: 'New folder' } });
    fireEvent.click(await screen.findByRole('option', { name: /New folder/ }));
    await screen.findByTestId('folder-create-modal');
    expect(useAppStore.getState().paletteOpen).toBe(false);
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByTestId('folder-create-modal')).not.toBeInTheDocument());

    // Without an open page the command only tells the user what to do.
    await act(async () => {
      await useAppStore.getState().runCommand('move-page');
    });
    expect(screen.queryByTestId('page-move-modal')).not.toBeInTheDocument();
    expect(
      useAppStore.getState().toasts.some((toast) => toast.message.includes('Open a page first')),
    ).toBe(true);

    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    fireEvent.keyDown(window, { key: 'k', code: 'KeyK', ctrlKey: true });
    fireEvent.change(await screen.findByRole('combobox'), { target: { value: 'Move page' } });
    fireEvent.click(await screen.findByRole('option', { name: /Move page to folder/ }));
    const modal = await screen.findByTestId('page-move-modal');
    expect(useAppStore.getState().folderModal).toEqual({ mode: 'move-page', pageId: 'page-nocny2' });
    expect(within(modal).getByTestId('page-move-subject')).not.toBeEmptyDOMElement();
    expect(useAppStore.getState().paletteOpen).toBe(false);
  });

  it('Ctrl+T runs the catalog command and the shortcuts sheet lists it', async () => {
    const { callSpy } = await startApp();
    fireEvent.keyDown(window, { key: 't', code: 'KeyT', ctrlKey: true });
    await waitFor(() =>
      expect(callSpy).toHaveBeenCalledWith('commands.run', {
        commandId: 'new-tab',
        argument: undefined,
      }),
    );

    fireEvent.keyDown(window, { key: '/', code: 'Slash', ctrlKey: true });
    const sheet = await screen.findByTestId('shortcuts-modal');
    expect(sheet).toHaveTextContent('Open a new tab');
  });
});
