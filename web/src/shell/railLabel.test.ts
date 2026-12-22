import { describe, expect, it } from 'vitest';
import { de } from '@/i18n/de';
import { en } from '@/i18n/en';
import { pl } from '@/i18n/pl';
import { SOFT_HYPHEN, tabletRailLabel } from './railLabel';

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
