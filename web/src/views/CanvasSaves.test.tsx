import { act, cleanup, configure, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  RpcCallError,
  type CanvasDocument,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { flushActiveEdits } from '@/shell/draftFlush';
import { forgetNotebookSessionDrafts, unsavedDrafts } from '@/shell/sessionDrafts';
import { UnsavedSourceQuestion } from '@/shell/UnsavedSourceQuestion';
import { leaveWindow, useAppStore } from '@/store/appStore';
import { isSameBoard } from './canvasHistory';
import { CanvasView } from './CanvasView';

// A board saves itself: a moment after each change, and at once when it is left. The guide promised
// it ("Canvas" → "Saving, sync and export"), and a card added before the journal was opened was gone.

// A save comes 450 ms after a change by the real clock: what is waited for may take a slow machine
// a good deal longer than the usual second.
configure({ asyncUtilTimeout: 10_000 });
vi.setConfig({ testTimeout: 60_000 });

const VAULT = '/notatnik';
const DRUGI = '/drugi';
const OGROD = 'Plany/Ogród.canvas';
const REMONT = 'Plany/Remont kuchni.canvas';

const card = (id: string, text: string, x = 0) => ({
  id,
  kind: 'text',
  x,
  y: 0,
  width: 220,
  height: 100,
  text,
});
const board = (id: string, title: string, ...texts: string[]): CanvasDocument => ({
  id,
  title,
  nodes: texts.map((text, i) => card(`${title}-${i + 1}`, text, i * 300)),
  edges: [],
});

/** What `canvas.save` with `base` promises: the file, with what differs between the two. */
function merge(base: CanvasDocument, mine: CanvasDocument, file: CanvasDocument): CanvasDocument {
  const byId = (doc: CanvasDocument) => new Map(doc.nodes.map((n) => [n.id, n]));
  const [was, now, there] = [byId(base), byId(mine), byId(file)];
  return {
    ...file,
    nodes: [
      ...file.nodes
        .filter((n) => now.has(n.id) || !was.has(n.id))
        .map((n) => {
          const [b, m] = [was.get(n.id), now.get(n.id)];
          if (!b || !m) return n;
          const mineOnly = Object.entries(m).filter(([k, v]) => v !== b[k as keyof typeof b]);
          return { ...n, ...Object.fromEntries(mineOnly) };
        }),
      ...mine.nodes.filter((n) => !there.has(n.id) && !was.has(n.id)),
    ],
  };
}

/** A board may be asked for without the ending. */
const pathOf = (id: string) => (id.endsWith('.canvas') ? id : `${id}.canvas`);

/** A notebook of boards that another program can write into, and a second one beside it. */
function notebook() {
  const base = createMockTransport();
  const own = new Map([
    [OGROD, board(OGROD, 'Ogród', 'Żółw', 'Sałata')],
    [REMONT, board(REMONT, 'Remont', 'Kafelki')],
  ]);
  const second = new Map([[OGROD, board(OGROD, 'Ogród', 'Z drugiego notatnika')]]);
  /** The files of the notebook the shell has open, and which one that is. */
  let files = own;
  let opened = VAULT;
  /** `null` while the shell answers `vault.open` at once: else what lets it answer. */
  let opening: Array<() => void> | null = null;
  /** What was asked for of a board while the window still had another notebook than the shell. */
  const early: string[] = [];
  const note = (method: string) => {
    if (useAppStore.getState().vaultPath !== opened) early.push(method);
  };
  const unlisted = new Set<string>();
  let isLocked = false;
  /** The notebooks that open locked. */
  const withPin = new Set<string>();
  const refuseLocked = () => {
    if (isLocked && withPin.has(opened)) throw new RpcCallError('Application is locked.', 'locked');
  };
  let heldLists: Array<() => void> | null = null;
  /** The boards whose `canvas.read` waits, with what lets each go. */
  const heldReads = new Map<string, Array<() => void>>();
  const saves: RpcParams<'canvas.save'>[] = [];
  /** How often each method was called. */
  const calls = new Map<string, number>();
  const listeners = new Set<(event: ShellEvent) => void>();
  let refusal: RpcCallError | null = null;
  let held: Array<() => void> | null = null;
  let isQuiet = false;
  let lateBy: number | null = null;
  const send = (event: ShellEvent) => {
    for (const listener of listeners) listener(event);
  };
  const tell = (reason: 'pages' | 'canvas' | 'opened' = 'pages', vaultPath = VAULT) => {
    if (!isQuiet) send({ type: 'vault.changed', vaultPath, reason });
  };
  const answers = {
    // As the desktop does: the new notebook is open, and told of, before the call is answered.
    'vault.open': async (params: RpcParams<'vault.open'>) => {
      const status = await base.call('vault.open', params);
      opened = params.path;
      files = opened === DRUGI ? second : own;
      if (withPin.has(opened)) {
        isLocked = true;
        send({ type: 'lock.changed', locked: true });
      }
      tell('opened', opened);
      const waiting = opening;
      if (waiting) await new Promise<void>((resolve) => waiting.push(resolve));
      else await new Promise((resolve) => setTimeout(resolve, 20));
      return status;
    },
    // (Its event may come after the answer, as Tauri may send it.)
    'vault.create': async (params: RpcParams<'vault.create'>) => {
      const status = await base.call('vault.create', params);
      opened = params.path;
      files = opened === DRUGI ? second : own;
      setTimeout(() => send({ type: 'vault.changed', vaultPath: opened, reason: 'created' }), 200);
      return status;
    },
    'lock.status': async () => ({ ...(await base.call('lock.status', {})), locked: isLocked }),
    'canvas.list': async () => {
      refuseLocked();
      const waiting = heldLists;
      if (waiting) await new Promise<void>((resolve) => waiting.push(resolve));
      return {
        canvases: [...files.values()].filter((doc) => !unlisted.has(doc.id)).map((doc) => ({
          id: doc.id,
          path: doc.id,
          title: doc.title,
          nodeCount: doc.nodes.length,
          edgeCount: 0,
          updatedAt: 'teraz',
        })),
      };
    },
    'canvas.read': async ({ canvasId }: RpcParams<'canvas.read'>) => {
      refuseLocked();
      note('canvas.read');
      // The shell reads a file it would not write over as little as it writes over it.
      const refused = files === own && pathOf(canvasId) === OGROD ? refusal : null;
      const read = { ...(files.get(pathOf(canvasId)) ?? board(canvasId, canvasId)), id: canvasId };
      const waiting = heldReads.get(canvasId);
      if (waiting) await new Promise<void>((resolve) => waiting.push(resolve));
      if (refused) throw refused;
      return read;
    },
    'canvas.save': async (params: RpcParams<'canvas.save'>) => {
      const sent = structuredClone(params);
      saves.push(sent);
      note('canvas.save');
      const id = pathOf(sent.canvas.id);
      if (sent.vaultPath !== undefined && sent.vaultPath !== opened) {
        throw new RpcCallError('Another notebook is open.', 'other_vault');
      }
      if (refusal && files === own && id === OGROD) throw refusal;
      const file = files.get(id);
      const saved = file && sent.base ? merge(sent.base, sent.canvas, file) : sent.canvas;
      const change = !file ? 'created' : isSameBoard(file, { ...saved, id }) ? 'none' : 'changed';
      files.set(id, { ...saved, id });
      if (held) await new Promise<void>((resolve) => held!.push(resolve));
      const reason = sent.fromView && change === 'changed' ? 'canvas' : 'pages';
      const at = opened;
      if (change !== 'none' && lateBy === null) tell(reason, at);
      if (change !== 'none' && lateBy !== null) setTimeout(() => tell(reason, at), lateBy);
      return { canvas: { ...saved, id: sent.canvas.id }, change };
    },
  };
  /** The commands of the split pane's editor, on their way: each is refused. */
  const commands: Array<() => void> = [];
  const transport: RpcTransport = {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.set(method, (calls.get(method) ?? 0) + 1);
      if (method === 'editor.command') {
        await new Promise<void>((resolve) => commands.push(resolve));
        throw new RpcCallError('Changed meanwhile', 'conflict');
      }
      if (method in answers) {
        const answer = answers[method as keyof typeof answers] as (p: unknown) => unknown;
        return (await answer(params)) as RpcResult<M>;
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  return {
    client: new BrulionClient(transport),
    saves,
    callsOf: (method: RpcMethodName) => calls.get(method) ?? 0,
    /** The event of a save comes after its answer, as Tauri may send it. */
    tellLate: (ms = 20) => {
      lateBy = ms;
    },
    tell,
    early,
    unlisted,
    /** The boards of the second notebook. */
    second,
    withPin,
    /** The shell has the notebook open, and nobody was told. */
    isOpen: async (path: string) => {
      await base.call('vault.open', { path });
      opened = path;
      files = path === DRUGI ? second : own;
    },
    /** `canvas.list` is answered when this is let go. */
    holdLists: () => {
      heldLists = [];
      return () =>
        act(async () => {
          const waiting = heldLists ?? [];
          heldLists = null;
          for (const go of waiting) go();
          await new Promise((r) => setTimeout(r, 0));
        });
    },
    /** `vault.open` is answered only when this is let go: its event is told long before. */
    holdOpening: () => {
      opening = [];
      return () =>
        act(async () => {
          const waiting = opening ?? [];
          opening = null;
          for (const go of waiting) go();
          await new Promise((r) => setTimeout(r, 0));
        });
    },
    /** What `canvas.read` of the board answers is read at once and comes when this is let go. */
    holdReadsOf: (id: string) => {
      heldReads.set(id, []);
      return () =>
        act(async () => {
          const waiting = heldReads.get(id) ?? [];
          heldReads.delete(id);
          for (const go of waiting) go();
          await new Promise((r) => setTimeout(r, 0));
        });
    },
    /** Another window locks or unlocks the app. */
    lock: (locked: boolean) => act(async () => {
      isLocked = locked;
      send({ type: 'lock.changed', locked });
      await new Promise((r) => setTimeout(r, 0));
    }),
    refuseCommands: () => act(async () => commands.splice(0).forEach((go) => go())),
    files: own,
    texts: (id = OGROD) => own.get(id)!.nodes.map((n) => n.text),
    file: (id = OGROD) => own.get(id)!,
    refuse: (err: RpcCallError | null) => {
      refusal = err;
    },
    /** The window is not told of changes from now on: only the answers show what the file has. */
    tellNothing: () => {
      isQuiet = true;
    },
    holdSaves: () => {
      held = [];
    },
    releaseSaves: () => act(async () => {
      const waiting = held ?? [];
      held = null;
      for (const go of waiting) go();
      await new Promise((r) => setTimeout(r, 0));
    }),
    /** Another device or program writes the board. */
    write: (doc: CanvasDocument, vaultPath?: string) => act(async () => {
      own.set(doc.id, doc);
      tell('pages', vaultPath);
      await new Promise((r) => setTimeout(r, 0));
    }),
  };
}

function Window() {
  const isOnBoard = useAppStore((s) => s.activeDestination === 'canvas');
  return (
    <>
      {isOnBoard ? <CanvasView /> : null}
      <UnsavedSourceQuestion />
    </>
  );
}

type Notebook = ReturnType<typeof notebook>;
let files: Notebook;

const store = () => useAppStore.getState();
const show = (id: string) => act(() => store().loadCanvas(id));
const goTo = (destination: 'canvas' | 'journal') =>
  act(async () => useAppStore.setState({ activeDestination: destination }));
const addCard = () => fireEvent.click(screen.getByRole('button', { name: 'Dodaj kartę' }));
const node = (id: string) => screen.getByTestId(`canvas-node-${id}`);
const toastTexts = () => store().toasts.map((t) => t.message);
/** (jsdom has no `PointerEvent`: a mouse event carries the place.) */
const pointer = (type: string, target: Element, clientX = 10) =>
  fireEvent(target, new MouseEvent(type, { bubbles: true, cancelable: true, clientX, clientY: 10 }));
/** Long enough for a save that comes by itself. */
const aMoment = () => act(() => new Promise((r) => setTimeout(r, 700)));

/** Opens a card for typing and gives its field. */
function typeInto(id: string): HTMLTextAreaElement {
  fireEvent.doubleClick(node(id));
  return within(node(id)).getByLabelText<HTMLTextAreaElement>('Edytuj blok');
}

beforeEach(async () => {
  files = notebook();
  // (The store hears what the shell tells from its start on.)
  await act(() => store().bootstrap(files.client));
  await waitFor(() => expect(files.callsOf('graph.data')).toBeGreaterThan(0));
  await act(() => new Promise((r) => setTimeout(r, 0)));
  useAppStore.setState({
    language: 'pl',
    vaultPath: VAULT,
    activeDestination: 'canvas',
    activeCanvas: null,
    toasts: [],
  });
  render(<Window />);
  await show(OGROD);
  await screen.findByText('Żółw');
});

afterEach(() => {
  cleanup();
  store().dispose();
});

describe('a board saves itself', () => {
  it('a moment after a change, made from the board that was read', async () => {
    addCard();
    expect(screen.getByText('Niezapisane zmiany')).toBeInTheDocument();
    expect(files.saves).toHaveLength(0);
    await waitFor(() => expect(files.texts()).toEqual(['Żółw', 'Sałata', 'Nowa karta']));
    await screen.findByTestId('canvas-saved-indicator');
    expect(files.saves).toHaveLength(1);
    expect(files.saves[0]!.base!.nodes.map((n) => n.text)).toEqual(['Żółw', 'Sałata']);
    expect(unsavedDrafts()).toEqual([]);
    // Its own echo is no change.
    await aMoment();
    expect(files.saves).toHaveLength(1);
  });

  const leaving: Array<[string, () => Promise<unknown> | void]> = [
    ['another view is opened', () => goTo('journal')],
    ['another board is opened', () => show(REMONT)],
    ['the app quits, locks or goes to the background', () => act(() => Promise.all(flushActiveEdits()))],
  ];
  for (const [when, leave] of leaving) {
    it(`at once when ${when}`, async () => {
      addCard();
      await leave();
      expect(files.saves).toHaveLength(1);
      await waitFor(() => expect(unsavedDrafts()).toEqual([]));
      expect(files.texts()).toContain('Nowa karta');
      expect(files.texts(REMONT)).toEqual(['Kafelki']);
      await goTo('canvas');
      await show(OGROD);
      expect(screen.getByText('Nowa karta')).toBeInTheDocument();
    });
  }

  it('and is the board that opens again, whichever was listed first', async () => {
    await show(REMONT);
    addCard();
    await act(() => store().navigate({ destination: 'journal' }));
    await act(() => store().navigate({ destination: 'canvas' }));
    await aMoment();
    expect(screen.getByText('Kafelki')).toBeInTheDocument();
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
  });

  it('undo and redo are saved too', async () => {
    addCard();
    await waitFor(() => expect(files.texts()).toHaveLength(3));
    fireEvent.click(screen.getByTestId('canvas-undo-btn'));
    await waitFor(() => expect(files.texts()).toEqual(['Żółw', 'Sałata']));
    fireEvent.click(screen.getByTestId('canvas-redo-btn'));
    await waitFor(() => expect(files.texts()).toHaveLength(3));
  });

  it('undo takes back the label and the colour of a line, each as one step', async () => {
    const edge = { id: 'linia', fromNode: 'Remont-1', toNode: 'Remont-2', label: 'potem' };
    await files.write({ ...board(REMONT, 'Remont', 'Kafelki', 'Fuga'), edges: [edge] });
    await show(REMONT);
    const pill = await screen.findByTestId('canvas-edge-label-linia');
    fireEvent.click(pill);
    const field = screen.getByDisplayValue('potem');
    act(() => field.focus());
    for (const value of ['potem ż', 'potem żó', 'potem żółw']) fireEvent.change(field, { target: { value } });
    act(() => field.blur());
    const isColoured = () =>
      document.querySelectorAll('.canvas-color-dot--active')[0] !== colours()[0];
    const colours = () => document.querySelectorAll('.canvas-color-dot');
    fireEvent.click(colours()[2]!);
    expect(isColoured()).toBe(true);

    const undo = screen.getByTestId('canvas-undo-btn');
    fireEvent.click(undo);
    expect(isColoured()).toBe(false);
    expect(pill).toHaveTextContent('potem żółw');
    fireEvent.click(undo);
    expect(pill).toHaveTextContent(/^potem$/);
    expect(undo).toBeDisabled();
  });

  it('once for a card that is dragged, when it is let go of', async () => {
    pointer('pointerdown', node('Ogród-1'));
    const surface = screen.getByTestId('canvas-board');
    for (const x of [20, 60, 110]) {
      pointer('pointermove', surface, x);
      await act(() => new Promise((r) => setTimeout(r, 250)));
    }
    // (Held still for longer than a save takes to come.)
    await aMoment();
    expect(files.saves).toHaveLength(0);
    // Another device adds a card: the one held stays under the pointer.
    await files.write({
      ...files.file(),
      nodes: [...files.file().nodes, card('telefon', 'Z telefonu')],
    });
    expect(node('Ogród-1').style.left).toBe('100px');
    pointer('pointerup', surface);
    await waitFor(() => expect(files.saves).toHaveLength(1));
    await screen.findByText('Z telefonu');
    expect(files.file().nodes.map((n) => n.x)).toEqual([100, 300, 0]);
    await aMoment();
    expect(files.saves).toHaveLength(1);
    // The drag is one step, and the other card stays.
    fireEvent.click(screen.getByTestId('canvas-undo-btn'));
    expect(node('Ogród-1').style.left).toBe('0px');
    expect(screen.getByText('Z telefonu')).toBeInTheDocument();
  });

  it('also a change by a key while a card is only pressed', async () => {
    pointer('pointerdown', node('Ogród-1'));
    fireEvent.keyDown(screen.getByTestId('canvas-board'), { key: 'ArrowRight', shiftKey: true });
    await waitFor(() => expect(files.file().nodes.map((n) => n.x)).toEqual([10, 300]));
  });

  it('is one board, opened by its path or without the ending', async () => {
    files.tellNothing();
    addCard();
    await show(OGROD.replace('.canvas', ''));
    await waitFor(() => expect(unsavedDrafts()).toEqual([]));
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
    addCard();
    await waitFor(() => expect(files.texts()).toHaveLength(4));
    expect(screen.getAllByText('Nowa karta')).toHaveLength(2);
  });

  it('is chosen in the list of boards, opened without the ending', async () => {
    await show(REMONT.replace('.canvas', ''));
    expect(screen.getByLabelText('Wybierz tablicę Canvas')).toHaveValue(REMONT);
  });

  it('"Save board" makes the file of a new board at once', async () => {
    await show('Pusta.canvas');
    fireEvent.click(screen.getByRole('button', { name: 'Zapisz tablicę' }));
    await screen.findByTestId('canvas-saved-indicator');
    expect(files.saves.map((s) => s.canvas.id)).toEqual(['Pusta.canvas']);
    // It is the one chosen in the list of boards.
    await waitFor(() =>
      expect(screen.getByLabelText('Wybierz tablicę Canvas')).toHaveValue('Pusta.canvas'),
    );
    expect(screen.getByRole('option', { name: 'Pusta.canvas' })).toBeInTheDocument();
  });

  it('"Save board" reads the list of boards again, a save that comes by itself does not', async () => {
    files.files.set('Łąka.canvas', board('Łąka.canvas', 'Łąka', 'Trawa'));
    const lists = files.callsOf('canvas.list');
    addCard();
    await waitFor(() => expect(unsavedDrafts()).toEqual([]));
    await aMoment();
    expect(files.callsOf('canvas.list')).toBe(lists);
    fireEvent.click(screen.getByRole('button', { name: 'Zapisz tablicę' }));
    expect(await screen.findByRole('option', { name: 'Łąka' })).toBeInTheDocument();
    expect(screen.getByLabelText('Wybierz tablicę Canvas')).toHaveValue(OGROD);
  });
});

describe('a board changed by another program', () => {
  const other = () => ({
    ...files.file(),
    nodes: [...files.file().nodes, card('telefon', 'Dopisane na telefonie: ćma')],
  });

  it('shows it when nothing is unsaved, and undo stays', async () => {
    addCard();
    await waitFor(() => expect(unsavedDrafts()).toEqual([]));
    await files.write(other());
    expect(await screen.findByText('Dopisane na telefonie: ćma')).toBeInTheDocument();
    fireEvent.click(screen.getByTestId('canvas-undo-btn'));
    await waitFor(() =>
      expect(files.texts()).toEqual(['Żółw', 'Sałata', 'Dopisane na telefonie: ćma']),
    );
    expect(screen.queryByText('Nowa karta')).not.toBeInTheDocument();
  });

  it('keeps every letter of a card that is typed into', async () => {
    const field = typeInto('Ogród-1');
    fireEvent.change(field, { target: { value: 'Żółw je' } });
    await files.write(other());
    files.holdSaves();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    // Typed on while the save is on its way: its answer does not know of this.
    fireEvent.change(field, { target: { value: 'Żółw je sałatę, ąćęłńóśźż' } });
    await files.releaseSaves();
    expect(field).toHaveValue('Żółw je sałatę, ąćęłńóśźż');
    expect(field).toBeInTheDocument();
    await waitFor(() =>
      expect(files.texts()).toEqual([
        'Żółw je sałatę, ąćęłńóśźż',
        'Sałata',
        'Dopisane na telefonie: ćma',
      ]),
    );
    // Both are on the screen, the field is still open, and the typing is one step to undo.
    expect(await screen.findByText('Dopisane na telefonie: ćma')).toBeInTheDocument();
    expect(field).toBeInTheDocument();
    fireEvent.blur(field);
    fireEvent.click(screen.getByTestId('canvas-undo-btn'));
    expect(screen.getByText('Żółw')).toBeInTheDocument();
    expect(screen.getByText('Dopisane na telefonie: ćma')).toBeInTheDocument();
    await waitFor(() => expect(files.texts()[0]).toBe('Żółw'));
    expect(files.texts()).toContain('Dopisane na telefonie: ćma');
  });

  it('does not take the place of the board that was chosen meanwhile', async () => {
    const letRemont = files.holdReadsOf(REMONT);
    const letOgrod = files.holdReadsOf(OGROD);
    act(() => void store().loadCanvas(REMONT));
    await files.write(other());
    await letRemont();
    expect(await screen.findByText('Kafelki')).toBeInTheDocument();
    await letOgrod();
    await aMoment();
    expect(store().activeCanvas?.id).toBe(REMONT);
    expect(screen.getByText('Kafelki')).toBeInTheDocument();
  });

  it('does not take the place of a board that opens from what was not saved of it', async () => {
    files.refuse(new RpcCallError('Damaged', 'canvas_unreadable'));
    addCard();
    await waitFor(() => expect(toastTexts()).toHaveLength(1));
    await show(REMONT);
    const letRemont = files.holdReadsOf(REMONT);
    const letOgrod = files.holdReadsOf(OGROD);
    act(() => void store().loadCanvas(OGROD));
    await files.write(board(REMONT, 'Remont', 'Kafelki', 'Fuga z telefonu'));
    await letOgrod();
    expect(await screen.findByText('Nowa karta')).toBeInTheDocument();
    await letRemont();
    await aMoment();
    expect(store().activeCanvas?.id).toBe(OGROD);
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
  });

  it('is shown as it is now when it was being opened', async () => {
    const letGo = files.holdReadsOf(REMONT);
    act(() => void store().loadCanvas(REMONT));
    await files.write(board(REMONT, 'Remont', 'Kafelki', 'Fuga z telefonu'));
    await letGo();
    expect(await screen.findByText('Fuga z telefonu')).toBeInTheDocument();
  });

  it('is shown after the unlock when that was behind the lock', async () => {
    await files.lock(true);
    expect(store().lockStatus.locked).toBe(true);
    await files.write(other());
    expect(screen.queryByText('Dopisane na telefonie: ćma')).not.toBeInTheDocument();
    await files.lock(false);
    expect(await screen.findByText('Dopisane na telefonie: ćma')).toBeInTheDocument();
  });

  it('never shows a board as it was before its own save', async () => {
    addCard();
    files.holdSaves();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    // Away and back while the answer is on its way.
    await goTo('journal');
    await goTo('canvas');
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
    await act(async () => {
      const read = store().loadCanvas(OGROD);
      await files.releaseSaves();
      await read;
    });
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
    expect(store().activeCanvas?.nodes).toHaveLength(3);
  });
});

describe('what the window reads again after a save', () => {
  const reads = () => [files.callsOf('canvas.read'), files.callsOf('tree.list')];
  const isSaved = () => waitFor(() => expect(unsavedDrafts()).toEqual([]));

  for (const [when, prepare] of [
    ['before the answer', () => {}],
    ['after the answer', () => files.tellLate()],
  ] as const) {
    it(`is nothing while the board is on the screen (told ${when}), and the lists once it is left`, async () => {
      prepare();
      const before = reads();
      addCard();
      await isSaved();
      addCard();
      await waitFor(() => expect(files.saves).toHaveLength(2));
      await aMoment();
      expect(reads()).toEqual(before);
      await goTo('journal');
      await waitFor(() => expect(reads()).toEqual([before[0], before[1]! + 1]));
      await goTo('canvas');
      await goTo('journal');
      await aMoment();
      expect(reads()).toEqual([before[0], before[1]! + 1]);
    });
  }

  it('is all of it when another program wrote beside the save', async () => {
    files.holdSaves();
    addCard();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    // After the shell wrote the board, before the window hears of it.
    const file = files.file();
    const [, lists] = reads();
    await files.write({ ...file, nodes: [...file.nodes, card('telefon', 'Z telefonu')] });
    expect(screen.queryByText('Z telefonu')).not.toBeInTheDocument();
    await files.releaseSaves();
    expect(await screen.findByText('Z telefonu')).toBeInTheDocument();
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
    await waitFor(() => expect(reads()[1]).toBeGreaterThan(lists!));
  });

  it('is all of it when another program wrote while a save changed nothing', async () => {
    files.holdSaves();
    fireEvent.click(screen.getByRole('button', { name: 'Zapisz tablicę' }));
    await waitFor(() => expect(files.saves).toHaveLength(1));
    const file = files.file();
    await files.write({ ...file, nodes: [...file.nodes, card('telefon', 'Z telefonu')] });
    await files.releaseSaves();
    expect(await screen.findByText('Z telefonu')).toBeInTheDocument();
  });

  it('is the lists, when the board was left before its save was through', async () => {
    files.holdSaves();
    addCard();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    await goTo('journal');
    const [, lists] = reads();
    await files.releaseSaves();
    await waitFor(() => expect(reads()[1]).toBeGreaterThan(lists!));
  });

  it('is asked for by the board on the screen only', async () => {
    files.refuse(new RpcCallError('Damaged', 'canvas_unreadable'));
    addCard();
    await waitFor(() => expect(toastTexts()).toHaveLength(1));
    await show(REMONT);
    files.refuse(null);
    await act(async () => files.tell());
    await isSaved();
    const sent = files.saves.map(({ canvas, fromView = false }) => [canvas.id, fromView]);
    expect([sent[0], sent.at(-1)]).toEqual([
      [OGROD, true],
      [OGROD, false],
    ]);
  });

  const withCard = (text: string) => ({
    ...files.file(),
    nodes: [...files.file().nodes, card(`inna-${text}`, text)],
  });

  it('is all of it in the notebook opened right after a save', async () => {
    // (Its own event comes long after what this is about.)
    files.tellLate(20_000);
    addCard();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    await isSaved();
    await act(async () => useAppStore.setState({ vaultPath: DRUGI }));
    await files.write(withCard('Z drugiego notatnika'), DRUGI);
    await waitFor(() => expect(screen.getByText('Z drugiego notatnika')).toBeInTheDocument());
  });

  it('is all that others write while a save never answers', async () => {
    files.holdSaves();
    addCard();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    const [, lists] = reads();
    await files.write(withCard('Z telefonu'));
    await waitFor(() => expect(reads()[1]).toBeGreaterThan(lists!));
    await act(async () => useAppStore.setState({ vaultPath: DRUGI }));
    await files.write(withCard('Z drugiego notatnika'), DRUGI);
    expect(await screen.findByText('Z drugiego notatnika')).toBeInTheDocument();
  });

  it('is what Obsidian writes after a save beside a command of the split pane', async () => {
    const command = store()
      .runEditorCommand('Grządki.md', { type: 'undo' })
      .catch((err: unknown) => err);
    addCard();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    await isSaved();
    await files.refuseCommands();
    expect(await command).toMatchObject({ code: 'conflict' });
    await files.write(withCard('Z Obsidiana'));
    expect(await screen.findByText('Z Obsidiana')).toBeInTheDocument();
  });

  it('is the lists at once for a new board', async () => {
    await show('Pusta.canvas');
    const [, lists] = reads();
    addCard();
    await waitFor(() => expect(reads()[1]).toBeGreaterThan(lists!));
    expect(store().activeDestination).toBe('canvas');
  });
});

describe('a save that is refused', () => {
  const damaged = new RpcCallError('Nothing was written.', 'canvas_unreadable');
  const said =
    'Tablica „Ogród” nie jest zapisana: jej plik jest uszkodzony albo niepełny. Zmiany zostają, zapis się powtórzy.';

  it('is said once, keeps the board, and is made good when the file is whole again', async () => {
    files.refuse(damaged);
    addCard();
    await waitFor(() => expect(toastTexts()).toEqual([said]));
    await goTo('journal');
    await waitFor(() => expect(files.saves).toHaveLength(2));
    expect(toastTexts()).toEqual([said]);
    await goTo('canvas');
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
    expect(screen.getByText('Niezapisane zmiany')).toBeInTheDocument();
    files.refuse(null);
    await files.write(files.file());
    await waitFor(() => expect(files.texts()).toContain('Nowa karta'));
    await waitFor(() => expect(toastTexts()).toEqual([]));
    expect(unsavedDrafts()).toEqual([]);
  });

  it('is there when another board was open meanwhile, though its file cannot be read', async () => {
    files.refuse(damaged);
    addCard();
    await waitFor(() => expect(toastTexts()).toEqual([said]));
    await show(REMONT);
    expect(screen.getByText('Kafelki')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Wybierz tablicę Canvas'), { target: { value: OGROD } });
    expect(await screen.findByText('Nowa karta')).toBeInTheDocument();
    expect(screen.queryByText('Kafelki')).not.toBeInTheDocument();
    expect(toastTexts()).toEqual([said]);
    // And from the rail.
    await act(() => store().navigate({ destination: 'journal' }));
    await act(() => store().navigate({ destination: 'canvas' }));
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
    expect(toastTexts()).toEqual([said]);
    // It goes on: what is added now is saved with it.
    addCard();
    files.refuse(null);
    await act(async () => files.tell());
    await waitFor(() => expect(files.texts()).toEqual(['Żółw', 'Sałata', 'Nowa karta', 'Nowa karta']));
  });

  it('is tried again by the clock, each time later, and told once for each reason', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
    try {
      files.refuse(damaged);
      addCard();
      await pass(500);
      expect(toastTexts()).toEqual([said]);
      // (Closed by the user: it does not come back with each try.)
      act(() => store().dismissToast(store().toasts[0]!.id));
      let tries = 1;
      for (const seconds of [5, 10, 20, 40, 60, 60]) {
        await pass(seconds * 1_000 - 1_000);
        expect(files.saves, `before ${seconds} s`).toHaveLength(tries);
        await pass(1_000);
        tries += 1;
        expect(files.saves, `after ${seconds} s`).toHaveLength(tries);
      }
      expect(toastTexts()).toEqual([]);
      files.refuse(new RpcCallError('Nothing was written.', 'canvas_too_large'));
      await pass(60_000);
      expect(toastTexts()).toEqual([expect.stringContaining('Tablica „Ogród” nie jest zapisana')]);
      expect(toastTexts()).not.toEqual([said]);
      files.refuse(null);
      await pass(60_000);
      expect(files.texts()).toContain('Nowa karta');
      expect(toastTexts()).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('is saved once the file is whole, also when another view is open', async () => {
    files.refuse(damaged);
    addCard();
    await goTo('journal');
    await waitFor(() => expect(toastTexts()).toEqual([said]));
    files.refuse(null);
    await files.write(files.file());
    // (By the clock it would be 5 s later.)
    await waitFor(() => expect(files.texts()).toContain('Nowa karta'), { timeout: 3_000 });
    expect(toastTexts()).toEqual([]);
  });

  it('is forgotten with its notebook, and a board made there anew saves itself', async () => {
    files.refuse(damaged);
    addCard();
    await waitFor(() => expect(toastTexts()).toEqual([said]));
    files.refuse(null);
    // (Changed again before anybody could tidy up.)
    act(() => {
      forgetNotebookSessionDrafts(VAULT);
      addCard();
    });
    expect(toastTexts()).toEqual([]);
    await waitFor(() => expect(files.saves).toHaveLength(2), { timeout: 3_000 });
    await waitFor(() => expect(unsavedDrafts()).toEqual([]));
    files.refuse(damaged);
    addCard();
    await waitFor(() => expect(toastTexts()).toEqual([said]));
    await act(async () => forgetNotebookSessionDrafts(VAULT));
    expect(toastTexts()).toEqual([]);
  });

  it('is not tried, nor told anew, while another notebook is open', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
    try {
      files.refuse(damaged);
      addCard();
      await pass(1_000);
      expect(toastTexts()).toEqual([said]);
      await act(async () => useAppStore.setState({ vaultPath: DRUGI, activeCanvas: null }));
      await pass(200_000);
      expect(files.saves).toHaveLength(1);
      expect(toastTexts()).toEqual([said]);
      files.refuse(null);
      await act(async () => useAppStore.setState({ vaultPath: VAULT }));
      await pass(0);
      expect(files.saves).toHaveLength(2);
      expect(toastTexts()).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('is asked about before the window closes', async () => {
    files.refuse(damaged);
    addCard();
    let leave!: Promise<boolean>;
    act(() => {
      leave = leaveWindow();
    });
    const line = await screen.findByTestId('unsaved-draft');
    expect(line).toHaveTextContent('Twoje ostatnie zmiany na tablicy „Ogród” nie są zapisane.');
    // (On a phone the message would lie over the question.)
    expect(toastTexts()).toEqual([]);
    fireEvent.click(screen.getByTestId('unsaved-source-keep'));
    expect(await leave).toBe(false);
    expect(toastTexts()).toEqual([said]);
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
  });

  it('waits for its own notebook, and never goes into the one that is open', async () => {
    files.refuse(damaged);
    addCard();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    files.refuse(null);
    await act(async () => {
      useAppStore.setState({ vaultPath: DRUGI, activeCanvas: null });
    });
    expect(screen.queryByText('Nowa karta')).not.toBeInTheDocument();
    await act(() => Promise.all(flushActiveEdits()));
    expect(files.saves).toHaveLength(1);
    expect(unsavedDrafts()).toMatchObject([{ kind: 'canvas', vaultPath: VAULT, file: OGROD }]);
    await act(async () => useAppStore.setState({ vaultPath: VAULT }));
    await waitFor(() => expect(files.texts()).toContain('Nowa karta'));
  });

  it('waits for the unlock behind the lock', async () => {
    const lock = (locked: boolean) =>
      act(async () => useAppStore.setState({ lockStatus: { ...store().lockStatus, locked } }));
    addCard();
    await lock(true);
    await aMoment();
    expect(files.saves).toHaveLength(0);
    expect(toastTexts()).toEqual([]);
    await lock(false);
    await waitFor(() => expect(files.texts()).toContain('Nowa karta'));
  });
});

/**
 * The shell has the next notebook open, and tells of it, before it answers the call that opened it:
 * what this window saves in between was made in the notebook that is left.
 */
describe('another notebook that is opened', () => {
  const damaged = new RpcCallError('Nothing was written.', 'canvas_unreadable');
  const open = (path: string) => act(() => store().openVault(path));
  const secondTexts = () => files.second.get(OGROD)!.nodes.map((n) => n.text);
  const draftOfOgrod = [{ kind: 'canvas', vaultPath: VAULT, file: OGROD }];

  for (const [which, hasBoard] of [
    ['has a board of that name', true],
    ['has none', false],
  ] as const) {
    it(`gets nothing of a board that could not be saved (it ${which})`, async () => {
      if (!hasBoard) files.second.clear();
      files.refuse(damaged);
      addCard();
      await waitFor(() => expect(toastTexts()).toHaveLength(1));
      const said = toastTexts();
      await open(DRUGI);
      expect(store().vaultPath).toBe(DRUGI);
      const tries = files.saves.length;
      await aMoment();
      if (hasBoard) expect(secondTexts()).toEqual(['Z drugiego notatnika']);
      else expect([...files.second.keys()]).toEqual([]);
      expect(unsavedDrafts()).toMatchObject(draftOfOgrod);
      expect(toastTexts()).toEqual(said);
      expect(files.saves).toHaveLength(tries);

      files.refuse(null);
      await open(VAULT);
      await waitFor(() => expect(files.texts()).toEqual(['Żółw', 'Sałata', 'Nowa karta']));
      await waitFor(() => expect(unsavedDrafts()).toEqual([]));
      expect(toastTexts()).toEqual([]);
    });
  }

  it('is not asked for the board of the one that is left, nor sent it', async () => {
    files.refuse(damaged);
    addCard();
    await waitFor(() => expect(toastTexts()).toHaveLength(1));
    const answer = files.holdOpening();
    // (The start of each test has the notebook of the mock.)
    files.early.length = 0;
    let isOpen!: Promise<boolean>;
    act(() => {
      isOpen = store().openVault(DRUGI);
    });
    // The shell has told of the new notebook: nothing of the old one is tried there, or read.
    await waitFor(() => expect(files.callsOf('vault.open')).toBe(1));
    await aMoment();
    expect(files.early).toEqual([]);
    await answer();
    await act(() => isOpen);
  });

  it('gets no card that is added while it is still being opened', async () => {
    const answer = files.holdOpening();
    let isOpen!: Promise<boolean>;
    act(() => {
      isOpen = store().openVault(DRUGI);
    });
    await waitFor(() => expect(files.callsOf('vault.open')).toBe(1));
    addCard();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    await answer();
    await act(() => isOpen);
    await aMoment();
    expect(secondTexts()).toEqual(['Z drugiego notatnika']);
    expect(unsavedDrafts()).toMatchObject(draftOfOgrod);
    // (It is said, as of any board that is not saved.)
    expect(toastTexts()).toEqual([
      'Tablica „Ogród” nie jest zapisana: jej notatnik nie jest otwarty. Zmiany zostają, zapis się powtórzy.',
    ]);
    await open(VAULT);
    await waitFor(() => expect(files.texts()).toEqual(['Żółw', 'Sałata', 'Nowa karta']));
    await waitFor(() => expect(toastTexts()).toEqual([]));
  });

  it('does not show a board of the one that is left, read too late', async () => {
    // (With a board of its own, that would be asked for later and win.)
    files.second.clear();
    const letGo = files.holdReadsOf(REMONT);
    act(() => void store().loadCanvas(REMONT));
    await open(DRUGI);
    await letGo();
    await aMoment();
    expect(store().vaultPath).toBe(DRUGI);
    expect(screen.queryByText('Kafelki')).not.toBeInTheDocument();
    expect(store().activeCanvas?.id).not.toBe(REMONT);
  });

  it('shows its first board, not an empty one in its place', async () => {
    await open(DRUGI);
    await aMoment();
    expect(screen.getByText('Z drugiego notatnika')).toBeInTheDocument();
    expect(store().activeCanvas?.id).toBe(OGROD);
  });

  it('shows its first board also when that is read long after the rest', async () => {
    const letGo = files.holdReadsOf(OGROD);
    await open(DRUGI);
    await aMoment();
    await letGo();
    expect(await screen.findByText('Z drugiego notatnika')).toBeInTheDocument();
    await aMoment();
    expect(store().activeCanvas?.id).toBe(OGROD);
  });
});

describe('the board on the screen', () => {
  const open = (path: string) => act(() => store().openVault(path));

  it('shows its first board once its PIN is given', async () => {
    files.withPin.add(DRUGI);
    await open(DRUGI);
    await aMoment();
    expect(store().lockStatus.locked).toBe(true);
    await files.lock(false);
    expect(await screen.findByText('Z drugiego notatnika')).toBeInTheDocument();
    expect(store().activeCanvas?.id).toBe(OGROD);
  });

  it('shows its first board also when files change while the empty one is read', async () => {
    await goTo('journal');
    act(() => useAppStore.setState({ activeCanvas: null }));
    const letGo = files.holdReadsOf('canvas-main');
    const read = files.callsOf('canvas.read');
    act(() => void store().navigate({ destination: 'canvas' }));
    await waitFor(() => expect(files.callsOf('canvas.read')).toBe(read + 1));
    await aMoment();
    await act(async () => files.tell());
    await aMoment();
    await letGo();
    expect(await screen.findByText('Żółw')).toBeInTheDocument();
  });

  it('stays after a lock and its PIN, though it has no file yet', async () => {
    await act(() => store().loadCanvas('Nowa.canvas'));
    await aMoment();
    expect(store().activeCanvas?.id).toBe('Nowa.canvas');
    await files.lock(true);
    await aMoment();
    await files.lock(false);
    await aMoment();
    expect(store().activeCanvas?.id).toBe('Nowa.canvas');
  });

  it('keeps on the screen a card put there before all of it was read', async () => {
    files.second.clear();
    const call = files.client.call.bind(files.client);
    vi.spyOn(files.client, 'call').mockImplementation(async (method, params) => {
      const answer = await call(method, params);
      if (method === 'templates.list') await new Promise((r) => setTimeout(r, 900));
      return answer;
    });
    act(() => void store().openVault(DRUGI));
    await waitFor(() => expect(store().vaultPath).toBe(DRUGI));
    await act(() => new Promise((r) => setTimeout(r, 100)));
    addCard();
    await waitFor(() => expect(files.saves).toHaveLength(1));
    await aMoment();
    await aMoment();
    expect(screen.getByText('Nowa karta')).toBeInTheDocument();
  });

  it('keeps a card put there before a new notebook was told of', async () => {
    files.second.clear();
    const letGo = files.holdReadsOf('canvas-main');
    act(() => void store().createVault('Drugi', DRUGI));
    await waitFor(() => expect(screen.queryByText('Żółw')).not.toBeInTheDocument());
    expect(store().vaultPath).toBe(DRUGI);
    addCard();
    await act(() => new Promise((r) => setTimeout(r, 300)));
    await letGo();
    await waitFor(() =>
      expect(files.second.get('canvas-main.canvas')?.nodes.map((n) => n.text)).toEqual(['Nowa karta']),
    );
  });

  it('is there again after a notebook that has none', async () => {
    files.second.clear();
    await open(DRUGI);
    await aMoment();
    await open(VAULT);
    expect(await screen.findByText('Żółw')).toBeInTheDocument();
    await open(DRUGI);
    await aMoment();
    await open(VAULT);
    expect(await screen.findByText('Żółw')).toBeInTheDocument();
  });

  it('stays when its notebook is opened again, as its file is now', async () => {
    await show(REMONT);
    files.tellNothing();
    await files.write(board(REMONT, 'Remont', 'Kafelki', 'Fuga'));
    await open(VAULT);
    expect(await screen.findByText('Fuga')).toBeInTheDocument();
    await aMoment();
    expect(store().activeCanvas?.id).toBe(REMONT);
  });

  it('is the first one again when its file is gone meanwhile', async () => {
    await show(REMONT);
    await act(() => store().navigate({ destination: 'journal' }));
    files.files.delete(REMONT);
    await act(async () => files.tell());
    await act(() => store().navigate({ destination: 'canvas' }));
    expect(await screen.findByText('Żółw')).toBeInTheDocument();
    expect(store().activeCanvas?.id).toBe(OGROD);
  });

  it('is the one a link asks for before the boards are listed, though it has no file yet', async () => {
    await act(() => store().navigate({ destination: 'journal' }));
    const letLists = files.holdLists();
    await act(() => store().navigate({ destination: 'canvas' }));
    const letGo = files.holdReadsOf('Nowa.canvas');
    await act(() => store().navigate({ destination: 'canvas', canvasId: 'Nowa.canvas' }));
    await letLists();
    await letGo();
    await aMoment();
    expect(store().activeCanvas?.id).toBe('Nowa.canvas');
  });

  it('stays when it was opened by a name the list does not have', async () => {
    // (As `x` for the file `canvases/x.canvas`.)
    files.files.set('Skrót.canvas', board('Skrót.canvas', 'Skrót', 'Pod krótką nazwą'));
    files.unlisted.add('Skrót.canvas');
    await show('Skrót');
    await act(() => store().navigate({ destination: 'journal' }));
    await act(() => store().navigate({ destination: 'canvas' }));
    await aMoment();
    expect(screen.getByText('Pod krótką nazwą')).toBeInTheDocument();
  });

  it('stays when the window starts again', async () => {
    await show(REMONT);
    await files.isOpen(VAULT);
    await act(() => store().bootstrap());
    await aMoment();
    expect(store().activeCanvas?.id).toBe(REMONT);
    expect(screen.getByText('Kafelki')).toBeInTheDocument();
  });

  it('is not taken for one of the notebook a start finds open', async () => {
    const letMain = files.holdReadsOf('canvas-main');
    const letOgrod = files.holdReadsOf(OGROD);
    const lists = files.holdLists();
    await files.isOpen(DRUGI);
    let started!: Promise<unknown>;
    act(() => {
      started = store().bootstrap();
    });
    await waitFor(() => expect(store().vaultPath).toBe(DRUGI));
    await aMoment();
    expect(screen.queryByText('Żółw')).not.toBeInTheDocument();
    await lists();
    await letMain();
    await letOgrod();
    await act(() => started);
    expect(await screen.findByText('Z drugiego notatnika')).toBeInTheDocument();
    expect(files.saves).toEqual([]);
  });
});

describe('the first board of the list, where none is open', () => {
  /** The view is opened with no board, as from the rail. */
  const openNone = async () => {
    await goTo('journal');
    await act(async () => useAppStore.setState({ activeCanvas: null }));
    await goTo('canvas');
  };

  it('says that it cannot be read', async () => {
    files.refuse(new RpcCallError('Damaged', 'canvas_unreadable'));
    await openNone();
    await waitFor(() =>
      expect(toastTexts()).toEqual([
        'Nie udało się otworzyć tablicy „Ogród” (jej plik jest uszkodzony albo niepełny).',
      ]),
    );
  });

  it('is said to be unreadable also when a link leads to it', async () => {
    await show(REMONT);
    files.refuse(new RpcCallError('Damaged', 'canvas_unreadable'));
    await act(() => store().navigate({ destination: 'canvas', canvasId: OGROD }));
    await waitFor(() =>
      expect(toastTexts()).toEqual([
        'Nie udało się otworzyć tablicy „Ogród” (jej plik jest uszkodzony albo niepełny).',
      ]),
    );
    expect(screen.getByText('Kafelki')).toBeInTheDocument();
  });

  it('opens in every notebook, also where it is called the same', async () => {
    await openNone();
    expect(await screen.findByText('Żółw')).toBeInTheDocument();
    files.files.set(OGROD, board(OGROD, 'Ogród', 'Z drugiego notatnika'));
    await act(async () => useAppStore.setState({ vaultPath: DRUGI, activeCanvas: null }));
    expect(await screen.findByText('Z drugiego notatnika')).toBeInTheDocument();
  });
});

describe('a card in which something is composed', () => {
  it('gets no other text before the end of it', async () => {
    const field = typeInto('Ogród-1');
    fireEvent.compositionStart(field);
    const [turtle, ...others] = files.file().nodes;
    await files.write({ ...files.file(), nodes: [{ ...turtle!, text: 'Z telefonu' }, ...others] });
    await waitFor(() => expect(store().activeCanvas?.nodes[0]?.text).toBe('Z telefonu'));
    expect(field).toHaveValue('Żółw');
    fireEvent.compositionEnd(field);
    await waitFor(() => expect(field).toHaveValue('Z telefonu'));
  });

  it('is left with nobody told of the end, and shows what waited for it', async () => {
    const field = typeInto('Ogród-1');
    fireEvent.compositionStart(field);
    await files.write({ ...files.file(), nodes: [...files.file().nodes, card('telefon', 'Z telefonu')] });
    await waitFor(() => expect(store().activeCanvas?.nodes).toHaveLength(3));
    expect(screen.queryByText('Z telefonu')).not.toBeInTheDocument();
    fireEvent.blur(field);
    expect(await screen.findByText('Z telefonu')).toBeInTheDocument();
  });
});

describe('a board on the screen', () => {
  it('gives way to one that is there when its file goes while it is open', async () => {
    await show(REMONT);
    files.files.delete(REMONT);
    files.files.set('Remont 2.canvas', board('Remont 2.canvas', 'Remont 2', 'Kafelki'));
    await act(async () => files.tell());
    expect(await screen.findByText('Żółw')).toBeInTheDocument();
    const names = within(screen.getByLabelText('Wybierz tablicę Canvas')).getAllByRole('option');
    expect(names.map((o) => o.textContent)).toEqual(['Ogród', 'Remont 2']);
  });

  it('stays, with its undo, when its file is away for a moment (a sync that replaces it)', async () => {
    await show(REMONT);
    addCard();
    await waitFor(() => expect(files.texts(REMONT)).toContain('Nowa karta'));
    await aMoment();
    const was = files.file(REMONT);
    files.files.delete(REMONT);
    await act(async () => files.tell());
    await aMoment();
    await files.write(was);
    await aMoment();
    expect(store().activeCanvas?.id).toBe(REMONT);
    expect(screen.getByTestId('canvas-undo-btn')).toBeEnabled();
  });

  it('stays when another program takes all of its cards away', async () => {
    await show(REMONT);
    await files.write(board(REMONT, 'Remont'));
    await aMoment();
    expect(store().activeCanvas?.id).toBe(REMONT);
  });

  it('opens also when it is asked for twice', async () => {
    await act(() => store().navigate({ destination: 'journal' }));
    act(() => useAppStore.setState({ activeCanvas: null }));
    const letGo = files.holdReadsOf(OGROD);
    await act(() => store().navigate({ destination: 'canvas' }));
    await waitFor(() => expect(store().canvasRequestedId).toBe(OGROD));
    await act(() => store().navigate({ destination: 'canvas' }));
    await letGo();
    expect(await screen.findByText('Żółw')).toBeInTheDocument();
  });

  it('has beside it in the list a board another program makes', async () => {
    const names = () =>
      within(screen.getByLabelText('Wybierz tablicę Canvas')).getAllByRole('option').map((o) => o.textContent);
    await waitFor(() => expect(names()).toEqual(['Ogród', 'Remont']));
    files.files.set('Łąka.canvas', board('Łąka.canvas', 'Łąka', 'Ćma'));
    await act(async () => files.tell());
    await waitFor(() => expect(names()).toEqual(['Ogród', 'Remont', 'Łąka']));
    expect(screen.getByText('Żółw')).toBeInTheDocument();
  });
});
