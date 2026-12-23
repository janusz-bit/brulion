import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DrawingElementDto, DrawingSceneDto } from '@/rpc';
import { BrulionClient, createMockTransport, RpcCallError } from '@/rpc';
import { DrawingBoardModal } from '@/shell/DrawingBoardModal';
import { drawingSaveError } from '@/shell/drawingErrors';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import {
  clearAllSessionDrafts,
  findDrawingDraftFor,
  listDrawingDrafts,
} from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';
import { DrawingBoard } from '@/views/DrawingBoard';

const OLD_PATH = 'assets/Żółw.svg';
const COPY_PATH = 'assets/Żółw-kopia.svg';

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

function scene(path: string, ids: string[], hash: string): DrawingSceneDto {
  return { path, width: 800, height: 480, darkBacking: false, elements: ids.map(rect), hash };
}

function hashOf(elements: readonly DrawingElementDto[]): string {
  const ids = elements.map((el) => el.id).join(',');
  return `hash-${ids}`;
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

async function openBoard(path: string) {
  act(() => useAppStore.getState().openDrawingBoard({ path, insertIntoPageId: null }));
  await settle();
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

function elementIds(): string[] {
  return [
    ...screen.getByTestId('drawing-svg-canvas').querySelectorAll<SVGElement>('[data-element-id]'),
  ].map((el) => el.dataset.elementId ?? '');
}

function closeByOverlay() {
  act(() => useAppStore.getState().setPaletteOpen(true));
  act(() => useAppStore.getState().setPaletteOpen(false));
}

describe('DrawingBoardModal — save conflict protection and Save As draft ownership', () => {
  let disk: Map<string, DrawingSceneDto>;
  let heldSave: { promise: Promise<void>; resolve: () => void } | null;
  let saveCalls: Array<{ path?: string; expectedHash?: string }>;

  beforeEach(async () => {
    clearAllSessionDrafts();
    resetOverlayStackForTests();
    disk = new Map();
    heldSave = null;
    saveCalls = [];
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    const origCall = client.call.bind(client) as (m: string, p: unknown) => Promise<unknown>;
    vi.spyOn(client, 'call').mockImplementation((async (method: string, params: unknown) => {
      const p = (params ?? {}) as Record<string, unknown>;
      if (method === 'drawing.read') {
        const found = disk.get(p.path as string);
        if (!found) throw new RpcCallError(`Drawing not found: ${String(p.path)}`, 'not_found');
        return found;
      }
      if (method === 'drawing.save') {
        const path = p.path as string;
        const expectedHash = p.expectedHash as string | undefined;
        saveCalls.push({ path, expectedHash });
        if (heldSave) await heldSave.promise;
        const existing = disk.get(path);
        if (expectedHash !== undefined) {
          if (expectedHash === '') {
            if (existing) throw new RpcCallError('exists', 'conflict');
          } else if (!existing || existing.hash !== expectedHash) {
            throw new RpcCallError('changed', 'conflict');
          }
        }
        const elements = (p.elements as DrawingElementDto[]) ?? [];
        const hash = hashOf(elements);
        disk.set(path, {
          path,
          width: (p.width as number) ?? 800,
          height: (p.height as number) ?? 480,
          darkBacking: Boolean(p.darkBacking),
          elements,
          hash,
        });
        return { path, sizeBytes: 1, elementCount: elements.length, hash };
      }
      return origCall(method, params);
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

  it('refuses to overwrite a drawing changed externally, shows conflict message, and allows Save As without losing either side', async () => {
    disk.set(OLD_PATH, scene(OLD_PATH, ['initial'], hashOf([rect('initial')])));
    await openBoard(OLD_PATH);
    expect(elementIds()).toEqual(['initial']);

    // Draw locally while another device replaces the file on disk.
    drawStroke();
    const myStrokeIds = elementIds();
    expect(myStrokeIds).toHaveLength(2);
    const external = scene(OLD_PATH, ['external-1', 'external-2'], 'hash-external');
    disk.set(OLD_PATH, external);

    // First save fails with conflict and keeps both the external file and local unsaved work.
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(saveCalls[0]).toEqual({ path: OLD_PATH, expectedHash: hashOf([rect('initial')]) });
    expect(screen.getByTestId('drawing-save-error')).toHaveTextContent(
      'Could not save the drawing: The file changed or already exists under this name, so it was not replaced. Save it under another name to keep both versions.',
    );
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
    expect(disk.get(OLD_PATH)).toBe(external);
    expect(elementIds()).toEqual(myStrokeIds);

    // Save under another name succeeds and leaves the external file untouched.
    fireEvent.change(screen.getByTestId('drawing-filename-input'), { target: { value: COPY_PATH } });
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(saveCalls[1]).toEqual({ path: COPY_PATH, expectedHash: '' });
    expect(screen.queryByTestId('drawing-save-error')).toBeNull();
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    expect(disk.get(OLD_PATH)).toBe(external);
    expect(disk.get(COPY_PATH)?.elements.map((e) => e.id)).toEqual(myStrokeIds);
    expect(useAppStore.getState().activeDrawingPath).toBe(COPY_PATH);
  });

  it('moves the draft to the new path after Save As so reopening the old drawing does not load the new draft', async () => {
    disk.set(OLD_PATH, scene(OLD_PATH, ['old-1'], hashOf([rect('old-1')])));
    await openBoard(OLD_PATH);
    expect(elementIds()).toEqual(['old-1']);

    // Save As `COPY_PATH`.
    drawStroke();
    fireEvent.change(screen.getByTestId('drawing-filename-input'), { target: { value: COPY_PATH } });
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await settle();
    expect(useAppStore.getState().activeDrawingPath).toBe(COPY_PATH);

    // Draw another stroke on the copy and interrupt the board.
    drawStroke();
    const copyDraftIds = elementIds();
    expect(copyDraftIds).toHaveLength(3);
    closeByOverlay();

    const vaultPath = useAppStore.getState().vaultPath;
    expect(findDrawingDraftFor(vaultPath, OLD_PATH, null)).toBeNull();
    expect(findDrawingDraftFor(vaultPath, COPY_PATH, null)?.activeDrawingPath).toBe(COPY_PATH);

    // Reopening the old drawing shows its own file, NOT the copy's draft.
    await openBoard(OLD_PATH);
    expect(elementIds()).toEqual(['old-1']);
    expect(screen.queryByTestId('drawing-unsaved-badge')).toBeNull();
    closeByOverlay();

    // Reopening the copy brings back the copy's unsaved draft.
    await openBoard(COPY_PATH);
    expect(elementIds()).toEqual(copyDraftIds);
    expect(screen.getByTestId('drawing-unsaved-badge')).toBeInTheDocument();
  });

  it('moves an in-flight draft to the new path when Save As finishes after extra strokes', async () => {
    disk.set(OLD_PATH, scene(OLD_PATH, ['old-1'], hashOf([rect('old-1')])));
    await openBoard(OLD_PATH);

    let resolveSave!: () => void;
    heldSave = {
      promise: new Promise<void>((r) => {
        resolveSave = r;
      }),
      resolve: () => resolveSave(),
    };

    drawStroke();
    fireEvent.change(screen.getByTestId('drawing-filename-input'), { target: { value: COPY_PATH } });
    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    // Draw while Save As is still in flight, then close before it resolves.
    drawStroke();
    const inFlightIds = elementIds();
    expect(inFlightIds).toHaveLength(3);
    closeByOverlay();

    await act(async () => {
      heldSave!.resolve();
      await heldSave!.promise;
    });
    await settle();

    const vaultPath = useAppStore.getState().vaultPath;
    const drafts = listDrawingDrafts(vaultPath);
    expect(drafts).toHaveLength(1);
    expect(drafts[0]?.activeDrawingPath).toBe(COPY_PATH);
    expect(drafts[0]?.diskPath).toBe(COPY_PATH);
    expect(findDrawingDraftFor(vaultPath, OLD_PATH, null)).toBeNull();
    expect(findDrawingDraftFor(vaultPath, COPY_PATH, null)).toBe(drafts[0]);
  });

  it('formats embed page conflicts truthfully', () => {
    const t = (key: string, params?: Record<string, string | number>) =>
      `${key}:${JSON.stringify(params ?? {})}`;
    const msg = drawingSaveError(
      t as never,
      new RpcCallError('embed changed', 'conflict', {
        pageId: 'Ogród.md',
        currentContent: '- updated',
      }),
    );
    expect(msg).toBe('drawingSaveEmbedConflict:{"page":"Ogród.md"}');
  });

  it('DrawingBoard sends expectedHash on save and refuses overwriting an existing file', async () => {
    cleanup();
    disk.set(COPY_PATH, scene(COPY_PATH, ['other'], 'hash-other'));
    render(<DrawingBoard />);
    drawStroke('drawing-svg');
    const input = screen.getByTestId('drawing-sketch-path-input') as HTMLInputElement;
    fireEvent.change(input, { target: { value: COPY_PATH } });
    fireEvent.click(screen.getByTestId('drawing-sketch-save-btn'));
    await settle();
    expect(saveCalls[0]).toEqual({ path: COPY_PATH, expectedHash: '' });
    expect(disk.get(COPY_PATH)?.elements.map((e) => e.id)).toEqual(['other']);
  });
});
