import { describe, expect, it } from 'vitest';
import type { CanvasDocument, CanvasEdge, CanvasNode } from '@/rpc';
import {
  beginStep,
  boardHistory,
  endStep,
  growStep,
  isSameBoard,
  pushStep,
  redoStep,
  takeFromFile,
  undoStep,
} from './canvasHistory';

const card = (id: string, more: Partial<CanvasNode> = {}): CanvasNode => ({
  id,
  kind: 'text',
  x: 0,
  y: 0,
  width: 200,
  height: 100,
  text: id,
  ...more,
});
const edge = (id: string, fromNode: string, toNode: string): CanvasEdge => ({ id, fromNode, toNode });
const board = (nodes: CanvasNode[], edges: CanvasEdge[] = []): CanvasDocument => ({
  id: 'Ogród.canvas',
  title: 'Ogród',
  nodes,
  edges,
});
const ids = ({ nodes }: CanvasDocument) => nodes.map((n) => n.id);
const without = (doc: CanvasDocument, id: string): CanvasDocument => ({
  ...doc,
  nodes: doc.nodes.filter((n) => n.id !== id),
  edges: doc.edges.filter((e) => e.fromNode !== id && e.toNode !== id),
});
const withCard = (doc: CanvasDocument, node: CanvasNode): CanvasDocument => ({
  ...doc,
  nodes: [...doc.nodes, node],
});
const changed = (doc: CanvasDocument, id: string, more: Partial<CanvasNode>): CanvasDocument => ({
  ...doc,
  nodes: doc.nodes.map((n) => (n.id === id ? { ...n, ...more } : n)),
});

const START = board([card('żółw'), card('łąka'), card('grab')], [edge('e', 'żółw', 'łąka')]);

describe('the undo of a board', () => {
  it('goes back and forward through what the user did', () => {
    const first = withCard(START, card('nowa'));
    const second = without(first, 'żółw');
    const done = pushStep(pushStep(boardHistory(START), first), second);
    const once = undoStep(done);
    expect(once.doc).toBe(first);
    expect(undoStep(once).doc).toBe(START);
    expect(redoStep(redoStep(undoStep(once))).doc).toBe(second);
    expect(pushStep(once, second).future).toEqual([]);
    expect(undoStep(boardHistory(START)).doc).toBe(START);
  });

  it('keeps what came in from elsewhere since', () => {
    const mine = pushStep(boardHistory(START), withCard(START, card('nowa')));
    const merged = changed(withCard(mine.doc, card('telefon')), 'łąka', { text: 'łąka w maju' });
    const undone = undoStep(takeFromFile(mine, merged));
    expect(ids(undone.doc)).toEqual(['żółw', 'łąka', 'grab', 'telefon']);
    expect(undone.doc.nodes[1]!.text).toBe('łąka w maju');
    expect(ids(redoStep(undone).doc)).toEqual(['żółw', 'łąka', 'grab', 'telefon', 'nowa']);
  });

  it('puts a deleted card back in its place, with its edges', () => {
    const deleted = pushStep(boardHistory(START), without(START, 'żółw'));
    const merged = withCard(deleted.doc, card('telefon'));
    const { doc } = undoStep(takeFromFile(deleted, merged));
    expect(ids(doc)).toEqual(['żółw', 'łąka', 'grab', 'telefon']);
    expect(doc.edges.map((e) => e.id)).toEqual(['e']);
  });

  it('takes back its own field of a card that another device changed too', () => {
    const moved = pushStep(boardHistory(START), changed(START, 'żółw', { x: 300 }));
    const merged = changed(moved.doc, 'żółw', { text: 'żółw śpi', color: '4' });
    const { doc } = undoStep(takeFromFile(moved, merged));
    expect(doc.nodes[0]).toMatchObject({ x: 0, text: 'żółw śpi', color: '4' });
  });

  it('makes nothing again that another device deleted', () => {
    const moved = pushStep(boardHistory(START), changed(START, 'żółw', { x: 300 }));
    const { doc } = undoStep(takeFromFile(moved, without(moved.doc, 'żółw')));
    expect(ids(doc)).toEqual(['łąka', 'grab']);
    const unlinked = pushStep(boardHistory(START), { ...START, edges: [] });
    const back = undoStep(takeFromFile(unlinked, without(unlinked.doc, 'żółw'))).doc;
    expect(back.edges).toEqual([]);
  });

  it('is one step for a text typed while the board changed from outside', () => {
    let history = beginStep(boardHistory(START));
    history = growStep(history, changed(history.doc, 'żółw', { text: 'żółw je' }));
    history = takeFromFile(history, withCard(history.doc, card('telefon')));
    history = growStep(history, changed(history.doc, 'żółw', { text: 'żółw je sałatę' }));
    history = endStep(history);
    expect(history.past).toHaveLength(1);
    const undone = undoStep(history);
    expect(undone.doc.nodes[0]!.text).toBe('żółw');
    expect(ids(undone.doc)).toContain('telefon');
    const again = redoStep(undone).doc;
    expect(again.nodes[0]!.text).toBe('żółw je sałatę');
    expect(ids(again)).toContain('telefon');
  });

  it('has no step for a card only looked into', () => {
    const history = endStep(beginStep(boardHistory(START)));
    expect(history.past).toEqual([]);
  });

  it('keeps a hundred steps', () => {
    let history = boardHistory(START);
    for (let i = 1; i <= 130; i += 1) {
      history = pushStep(history, changed(history.doc, 'żółw', { x: i }));
    }
    for (let i = 0; i < 200; i += 1) history = undoStep(history);
    expect(history.doc.nodes[0]!.x).toBe(30);
  });

  it('takes the answer of a save that says the same as no change', () => {
    const history = boardHistory(START);
    const echo = structuredClone(START);
    echo.nodes[0]!.color = undefined;
    expect(isSameBoard(START, echo)).toBe(true);
    expect(takeFromFile(history, echo)).toBe(history);
    expect(isSameBoard(START, changed(START, 'grab', { y: 1 }))).toBe(false);
    expect(isSameBoard(START, changed(START, 'grab', { color: '1' }))).toBe(false);
    expect(isSameBoard(changed(START, 'grab', { color: '1' }), START)).toBe(false);
  });
});
