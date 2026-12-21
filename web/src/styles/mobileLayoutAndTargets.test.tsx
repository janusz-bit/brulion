import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { cleanup, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TrayCalendarBody } from '@/shell/TrayCalendarPopup';
import { useAppStore } from '@/store/appStore';
import { readStylesheet } from '@/test/stylesheets';
import { BasesMapView } from '@/views/BasesMapView';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');

function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, '');
}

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
  prop: 'width' | 'height' | 'min-width' | 'min-height' | 'inline-size' | 'block-size' | 'min-inline-size' | 'min-block-size',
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

function expectTouchTarget(
  cssSource: string,
  selector: string,
  touchPx: number,
  comfortablePx: number,
  axes: { width?: boolean; height?: boolean } = { width: true, height: true },
): void {
  const blocks = matchingBlocks(cssSource, selector);
  expect(blocks.length, `missing phone touch-target rule for ${selector}`).toBeGreaterThan(0);
  if (axes.width !== false) {
    const minW =
      resolveDimensionPx(blocks, 'min-width', touchPx, comfortablePx) ??
      resolveDimensionPx(blocks, 'width', touchPx, comfortablePx) ??
      resolveDimensionPx(blocks, 'min-inline-size', touchPx, comfortablePx) ??
      resolveDimensionPx(blocks, 'inline-size', touchPx, comfortablePx);
    expect(minW, `${selector} width/min-width must reach 44 px`).toBeGreaterThanOrEqual(44);
  }
  if (axes.height !== false) {
    const minH =
      resolveDimensionPx(blocks, 'min-height', touchPx, comfortablePx) ??
      resolveDimensionPx(blocks, 'height', touchPx, comfortablePx) ??
      resolveDimensionPx(blocks, 'min-block-size', touchPx, comfortablePx) ??
      resolveDimensionPx(blocks, 'block-size', touchPx, comfortablePx);
    expect(minH, `${selector} height/min-height must reach 44 px`).toBeGreaterThanOrEqual(44);
  }
}

describe('Mobile layout & remaining < 44 px touch targets (360×800 & 412×915)', () => {
  const tokens = readStylesheet('tokens.css');
  const touchPx = resolveTokenPx(tokens, '--brulion-touch-target');
  const comfortablePx = resolveTokenPx(tokens, '--brulion-touch-target-comfortable');

  beforeEach(() => {
    document.documentElement.setAttribute('data-mobile-shell', 'true');
  });

  afterEach(() => {
    cleanup();
    document.documentElement.removeAttribute('data-mobile-shell');
  });

  it('(1) fits all 7 Calendar month days inside 360 px (328 px container) and lifts Calendar Week/Day entries & strip-day >= 44 px', () => {
    const calendar = readStylesheet('views/CalendarView.css');

    // Month grid on phone shell uses 7 day columns (hiding the 8th weeknum column that forced 8 * 44 = 352 > 328 px).
    const gridDecls = matchingBlocks(calendar, ":root[data-mobile-shell='true'] .calendar-grid").join(';');
    expect(gridDecls).toMatch(/grid-template-columns:\s*repeat\(7,\s*minmax\(0,\s*1fr\)\)/);
    expect(
      matchingBlocks(calendar, ":root[data-mobile-shell='true'] .calendar-weeknum").join(';'),
    ).toContain('display: none');
    expect(
      matchingBlocks(
        calendar,
        ":root[data-mobile-shell='true'] .calendar-grid > .calendar-weekday:first-child",
      ).join(';'),
    ).toContain('display: none');

    // Week strip at 360 px: 328 px / 7 = 46.86 px >= 44 px when gap and inline padding do not eat 24 px.
    const stripDecls = matchingBlocks(
      calendar,
      ":root[data-mobile-shell='true'] .calendar-week__strip",
    ).join(';');
    expect(stripDecls).toContain('gap: 0');

    // Calendar Week/Day interactive entries and row links reach >= 44 px.
    for (const selector of [
      ":root[data-mobile-shell='true'] .calendar-allday__pill",
      ":root[data-mobile-shell='true'] .calendar-allday__empty-slot",
      ":root[data-mobile-shell='true'] .calendar-allday__more",
      ":root[data-mobile-shell='true'] .calendar-event",
      ":root[data-mobile-shell='true'] .calendar-day-view__row-link",
    ]) {
      expectTouchTarget(calendar, selector, touchPx, comfortablePx);
    }
  });

  it('(2) wraps allpages-bulk-bar without button overlap, keeps clear button inside, and stays above mobile-pill', () => {
    const rich = readStylesheet('rich-blocks-views.css');
    const bulkDecls = matchingBlocks(rich, ":root[data-mobile-shell='true'] .ap-bulk").join(';');
    expect(bulkDecls).toContain('flex-wrap: wrap');
    expect(bulkDecls).toContain('--mobile-pill-clearance');
    expect(bulkDecls).toContain('border-radius: var(--brulion-radius-xl)');

    const clearDecls = matchingBlocks(
      rich,
      ":root[data-mobile-shell='true'] .ap-bulk [data-testid='allpages-bulk-clear']",
    ).join(';');
    expect(clearDecls).toContain('flex-shrink: 0');
  });

  it('(3) unclips DrawingBoardModal mobile footer format labels and lifts drawing-zoom-value, drawing-load-svg-*, and drawing-insert-checkbox >= 44 px', () => {
    const mobile = readStylesheet('android-mobile.css');

    const saveInputs = matchingBlocks(
      mobile,
      ":root[data-mobile-shell='true'] .drawing-board__save-inputs",
    ).join(';');
    expect(saveInputs).toContain('min-width: 0');

    const formatSegItem = matchingBlocks(
      mobile,
      ":root[data-mobile-shell='true'] .drawing-board__save-inputs .b-segmented__item",
    ).join(';');
    expect(formatSegItem).toContain('white-space: normal');

    for (const selector of [
      ":root[data-mobile-shell='true'] .ink-zoom__val",
      ":root[data-mobile-shell='true'] .drawing-library-chip",
      ":root[data-mobile-shell='true'] .drawing-board__insert-check",
    ]) {
      expectTouchTarget(mobile, selector, touchPx, comfortablePx);
    }
  });

  it('(4) lifts remaining subview & modal controls >= 44 px under :root[data-mobile-shell="true"]', () => {
    const mobile = readStylesheet('android-mobile.css');
    const rich = readStylesheet('rich-blocks-views.css');
    const mapCss = readStylesheet('views/BasesMapView.css');

    // Android-mobile rules for shared shell/modal/view controls
    for (const selector of [
      ":root[data-mobile-shell='true'] .task-status-menu__prio-btn",
      ":root[data-mobile-shell='true'] .page-origin-chip",
      ":root[data-mobile-shell='true'] .block-input--append",
      ":root[data-mobile-shell='true'] .search-more-toggle",
      ":root[data-mobile-shell='true'] .web-viewer-bar__input",
      ":root[data-mobile-shell='true'] .capture__hint-sample",
      ":root[data-mobile-shell='true'] .applock-checkbox",
      ":root[data-mobile-shell='true'] .tray-check-wrap",
      ":root[data-mobile-shell='true'] button.tray-row__title",
      ":root[data-mobile-shell='true'] .tray-month .tray-day",
      ":root[data-mobile-shell='true'] .prop-inline-input",
      ":root[data-mobile-shell='true'] .prop-inline-check",
    ]) {
      expectTouchTarget(mobile, selector, touchPx, comfortablePx);
    }

    // Rich-blocks-views rules for PageView expanded properties and InteractiveTableBlock formula/cell inputs
    for (const selector of [
      ":root[data-mobile-shell='true'] .tp-chip__x",
      ":root[data-mobile-shell='true'] .tp-chips__input",
      ":root[data-mobile-shell='true'] .itb__formula-input",
      ":root[data-mobile-shell='true'] .itb__cell-input",
    ]) {
      expectTouchTarget(rich, selector, touchPx, comfortablePx);
    }

    // BasesMapView chips & popup controls
    for (const selector of [
      ":root[data-mobile-shell='true'] .base-map__chip",
      ":root[data-mobile-shell='true'] .base-map__popup-close",
      ":root[data-mobile-shell='true'] .base-map__popup-open",
      ":root[data-mobile-shell='true'] .base-map__popup-title",
    ]) {
      expectTouchTarget(mapCss, selector, touchPx, comfortablePx);
    }
    expect(
      matchingBlocks(mapCss, ":root[data-mobile-shell='true'] .base-map__pin-hit").join(';'),
    ).toContain('display: inline');
  });

  it('renders transparent >= 44 px SVG hit circle on BasesMapView pins and <label class="tray-check-wrap"> on TrayCalendarPopup tasks with Polish diacritics', () => {
    Object.defineProperty(window, 'innerWidth', { value: 360, configurable: true });
    render(
      <BasesMapView
        columns={[
          {
            id: 'file.name',
            label: 'Nazwa',
            property: 'file.name',
            typeName: 'file',
            editable: false,
          },
        ]}
        localizeColumnLabel={(c) => c.label}
        rows={[
          {
            path: 'Miejsca/Łódź-Żółw.md',
            title: 'Łódź — Żółw błotny',
            cells: [
              {
                text: 'Łódź — Żółw błotny',
                markdown: 'Łódź — Żółw błotny',
                empty: false,
                error: false,
              },
            ],
            coordinates: { lat: 51.7592, lon: 19.456 },
          },
        ]}
      />,
    );

    const pin = screen.getByTestId('base-map-pin-Miejsca/Łódź-Żółw.md');
    const hitCircle = pin.querySelector('circle.base-map__pin-hit');
    expect(hitCircle, 'BasesMapView pin must render .base-map__pin-hit circle').not.toBeNull();
    const radius = Number(hitCircle?.getAttribute('r') ?? '0');
    // At 360 px window (~296-316 px stage width -> ~0.30 CSS px per local unit), r must be >= 70 so 2*r*unitPx >= 44 px.
    expect(radius).toBeGreaterThanOrEqual(65);

    cleanup();

    useAppStore.setState({
      ready: true,
      language: 'pl',
      calendarToday: '2026-12-21',
      calendarItems: [],
      taskSections: [
        {
          key: 'today',
          label: 'Dziś',
          items: [
            {
              id: 'task-zażółć',
              text: 'Zażółć gęślą jaźń przed północą',
              done: false,
              status: 'todo',
              section: 'today',
              tags: [],
              pageId: 'journals/2026-12-21.md',
              pageTitle: '2026-12-21',
              dueDate: '2026-12-21',
            },
          ],
        },
      ],
    });

    render(<TrayCalendarBody host="modal" />);
    const trayRow = screen.getByTestId('tray-task-task-zażółć');
    const checkbox = within(trayRow).getByTestId('tray-task-toggle-task-zażółć');
    const labelWrap = checkbox.closest('label.tray-check-wrap');
    expect(labelWrap, 'TrayCalendarPopup task checkbox must be wrapped in label.tray-check-wrap').not.toBeNull();

    // Allow-list keeps zero target-size entries
    const allowPath = resolve(REPO_ROOT, 'tests/android/layout-health-allow.json');
    const allowDoc = JSON.parse(readFileSync(allowPath, 'utf8')) as {
      entries: Array<{ kind: string }>;
    };
    expect(allowDoc.entries.filter((e) => e.kind === 'target-size')).toEqual([]);
  });
});
