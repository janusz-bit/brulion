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
    expect(window.__BRULION_QA_COVERAGE__?.snapshot().destinations).toEqual(['bases']);
    expect(window.__BRULION_QA_COVERAGE__?.snapshot().settingsSections).toEqual(['sync']);
    window.__BRULION_QA_COVERAGE__?.reset();
    expect(window.__BRULION_QA_COVERAGE__?.snapshot().destinations).toEqual([]);
  });
});
