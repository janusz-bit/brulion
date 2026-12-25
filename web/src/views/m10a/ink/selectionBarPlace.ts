import { useEffect, useLayoutEffect, useReducer, type RefObject } from 'react';
import { useAppStore } from '@/store/appStore';
import { inWindow, type View } from './canvasView';

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Between the bar and the selection, the edges and what lies over the canvas (`--brulion-space-2`). */
const GAP = 8;

/** What a finger needs of a selection to take hold of it: this much around its middle. */
const GRIP = 48;

/** The tools over a canvas. */
const TOOLS = '.ink-dock:not(.ink-dock--inline)';

/** What else always lies over a canvas: the zoom and a pen's badges. */
const ZOOM = '.ink-zoom, .ink-status';

/** What the user opens over a canvas, on a phone over most of it: the style of the strokes. */
const PANELS = '.ink-panel';

/** The navigation at the bottom of a phone, over the views and under a dialog. */
const NAVIGATION = '.mobile-pill';

/** "Close" and "Save" at the lower edge of the dialog, on a phone over what scrolls there. */
const ACTIONS = '.drawing-board__footer-actions';

const isApart = (a: Box, b: Box, gap = GAP) =>
  a.x >= b.x + b.width + gap ||
  b.x >= a.x + a.width + gap ||
  a.y >= b.y + b.height + gap ||
  b.y >= a.y + a.height + gap;

/** The middle of `selection`, which a finger drags it by. */
function gripOf({ x, y, width, height }: Box): Box {
  const [w, h] = [Math.min(width, GRIP), Math.min(height, GRIP)];
  return { x: x + (width - w) / 2, y: y + (height - h) / 2, width: w, height: h };
}

/**
 * Where the bar of a selection stands: centred above `selection`, below it when there is no room,
 * always whole in the `area` of the canvas that is seen, and clear of the `controls` and `messages`
 * there, and of the open `panels`. With no room at either (a selection as large as the canvas) it
 * stands at the top, under the tools. When there is no such place, it may cover a message, which goes
 * in seconds, and then lie under a panel, which the user closes, but not at a control: `null` when too
 * little of the canvas is seen for that. Only where it would lie over the middle of a selection
 * hardly higher than itself (leaving less than a finger's hold of it seen above or below), which a
 * finger could not move then, it covers the `zoom` instead, or else the `tools`: both are there
 * again once nothing is selected. (`selection` is `null` when its place is not known.)
 */
export function placeSelectionBar(
  { width, height }: { width: number; height: number },
  area: Box,
  {
    tools = [],
    zoom = [],
    controls = [],
    messages = [],
    panels = [],
  }: Partial<Record<'tools' | 'zoom' | 'controls' | 'messages' | 'panels', Box[]>>,
  selection: Box | null,
): { x: number; y: number } | null {
  const highest = area.y + GAP;
  const lowest = area.y + area.height - height - GAP;
  const leftmost = area.x + GAP;
  const rightmost = area.x + area.width - width - GAP;
  const middle = selection ? selection.x + selection.width / 2 : area.x + area.width / 2;
  const centred = Math.round(Math.max(leftmost, Math.min(middle - width / 2, rightmost)));

  const beside = selection
    ? [selection.y - GAP - height, selection.y + selection.height + GAP].map(Math.round)
    : [];
  // (Of a larger one enough is left beside the bar.)
  const grip = selection && selection.height < height + 2 * GRIP ? gripOf(selection) : null;
  const clearOf = (taken: Box[], keepsGrip = true) => {
    // From the top: the edge, then right under each thing that may be in the way. From the bottom the
    // same, right above each.
    const fromTheTop = [highest, ...taken.map((box) => box.y + box.height + GAP)]
      .map(Math.ceil)
      .sort((a, b) => a - b);
    const fromTheBottom = [lowest, ...taken.map((box) => box.y - height - GAP)]
      .map(Math.floor)
      .sort((a, b) => b - a);
    const ys = [...beside, ...fromTheTop, ...fromTheBottom].filter((y) => y >= highest && y <= lowest);
    // Beside the thing in the way (the zoom, in a low strip) only where the middle has no place.
    const aside = [
      ...taken.flatMap((box) => [box.x + box.width + GAP, box.x - width - GAP]),
      ...(keepsGrip && grip ? [grip.x + grip.width, grip.x - width] : []),
    ]
      .map((x) => (x > centred ? Math.ceil(x) : Math.floor(x)))
      .filter((x) => x >= leftmost && x <= rightmost)
      .sort((a, b) => Math.abs(a - centred) - Math.abs(b - centred));
    for (const x of [centred, ...aside]) {
      const y = ys.find((y) => {
        const bar = { x, y, width, height };
        if (keepsGrip && grip && !isApart(bar, grip, 0)) return false;
        return taken.every((box) => isApart(bar, box));
      });
      if (y !== undefined) return { x, y };
    }
    return null;
  };
  const fixed = [...tools, ...zoom, ...controls];
  const place =
    clearOf([...fixed, ...panels, ...messages]) ??
    clearOf([...fixed, ...panels]) ??
    clearOf(fixed);
  if (place) return place;
  const overGrip =
    clearOf([...fixed, ...panels, ...messages], false) ??
    clearOf([...fixed, ...panels], false) ??
    clearOf(fixed, false);
  if (!overGrip) return null;
  const leavesGrip = (bar: Box) => {
    if (!selection) return false;
    const top = Math.max(selection.y, area.y);
    const bottom = Math.min(selection.y + selection.height, area.y + area.height);
    return Math.max(bar.y - top, bottom - (bar.y + bar.height)) >= GRIP;
  };
  if (leavesGrip({ ...overGrip, width, height })) return overGrip;
  return (
    clearOf([...tools, ...controls, ...panels, ...messages]) ??
    clearOf([...tools, ...controls]) ??
    clearOf(controls) ??
    overGrip
  );
}

/** The part of `element` that is seen: in a low window the board scrolls, and its canvas with it. */
function seenPart(element: Element): Box {
  let { left, top, right, bottom } = element.getBoundingClientRect();
  const cutBy = (box: { left: number; top: number; right: number; bottom: number }) => {
    left = Math.max(left, box.left);
    top = Math.max(top, box.top);
    right = Math.min(right, box.right);
    bottom = Math.min(bottom, box.bottom);
  };
  // (Less than the window while a phone's keyboard lies over it.)
  const seen = window.visualViewport;
  const [x, y] = [seen?.offsetLeft ?? 0, seen?.offsetTop ?? 0];
  cutBy({
    left: x,
    top: y,
    right: x + (seen?.width ?? window.innerWidth),
    bottom: y + (seen?.height ?? window.innerHeight),
  });
  for (let around = element.parentElement; around; around = around.parentElement) {
    if (/auto|scroll|hidden|clip/.test(getComputedStyle(around).overflowY)) {
      cutBy(around.getBoundingClientRect());
    }
  }
  return { x: left, y: top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
}

const isOnScreen = ({ width, height }: Box) => width > 0 && height > 0;
const boxesOf = (elements: Iterable<Element>) =>
  [...elements].map((element): Box => element.getBoundingClientRect()).filter(isOnScreen);

/**
 * Keeps the bar of what is selected at `bounds` in its place (`placeSelectionBar`) on `canvas`, which
 * shows `view` of the drawing.
 */
export function useSelectionBarPlace(
  barRef: RefObject<HTMLDivElement | null>,
  canvas: RefObject<SVGSVGElement | null>,
  view: View,
  bounds: Box | null,
): void {
  const [, placeAgain] = useReducer((n: number) => n + 1, 0);
  // A message comes and goes while the selection stays.
  useAppStore((s) => s.toasts);

  // (After every render: the drawing, the zoom, the tools and the messages all may have moved.)
  useLayoutEffect(() => {
    const bar = barRef.current;
    const stage = bar?.closest('.ink-stage');
    if (!bar || !stage) return;
    // A message on this canvas may be covered. One in the corner of the window lies over all.
    const messages = [...document.querySelectorAll('.b-toast')];
    const place = placeSelectionBar(
      bar.getBoundingClientRect(),
      seenPart(stage),
      {
        tools: boxesOf(stage.querySelectorAll(TOOLS)),
        zoom: boxesOf(stage.querySelectorAll(ZOOM)),
        controls: boxesOf([
          ...messages.filter((message) => !stage.contains(message)),
          ...(stage.closest('.b-modal')?.querySelectorAll(ACTIONS) ??
            document.querySelectorAll(NAVIGATION)),
        ]),
        panels: boxesOf(stage.parentElement?.querySelectorAll(PANELS) ?? []),
        messages: boxesOf(messages.filter((message) => stage.contains(message))),
      },
      bounds && canvas.current && inWindow(canvas.current.getBoundingClientRect(), view, bounds),
    );
    bar.style.visibility = place ? '' : 'hidden';
    if (!place) return;
    const origin = stage.getBoundingClientRect();
    bar.style.left = `${place.x - origin.left - stage.clientLeft}px`;
    bar.style.top = `${place.y - origin.top - stage.clientTop}px`;
  });

  const isShown = bounds !== null;
  useEffect(() => {
    const stage = barRef.current?.closest('.ink-stage');
    if (!isShown || !stage) return;
    // (The board that scrolls is an ancestor, and its event does not bubble.)
    document.addEventListener('scroll', placeAgain, { capture: true, passive: true });
    // The window's height, and a phone's keyboard: the canvas may keep its size, and scroll.
    window.addEventListener('resize', placeAgain);
    window.visualViewport?.addEventListener('resize', placeAgain);
    window.visualViewport?.addEventListener('scroll', placeAgain);
    const observer =
      typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => placeAgain());
    observer?.observe(stage);
    return () => {
      document.removeEventListener('scroll', placeAgain, { capture: true });
      window.removeEventListener('resize', placeAgain);
      window.visualViewport?.removeEventListener('resize', placeAgain);
      window.visualViewport?.removeEventListener('scroll', placeAgain);
      observer?.disconnect();
    };
  }, [barRef, isShown]);
}
