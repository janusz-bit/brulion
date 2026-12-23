import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { collectLayoutHealth, type LayoutFinding } from '@/shell/layoutProbe';
import { listStylesheets, readRawStylesheet, readStylesheet } from '@/test/stylesheets';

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

function resolveTokenPx(tokensCss: string, name: string): number {
  const match = new RegExp(`${name}:\\s*(\\d+)px`).exec(tokensCss);
  expect(match, `tokens.css must define ${name} in px`).not.toBeNull();
  return Number(match![1]);
}

function resolveDimensionPx(
  declarations: string[],
  prop: 'width' | 'height' | 'min-width' | 'min-height',
  touchTargetPx: number,
  comfortablePx: number,
): number | null {
  let resolved: number | null = null;
  const re = new RegExp(`(?:^|;|\\s)${prop}:\\s*([^;]+)`, 'g');
  for (const block of declarations) {
    for (let m = re.exec(block); m !== null; m = re.exec(block)) {
      const val = m[1]!.trim();
      if (val === 'var(--brulion-touch-target)') {
        resolved = touchTargetPx;
      } else if (val === 'var(--brulion-touch-target-comfortable)') {
        resolved = comfortablePx;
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
    const touchPx = resolveTokenPx(tokens, '--brulion-touch-target');
    const comfortablePx = resolveTokenPx(tokens, '--brulion-touch-target-comfortable');
    expect(touchPx).toBe(44);
    expect(comfortablePx).toBe(48);

    // Desktop defaults remain compact
    expect(resolveDimensionPx(matchingBlocks(app, '.b-btn'), 'height', touchPx, comfortablePx)).toBe(34);
    expect(resolveDimensionPx(matchingBlocks(app, '.b-btn--sm'), 'height', touchPx, comfortablePx)).toBe(28);
    expect(resolveDimensionPx(matchingBlocks(app, '.b-btn--icon'), 'width', touchPx, comfortablePx)).toBe(32);
    expect(resolveDimensionPx(matchingBlocks(app, '.b-segmented__item'), 'height', touchPx, comfortablePx)).toBe(26);
    expect(resolveDimensionPx(matchingBlocks(app, '.b-field'), 'height', touchPx, comfortablePx)).toBe(34);

    // Phone shell overrides lift shared interactive primitives to >= 44 px (including interactive block-chips)
    const phonePrimitiveSelectors = [
      ":root[data-mobile-shell='true'] .b-btn",
      ":root[data-mobile-shell='true'] .b-btn--sm",
      ":root[data-mobile-shell='true'] .b-btn--icon",
      ":root[data-mobile-shell='true'] button.b-chip",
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
        comfortablePx,
      ),
    ).toBe(44);

    for (const selector of phonePrimitiveSelectors) {
      const blocks = matchingBlocks(components, selector);
      expect(blocks.length, `missing phone touch-target rule for ${selector}`).toBeGreaterThan(0);
      const minW =
        resolveDimensionPx(blocks, 'min-width', touchPx, comfortablePx) ??
        resolveDimensionPx(blocks, 'width', touchPx, comfortablePx);
      const minH =
        resolveDimensionPx(blocks, 'min-height', touchPx, comfortablePx) ??
        resolveDimensionPx(blocks, 'height', touchPx, comfortablePx);
      expect(minW, `${selector} width/min-width must reach 44 px`).toBeGreaterThanOrEqual(44);
      expect(minH, `${selector} height/min-height must reach 44 px`).toBeGreaterThanOrEqual(44);
    }
  });

  it('keeps outliner fold and bullet touch targets non-overlapping, preserves visual look on Habits/PDF/Calendar, and uses 48 px list rows', () => {
    const mobile = readStylesheet('android-mobile.css');
    const habits = readStylesheet('views/HabitsView.css');
    const pdf = readStylesheet('views/PdfViewer.css');
    const calendar = readStylesheet('views/CalendarView.css');
    const canvas = readStylesheet('views/CanvasView.css');
    const platform = readStylesheet('android-platform.css');

    // Outliner: fold button at left:-14px with width var(--brulion-touch-target) ends at touchTarget - 14px,
    // and .block-body padding-left starts bullet at calc(var(--brulion-touch-target) - 14px) with 0 inline margin.
    const outlinerBody = matchingBlocks(
      mobile,
      ":root[data-mobile-shell='true'] .block-outliner:not(.block-outliner--document) .block-body",
    ).join(';');
    expect(outlinerBody).toContain('padding-left: calc(var(--brulion-touch-target) - 14px)');
    const bulletRule = matchingBlocks(
      mobile,
      ":root[data-mobile-shell='true'] .block-bullet-btn:not(.block-bullet-btn--ghost)",
    ).join(';');
    expect(bulletRule).toContain('margin: calc((26px - var(--brulion-touch-target)) / 2) 0;');
    const priorityRule = matchingBlocks(
      mobile,
      ":root[data-mobile-shell='true'] .task-priority",
    ).join(';');
    expect(priorityRule).toContain('min-height: var(--brulion-touch-target)');
    expect(priorityRule).toContain('background-clip: padding-box');

    // List rows reach comfortable 48 px target height.
    const apRow = matchingBlocks(mobile, ":root[data-mobile-shell='true'] .ap-row").join(';');
    const tgRow = matchingBlocks(mobile, ":root[data-mobile-shell='true'] .tg-node__row").join(';');
    expect(apRow).toContain('var(--brulion-touch-target-comfortable)');
    expect(tgRow).toContain('var(--brulion-touch-target-comfortable)');

    // Habits: month skipped state keeps dashed outline, heatmap is single-row scroll with padding-box dot,
    // and the 365-day year overview stays compact (no mobile 44 px override on .habit-year__cell).
    const monthSkipped = matchingBlocks(
      habits,
      ":root[data-mobile-shell='true'] .habit-month__cell--skipped",
    ).join(';');
    expect(monthSkipped).toContain('outline: 1px dashed');
    expect(matchingBlocks(habits, ":root[data-mobile-shell='true'] .habit-year__cell")).toEqual([]);
    expect(
      matchingBlocks(habits, ":root[data-mobile-shell='true'] .habit-heatmap").join(';'),
    ).toContain('flex-wrap: nowrap');

    // PDF pins and highlight dots keep visual size via transparent padding-box borders.
    expect(matchingBlocks(pdf, ":root[data-mobile-shell='true'] .pdfv-pin").join(';')).toContain(
      'background-clip: padding-box',
    );
    expect(matchingBlocks(pdf, ":root[data-mobile-shell='true'] .pdfv-hl-dot").join(';')).toContain(
      'background-clip: padding-box',
    );

    // Calendar grid does not bleed outside side margins with negative margin-inline.
    const calGrid = matchingBlocks(calendar, ":root[data-mobile-shell='true'] .calendar-grid").join(
      ';',
    );
    expect(calGrid).not.toContain('margin-inline: -');

    // Canvas pill mobile sizing targets interactive buttons only (not interdimensional spans).
    expect(
      matchingBlocks(canvas, ":root[data-mobile-shell='true'] button.canvas-edge-label-pill")
        .length,
    ).toBeGreaterThan(0);
    expect(
      matchingBlocks(canvas, ":root[data-mobile-shell='true'] .canvas-edge-label-pill"),
    ).toEqual([]);

    // Android settings segmented control preserves horizontal scrolling.
    expect(
      matchingBlocks(platform, ":root[data-mobile-shell='true'] .sa-stack .sheet-row > .b-segmented").join(
        ';',
      ),
    ).toContain('flex-wrap: nowrap');
  });

  it('meets 44 px targets and viewport/pill bounds on Android page title, keyboard edge-more, ACP setup strip, tasks filter panel, and calendar modal', () => {
    const tokens = readStylesheet('tokens.css');
    const mobile = readStylesheet('android-mobile.css');
    const agents = readStylesheet('views/AgentsView.css');
    const calendar = readStylesheet('views/CalendarView.css');
    const polish = readStylesheet('views-polish.css');
    const touchPx = resolveTokenPx(tokens, '--brulion-touch-target');
    const comfortablePx = resolveTokenPx(tokens, '--brulion-touch-target-comfortable');

    // Page title input reaches >= 44 px regardless of Android Roboto line metrics.
    expect(
      resolveDimensionPx(
        matchingBlocks(mobile, '.note-canvas--mobile .page-title-input'),
        'min-height',
        touchPx,
        comfortablePx,
      ),
    ).toBeGreaterThanOrEqual(44);

    // Mobile keyboard bar edge-more button reaches >= 44 px width.
    expect(
      resolveDimensionPx(
        matchingBlocks(mobile, '.mobile-keyboard-bar__edge-more'),
        'width',
        touchPx,
        comfortablePx,
      ),
    ).toBeGreaterThanOrEqual(44);

    // Agents ACP setup banner buttons and dismiss control reach >= 44 px on mobile.
    expect(
      resolveDimensionPx(
        matchingBlocks(agents, ":root[data-mobile-shell='true'] .agents-acp-setup-strip__actions .b-btn"),
        'min-height',
        touchPx,
        comfortablePx,
      ),
    ).toBeGreaterThanOrEqual(44);
    const acpDismiss = matchingBlocks(
      agents,
      ":root[data-mobile-shell='true'] .agents-acp-setup-strip__dismiss",
    );
    expect(resolveDimensionPx(acpDismiss, 'min-width', touchPx, comfortablePx)).toBeGreaterThanOrEqual(44);
    expect(resolveDimensionPx(acpDismiss, 'min-height', touchPx, comfortablePx)).toBeGreaterThanOrEqual(44);

    // Tasks filter panel stacks its four selects in a 2-column grid on mobile so Sort stays above mobile-pill.
    const tasksPanel = matchingBlocks(mobile, ":root[data-mobile-shell='true'] .tasks-filter-panel").join(';');
    expect(tasksPanel).toContain('repeat(2, minmax(0, 1fr))');

    // Calendar modals clip at the modal frame and scroll inside .calendar-event-dialog__body so the dialog
    // itself never overflows the Android IME-reduced viewport or gets clipped by .b-modal.
    const calModal = matchingBlocks(polish, '.b-modal--calendar-add').join(';');
    expect(calModal).not.toContain('overflow-y: auto');
    const calDialog = matchingBlocks(calendar, '.calendar-event-dialog').join(';');
    expect(calDialog).toContain('min-height: 0');
    expect(calDialog).toContain('overflow: hidden');
    const calBody = matchingBlocks(calendar, '.calendar-event-dialog__body').join(';');
    expect(calBody).toContain('overflow-y: auto');
    expect(calBody).toContain('min-height: 0');
  });

  it("places a small control's finger area by its edges, never by a translate of itself", () => {
    // WebKit rounds the box a `translate(-50%)` counts from to whole pixels: around a control
    // 44.2 px wide the area lay 0.1 px beside it, where macOS 15 did not find it at its left edge.
    const areas = listStylesheets().flatMap((name) =>
      [...stripComments(readRawStylesheet(name)).matchAll(/([^{}]+)\{([^{}]*)\}/g)]
        .filter(([, selector, body]) => /::(?:after|before)/.test(selector!) && body!.includes('--brulion-touch-target'))
        .map(([, selector, body]) => ({ rule: `${name}: ${selector!.trim().replace(/\s+/g, ' ')}`, body: body! })),
    );
    expect(areas.some(({ rule }) => rule.includes('.intro-accent-btn'))).toBe(true);
    expect(areas.some(({ rule }) => rule.includes('.task-state-badge::after'))).toBe(true);
    expect(areas.filter(({ body }) => /translate/.test(body)).map(({ rule }) => rule)).toEqual([]);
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
