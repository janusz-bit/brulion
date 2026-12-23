import { GitMerge, Scissors, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Button, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { useDialogText } from './dialogText';

export interface NoteComposerModalProps {
  open: boolean;
  onClose: () => void;
  sourcePageId: string;
  initialSelection?: string;
}

export function NoteComposerModal({
  open,
  onClose,
  sourcePageId,
  initialSelection = '',
}: NoteComposerModalProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);

  const [mode, setMode] = useState<'merge' | 'extract'>(initialSelection ? 'extract' : 'merge');
  const [targetPageId, setTargetPageId] = useState('');
  const [deleteSource, setDeleteSource] = useState(true);
  const [extractTitle, setExtractTitle] = useState('');
  const [extractText, setExtractText] = useState(initialSelection);
  const [embedLink, setEmbedLink] = useState(false);
  const [busy, setBusy] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setMode(initialSelection ? 'extract' : 'merge');
    setTargetPageId('');
    setDeleteSource(true);
    setExtractTitle('');
    setExtractText(initialSelection);
    setEmbedLink(false);
    setStatusMsg(null);
  }, [open, sourcePageId, initialSelection]);

  const isPutAside = useDialogText(() =>
    open ? [extractTitle, extractText === initialSelection ? '' : extractText] : [],
  );

  const otherPages = useMemo(() => {
    const out: Array<{ id: string; title: string }> = [];
    for (const folder of tree?.folders ?? []) {
      for (const p of folder.pages) {
        if (p.id !== sourcePageId) out.push({ id: p.id, title: p.title });
      }
    }
    return out;
  }, [tree, sourcePageId]);

  const handleMerge = async () => {
    if (!client || !targetPageId || targetPageId === sourcePageId) return;
    setBusy(true);
    setStatusMsg(null);
    try {
      const res = await client.call('page.merge', {
        sourcePageId,
        targetPageId,
        deleteSource,
      });
      await refreshCoreData();
      await openPage(res.targetPage.id);
      onClose();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  const handleExtract = async () => {
    if (!client || !extractTitle.trim() || !extractText.trim()) return;
    setBusy(true);
    setStatusMsg(null);
    try {
      const res = await client.call('page.extract', {
        sourcePageId,
        title: extractTitle.trim(),
        selection: extractText,
        embed: embedLink,
      });
      await refreshCoreData();
      await openPage(res.createdPage.id);
      onClose();
    } catch (err) {
      setStatusMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal open={open && !isPutAside} onClose={onClose} ariaLabel={t('composerBtn')}>
      <div className="applock-modal obsidian-modal-stack" data-testid="note-composer-modal">
        <div className="applock-modal__header">
          <div className="applock-modal__heading">
            <GitMerge size={18} aria-hidden="true" />
            <h2 className="applock-modal__title">{t('composerBtn')}</h2>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            disabled={busy}
            onClick={onClose}
          />
        </div>

        <SegmentedControl<'merge' | 'extract'>
          ariaLabel={t('composerBtn')}
          value={mode}
          onChange={setMode}
          options={[
            { value: 'merge', label: t('composerMergeTitle'), icon: <GitMerge size={13} /> },
            { value: 'extract', label: t('composerExtractTitle'), icon: <Scissors size={13} /> },
          ]}
        />

        {mode === 'merge' ? (
          <>
            <select
              className="bases-select"
              value={targetPageId}
              onChange={(e) => setTargetPageId(e.target.value)}
            >
              <option value="">{t('composerMergeTitle')}</option>
              {otherPages.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.title}
                </option>
              ))}
            </select>
            <label className="obsidian-checkbox-label">
              <input
                type="checkbox"
                checked={deleteSource}
                onChange={(e) => setDeleteSource(e.target.checked)}
              />
              <span>{t('delete')} ({sourcePageId})</span>
            </label>
            <Button
              variant="primary"
              size="sm"
              loading={busy}
              disabled={!targetPageId || targetPageId === sourcePageId}
              onClick={() => void handleMerge()}
            >
              {t('composerMergeTitle')}
            </Button>
          </>
        ) : (
          <>
            <input
              type="text"
              className="bases-input"
              placeholder={t('newPage')}
              value={extractTitle}
              onChange={(e) => setExtractTitle(e.target.value)}
            />
            <textarea
              className="bases-yaml-editor"
              rows={5}
              value={extractText}
              onChange={(e) => setExtractText(e.target.value)}
            />
            <label className="obsidian-checkbox-label">
              <input
                type="checkbox"
                checked={embedLink}
                onChange={(e) => setEmbedLink(e.target.checked)}
              />
              <span>![[{extractTitle || t('noteComposerEmbedFallback')}]]</span>
            </label>
            <Button
              variant="primary"
              size="sm"
              loading={busy}
              disabled={!extractTitle.trim() || !extractText.trim()}
              onClick={() => void handleExtract()}
            >
              {t('composerExtractTitle')}
            </Button>
          </>
        )}

        {statusMsg ? <div className="base-card__problems">{statusMsg}</div> : null}
      </div>
    </Modal>
  );
}
