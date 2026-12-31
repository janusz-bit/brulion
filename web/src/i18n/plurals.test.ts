import { act, render, screen } from '@testing-library/react';
import { createElement } from 'react';
import { describe, expect, it } from 'vitest';
import { useAppStore } from '@/store/appStore';
import type { UiLanguage } from '@/rpc';
import { de } from './de';
import { en } from './en';
import {
  pluralForm,
  registerDictionary,
  translate,
  translatePlural,
  type PluralKey,
} from './index';
import { pl } from './pl';
import { useI18n } from './useI18n';

registerDictionary('pl', pl);
registerDictionary('en', en);
registerDictionary('de', de);

const COUNTS = [0, 1, 2, 3, 4, 5, 11, 12, 14, 21, 22, 24, 25, 101, 102, 112] as const;

/** Expected noun for each count: Polish one / few / many, English and German one / other. */
const EXPECTED: Partial<Record<PluralKey, Record<UiLanguage, [string, string, string]>>> = {
  lifecycleCleanupKeptToast: {
    pl: [
      'plik zostaje: coś może go używać',
      'pliki zostają: coś może ich używać',
      'plików zostaje: coś może ich używać',
    ],
    en: [
      'file stays: something may use it',
      'files stay: something may use them',
      'files stay: something may use them',
    ],
    de: [
      'Datei bleibt: Etwas könnte sie verwenden',
      'Dateien bleiben: Etwas könnte sie verwenden',
      'Dateien bleiben: Etwas könnte sie verwenden',
    ],
  },
  lifecycleCleanupFailedToast: {
    pl: [
      'pliku nie udało się przenieść do kosza',
      'plików nie udało się przenieść do kosza',
      'plików nie udało się przenieść do kosza',
    ],
    en: [
      'file could not be moved to trash',
      'files could not be moved to trash',
      'files could not be moved to trash',
    ],
    de: [
      'Datei konnte nicht in den Papierkorb verschoben werden',
      'Dateien konnten nicht in den Papierkorb verschoben werden',
      'Dateien konnten nicht in den Papierkorb verschoben werden',
    ],
  },
  lifecycleCleanupUnread: {
    pl: [
      'pliku nie udało się odczytać. Na liście nie ma tego, co wymienia jego tekst.',
      'plików nie udało się odczytać. Na liście nie ma tego, co wymienia ich tekst.',
      'plików nie udało się odczytać. Na liście nie ma tego, co wymienia ich tekst.',
    ],
    en: [
      'file could not be read. What its text names is not listed.',
      'files could not be read. What their text names is not listed.',
      'files could not be read. What their text names is not listed.',
    ],
    de: [
      'Datei konnte nicht gelesen werden. Was ihr Text nennt, steht nicht in der Liste.',
      'Dateien konnten nicht gelesen werden. Was ihr Text nennt, steht nicht in der Liste.',
      'Dateien konnten nicht gelesen werden. Was ihr Text nennt, steht nicht in der Liste.',
    ],
  },
  lifecycleCleanupUnreadPart: {
    pl: [
      'pliku nie udało się odczytać w całości. Pliki z tej listy mogą być w nim używane.',
      'plików nie udało się odczytać w całości. Pliki z tej listy mogą być w nich używane.',
      'plików nie udało się odczytać w całości. Pliki z tej listy mogą być w nich używane.',
    ],
    en: [
      'file could not be read in full. Files on this list may be used there.',
      'files could not be read in full. Files on this list may be used there.',
      'files could not be read in full. Files on this list may be used there.',
    ],
    de: [
      'Datei konnte nicht vollständig gelesen werden. Dateien dieser Liste könnten dort verwendet werden.',
      'Dateien konnten nicht vollständig gelesen werden. Dateien dieser Liste könnten dort verwendet werden.',
      'Dateien konnten nicht vollständig gelesen werden. Dateien dieser Liste könnten dort verwendet werden.',
    ],
  },
  lifecycleCleanupLocked: {
    pl: [
      'notatka zawiera zaszyfrowany tekst, który jest zablokowany. Pliki z tej listy mogą być w niej używane. Otwórz ją i odblokuj, a potem skanuj ponownie.',
      'notatki zawierają zaszyfrowany tekst, który jest zablokowany. Pliki z tej listy mogą być w nich używane. Otwórz je i odblokuj, a potem skanuj ponownie.',
      'notatek zawiera zaszyfrowany tekst, który jest zablokowany. Pliki z tej listy mogą być w nich używane. Otwórz je i odblokuj, a potem skanuj ponownie.',
    ],
    en: [
      'note has locked encrypted text. Files on this list may be used there. Open and unlock it, then scan again.',
      'notes have locked encrypted text. Files on this list may be used there. Open and unlock them, then scan again.',
      'notes have locked encrypted text. Files on this list may be used there. Open and unlock them, then scan again.',
    ],
    de: [
      'Notiz enthält gesperrten verschlüsselten Text. Dateien dieser Liste könnten dort verwendet werden. Öffne und entsperre sie und prüfe dann erneut.',
      'Notizen enthalten gesperrten verschlüsselten Text. Dateien dieser Liste könnten dort verwendet werden. Öffne und entsperre sie und prüfe dann erneut.',
      'Notizen enthalten gesperrten verschlüsselten Text. Dateien dieser Liste könnten dort verwendet werden. Öffne und entsperre sie und prüfe dann erneut.',
    ],
  },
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
        const forms = EXPECTED[key]?.[language] ?? ['', '', ''];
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

/** Every count string of the dictionaries, found by its forms (independent of `PluralKey`). */
function allPluralBases(): string[] {
  return Object.keys(pl)
    .filter((key) => key.endsWith('One') && `${key.slice(0, -3)}Few` in pl && `${key.slice(0, -3)}Many` in pl)
    .map((key) => key.slice(0, -3));
}

describe('every count string picks the form of its language', () => {
  const dictionaries: Record<UiLanguage, Record<string, string>> = { pl, en, de };
  const bases = allPluralBases();

  it('finds the count strings of the dictionaries', () => {
    expect(bases.length).toBeGreaterThanOrEqual(120);
    expect(bases).toContain('replaceOccurrencesCount');
    expect(bases).toContain('notificationsUnreadCount');
  });

  for (const language of ['pl', 'en', 'de'] as UiLanguage[]) {
    it(`renders the One / Few / Many form for each of the ${COUNTS.length} counts in ${language}`, () => {
      const wrong: string[] = [];
      for (const base of bases) {
        for (const n of COUNTS) {
          const index = language === 'pl' ? polishIndex(n) : n === 1 ? 0 : 2;
          const form = ['One', 'Few', 'Many'][index];
          const expected = (dictionaries[language][`${base}${form}`] ?? '').replaceAll('{count}', String(n));
          const actual = translatePlural(language, base as PluralKey, n);
          if (actual !== expected) wrong.push(`${language} ${base} ${n}: "${actual}" != "${expected}"`);
        }
      }
      expect(wrong).toEqual([]);
    });
  }

  it('shows the number it was given when the caller formats it', () => {
    expect(translatePlural('pl', 'countTokens', 12400, { count: '12.4k' })).toBe('12.4k tokenów');
    expect(translatePlural('pl', 'countTokens', 1, { count: '1' })).toBe('1 token');
    expect(translatePlural('en', 'countTokens', 2_000_000, { count: '2.0M' })).toBe('2.0M tokens');
  });
});

type Forms<T> = { pl: [T, T, T, T]; en: [T, T]; de: [T, T] };

/** `pl` is the text for the counts 1, 2, 5 and 22; `en` and `de` for 1 and 2. */
const SENTENCES: Array<{ key: PluralKey; params?: Record<string, string | number>; text: Forms<string> }> = [
  {
    key: 'statusAgentWaiting',
    text: {
      pl: ['1 czeka', '2 czekają', '5 czeka', '22 czekają'],
      en: ['1 waiting', '2 waiting'],
      de: ['1 wartet', '2 warten'],
    },
  },
  {
    key: 'daysWithNotes',
    text: {
      pl: ['1 dzień z notatkami', '2 dni z notatkami', '5 dni z notatkami', '22 dni z notatkami'],
      en: ['1 day with notes', '2 days with notes'],
      de: ['1 Tag mit Notizen', '2 Tage mit Notizen'],
    },
  },
  {
    key: 'syncToastConflict',
    params: { uploaded: 1, downloaded: 2, merged: 3 },
    text: {
      pl: [
        'Zsynchronizowano z 1 konfliktem (↑1 ↓2 ⇄3)',
        'Zsynchronizowano z 2 konfliktami (↑1 ↓2 ⇄3)',
        'Zsynchronizowano z 5 konfliktami (↑1 ↓2 ⇄3)',
        'Zsynchronizowano z 22 konfliktami (↑1 ↓2 ⇄3)',
      ],
      en: ['Synced with 1 conflict (↑1 ↓2 ⇄3)', 'Synced with 2 conflicts (↑1 ↓2 ⇄3)'],
      de: ['Synchronisiert mit 1 Konflikt (↑1 ↓2 ⇄3)', 'Synchronisiert mit 2 Konflikten (↑1 ↓2 ⇄3)'],
    },
  },
  {
    key: 'caldavSyncFailedSources',
    text: {
      pl: [
        'Synchronizacja CalDAV zakończona z błędem w 1 źródle',
        'Synchronizacja CalDAV zakończona z błędami w 2 źródłach',
        'Synchronizacja CalDAV zakończona z błędami w 5 źródłach',
        'Synchronizacja CalDAV zakończona z błędami w 22 źródłach',
      ],
      en: ['CalDAV sync finished with 1 failed source', 'CalDAV sync finished with 2 failed sources'],
      de: [
        'CalDAV-Synchronisierung beendet: 1 Quelle fehlgeschlagen',
        'CalDAV-Synchronisierung beendet: 2 Quellen fehlgeschlagen',
      ],
    },
  },
  {
    key: 'settingsSyncProgressAria',
    params: { done: 1 },
    text: {
      pl: ['1 z 1 pliku', '1 z 2 plików', '1 z 5 plików', '1 z 22 plików'],
      en: ['1 of 1 file', '1 of 2 files'],
      de: ['1 von 1 Datei', '1 von 2 Dateien'],
    },
  },
  {
    key: 'settingsSyncGuardSummary',
    params: { deleted: 1, percent: 50 },
    text: {
      pl: [
        'Ta synchronizacja usunęłaby 1 z 1 pliku (50%).',
        'Ta synchronizacja usunęłaby 1 z 2 plików (50%).',
        'Ta synchronizacja usunęłaby 1 z 5 plików (50%).',
        'Ta synchronizacja usunęłaby 1 z 22 plików (50%).',
      ],
      en: ['This sync would delete 1 of 1 file (50%).', 'This sync would delete 1 of 2 files (50%).'],
      de: [
        'Diese Synchronisierung würde 1 von 1 Datei löschen (50 %).',
        'Diese Synchronisierung würde 1 von 2 Dateien löschen (50 %).',
      ],
    },
  },
  {
    key: 'settingsSyncGuardBanner',
    text: {
      pl: [
        'Synchronizacja wstrzymana — usunęłaby 1 plik.',
        'Synchronizacja wstrzymana — usunęłaby 2 pliki.',
        'Synchronizacja wstrzymana — usunęłaby 5 plików.',
        'Synchronizacja wstrzymana — usunęłaby 22 pliki.',
      ],
      en: ['Sync is paused — it would delete 1 file.', 'Sync is paused — it would delete 2 files.'],
      de: [
        'Synchronisierung pausiert – sie würde 1 Datei löschen.',
        'Synchronisierung pausiert – sie würde 2 Dateien löschen.',
      ],
    },
  },
  {
    key: 'lifecycleBackupsKeepWarning',
    text: {
      pl: [
        'Przy następnej kopii zostanie usunięta 1 najstarsza.',
        'Przy następnej kopii zostaną usunięte 2 najstarsze.',
        'Przy następnej kopii zostanie usuniętych 5 najstarszych.',
        'Przy następnej kopii zostaną usunięte 22 najstarsze.',
      ],
      en: ['The next backup will remove the 1 oldest.', 'The next backup will remove the 2 oldest.'],
      de: [
        'Bei der nächsten Sicherung wird die 1 älteste entfernt.',
        'Bei der nächsten Sicherung werden die 2 ältesten entfernt.',
      ],
    },
  },
  {
    key: 'settingsSchedulesFoundDueToast',
    text: {
      pl: [
        'Znaleziono 1 zaplanowaną rozmowę do uruchomienia',
        'Znaleziono 2 zaplanowane rozmowy do uruchomienia',
        'Znaleziono 5 zaplanowanych rozmów do uruchomienia',
        'Znaleziono 22 zaplanowane rozmowy do uruchomienia',
      ],
      en: ['1 scheduled conversation is due', '2 scheduled conversations are due'],
      de: ['1 geplantes KI-Gespräch ist fällig', '2 geplante KI-Gespräche sind fällig'],
    },
  },
  {
    key: 'pageBacklinksCount',
    text: {
      pl: ['1 link zwrotny', '2 linki zwrotne', '5 linków zwrotnych', '22 linki zwrotne'],
      en: ['1 backlink', '2 backlinks'],
      de: ['1 Backlink', '2 Backlinks'],
    },
  },
  {
    key: 'tasksResultsCount',
    text: {
      pl: ['1 zadanie', '2 zadania', '5 zadań', '22 zadania'],
      en: ['1 task', '2 tasks'],
      de: ['1 Aufgabe', '2 Aufgaben'],
    },
  },
  {
    key: 'gymVolumeSets',
    text: {
      pl: ['1 seria', '2 serie', '5 serii', '22 serie'],
      en: ['1 set', '2 sets'],
      de: ['1 Satz', '2 Sätze'],
    },
  },
  {
    key: 'fsrsReady',
    text: {
      pl: [
        '1 powtórka · gotowa do dopasowania',
        '2 powtórki · gotowe do dopasowania',
        '5 powtórek · gotowe do dopasowania',
        '22 powtórki · gotowe do dopasowania',
      ],
      en: ['1 review · ready to fit', '2 reviews · ready to fit'],
      de: ['1 Wiederholung · bereit zur Anpassung', '2 Wiederholungen · bereit zur Anpassung'],
    },
  },
  {
    key: 'fcSetFitTooFew',
    params: { have: 3 },
    text: {
      pl: [
        'Potrzeba co najmniej 1 powtórki (masz 3).',
        'Potrzeba co najmniej 2 powtórek (masz 3).',
        'Potrzeba co najmniej 5 powtórek (masz 3).',
        'Potrzeba co najmniej 22 powtórek (masz 3).',
      ],
      en: ['Needs at least 1 review (you have 3).', 'Needs at least 2 reviews (you have 3).'],
      de: ['Mindestens 1 Wiederholung nötig (du hast 3).', 'Mindestens 2 Wiederholungen nötig (du hast 3).'],
    },
  },
  {
    key: 'replaceMatchesCount',
    text: {
      pl: ['1 trafienie', '2 trafienia', '5 trafień', '22 trafienia'],
      en: ['1 match', '2 matches'],
      de: ['1 Treffer', '2 Treffer'],
    },
  },
  {
    key: 'replaceOccurrencesCount',
    text: {
      pl: ['1 wystąpienie', '2 wystąpienia', '5 wystąpień', '22 wystąpienia'],
      en: ['1 occurrence', '2 occurrences'],
      de: ['1 Treffer', '2 Treffer'],
    },
  },
  {
    key: 'replacePagesCount',
    text: {
      pl: ['1 stronie', '2 stronach', '5 stronach', '22 stronach'],
      en: ['1 page', '2 pages'],
      de: ['1 Seite', '2 Seiten'],
    },
  },
  {
    key: 'replaceSelectedPages',
    params: { selected: 1 },
    text: {
      pl: ['Zaznaczono 1 z 1 strony', 'Zaznaczono 1 z 2 stron', 'Zaznaczono 1 z 5 stron', 'Zaznaczono 1 z 22 stron'],
      en: ['1 of 1 page selected', '1 of 2 pages selected'],
      de: ['1 von 1 Seite ausgewählt', '1 von 2 Seiten ausgewählt'],
    },
  },
  {
    key: 'settingsIoExportSummary',
    params: { size: '1 KB' },
    text: {
      pl: ['Zapisano 1 plik (1 KB)', 'Zapisano 2 pliki (1 KB)', 'Zapisano 5 plików (1 KB)', 'Zapisano 22 pliki (1 KB)'],
      en: ['Wrote 1 file (1 KB)', 'Wrote 2 files (1 KB)'],
      de: ['1 Datei geschrieben (1 KB)', '2 Dateien geschrieben (1 KB)'],
    },
  },
  {
    key: 'conflictsMergeProgress',
    params: { done: 1 },
    text: {
      pl: ['Rozwiązano 1 z 1 konfliktu', 'Rozwiązano 1 z 2 konfliktów', 'Rozwiązano 1 z 5 konfliktów', 'Rozwiązano 1 z 22 konfliktów'],
      en: ['Resolved 1 of 1 conflict', 'Resolved 1 of 2 conflicts'],
      de: ['1 von 1 Konflikt gelöst', '1 von 2 Konflikten gelöst'],
    },
  },
  {
    key: 'lifecycleStatsJournalStreakValue',
    params: { longest: 9 },
    text: {
      pl: ['1 dzień (rekord 9)', '2 dni (rekord 9)', '5 dni (rekord 9)', '22 dni (rekord 9)'],
      en: ['1 day (best 9)', '2 days (best 9)'],
      de: ['1 Tag (Bestwert 9)', '2 Tage (Bestwert 9)'],
    },
  },
  {
    key: 'notificationsUnreadCount',
    text: {
      pl: ['1 nieprzeczytane', '2 nieprzeczytane', '5 nieprzeczytanych', '22 nieprzeczytane'],
      en: ['1 unread', '2 unread'],
      de: ['1 ungelesen', '2 ungelesen'],
    },
  },
  {
    key: 'mediaSetReindexing',
    params: { done: 0 },
    text: {
      pl: ['Indeksowanie… 0 / 1 notatki', 'Indeksowanie… 0 / 2 notatek', 'Indeksowanie… 0 / 5 notatek', 'Indeksowanie… 0 / 22 notatek'],
      en: ['Reindexing… 0 / 1 note', 'Reindexing… 0 / 2 notes'],
      de: ['Wird indexiert… 0 / 1 Notiz', 'Wird indexiert… 0 / 2 Notizen'],
    },
  },
  {
    key: 'tagsSnippetsMore',
    text: {
      pl: ['+1 blok więcej', '+2 bloki więcej', '+5 bloków więcej', '+22 bloki więcej'],
      en: ['+1 more block', '+2 more blocks'],
      de: ['+1 weiterer Block', '+2 weitere Blöcke'],
    },
  },
  {
    key: 'agentsRemotePicturesTooMany',
    text: {
      pl: [
        'Do jednej wiadomości można dołączyć najwyżej 1 obraz.',
        'Do jednej wiadomości można dołączyć najwyżej 2 obrazy.',
        'Do jednej wiadomości można dołączyć najwyżej 5 obrazów.',
        'Do jednej wiadomości można dołączyć najwyżej 22 obrazy.',
      ],
      en: ['A message takes 1 picture at most.', 'A message takes 2 pictures at most.'],
      de: ['Eine Nachricht nimmt höchstens 1 Bild an.', 'Eine Nachricht nimmt höchstens 2 Bilder an.'],
    },
  },
  {
    key: 'attachmentsDocScanDone',
    params: { embed: '![[a.pdf]]' },
    text: {
      pl: ['Utworzono PDF (1 str.): ![[a.pdf]]', 'Utworzono PDF (2 str.): ![[a.pdf]]', 'Utworzono PDF (5 str.): ![[a.pdf]]', 'Utworzono PDF (22 str.): ![[a.pdf]]'],
      en: ['Created PDF (1 page): ![[a.pdf]]', 'Created PDF (2 pages): ![[a.pdf]]'],
      de: ['PDF erstellt (1 S.): ![[a.pdf]]', 'PDF erstellt (2 S.): ![[a.pdf]]'],
    },
  },
  {
    key: 'extPrefsSkipped',
    text: {
      pl: [
        'Nie udało się pokazać ustawień: 1',
        'Nie udało się pokazać ustawień: 2',
        'Nie udało się pokazać ustawień: 5',
        'Nie udało się pokazać ustawień: 22',
      ],
      en: ['1 setting could not be shown', '2 settings could not be shown'],
      de: ['1 Einstellung konnte nicht angezeigt werden', '2 Einstellungen konnten nicht angezeigt werden'],
    },
  },
  {
    key: 'extReviewWasmSummary',
    params: { size: '2 KB' },
    text: {
      pl: [
        '[Osadzony plik binarny WASM: 2 KB (1 wiersz) — zweryfikowano SHA-256]',
        '[Osadzony plik binarny WASM: 2 KB (2 wiersze) — zweryfikowano SHA-256]',
        '[Osadzony plik binarny WASM: 2 KB (5 wierszy) — zweryfikowano SHA-256]',
        '[Osadzony plik binarny WASM: 2 KB (22 wiersze) — zweryfikowano SHA-256]',
      ],
      en: [
        '[Embedded WASM binary: 2 KB (1 line) — SHA-256 verified]',
        '[Embedded WASM binary: 2 KB (2 lines) — SHA-256 verified]',
      ],
      de: [
        '[Eingebettete WASM-Binärdatei: 2 KB (1 Zeile) — SHA-256 verifiziert]',
        '[Eingebettete WASM-Binärdatei: 2 KB (2 Zeilen) — SHA-256 verifiziert]',
      ],
    },
  },
  {
    key: 'settingsClipperConnectedToast',
    text: {
      pl: [
        'Połączono przeglądarki: 1',
        'Połączono przeglądarki: 2',
        'Połączono przeglądarki: 5',
        'Połączono przeglądarki: 22',
      ],
      en: ['Connected 1 browser', 'Connected 2 browsers'],
      de: ['1 Browser verbunden', '2 Browser verbunden'],
    },
  },
  {
    key: 'journalMissed',
    text: {
      pl: ['Pominięto 1 przypomnienie', 'Pominięto 2 przypomnienia', 'Pominięto 5 przypomnień', 'Pominięto 22 przypomnienia'],
      en: ['1 reminder was missed', '2 reminders were missed'],
      de: ['1 Erinnerung wurde verpasst', '2 Erinnerungen wurden verpasst'],
    },
  },
  {
    key: 'baseGridCellsConflict',
    text: {
      pl: [
        '1 komórka zmieniła się w pliku — nie nadpisano. Twoje wartości nie zostały zapisane.',
        '2 komórki zmieniły się w pliku — nie nadpisano. Twoje wartości nie zostały zapisane.',
        '5 komórek zmieniło się w pliku — nie nadpisano. Twoje wartości nie zostały zapisane.',
        '22 komórki zmieniły się w pliku — nie nadpisano. Twoje wartości nie zostały zapisane.',
      ],
      en: [
        '1 cell changed in the file and was not overwritten. Your values were not saved.',
        '2 cells changed in the file and were not overwritten. Your values were not saved.',
      ],
      de: [
        '1 Zelle wurde in der Datei geändert und nicht überschrieben. Deine Werte wurden nicht gespeichert.',
        '2 Zellen wurden in der Datei geändert und nicht überschrieben. Deine Werte wurden nicht gespeichert.',
      ],
    },
  },
];

describe('count sentences read right at the counts 1, 2, 5 and 22', () => {
  for (const { key, params, text } of SENTENCES) {
    it(`${key}`, () => {
      expect([1, 2, 5, 22].map((n) => translatePlural('pl', key, n, params))).toEqual(text.pl);
      expect([1, 2].map((n) => translatePlural('en', key, n, params))).toEqual(text.en);
      expect([1, 2].map((n) => translatePlural('de', key, n, params))).toEqual(text.de);
    });
  }
});

describe('sentences with several counts are built from fragments', () => {
  const COMBINATIONS: Array<[number, number]> = [[1, 1], [2, 2], [5, 5], [22, 22]];

  it('the replace toast agrees both nouns: 1, 2, 5 and 22', () => {
    const toast = (language: UiLanguage, n: number, p: number) =>
      translate(language, 'replaceAppliedToast', {
        occurrences: translatePlural(language, 'replaceOccurrencesCount', n),
        pages: translatePlural(language, 'replacePagesCount', p),
      });
    expect(COMBINATIONS.map(([n, p]) => toast('pl', n, p))).toEqual([
      'Zamieniono 1 wystąpienie na 1 stronie',
      'Zamieniono 2 wystąpienia na 2 stronach',
      'Zamieniono 5 wystąpień na 5 stronach',
      'Zamieniono 22 wystąpienia na 22 stronach',
    ]);
    expect(toast('pl', 4, 2)).toBe('Zamieniono 4 wystąpienia na 2 stronach');
    expect(COMBINATIONS.slice(0, 2).map(([n, p]) => toast('en', n, p))).toEqual([
      'Replaced 1 occurrence across 1 page',
      'Replaced 2 occurrences across 2 pages',
    ]);
    expect(COMBINATIONS.slice(0, 2).map(([n, p]) => toast('de', n, p))).toEqual([
      '1 Treffer auf 1 Seite ersetzt',
      '2 Treffer auf 2 Seiten ersetzt',
    ]);
  });

  it('the search, graph and page-pill lines agree each noun on its own', () => {
    const line = (language: UiLanguage, n: number) =>
      translate(language, 'searchNotesMatchesCount', {
        notes: translatePlural(language, 'countNotes', n),
        matches: translatePlural(language, 'countMatches', n + 2),
      });
    expect([1, 3, 5, 22].map((n) => line('pl', n))).toEqual([
      '1 notatka · 3 dopasowania',
      '3 notatki · 5 dopasowań',
      '5 notatek · 7 dopasowań',
      '22 notatki · 24 dopasowania',
    ]);
    expect(line('en', 1)).toBe('1 note · 3 matches');
    expect(line('de', 1)).toBe('1 Notiz · 3 Treffer');
    const pill = (language: UiLanguage, n: number) =>
      translate(language, 'lifecycleStatsPagePill', {
        words: translatePlural(language, 'countWords', n),
        chars: translatePlural(language, 'countChars', n),
        minutes: 2,
      });
    expect([1, 2, 5, 22].map((n) => pill('pl', n))).toEqual([
      '1 słowo · 1 znak · ~2 min',
      '2 słowa · 2 znaki · ~2 min',
      '5 słów · 5 znaków · ~2 min',
      '22 słowa · 22 znaki · ~2 min',
    ]);
    expect(pill('en', 1)).toBe('1 word · 1 char · ~2 min');
    expect(pill('de', 2)).toBe('2 Wörter · 2 Zeichen · ~2 Min.');
    expect(
      translate('pl', 'graphNodesCount', {
        nodes: translatePlural('pl', 'countNodes', 1),
        edges: translatePlural('pl', 'graphConnections', 22),
      }),
    ).toBe('1 węzeł · 22 połączenia');
  });

  it('the import, FSRS and tag lines use the nominative after a colon and the genitive after "z"', () => {
    expect(
      translate('pl', 'settingsIoImportSummary', {
        pages: translatePlural('pl', 'countPages', 1),
        assets: translatePlural('pl', 'countAssets', 22),
      }),
    ).toBe('Zaimportowano: 1 strona i 22 załączniki');
    expect(
      translate('pl', 'fsrsResultBetter', {
        reviews: translatePlural('pl', 'countReviews', 5),
        cards: translatePlural('pl', 'fsrsResultCards', 1),
        percent: 4,
      }),
    ).toBe('Przeanalizowano: 5 powtórek z 1 karty · przewidywania lepsze o 4%');
    expect(
      translate('en', 'fsrsResultBetter', {
        reviews: translatePlural('en', 'countReviews', 1),
        cards: translatePlural('en', 'fsrsResultCards', 3),
        percent: 4,
      }),
    ).toBe('Analysed 1 review from 3 cards · predictions 4% better');
    expect(
      translate('pl', 'tagsRenameImpact', {
        notes: translatePlural('pl', 'countNotes', 3),
        occurrences: translatePlural('pl', 'tagsRenameOccurrences', 12),
      }),
    ).toBe('Zmieni tag — 3 notatki, 12 wystąpień');
    expect([1, 2, 5, 12, 22, 164].map((n) => translatePlural('pl', 'tagsBlocksShown', n, { shown: Math.min(60, n) }))).toEqual([
      'Pokazano 1 z 1 bloku',
      'Pokazano 2 z 2 bloków',
      'Pokazano 5 z 5 bloków',
      'Pokazano 12 z 12 bloków',
      'Pokazano 22 z 22 bloków',
      'Pokazano 60 z 164 bloków',
    ]);
    expect(translatePlural('en', 'tagsBlocksShown', 1, { shown: 1 })).toBe('Showing 1 of 1 block');
    expect(translatePlural('en', 'tagsBlocksShown', 164, { shown: 60 })).toBe(
      'Showing 60 of 164 blocks',
    );
    expect(translatePlural('de', 'tagsBlocksShown', 1, { shown: 1 })).toBe(
      '1 von 1 Block angezeigt',
    );
    expect(translatePlural('de', 'tagsBlocksShown', 164, { shown: 60 })).toBe(
      '60 von 164 Blöcken angezeigt',
    );
    expect(
      translate('pl', 'statsBreakdownTooltip', {
        prose: translatePlural('pl', 'countWords', 22),
        total: translatePlural('pl', 'countWords', 1),
        noSpaces: translatePlural('pl', 'countChars', 5),
      }),
    ).toBe('Tekst czytelny: 22 słowa · Cały dokument: 1 słowo · Bez spacji: 5 znaków');
    expect(translatePlural('pl', 'offlineArchiveSavedWithImages', 1)).toBe(
      'Zapisano offline (1 obraz).',
    );
    expect(translatePlural('pl', 'offlineArchiveSavedWithImages', 2)).toBe(
      'Zapisano offline (2 obrazy).',
    );
    expect(translatePlural('pl', 'offlineArchiveSavedWithImages', 5)).toBe(
      'Zapisano offline (5 obrazów).',
    );
    expect(translatePlural('pl', 'offlineArchiveSavedWithImages', 12)).toBe(
      'Zapisano offline (12 obrazów).',
    );
    expect(translatePlural('pl', 'offlineArchiveSavedWithImages', 22)).toBe(
      'Zapisano offline (22 obrazy).',
    );
    expect(translatePlural('en', 'offlineArchiveSavedWithImages', 1)).toBe(
      'Saved offline (1 image).',
    );
    expect(translatePlural('en', 'offlineArchiveSavedWithImages', 3)).toBe(
      'Saved offline (3 images).',
    );
    expect(translatePlural('de', 'offlineArchiveSavedWithImages', 1)).toBe(
      'Offline gespeichert (1 Bild).',
    );
    expect(translatePlural('de', 'offlineArchiveSavedWithImages', 3)).toBe(
      'Offline gespeichert (3 Bilder).',
    );
  });
});

describe('translate() has no copy of its own', () => {
  it('only fills the placeholders of the dictionary string, whatever the keys once were', () => {
    // Five keys used to be answered by Polish, German and English nouns written in `translate()`.
    expect(translate('pl', 'searchNotesMatchesCount', { notes: 1, matches: 1 })).toBe('1 · 1');
    expect(translate('pl', 'graphNodesCount', { nodes: 3, edges: 5 })).toBe('3 · 5');
    expect(translate('en', 'lifecycleStatsPagePill', { words: 2, chars: 9, minutes: 1 })).toBe(
      '2 · 9 · ~1 min',
    );
  });
});
