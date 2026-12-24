/** The gap kept between a selected row and the detail card docked below it. */
const GAP = 8;

/** The nearest ancestor whose vertical overflow scrolls (even when its content fits). */
export function scrollPane(el: Element): HTMLElement | null {
  for (let node = el.parentElement; node; node = node.parentElement) {
    const { overflowY } = window.getComputedStyle(node);
    if (overflowY === 'auto' || overflowY === 'scroll') {
      return node;
    }
  }
  return null;
}

/** The nearest ancestor that scrolls vertically and currently has room to scroll. */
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
 * over the lower part of the list, so a row picked under or wholly below it would stay hidden by
 * the card it opened: the list scrolls by as little as it takes to bring the row above the card
 * (never past the row's own top). Returns the distance scrolled for a docked card.
 *
 * A `⛔` chip leads anywhere in the list: a picked row of which nothing is in the pane is brought
 * into it, beside the card as well.
 *
 * The docked card cannot rise above the list's own top. Where the list starts low (the filters are
 * open above it), the card would run past the window's lower edge: the list is scrolled first by what
 * the card lacks, within the same limit.
 *
 * A card beside the list starts under the view's header, so in a low window its lower part is past
 * the window's edge (or under the phone's pill) until the list is scrolled: it is brought into view
 * by as little as that takes. In a window high enough, nothing moves.
 *
 * `controls` is given when nothing was picked and what is above the list, or the pane, changed its
 * size: the controls the user works with there. One that is in the pane stays in it, like the row,
 * and the card may be cut off: it is the one that can wait.
 */
export function keepRowAboveCard(row: Element, card: Element, controls?: Element[]): number {
  const cardStyle = window.getComputedStyle(card);
  const docked = cardStyle.top === 'auto';
  if (!docked && !controls) {
    // (The phone's sheet keeps the pill's room with `scroll-padding-bottom`, android-mobile.css.)
    card.scrollIntoView?.({ block: 'nearest' });
    if (!isRowInSight(row, card)) row.scrollIntoView?.({ block: 'nearest' });
    return 0;
  }
  const parent = scrollParent(row);
  if (!parent) return 0;
  const viewport = parent.getBoundingClientRect();
  const before = parent.scrollTop;
  // Never so far that the row's own top, or a control in use, leaves the window.
  const kept = [
    row,
    ...(controls ?? []).filter((el) => el.getBoundingClientRect().bottom > viewport.top),
  ];
  const scrollBy = (wanted: number) => {
    const room = Math.min(...kept.map((el) => el.getBoundingClientRect().top)) - viewport.top - GAP;
    const delta = Math.min(wanted, room);
    if (delta > 0) parent.scrollTop += delta;
  };
  const picked = row.getBoundingClientRect();
  if (picked.height === 0 || card.getBoundingClientRect().height === 0) return 0;
  if (!controls && picked.bottom <= viewport.top) parent.scrollTop += picked.top - viewport.top - GAP;
  // The room the card keeps under itself: the gap, and on a phone the pill.
  const below =
    Number.parseFloat(docked ? cardStyle.bottom : window.getComputedStyle(parent).scrollPaddingBottom) || 0;
  scrollBy(card.getBoundingClientRect().bottom + below - viewport.bottom);
  if (!docked) return parent.scrollTop - before;
  // Any picked row whose bottom falls past the card's top (overlapping it or wholly below it,
  // e.g. behind the pill or jumped to via a dependency chip) moves up above the card.
  const rowBox = row.getBoundingClientRect();
  const cardBox = card.getBoundingClientRect();
  scrollBy(rowBox.bottom + GAP - cardBox.top);
  return parent.scrollTop - before;
}

/** Whether any of the row can be seen: inside its pane, and not only under the docked card. */
export function isRowInSight(row: Element, card: Element): boolean {
  const pane = scrollPane(row)?.getBoundingClientRect();
  if (!pane) return false;
  const rowBox = row.getBoundingClientRect();
  const docked = window.getComputedStyle(card).top === 'auto';
  const lowest = docked ? Math.min(pane.bottom, card.getBoundingClientRect().top) : pane.bottom;
  return rowBox.bottom > pane.top && rowBox.top < lowest;
}
