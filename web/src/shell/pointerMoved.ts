/**
 * Tells a pointer that moves from one that rests. A list that appears, scrolls or changes under a
 * resting pointer gets `mouseenter` for the row there (and in some engines a `mousemove` at the
 * same place). Selecting that row would make Enter run something nobody pointed at, so the lists
 * that keep the keyboard in a text field select in `onMouseMove`, and only when the pointer moved.
 */

let last: { x: number; y: number } | null = null;
let moved = false;

if (typeof window !== 'undefined') {
  // From the start, so that a list knows where the pointer rested before it opened. Capture on
  // `window`: before React hands the event to the rows.
  window.addEventListener(
    'mousemove',
    (event) => {
      moved = last !== null && (last.x !== event.screenX || last.y !== event.screenY);
      last = { x: event.screenX, y: event.screenY };
    },
    true,
  );
}

/** Whether the `mousemove` being handled really moved the pointer. */
export function pointerMoved(): boolean {
  return moved;
}
