import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { translate } from '@/i18n';
import type { DrawingElementDto, DrawingSceneDto } from '@/rpc';
import { BrulionClient, createMockTransport, RpcCallError } from '@/rpc';
import { DrawingBoardModal } from '@/shell/DrawingBoardModal';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { clearAllSessionDrafts, listDrawingDrafts } from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';
import { drawingFile, refuseReplacing } from '@/test/drawingFiles';
import { DrawingBoard } from '@/views/DrawingBoard';

const FILE = 'assets/Żółw.svg';
const OTHER = 'assets/Ogród.svg';
const COPY = 'assets/Żółw 2.svg';
const PLAN = 'Szkice/plan.excalidraw';

/** What the shell answers when the file is there and cannot be read (`read_drawing_at`). */
type Broken = { code: string; message: string };
type FileOnDisk = DrawingSceneDto | Broken;

const DAMAGED: Broken = { code: 'drawing_damaged', message: 'damaged' };

/** The files of the notebook, and the shell's rules for them (tests/unreadable_drawing.rs). */
let disk: Map<string, FileOnDisk>;
let saves: string[];
/** What was sent with every `drawing.save`. */
let sent: Array<Record<string, unknown>>;
/** The drawings put into a note. */
let embeds: string[];
/** The note cannot take the drawing, which is saved all the same. */
let insertError: string | undefined;
/** Keeps `drawing.read` waiting. */
let heldRead: Promise<void> | null;
/** Keeps the answer of `drawing.save` on its way; the shell has written the file. */
let heldSave: Promise<void> | null;
/** The next call of this method fails. */
let failing: string | null;
/** The shell no longer has the version a drawing was made from. */
let baseGone: boolean;
/** The drawing saved would take over 16 MB. */
let tooLarge: boolean;
/** A file in the oldest form of the Excalidraw plugin. */
let readOnly: string | null;
/** A path outside the notebook. */
let misplaced: string | null;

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

function sceneOf(path: string, elements: DrawingElementDto[]): DrawingSceneDto {
  return drawingFile({ path, width: 800, height: 480, darkBacking: false, elements });
}

const scene = (path: string, ids: string[]) => sceneOf(path, ids.map(rect));

function answer(method: string, params: Record<string, unknown>): unknown {
  switch (method) {
    case 'drawing.list':
      return {
        drawings: [...disk.keys()].map((path) => ({
          path,
          name: path.split('/').pop() ?? path,
          isExcalidraw: path.endsWith('.excalidraw') || path.endsWith('.excalidraw.md'),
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
      if (params.path && params.path === misplaced) {
        throw new RpcCallError('Nothing was written', 'drawing_misplaced');
      }
      if (tooLarge) throw new RpcCallError('Nothing was written', 'drawing_too_large');
      const importing = method === 'drawing.importExcalidraw';
      let path = importing ? 'assets/plan.svg' : (params.path as string);
      while (importing && disk.has(path)) path = path.replace('.svg', ' 2.svg');
      const there = disk.get(path);
      if (there && 'code' in there) throw new RpcCallError('Nothing was written', 'drawing_unreadable');
      refuseReplacing(there, params);
      if (path === readOnly) throw new RpcCallError('Nothing was written', 'drawing_read_only');
      if (!there && params.expectedHash && baseGone) {
        throw new RpcCallError('Nothing was written', 'drawing_base_unknown');
      }
      if (importing) {
        const source = disk.get(params.sourcePath as string);
        if (source && 'code' in source) throw new RpcCallError(source.message, source.code);
      }
      const elements = (params.elements as DrawingElementDto[] | undefined) ?? [rect('plan')];
      const saved = sceneOf(path, elements);
      disk.set(path, saved);
      saves.push(path);
      if (params.insertIntoPageId) embeds.push(path);
      return { path, sizeBytes: 1, elementCount: elements.length, hash: saved.hash, insertError };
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
const nameIt = (path: string) =>
  fireEvent.change(screen.getByTestId('drawing-filename-input'), { target: { value: path } });
const strokesIn = (path: string) => {
  const file = disk.get(path);
  return file && 'elements' in file ? file.elements.map((el) => el.id) : null;
};
const unsaved = () => screen.queryByTestId('drawing-unsaved-badge') !== null;
const fileError = () => screen.queryByTestId('drawing-file-error')?.textContent ?? null;

describe('A drawing file the board does not replace', () => {
  beforeEach(async () => {
    clearAllSessionDrafts();
    resetOverlayStackForTests();
    disk = new Map();
    saves = [];
    sent = [];
    embeds = [];
    insertError = undefined;
    heldRead = null;
    heldSave = null;
    failing = null;
    baseGone = false;
    tooLarge = false;
    readOnly = null;
    misplaced = null;
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    const call = client.call.bind(client) as (m: string, p: unknown) => Promise<unknown>;
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
      if (method === failing) {
        failing = null;
        throw new RpcCallError('The notebook is locked', 'locked');
      }
      if (method === 'drawing.read') await heldRead;
      if (method !== 'drawing.save') {
        return answer(method, (params ?? {}) as Record<string, unknown>) ?? call(method, params);
      }
      sent.push(params as Record<string, unknown>);
      const [done] = await Promise.allSettled([(async () => answer(method, params as never))()]);
      await heldSave;
      if (done.status === 'rejected') throw done.reason;
      return done.value;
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
      'Could not save the drawing: The notebook already has a file with this name that cannot be read as a drawing',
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

  it('a draft keeps the name and the format chosen for it when its own file is damaged since', async () => {
    const own = 'Szkice/Żółw.excalidraw.md';
    disk.set(own, scene(own, ['stary']));
    const format = () =>
      ['svg', 'excalidraw'].filter(
        (name) => screen.getByTestId(`drawing-format-${name}`).getAttribute('aria-selected') === 'true',
      );
    await openBoard({ path: own });
    drawStroke();
    nameIt('Szkice/Kopia.excalidraw.md');
    closeByOverlay();
    disk.set(own, DAMAGED);
    await openBoard({ path: own });
    expect(fileError()).toContain('damaged');
    expect([fileName(), format()]).toEqual(['Szkice/Kopia.excalidraw.md', ['excalidraw']]);

    // Under the name of the damaged file it is a new drawing.
    nameIt(own);
    closeByOverlay();
    await openBoard({ path: own });
    expect([fileName(), format()]).toEqual([expect.stringMatching(/^assets\/drawing-\d+\.svg$/), ['svg']]);
    await click('drawing-format-excalidraw');
    nameIt('Szkice/Kopia.excalidraw.md');
    await click('drawing-save-btn');
    expect(sent).toMatchObject([{ path: 'Szkice/Kopia.excalidraw.md', onlyNew: true }]);
    expect(disk.get(own)).toBe(DAMAGED);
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

  it('one changed since it was opened: the board says so, and both drawings are kept under two names', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE, insertIntoPageId: 'Ogród.md' });
    drawStroke();
    const mine = elementIds();
    const theirs = scene(FILE, ['stary', 'z tabletu']);
    disk.set(FILE, theirs);

    await click('drawing-save-btn');
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Could not save the drawing: The file changed since you opened it, so it was not replaced. Save your drawing under another name.',
    );
    expect(elementIds()).toEqual(mine);
    expect(unsaved()).toBe(true);
    expect([saves, embeds]).toEqual([[], []]);

    // A name that is taken is no way to replace a drawing either.
    disk.set(OTHER, scene(OTHER, ['ogród']));
    nameIt(OTHER);
    await click('drawing-save-btn');
    expect(screen.getByRole('alert')).toHaveTextContent(
      'The notebook already has a file with this name, so it was not replaced. Choose another name.',
    );

    nameIt(COPY);
    await click('drawing-save-btn');
    expect(screen.queryByRole('alert')).toBeNull();
    expect(unsaved()).toBe(false);
    expect([saves, embeds]).toEqual([[COPY], [COPY]]);
    expect(disk.get(FILE)).toBe(theirs);
    expect(strokesIn(OTHER)).toEqual(['ogród']);
    expect(strokesIn(COPY)).toEqual(mine);
  });

  it('a drawing nobody else changed is saved again and again, its name typed in either normal form', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE });
    for (const name of [FILE, FILE.normalize('NFD'), FILE]) {
      drawStroke();
      nameIt(name);
      await click('drawing-save-btn');
      expect(screen.queryByRole('alert')).toBeNull();
      expect(strokesIn(FILE)).toEqual(elementIds());
    }
    expect(saves).toEqual([FILE, FILE, FILE]);
  });

  it('a file whose name ends in .SVG is saved in place', async () => {
    const upper = 'assets/Żółw.SVG';
    disk.set(upper, scene(upper, ['stary']));
    await openBoard({ path: upper });
    drawStroke();
    await click('drawing-save-btn');
    expect(saves).toEqual([upper]);
  });

  it.each([PLAN, 'Żółw.excalidraw.md', 'assets/Żółw.Excalidraw.md'])(
    '%s goes back into its own file',
    async (path) => {
      disk.set(path, scene(path, ['stary']));
      await openBoard({ path, insertIntoPageId: null });
      expect(fileName()).toBe(path);
      expect(screen.getByTestId('drawing-format-excalidraw')).toHaveAttribute('aria-selected', 'true');
      drawStroke();
      await click('drawing-save-btn');
      expect(screen.queryByRole('alert')).toBeNull();
      expect(sent).toEqual([expect.objectContaining({ path, expectedHash: scene(path, ['stary']).hash })]);
      expect(sent[0]).not.toHaveProperty('onlyNew');
      expect(strokesIn(path)).toEqual(elementIds());

      // As an SVG it is a new file with what it was made from; and its own format is its own file.
      await click('drawing-format-svg');
      const svg = `assets/${path.replace('assets/', '').replace(/\.excalidraw(\.md)?$/i, '')}.svg`;
      expect(fileName()).toBe(svg);
      await click('drawing-format-excalidraw');
      expect(fileName()).toBe(path);
      await click('drawing-format-svg');
      const { hash } = disk.get(path) as DrawingSceneDto;
      await click('drawing-save-btn');
      expect(sent[1]).toMatchObject({ path: svg, onlyNew: true, expectedHash: hash });
      expect(saves).toEqual([path, svg]);
    },
  );

  it('a new drawing is saved in the format chosen, on the board and in the sketch', async () => {
    await openBoard({ insertIntoPageId: 'Ogród.md' });
    drawStroke();
    nameIt('assets/Żółw.svg');
    await click('drawing-format-excalidraw');
    expect(fileName()).toBe('assets/Żółw.excalidraw.md');
    await click('drawing-save-btn');
    // (A note shows such a file as a card with the plugin's text: it goes in only when ticked.)
    expect([saves, embeds]).toEqual([['assets/Żółw.excalidraw.md'], []]);
    expect(fileName()).toBe('assets/Żółw.excalidraw.md');
    cleanup();

    render(<DrawingBoard />);
    drawStroke('drawing-svg');
    await click('drawing-sketch-format-excalidraw');
    const sketch = screen.getByTestId<HTMLInputElement>('drawing-sketch-path-input');
    expect(sketch.value).toMatch(/^assets\/sketch-\d+\.excalidraw\.md$/);
    fireEvent.change(sketch, { target: { value: 'Szkice/Łąka.excalidraw' } });
    await click('drawing-sketch-save-btn');
    expect(saves.at(-1)).toBe('Szkice/Łąka.excalidraw');
  });

  it('an SVG goes into the note unasked, an Excalidraw note when it is ticked', async () => {
    const tick = () => screen.getByTestId<HTMLInputElement>('drawing-insert-checkbox');
    disk.set(PLAN, scene(PLAN, ['stary']));
    await openBoard({ path: PLAN, insertIntoPageId: 'Ogród.md' });
    expect(tick().checked).toBe(false);
    closeByOverlay();

    await openBoard({ insertIntoPageId: 'Ogród.md' });
    expect(tick().checked).toBe(true);
    await click('drawing-format-excalidraw');
    expect(tick().checked).toBe(false);
    await click('drawing-format-svg');
    expect(tick().checked).toBe(true);
    // Put aside untouched, the tick goes on following the format.
    drawStroke();
    closeByOverlay();
    await openBoard({ insertIntoPageId: 'Ogród.md' });
    await click('drawing-format-excalidraw');
    expect(tick().checked).toBe(false);
    // What the user ticks stays, whatever the format.
    await click('drawing-insert-checkbox');
    await click('drawing-format-svg');
    await click('drawing-format-excalidraw');
    expect(tick().checked).toBe(true);
    closeByOverlay();
    await openBoard({ insertIntoPageId: 'Ogród.md' });
    expect(tick().checked).toBe(true);
    nameIt('Szkice/Żółw');
    await click('drawing-save-btn');
    expect(embeds).toEqual(['Szkice/Żółw.excalidraw.md']);
  });

  it('a path the notebook does not take is refused with a reason in the language of the app', async () => {
    await openBoard({ insertIntoPageId: null });
    drawStroke();
    await click('drawing-format-excalidraw');
    nameIt('../Żółw');
    misplaced = '../Żółw.excalidraw.md';
    await click('drawing-save-btn');
    expect(screen.getByRole('alert')).toHaveTextContent(
      'This path leads out of the notebook, or a name in it starts with a dot. Type another one, with “/” between folders.',
    );
    expect([saves, unsaved()]).toEqual([[], true]);
  });

  it('a file of the plugin that is only read is not saved into, and the board says how to go on', async () => {
    const path = 'Szkice/Stary żółw.excalidraw.md';
    disk.set(path, scene(path, ['stary']));
    await openBoard({ path, insertIntoPageId: null });
    drawStroke();
    readOnly = path;
    await click('drawing-save-btn');
    expect(screen.getByRole('alert')).toHaveTextContent(
      'The file is in the oldest format of the Excalidraw plugin, which Brulion can only read. Save your drawing under another name.',
    );
    expect(unsaved()).toBe(true);
    nameIt('Szkice/Nowy żółw.excalidraw.md');
    await click('drawing-save-btn');
    expect(saves).toEqual(['Szkice/Nowy żółw.excalidraw.md']);
  });

  it('a save before the file was read does not replace it with the strokes alone', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    let answerRead = () => {};
    heldRead = new Promise((resolve) => {
      answerRead = resolve;
    });
    await openBoard({ path: FILE });
    drawStroke();
    expect(screen.getByTestId('drawing-save-btn')).toBeDisabled();
    await click('drawing-save-btn');
    expect(sent).toEqual([]);
    expect(saves).toEqual([]);
    expect(screen.queryByRole('alert')).toBeNull();
    answerRead();
    await settle();
    expect(screen.getByTestId('drawing-save-btn')).toBeEnabled();
    await click('drawing-save-btn');
    expect(screen.queryByRole('alert')).toBeNull();
    expect(strokesIn(FILE)).toEqual(['stary', expect.any(String)]);
  });

  it('the draft belongs to the file it was saved to: the old drawing opens as it is', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE });
    drawStroke();
    nameIt(COPY);
    await click('drawing-save-btn');
    expect(saves).toEqual([COPY]);
    drawStroke();
    const mine = elementIds();
    closeByOverlay();
    expect(listDrawingDrafts(useAppStore.getState().vaultPath)).toMatchObject([
      { activeDrawingPath: COPY, diskPath: COPY },
    ]);

    await openBoard({ path: FILE });
    expect(elementIds()).toEqual(['stary']);
    expect(fileName()).toBe(FILE);
    expect(screen.getByTestId('drawing-stash-restore')).toHaveTextContent('Żółw 2.svg');
    closeByOverlay();

    await openBoard({ path: COPY });
    expect(elementIds()).toEqual(mine);
    expect(fileName()).toBe(COPY);
    expect(screen.queryByTestId('drawing-stash-disk-changed')).toBeNull();
  });

  it('strokes discarded after a save under another name leave the board on the new file', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    disk.set(OTHER, DAMAGED);
    await openBoard({ path: FILE });
    drawStroke();
    nameIt(COPY);
    await click('drawing-save-btn');
    drawStroke();
    await click('drawing-load-svg-1');
    await click('drawing-discard-btn');
    expect(fileError()).toContain('Could not open “Ogród.svg”.');
    expect(fileName()).toBe(COPY);
    expect(elementIds()).toHaveLength(2);
    expect(elementIds()).toEqual(strokesIn(COPY));
  });

  it('the draft belongs to the file it was saved to, also when that save answers after the board closed', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE });
    drawStroke();
    nameIt(COPY);
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    drawStroke();
    const mine = elementIds();
    closeByOverlay();
    await settle();
    expect(saves).toEqual([COPY]);

    await openBoard({ path: FILE });
    expect(elementIds()).toEqual(['stary']);
    closeByOverlay();
    await openBoard({ path: COPY });
    expect(elementIds()).toEqual(mine);
    await click('drawing-save-btn');
    expect(strokesIn(COPY)).toEqual(mine);
  });

  it.each([
    ['another name', () => nameIt(COPY), COPY, 'svg'],
    ['another format', () => click('drawing-format-excalidraw'), 'assets/Żółw.excalidraw.md', 'excalidraw'],
  ])(
    '%s chosen while the drawing is saved stays, on the board and in its draft',
    async (_what, choose, path, format) => {
      for (const isPutAside of [false, true]) {
        disk = new Map([[FILE, scene(FILE, ['stary'])]]);
        saves = [];
        await openBoard({ path: FILE });
        drawStroke();
        let answerSave = () => {};
        heldSave = new Promise((resolve) => (answerSave = resolve));
        await click('drawing-save-btn');
        await choose();
        drawStroke();
        const mine = elementIds();
        if (isPutAside) closeByOverlay();
        answerSave();
        await settle();
        if (isPutAside) await openBoard({ path: FILE });
        expect(fileName()).toBe(path);
        expect(screen.getByTestId(`drawing-format-${format}`)).toHaveAttribute('aria-selected', 'true');
        await click('drawing-save-btn');
        expect(saves).toEqual([FILE, path]);
        expect(strokesIn(path)).toEqual(mine);
        closeByOverlay();
      }
    },
  );

  it('a draft brought back over a changed file does not replace it either', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE });
    drawStroke();
    const mine = elementIds();
    closeByOverlay();
    const theirs = scene(FILE, ['stary', 'z tabletu']);
    disk.set(FILE, theirs);

    await openBoard({ path: FILE });
    expect(elementIds()).toEqual(['stary', 'z tabletu']);
    await click('drawing-stash-disk-changed');
    expect(elementIds()).toEqual(mine);
    await click('drawing-save-btn');
    expect(screen.getByRole('alert')).toHaveTextContent('The file changed since you opened it');
    expect(disk.get(FILE)).toBe(theirs);

    // Put aside and opened again, it still is work made from the old version.
    closeByOverlay();
    await openBoard({ path: FILE });
    expect(elementIds()).toEqual(mine);
    await click('drawing-save-btn');
    expect(disk.get(FILE)).toBe(theirs);
    nameIt(COPY);
    await click('drawing-save-btn');
    expect(strokesIn(COPY)).toEqual(mine);
  });

  it('a new file says which version it was made from, for what the board does not show', async () => {
    const opened = scene(FILE, ['stary']);
    disk.set(FILE, opened);
    await openBoard({ path: FILE });
    drawStroke();
    disk.set(FILE, scene(FILE, ['stary', 'z tabletu']));
    await click('drawing-save-btn');
    nameIt(COPY);
    await click('drawing-save-btn');
    expect(saves).toEqual([COPY]);
    expect(sent[1]).toMatchObject({ path: COPY, onlyNew: true, expectedHash: opened.hash });
  });

  it('when that version is gone the board says what is lost, and saves without it when asked again', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE });
    drawStroke();
    const mine = elementIds();
    nameIt(COPY);
    baseGone = true;
    await click('drawing-save-btn');
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Could not save the drawing: The version you opened can no longer be read. Its pictures and frames would be lost, and in an Excalidraw note also the text and links around the drawing. Save again to save the drawing without them.',
    );
    // What only a plugin's file has is named in every language.
    expect(translate('pl', 'drawingReasonBaseGone')).toContain('w notatce Excalidraw także tekst i linki');
    expect(translate('de', 'drawingReasonBaseGone')).toContain('in einer Excalidraw-Notiz auch Text und Links');
    expect(saves).toEqual([]);
    expect(unsaved()).toBe(true);

    await click('drawing-save-btn');
    expect(screen.queryByRole('alert')).toBeNull();
    expect(strokesIn(COPY)).toEqual(mine);
    // The old file is not the board's to replace after that.
    expect(strokesIn(FILE)).toEqual(['stary']);
  });

  it.each([
    ['a new drawing', { insertIntoPageId: 'Ogród.md' }],
    ['a drawing opened', { path: FILE }],
  ])('%s is saved, whatever comes of the lists read after it', async (_what, options) => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard(options);
    const file = fileName();
    for (const lists of ['tree.list', 'drawing.list']) {
      drawStroke();
      failing = lists;
      await click('drawing-save-btn');
      expect(screen.queryByRole('alert')).toBeNull();
      expect(unsaved()).toBe(false);
      expect(strokesIn(file)).toEqual(elementIds());
    }
    expect(saves).toEqual([file, file]);
    const tones = useAppStore.getState().toasts.map((toast) => toast.tone);
    expect(new Set(tones)).toEqual(new Set(['success']));
  });

  it.each([
    ['a new drawing', { insertIntoPageId: 'Ogród.md' }],
    ['a drawing opened', { path: FILE }],
  ])('%s put aside and opened again while it is saved takes the answer', async (_what, options) => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard(options);
    const file = fileName();
    drawStroke();
    let answerSave = () => {};
    heldSave = new Promise((resolve) => {
      answerSave = resolve;
    });
    await click('drawing-save-btn');
    closeByOverlay();
    await openBoard(options);
    // What the file holds by now is this board's own save, no change made elsewhere.
    expect(screen.queryByTestId('drawing-stash-disk-changed')).toBeNull();
    expect(screen.getByTestId('drawing-save-btn')).toBeDisabled();
    drawStroke();
    const mine = elementIds();
    answerSave();
    heldSave = null;
    await settle();
    expect(unsaved()).toBe(true);
    expect(fileName()).toBe(file);

    await click('drawing-save-btn');
    expect(screen.queryByRole('alert')).toBeNull();
    expect(unsaved()).toBe(false);
    expect(saves).toEqual([file, file]);
    expect(strokesIn(file)).toEqual(mine);
  });

  it('a save refused after its board was put aside is told: on the board opened again, else in a message', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    const theirs = scene(FILE, ['stary', 'z tabletu']);
    for (const openAgain of [true, false]) {
      disk.set(FILE, scene(FILE, ['stary']));
      await openBoard({ path: FILE });
      drawStroke();
      const mine = elementIds();
      disk.set(FILE, theirs);
      let answerSave = () => {};
      heldSave = new Promise((resolve) => {
        answerSave = resolve;
      });
      await click('drawing-save-btn');
      closeByOverlay();
      if (openAgain) await openBoard({ path: FILE });
      answerSave();
      heldSave = null;
      await settle();
      const toasts = useAppStore.getState().toasts.map((toast) => [toast.tone, toast.message]);
      const reason = expect.stringContaining('The file changed since you opened it');
      if (openAgain) {
        expect(screen.getByRole('alert').textContent).toEqual(reason);
        expect(elementIds()).toEqual(mine);
        expect(toasts).toEqual([]);
        act(() => useAppStore.getState().closeDrawingBoard());
        clearAllSessionDrafts();
      } else {
        expect(toasts).toEqual([['danger', reason]]);
        expect(listDrawingDrafts(useAppStore.getState().vaultPath)).toHaveLength(1);
      }
    }
    expect(saves).toEqual([]);
    expect(disk.get(FILE)).toBe(theirs);
  });

  it.each([
    ['a drawing opened and saved under another name', { path: FILE }],
    ['a new drawing', { insertIntoPageId: 'Ogród.md' }],
  ])('%s is the one on the board after a lock and an unlock', async (_what, options) => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard(options);
    drawStroke();
    nameIt(COPY);
    await click('drawing-save-btn');
    const saved = elementIds();
    // The board itself does not start over: what was drawn can still be undone.
    expect(screen.getByTestId('drawing-undo-btn')).toBeEnabled();

    for (const answered of [true, false]) {
      let answerSave = () => {};
      if (!answered) {
        // The save answers while the board is hidden.
        nameIt(OTHER);
        heldSave = new Promise((resolve) => {
          answerSave = resolve;
        });
        await click('drawing-save-btn');
      }
      await act(async () => {
        await useAppStore.getState().lockVault();
      });
      expect(useAppStore.getState().drawingBoardOpen).toBe(false);
      answerSave();
      heldSave = null;
      await settle();
      await act(async () => {
        await useAppStore.getState().unlockVault('brulion');
      });
      await settle();
      const file = answered ? COPY : OTHER;
      expect(fileName()).toBe(file);
      expect(elementIds()).toEqual(expect.arrayContaining(saved));
      drawStroke();
      await click('drawing-save-btn');
      expect(screen.queryByRole('alert')).toBeNull();
      expect(strokesIn(file)).toEqual(elementIds());
      expect(saves.at(-1)).toBe(file);
    }
    expect(strokesIn(FILE)).toEqual(['stary']);
  });

  it('a save that answers while its board, back after an unlock, still reads the file leaves no empty board', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    await openBoard({ path: FILE });
    nameIt(COPY);
    let answerSave = () => {};
    let answerRead = () => {};
    heldSave = new Promise((resolve) => {
      answerSave = resolve;
    });
    await click('drawing-save-btn');
    await act(async () => {
      await useAppStore.getState().lockVault();
    });
    heldRead = new Promise((resolve) => {
      answerRead = resolve;
    });
    await act(async () => {
      await useAppStore.getState().unlockVault('brulion');
    });
    answerSave();
    await settle();
    answerRead();
    await settle();
    expect(elementIds()).toEqual(['stary']);
    expect(unsaved()).toBe(false);
    expect(fileName()).toBe(COPY);
  });

  it('sends an element nobody touched as it was read, and the groups made and undone on the board', async () => {
    const { opacity: _opaque, ...stroke } = { ...rect('zakreślacz'), kind: 'freedraw' as const };
    const [inner, whole] = ['mała', 'duża'];
    disk.set(
      FILE,
      sceneOf(FILE, [
        { ...stroke, highlighter: true, groupId: inner, groupIds: [inner, whole] },
        { ...rect('obok'), x: 216, groupId: inner, groupIds: [inner, whole] },
        { ...rect('osobno'), x: 416, groupId: 'inna', groupIds: ['inna'] },
      ]),
    );
    await openBoard({ path: FILE });
    const pick = (x: number, shiftKey = false) => {
      fireEvent.click(screen.getByTestId('drawing-tool-select'));
      for (const type of ['pointerdown', 'pointerup']) {
        const e = new MouseEvent(type, { bubbles: true, clientX: x, clientY: 40, shiftKey });
        fireEvent(screen.getByTestId('drawing-svg-canvas'), e);
      }
    };
    const saved = async () => {
      await click('drawing-save-btn');
      return sent.at(-1)!.elements as DrawingElementDto[];
    };
    pick(440);
    await click('drawing-ungroup-btn');
    let elements = await saved();
    expect(elements.map((el) => [el.id, el.groupId, el.groupIds])).toEqual([
      ['zakreślacz', inner, [inner, whole]],
      ['obok', inner, [inner, whole]],
      ['osobno', undefined, undefined],
    ]);
    // Without a word on it an element is opaque, a highlighter too.
    expect(elements[0]!.opacity).toBe(100);

    pick(240, true);
    await click('drawing-group-btn');
    elements = await saved();
    const made = elements[0]!.groupId;
    expect(made).toMatch(/^grp-/);
    for (const el of elements) expect([el.groupId, el.groupIds]).toEqual([made, [made]]);
  });

  it('shows and saves how an element is turned in radians, as its file has it', async () => {
    disk.set(FILE, sceneOf(FILE, [{ ...rect('obrócony'), rotation: Math.PI / 6 }]));
    await openBoard({ path: FILE });
    const canvas = screen.getByTestId('drawing-svg-canvas');
    const pointer = (on: Element, type: string, x: number, y: number, shiftKey = false) =>
      fireEvent(on, new MouseEvent(type, { bubbles: true, clientX: x, clientY: y, shiftKey }));
    expect(canvas.querySelector('[data-element-id="obrócony"]')).toHaveAttribute(
      'transform',
      'rotate(30.0 48.0 40.0)',
    );
    fireEvent.click(screen.getByTestId('drawing-tool-select'));
    pointer(canvas, 'pointerdown', 48, 40);
    pointer(canvas, 'pointerup', 48, 40);
    // A quarter turn about the centre (48, 40), from the corner of the paper.
    pointer(screen.getByTestId('drawing-handle-rotate'), 'pointerdown', 0, 0);
    pointer(canvas, 'pointermove', 88, -8);
    pointer(canvas, 'pointerup', 88, -8);
    await click('drawing-save-btn');
    const turned = () => (sent.at(-1)!.elements as DrawingElementDto[])[0]!.rotation;
    expect(turned()).toBeCloseTo(Math.PI / 6 + Math.PI / 2, 9);
    // With Shift in steps of 15 degrees.
    pointer(screen.getByTestId('drawing-handle-rotate'), 'pointerdown', 0, 0);
    pointer(canvas, 'pointermove', 90, -7, true);
    pointer(canvas, 'pointerup', 90, -7, true);
    await click('drawing-save-btn');
    expect(turned()).toBeCloseTo(Math.PI / 6 + Math.PI, 9);
  });

  it('two boards started in one second save two drawings', async () => {
    const names: string[] = [];
    for (let i = 0; i < 2; i += 1) {
      await openBoard({ insertIntoPageId: null });
      drawStroke();
      names.push(fileName());
      await click('drawing-save-btn');
      closeByOverlay();
    }
    expect(saves).toEqual(names);
    expect(new Set(names).size).toBe(2);
  });

  it('a note that could not take the drawing is told, and the drawing counts as saved', async () => {
    await openBoard({ insertIntoPageId: 'Ogród.md' });
    drawStroke();
    insertError = 'Ogród.md was not written';
    await click('drawing-save-btn');
    expect(unsaved()).toBe(false);
    expect(useAppStore.getState().toasts.map((toast) => [toast.tone, toast.message])).toEqual([
      ['warning', 'The drawing is saved, but was not put into the note: Ogród.md was not written'],
    ]);
    // Save again is the next try, and no conflict with the drawing just saved.
    insertError = undefined;
    await click('drawing-save-btn');
    expect(screen.queryByRole('alert')).toBeNull();
    expect(embeds).toHaveLength(2);
  });

  it('the sketch board replaces its own file only, and only as it left it', async () => {
    disk.set(FILE, scene(FILE, ['stary']));
    render(<DrawingBoard />);
    const nameSketch = (path: string) =>
      fireEvent.change(screen.getByTestId('drawing-sketch-path-input'), { target: { value: path } });
    const lastToast = () => useAppStore.getState().toasts.at(-1)?.message;
    drawStroke('drawing-svg');
    nameSketch(FILE);
    await click('drawing-sketch-save-btn');
    expect(lastToast()).toContain('already has a file with this name');
    nameSketch(COPY);
    await click('drawing-sketch-save-btn');
    await click('drawing-sketch-save-btn');
    expect(saves).toEqual([COPY, COPY]);

    const theirs = scene(COPY, ['z tabletu']);
    disk.set(COPY, theirs);
    await click('drawing-sketch-save-btn');
    expect(lastToast()).toContain('The file changed since you opened it');
    expect(disk.get(COPY)).toBe(theirs);
    nameSketch(OTHER);
    baseGone = true;
    await click('drawing-sketch-save-btn');
    expect(lastToast()).toContain('Save again to save the drawing without them.');
    await click('drawing-sketch-save-btn');
    expect(saves).toEqual([COPY, COPY, OTHER]);
    expect(strokesIn(FILE)).toEqual(['stary']);
  });

  it('names the notebook it was begun in and stays unsaved on other_vault (open or closed)', async () => {
    const home = useAppStore.getState().vaultPath;
    await openBoard({ insertIntoPageId: null });
    drawStroke();

    // Case A: backend refuses with other_vault while the board is still open.
    const client = useAppStore.getState().client!;
    const spy = vi.spyOn(client, 'call');
    const prevImpl = spy.getMockImplementation()! as (m: string, p: unknown) => Promise<unknown>;
    let arrive = () => {};
    heldSave = new Promise((resolve) => {
      arrive = resolve;
    });
    spy.mockImplementation((async (method: string, params: unknown) => {
      if (method === 'drawing.save') {
        sent.push(params as Record<string, unknown>);
        await heldSave;
        throw new RpcCallError(
          'The notebook this note is in is not open: nothing was written',
          'other_vault',
        );
      }
      return prevImpl(method, params);
    }) as typeof client.call);

    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    expect(sent.at(-1)).toMatchObject({ vaultPath: home });
    arrive();
    await settle();

    expect(unsaved()).toBe(true);
    expect(screen.getByRole('alert').textContent).toBe(
      'Could not save the drawing: The notebook it belongs to is not open, so nothing was written.',
    );
    expect(listDrawingDrafts(home)).toHaveLength(1);
    expect(useAppStore.getState().toasts.filter((toast) => toast.tone === 'success')).toEqual([]);

    // Case B: notebook switches while a save is on its way and board closes.
    heldSave = new Promise((resolve) => {
      arrive = resolve;
    });
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    expect(sent.at(-1)).toMatchObject({ vaultPath: home });
    act(() => useAppStore.setState({ vaultPath: '/other/notebook', drawingBoardOpen: false }));
    arrive();
    await settle();

    expect(listDrawingDrafts(home)).toHaveLength(1);
    expect(useAppStore.getState().toasts.at(-1)).toMatchObject({
      tone: 'danger',
      message:
        'Could not save the drawing: The notebook it belongs to is not open, so nothing was written.',
    });
    expect(useAppStore.getState().toasts.filter((toast) => toast.tone === 'success')).toEqual([]);
  });

  it('an import that fails while writing does not report that the file could not be read', async () => {
    const source = 'Szkice/Szkic żółć.excalidraw.md';
    disk.set(source, scene(source, ['plan']));
    await openBoard({ insertIntoPageId: null });

    const client = useAppStore.getState().client!;
    const spy = vi.spyOn(client, 'call');
    const prevImpl = spy.getMockImplementation()! as (m: string, p: unknown) => Promise<unknown>;
    spy.mockImplementation((async (method: string, params: unknown) => {
      if (method === 'drawing.importExcalidraw') {
        throw new RpcCallError('assets/Szkic żółć.svg was not written: ENOSPC', 'io_error');
      }
      return prevImpl(method, params);
    }) as typeof client.call);

    await click('drawing-import-excalidraw-0');
    expect(fileError()).toContain('Could not import “Szkic żółć.excalidraw.md”.');
    expect(fileError()).toContain('assets/Szkic żółć.svg was not written: ENOSPC');
    expect(fileError()).not.toContain('could not be read');
  });

  it('a damaged .excalidraw.md can be opened as a note from the drawing error banner', async () => {
    const damagedNote = 'Szkice/Notatka żółć.excalidraw.md';
    disk.set(damagedNote, DAMAGED);
    const client = useAppStore.getState().client!;
    const spy = vi.spyOn(client, 'call');
    const prevImpl = spy.getMockImplementation()! as (m: string, p: unknown) => Promise<unknown>;
    spy.mockImplementation((async (method: string, params: unknown) => {
      if (method === 'page.read' && (params as { pageId?: string }).pageId === damagedNote) {
        return {
          id: damagedNote,
          title: 'Notatka żółć.excalidraw',
          blocks: [{ id: 'b1', text: 'Notatka żółć', indent: 0, order: 0 }],
          properties: {},
          tags: [],
          backlinks: [],
          updatedAtMs: 1,
          hash: 'note-hash',
        };
      }
      return prevImpl(method, params);
    }) as typeof client.call);

    await act(async () => {
      await useAppStore.getState().openPage(damagedNote);
    });
    await settle();

    expect(useAppStore.getState().drawingBoardOpen).toBe(true);
    expect(fileError()).toContain('Could not open “Notatka żółć.excalidraw.md”.');
    const openNoteBtn = screen.getByTestId('drawing-file-open-note');
    expect(openNoteBtn).toBeInTheDocument();

    await click('drawing-file-open-note');
    expect(useAppStore.getState().drawingBoardOpen).toBe(false);
    expect(useAppStore.getState().activeDestination).toBe('page');
    expect(useAppStore.getState().activePageId).toBe(damagedNote);
    expect(useAppStore.getState().activePage?.blocks[0]?.text).toContain('Notatka żółć');

    // Damaged plain SVG and .excalidraw files do not offer "Open as note".
    disk.set(FILE, DAMAGED);
    await openBoard({ path: FILE });
    expect(screen.queryByTestId('drawing-file-open-note')).toBeNull();
    closeByOverlay();

    disk.set(PLAN, DAMAGED);
    await openBoard({ path: PLAN });
    expect(screen.queryByTestId('drawing-file-open-note')).toBeNull();
  });
});
