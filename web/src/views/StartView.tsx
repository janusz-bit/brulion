import {
  AlertCircle,
  Bell,
  BookOpen,
  ChevronDown,
  ChevronRight,
  Cloud,
  Download,
  FileText,
  Folder,
  FolderOpen,
  FolderSync,
  FolderX,
  GitBranch,
  NotebookPen,
  Sparkles,
  X,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { Badge, Button, Spinner } from '@/components';
import { useFocusReturn } from '@/components/overlay/useFocusReturn';
import { useI18n } from '@/i18n/useI18n';
import {
  isAndroidTauri,
  isDesktopTauri,
  pickVaultDirectory,
  type RecentVault,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useOverlay } from '@/shell/overlayStack';
import { moveCaptureDrafts } from '@/shell/captureDraft';
import { useAppStore } from '@/store/appStore';
import { GitHubOpenDialog } from './GitHubOpenDialog';

const COMPACT_RECENT_LIMIT = 5;

function shortenHomePath(path: string): string {
  const trimmed = path.trim();
  if (!trimmed) return '';
  const homeMatch = /^(?:\/home\/[^/]+|\/Users\/[^/]+|[A-Za-z]:\\Users\\[^\\]+)/.exec(trimmed);
  if (homeMatch) {
    const rest = trimmed.slice(homeMatch[0].length);
    return rest ? `~${rest.replace(/\\/g, '/')}` : '~';
  }
  return trimmed;
}

export function StartView() {
  const { t } = useI18n();
  const startScreenOpen = useAppStore((s) => s.startScreenOpen);
  const startScreenReason = useAppStore((s) => s.startScreenReason);
  const setStartScreenOpen = useAppStore((s) => s.setStartScreenOpen);
  const platform = useAppStore((s) => s.platform);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const defaultVaultPath = useAppStore((s) => s.defaultVaultPath);
  const recentVaults = useAppStore((s) => s.recentVaults);
  const openVault = useAppStore((s) => s.openVault);
  const openOrCreateVault = useAppStore((s) => s.openOrCreateVault);
  const deleteVault = useAppStore((s) => s.deleteVault);
  const openDocsVault = useAppStore((s) => s.openDocsVault);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const refreshRecentVaults = useAppStore((s) => s.refreshRecentVaults);
  const saveDesktopSettings = useAppStore((s) => s.saveDesktopSettings);
  const pushToast = useAppStore((s) => s.pushToast);

  const isDesktop = isDesktopTauri(platform);
  const isAndroid = isAndroidTauri(platform);
  const isWeb = !isDesktop && !isAndroid;
  const canDismiss = Boolean(vaultPath);

  const [folderInput, setFolderInput] = useState('');
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState('');
  const [showAllRecents, setShowAllRecents] = useState(false);
  const [recentCursor, setRecentCursor] = useState(0);
  const [expandedMissingPath, setExpandedMissingPath] = useState<string | null>(null);
  const [hiddenRemovedPaths, setHiddenRemovedPaths] = useState<Set<string>>(() => new Set());
  const [githubOpen, setGithubOpen] = useState(false);

  const screenRef = useRef<HTMLDivElement | null>(null);
  const openBtnRef = useRef<HTMLButtonElement | null>(null);
  const syncRowRef = useRef<HTMLButtonElement | null>(null);
  const recentRefs = useRef<Array<HTMLDivElement | null>>([]);

  const visibleRecents = useMemo(
    () => recentVaults.filter((rv) => !hiddenRemovedPaths.has(rv.path)),
    [recentVaults, hiddenRemovedPaths],
  );
  const returning = visibleRecents.length > 0;

  useEffect(() => {
    if (!startScreenOpen) return;
    setFolderInput(vaultPath || defaultVaultPath || '~/Brulion');
    setErrorMsg('');
    setBusyAction(null);
    setExpandedMissingPath(null);
    setHiddenRemovedPaths(new Set());
    setShowAllRecents(false);
    setRecentCursor(0);
    void refreshRecentVaults();

    const raf = requestAnimationFrame(() => {
      if (startScreenReason === 'sync-focus') {
        syncRowRef.current?.focus();
      } else if (useAppStore.getState().recentVaults.length > 0) {
        recentRefs.current[0]?.focus();
      } else {
        openBtnRef.current?.focus();
      }
    });
    return () => cancelAnimationFrame(raf);
  }, [startScreenOpen, startScreenReason, defaultVaultPath, vaultPath, refreshRecentVaults]);

  // Re-check folder availability whenever window regains focus (e.g. drive mounted)
  useEffect(() => {
    if (!startScreenOpen) return;
    const onFocus = () => {
      void refreshRecentVaults();
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [startScreenOpen, refreshRecentVaults]);

  const handleClose = useCallback(() => {
    if (!canDismiss) return;
    setStartScreenOpen(false);
  }, [canDismiss, setStartScreenOpen]);

  useAndroidBackHandler(startScreenOpen && canDismiss && !githubOpen, BACK_PRIORITY.MODAL + 4, () => {
    handleClose();
  });

  useFocusReturn(startScreenOpen, screenRef);
  useOverlay(startScreenOpen && !githubOpen, {
    blocking: true,
    onEscape: canDismiss ? handleClose : undefined,
  });

  if (!startScreenOpen) {
    return null;
  }

  const chosenPath = isWeb ? vaultPath || '/brulion' : folderInput.trim();

  const handleBrowse = async () => {
    if (busyAction) return;
    setErrorMsg('');
    try {
      const picked = await pickVaultDirectory({ title: t('startOpenHeading') });
      if (picked) {
        setFolderInput(picked);
      }
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t('introNotebookError'));
    }
  };

  const handleOpenChosen = async (e?: FormEvent) => {
    e?.preventDefault();
    if (busyAction) return;
    if (!isWeb && !chosenPath) {
      setErrorMsg(t('introNotebookNameRequired'));
      return;
    }
    setErrorMsg('');
    setBusyAction('open');
    try {
      if (isWeb && vaultPath) {
        await saveDesktopSettings({ onboardingCompleted: true });
        setStartScreenOpen(false);
        return;
      }
      await openOrCreateVault(chosenPath, { applyPendingStyle: true });
      await saveDesktopSettings({ onboardingCompleted: true });
      setStartScreenOpen(false);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const handleOpenRecent = async (rv: RecentVault) => {
    if (busyAction) return;
    if (rv.available === false) {
      setExpandedMissingPath((prev) => (prev === rv.path ? null : rv.path));
      return;
    }
    setErrorMsg('');
    setBusyAction(`recent:${rv.path}`);
    try {
      const opened = await openVault(rv.path);
      if (opened !== true) return;
      await saveDesktopSettings({ onboardingCompleted: true });
      setStartScreenOpen(false);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const handleLocateMissing = async (missingPath: string) => {
    if (busyAction) return;
    setErrorMsg('');
    try {
      const picked = await pickVaultDirectory({ title: t('startRecentsLocate') });
      if (!picked) return;
      setBusyAction(`locate:${missingPath}`);
      const opened = await openVault(picked);
      if (opened !== true) return;
      moveCaptureDrafts(missingPath, useAppStore.getState().vaultPath);
      await deleteVault(missingPath, false).catch(() => {});
      await saveDesktopSettings({ onboardingCompleted: true });
      setStartScreenOpen(false);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const handleRemoveRecent = (rv: RecentVault, idx: number, fromKeyboard: boolean) => {
    setHiddenRemovedPaths((prev) => new Set(prev).add(rv.path));
    setExpandedMissingPath((prev) => (prev === rv.path ? null : prev));

    let undone = false;
    const timer = window.setTimeout(() => {
      if (!undone) {
        void deleteVault(rv.path, false).catch(() => {});
      }
    }, 5500);

    pushToast({
      id: `remove-recent-${Date.now()}`,
      message: t('startRecentsRemovedToast', { name: rv.name }),
      tone: 'neutral',
      actionLabel: t('startRecentsUndo'),
      onAction: () => {
        undone = true;
        window.clearTimeout(timer);
        setHiddenRemovedPaths((prev) => {
          const next = new Set(prev);
          next.delete(rv.path);
          return next;
        });
      },
    });

    if (fromKeyboard) {
      requestAnimationFrame(() => {
        const nextCount = visibleRecents.length - 1;
        if (nextCount > 0) {
          const nextIdx = Math.min(idx, nextCount - 1);
          setRecentCursor(nextIdx);
          recentRefs.current[nextIdx]?.focus();
        } else {
          openBtnRef.current?.focus();
        }
      });
    }
  };

  const handleRecentKeyDown = (
    e: ReactKeyboardEvent<HTMLDivElement>,
    rv: RecentVault,
    idx: number,
  ) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      const next = Math.min(visibleRecents.length - 1, idx + 1);
      setRecentCursor(next);
      recentRefs.current[next]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      const prev = Math.max(0, idx - 1);
      setRecentCursor(prev);
      recentRefs.current[prev]?.focus();
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      void handleOpenRecent(rv);
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      handleRemoveRecent(rv, idx, true);
    }
  };

  const ensureVaultAndOpenSection = async (section: 'io' | 'sync', actionId: string) => {
    if (busyAction) return;
    setErrorMsg('');
    setBusyAction(actionId);
    try {
      if (!vaultPath && chosenPath) {
        await openOrCreateVault(chosenPath, { applyPendingStyle: true });
      }
      await saveDesktopSettings({ onboardingCompleted: true });
      setStartScreenOpen(false);
      await openSettingsSection(section);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const handleSampleNotebook = async () => {
    if (busyAction) return;
    setErrorMsg('');
    setBusyAction('sample');
    try {
      await openDocsVault();
      await saveDesktopSettings({ onboardingCompleted: true });
      setStartScreenOpen(false);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const headingTitle =
    returning
      ? t('startTitleReturning')
      : startScreenReason === 'after-intro' || startScreenReason === 'sync-focus'
        ? t('startTitleAfterIntro')
        : t('startTitleFirstRun');

  const showSubtitle = !returning && startScreenReason === 'first-run';

  const features = [
    { icon: FileText, title: t('startFeatureFilesTitle'), desc: t('startFeatureFilesDesc') },
    { icon: Bell, title: t('startFeatureJournalTitle'), desc: t('startFeatureJournalDesc') },
    { icon: FolderSync, title: t('startFeatureSyncthingTitle'), desc: t('startFeatureSyncthingDesc') },
    { icon: Cloud, title: t('startFeatureNextcloudTitle'), desc: t('startFeatureNextcloudDesc') },
  ];

  return (
    <div
      ref={screenRef}
      className="start-screen"
      role="dialog"
      aria-modal="true"
      aria-labelledby="start-screen-title"
      data-testid="start-view"
      data-returning={returning ? 'true' : 'false'}
    >
      <div className="start-screen__container">
        <header className="start-screen__header">
          <img
            src={`${import.meta.env.BASE_URL}icons/icon-192.png`}
            alt=""
            width={40}
            height={40}
            className="start-screen__logo"
            aria-hidden="true"
          />
          <div className="start-screen__heading-group">
            <h1 id="start-screen-title" className="start-screen__title">
              {headingTitle}
            </h1>
            {showSubtitle ? (
              <p className="start-screen__subtitle">{t('startSubtitleFirstRun')}</p>
            ) : null}
          </div>
          {canDismiss ? (
            <Button
              type="button"
              variant="icon"
              size="sm"
              aria-label={t('startCloseAria')}
              title={t('startCloseAria')}
              data-testid="start-close-btn"
              icon={<X size={16} />}
              onClick={handleClose}
            />
          ) : null}
        </header>

        <div
          className={`start-screen__grid ${returning ? 'start-screen__grid--returning' : 'start-screen__grid--first'}`.trim()}
        >
          {/* RECENT NOTEBOOKS (returning users) */}
          {returning ? (
            <section
              className="start-screen__recents"
              aria-labelledby="start-recents-heading"
              data-testid="start-recents"
            >
              <div className="start-screen__section-head">
                <h2 id="start-recents-heading" className="start-screen__section-title">
                  {t('startRecentsHeading')}
                </h2>
                <Badge kind="neutral">{visibleRecents.length}</Badge>
              </div>

              <div
                className="start-recents-list"
                role="listbox"
                aria-labelledby="start-recents-heading"
              >
                {visibleRecents.map((rv, idx) => {
                  const missing = rv.available === false;
                  const expanded = expandedMissingPath === rv.path;
                  const hiddenCompact = !showAllRecents && idx >= COMPACT_RECENT_LIMIT;
                  const isBusy = busyAction === `recent:${rv.path}`;
                  return (
                    <div
                      key={rv.path}
                      className={`start-recent-wrap ${hiddenCompact ? 'start-recent-wrap--compact-hidden' : ''}`.trim()}
                    >
                      <div
                        ref={(el) => {
                          recentRefs.current[idx] = el;
                        }}
                        role="option"
                        aria-selected={idx === recentCursor}
                        tabIndex={idx === Math.min(recentCursor, visibleRecents.length - 1) ? 0 : -1}
                        className={`start-recent-row ${missing ? 'start-recent-row--missing' : ''}`.trim()}
                        data-testid={`start-recent-${idx}`}
                        onClick={() => void handleOpenRecent(rv)}
                        onFocus={() => setRecentCursor(idx)}
                        onKeyDown={(e) => handleRecentKeyDown(e, rv, idx)}
                      >
                        {missing ? (
                          <FolderX size={18} className="start-recent-row__icon" aria-hidden="true" />
                        ) : (
                          <Folder size={18} className="start-recent-row__icon" aria-hidden="true" />
                        )}
                        <div className="start-recent-row__body">
                          <div className="start-recent-row__top">
                            <span className="start-recent-row__name">{rv.name}</span>
                            <span className="start-recent-row__meta">
                              {missing ? (
                                <Badge kind="neutral">{t('startRecentsMissing')}</Badge>
                              ) : (
                                <>
                                  {rv.syncLabel ? (
                                    <span className="start-recent-row__sync">
                                      {rv.syncLabel.trim().toLowerCase() === 'local'
                                        ? t('startLocalBadge')
                                        : rv.syncLabel}
                                    </span>
                                  ) : null}
                                  {rv.lastOpened ? (
                                    <span className="voice-meta">{rv.lastOpened}</span>
                                  ) : null}
                                </>
                              )}
                            </span>
                          </div>
                          <div className="start-recent-row__path voice-meta" title={rv.path}>
                            {shortenHomePath(rv.path)}
                          </div>
                        </div>
                        {isBusy ? (
                          <Spinner size={15} label={t('loading')} />
                        ) : (
                          <button
                            type="button"
                            className="start-recent-row__remove"
                            aria-label={`${t('startRecentsRemove')}: ${rv.name}`}
                            title={t('startRecentsRemove')}
                            tabIndex={-1}
                            data-testid={`start-recent-remove-${idx}`}
                            onClick={(e) => {
                              e.stopPropagation();
                              handleRemoveRecent(rv, idx, false);
                            }}
                          >
                            <X size={14} aria-hidden="true" />
                          </button>
                        )}
                      </div>

                      {missing && expanded ? (
                        <div className="start-recent-missing-actions">
                          {isDesktop || isAndroid ? (
                            <Button
                              type="button"
                              variant="secondary"
                              size="sm"
                              icon={<FolderOpen size={14} />}
                              onClick={() => void handleLocateMissing(rv.path)}
                            >
                              {t('startRecentsLocate')}
                            </Button>
                          ) : null}
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            onClick={() => handleRemoveRecent(rv, idx, false)}
                          >
                            {t('startRecentsRemove')}
                          </Button>
                        </div>
                      ) : null}
                    </div>
                  );
                })}
              </div>

              {!showAllRecents && visibleRecents.length > COMPACT_RECENT_LIMIT ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="start-recents-show-all"
                  icon={<ChevronDown size={14} />}
                  onClick={() => setShowAllRecents(true)}
                >
                  {t('startRecentsShowAll', { count: visibleRecents.length })}
                </Button>
              ) : null}
            </section>
          ) : null}

          {/* ACTIONS COLUMN: Open/Create panel + Other ways to start */}
          <div className="start-screen__actions">
            <form
              className="start-open-panel"
              data-testid="start-open-panel"
              onSubmit={(e) => void handleOpenChosen(e)}
            >
              <h2 className="start-open-panel__title">
                {isWeb ? t('startOpenHeadingBrowser') : t('startOpenHeading')}
              </h2>
              <p className="start-open-panel__desc">
                {isWeb ? t('startOpenDescBrowser') : t('startOpenDesc')}
              </p>

              {!isWeb ? (
                <div className="start-open-panel__input-row">
                  <div className="start-folder-input">
                    <Folder size={15} className="start-folder-input__icon" aria-hidden="true" />
                    <input
                      type="text"
                      className="b-field voice-meta start-folder-input__field"
                      aria-label={t('startFolderLabel')}
                      placeholder={t('startFolderPlaceholder')}
                      data-testid="start-folder-input"
                      value={folderInput}
                      onChange={(e) => {
                        setFolderInput(e.target.value);
                        if (errorMsg) setErrorMsg('');
                      }}
                    />
                  </div>
                  <Button
                    type="button"
                    variant="secondary"
                    icon={<FolderOpen size={15} />}
                    data-testid="start-browse-btn"
                    onClick={() => void handleBrowse()}
                  >
                    {t('startBrowseBtn')}
                  </Button>
                </div>
              ) : null}

              {errorMsg ? (
                <div className="intro__error" role="alert">
                  <AlertCircle size={14} aria-hidden="true" />
                  <span>{errorMsg}</span>
                </div>
              ) : null}

              <Button
                ref={openBtnRef}
                type="submit"
                variant="primary"
                className="start-open-panel__submit"
                loading={busyAction === 'open'}
                disabled={!isWeb && !chosenPath}
                icon={<NotebookPen size={16} />}
                data-testid="start-open-btn"
              >
                {isWeb ? t('startOpenBtnBrowser') : t('startOpenBtn')}
              </Button>
            </form>

            <section className="start-other" aria-labelledby="start-other-heading">
              <h2 id="start-other-heading" className="start-screen__section-title">
                {t('startOtherWaysHeading')}
              </h2>
              <div className="sheet-list">
                <button
                  type="button"
                  className="sheet-row sheet-row--interactive intro-choice"
                  data-testid="start-action-import"
                  onClick={() => void ensureVaultAndOpenSection('io', 'import')}
                >
                  <Download size={18} className="intro-choice__icon" aria-hidden="true" />
                  <div className="intro-choice__text">
                    <div className="settings-field-title">{t('startImportTitle')}</div>
                    <div className="settings-field-desc">{t('startImportDesc')}</div>
                  </div>
                  {busyAction === 'import' ? (
                    <Spinner size={15} label={t('loading')} />
                  ) : (
                    <ChevronRight size={16} className="intro-choice__icon" aria-hidden="true" />
                  )}
                </button>

                <button
                  ref={syncRowRef}
                  type="button"
                  className="sheet-row sheet-row--interactive intro-choice"
                  data-testid="start-action-sync"
                  onClick={() => void ensureVaultAndOpenSection('sync', 'sync')}
                >
                  <Cloud size={18} className="intro-choice__icon" aria-hidden="true" />
                  <div className="intro-choice__text">
                    <div className="settings-field-title">{t('startSyncTitle')}</div>
                    <div className="settings-field-desc">{t('startSyncDesc')}</div>
                  </div>
                  {busyAction === 'sync' ? (
                    <Spinner size={15} label={t('loading')} />
                  ) : (
                    <ChevronRight size={16} className="intro-choice__icon" aria-hidden="true" />
                  )}
                </button>

                <button
                  type="button"
                  className="sheet-row sheet-row--interactive intro-choice"
                  data-testid="start-action-github"
                  onClick={() => setGithubOpen(true)}
                >
                  <GitBranch size={18} className="intro-choice__icon" aria-hidden="true" />
                  <div className="intro-choice__text">
                    <div className="settings-field-title">{t('startGithubTitle')}</div>
                    <div className="settings-field-desc">{t('startGithubDesc')}</div>
                  </div>
                  <ChevronRight size={16} className="intro-choice__icon" aria-hidden="true" />
                </button>

                <button
                  type="button"
                  className="sheet-row sheet-row--interactive intro-choice"
                  data-testid="start-action-sample"
                  onClick={() => void handleSampleNotebook()}
                >
                  <Sparkles size={18} className="intro-choice__icon" aria-hidden="true" />
                  <div className="intro-choice__text">
                    <div className="settings-field-title">{t('startSampleTitle')}</div>
                    <div className="settings-field-desc">{t('startSampleDesc')}</div>
                  </div>
                  {busyAction === 'sample' ? (
                    <Spinner size={15} label={t('loading')} />
                  ) : (
                    <ChevronRight size={16} className="intro-choice__icon" aria-hidden="true" />
                  )}
                </button>
              </div>
            </section>
          </div>

          {/* FIRST-RUN GUIDE (shown only when no recent notebooks) */}
          {!returning ? (
            <aside className="start-screen__about" aria-labelledby="start-about-heading">
              <h2 id="start-about-heading" className="start-screen__section-title">
                {t('startAboutHeading')}
              </h2>
              <div className="start-about-list">
                {features.map((feat) => {
                  const Icon = feat.icon;
                  return (
                    <div key={feat.title} className="start-about-row">
                      <Icon size={18} className="start-about-row__icon" aria-hidden="true" />
                      <div>
                        <div className="settings-field-title">{feat.title}</div>
                        <div className="settings-field-desc">{feat.desc}</div>
                      </div>
                    </div>
                  );
                })}
              </div>
              <div className="start-about-footer">
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  icon={<BookOpen size={14} />}
                  data-testid="start-about-docs"
                  onClick={() => void handleSampleNotebook()}
                >
                  {t('startAboutDocsLink')}
                </Button>
              </div>
            </aside>
          ) : null}
        </div>
      </div>

      <GitHubOpenDialog
        open={githubOpen}
        onClose={() => setGithubOpen(false)}
        onCloned={() => {
          setGithubOpen(false);
          void saveDesktopSettings({ onboardingCompleted: true });
          setStartScreenOpen(false);
        }}
      />
    </div>
  );
}
