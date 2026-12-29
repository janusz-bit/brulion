import { beforeEach, describe, expect, it } from 'vitest';
import {
  getQaCoverageSnapshot,
  recordQaAppearance,
  recordQaDestination,
  recordQaOverlay,
  recordQaSettingsSection,
  recordQaSurface,
  resetQaCoverage,
} from './qaCoverage';

describe('qaCoverage', () => {
  beforeEach(() => {
    resetQaCoverage();
  });

  it('records, deduplicates, and sorts visited destinations, settings, overlays, and surfaces', () => {
    recordQaDestination('tasks');
    recordQaDestination('journal');
    recordQaDestination('tasks');
    recordQaDestination('');

    recordQaSettingsSection('android');
    recordQaSettingsSection('appearance');
    recordQaSettingsSection('android');

    recordQaOverlay('palette');
    recordQaOverlay('conflicts');
    recordQaOverlay('palette');

    recordQaSurface('mobile-drawer');
    recordQaSurface('mobile-inspector');

    const snap = getQaCoverageSnapshot();
    expect(snap.destinations).toEqual(['journal', 'tasks']);
    expect(snap.settingsSections).toEqual(['android', 'appearance']);
    expect(snap.overlays).toEqual(['conflicts', 'palette']);
    expect(snap.surfaces).toEqual(['mobile-drawer', 'mobile-inspector']);
  });

  it('deduplicates appearance profiles by all option dimensions and supports reset', () => {
    recordQaAppearance({
      theme: 'light',
      language: 'pl',
      density: 'compact',
      borderlessSheet: false,
      viewport: 'phone',
      editorMode: 'source',
    });
    recordQaAppearance({
      theme: 'dark',
      language: 'en',
      density: 'comfortable',
      borderlessSheet: true,
      viewport: 'phone',
      editorMode: 'outliner',
      vimMode: false,
    });
    recordQaAppearance({
      theme: 'dark',
      language: 'en',
      density: 'comfortable',
      borderlessSheet: true,
      viewport: 'phone',
      editorMode: 'outliner',
      vimMode: false,
    });
    recordQaAppearance({
      theme: 'dark',
      language: 'en',
      density: 'comfortable',
      borderlessSheet: true,
      viewport: 'desktop',
      editorMode: 'outliner',
      vimMode: true,
    });

    const snap = getQaCoverageSnapshot();
    expect(snap.appearances).toHaveLength(3);
    expect(snap.appearances[0]?.theme).toBe('dark');
    expect(snap.appearances[0]?.vimMode).toBe(true);
    expect(snap.appearances[2]?.theme).toBe('light');

    resetQaCoverage();
    const afterReset = getQaCoverageSnapshot();
    expect(afterReset.destinations).toEqual([]);
    expect(afterReset.settingsSections).toEqual([]);
    expect(afterReset.overlays).toEqual([]);
    expect(afterReset.surfaces).toEqual([]);
    expect(afterReset.appearances).toEqual([]);
  });

  it('exposes a live handle on window.__BRULION_QA_COVERAGE__', () => {
    expect(window.__BRULION_QA_COVERAGE__).toBeDefined();
    window.__BRULION_QA_COVERAGE__?.recordDestination('bases');
    window.__BRULION_QA_COVERAGE__?.recordSettingsSection('sync');
    window.__BRULION_QA_COVERAGE__?.recordMenu('page-more-menu');
    window.__BRULION_QA_COVERAGE__?.recordMenu('block-context-menu');
    window.__BRULION_QA_COVERAGE__?.recordMenu('page-more-menu');
    expect(window.__BRULION_QA_COVERAGE__?.snapshot().destinations).toEqual(['bases']);
    expect(window.__BRULION_QA_COVERAGE__?.snapshot().settingsSections).toEqual(['sync']);
    expect(window.__BRULION_QA_COVERAGE__?.snapshot().menus).toEqual([
      'block-context-menu',
      'page-more-menu',
    ]);
    window.__BRULION_QA_COVERAGE__?.reset();
    expect(window.__BRULION_QA_COVERAGE__?.snapshot().destinations).toEqual([]);
    expect(window.__BRULION_QA_COVERAGE__?.snapshot().menus).toEqual([]);
  });

  it('observes open hover toolbars, tooltips, and menus present in the DOM', async () => {
    const { observeRenderedQaMenus } = await import('./qaCoverage');
    const wrap = document.createElement('div');
    wrap.innerHTML = `
      <span id="shell-rail-focus-tip" role="tooltip">Dziennik</span>
      <div data-testid="page-desktop-more-menu" role="menu"></div>
      <figure class="met-img" data-bar-open="true">
        <div class="met-img__bar" data-testid="image-toolbar-0" role="toolbar"></div>
      </figure>
    `;
    document.body.appendChild(wrap);
    try {
      observeRenderedQaMenus(wrap);
      const snap = getQaCoverageSnapshot();
      expect(snap.menus).toContain('rail-hover-tooltips');
      expect(snap.menus).toContain('page-more-menu');
      expect(snap.menus).toContain('image-embed-toolbar');
    } finally {
      wrap.remove();
    }
  });

  it('lets a driver load the layout probe on demand through the window handle', async () => {
    const handle = window.__BRULION_QA_COVERAGE__!;
    const probe = await handle.layoutProbe();
    expect(typeof probe.collectLayoutHealth).toBe('function');
    expect(typeof probe.inspectPopup).toBe('function');
    expect(typeof probe.startFocusTracking).toBe('function');
    expect(typeof probe.focusFindingsSince).toBe('function');
    const health = probe.collectLayoutHealth();
    expect(health.thresholds.touchTargetPx).toBe(44);
    expect(Array.isArray(health.findings)).toBe(true);
  });

  it('resetQaCoverage clears menus and refreshes startedAt under a pinned clock', async () => {
    const { vi } = await import('vitest');
    vi.useFakeTimers();
    try {
      vi.setSystemTime(new Date('2026-12-22T12:00:00.000Z'));
      resetQaCoverage();
      const firstStartedAt = getQaCoverageSnapshot().startedAt;
      expect(firstStartedAt).toBe('2026-12-22T12:00:00.000Z');

      recordQaDestination('journal');
      window.__BRULION_QA_COVERAGE__?.recordMenu('page-more-menu');
      expect(getQaCoverageSnapshot().menus).toEqual(['page-more-menu']);

      vi.setSystemTime(new Date('2026-12-22T13:30:00.000Z'));
      resetQaCoverage();
      const after = getQaCoverageSnapshot();
      expect(after.destinations).toEqual([]);
      expect(after.menus).toEqual([]);
      expect(after.startedAt).toBe('2026-12-22T13:30:00.000Z');
    } finally {
      vi.useRealTimers();
    }
  });
});
