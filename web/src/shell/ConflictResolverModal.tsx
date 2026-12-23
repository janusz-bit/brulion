import { CheckCircle2, FileWarning, GitCompare, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Badge, Button, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ConflictResolutionChoice } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  assembleMergedContent,
  BMergeView,
  type HunkSelections,
} from './BMergeView';

type ConflictViewMode = 'side' | 'merge';

const MODE_STORAGE_KEY = 'brulion.conflictResolverMode';

function loadStoredMode(): ConflictViewMode {
  try {
    const val = window.localStorage.getItem(MODE_STORAGE_KEY);
    if (val === 'merge' || val === 'side') return val;
  } catch {
    // Ignore storage errors in restricted environments
  }
  return 'side';
}

export function ConflictResolverModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.conflictModalOpen);
  const setOpen = useAppStore((s) => s.setConflictModalOpen);
  const conflicts = useAppStore((s) => s.conflicts);
  const loadConflicts = useAppStore((s) => s.loadConflicts);
  const resolveConflict = useAppStore((s) => s.resolveConflict);
  const pushToast = useAppStore((s) => s.pushToast);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [resolving, setResolving] = useState(false);
  const [mode, setMode] = useState<ConflictViewMode>(loadStoredMode);
  const [selections, setSelections] = useState<HunkSelections>({});
  const [focusConflictIdx, setFocusConflictIdx] = useState<number | null>(null);
  const [pendingAction, setPendingAction] = useState<(() => void) | null>(null);

  useEffect(() => {
    if (open) {
      void loadConflicts().catch((err) => {
        pushToast({
          id: `conflict-load-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      });
    } else {
      setSelectedId(null);
      setSelections({});
      setPendingAction(null);
      setFocusConflictIdx(null);
    }
  }, [open, loadConflicts, pushToast]);

  const activeConflict = useMemo(() => {
    if (conflicts.length === 0) return null;
    return conflicts.find((c) => c.id === selectedId) ?? conflicts[0] ?? null;
  }, [conflicts, selectedId]);

  // The list is read again while the window is open (a sync writes another copy): the conflict
  // looked at stays the one the buttons decide on, wherever the new one is sorted.
  const activeId = activeConflict?.id ?? null;
  useEffect(() => {
    if (open && activeId !== null && selectedId !== activeId) setSelectedId(activeId);
  }, [open, activeId, selectedId]);

  // Choices are made per numbered part of these two texts: with other texts they are void.
  const versionsKey = activeConflict
    ? JSON.stringify([activeConflict.id, activeConflict.localContent, activeConflict.remoteContent])
    : '';
  const [choicesKey, setChoicesKey] = useState(versionsKey);
  if (choicesKey !== versionsKey) {
    setChoicesKey(versionsKey);
    setSelections({});
    setFocusConflictIdx(null);
  }

  const activeHunks = useMemo(() => activeConflict?.hunks ?? [], [activeConflict]);
  const conflictHunkCount = useMemo(
    () => activeHunks.filter((h) => h.kind === 'conflict').length,
    [activeHunks],
  );
  const mergeAvailable = activeHunks.length > 0 && conflictHunkCount > 0;
  const effectiveMode: ConflictViewMode = mode === 'merge' && mergeAvailable ? 'merge' : 'side';

  const hasUnsavedChoices = effectiveMode === 'merge' && Object.keys(selections).length > 0;
  const remainingHunks = useMemo(() => {
    let resolved = 0;
    for (let idx = 0; idx < conflictHunkCount; idx += 1) {
      if (selections[idx]) resolved += 1;
    }
    return Math.max(0, conflictHunkCount - resolved);
  }, [conflictHunkCount, selections]);

  const diffLines = useMemo(() => {
    if (!activeConflict) return { local: [], remote: [] };
    const localRaw = activeConflict.localPreview.split('\n');
    const remoteRaw = activeConflict.remotePreview.split('\n');
    const remoteSet = new Set(remoteRaw);
    const localSet = new Set(localRaw);
    return {
      local: localRaw.map((text, idx) => ({
        key: `l-${idx}`,
        text,
        changed: !remoteSet.has(text),
      })),
      remote: remoteRaw.map((text, idx) => ({
        key: `r-${idx}`,
        text,
        changed: !localSet.has(text),
      })),
    };
  }, [activeConflict]);

  const guardUnsaved = useCallback(
    (action: () => void) => {
      if (hasUnsavedChoices) {
        setPendingAction(() => action);
        return;
      }
      action();
    },
    [hasUnsavedChoices],
  );

  const handleClose = useCallback(() => {
    guardUnsaved(() => {
      setSelections({});
      setPendingAction(null);
      setOpen(false);
    });
  }, [guardUnsaved, setOpen]);

  const handleModeChange = (nextMode: ConflictViewMode) => {
    if (nextMode === effectiveMode) return;
    if (nextMode === 'merge' && !mergeAvailable) return;
    guardUnsaved(() => {
      setMode(nextMode);
      setSelections({});
      setPendingAction(null);
      try {
        window.localStorage.setItem(MODE_STORAGE_KEY, nextMode);
      } catch {
        // Ignore storage errors
      }
    });
  };

  const handleSelectConflict = (id: string) => {
    if (id === activeConflict?.id) return;
    guardUnsaved(() => {
      setSelectedId(id);
      setSelections({});
      setPendingAction(null);
      setFocusConflictIdx(null);
    });
  };

  const handleResolve = async (choice: ConflictResolutionChoice, mergedContent?: string) => {
    if (!activeConflict || resolving) return;
    setResolving(true);
    try {
      const resolvedPath = activeConflict.path;
      await resolveConflict(activeConflict.id, choice, mergedContent);
      setSelectedId(null);
      setSelections({});
      setPendingAction(null);
      setFocusConflictIdx(null);
      if (choice === 'merged') {
        pushToast({
          id: `conflict-merged-${Date.now()}`,
          message: t('conflictsMergeSavedToast', { path: resolvedPath }),
          tone: 'success',
        });
      }
    } catch (err) {
      pushToast({
        id: `conflict-resolve-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setResolving(false);
    }
  };

  const handleSaveMerged = useCallback(() => {
    if (!activeConflict || resolving) return;
    if (remainingHunks > 0) {
      for (let i = 0; i < conflictHunkCount; i += 1) {
        if (!selections[i]) {
          setFocusConflictIdx(i);
          break;
        }
      }
      return;
    }
    const merged = assembleMergedContent(activeHunks, selections);
    if (merged === null) return;
    void handleResolve('merged', merged);
  }, [activeConflict, resolving, remainingHunks, conflictHunkCount, selections, activeHunks]);

  return (
    <Modal
      open={open}
      onClose={handleClose}
      onEscape={() => {
        if (hasUnsavedChoices) {
          setPendingAction(() => () => {
            setSelections({});
            setPendingAction(null);
            setOpen(false);
          });
          return true;
        }
        return false;
      }}
      ariaLabel={t('conflictsTitle')}
      className="b-modal--wide"
    >
      <div className="conflict-modal" data-testid="conflict-resolver-modal">
        <header className="modal-header">
          <div className="modal-header__title-group">
            <GitCompare size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('conflictsTitle')}</h2>
            <Badge kind={conflicts.length > 0 ? 'info' : 'success'}>
              {t('conflictsRemaining', { count: conflicts.length })}
            </Badge>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={handleClose}
          />
        </header>

        {!activeConflict ? (
          <div className="conflict-empty" data-testid="conflicts-empty">
            <CheckCircle2 size={28} className="conflict-empty__icon" aria-hidden="true" />
            <p className="conflict-empty__text">{t('conflictsEmpty')}</p>
            <Button variant="secondary" size="sm" onClick={() => setOpen(false)}>
              {t('close')}
            </Button>
          </div>
        ) : (
          <>
            {conflicts.length > 1 ? (
              <div className="conflict-tabs" role="tablist" aria-label={t('conflictsTitle')}>
                {conflicts.map((entry) => {
                  const active = entry.id === activeConflict.id;
                  return (
                    <button
                      key={entry.id}
                      type="button"
                      role="tab"
                      aria-selected={active}
                      className={`conflict-tab ${active ? 'conflict-tab--active' : ''}`.trim()}
                      onClick={() => handleSelectConflict(entry.id)}
                    >
                      <FileWarning size={13} aria-hidden="true" />
                      <span className="voice-meta">{entry.path}</span>
                    </button>
                  );
                })}
              </div>
            ) : null}

            <div className="conflict-body">
              {pendingAction ? (
                <div
                  className="b-merge__discard"
                  role="alert"
                  data-testid="conflict-merge-discard-row"
                >
                  <span>{t('conflictsMergeDiscardText')}</span>
                  <div className="sync-guard__confirm-actions">
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => setPendingAction(null)}
                    >
                      {t('conflictsMergeDiscardStay')}
                    </Button>
                    <Button
                      variant="danger"
                      size="sm"
                      onClick={() => {
                        const fn = pendingAction;
                        setPendingAction(null);
                        setSelections({});
                        fn();
                      }}
                    >
                      {t('conflictsMergeDiscardConfirm')}
                    </Button>
                  </div>
                </div>
              ) : null}

              <div className="conflict-path-bar">
                <FileWarning size={15} className="conflict-path-bar__icon" aria-hidden="true" />
                <span
                  className="voice-meta conflict-path-bar__path"
                  data-testid="conflict-active-path"
                >
                  {activeConflict.path}
                </span>
                <div className="conflict-path-bar__mode">
                  <SegmentedControl<ConflictViewMode>
                    data-testid="conflict-mode-toggle"
                    testIdPrefix="conflict-mode"
                    ariaLabel={t('conflictsModeLabel')}
                    value={effectiveMode}
                    onChange={handleModeChange}
                    options={[
                      { value: 'side', label: t('conflictsModeSide') },
                      {
                        value: 'merge',
                        label: t('conflictsModeMerge'),
                        disabled: !mergeAvailable,
                        title: !mergeAvailable ? t('conflictsMergeUnavailable') : undefined,
                      },
                    ]}
                  />
                </div>
              </div>

              {effectiveMode === 'merge' ? (
                <div
                  className="conflict-diff conflict-diff--merge"
                  data-testid="conflict-diff-view"
                  data-mode="merge"
                >
                  <BMergeView
                    hunks={activeHunks}
                    localUpdatedAt={activeConflict.localUpdatedAt}
                    remoteUpdatedAt={activeConflict.remoteUpdatedAt}
                    selections={selections}
                    onChangeSelections={setSelections}
                    focusConflictIndex={focusConflictIdx}
                    onSaveShortcut={handleSaveMerged}
                  />
                </div>
              ) : (
                <>
                  <div
                    className="conflict-diff"
                    data-testid="conflict-diff-view"
                    data-mode="side"
                  >
                    <section className="conflict-pane" aria-label={t('conflictsLocalVersion')}>
                      <div className="conflict-pane__head">
                        <span className="conflict-pane__title">{t('conflictsLocalVersion')}</span>
                        <span className="voice-meta conflict-pane__time">
                          {activeConflict.localUpdatedAt}
                        </span>
                      </div>
                      <div className="conflict-pane__code">
                        {diffLines.local.map((line) => (
                          <div
                            key={line.key}
                            className={`conflict-line ${line.changed ? 'conflict-line--local' : ''}`.trim()}
                          >
                            <span className="conflict-line__marker voice-meta" aria-hidden="true">
                              {line.changed ? '+' : ' '}
                            </span>
                            <span className="conflict-line__text">{line.text}</span>
                          </div>
                        ))}
                      </div>
                    </section>

                    <section className="conflict-pane" aria-label={t('conflictsRemoteVersion')}>
                      <div className="conflict-pane__head">
                        <span className="conflict-pane__title">{t('conflictsRemoteVersion')}</span>
                        <span className="voice-meta conflict-pane__time">
                          {activeConflict.remoteUpdatedAt}
                        </span>
                      </div>
                      <div className="conflict-pane__code">
                        {diffLines.remote.map((line) => (
                          <div
                            key={line.key}
                            className={`conflict-line ${line.changed ? 'conflict-line--remote' : ''}`.trim()}
                          >
                            <span className="conflict-line__marker voice-meta" aria-hidden="true">
                              {line.changed ? '~' : ' '}
                            </span>
                            <span className="conflict-line__text">{line.text}</span>
                          </div>
                        ))}
                      </div>
                    </section>
                  </div>

                  {activeConflict.basePreview ? (
                    <details className="conflict-base">
                      <summary className="conflict-base__summary">
                        {t('conflictsBaseVersion')}
                      </summary>
                      <pre className="conflict-base__pre voice-meta">
                        {activeConflict.basePreview}
                      </pre>
                    </details>
                  ) : null}
                </>
              )}
            </div>

            <footer className="conflict-footer">
              <div className="conflict-footer__whole">
                {effectiveMode === 'merge' ? (
                  <span className="conflict-footer__whole-label">
                    {t('conflictsWholeFileLabel')}
                  </span>
                ) : null}
                <Button
                  variant={effectiveMode === 'merge' ? 'secondary' : 'primary'}
                  disabled={resolving}
                  data-testid="conflict-keep-local-btn"
                  onClick={() => void handleResolve('local')}
                >
                  {t('conflictsKeepLocal')}
                </Button>
                <Button
                  variant="secondary"
                  disabled={resolving}
                  data-testid="conflict-keep-remote-btn"
                  onClick={() => void handleResolve('remote')}
                >
                  {t('conflictsKeepRemote')}
                </Button>
                <Button
                  variant="secondary"
                  disabled={resolving}
                  data-testid="conflict-keep-both-btn"
                  onClick={() => void handleResolve('both')}
                >
                  {t('conflictsKeepBoth')}
                </Button>
              </div>

              {effectiveMode === 'merge' ? (
                <>
                  <span className="conflict-footer__spacer" aria-hidden="true" />
                  <div className="conflict-footer__save-group">
                    {remainingHunks > 0 ? (
                      <span
                        id="conflict-merge-remaining-id"
                        className="voice-meta"
                        data-testid="conflict-merge-remaining"
                      >
                        {t('conflictsMergeRemaining', { count: remainingHunks })}
                      </span>
                    ) : null}
                    <Button
                      variant="primary"
                      disabled={resolving}
                      aria-disabled={remainingHunks > 0 ? 'true' : undefined}
                      aria-describedby={
                        remainingHunks > 0 ? 'conflict-merge-remaining-id' : undefined
                      }
                      title={remainingHunks > 0 ? t('conflictsMergeSaveBlocked') : undefined}
                      data-testid="conflict-save-merged-btn"
                      onClick={handleSaveMerged}
                    >
                      {t('conflictsMergeSave')}
                    </Button>
                  </div>
                </>
              ) : null}
            </footer>
          </>
        )}
      </div>
    </Modal>
  );
}
