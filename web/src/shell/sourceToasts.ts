import { translate } from '@/i18n';
import { useAppStore } from '@/store/appStore';
import type { SourceDraftMerge } from '@/views/PageView';
import type { Refusal, SourceEditor } from './sourceSaves';

/** An outside change was merged into `before`, the text typed: neither was put over the other. */
export function tellSourceMerged(before: string, merged: SourceDraftMerge): void {
  const { language, pushToast } = useAppStore.getState();
  if (merged.keptBoth) {
    pushToast({
      id: 'source-draft-kept-beside',
      message: translate(language, 'sourceDraftKeptBesideToast'),
      tone: 'warning',
      durationMs: 0,
    });
  } else if (merged.text !== before) {
    // (The draft already holding all of the outside change is nothing to tell.)
    pushToast({
      id: 'source-draft-merged',
      message: translate(language, 'sourceDraftMergedToast'),
    });
  }
}

let told = 0;

/**
 * `SourceEditor.tell` of one editor: a message that stays until the text is saved, with "Try again".
 * It names the note, never its text (which may be that of an encrypted note).
 */
export function tellSourceNotSaved(editor: Pick<SourceEditor, 'note' | 'save'>) {
  told += 1;
  const id = `source-not-saved-${told}`;
  return (refusal: Refusal | null) => {
    const { language, pushToast, dismissToast, notebookIsAway } = useAppStore.getState();
    // (A note's window whose notebook is not open says it for all that is typed there.)
    if (!refusal || (refusal.code === 'other_vault' && notebookIsAway)) {
      dismissToast(id);
      return;
    }
    const { title: page } = editor.note();
    if (refusal.code === 'note_locked') {
      pushToast({
        id,
        message: translate(language, 'sourceNotSavedLockedToast', { page }),
        tone: 'danger',
        durationMs: 0,
      });
      return;
    }
    pushToast({
      id,
      message:
        refusal.code === 'other_vault'
          ? translate(language, 'sourceNotSavedOtherVaultToast', { page })
          : translate(language, 'sourceNotSavedToast', { page, error: refusal.message }),
      tone: 'danger',
      durationMs: 0,
      actionLabel: translate(language, 'commonRetry'),
      onAction: () => void editor.save(),
    });
  };
}
