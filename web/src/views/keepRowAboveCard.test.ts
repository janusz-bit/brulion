import { afterEach, describe, expect, it, vi } from 'vitest';
import { isRowInSight, keepRowAboveCard, scrollPane } from './keepRowAboveCard';

function box(top: number, height: number): DOMRect {
  return { top, bottom: top + height, left: 0, right: 100, width: 100, height, x: 0, y: top, toJSON: () => ({}) } as DOMRect;
}

/**
 * A scrolling list, one row and the card docked at the bottom, laid out by hand (jsdom has none).
 * `cardLacks`: how far the card runs past its place, because the list starts too low for it; it
 * comes up with the list until it is there.
 */
function setup({
  rowTop,
  rowHeight = 50,
  cardTop,
  cardTopStyle = 'auto',
  cardBottom = '8px',
  cardLacks = 0,
}: {
  rowTop: number;
  rowHeight?: number;
  cardTop: number;
  cardTopStyle?: string;
  cardBottom?: string;
  cardLacks?: number;
}) {
  const parent = document.createElement('div');
  parent.style.overflowY = 'auto';
  Object.defineProperty(parent, 'scrollHeight', { value: 5000, configurable: true });
  Object.defineProperty(parent, 'clientHeight', { value: 700, configurable: true });
  parent.getBoundingClientRect = () => box(100, 700);
  const row = document.createElement('div');
  const card = document.createElement('aside');
  card.style.top = cardTopStyle;
  card.style.bottom = cardBottom;
  let scroll = 0;
  Object.defineProperty(parent, 'scrollTop', {
    get: () => scroll,
    set: (value: number) => {
      scroll = value;
    },
    configurable: true,
  });
  row.getBoundingClientRect = () => box(rowTop - scroll, rowHeight);
  card.getBoundingClientRect = () => box(cardTop + Math.max(0, cardLacks - scroll), 352);
  parent.append(row);
  document.body.append(parent, card);
  return { parent, row, card };
}

describe('keepRowAboveCard', () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  it('scrolls a row that the docked card covers up to just above the card', () => {
    // The card starts at y = 440; the row (y 500–550) is under it.
    const { row, card, parent } = setup({ rowTop: 500, cardTop: 440 });
    const moved = keepRowAboveCard(row, card);
    // Its bottom (550) plus the gap (8) goes to the card's top (440): 118 px.
    expect(moved).toBe(118);
    expect(parent.scrollTop).toBe(118);
    expect(row.getBoundingClientRect().bottom + 8).toBe(440);
  });

  it('scrolls a picked row wholly below the docked card up to just above the card', () => {
    // The card occupies y 440–792; the row (y 850–900) is wholly below it.
    const { row, card, parent } = setup({ rowTop: 850, cardTop: 440 });
    const moved = keepRowAboveCard(row, card);
    // Its bottom (900) plus the gap (8) goes to the card's top (440): 468 px.
    expect(moved).toBe(468);
    expect(parent.scrollTop).toBe(468);
    expect(row.getBoundingClientRect().bottom + 8).toBe(440);
  });

  it('scrolls a picked row sitting below a phone-docked card behind the pill above the card', () => {
    // On a phone the floating pill leaves the card ending at y = 706 (bottom: 94px, top: 354).
    const { row, card, parent } = setup({ rowTop: 720, cardTop: 354, cardBottom: '94px' });
    const moved = keepRowAboveCard(row, card);
    // Its bottom (770) plus the gap (8) goes to the card's top (354): 424 px.
    expect(moved).toBe(424);
    expect(parent.scrollTop).toBe(424);
    expect(row.getBoundingClientRect().bottom + 8).toBe(354);
  });

  it('caps a tall picked row wholly below the card at the top of its list', () => {
    const { row, card } = setup({ rowTop: 850, rowHeight: 400, cardTop: 440 });
    keepRowAboveCard(row, card);
    expect(row.getBoundingClientRect().top).toBe(108);
  });

  it('brings both the card and a picked row wholly below it into view when the card lacks room', () => {
    const { row, card } = setup({ rowTop: 850, cardTop: 440, cardLacks: 25 });
    const moved = keepRowAboveCard(row, card);
    expect(moved).toBe(468);
    expect(card.getBoundingClientRect().bottom).toBe(792);
    expect(row.getBoundingClientRect().bottom + 8).toBe(440);
  });

  it('leaves a row above the card where it is: the row does not jump away', () => {
    const { row, card, parent } = setup({ rowTop: 300, cardTop: 440 });
    expect(keepRowAboveCard(row, card)).toBe(0);
    expect(parent.scrollTop).toBe(0);
  });

  it('never scrolls the row past the top of its own list', () => {
    // A card that starts almost at the top of a tiny window: the row may only rise to the top.
    const { row, card } = setup({ rowTop: 160, cardTop: 100 });
    const moved = keepRowAboveCard(row, card);
    expect(moved).toBe(52); // up to the list's top (100) plus the gap
    expect(row.getBoundingClientRect().top).toBe(108);
  });

  it('brings a card that runs past the window up with the list, although the row is above it', () => {
    // The list starts so low (the filters are open above it) that the card ends 19 px too low.
    const { row, card } = setup({ rowTop: 380, cardTop: 440, cardLacks: 19 });
    expect(keepRowAboveCard(row, card)).toBe(19);
    // 8 px above the window's lower edge (100 + 700), its place.
    expect(card.getBoundingClientRect().bottom).toBe(792);
  });

  it('then moves the row above the card as well, when the card covers it', () => {
    const { row, card } = setup({ rowTop: 460, cardTop: 440, cardLacks: 19 });
    // The row's bottom (510) plus the gap to the card's place (440).
    expect(keepRowAboveCard(row, card)).toBe(78);
    expect(card.getBoundingClientRect().bottom).toBe(792);
    expect(row.getBoundingClientRect().bottom + 8).toBe(440);
  });

  it('keeps the row in the window where there is no room for both', () => {
    const { row, card } = setup({ rowTop: 118, cardTop: 440, cardLacks: 60 });
    expect(keepRowAboveCard(row, card)).toBe(10);
    expect(row.getBoundingClientRect().top).toBe(108);
  });

  it('brings a card beside the list into view by as little as it takes, and moves no row itself', () => {
    const { row, card, parent } = setup({ rowTop: 500, cardTop: 440, cardTopStyle: '16px' });
    const into = vi.fn();
    card.scrollIntoView = into;
    expect(keepRowAboveCard(row, card)).toBe(0);
    expect(into).toHaveBeenCalledWith({ block: 'nearest' });
    expect(parent.scrollTop).toBe(0);
  });

  it('brings a picked row wholly above the pane down to its top edge', () => {
    // A `⛔` chip of a task far down the list leads to one near its start.
    const { row, card, parent } = setup({ rowTop: 2100, cardTop: 440 });
    parent.scrollTop = 3000;
    expect(keepRowAboveCard(row, card)).toBe(-1008);
    expect(row.getBoundingClientRect().top).toBe(108);
  });

  it('leaves a row that the edge of the pane cuts where it was clicked', () => {
    const { row, card, parent } = setup({ rowTop: 80, cardTop: 440 });
    expect(keepRowAboveCard(row, card)).toBe(0);
    expect(parent.scrollTop).toBe(0);
  });

  it('beside a card, brings only a row out of the pane into view', () => {
    // The pane is y 100–800; the last two rows are cut by its edges.
    for (const [rowTop, moves] of [
      [-900, true],
      [850, true],
      [300, false],
      [80, false],
      [780, false],
    ] as const) {
      const { row, card } = setup({ rowTop, cardTop: 440, cardTopStyle: '16px' });
      const into = vi.fn();
      row.scrollIntoView = into;
      keepRowAboveCard(row, card);
      expect(into.mock.calls, `a row at ${rowTop}`).toEqual(moves ? [[{ block: 'nearest' }]] : []);
    }
  });

  it('does nothing where nothing is laid out', () => {
    const parent = document.createElement('div');
    parent.style.overflowY = 'auto';
    const row = document.createElement('div');
    const card = document.createElement('aside');
    card.style.top = 'auto';
    parent.append(row);
    document.body.append(parent, card);
    expect(keepRowAboveCard(row, card)).toBe(0);
  });
});

describe('keepRowAboveCard with controls in use', () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  /** A control at `top` in the pane (y 100–800) that scrolls with it. */
  function control(parent: HTMLElement, top: number) {
    const el = document.createElement('button');
    el.getBoundingClientRect = () => box(top - parent.scrollTop, 30);
    parent.append(el);
    return el;
  }

  it('brings the card and the row up while the control keeps its place in the pane', () => {
    const { row, card, parent } = setup({ rowTop: 460, cardTop: 440, cardLacks: 19 });
    expect(keepRowAboveCard(row, card, [control(parent, 300)])).toBe(78);
  });

  it('stops where a control reaches the top of the pane, and the card stays cut off', () => {
    const { row, card, parent } = setup({ rowTop: 600, cardTop: 440, cardLacks: 90 });
    const upper = control(parent, 150);
    expect(keepRowAboveCard(row, card, [control(parent, 200), upper])).toBe(42);
    expect(upper.getBoundingClientRect().top).toBe(108);
    expect(card.getBoundingClientRect().bottom).toBe(840);
  });

  it('is not held back by a control that has left the pane or the page', () => {
    const { row, card, parent } = setup({ rowTop: 500, cardTop: 440 });
    const gone = document.createElement('button');
    expect(keepRowAboveCard(row, card, [control(parent, 40), gone])).toBe(118);
  });

  it('brings a card beside the list up within the same limit, above the room the phone keeps', () => {
    const { row, card, parent } = setup({ rowTop: 460, cardTop: 440, cardTopStyle: '16px', cardLacks: 90 });
    const into = vi.fn();
    card.scrollIntoView = into;
    // The card ends at 882 of 800.
    expect(keepRowAboveCard(row, card, [control(parent, 300)])).toBe(82);
    parent.scrollTop = 0;
    parent.style.scrollPaddingBottom = '20px';
    expect(keepRowAboveCard(row, card, [control(parent, 300)])).toBe(102);
    parent.scrollTop = 0;
    expect(keepRowAboveCard(row, card, [control(parent, 150)])).toBe(42);
    expect(into).not.toHaveBeenCalled();
  });
});

describe('isRowInSight', () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  it('is true for a row of which any part shows above the docked card', () => {
    const { row, card } = setup({ rowTop: 430, cardTop: 440 });
    expect(isRowInSight(row, card)).toBe(true);
  });

  it('is false under the docked card, and past either edge of the pane', () => {
    for (const rowTop of [440, 850, 40]) {
      const { row, card } = setup({ rowTop, cardTop: 440 });
      expect(isRowInSight(row, card)).toBe(false);
    }
  });

  it('is true for a row at the height of a card that stands beside the list', () => {
    const { row, card } = setup({ rowTop: 600, cardTop: 440, cardTopStyle: '16px' });
    expect(isRowInSight(row, card)).toBe(true);
  });
});

describe('scrollPane', () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  it('returns the nearest overflow-y auto or scroll ancestor even when content fits', () => {
    const pane = document.createElement('main');
    pane.style.overflowY = 'auto';
    Object.defineProperty(pane, 'scrollHeight', { value: 300, configurable: true });
    Object.defineProperty(pane, 'clientHeight', { value: 400, configurable: true });
    const wrapper = document.createElement('div');
    wrapper.style.overflowY = 'visible';
    const child = document.createElement('div');
    wrapper.append(child);
    pane.append(wrapper);
    document.body.append(pane);
    expect(scrollPane(child)).toBe(pane);
  });

  it('returns null when no ancestor scrolls vertically', () => {
    const parent = document.createElement('div');
    const child = document.createElement('div');
    parent.append(child);
    document.body.append(parent);
    expect(scrollPane(child)).toBeNull();
  });
});
