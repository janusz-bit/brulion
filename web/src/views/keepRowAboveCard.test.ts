import { afterEach, describe, expect, it, vi } from 'vitest';
import { keepRowAboveCard } from './keepRowAboveCard';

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
  cardTop,
  cardTopStyle = 'auto',
  cardLacks = 0,
}: {
  rowTop: number;
  cardTop: number;
  cardTopStyle?: string;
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
  card.style.bottom = '8px';
  let scroll = 0;
  Object.defineProperty(parent, 'scrollTop', {
    get: () => scroll,
    set: (value: number) => {
      scroll = value;
    },
    configurable: true,
  });
  row.getBoundingClientRect = () => box(rowTop - scroll, 50);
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
