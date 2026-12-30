import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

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

async function createFolder(name: string) {
  fireEvent.click(screen.getByTestId('pagetree-new-folder-btn'));
  const modal = await screen.findByTestId('folder-create-modal');
  const input = within(modal).getByTestId('folder-name-input');
  fireEvent.change(input, { target: { value: name } });
  fireEvent.submit(modal);
  await waitFor(() => expect(screen.queryByTestId('folder-create-modal')).not.toBeInTheDocument());
}

describe('PageTree desktop files wave 2: all file types, folder CRUD, and drag & drop', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('toggles Show all file types and displays .canvas, .base, .pdf, .excalidraw.md, and attachments with native navigation', async () => {
    const { callSpy } = await startApp();
    const toggle = screen.getByTestId('pagetree-all-files-toggle');
    expect(toggle).toHaveAttribute('aria-pressed', 'false');
    expect(document.querySelector('[data-page-id="Projekty/Board.canvas"]')).toBeNull();

    fireEvent.click(toggle);
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('settings.set', {
        patch: { showAllFileTypes: true },
      });
    });
    await waitFor(() => {
      expect(document.querySelector('[data-page-id="Projekty/Board.canvas"]')).not.toBeNull();
    });

    expect(document.querySelector('[data-page-id="Projekty/Board.canvas"]')).toHaveAttribute(
      'data-file-kind',
      'canvas',
    );
    expect(document.querySelector('[data-page-id="Projekty/Books.base"]')).toHaveAttribute(
      'data-file-kind',
      'base',
    );
    expect(document.querySelector('[data-page-id="Projekty/Spec.pdf"]')).toHaveAttribute(
      'data-file-kind',
      'pdf',
    );
    expect(
      document.querySelector('[data-page-id="Projekty/Sketch.excalidraw.md"]'),
    ).toHaveAttribute('data-file-kind', 'excalidraw');

    const assetsHeader = document.querySelector('[data-folder-id="assets"] > button');
    expect(assetsHeader).not.toBeNull();
    expect(document.querySelector('[data-page-id="assets/logo.png"]')).toHaveAttribute(
      'data-file-kind',
      'attachment',
    );

    fireEvent.click(document.querySelector('[data-page-id="Projekty/Board.canvas"]')!);
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('canvas');
    });

    fireEvent.click(document.querySelector('[data-page-id="Projekty/Books.base"]')!);
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('bases');
    });

    fireEvent.click(document.querySelector('[data-page-id="Projekty/Spec.pdf"]')!);
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('pdf');
    });

    fireEvent.click(document.querySelector('[data-page-id="assets/logo.png"]')!);
    await waitFor(() => {
      expect(useAppStore.getState().activeDestination).toBe('attachments');
    });
  });

  it('offers Rename folder, Move folder, and armed Delete folder in folder context menu', async () => {
    const { callSpy } = await startApp();
    await createFolder('Projekty/Żółw');
    await createFolder('Archiwum');

    const folderNode = await waitFor(() => {
      const el = document.querySelector('[data-folder-id="Projekty/Żółw"] > button');
      expect(el).not.toBeNull();
      return el!;
    });

    // Rename folder via context menu -> modal
    fireEvent.contextMenu(folderNode, { clientX: 60, clientY: 180 });
    const menu = await screen.findByTestId('pagetree-context-menu');
    expect(within(menu).getByText('Rename folder')).toBeInTheDocument();
    expect(within(menu).getByText('Move folder')).toBeInTheDocument();
    expect(within(menu).getByText('Delete folder')).toBeInTheDocument();

    fireEvent.click(within(menu).getByText('Rename folder'));
    const renameModal = await screen.findByTestId('folder-rename-modal');
    const renameInput = within(renameModal).getByTestId('folder-rename-input');
    expect(renameInput).toHaveValue('Żółw');
    fireEvent.change(renameInput, { target: { value: 'Łódź' } });
    fireEvent.submit(renameModal);
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('folder.rename', {
        folderId: 'Projekty/Żółw',
        name: 'Łódź',
      });
    });

    const renamedBtn = await waitFor(() => {
      const el = document.querySelector('[data-folder-id="Projekty/Łódź"] > button');
      expect(el).not.toBeNull();
      return el!;
    });

    // Move folder via context menu -> modal (excludes self & descendants)
    fireEvent.contextMenu(renamedBtn, { clientX: 60, clientY: 180 });
    const menu2 = await screen.findByTestId('pagetree-context-menu');
    fireEvent.click(within(menu2).getByText('Move folder'));
    const moveModal = await screen.findByTestId('folder-move-modal');
    expect(within(moveModal).queryByTestId('page-move-target-Projekty/Łódź')).toBeNull();
    fireEvent.click(within(moveModal).getByTestId('page-move-target-Archiwum'));
    fireEvent.submit(moveModal);
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('folder.move', {
        folderId: 'Projekty/Łódź',
        targetFolderId: 'Archiwum',
      });
    });

    const movedBtn = await waitFor(() => {
      const el = document.querySelector('[data-folder-id="Archiwum/Łódź"] > button');
      expect(el).not.toBeNull();
      return el!;
    });

    // Delete folder requires armed confirmation (2 clicks)
    fireEvent.contextMenu(movedBtn, { clientX: 60, clientY: 180 });
    const menu3 = await screen.findByTestId('pagetree-context-menu');
    fireEvent.click(within(menu3).getByText('Delete folder'));
    expect(callSpy).not.toHaveBeenCalledWith('folder.delete', expect.anything());
    fireEvent.click(await within(menu3).findByText('Move folder to trash?'));
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('folder.delete', {
        folderId: 'Archiwum/Łódź',
      });
    });
  });

  it('supports drag-and-drop moving pages and folders, refuses cycles, and imports OS files', async () => {
    const { callSpy } = await startApp();
    await createFolder('Alpha');
    await createFolder('Alpha/Sub');
    await createFolder('Beta');

    const alphaBtn = await waitFor(() => {
      const el = document.querySelector('[data-folder-id="Alpha"] > button');
      expect(el).not.toBeNull();
      return el!;
    });
    const betaBtn = await waitFor(() => {
      const el = document.querySelector('[data-folder-id="Beta"] > button');
      expect(el).not.toBeNull();
      return el!;
    });
    const subBtn = await waitFor(() => {
      const el = document.querySelector('[data-folder-id="Alpha/Sub"] > button');
      expect(el).not.toBeNull();
      return el!;
    });

    // Drag page into Beta -> page.move
    const filesSection = screen.getByTestId('pagetree-files');
    const pageRow = filesSection.querySelector('[data-page-id="page-nocny2"]');
    expect(pageRow).not.toBeNull();
    fireEvent.dragStart(pageRow!);
    fireEvent.dragOver(betaBtn!);
    expect(betaBtn).toHaveAttribute('data-drop-target', 'true');
    fireEvent.drop(betaBtn!);
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('page.move', {
        pageId: 'page-nocny2',
        folderId: 'Beta',
      });
    });

    // Drag Alpha into Alpha/Sub -> cycle refused, NO folder.move call
    fireEvent.dragStart(alphaBtn);
    fireEvent.dragOver(subBtn);
    expect(subBtn).toHaveAttribute('data-drop-invalid', 'true');
    fireEvent.drop(subBtn);
    expect(callSpy).not.toHaveBeenCalledWith('folder.move', {
      folderId: 'Alpha',
      targetFolderId: 'Alpha/Sub',
    });

    // Drag Alpha into Beta -> valid folder.move
    fireEvent.dragStart(alphaBtn);
    fireEvent.dragOver(betaBtn);
    fireEvent.drop(betaBtn);
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('folder.move', {
        folderId: 'Alpha',
        targetFolderId: 'Beta',
      });
    });

    const betaBtnAfterMove = await waitFor(() => {
      const el = document.querySelector('[data-folder-id="Beta"] > button');
      expect(el).not.toBeNull();
      return el!;
    });

    // OS file drop onto Beta -> page.saveAttachment with folderId: 'Beta'
    const file = new File(['hello'], 'drop.txt', { type: 'text/plain' });
    fireEvent.drop(betaBtnAfterMove, {
      dataTransfer: {
        types: ['Files'],
        files: [file],
        getData: () => '',
      },
    });
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'page.saveAttachment',
        expect.objectContaining({
          filename: 'drop.txt',
          folderId: 'Beta',
        }),
      );
    });
  });
});
