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
  recordAppearance: (profile: QaAppearanceProfile) => void;
}

const destinations = new Set<string>();
const settingsSections = new Set<string>();
const overlays = new Set<string>();
const surfaces = new Set<string>();
const appearances = new Map<string, QaAppearanceProfile>();
let startedAt = new Date().toISOString();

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

export function recordQaAppearance(profile: QaAppearanceProfile): void {
  appearances.set(appearanceKey(profile), { ...profile });
}

export function resetQaCoverage(): void {
  destinations.clear();
  settingsSections.clear();
  overlays.clear();
  surfaces.clear();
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
    recordAppearance: recordQaAppearance,
  };
}

attachWindowHandle();
