import { describe, expect, it } from 'vitest';
import type { CalDavSyncResult } from '@/rpc/nativeBridge';
import type { UiLanguage } from '@/rpc';
import { caldavSyncResultText } from './caldavSyncText';
import { de } from './de';
import { en } from './en';
import { registerDictionary } from './index';
import { pl } from './pl';

registerDictionary('pl', pl);
registerDictionary('en', en);
registerDictionary('de', de);

const COUNTS = [0, 1, 2, 5, 12, 22] as const;

function result(patch: Partial<CalDavSyncResult>): CalDavSyncResult {
  return {
    ok: true,
    eventsSynced: 0,
    tasksPulled: 0,
    tasksPushed: 0,
    tasksSynced: false,
    failedSources: 0,
    message: 'Synced 0 calendar event(s)',
    ...patch,
  };
}

/** The event noun per count: Polish one / few / many, English and German one / other. */
const EVENTS: Record<UiLanguage, string[]> = {
  en: ['0 events', '1 event', '2 events', '5 events', '12 events', '22 events'],
  pl: ['0 wydarzeń', '1 wydarzenie', '2 wydarzenia', '5 wydarzeń', '12 wydarzeń', '22 wydarzenia'],
  de: ['0 Termine', '1 Termin', '2 Termine', '5 Termine', '12 Termine', '22 Termine'],
};
const SYNCED: Record<UiLanguage, string> = {
  en: 'Synced',
  pl: 'Zsynchronizowano:',
  de: 'Synchronisiert:',
};
const TASKS: Record<UiLanguage, string> = { en: 'tasks', pl: 'zadania', de: 'Aufgaben' };
const FAILED: Record<UiLanguage, string[]> = {
  en: [
    'CalDAV sync finished with 0 failed sources',
    'CalDAV sync finished with 1 failed source',
    'CalDAV sync finished with 2 failed sources',
    'CalDAV sync finished with 5 failed sources',
    'CalDAV sync finished with 12 failed sources',
    'CalDAV sync finished with 22 failed sources',
  ],
  pl: [
    'Synchronizacja CalDAV zakończona z błędami w 0 źródłach',
    'Synchronizacja CalDAV zakończona z błędem w 1 źródle',
    'Synchronizacja CalDAV zakończona z błędami w 2 źródłach',
    'Synchronizacja CalDAV zakończona z błędami w 5 źródłach',
    'Synchronizacja CalDAV zakończona z błędami w 12 źródłach',
    'Synchronizacja CalDAV zakończona z błędami w 22 źródłach',
  ],
  de: [
    'CalDAV-Synchronisierung beendet: 0 Quellen fehlgeschlagen',
    'CalDAV-Synchronisierung beendet: 1 Quelle fehlgeschlagen',
    'CalDAV-Synchronisierung beendet: 2 Quellen fehlgeschlagen',
    'CalDAV-Synchronisierung beendet: 5 Quellen fehlgeschlagen',
    'CalDAV-Synchronisierung beendet: 12 Quellen fehlgeschlagen',
    'CalDAV-Synchronisierung beendet: 22 Quellen fehlgeschlagen',
  ],
};

describe.each(['en', 'pl', 'de'] as UiLanguage[])('CalDAV sync result text in %s', (language) => {
  it.each(COUNTS.map((n, i) => [n, i] as const))(
    'says %i synced events with the right plural form',
    (n, i) => {
      expect(caldavSyncResultText(result({ eventsSynced: n }), language)).toBe(
        `${SYNCED[language]} ${EVENTS[language][i]}`,
      );
    },
  );

  it.each(COUNTS.map((n, i) => [n, i] as const))(
    'says %i synced events together with the task counts',
    (n, i) => {
      expect(
        caldavSyncResultText(
          result({ eventsSynced: n, tasksSynced: true, tasksPulled: 3, tasksPushed: 1 }),
          language,
        ),
      ).toBe(`${SYNCED[language]} ${EVENTS[language][i]}, ${TASKS[language]} ↓3 ↑1`);
    },
  );

  it.each(COUNTS.map((n, i) => [n, i] as const).filter(([n]) => n > 0))(
    'says %i failed sources with the right plural form',
    (n) => {
      const i = COUNTS.indexOf(n);
      expect(
        caldavSyncResultText(
          result({ ok: false, failedSources: n, message: 'CalDAV sync finished with …' }),
          language,
        ),
      ).toBe(FAILED[language][i]);
    },
  );

  it('says that tasks were synced when there was nothing to move', () => {
    expect(
      caldavSyncResultText(result({ eventsSynced: 0, tasksSynced: true }), language),
    ).toBe(`${SYNCED[language]} ${EVENTS[language][0]}, ${TASKS[language]} ↓0 ↑0`);
  });

  it('words a failure that says nothing, never an empty text', () => {
    const failed: Record<UiLanguage, string> = {
      en: 'Sync failed',
      pl: 'Błąd synchronizacji',
      de: 'Synchronisierung fehlgeschlagen',
    };
    for (const message of ['', '  ']) {
      expect(caldavSyncResultText(result({ ok: false, message }), language)).toBe(failed[language]);
    }
  });

  it('keeps the error text of a failed connection, which only the server can say', () => {
    const message = 'CalDAV authentication failed (401): check username and app password';
    expect(caldavSyncResultText(result({ ok: false, message }), language)).toBe(message);
  });

  it('never leaves a (s) in the interface language', () => {
    for (const n of COUNTS) {
      expect(caldavSyncResultText(result({ eventsSynced: n, tasksSynced: true, tasksPulled: 1 }), language)).not.toMatch(
        /\(s\)/,
      );
    }
  });
});
