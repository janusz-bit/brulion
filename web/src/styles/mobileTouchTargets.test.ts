import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { collectLayoutHealth, type LayoutFinding } from '@/shell/layoutProbe';
import { readStylesheet } from '@/test/stylesheets';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

/**
 * Extracts all declaration blocks whose selector list includes `exactSelector` verbatim.
 */
function matchingBlocks(source: string, exactSelector: string): string[] {
  const plain = stripComments(source);
  const blocks: string[] = [];
  const re = /([^{}]+)\{([^{}]*)\}/g;
  for (let m = re.exec(plain); m !== null; m = re.exec(plain)) {
    const rawSelectors = m[1]!
      .split(',')
      .map((s) => s.trim().replace(/\s+/g, ' '))
      .filter(Boolean);
    if (rawSelectors.includes(exactSelector)) {
      blocks.push(m[2]!);
    }
  }
  return blocks;
}

function resolveTouchTokenPx(tokensCss: string): number {
  const match = /--brulion-touch-target:\s*(\d+)px/.exec(tokensCss);
  expect(match, 'tokens.css must define --brulion-touch-target in px').not.toBeNull();
  return Number(match![1]);
}

function resolveDimensionPx(
  declarations: string[],
  prop: 'width' | 'height' | 'min-width' | 'min-height',
  touchTargetPx: number,
): number | null {
  let resolved: number | null = null;
  const re = new RegExp(`(?:^|;|\\s)${prop}:\\s*([^;]+)`, 'g');
  for (const block of declarations) {
    for (let m = re.exec(block); m !== null; m = re.exec(block)) {
      const val = m[1]!.trim();
      if (val === 'var(--brulion-touch-target)') {
        resolved = touchTargetPx;
      } else if (val === 'var(--brulion-touch-target-comfortable)') {
        resolved = 48;
      } else if (/^\d+(\.\d+)?px$/.test(val)) {
        resolved = Number.parseFloat(val);
      } else if (val === 'auto') {
        resolved = null;
      }
    }
  }
  return resolved;
}

function setRect(el: Element, left: number, top: number, width: number, height: number): void {
  vi.spyOn(el, 'getBoundingClientRect').mockReturnValue({
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
    x: left,
    y: top,
    toJSON: () => ({}),
  } as DOMRect);
}

function mockPhoneViewport(width = 412, height = 915): void {
  Object.defineProperty(window, 'innerWidth', { value: width, configurable: true });
  Object.defineProperty(window, 'innerHeight', { value: height, configurable: true });
  for (const [key, value] of [
    ['clientWidth', width],
    ['clientHeight', height],
    ['scrollWidth', width],
  ] as const) {
    Object.defineProperty(document.documentElement, key, { value, configurable: true });
  }
  setRect(document.documentElement, 0, 0, width, height);
  setRect(document.body, 0, 0, width, height);
}

describe('Mobile touch-target CSS & layoutProbe floor (>= 44 px)', () => {
  beforeEach(() => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
    mockPhoneViewport(412, 915);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    document.documentElement.removeAttribute('data-mobile-shell');
    document.body.innerHTML = '';
  });

  it('sizes shared interactive primitives to var(--brulion-touch-target) in the phone shell without altering desktop defaults', () => {
    const tokens = readStylesheet('tokens.css');
    const app = readStylesheet('app.css');
    const components = readStylesheet('components.css');
    const touchPx = resolveTouchTokenPx(tokens);
    expect(touchPx).toBe(44);

    // Desktop defaults remain compact
    expect(resolveDimensionPx(matchingBlocks(app, '.b-btn'), 'height', touchPx)).toBe(34);
    expect(resolveDimensionPx(matchingBlocks(app, '.b-btn--sm'), 'height', touchPx)).toBe(28);
    expect(resolveDimensionPx(matchingBlocks(app, '.b-btn--icon'), 'width', touchPx)).toBe(32);
    expect(resolveDimensionPx(matchingBlocks(app, '.b-segmented__item'), 'height', touchPx)).toBe(26);
    expect(resolveDimensionPx(matchingBlocks(app, '.b-field'), 'height', touchPx)).toBe(34);

    // Phone shell overrides lift all shared primitives to >= 44 px via var(--brulion-touch-target)
    const phonePrimitiveSelectors = [
      ":root[data-mobile-shell='true'] .b-btn",
      ":root[data-mobile-shell='true'] .b-btn--sm",
      ":root[data-mobile-shell='true'] .b-btn--icon",
      ":root[data-mobile-shell='true'] button.b-chip",
      ":root[data-mobile-shell='true'] .b-chip.block-chip",
      ":root[data-mobile-shell='true'] .b-field",
      ":root[data-mobile-shell='true'] select.bases-select",
      ":root[data-mobile-shell='true'] input[type='range']",
      ":root[data-mobile-shell='true'] .b-segmented__item",
      ":root[data-mobile-shell='true'] button.b-switch",
      ":root[data-mobile-shell='true'] .rbv-icon-btn",
      ":root[data-mobile-shell='true'] .suite-stepper__btn",
      ":root[data-mobile-shell='true'] .m10a-iconbtn",
    ];

    expect(
      resolveDimensionPx(
        matchingBlocks(
          app,
          '.settings-layout--mobile .settings-content-pane .b-btn--sm:not(.b-btn--icon)',
        ),
        'min-height',
        touchPx,
      ),
    ).toBe(44);

    for (const selector of phonePrimitiveSelectors) {
      const blocks = matchingBlocks(components, selector);
      expect(blocks.length, `missing phone touch-target rule for ${selector}`).toBeGreaterThan(0);
      const minW =
        resolveDimensionPx(blocks, 'min-width', touchPx) ??
        resolveDimensionPx(blocks, 'width', touchPx);
      const minH =
        resolveDimensionPx(blocks, 'min-height', touchPx) ??
        resolveDimensionPx(blocks, 'height', touchPx);
      expect(minW, `${selector} width/min-width must reach 44 px`).toBeGreaterThanOrEqual(44);
      expect(minH, `${selector} height/min-height must reach 44 px`).toBeGreaterThanOrEqual(44);
    }
  });

  it('lifts mobile chrome, outliner, and lazy-view controls to >= 44 px in CSS and passes collectLayoutHealth()', () => {
    const tokens = readStylesheet('tokens.css');
    const touchPx = resolveTouchTokenPx(tokens);
    const mobile = readStylesheet('android-mobile.css');

    const cases: Array<{
      sheet: string;
      content: string;
      selector: string;
      testId: string;
      fallbackW: number;
      fallbackH: number;
    }> = [
      {
        sheet: 'android-mobile.css',
        content: mobile,
        selector: '.mobile-appbar__notif-btn',
        testId: 'mobile-notifications-btn',
        fallbackW: 42,
        fallbackH: 42,
      },
      {
        sheet: 'android-mobile.css',
        content: mobile,
        selector: '.mobile-appbar__back-btn',
        testId: 'mobile-back-btn',
        fallbackW: 40,
        fallbackH: 44,
      },
      {
        sheet: 'android-mobile.css',
        content: mobile,
        selector: ":root[data-mobile-shell='true'] .mobile-appbar__inspector-btn",
        testId: 'mobile-inspector-btn',
        fallbackW: 38,
        fallbackH: 38,
      },
      {
        sheet: 'android-mobile.css',
        content: mobile,
        selector: ":root[data-mobile-shell='true'] .palette-input",
        testId: 'palette-input',
        fallbackW: 280,
        fallbackH: 26,
      },
      {
        sheet: 'android-mobile.css',
        content: mobile,
        selector: ":root[data-mobile-shell='true'] .palette-close-btn",
        testId: 'palette-close-btn',
        fallbackW: 38,
        fallbackH: 38,
      },
      {
        sheet: 'android-mobile.css',
        content: mobile,
        selector: ":root[data-mobile-shell='true'] .block-bullet-btn:not(.block-bullet-btn--ghost)",
        testId: 'block-handle-blk-1',
        fallbackW: 20,
        fallbackH: 26,
      },
      {
        sheet: 'android-mobile.css',
        content: mobile,
        selector: ":root[data-mobile-shell='true'] .irb__edit",
        testId: 'inline-rich-edit-blk-1',
        fallbackW: 28,
        fallbackH: 28,
      },
      {
        sheet: 'views/SettingsView.css',
        content: readStylesheet('views/SettingsView.css'),
        selector: ":root[data-mobile-shell='true'] .accent-swatch",
        testId: 'accent-coral',
        fallbackW: 66,
        fallbackH: 28,
      },
      {
        sheet: 'views/AgentsView.css',
        content: readStylesheet('views/AgentsView.css'),
        selector: ":root[data-mobile-shell='true'] .t3-starter-chip",
        testId: 'agents-starter-0',
        fallbackW: 180,
        fallbackH: 32,
      },
      {
        sheet: 'views/CalendarView.css',
        content: readStylesheet('views/CalendarView.css'),
        selector: ":root[data-mobile-shell='true'] .calendar-weeknum",
        testId: 'calendar-weeknum-49',
        fallbackW: 22,
        fallbackH: 52,
      },
      {
        sheet: 'views/HabitsView.css',
        content: readStylesheet('views/HabitsView.css'),
        selector: ":root[data-mobile-shell='true'] .habit-heatmap__dot",
        testId: 'habit-dot-0',
        fallbackW: 14,
        fallbackH: 14,
      },
      {
        sheet: 'views/BasesView.css',
        content: readStylesheet('views/BasesView.css'),
        selector: ":root[data-mobile-shell='true'] .base-table__sort",
        testId: 'base-sort-col',
        fallbackW: 49,
        fallbackH: 21,
      },
      {
        sheet: 'views/CanvasView.css',
        content: readStylesheet('views/CanvasView.css'),
        selector: ":root[data-mobile-shell='true'] .canvas-edge-label-pill",
        testId: 'canvas-edge-label-1',
        fallbackW: 27,
        fallbackH: 12,
      },
      {
        sheet: 'views/FlashcardsView.css',
        content: readStylesheet('views/FlashcardsView.css'),
        selector: ":root[data-mobile-shell='true'] .flashcard-source-link",
        testId: 'flashcard-source-0',
        fallbackW: 92,
        fallbackH: 26,
      },
      {
        sheet: 'views/GymView.css',
        content: readStylesheet('views/GymView.css'),
        selector: ":root[data-mobile-shell='true'] [data-testid='gym-auto-rest-toggle']",
        testId: 'gym-auto-rest-toggle',
        fallbackW: 143,
        fallbackH: 25,
      },
      {
        sheet: 'views/PdfViewer.css',
        content: readStylesheet('views/PdfViewer.css'),
        selector: ":root[data-mobile-shell='true'] .pdfv-hl-dot",
        testId: 'pdf-hl-yellow',
        fallbackW: 28,
        fallbackH: 28,
      },
    ];

    document.body.innerHTML = cases
      .map(
        (c) =>
          `<button type="button" data-testid="${c.testId}" style="background:#141418;color:#ececf0">Zażółć</button>`,
      )
      .join('');

    cases.forEach((c, idx) => {
      const blocks = matchingBlocks(c.content, c.selector);
      const cssW =
        resolveDimensionPx(blocks, 'min-width', touchPx) ??
        resolveDimensionPx(blocks, 'width', touchPx);
      const cssH =
        resolveDimensionPx(blocks, 'min-height', touchPx) ??
        resolveDimensionPx(blocks, 'height', touchPx);
      const finalW = Math.max(c.fallbackW, cssW ?? 0);
      const finalH = Math.max(c.fallbackH, cssH ?? 0);
      const btn = document.querySelector(`[data-testid="${c.testId}"]`)!;
      setRect(btn, 12, 12 + idx * 48, finalW, finalH);
    });

    const graphCss = readStylesheet('views/GraphView.css');
    expect(stripComments(graphCss)).toMatch(
      /:root\[data-mobile-shell='true'\]\s+\.graph-node-hit\s*\{[^}]*\br:\s*30px/,
    );

    const health = collectLayoutHealth();
    const targetFindings = health.findings.filter((f: LayoutFinding) => f.kind === 'target-size');
    expect(targetFindings).toEqual([]);
  });

  it('flags controls under 44 px via collectLayoutHealth() when phone touch-target sizing is absent', () => {
    document.body.innerHTML =
      '<button type="button" data-testid="undersized-phone-chip" style="background:#141418;color:#ececf0">Tag</button>';
    const btn = document.querySelector('[data-testid="undersized-phone-chip"]')!;
    setRect(btn, 16, 20, 64, 25);

    const health = collectLayoutHealth();
    const targetFindings = health.findings.filter((f: LayoutFinding) => f.kind === 'target-size');
    expect(targetFindings).toHaveLength(1);
    expect(targetFindings[0]?.objectName).toBe('undersized-phone-chip');
  });

  it('burns down all 50 target-size allow-list entries in tests/android/layout-health-allow.json', () => {
    const allowPath = resolve(REPO_ROOT, 'tests/android/layout-health-allow.json');
    const allowDoc = JSON.parse(readFileSync(allowPath, 'utf8')) as {
      version: number;
      entries: Array<{ kind: string; objectName: string }>;
    };
    const remainingTargetSize = allowDoc.entries.filter((entry) => entry.kind === 'target-size');
    expect(remainingTargetSize).toEqual([]);
  });
});
