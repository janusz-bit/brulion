/**
 * Tells a pointer that moves from one that rests. A list that appears, scrolls or changes under a
 * resting pointer gets `mouseenter` for the row there (and in some engines a `mousemove` at the
 * same place). Selecting that row would make Enter run something nobody pointed at, so the lists
 * that keep the keyboard in a text field select in `onMouseMove`, and only when the pointer moved.
 */

/** Where the pointer is; null when it is not known. */
let last: { x: number; y: number } | null = null;
let moved = false;

if (typeof window !== 'undefined') {
  // What opens and changes these lists: a key, a click, text written without a key; and a window
  // left and come back to with a list open. The place known until then may be an old one (the
  // pointer was over another window, a finger or the remote control pressed elsewhere since), so
  // the first `mousemove` after it only tells where the pointer is. A held key repeats while the
  // pointer moves, and changes nothing about that.
  const forget = (event: Event) => {
    if (!(event instanceof KeyboardEvent && event.repeat)) last = null;
  };
  window.addEventListener('keydown', forget, true);
  window.addEventListener('click', forget, true);
  window.addEventListener('input', forget, true);
  // Not in the capture phase: the window's own, and not those of every field in it.
  window.addEventListener('blur', forget);
  window.addEventListener('focus', forget);
  // Capture on `window`: before React hands the event to the rows.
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
