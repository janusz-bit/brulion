import { useEffect } from 'react';
import { Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InlineConfirm } from '@/views/SettingsM7Primitives';
import { boardNameOf, draftPageTitle, fileNameOf } from './draftNames';
import { unsavedDrafts, type UnsavedDraft } from './sessionDrafts';
import { useNativeFullscreen, useNoNativeFullscreen } from './nativeFullscreen';
import { someSourceIsRefused, useUnsavedSources } from './sourceSaves';

/** Names a draft that is lost: a locked note's not at all, another notebook's with the notebook. */
function UnsavedDraftLine({ draft }: { draft: UnsavedDraft }) {
  const { t } = useI18n();
  const activePage = useAppStore((s) => s.activePage);
  const pagesMeta = useAppStore((s) => s.pagesMeta);
  const tree = useAppStore((s) => s.tree);
  const recentVaults = useAppStore((s) => s.recentVaults);
  const isElsewhere = useAppStore(
    (s) => draft.vaultPath !== '' && (s.notebookIsAway || s.vaultPath !== draft.vaultPath),
  );
  const { file, hidden, kind, name = '', pageId, project, threadId, vaultPath } = draft;
  // (Renamed since it was typed, maybe.)
  const title = useAppStore((s) =>
    isElsewhere ? undefined : s.agentThreads.find((th) => th.id === threadId)?.title,
  );
  // (The lists of the open notebook may have another note at the same path.)
  const page = () => {
    if (pageId === null) return '';
    if (isElsewhere) return fileNameOf(pageId).replace(/\.md$/i, '');
    return draftPageTitle({ activePage, pagesMeta, tree }, pageId);
  };
  const what = () => {
    switch (kind) {
      case 'drawing':
        if (hidden) return t('unsavedDrawingLocked');
        if (file !== null) return t('unsavedDrawing', { name: fileNameOf(file) });
        return pageId === null ? t('unsavedDrawingNew') : t('unsavedDrawingFor', { page: page() });
      case 'sketch':
        return t('unsavedSketch');
      case 'comment':
        return hidden ? t('unsavedCommentLocked') : t('unsavedComment', { page: page() });
      case 'table':
        return hidden ? t('unsavedTableLocked') : t('unsavedTable', { page: page() });
      case 'capture':
        return hidden ? t('unsavedCaptureLocked') : t('unsavedCapture');
      case 'pdfNote':
        return t('unsavedPdfNote', { name: fileNameOf(file ?? '') });
      case 'canvas':
        return t('unsavedCanvas', { name: boardNameOf(file ?? '') });
      case 'prompt':
        return t('unsavedPrompt', { name: title || name });
      case 'newPrompt':
        // (Only another computer's start field belongs to no notebook, and is named by it.)
        if (vaultPath === '') {
          return project
            ? t('unsavedPromptNewInOn', { project, device: name })
            : t('unsavedPromptNewOn', { device: name });
        }
        return project ? t('unsavedPromptNewIn', { project }) : t('unsavedPromptNew');
      case 'terminalCommand':
        return t('unsavedTerminalCommand', { device: name });
      case 'task':
        return t('unsavedNewTask');
      case 'form':
        return name ? t('unsavedFormNamed', { name }) : t('unsavedForm');
    }
  };
  const notebook =
    recentVaults.find(({ path }) => path === vaultPath)?.name || fileNameOf(vaultPath);
  return (
    <p data-testid="unsaved-draft">
      {what()}
      {isElsewhere ? ` ${t('unsavedInNotebook', { name: notebook })}` : null}
    </p>
  );
}

/**
 * Asks before a Source editor goes with a text that cannot be saved (`leaveSources`), and before the
 * window goes with work that is in no file yet (`unsavedDrafts`). A browser's tab closes without
 * asking the page: there the browser puts its own question. Behind the app's lock the lock screen
 * asks, which names no note, and this one waits for the unlock.
 */
export function UnsavedSourceQuestion() {
  const { t } = useI18n();
  const asked = useUnsavedSources((s) => s.asked);
  const askedDrafts = useUnsavedSources((s) => s.askedDrafts);
  const answer = useUnsavedSources((s) => s.answer);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  useEffect(() => {
    if (isTauriRuntime()) return;
    const onBeforeUnload = (event: Event) => {
      if (someSourceIsRefused() || unsavedDrafts().length > 0) event.preventDefault();
    };
    window.addEventListener('beforeunload', onBeforeUnload);
    return () => window.removeEventListener('beforeunload', onBeforeUnload);
  }, []);
  useNoNativeFullscreen(asked !== null);
  const isFullscreen = useNativeFullscreen();
  if (!asked || isLocked) return null;

  return (
    // (A dialog of its own once the full screen is left: in it, none could take the keyboard.)
    <Modal
      key={isFullscreen ? 'behind the full screen' : 'in the window'}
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
        {askedDrafts.map((draft) => (
          <UnsavedDraftLine key={draft.key} draft={draft} />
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
