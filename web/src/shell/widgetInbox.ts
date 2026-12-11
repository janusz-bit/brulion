import type { TranslationKey } from '@/i18n';
import type { WidgetsApplyInboxResult } from '@/rpc/protocol';
import type { AndroidInboxSummaryItem } from './AndroidShareSheet';

type Translate = (key: TranslationKey, params?: Record<string, string | number>) => string;

/** How many widget inbox entries `widgets.applyInbox` saved (captures plus tasks checked off). */
export function widgetInboxSavedCount(result: WidgetsApplyInboxResult): number {
  return result.applied + result.doneToggled;
}

/**
 * The summary sheet's rows for an applied widget inbox: one row for what was saved and one for
 * what failed. Rust reports failures as a count and the failed entries' ids; when nothing was
 * saved its `message` names the first failed entry.
 */
export function widgetInboxSummaryItems(
  result: WidgetsApplyInboxResult,
  t: Translate,
): AndroidInboxSummaryItem[] {
  const saved = widgetInboxSavedCount(result);
  const items: AndroidInboxSummaryItem[] = [];
  if (saved > 0) {
    items.push({
      id: 'ok-summary',
      kind: 'task',
      text: t('androidShareInboxDone', { count: saved }),
      ok: true,
    });
  }
  if (result.failed > 0) {
    items.push({
      id: 'failed-summary',
      kind: 'automation',
      text: t('androidShareInboxFailed', { count: result.failed }),
      ok: false,
      error: result.applied === 0 && result.message ? result.message : result.failedIds.join(', '),
    });
  }
  return items;
}
