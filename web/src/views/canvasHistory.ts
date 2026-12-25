import type { CanvasDocument } from '@/rpc';

/**
 * The undo of a board that others change too. A step is what the user did, as the board before and
 * after it. Undoing one puts just that back onto the board as it is by now: a card another device
 * added since stays, and one it deleted is not made again.
 */
interface BoardStep {
  before: CanvasDocument;
  after: CanvasDocument;
}

export interface BoardHistory {
  doc: CanvasDocument;
  /**
   * What was done, the last at the end. Text typed on while the board changed from outside is one
   * step of several parts.
   */
  past: BoardStep[][];
  /** What was undone, the next to be done again at the end. */
  future: BoardStep[][];
  /** The parts of the step going on: a card is dragged or typed into. */
  going: BoardStep[] | null;
}

const HISTORY_LIMIT = 100;

export function boardHistory(doc: CanvasDocument): BoardHistory {
  return { doc, past: [], future: [], going: null };
}

/** From here to `endStep` all changes are one step. */
export function beginStep(history: BoardHistory): BoardHistory {
  const { doc, ...rest } = endStep(history);
  return { ...rest, doc, going: [{ before: doc, after: doc }] };
}

export function endStep(history: BoardHistory): BoardHistory {
  const parts = history.going?.filter(({ before, after }) => before !== after) ?? [];
  if (parts.length === 0) return history.going ? { ...history, going: null } : history;
  return {
    ...history,
    past: [...history.past, parts].slice(-HISTORY_LIMIT),
    future: [],
    going: null,
  };
}

/** A change of its own: a card added, a colour. */
export function pushStep(history: BoardHistory, after: CanvasDocument): BoardHistory {
  return endStep(growStep(beginStep(history), after));
}

/** A change within the step going on; without one it cannot be undone (an edge's label). */
export function growStep(history: BoardHistory, doc: CanvasDocument): BoardHistory {
  const last = history.going?.at(-1);
  const going = last
    ? [...history.going!.slice(0, -1), { before: last.before, after: doc }]
    : null;
  return { ...history, doc, going };
}

/** The board as its file has it, with what came in from elsewhere: nothing to undo. */
export function takeFromFile(history: BoardHistory, doc: CanvasDocument): BoardHistory {
  if (isSameBoard(history.doc, doc)) return history;
  const going = history.going && [...history.going, { before: doc, after: doc }];
  return { ...history, doc, going };
}

export function undoStep(history: BoardHistory): BoardHistory {
  const { doc, past, future } = endStep(history);
  const parts = past.at(-1);
  if (!parts) return history;
  return {
    doc: parts.reduceRight((now, { before, after }) => redo(now, after, before), doc),
    past: past.slice(0, -1),
    future: [...future, parts],
    going: null,
  };
}

export function redoStep(history: BoardHistory): BoardHistory {
  const { doc, past, future } = endStep(history);
  const parts = future.at(-1);
  if (!parts) return history;
  return {
    doc: parts.reduce((now, { before, after }) => redo(now, before, after), doc),
    past: [...past, parts],
    future: future.slice(0, -1),
    going: null,
  };
}

/** `doc` with what makes `to` of `from`. */
function redo(doc: CanvasDocument, from: CanvasDocument, to: CanvasDocument): CanvasDocument {
  if (doc === from) return to;
  const nodes = redoItems(doc.nodes, from.nodes, to.nodes);
  const there = new Set(nodes.map((n) => n.id));
  const left = new Set(from.nodes.filter((n) => !there.has(n.id)).map((n) => n.id));
  const isWhole = (e: { fromNode: string; toNode: string }) =>
    !left.has(e.fromNode) && !left.has(e.toNode);
  const edges = redoItems(doc.edges, from.edges, to.edges).filter(isWhole);
  const portalEdges = redoItems(
    doc.interdimensionalEdges ?? [],
    from.interdimensionalEdges ?? [],
    to.interdimensionalEdges ?? [],
  );
  return {
    ...doc,
    nodes,
    edges,
    ...(doc.interdimensionalEdges || portalEdges.length > 0
      ? { interdimensionalEdges: portalEdges }
      : {}),
  };
}

function redoItems<T extends { id: string }>(items: T[], from: T[], to: T[]): T[] {
  if (from === to) return items;
  const was = new Map(from.map((item) => [item.id, item]));
  const will = new Map(to.map((item) => [item.id, item]));
  const out = items.flatMap((item) => {
    const before = was.get(item.id);
    const after = will.get(item.id);
    if (!before || before === after) return [item];
    return after ? [redoFields(item, before, after)] : [];
  });
  // What comes back goes before the item it stood before.
  const there = new Set(out.map((item) => item.id));
  let next: string | null = null;
  for (const item of [...to].reverse()) {
    if (!was.has(item.id) && !there.has(item.id)) {
      const at = next === null ? out.length : out.findIndex(({ id }) => id === next);
      out.splice(at, 0, item);
      there.add(item.id);
    }
    if (there.has(item.id)) next = item.id;
  }
  return out;
}

function redoFields<T extends object>(item: T, before: T, after: T): T {
  const out = { ...item };
  for (const key of new Set([...Object.keys(before), ...Object.keys(after)]) as Set<keyof T>) {
    if (before[key] !== after[key]) out[key] = after[key];
  }
  return out;
}

/** Whether both show the same (a value left out is as good as `undefined`). */
export function isSameBoard(a: CanvasDocument, b: CanvasDocument): boolean {
  return isSame(a, b);
}

function isSame(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    return (
      Array.isArray(a) &&
      Array.isArray(b) &&
      a.length === b.length &&
      a.every((item, i) => isSame(item, b[i]))
    );
  }
  const [one, other] = [a as Record<string, unknown>, b as Record<string, unknown>];
  return (
    Object.keys(one).every((key) => isSame(one[key], other[key])) &&
    Object.keys(other).every((key) => one[key] !== undefined || other[key] === undefined)
  );
}
