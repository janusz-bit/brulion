import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
  DESIGN_LARGE_TEXT_CONTRAST,
  DESIGN_TEXT_CONTRAST,
  DESIGN_TOUCH_TARGET_PX,
} from './layoutMetrics';

const DESIGN_MD = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', 'DESIGN.md');

describe('the probe’s thresholds are DESIGN.md’s', () => {
  const design = readFileSync(DESIGN_MD, 'utf8').replace(/\s+/g, ' ');
  const rule = /keep text ≥ ([\d.]+):1, large text and marks ≥ ([\d.]+):1, touch targets ≥ (\d+) px/.exec(
    design,
  );

  it('finds the rule in the "Do\'s and Don\'ts" section', () => {
    expect(rule).not.toBeNull();
  });

  it('agrees on the text contrast, the large-text contrast and the touch target', () => {
    expect(Number(rule![1])).toBe(DESIGN_TEXT_CONTRAST);
    expect(Number(rule![2])).toBe(DESIGN_LARGE_TEXT_CONTRAST);
    expect(Number(rule![3])).toBe(DESIGN_TOUCH_TARGET_PX);
  });
});
