import type { CalDavSyncResult } from '@/rpc/nativeBridge';
import type { UiLanguage } from '@/rpc';
import { translate, translatePlural } from './index';

/**
 * The words of a finished CalDAV sync, in the interface language and with the plural forms its
 * counts need. The native side sends the counts (`eventsSynced`, `tasksPulled`, `tasksPushed`,
 * `tasksSynced`, `failedSources`) and an English `message`; the message is shown only where it says
 * what the counts cannot: the error text of a failed connection. A failure that says nothing is
 * worded as "Sync failed" — never an empty text.
 */
export function caldavSyncResultText(res: CalDavSyncResult, language: UiLanguage): string {
  if (!res.ok) {
    if (res.failedSources > 0) {
      return translatePlural(language, 'caldavSyncFailedSources', res.failedSources);
    }
    return res.message.trim() ? res.message : translate(language, 'calendarSyncFailed');
  }
  const events = translatePlural(language, 'countEvents', res.eventsSynced);
  if (!res.tasksSynced) {
    return translate(language, 'caldavSyncDoneEvents', { events });
  }
  return translate(language, 'caldavSyncDoneEventsTasks', {
    events,
    pulled: res.tasksPulled,
    pushed: res.tasksPushed,
  });
}
