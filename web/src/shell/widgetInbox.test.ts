import { describe, expect, it } from 'vitest';
import { translate, type TranslationKey } from '@/i18n';
import type { WidgetsApplyInboxResult } from '@/rpc/protocol';
import { widgetInboxSavedCount, widgetInboxSummaryItems } from './widgetInbox';

const t = (key: TranslationKey, params?: Record<string, string | number>) =>
  translate('en', key, params);

// The JSON Rust's `widgets.applyInbox` writes (`WidgetsApplyInboxResult`): the frontend used to
// read `added` and `errors`, which Rust never sends — the count came out NaN and a failed entry
// threw (`errors.map` of undefined).
const result = (over: Partial<WidgetsApplyInboxResult>): WidgetsApplyInboxResult => ({
  applied: 0,
  failed: 0,
  doneToggled: 0,
  message: '',
  modifiedPaths: [],
  appliedIds: [],
  failedIds: [],
  ...over,
});

describe('widget inbox summary', () => {
  it('counts saved captures and tasks checked off', () => {
    expect(widgetInboxSavedCount(result({ applied: 2, doneToggled: 1 }))).toBe(3);
    expect(widgetInboxSavedCount(result({}))).toBe(0);
  });

  it('lists what was saved and what failed', () => {
    const items = widgetInboxSummaryItems(
      result({ applied: 2, failed: 1, failedIds: ['w-3'], message: 'Added 2 items.' }),
      t,
    );
    expect(items).toEqual([
      { id: 'ok-summary', kind: 'task', text: 'Saved from outside the app: 2', ok: true },
      {
        id: 'failed-summary',
        kind: 'automation',
        text: 'Not saved: 1',
        ok: false,
        error: 'w-3',
      },
    ]);
  });

  it('names the failed entries by their text', () => {
    const items = widgetInboxSummaryItems(
      result({ doneToggled: 1, failed: 2, failedIds: ['w-1', 'w-2'] }),
      t,
      new Map([['w-1', 'Kupić żółty ser ąę']]),
    );
    expect(items[1]).toMatchObject({ ok: false, error: 'Kupić żółty ser ąę, w-2' });
  });

  it('says which locked page a failed entry waits for, also when others were saved', () => {
    const lockedMessage = 'Strona „2026-12-24” jest zaszyfrowana i zablokowana.';
    const items = widgetInboxSummaryItems(
      result({ applied: 1, failed: 1, failedIds: ['w-1'], message: 'Added 1 item.', lockedMessage }),
      t,
      new Map([['w-1', 'Prezent dla Łucji']]),
    );
    expect(items[1]).toMatchObject({ ok: false, error: `Prezent dla Łucji — ${lockedMessage}` });
  });

  it("names the failed entry with Rust's message when nothing was saved", () => {
    const items = widgetInboxSummaryItems(
      result({ failed: 1, failedIds: ['w-1'], message: 'Nie zapisano: „Zadzwonić do Łucji”' }),
      t,
    );
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({ ok: false, error: 'Nie zapisano: „Zadzwonić do Łucji”' });
  });
});
