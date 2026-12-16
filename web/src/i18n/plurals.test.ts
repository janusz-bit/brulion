import { act, render, screen } from '@testing-library/react';
import { createElement } from 'react';
import { describe, expect, it } from 'vitest';
import { useAppStore } from '@/store/appStore';
import type { UiLanguage } from '@/rpc';
import { de } from './de';
import { en } from './en';
import { pluralForm, registerDictionary, translatePlural, type PluralKey } from './index';
import { pl } from './pl';
import { useI18n } from './useI18n';

registerDictionary('pl', pl);
registerDictionary('en', en);
registerDictionary('de', de);

const COUNTS = [0, 1, 2, 3, 4, 5, 11, 12, 14, 21, 22, 24, 25, 101, 102, 112] as const;

/** Expected noun for each count: Polish one / few / many, English and German one / other. */
const EXPECTED: Record<PluralKey, Record<UiLanguage, [string, string, string]>> = {
  syncConflict: {
    pl: ['konflikt', 'konflikty', 'konfliktów'],
    en: ['conflict', 'conflicts', 'conflicts'],
    de: ['Konflikt', 'Konflikte', 'Konflikte'],
  },
  settingsSyncConflicts: {
    pl: ['konflikt', 'konflikty', 'konfliktów'],
    en: ['conflict', 'conflicts', 'conflicts'],
    de: ['Konflikt', 'Konflikte', 'Konflikte'],
  },
  searchResultsCount: {
    pl: ['wynik', 'wyniki', 'wyników'],
    en: ['result', 'results', 'results'],
    de: ['Ergebnis', 'Ergebnisse', 'Ergebnisse'],
  },
  graphConnections: {
    pl: ['połączenie', 'połączenia', 'połączeń'],
    en: ['link', 'links', 'links'],
    de: ['Verbindung', 'Verbindungen', 'Verbindungen'],
  },
  projectsOpenThreads: {
    pl: ['wątek', 'wątki', 'wątków'],
    en: ['thread', 'threads', 'threads'],
    de: ['Thread', 'Threads', 'Threads'],
  },
  canvasStatsCards: {
    pl: ['karta', 'karty', 'kart'],
    en: ['card', 'cards', 'cards'],
    de: ['Karte', 'Karten', 'Karten'],
  },
  canvasStatsLinks: {
    pl: ['połączenie', 'połączenia', 'połączeń'],
    en: ['link', 'links', 'links'],
    de: ['Verbindung', 'Verbindungen', 'Verbindungen'],
  },
};

/** Polish category by hand, independent of the implementation under test. */
function polishIndex(n: number): 0 | 1 | 2 {
  if (n === 1) return 0;
  const d = n % 10;
  const h = n % 100;
  return d >= 2 && d <= 4 && !(h >= 12 && h <= 14) ? 1 : 2;
}

describe('count strings follow the language plural rules', () => {
  for (const key of Object.keys(EXPECTED) as PluralKey[]) {
    for (const language of ['pl', 'en', 'de'] as UiLanguage[]) {
      it(`${key} in ${language}`, () => {
        const forms = EXPECTED[key][language];
        const actual = COUNTS.map((n) => translatePlural(language, key, n));
        const expected = COUNTS.map((n) => {
          const index = language === 'pl' ? polishIndex(n) : n === 1 ? 0 : 1;
          return `${n} ${forms[index]}`;
        });
        expect(actual).toEqual(expected);
      });
    }
  }

  it('spells the Polish examples from the bug report', () => {
    expect(translatePlural('pl', 'syncConflict', 1)).toBe('1 konflikt');
    expect(translatePlural('pl', 'syncConflict', 2)).toBe('2 konflikty');
    expect(translatePlural('pl', 'syncConflict', 5)).toBe('5 konfliktów');
    expect(translatePlural('pl', 'syncConflict', 12)).toBe('12 konfliktów');
    expect(translatePlural('pl', 'syncConflict', 22)).toBe('22 konflikty');
    expect(translatePlural('pl', 'searchResultsCount', 1)).toBe('1 wynik');
    expect(translatePlural('en', 'searchResultsCount', 1)).toBe('1 result');
  });
});

describe('pluralForm', () => {
  it('maps counts to One / Few / Many in Polish and One / Many elsewhere', () => {
    expect(COUNTS.map((n) => pluralForm('pl', n))).toEqual([
      'Many', 'One', 'Few', 'Few', 'Few', 'Many', 'Many', 'Many', 'Many', 'Many', 'Few', 'Few',
      'Many', 'Many', 'Few', 'Many',
    ]);
    for (const language of ['en', 'de'] as UiLanguage[]) {
      expect(COUNTS.map((n) => pluralForm(language, n))).toEqual(
        COUNTS.map((n) => (n === 1 ? 'One' : 'Many')),
      );
    }
    expect(pluralForm('pl', -1)).toBe('One');
    expect(pluralForm('pl', 2.7)).toBe('Few');
  });
});

function ConflictProbe({ count }: { count: number }) {
  const { tp } = useI18n();
  return createElement('span', { 'data-testid': 'conflicts' }, tp('syncConflict', count));
}

describe('useI18n().tp', () => {
  it('renders the count string in the current language and form', () => {
    act(() => useAppStore.setState({ language: 'pl' }));
    const { rerender } = render(createElement(ConflictProbe, { count: 5 }));
    expect(screen.getByTestId('conflicts')).toHaveTextContent('5 konfliktów');
    rerender(createElement(ConflictProbe, { count: 3 }));
    expect(screen.getByTestId('conflicts')).toHaveTextContent('3 konflikty');
    act(() => useAppStore.setState({ language: 'en' }));
    expect(screen.getByTestId('conflicts')).toHaveTextContent('3 conflicts');
    rerender(createElement(ConflictProbe, { count: 1 }));
    expect(screen.getByTestId('conflicts')).toHaveTextContent('1 conflict');
  });
});
