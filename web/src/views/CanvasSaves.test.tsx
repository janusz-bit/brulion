import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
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
import { clearAllSessionDrafts, unsavedDrafts } from '@/shell/sessionDrafts';
import { UnsavedSourceQuestion } from '@/shell/UnsavedSourceQuestion';
import { leaveWindow, useAppStore } from '@/store/appStore';
import { CanvasView } from './CanvasView';

// A board saves itself: a moment after each change, and at once when it is left. The guide promised
// it ("Canvas" → "Saving, sync and export"), and a card added before the journal was opened was gone.

const VAULT = '/notatnik';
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

/** A notebook of boards that another program can write into. */
function notebook() {
  const base = createMockTransport();
  const files = new Map([
    [OGROD, board(OGROD, 'Ogród', 'Żółw', 'Sałata')],
    [REMONT, board(REMONT, 'Remont', 'Kafelki')],
  ]);
  const saves: RpcParams<'canvas.save'>[] = [];
  const listeners = new Set<(event: ShellEvent) => void>();
  let refusal: RpcCallError | null = null;
  let held: Array<() => void> | null = null;
  let isQuiet = false;
  const tell = () => {
    if (isQuiet) return;
    const event: ShellEvent = { type: 'vault.changed', vaultPath: VAULT, reason: 'pages' };
    for (const listener of listeners) listener(event);
  };
  const answers = {
    'canvas.list': () => ({
      canvases: [...files.values()].map((doc) => ({
        id: doc.id,
        path: doc.id,
        title: doc.title,
        nodeCount: doc.nodes.length,
        edgeCount: 0,
        updatedAt: 'teraz',
      })),
    }),
    'canvas.read': ({ canvasId }: RpcParams<'canvas.read'>) =>
      ({ ...(files.get(pathOf(canvasId)) ?? board(canvasId, canvasId)), id: canvasId }),
    'canvas.save': async (params: RpcParams<'canvas.save'>) => {
      const sent = structuredClone(params);
      saves.push(sent);
      if (refusal) throw refusal;
      const id = pathOf(sent.canvas.id);
      const file = files.get(id);
      const saved = file && sent.base ? merge(sent.base, sent.canvas, file) : sent.canvas;
      files.set(id, { ...saved, id });
      if (held) await new Promise<void>((resolve) => held!.push(resolve));
      tell();
      return { ...saved, id: sent.canvas.id };
    },
  };
  const transport: RpcTransport = {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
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
    texts: (id = OGROD) => files.get(id)!.nodes.map((n) => n.text),
    file: (id = OGROD) => files.get(id)!,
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
    write: (doc: CanvasDocument) => act(async () => {
      files.set(doc.id, doc);
      tell();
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
  useAppStore.setState({
    client: files.client,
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
  clearAllSessionDrafts();
  useAppStore.setState({
    activeCanvas: null,
    toasts: [],
    lockStatus: { ...store().lockStatus, locked: false },
  });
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

  it('once for a card that is dragged, when it is let go of', async () => {
    pointer('pointerdown', node('Ogród-1'));
    const surface = screen.getByTestId('canvas-board');
    for (const x of [20, 60, 110]) {
      pointer('pointermove', surface, x);
      await act(() => new Promise((r) => setTimeout(r, 250)));
    }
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

describe('a save that is refused', () => {
  const damaged = new RpcCallError('Nothing was written.', 'canvas_unreadable');
  const said =
    'Nie udało się zapisać tablicy „Ogród” (jej plik jest uszkodzony albo zsynchronizowany tylko w części). Twoje zmiany zostają na tablicy, a zapis będzie ponawiany.';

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
      useAppStore.setState({ vaultPath: '/drugi', activeCanvas: null });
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
