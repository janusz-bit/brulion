import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { de } from '@/i18n/de';
import { en } from '@/i18n/en';
import { pl } from '@/i18n/pl';
import { Rail } from '@/shell/Rail';
import { useAppStore } from '@/store/appStore';
import { labelsOf } from './domItems';
import { SOFT_HYPHEN, tabletRailLabel } from './railLabel';

/**
 * The sync button's text is too long for the 90 px tablet rail in Polish and German. Its text
 * there carries a soft hyphen (WebKitGTK follows one without a dictionary); the accessible name
 * and the desktop rail keep the shared string.
 */

const PRISTINE = useAppStore.getState();

function syncedIn(language: 'pl' | 'de' | 'en', state: 'synced' | 'syncing' = 'synced') {
  useAppStore.setState({
    language,
    syncStatus: {
      state,
      provider: 'Nextcloud',
      lastSyncedAt: '14:20',
      conflictCount: 0,
    },
    conflicts: [],
  });
}

afterEach(() => {
  cleanup();
  useAppStore.setState(PRISTINE, true);
});

describe('the sync button in the tablet rail', () => {
  it.each([
    ['pl', 'synced', `Zsynchroni${SOFT_HYPHEN}zowano`],
    ['pl', 'syncing', `Synchroni${SOFT_HYPHEN}zacja…`],
    ['de', 'synced', `Synchroni${SOFT_HYPHEN}siert`],
  ] as const)('breaks its %s %s text at a syllable', (language, state, text) => {
    syncedIn(language, state);
    render(<Rail tablet />);
    const button = screen.getByTestId('rail-sync-btn');
    expect(button.querySelector('.shell-rail__label')?.textContent).toBe(text);
    // The accessible name is the action, without any soft hyphen.
    expect(button.getAttribute('aria-label')).not.toContain(SOFT_HYPHEN);
    // The remote control finds the button by the word as it is read.
    expect(labelsOf(button)).toContain(text.replace(SOFT_HYPHEN, ''));
  });

  it('keeps the shared string on the desktop rail', () => {
    syncedIn('pl');
    render(<Rail />);
    expect(screen.getByTestId('rail-sync-btn').querySelector('.shell-rail__label')?.textContent).toBe(
      'Zsynchronizowano',
    );
  });

  it('leaves English as it is', () => {
    syncedIn('en');
    render(<Rail tablet />);
    expect(screen.getByTestId('rail-sync-btn').querySelector('.shell-rail__label')?.textContent).toBe(
      'Synced',
    );
  });
});

describe('tabletRailLabel', () => {
  it.each([
    ['Zsynchronizowano', `Zsynchroni${SOFT_HYPHEN}zowano`],
    ['Synchronizacja…', `Synchroni${SOFT_HYPHEN}zacja…`],
    ['Synchronisiert', `Synchroni${SOFT_HYPHEN}siert`],
    ['Synchronisiert…', `Synchroni${SOFT_HYPHEN}siert…`],
  ])('breaks %s at its syllable', (label, expected) => {
    expect(tabletRailLabel(label)).toBe(expected);
  });

  it('leaves the labels that fit as they are', () => {
    for (const label of ['Synced', 'Syncing…', 'Offline', 'To urządzenie', '2 konflikty', '']) {
      expect(tabletRailLabel(label)).toBe(label);
    }
  });

  it('only adds soft hyphens: the text is the shared string without them', () => {
    for (const dict of [en, pl, de]) {
      for (const key of ['syncSynced', 'syncSyncing', 'syncOffline', 'syncLocal'] as const) {
        expect(tabletRailLabel(dict[key]).replaceAll(SOFT_HYPHEN, '')).toBe(dict[key]);
      }
    }
  });
});
