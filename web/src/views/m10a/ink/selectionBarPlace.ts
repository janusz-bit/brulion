import { useEffect, useLayoutEffect, useReducer, type RefObject } from 'react';
import { useAppStore } from '@/store/appStore';

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Between the bar and the selection, the edges and what lies over the canvas (`--brulion-space-2`). */
const GAP = 8;

/** What always lies over a canvas: the tools, the zoom and a pen's badges. */
const CONTROLS = '.ink-dock:not(.ink-dock--inline), .ink-zoom, .ink-status';

const isApart = (a: Box, b: Box) =>
  a.x >= b.x + b.width + GAP ||
  b.x >= a.x + a.width + GAP ||
  a.y >= b.y + b.height + GAP ||
  b.y >= a.y + a.height + GAP;

/**
 * Where the bar of a selection stands: centred above `selection`, below it when there is no room,
 * always whole in the `area` of the canvas that is seen, and clear of the `controls` and `messages`
 * there. With no room at either (a selection as large as the canvas) it stands at the top, under the
 * tools. When there is no such place, it may cover a message, which goes in seconds, but never a
 * control: `null` when too little of the canvas is seen for that. (`selection` is `null` when its
 * place is not known.)
 */
export function placeSelectionBar(
  bar: { width: number; height: number },
  area: Box,
  { controls, messages }: { controls: Box[]; messages: Box[] },
  selection: Box | null,
): { x: number; y: number } | null {
  const highest = area.y + GAP;
  const lowest = area.y + area.height - bar.height - GAP;
  const centre = selection ? selection.x + selection.width / 2 : area.x + area.width / 2;
  const rightmost = area.x + area.width - bar.width - GAP;
  const x = Math.round(Math.max(area.x + GAP, Math.min(centre - bar.width / 2, rightmost)));

  const beside = selection
    ? [selection.y - GAP - bar.height, selection.y + selection.height + GAP].map(Math.round)
    : [];
  const clearOf = (taken: Box[]) => {
    // From the top: the edge, then right under each thing that may be in the way.
    const fromTheTop = [highest, ...taken.map((box) => box.y + box.height + GAP)]
      .map(Math.ceil)
      .sort((a, b) => a - b);
    return [...beside, ...fromTheTop].find(
      (y) =>
        y >= highest && y <= lowest && taken.every((box) => isApart({ x, y, ...bar }, box)),
    );
  };
  const y = clearOf([...controls, ...messages]) ?? clearOf(controls);
  return y === undefined ? null : { x, y };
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

/** `bounds` of the drawing, as `canvas` shows them, in pixels of the window. */
function onScreen(canvas: SVGSVGElement, bounds: Box): Box | null {
  const matrix = canvas.getScreenCTM?.();
  if (!matrix) return null;
  const corner = (x: number, y: number) => new DOMPoint(x, y).matrixTransform(matrix);
  const from = corner(bounds.x, bounds.y);
  const to = corner(bounds.x + bounds.width, bounds.y + bounds.height);
  return { x: from.x, y: from.y, width: to.x - from.x, height: to.y - from.y };
}

/** Keeps the bar of what is selected at `bounds` on `canvas` in its place (`placeSelectionBar`). */
export function useSelectionBarPlace(
  barRef: RefObject<HTMLDivElement | null>,
  canvas: RefObject<SVGSVGElement | null>,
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
        controls: boxesOf([
          ...stage.querySelectorAll(CONTROLS),
          ...messages.filter((message) => !stage.contains(message)),
        ]),
        messages: boxesOf(messages.filter((message) => stage.contains(message))),
      },
      bounds && canvas.current && onScreen(canvas.current, bounds),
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
