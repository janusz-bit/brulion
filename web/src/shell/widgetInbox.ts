import type { TranslationKey } from '@/i18n';
import {
  ackAndroidWidgetInbox,
  takeAndroidWidgetInbox,
  type BrulionClient,
  type WidgetsApplyInboxResult,
} from '@/rpc';
import type { AndroidInboxSummaryItem } from './AndroidShareSheet';

type Translate = (key: TranslationKey, params?: Record<string, string | number>) => string;

/** The outcome of one pass over the device's widget queue. */
export interface WidgetInboxPass {
  /** What `widgets.applyInbox` did; null when nothing was queued for the notebook. */
  result: WidgetsApplyInboxResult | null;
  /** The entries' texts by id, to name the failed ones. */
  names: ReadonlyMap<string, string>;
}

/**
 * Entries saved to the notebook that the device has not removed from its queue yet. They are
 * never applied again; the next pass removes them.
 */
const settledIds = new Set<string>();

/** The pass in progress: passes run one after another, as each reads what the last one left. */
let lastPass: Promise<unknown> = Promise.resolve();

/**
 * Saves what the Android widgets queued for the open notebook `vault`. An entry leaves the
 * device's queue only after `widgets.applyInbox` settled it: a failed one, or all of them when
 * the call rejects, stay queued for the next pass.
 */
export function applyAndroidWidgetInbox(
  client: BrulionClient,
  vault: string,
): Promise<WidgetInboxPass> {
  const pass = lastPass.then(() => runPass(client, vault));
  lastPass = pass.catch(() => {});
  return pass;
}

async function runPass(client: BrulionClient, vault: string): Promise<WidgetInboxPass> {
  await removeSettled();
  const inbox = await takeAndroidWidgetInbox(vault);
  const queuedActions = JSON.parse(inbox.actionsJson) as Array<{ id: string; text: string }>;
  const actions = queuedActions.filter((a) => !settledIds.has(a.id));
  const doneItems = inbox.doneItems.filter((d) => !settledIds.has(d.id));
  const names = new Map([
    ...actions.map((a) => [a.id, a.text] as const),
    ...doneItems.map((d) => [d.id, d.title || d.path] as const),
  ]);
  if (names.size === 0) return { result: null, names };
  const result = await client.call('widgets.applyInbox', {
    vault,
    actionsJson: JSON.stringify(actions),
    doneItems,
  });
  for (const id of result.appliedIds) settledIds.add(id);
  await removeSettled();
  return { result, names };
}

/** Removes the settled entries from the device's queue; when that fails, the next pass does. */
async function removeSettled(): Promise<void> {
  const ids = [...settledIds];
  if (ids.length === 0) return;
  try {
    await ackAndroidWidgetInbox(ids);
    for (const id of ids) settledIds.delete(id);
  } catch {
    // Still in `settledIds`.
  }
}

/** How many widget inbox entries `widgets.applyInbox` saved (captures plus tasks checked off). */
export function widgetInboxSavedCount(result: WidgetsApplyInboxResult): number {
  return result.applied + result.doneToggled;
}

/**
 * The summary sheet's rows for an applied widget inbox: one row for what was saved and one for
 * what failed. Rust reports failures as a count and the failed entries' ids, shown by their texts
 * in `names`, with the locked page they wait for; when nothing was saved its `message` may say why.
 */
export function widgetInboxSummaryItems(
  result: WidgetsApplyInboxResult,
  t: Translate,
  names?: ReadonlyMap<string, string>,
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
      error:
        result.applied === 0 && result.message
          ? result.message
          : [result.failedIds.map((id) => names?.get(id) || id).join(', '), result.lockedMessage]
              .filter(Boolean)
              .join(' — '),
    });
  }
  return items;
}
