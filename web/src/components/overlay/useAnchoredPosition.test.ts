import { afterEach, describe, expect, it } from 'vitest';
import {
  computeAnchoredPosition,
  POPOVER_MARGIN,
  safeArea,
  type AnchorRect,
} from './useAnchoredPosition';

const WINDOW = { top: 8, bottom: 792, left: 8, right: 1192 }; // 1200 × 800 less the margin
const SIZE = { width: 240, height: 300 };

function rect(left: number, top: number, width: number, height: number): AnchorRect {
  return { left, top, right: left + width, bottom: top + height };
}

function bottomOf(style: ReturnType<typeof computeAnchoredPosition>, height: number): number {
  return Number(style.top) + Number(style.maxHeight ?? height);
}

describe('computeAnchoredPosition', () => {
  it('opens under a control, lined up with its start, with a small gap', () => {
    expect(computeAnchoredPosition(rect(100, 100, 80, 30), SIZE, WINDOW)).toEqual({ left: 100, top: 134 });
  });

  it('lines up with the end or the centre when asked', () => {
    expect(computeAnchoredPosition(rect(500, 100, 80, 30), SIZE, WINDOW, 'bottom-end').left).toBe(340);
    expect(computeAnchoredPosition(rect(500, 100, 80, 30), SIZE, WINDOW, 'bottom').left).toBe(420);
  });

  it('flips above a control near the bottom and never covers it', () => {
    const anchor = rect(100, 700, 80, 30);
    const style = computeAnchoredPosition(anchor, SIZE, WINDOW);
    expect(style.top).toBe(700 - 4 - 300);
    expect(bottomOf(style, SIZE.height)).toBeLessThanOrEqual(anchor.top);
  });

  it('caps its height to the larger side and scrolls when neither side fits, still off the anchor', () => {
    // A row in the middle of a short window: 300 px fits neither above nor below.
    const area = { top: 8, bottom: 392, left: 8, right: 1192 };
    const anchor = rect(100, 150, 300, 40);
    const style = computeAnchoredPosition(anchor, SIZE, area);
    expect(style.overflowY).toBe('auto');
    expect(style.top).toBe(anchor.bottom + 4);
    expect(bottomOf(style, SIZE.height)).toBeLessThanOrEqual(area.bottom);
    const above = computeAnchoredPosition(rect(100, 260, 300, 40), SIZE, area);
    expect(bottomOf(above, SIZE.height)).toBeLessThanOrEqual(260);
    expect(Number(above.top)).toBeGreaterThanOrEqual(area.top);
  });

  it('keeps a menu at a right-click in the window, also for a point past its edge', () => {
    const style = computeAnchoredPosition({ left: 1500, right: 1500, top: 1300, bottom: 1300 }, SIZE, WINDOW);
    expect(Number(style.left)).toBe(1192 - 240);
    expect(Number(style.top) + SIZE.height).toBeLessThanOrEqual(792);
    expect(Number(style.top)).toBeGreaterThanOrEqual(8);
  });

  it('places a tooltip under, above, or beside its control, centred', () => {
    const icon = rect(10, 200, 36, 36);
    const tip = { width: 80, height: 24 };
    // Under: centred on the icon, pushed in from the window's left edge.
    expect(computeAnchoredPosition(icon, tip, WINDOW, 'bottom')).toEqual({ left: 8, top: 240 });
    expect(computeAnchoredPosition(rect(400, 200, 36, 36), tip, WINDOW, 'top')).toEqual({
      left: 378,
      top: 172,
    });
    expect(computeAnchoredPosition(icon, tip, WINDOW, 'right')).toEqual({ left: 50, top: 206 });
  });
});

function boxAt(x: number, y: number, width: number, height: number): () => DOMRect {
  return () => DOMRect.fromRect({ x, y, width, height });
}

describe('safeArea', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('is the window less the margin when no fixed chrome is drawn', () => {
    expect(safeArea(1200, 800)).toEqual({ top: 8, bottom: 792, left: 8, right: 1192 });
  });

  it('takes the status bar and the phone pill off the bottom of the room a popover may use', () => {
    const bar = document.createElement('footer');
    bar.dataset.testid = 'status-bar';
    bar.getBoundingClientRect = boxAt(0, 774, 1200, 26);
    document.body.append(bar);
    expect(safeArea(1200, 800).bottom).toBe(774 - POPOVER_MARGIN);
    bar.remove();

    const pill = document.createElement('nav');
    pill.dataset.testid = 'mobile-pill';
    pill.getBoundingClientRect = boxAt(12, 840, 388, 60);
    document.body.append(pill);
    expect(safeArea(412, 915).bottom).toBe(840 - POPOVER_MARGIN);
  });

  it('ignores chrome that is hidden or off the window', () => {
    const bar = document.createElement('footer');
    bar.dataset.testid = 'status-bar';
    bar.getBoundingClientRect = boxAt(0, 900, 1200, 26);
    document.body.append(bar);
    expect(safeArea(1200, 800).bottom).toBe(792);
  });
});
