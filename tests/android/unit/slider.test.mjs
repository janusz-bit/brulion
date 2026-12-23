// SPDX-License-Identifier: MIT

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { BrulionApp, sliderPoint } from '../lib/app.mjs';

const RANGE = { min: 0.85, max: 1.25 };
const STEP = 0.05;

/** The value Chromium gives a slider for a press at `x` (SliderThumbElement::SetPositionFromPoint). */
function valueAt(x, box, { min, max }, thumb) {
  const part = (x - (box.x - box.w / 2) - thumb / 2) / (box.w - thumb);
  const value = min + Math.min(1, Math.max(0, part)) * (max - min);
  return Number((min + Math.round((value - min) / STEP) * STEP).toFixed(2));
}

test('a tap on the track means the value asked for, with a thumb of another size too', () => {
  const box = { x: 250, y: 400, w: 129, h: 44 };
  for (const thumb of [14, 16, 20, 24]) {
    for (const value of [0.85, 0.9, 0.95, 1, 1.05, 1.1, 1.15, 1.2, 1.25]) {
      const point = sliderPoint(box, { ...RANGE, value });
      assert.equal(valueAt(point.x, box, RANGE, thumb), value, `${value} with a thumb of ${thumb} px`);
      assert.equal(point.y, 400);
    }
  }
});

/** An app whose page has one slider: it moves once while it is looked for, and is tapped. */
function pageWithSlider(value) {
  const app = new BrulionApp({ adb: null, artifactsDir: '' });
  const boxes = [{ x: 200, y: 900, w: 129, h: 44 }];
  const still = { x: 250, y: 400, w: 129, h: 44 };
  const state = { value, taps: [] };
  app.locate = async () => boxes.shift() ?? still;
  app.evaluate = async (fn, ...args) => {
    globalThis.document = { querySelector: () => ({ min: '0.85', max: '1.25', value: String(state.value) }) };
    try {
      return fn(...args);
    } finally {
      delete globalThis.document;
    }
  };
  app.cdp = {
    send: async (method, { type, touchPoints }) => {
      assert.equal(method, 'Input.dispatchTouchEvent');
      if (type !== 'touchStart') return;
      state.taps.push(touchPoints[0]);
      state.value = valueAt(touchPoints[0].x, still, RANGE, 16);
    },
  };
  return { app, state };
}

test('a slider is tapped once, where it came to rest, and its value is waited for', async () => {
  const { app, state } = pageWithSlider(1);
  await app.tapSlider('[data-testid="suwak-ąćę"]', 1.1);
  assert.equal(state.value, 1.1);
  assert.equal(state.taps.length, 1);
  assert.equal(state.taps[0].y, 400);
});
