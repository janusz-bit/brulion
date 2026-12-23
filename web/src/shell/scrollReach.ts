/**
 * What a scroll can do for a control of which a part is hidden just now, for the layout probe's
 * `target-size` (docs/TAURI.md "Layout-health probe"). The part is past the edge of a scrolling
 * area around the control, or under something that does not scroll with it: a sticky footer, the
 * phone's pill. Then a finger meets the whole control a scroll further on, unless there is no
 * scroll left that way or no such room between the bars.
 *
 * All of it is worked out from the page as it stands: like the probe, this only reads.
 */

import { windowSize } from './domItems';
import type { Point } from './ipcDomInput';

type Side = 'left' | 'top' | 'right' | 'bottom';

export type Area = Record<Side, number>;

/** What cuts a control off: a scrolling or clipping area around it, or the window. */
export interface Clip {
  /** Null for the window, which the app never scrolls. */
  element: Element | null;
  /** The edges it cuts at, infinite along an axis it does not cut. */
  box: Area;
  /** How far a scroll can still move the control towards each side. */
  room: Area;
}

/** What lies over the control and does not scroll with it. */
interface Bar {
  box: Area;
  /**
   * Whether every scroll along the axis moves the control and not the bar: of a list in a list, the
   * outer one takes the bars of the inner one along. (True where nothing scrolls: no moves either.)
   */
  x: boolean;
  y: boolean;
}

/** From where to where scrolling may move the control along one axis; null: it cannot. */
type Moves = { from: number; to: number } | null;

type Axis = 'x' | 'y';

const SCROLLS = /^(auto|scroll)$/;

/** What an element shows of its content: its box without borders and scroll bars. */
function portOf(el: Element): Area {
  const rect = el.getBoundingClientRect();
  const left = rect.left + el.clientLeft;
  const top = rect.top + el.clientTop;
  return { left, top, right: left + el.clientWidth, bottom: top + el.clientHeight };
}

/** Whether the sticky `bar` is at the edge of `scroller` that holds it: elsewhere it scrolls along. */
function isHeld(bar: Element, scroller: Element, axis: Axis): boolean {
  const style = window.getComputedStyle(bar);
  const box = bar.getBoundingClientRect();
  const port = portOf(scroller);
  const around = window.getComputedStyle(scroller);
  const sides = axis === 'x' ? (['left', 'right'] as const) : (['top', 'bottom'] as const);
  return sides.some((side, end) => {
    const padding = Number.parseFloat(around.getPropertyValue(`padding-${side}`));
    // (`auto`: not a number, and so not held at that side.)
    const gap = (end === 0 ? 1 : -1) * (box[side] - port[side]) - Number.parseFloat(style[side]);
    // (Engines count from the edge of the padding or of what is inside it.)
    return Math.abs(gap) <= 1 || Math.abs(gap - padding) <= 1;
  });
}

/** What cuts `target` off, from the innermost outwards; the window is the last. */
export function clipsAround(target: Element): Clip[] {
  const clips: Clip[] = [];
  // The sticky boxes the control is in, up to the scrolling area that may hold them.
  let sticky: Element[] = [];
  for (let node = target; node.parentElement; node = node.parentElement) {
    const own = window.getComputedStyle(node);
    if (own.position === 'fixed') {
      // Laid out against the window: the areas around it do not clip it (`onScreen` says the same).
      break;
    }
    if (own.position === 'sticky') {
      sticky.push(node);
    }
    const around = node.parentElement;
    const { overflowX, overflowY } = window.getComputedStyle(around);
    const cutsX = overflowX !== 'visible';
    const cutsY = overflowY !== 'visible';
    if ((!cutsX && !cutsY) || (around.clientWidth === 0 && around.clientHeight === 0)) {
      // (An inline box has no size of its own and cuts nothing off, whatever its style says.)
      continue;
    }
    const port = portOf(around);
    const room = (overflow: string, axis: Axis, px: number): number =>
      // (A pixel is rounding, not something to scroll: the remote control has it so, too.)
      px > 1 && SCROLLS.test(overflow) && !sticky.some((bar) => isHeld(bar, around, axis)) ? px : 0;
    clips.push({
      element: around,
      box: {
        left: cutsX ? port.left : -Infinity,
        top: cutsY ? port.top : -Infinity,
        right: cutsX ? port.right : Infinity,
        bottom: cutsY ? port.bottom : Infinity,
      },
      room: {
        left: room(overflowX, 'x', around.scrollWidth - around.clientWidth - around.scrollLeft),
        top: room(overflowY, 'y', around.scrollHeight - around.clientHeight - around.scrollTop),
        right: room(overflowX, 'x', around.scrollLeft),
        bottom: room(overflowY, 'y', around.scrollTop),
      },
    });
    if (overflowX !== 'clip' && overflowY !== 'clip') {
      // (`clip` cuts and holds nothing: a sticky box in it sticks to the area around.)
      sticky = [];
    }
  }
  const { width, height } = windowSize();
  clips.push({
    element: null,
    box: { left: 0, top: 0, right: width, bottom: height },
    room: { left: 0, top: 0, right: 0, bottom: 0 },
  });
  return clips;
}

function holds(box: Area, { x, y }: Point): boolean {
  return x >= box.left && x < box.right && y >= box.top && y < box.bottom;
}

function moved(area: Area, dx: number, dy: number): Area {
  return {
    left: area.left + dx,
    top: area.top + dy,
    right: area.right + dx,
    bottom: area.bottom + dy,
  };
}

/** `area` without what is cut off it. */
export function cutTo(clips: readonly Clip[], area: Area): Area {
  let left = area;
  for (const { box } of clips) {
    left = {
      left: Math.max(left.left, box.left),
      top: Math.max(left.top, box.top),
      right: Math.min(left.right, box.right),
      bottom: Math.min(left.bottom, box.bottom),
    };
  }
  return left;
}

/** The whole pixels of `box`: those a hit test at their top left corner finds in it. */
function pixelsOf(box: Area): Area {
  return {
    left: Math.ceil(box.left),
    top: Math.ceil(box.top),
    right: Math.ceil(box.right),
    bottom: Math.ceil(box.bottom),
  };
}

/** The moves that bring `area` inside every clip along one axis, as far as each of them scrolls. */
function movesInto(
  clips: readonly Clip[],
  area: Area,
  start: 'left' | 'top',
  end: 'right' | 'bottom',
): Moves {
  let from = 0;
  let to = 0;
  for (const { box, room } of clips) {
    const cut = pixelsOf(box);
    from = Math.max(from - room[start], cut[start] - area[start]);
    to = Math.min(to + room[end], cut[end] - area[end]);
    if (from > to) {
      return null;
    }
  }
  return { from, to };
}

/** The part of `moves` between two bounds. */
function within(moves: Moves, from: number, to: number): Moves {
  const left = moves && { from: Math.max(moves.from, from), to: Math.min(moves.to, to) };
  return left && left.from <= left.to ? left : null;
}

/** The smallest of the moves. */
function smallest(moves: { from: number; to: number }): number {
  return Math.min(Math.max(0, moves.from), moves.to);
}

/**
 * The box of what a hit test finds at a point, when it stays there while `scroller` moves the
 * control along `axis`: a bar the area holds at its edge, something fixed in it, or something drawn
 * over it from outside. Null when it scrolls along (it is over the control wherever that is), and
 * for what only spills out of a bar, such as the enlarged area of one of its controls.
 */
function staysAt(point: Point, target: Element, scroller: Element, axis: Axis): Area | null {
  const hit = document.elementFromPoint(point.x, point.y);
  const inside = scroller.contains(hit);
  let bar: Element | null = null;
  for (let node = hit; node && !node.contains(target); node = node.parentElement) {
    const { position, pointerEvents } = window.getComputedStyle(node);
    const held = position === 'sticky' && isHeld(node, scroller, axis);
    if (inside ? position === 'fixed' || held : pointerEvents !== 'none') {
      bar = node;
    }
  }
  const box = bar?.getBoundingClientRect();
  return box && holds(box, point) ? pixelsOf(box) : null;
}

/** The part of a control's area that is hidden now, and whether scrolling uncovers it. */
class HiddenPart {
  private readonly bars: Bar[] = [];
  private readonly area: Area;
  private readonly scrollersX: Element[];
  private readonly scrollersY: Element[];

  constructor(
    private readonly target: Element,
    private readonly clips: readonly Clip[],
    private readonly points: readonly Point[],
  ) {
    const xs = points.map(({ x }) => x);
    const ys = points.map(({ y }) => y);
    this.area = {
      left: Math.min(...xs),
      top: Math.min(...ys),
      right: Math.max(...xs) + 1,
      bottom: Math.max(...ys) + 1,
    };
    const scrolling = (a: Side, b: Side): Element[] =>
      clips.flatMap(({ element, room }) => (element && room[a] + room[b] > 0 ? [element] : []));
    this.scrollersX = scrolling('left', 'right');
    this.scrollersY = scrolling('top', 'bottom');
  }

  /** What stays at a point while each of the scrolling areas moves the control. */
  private staying(point: Point): { x: Array<Area | null>; y: Array<Area | null> } {
    const along = (axis: Axis) => (scroller: Element) => staysAt(point, this.target, scroller, axis);
    return { x: this.scrollersX.map(along('x')), y: this.scrollersY.map(along('y')) };
  }

  /** Whether the point, which is not the control's, is cut off or under a bar. */
  isHidden(point: Point): boolean {
    if (!this.clips.every(({ box }) => holds(box, point))) {
      return true;
    }
    const { x, y } = this.staying(point);
    const box = [...x, ...y].find((found) => found !== null);
    if (!box) {
      return false;
    }
    this.bars.push({ box, x: x.every(Boolean), y: y.every(Boolean) });
    return true;
  }

  /** Whether scrolling brings the whole area where nothing hides it. */
  canBeShown(): boolean {
    return this.clears(
      movesInto(this.clips, this.area, 'left', 'right'),
      movesInto(this.clips, this.area, 'top', 'bottom'),
    );
  }

  /**
   * Whether one of the moves leaves the area clear; round a bar in the way it goes on any side. It
   * ends: the moves left are clear of that bar, so no bar comes twice.
   */
  private clears(x: Moves, y: Moves): boolean {
    if (!x || !y) {
      return false;
    }
    const bar = this.barAfter(smallest(x), smallest(y));
    if (!bar) {
      return true;
    }
    const { box } = bar;
    const { area } = this;
    return (
      (bar.y &&
        (this.clears(x, within(y, -Infinity, box.top - area.bottom)) ||
          this.clears(x, within(y, box.bottom - area.top, Infinity)))) ||
      (bar.x &&
        (this.clears(within(x, -Infinity, box.left - area.right), y) ||
          this.clears(within(x, box.right - area.left, Infinity), y)))
    );
  }

  /** What is still over the area once the control is moved by (dx, dy). */
  private barAfter(dx: number, dy: number): Bar | null {
    const known = this.bars.find((bar) => {
      const at = moved(this.area, bar.x ? dx : 0, bar.y ? dy : 0);
      const { box } = bar;
      return at.left < box.right && box.left < at.right && at.top < box.bottom && box.top < at.bottom;
    });
    if (known) {
      return known;
    }
    for (const point of this.points) {
      const { x, y } = this.staying({ x: point.x + dx, y: point.y + dy });
      // (What one of the moves takes along is no bar there.)
      const all = [...(dx === 0 ? [] : x), ...(dy === 0 ? [] : y)];
      const box = all[0];
      if (box && all.every(Boolean)) {
        const bar = { box, x: x.every(Boolean), y: y.every(Boolean) };
        this.bars.push(bar);
        return bar;
      }
    }
    return null;
  }
}

/**
 * How a finger meets the control at `points`, the pixels of the area it needs:
 *
 *  - `whole`: at all of them;
 *  - `cut`: at all that are in view, and scrolling brings the others into view;
 *  - `no`: something else is at one of them, wherever the control is scrolled to.
 */
export function meetsAt(
  target: Element,
  clips: readonly Clip[],
  points: readonly Point[],
): 'whole' | 'cut' | 'no' {
  const missed = points.filter(({ x, y }) => !target.contains(document.elementFromPoint(x, y)));
  if (missed.length === 0) {
    return 'whole';
  }
  const hidden = new HiddenPart(target, clips, points);
  return missed.every((point) => hidden.isHidden(point)) && hidden.canBeShown() ? 'cut' : 'no';
}
