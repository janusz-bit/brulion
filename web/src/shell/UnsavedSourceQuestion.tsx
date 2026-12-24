import { useEffect } from 'react';
import { Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InlineConfirm } from '@/views/SettingsM7Primitives';
import { someSourceIsRefused, useUnsavedSources } from './sourceSaves';

/**
 * Asks before a Source editor goes with a text that cannot be saved (`leaveSources`). A browser's
 * tab closes without asking the page: there the browser puts its own question. Behind the app's
 * lock the lock screen asks, which names no note, and this one waits for the unlock.
 */
export function UnsavedSourceQuestion() {
  const { t } = useI18n();
  const asked = useUnsavedSources((s) => s.asked);
  const answer = useUnsavedSources((s) => s.answer);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  useEffect(() => {
    if (isTauriRuntime()) return;
    const onBeforeUnload = (event: Event) => {
      if (someSourceIsRefused()) event.preventDefault();
    };
    window.addEventListener('beforeunload', onBeforeUnload);
    return () => window.removeEventListener('beforeunload', onBeforeUnload);
  }, []);
  if (!asked || isLocked) return null;

  return (
    <Modal
      open
      role="alertdialog"
      onClose={() => answer(false)}
      ariaLabel={t('canvasUnsaved')}
      className="m9b-question"
    >
      <div className="b-modal-header">
        <h2 className="b-modal-title">{t('canvasUnsaved')}</h2>
      </div>
      <div className="m9b-dialog-body">
        {asked.map(({ id, title, refusal }) => (
          <p key={id}>
            {t('sourceTextNotSaved', {
              page: title,
              error: refusal.code === 'other_vault' ? t('notebookNotOpen') : refusal.message,
            })}
          </p>
        ))}
      </div>
      <div className="m9b-modal-foot">
        <InlineConfirm
          prompt={t('commonDiscardPrompt')}
          confirmLabel={t('commonDiscard')}
          cancelLabel={t('commonKeepEditing')}
          testId="unsaved-source"
          confirmTestId="unsaved-source-discard"
          cancelTestId="unsaved-source-keep"
          onConfirm={() => answer(true)}
          onCancel={() => answer(false)}
        />
      </div>
    </Modal>
  );
}
