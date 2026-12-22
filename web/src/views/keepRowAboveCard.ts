/** The gap kept between a selected row and the detail card docked below it. */
const GAP = 8;

/** The nearest ancestor that scrolls vertically. */
function scrollParent(el: Element): HTMLElement | null {
  for (let node = el.parentElement; node; node = node.parentElement) {
    const { overflowY } = window.getComputedStyle(node);
    if ((overflowY === 'auto' || overflowY === 'scroll') && node.scrollHeight > node.clientHeight) {
      return node;
    }
  }
  return null;
}

/**
 * The Tasks view's detail card docks to the bottom of the window when the centre column is too
 * narrow for it to stand beside the list (views-polish.css, `@container tasks-workspace`). It lies
 * over the lower part of the list, so a row picked there would be hidden by the card it opened:
 * the list scrolls by as little as it takes to bring the row above the card (never past the row's
 * own top). Returns the distance scrolled for a docked card.
 *
 * A card beside the list starts under the view's header, so in a low window its lower part is past
 * the window's edge (or under the phone's pill) until the list is scrolled: it is brought into view
 * by as little as that takes. In a window high enough, nothing moves.
 */
export function keepRowAboveCard(row: Element, card: Element): number {
  if (window.getComputedStyle(card).top !== 'auto') {
    // (The phone's sheet keeps the pill's room with `scroll-padding-bottom`, android-mobile.css.)
    card.scrollIntoView?.({ block: 'nearest' });
    return 0;
  }
  const parent = scrollParent(row);
  if (!parent) return 0;
  const rowBox = row.getBoundingClientRect();
  const cardBox = card.getBoundingClientRect();
  const viewport = parent.getBoundingClientRect();
  if (rowBox.height === 0 || cardBox.height === 0) return 0;
  // Only a row that the card covers (its bottom below the card's top) moves.
  const hidden = rowBox.bottom + GAP - cardBox.top;
  if (hidden <= 0 || rowBox.top >= cardBox.bottom) return 0;
  // Never so far that the row's own top leaves the window.
  const room = Math.max(0, rowBox.top - viewport.top - GAP);
  const delta = Math.min(hidden, room);
  if (delta <= 0) return 0;
  const before = parent.scrollTop;
  parent.scrollTop = before + delta;
  return parent.scrollTop - before;
}
