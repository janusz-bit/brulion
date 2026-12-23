import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DrawingElementDto, DrawingSceneDto } from '@/rpc';
import { BrulionClient, createMockTransport, RpcCallError } from '@/rpc';
import { DrawingBoardModal } from '@/shell/DrawingBoardModal';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { clearAllSessionDrafts, listDrawingDrafts } from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';
import { DrawingBoard } from '@/views/DrawingBoard';

const FILE = 'assets/Żółw.svg';
const OTHER = 'assets/Ogród.svg';
const PLAN = 'Szkice/plan.excalidraw';

/** What the shell answers when the file is there and cannot be read (`read_drawing_at`). */
type Broken = { code: string; message: string };
type FileOnDisk = DrawingSceneDto | Broken;

const DAMAGED: Broken = { code: 'drawing_damaged', message: 'damaged' };

/** The files of the notebook, and the shell's rules for them (tests/unreadable_drawing.rs). */
let disk: Map<string, FileOnDisk>;
let saves: string[];
/** Keeps `drawing.read` waiting. */
let heldRead: Promise<void> | null;
/** The drawing saved would take over 16 MB. */
let tooLarge: boolean;

function rect(id: string): DrawingElementDto {
  return {
    id,
    kind: 'rect',
    x: 16,
    y: 20,
    width: 64,
    height: 40,
    strokeColor: '#ff7a66',
    strokeWidth: 2,
    opacity: 100,
    points: [],
  };
}

function scene(path: string, ids: string[]): DrawingSceneDto {
  return { path, width: 800, height: 480, darkBacking: false, elements: ids.map(rect) };
}

function answer(method: string, params: Record<string, unknown>): unknown {
  switch (method) {
    case 'drawing.list':
      return {
        drawings: [...disk.keys()].map((path) => ({
          path,
          name: path.split('/').pop() ?? path,
          isExcalidraw: path.endsWith('.excalidraw'),
          elementCount: 0,
          sizeBytes: 1,
        })),
      };
    case 'drawing.read': {
      const file = disk.get(params.path as string);
      if (!file) throw new RpcCallError(`Drawing not found: ${String(params.path)}`, 'not_found');
      if ('code' in file) throw new RpcCallError(file.message, file.code);
      return file;
    }
    case 'drawing.save':
    case 'drawing.importExcalidraw': {
      if (tooLarge) throw new RpcCallError('Nothing was written', 'drawing_too_large');
      const importing = method === 'drawing.importExcalidraw';
      let path = importing ? 'assets/plan.svg' : (params.path as string);
      while (importing && disk.has(path)) path = path.replace('.svg', ' 2.svg');
      const there = disk.get(path);
      if (there && 'code' in there) throw new RpcCallError('Nothing was written', 'drawing_unreadable');
      if (importing) {
        const source = disk.get(params.sourcePath as string);
        if (source && 'code' in source) throw new RpcCallError(source.message, source.code);
      }
      const elements = (params.elements as DrawingElementDto[] | undefined) ?? [rect('plan')];
      disk.set(path, { ...scene(path, []), elements });
      saves.push(path);
      return { path, sizeBytes: 1, elementCount: elements.length };
    }
    default:
      return undefined;
  }
}

function MountedBoard() {
  const open = useAppStore((s) => s.drawingBoardOpen);
  return open ? <DrawingBoardModal /> : null;
}

async function settle() {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
}

async function openBoard(options: { path?: string; insertIntoPageId?: string | null }) {
  act(() => useAppStore.getState().openDrawingBoard(options));
  await settle();
}

function closeByOverlay() {
  act(() => useAppStore.getState().setPaletteOpen(true));
  act(() => useAppStore.getState().setPaletteOpen(false));
}

function elementIds(): string[] {
  return [
    ...screen.getByTestId('drawing-svg-canvas').querySelectorAll<SVGElement>('[data-element-id]'),
  ].map((el) => el.dataset.elementId ?? '');
}

function drawStroke(on = 'drawing-svg-canvas') {
  fireEvent.click(screen.getByTestId('drawing-tool-freedraw'));
  const canvas = screen.getByTestId(on);
  for (const [type, at] of [
    ['pointerdown', 30],
    ['pointermove', 80],
    ['pointermove', 130],
    ['pointerup', 130],
  ] as const) {
    const e = new MouseEvent(type, { bubbles: true, clientX: at, clientY: at });
    Object.defineProperty(e, 'pointerType', { value: 'mouse' });
    Object.defineProperty(e, 'pressure', { value: 0.5 });
    fireEvent(canvas, e);
  }
}

async function click(testId: string) {
  fireEvent.click(screen.getByTestId(testId));
  await settle();
}

const fileName = () => screen.getByTestId<HTMLInputElement>('drawing-filename-input').value;
const fileError = () => screen.queryByTestId('drawing-file-error')?.textContent ?? null;

describe('A drawing file that cannot be read', () => {
  beforeEach(async () => {
    clearAllSessionDrafts();
    resetOverlayStackForTests();
    disk = new Map();
    saves = [];
    heldRead = null;
    tooLarge = false;
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    const call = client.call.bind(client) as (m: string, p: unknown) => Promise<unknown>;
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
      if (method === 'drawing.read') await heldRead;
      return answer(method, (params ?? {}) as Record<string, unknown>) ?? call(method, params);
    }) as typeof client.call);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    render(<MountedBoard />);
  });

  afterEach(() => {
    cleanup();
    useAppStore.getState().dispose();
    clearAllSessionDrafts();
    resetOverlayStackForTests();
    vi.restoreAllMocks();
  });

  it.each<[string, Broken, string]>([
    ['damaged or cut off', DAMAGED, 'The file is damaged or cut off.'],
    ['a picture', { code: 'not_a_drawing', message: 'x' }, 'It holds no drawing that can be edited.'],
    ['too large', { code: 'drawing_too_large', message: 'x' }, 'this one is larger'],
    ['outside assets/', { code: 'invalid_params', message: 'x' }, 'opens SVG files from the “assets” folder'],
    ['not given by the disk', { code: 'io_error', message: 'EACCES: Żółw' }, 'could not be read: EACCES: Żółw'],
  ])('%s: says so, and a stroke is saved as a new drawing', async (_what, broken, reason) => {
    disk.set(FILE, broken);
    await openBoard({ path: FILE });

    expect(screen.getByRole('alert')).toBe(screen.getByTestId('drawing-file-error'));
    expect(fileError()).toContain('Could not open “Żółw.svg”.');
    expect(fileError()).toContain(reason);
    expect(fileError()).toContain('What you draw here is saved as a new drawing.');
    expect(fileName()).toMatch(/^assets\/drawing-\d+\.svg$/);

    drawStroke();
    await click('drawing-save-btn');
    expect(saves).toEqual([expect.stringMatching(/^assets\/drawing-\d+\.svg$/)]);
    expect(disk.get(FILE)).toBe(broken);
    expect(fileError()).toBeNull();
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
  });

  it('a file that is missing is a new drawing under its own name', async () => {
    await openBoard({ path: FILE });
    expect(fileError()).toBeNull();
    expect(fileName()).toBe(FILE);
    drawStroke();
    await click('drawing-save-btn');
    expect(saves).toEqual([FILE]);
  });

  it('typing the name of such a file does not replace it: the board says why and keeps the work', async () => {
    disk.set(FILE, DAMAGED);
    await openBoard({ insertIntoPageId: null });
    drawStroke();
    fireEvent.change(screen.getByTestId('drawing-filename-input'), { target: { value: FILE } });
    await click('drawing-save-btn');
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Could not save the drawing: The “assets” folder already has a file with this name that cannot be read as a drawing',
    );
    expect(elementIds()).toHaveLength(1);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    expect(saves).toEqual([]);
  });

  it('strokes drawn over it are a draft that comes back, also when the file is whole again', async () => {
    disk.set(FILE, DAMAGED);
    await openBoard({ path: FILE });
    drawStroke();
    const drawn = elementIds();
    const name = fileName();
    closeByOverlay();

    await openBoard({ path: FILE });
    expect(elementIds()).toEqual(drawn);
    expect(fileName()).toBe(name);
    expect(fileError()).toContain('damaged');
    closeByOverlay();

    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE });
    expect(elementIds()).toEqual(drawn);
    expect(fileName()).toBe(name);
    expect(fileError()).toBeNull();
    await click('drawing-save-btn');
    expect(saves).toEqual([name]);
  });

  it('a draft of a file damaged since keeps all of it, and is unsaved work for a new file', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE });
    expect(elementIds()).toEqual(['stary']);
    drawStroke();
    const work = elementIds();
    closeByOverlay();

    disk.set(FILE, DAMAGED);
    await openBoard({ path: FILE });
    expect(elementIds()).toEqual(work);
    expect(fileError()).toContain('damaged');
    expect(screen.queryByTestId('drawing-stash-disk-changed')).toBeNull();
    // Back to what the file held: the board is the only place that still has it.
    await click('drawing-undo-btn');
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    await click('drawing-save-btn');
    expect(saves).toEqual([expect.stringMatching(/^assets\/drawing-\d+\.svg$/)]);
    expect(disk.get(FILE)).toBe(DAMAGED);
    expect(listDrawingDrafts(useAppStore.getState().vaultPath)).toEqual([]);
  });

  it('strokes drawn before the read answers stay', async () => {
    disk.set(FILE, DAMAGED);
    let refuse = () => {};
    heldRead = new Promise((resolve) => {
      refuse = resolve;
    });
    await openBoard({ path: FILE });
    drawStroke();
    refuse();
    await settle();
    expect(elementIds()).toHaveLength(1);
    expect(fileError()).toContain('damaged');
    expect(fileName()).not.toBe(FILE);
  });

  it.each<[string, FileOnDisk | null, string]>([
    ['damaged', DAMAGED, 'Could not open “Ogród.svg”. The file is damaged or cut off.'],
    ['gone since the list', null, 'Could not open “Ogród.svg”. The file is no longer in the notebook.'],
  ])('picked in the library and %s: the reason is shown and the board stays', async (_what, file, text) => {
    disk.set(FILE, scene(FILE, ['stary']));
    disk.set(OTHER, DAMAGED);
    await openBoard({ path: FILE });
    if (file) disk.set(OTHER, file);
    else disk.delete(OTHER);
    await click('drawing-load-svg-1');
    expect(fileError()).toBe(text);
    expect(elementIds()).toEqual(['stary']);
    expect(fileName()).toBe(FILE);

    // The next drawing picked takes the message away.
    await click('drawing-load-svg-0');
    expect(fileError()).toBeNull();
  });

  it('an import that fails says why, and one whose name is taken opens the drawing it made', async () => {
    disk.set(PLAN, DAMAGED);
    await openBoard({ insertIntoPageId: null });
    await click('drawing-import-excalidraw-0');
    expect(fileError()).toBe('Could not import “plan.excalidraw”. The file is damaged or cut off.');

    disk.set(PLAN, scene(PLAN, ['plan']));
    disk.set('assets/plan.svg', DAMAGED);
    await click('drawing-import-excalidraw-0');
    expect(disk.get('assets/plan.svg')).toBe(DAMAGED);
    expect(fileError()).toBeNull();
    expect(elementIds()).toEqual(['plan']);
    expect(fileName()).toBe('assets/plan 2.svg');
  });

  it('on a computer the message shows the file in its folder, by its full path', async () => {
    const invoke = vi.fn((_cmd: string, _args?: unknown) => Promise.resolve(null));
    const tauri = window as unknown as { __TAURI_INTERNALS__?: unknown };
    disk.set(FILE, DAMAGED);
    await openBoard({ path: FILE });
    expect(screen.queryByTestId('drawing-file-reveal')).toBeNull();
    closeByOverlay();
    tauri.__TAURI_INTERNALS__ = { invoke };
    try {
      useAppStore.setState({ platform: 'linux', vaultPath: '/dom/Notatki' });
      await openBoard({ path: FILE });
      await click('drawing-file-reveal');
      expect(invoke).toHaveBeenCalledWith(
        'plugin:opener|reveal_item_in_dir',
        { paths: [`/dom/Notatki/${FILE}`] },
        undefined,
      );
    } finally {
      delete tauri.__TAURI_INTERNALS__;
    }
  });

  it('a link out of the notebook offers no folder to show', async () => {
    const invoke = vi.fn((_cmd: string, _args?: unknown) => Promise.resolve(null));
    const tauri = window as unknown as { __TAURI_INTERNALS__?: unknown };
    tauri.__TAURI_INTERNALS__ = { invoke };
    try {
      useAppStore.setState({ platform: 'linux', vaultPath: '/dom/Notatki' });
      disk.set('../../outside.svg', { code: 'invalid_params', message: 'Drawing path cannot be empty' });
      await act(async () => {
        await useAppStore.getState().followLink('../../outside.svg');
      });
      await settle();
      expect(fileError()).toContain('Could not open “outside.svg”.');
      expect(screen.queryByTestId('drawing-file-reveal')).toBeNull();
      expect(invoke.mock.calls.filter(([cmd]) => cmd.startsWith('plugin:opener'))).toEqual([]);
    } finally {
      delete tauri.__TAURI_INTERNALS__;
    }
  });

  it('the message about a file picked stays when Discard loads the board’s own file again', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    disk.set(OTHER, DAMAGED);
    await openBoard({ path: FILE });
    drawStroke();
    await click('drawing-load-svg-1');
    await click('drawing-discard-btn');
    expect(elementIds()).toEqual(['stary']);
    expect(fileError()).toBe('Could not open “Ogród.svg”. The file is damaged or cut off.');
  });

  it('a drawing too large to be opened again is not saved, and the reason is in the user’s language', async () => {
    await openBoard({ insertIntoPageId: null });
    drawStroke();
    tooLarge = true;
    await click('drawing-save-btn');
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Could not save the drawing: A drawing can take up to 16 MB, and this one is larger.',
    );
  });

  it('the sketch board says that it did not replace such a file', async () => {
    disk.set(FILE, DAMAGED);
    render(<DrawingBoard />);
    drawStroke('drawing-svg');
    fireEvent.change(screen.getByTestId('drawing-sketch-path-input'), { target: { value: FILE } });
    await click('drawing-sketch-save-btn');
    expect(useAppStore.getState().toasts.map((toast) => [toast.tone, toast.message])).toEqual([
      ['danger', expect.stringContaining('already has a file with this name')],
    ]);
    expect(disk.get(FILE)).toBe(DAMAGED);
  });
});
