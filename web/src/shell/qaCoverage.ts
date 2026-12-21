// SPDX-License-Identifier: MIT
//
// Lightweight runtime QA coverage tracker for mobile and desktop verification runs.
// Records only static surface identifiers (destinations, settings sections, shell overlays,
// mobile chrome surfaces, and appearance/viewport profiles) — never note content, paths, or
// user text. Exposed on `window.__BRULION_QA_COVERAGE__` so automated E2E drivers and AI QA
// agents can query what was actually rendered during a session and identify gaps.

export interface QaAppearanceProfile {
  theme: 'dark' | 'light';
  language: string;
  density: string;
  borderlessSheet: boolean;
  viewport: string;
  editorMode: 'outliner' | 'source';
  vimMode?: boolean;
}

export interface QaCoverageSnapshot {
  destinations: string[];
  settingsSections: string[];
  overlays: string[];
  surfaces: string[];
  menus: string[];
  appearances: QaAppearanceProfile[];
  startedAt: string;
}

export interface QaCoverageHandle {
  snapshot: () => QaCoverageSnapshot;
  reset: () => void;
  recordDestination: (destination: string) => void;
  recordSettingsSection: (section: string) => void;
  recordOverlay: (name: string) => void;
  recordSurface: (name: string) => void;
  recordMenu: (name: string) => void;
  recordAppearance: (profile: QaAppearanceProfile) => void;
  /**
   * The layout-health probe (`layoutProbe.ts`), loaded on the first call: one module serves the
   * desktop remote control and the Android sweep over CDP, and the start-up bundle does not carry it.
   */
  layoutProbe: () => Promise<typeof import('./layoutProbe')>;
}

const destinations = new Set<string>();
const settingsSections = new Set<string>();
const overlays = new Set<string>();
const surfaces = new Set<string>();
const menus = new Set<string>();
const appearances = new Map<string, QaAppearanceProfile>();
let startedAt = new Date().toISOString();

/**
 * Maps live DOM selectors of menus, popovers, and hover-revealed toolbars to their canonical
 * `menus` entry IDs in `tests/android/mobile-surface-manifest.json`.
 */
export const KNOWN_QA_MENU_SELECTORS: ReadonlyArray<readonly [string, string]> = [
  ['.met-img[data-bar-open="true"] .met-img__bar', 'image-embed-toolbar'],
  ['#shell-rail-focus-tip, [data-testid="desktop-rail"][data-expanded="true"]', 'rail-hover-tooltips'],
  ['[data-testid="block-menu"]', 'block-context-menu'],
  ['[data-testid="editor-autocomplete"][data-kind="slash"], [data-testid="slash-date-picker"]', 'slash-command-menu'],
  ['[data-testid="page-desktop-more-menu"]', 'page-more-menu'],
  ['[data-testid="page-mobile-menu"]', 'page-mobile-actions-sheet'],
  ['[data-testid="page-icon-cover-popover"]', 'page-icon-cover-popover'],
  ['[data-testid="journal-jump-dialog"]', 'journal-jump-popover'],
  ['[data-testid="tasks-filter-panel"]', 'tasks-filter-sort-panel'],
  ['[data-testid="task-status-menu"]', 'task-status-menu'],
  ['[data-testid="calendar-add-dialog"]', 'calendar-add-event-popover'],
  ['[data-testid="base-columns-popover"]', 'bases-columns-popover'],
  ['[data-testid="allpages-bulk-tag-popover"]', 'allpages-sort-filter-controls'],
  ['[data-testid="pagetree-context-menu"]', 'pagetree-context-menu'],
  ['[data-testid="itable-sort-filter-popover"]', 'table-column-popover'],
  ['[data-testid="date-chip-menu"]', 'date-chip-menu'],
  ['[data-testid="spell-popover"]', 'spell-popover'],
  ['.link-hover-preview[role="tooltip"]', 'link-hover-preview'],
  ['[data-testid="typed-prop-type-menu"]', 'typed-property-type-menu'],
  ['[data-testid="agents-destination-menu"]', 'agents-destination-menu'],
  ['[data-testid="pdf-zoom-menu"]', 'pdf-zoom-menu'],
];

function appearanceKey(profile: QaAppearanceProfile): string {
  return [
    profile.theme,
    profile.language,
    profile.density,
    profile.borderlessSheet ? 'borderless' : 'framed',
    profile.viewport,
    profile.editorMode,
    profile.vimMode === undefined ? '' : profile.vimMode ? 'vim' : 'novim',
  ].join('|');
}

export function recordQaDestination(destination: string): void {
  if (destination) destinations.add(destination);
}

export function recordQaSettingsSection(section: string): void {
  if (section) settingsSections.add(section);
}

export function recordQaOverlay(name: string): void {
  if (name) overlays.add(name);
}

export function recordQaSurface(name: string): void {
  if (name) surfaces.add(name);
}

export function recordQaMenu(name: string): void {
  if (name) menus.add(name);
}

/**
 * Passively records any currently rendered menus, popovers, tooltips, or expanded hover toolbars
 * found under `root` (defaults to `document`).
 */
export function observeRenderedQaMenus(root?: Document | Element): void {
  const scope = root ?? (typeof document !== 'undefined' ? document : null);
  if (!scope) return;
  for (const [selector, menuId] of KNOWN_QA_MENU_SELECTORS) {
    if (scope.querySelector(selector)) {
      menus.add(menuId);
    }
  }
}

export function recordQaAppearance(profile: QaAppearanceProfile): void {
  appearances.set(appearanceKey(profile), { ...profile });
}

export function resetQaCoverage(): void {
  destinations.clear();
  settingsSections.clear();
  overlays.clear();
  surfaces.clear();
  menus.clear();
  appearances.clear();
  startedAt = new Date().toISOString();
}

export function getQaCoverageSnapshot(): QaCoverageSnapshot {
  const sortedAppearances = Array.from(appearances.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([, value]) => ({ ...value }));
  return {
    destinations: Array.from(destinations).sort(),
    settingsSections: Array.from(settingsSections).sort(),
    overlays: Array.from(overlays).sort(),
    surfaces: Array.from(surfaces).sort(),
    menus: Array.from(menus).sort(),
    appearances: sortedAppearances,
    startedAt,
  };
}

declare global {
  interface Window {
    __BRULION_QA_COVERAGE__?: QaCoverageHandle;
  }
}

function attachWindowHandle(): void {
  if (typeof window === 'undefined') return;
  window.__BRULION_QA_COVERAGE__ = {
    snapshot: getQaCoverageSnapshot,
    reset: resetQaCoverage,
    recordDestination: recordQaDestination,
    recordSettingsSection: recordQaSettingsSection,
    recordOverlay: recordQaOverlay,
    recordSurface: recordQaSurface,
    recordMenu: recordQaMenu,
    recordAppearance: recordQaAppearance,
    layoutProbe: () => import('./layoutProbe'),
  };
}

attachWindowHandle();
