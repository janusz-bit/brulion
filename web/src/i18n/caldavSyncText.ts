import type { CalDavSyncResult } from '@/rpc/nativeBridge';
import type { UiLanguage } from '@/rpc';
import { translate, translatePlural } from './index';

/**
 * The words of a finished CalDAV sync, in the interface language and with the plural forms its
 * counts need. The native side sends the counts (`eventsSynced`, `tasksPulled`, `tasksPushed`,
 * `failedSources`) and an English `message`; the message is shown only where it says what the
 * counts cannot: the error text of a failed connection.
 */
export function caldavSyncResultText(res: CalDavSyncResult, language: UiLanguage): string {
  if (!res.ok) {
    if (res.failedSources > 0) {
      return translatePlural(language, 'caldavSyncFailedSources', res.failedSources);
    }
    return res.message;
  }
  const events = translatePlural(language, 'countEvents', res.eventsSynced);
  if (res.tasksPulled === 0 && res.tasksPushed === 0) {
    return translate(language, 'caldavSyncDoneEvents', { events });
  }
  return translate(language, 'caldavSyncDoneEventsTasks', {
    events,
    pulled: res.tasksPulled,
    pushed: res.tasksPushed,
  });
}
