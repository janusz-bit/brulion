import {
  AlertCircle,
  BookOpen,
  Check,
  ChevronRight,
  FolderOpen,
  FolderPlus,
  FolderSync,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import { Button, Chip, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  getAndroidPermissions,
  isAndroidTauri,
  isDesktopTauri,
  pickVaultDirectory,
  requestAndroidPermission,
  type AccentName,
  type AndroidPermissionKind,
  type AndroidPermissionsState,
  type UiLanguage,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useAppStore } from '@/store/appStore';

type IntroStepId = 'language' | 'look' | 'permissions' | 'notebook';

const LANG_OPTIONS: Array<{ code: UiLanguage; label: string; short: string }> = [
  { code: 'pl', label: 'Polski', short: 'PL' },
  { code: 'en', label: 'English', short: 'EN' },
  { code: 'de', label: 'Deutsch', short: 'DE' },
];

const ACCENT_OPTIONS: Array<{
  id: AccentName;
  labelKey:
    | 'accentCoral'
    | 'accentBlue'
    | 'accentGreen'
    | 'accentTeal'
    | 'accentViolet'
    | 'accentRed'
    | 'accentGraphite';
}> = [
  { id: 'coral', labelKey: 'accentCoral' },
  { id: 'blue', labelKey: 'accentBlue' },
  { id: 'green', labelKey: 'accentGreen' },
  { id: 'teal', labelKey: 'accentTeal' },
  { id: 'violet', labelKey: 'accentViolet' },
  { id: 'red', labelKey: 'accentRed' },
  { id: 'graphite', labelKey: 'accentGraphite' },
];

export function IntroView() {
  const { t, language } = useI18n();
  const introOpen = useAppStore((s) => s.introOpen);
  const introRerun = useAppStore((s) => s.introRerun);
  const setIntroOpen = useAppStore((s) => s.setIntroOpen);
  const platform = useAppStore((s) => s.platform);
  const dark = useAppStore((s) => s.dark);
  const accent = useAppStore((s) => s.accent);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const openVault = useAppStore((s) => s.openVault);
  const createVault = useAppStore((s) => s.createVault);
  const openDocsVault = useAppStore((s) => s.openDocsVault);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const saveDesktopSettings = useAppStore((s) => s.saveDesktopSettings);

  const isAndroid = isAndroidTauri(platform);
  const isDesktop = isDesktopTauri(platform);
  const canPickFolder = isDesktop || isAndroid;

  const steps = useMemo<IntroStepId[]>(
    () =>
      isAndroid
        ? ['language', 'look', 'permissions', 'notebook']
        : ['language', 'look', 'notebook'],
    [isAndroid],
  );

  const [stepIndex, setStepIndex] = useState(0);
  const [liveMsg, setLiveMsg] = useState('');
  const [androidPerms, setAndroidPerms] = useState<AndroidPermissionsState>({
    allFiles: false,
    notifications: false,
    exactAlarms: false,
    fullScreenIntent: false,
  });
  const [requestingPerm, setRequestingPerm] = useState<AndroidPermissionKind | null>(null);
  const [createExpanded, setCreateExpanded] = useState(false);
  const [notebookName, setNotebookName] = useState('');
  const [nameError, setNameError] = useState('');
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [actionError, setActionError] = useState('');

  const titleRef = useRef<HTMLHeadingElement | null>(null);
  const nameInputRef = useRef<HTMLInputElement | null>(null);

  const stepId = steps[Math.min(stepIndex, steps.length - 1)] ?? 'language';

  const stepName = useCallback(
    (id: IntroStepId): string => {
      switch (id) {
        case 'language':
          return t('introStepLanguageName');
        case 'look':
          return t('introStepLookName');
        case 'permissions':
          return t('introStepPermsName');
        case 'notebook':
          return t('introStepNotebookName');
      }
    },
    [t],
  );

  useEffect(() => {
    if (!introOpen) return;
    setStepIndex(0);
    setCreateExpanded(false);
    setNameError('');
    setActionError('');
    setBusyAction(null);
    setNotebookName(t('introNotebookNameDefault'));
  }, [introOpen, t]);

  useEffect(() => {
    if (!introOpen) return;
    const current = stepIndex + 1;
    const total = steps.length;
    setLiveMsg(t('introStepAnnounce', { current, total, name: stepName(stepId) }));
    const raf = requestAnimationFrame(() => {
      titleRef.current?.focus();
    });
    return () => cancelAnimationFrame(raf);
  }, [introOpen, stepIndex, steps.length, stepId, stepName, t]);

  // Refresh Android permissions when on step 3 or returning from system settings
  useEffect(() => {
    if (!introOpen || !isAndroid) return;
    const refresh = () => {
      void getAndroidPermissions().then(setAndroidPerms).catch(() => {});
    };
    refresh();
    const onVis = () => {
      if (document.visibilityState === 'visible') refresh();
    };
    document.addEventListener('visibilitychange', onVis);
    return () => document.removeEventListener('visibilitychange', onVis);
  }, [introOpen, isAndroid]);

  const finishIntro = useCallback(async () => {
    await saveDesktopSettings({ onboardingCompleted: true });
    setIntroOpen(false);
  }, [saveDesktopSettings, setIntroOpen]);

  const handleClose = useCallback(() => {
    if (!introRerun) return;
    setIntroOpen(false);
  }, [introRerun, setIntroOpen]);

  const goNext = useCallback(() => {
    if (stepIndex < steps.length - 1) {
      setStepIndex((i) => i + 1);
    } else if (introRerun && vaultPath) {
      void finishIntro();
    }
  }, [finishIntro, introRerun, stepIndex, steps.length, vaultPath]);

  const goBack = useCallback(() => {
    if (stepIndex > 0) {
      setStepIndex((i) => i - 1);
    } else if (introRerun) {
      setIntroOpen(false);
    }
  }, [introRerun, setIntroOpen, stepIndex]);

  useAndroidBackHandler(introOpen, BACK_PRIORITY.MODAL + 5, () => {
    if (stepIndex > 0) {
      setStepIndex((i) => i - 1);
    } else if (introRerun) {
      setIntroOpen(false);
    }
  });

  useEffect(() => {
    if (!introOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && introRerun) {
        event.preventDefault();
        event.stopPropagation();
        handleClose();
        return;
      }
      if (event.altKey && event.key === 'ArrowLeft') {
        event.preventDefault();
        goBack();
        return;
      }
      if (event.key === 'Enter' && stepIndex < steps.length - 1) {
        const target = event.target as HTMLElement | null;
        if (
          target &&
          target.tagName !== 'BUTTON' &&
          target.tagName !== 'INPUT' &&
          target.tagName !== 'TEXTAREA'
        ) {
          event.preventDefault();
          goNext();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [introOpen, introRerun, handleClose, goBack, goNext, stepIndex, steps.length]);

  if (!introOpen) {
    return null;
  }

  const handleSelectLanguage = async (code: UiLanguage, nativeName: string) => {
    await updateSettings({ language: code });
    setLiveMsg(nativeName);
  };

  const handleRequestPerm = async (kind: AndroidPermissionKind) => {
    setRequestingPerm(kind);
    try {
      await requestAndroidPermission(kind);
      const next = await getAndroidPermissions();
      setAndroidPerms(next);
    } finally {
      setRequestingPerm(null);
    }
  };

  const handleOpenExisting = async () => {
    if (busyAction) return;
    setActionError('');
    setBusyAction('open');
    try {
      const picked = await pickVaultDirectory({ title: t('introNotebookOpen') });
      if (!picked) {
        setBusyAction(null);
        return;
      }
      await openVault(picked);
      await finishIntro();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const handleCreateSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = notebookName.trim();
    if (!trimmed) {
      setNameError(t('introNotebookNameRequired'));
      return;
    }
    setNameError('');
    setActionError('');
    setBusyAction('create');
    try {
      const slug =
        trimmed
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, '-')
          .replace(/^-+|-+$/g, '') || 'brulion';
      await createVault(trimmed, `/${slug}`);
      await finishIntro();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const handleConnectSync = async () => {
    if (busyAction) return;
    setBusyAction('sync');
    try {
      await finishIntro();
      await openSettingsSection('sync');
    } finally {
      setBusyAction(null);
    }
  };

  const handleDemo = async () => {
    if (busyAction) return;
    setActionError('');
    setBusyAction('demo');
    try {
      await finishIntro();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const handleDocs = async () => {
    if (busyAction) return;
    setActionError('');
    setBusyAction('docs');
    try {
      await openDocsVault();
      await finishIntro();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  };

  const stepMeta = (() => {
    switch (stepId) {
      case 'language':
        return { title: t('introLanguageTitle'), lead: t('introLanguageLead') };
      case 'look':
        return { title: t('introLookTitle'), lead: t('introLookLead') };
      case 'permissions':
        return { title: t('introPermsTitle'), lead: t('introPermsLead') };
      case 'notebook':
        return { title: t('introNotebookTitle'), lead: t('introNotebookLead') };
    }
  })();

  const missingPerms =
    !androidPerms.notifications || !androidPerms.exactAlarms || !androidPerms.allFiles;

  const permRows: Array<{
    kind: AndroidPermissionKind;
    testId: string;
    title: string;
    desc: string;
    granted: boolean;
  }> = [
    {
      kind: 'notifications',
      testId: 'intro-perm-notifications',
      title: t('settingsAndroidPermNotificationsTitle'),
      desc: t('settingsAndroidPermNotificationsDesc'),
      granted: androidPerms.notifications,
    },
    {
      kind: 'exactAlarms',
      testId: 'intro-perm-exact-alarms',
      title: t('settingsAndroidPermExactAlarmsTitle'),
      desc: t('settingsAndroidPermExactAlarmsDesc'),
      granted: androidPerms.exactAlarms,
    },
    {
      kind: 'allFiles',
      testId: 'intro-perm-all-files',
      title: t('settingsAndroidPermAllFilesTitle'),
      desc: t('settingsAndroidPermAllFilesDesc'),
      granted: androidPerms.allFiles,
    },
  ];

  return (
    <div
      className="intro"
      role="dialog"
      aria-modal="true"
      aria-labelledby="intro-title"
      data-testid="intro-view"
      data-step={stepId}
    >
      <div className="intro__column">
        <div className="intro__card">
          <header className="intro__top">
            <ol
              className="intro-stepper"
              aria-label={t('introStepperAria')}
              data-testid="intro-stepper"
            >
              {steps.map((id, idx) => {
                const statusClass =
                  idx < stepIndex
                    ? 'intro-stepper__seg--done'
                    : idx === stepIndex
                      ? 'intro-stepper__seg--current'
                      : '';
                return (
                  <li
                    key={id}
                    className={`intro-stepper__seg ${statusClass}`.trim()}
                    aria-current={idx === stepIndex ? 'step' : undefined}
                    data-testid={`intro-step-dot-${id}`}
                  >
                    <span className="sr-only">{stepName(id)}</span>
                  </li>
                );
              })}
            </ol>
            <span className="intro__count voice-meta" data-testid="intro-step-count">
              {t('introStepCount', { current: stepIndex + 1, total: steps.length })}
            </span>
            {introRerun ? (
              <Button
                type="button"
                variant="icon"
                size="sm"
                aria-label={t('introCloseAria')}
                title={t('introCloseAria')}
                data-testid="intro-close-btn"
                icon={<X size={16} />}
                onClick={handleClose}
              />
            ) : null}
          </header>

          <h1 id="intro-title" ref={titleRef} className="intro__title" tabIndex={-1}>
            {stepMeta.title}
          </h1>
          <p className="intro__lead">{stepMeta.lead}</p>

          <div className="intro__body" data-testid={`intro-step-${stepId}`}>
            {stepId === 'language' ? (
              <div className="sheet-list" role="radiogroup" aria-label={t('introStepLanguageName')}>
                {LANG_OPTIONS.map((opt) => {
                  const selected = language === opt.code;
                  return (
                    <button
                      key={opt.code}
                      type="button"
                      role="radio"
                      aria-checked={selected}
                      className={`sheet-row sheet-row--interactive ${selected ? 'sheet-row--active' : ''}`.trim()}
                      data-testid={`intro-lang-${opt.code}`}
                      onClick={() => void handleSelectLanguage(opt.code, opt.label)}
                    >
                      <span className="settings-field-title">{opt.label}</span>
                      <span className="settings-perm-actions">
                        <span className="voice-meta">{opt.short}</span>
                        {selected ? <Check size={16} aria-hidden="true" /> : null}
                      </span>
                    </button>
                  );
                })}
              </div>
            ) : null}

            {stepId === 'look' ? (
              <div>
                <div
                  className="settings-theme-cards"
                  role="radiogroup"
                  aria-label={t('settingsTheme')}
                >
                  <button
                    type="button"
                    role="radio"
                    aria-checked={dark}
                    className={`theme-card ${dark ? 'theme-card--selected' : ''}`.trim()}
                    data-testid="intro-theme-dark"
                    onClick={() => void setAppearance({ dark: true })}
                  >
                    <span className="theme-card__label">{t('settingsThemeDark')}</span>
                    <span className="voice-meta">Nocny 2</span>
                  </button>
                  <button
                    type="button"
                    role="radio"
                    aria-checked={!dark}
                    className={`theme-card ${!dark ? 'theme-card--selected' : ''}`.trim()}
                    data-testid="intro-theme-light"
                    onClick={() => void setAppearance({ dark: false })}
                  >
                    <span className="theme-card__label">{t('settingsThemeLight')}</span>
                    <span className="voice-meta">Papier 2</span>
                  </button>
                </div>

                <div style={{ marginTop: 'var(--brulion-space-4)' }}>
                  <div className="settings-field-title" style={{ marginBottom: 'var(--brulion-space-2)' }}>
                    {t('settingsAccent')}
                  </div>
                  <div className="accent-swatches">
                    {ACCENT_OPTIONS.map((item) => {
                      const active = accent === item.id;
                      return (
                        <button
                          key={item.id}
                          type="button"
                          className={`accent-swatch ${active ? 'accent-swatch--active' : ''}`.trim()}
                          aria-pressed={active}
                          aria-label={t(item.labelKey)}
                          title={t(item.labelKey)}
                          data-accent={item.id}
                          data-testid={`intro-accent-${item.id}`}
                          onClick={() => void setAppearance({ accent: item.id })}
                        >
                          <span className="accent-swatch__dot" />
                          <span className="accent-swatch__label">{t(item.labelKey)}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="intro-preview" aria-hidden="true" data-testid="intro-preview">
                  <div className="intro-preview__title">{t('introPreviewTitle')}</div>
                  <p className="intro-preview__text">
                    {t('introPreviewText').split('[[').map((seg, i) => {
                      if (i === 0) return seg;
                      const [link, rest] = seg.split(']]');
                      return (
                        <span key={i}>
                          <span className="intro-preview__link">{link}</span>
                          {rest ?? ''}
                        </span>
                      );
                    })}
                  </p>
                  <div className="intro-preview__row">
                    <span className="intro-preview__check">
                      <Check size={11} />
                    </span>
                    <Chip kind="reminder">⏰ 17:30</Chip>
                    <span className="intro__footer-spacer" />
                    <span className="b-btn b-btn--primary b-btn--sm">{t('save')}</span>
                  </div>
                </div>
              </div>
            ) : null}

            {stepId === 'permissions' ? (
              <div className="sheet-list">
                {permRows.map((perm, idx) => (
                  <div key={perm.kind}>
                    {idx > 0 ? <div className="sheet-divider" /> : null}
                    <div
                      className="sheet-row settings-row--stack-mobile"
                      data-testid={perm.testId}
                    >
                      <div>
                        <div className="settings-field-title">{perm.title}</div>
                        <div className="settings-field-desc">{perm.desc}</div>
                      </div>
                      <div className="settings-perm-actions" aria-live="polite">
                        <Chip
                          kind={perm.granted ? 'done' : 'reminder'}
                          data-testid={`${perm.testId}-status`}
                        >
                          {perm.granted
                            ? t('settingsAndroidPermGranted')
                            : t('settingsAndroidPermActionNeeded')}
                        </Chip>
                        {!perm.granted ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            loading={requestingPerm === perm.kind}
                            data-testid={`${perm.testId}-grant-btn`}
                            onClick={() => void handleRequestPerm(perm.kind)}
                          >
                            {t('settingsAndroidPermRequestBtn')}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  </div>
                ))}
                {missingPerms ? (
                  <p className="intro__hint">{t('introPermsLaterHint')}</p>
                ) : null}
              </div>
            ) : null}

            {stepId === 'notebook' ? (
              <div>
                <div className="sheet-list">
                  {canPickFolder ? (
                    <>
                      <button
                        type="button"
                        className="sheet-row sheet-row--interactive intro-choice"
                        aria-disabled={busyAction !== null && busyAction !== 'open'}
                        data-testid="intro-notebook-open"
                        onClick={() => void handleOpenExisting()}
                      >
                        <FolderOpen size={20} className="intro-choice__icon" aria-hidden="true" />
                        <div className="intro-choice__text">
                          <div className="settings-field-title">{t('introNotebookOpen')}</div>
                          <div className="settings-field-desc">{t('introNotebookOpenDesc')}</div>
                        </div>
                        {busyAction === 'open' ? (
                          <Spinner size={16} label={t('loading')} />
                        ) : (
                          <ChevronRight size={16} className="intro-choice__icon" aria-hidden="true" />
                        )}
                      </button>
                      <div className="sheet-divider" />
                    </>
                  ) : null}

                  <div>
                    <button
                      type="button"
                      className="sheet-row sheet-row--interactive intro-choice"
                      aria-expanded={createExpanded}
                      aria-disabled={busyAction !== null && busyAction !== 'create'}
                      data-testid="intro-notebook-create"
                      onClick={() => {
                        setCreateExpanded((v) => !v);
                        setNameError('');
                        requestAnimationFrame(() => nameInputRef.current?.focus());
                      }}
                    >
                      <FolderPlus size={20} className="intro-choice__icon" aria-hidden="true" />
                      <div className="intro-choice__text">
                        <div className="settings-field-title">{t('introNotebookCreate')}</div>
                        <div className="settings-field-desc">{t('introNotebookCreateDesc')}</div>
                      </div>
                      {busyAction === 'create' ? (
                        <Spinner size={16} label={t('loading')} />
                      ) : (
                        <ChevronRight size={16} className="intro-choice__icon" aria-hidden="true" />
                      )}
                    </button>

                    {createExpanded ? (
                      <form className="intro-choice__expand" onSubmit={(e) => void handleCreateSubmit(e)}>
                        <label className="settings-field-title" htmlFor="intro-notebook-name">
                          {t('introNotebookNameLabel')}
                        </label>
                        <input
                          id="intro-notebook-name"
                          ref={nameInputRef}
                          type="text"
                          className="b-field"
                          data-testid="intro-notebook-name-input"
                          value={notebookName}
                          onChange={(e) => {
                            setNotebookName(e.target.value);
                            if (nameError) setNameError('');
                          }}
                        />
                        {isDesktop && notebookName.trim() ? (
                          <span className="voice-meta">
                            ~/{notebookName.trim()}
                          </span>
                        ) : null}
                        {nameError ? (
                          <div className="intro__error" role="alert">
                            <AlertCircle size={14} aria-hidden="true" />
                            <span>{nameError}</span>
                          </div>
                        ) : null}
                        <div className="intro-choice__actions">
                          <Button
                            type="submit"
                            variant="primary"
                            size="sm"
                            loading={busyAction === 'create'}
                            data-testid="intro-notebook-create-confirm"
                          >
                            {t('vaultSwitcherCreateButton')}
                          </Button>
                        </div>
                      </form>
                    ) : null}
                  </div>

                  <div className="sheet-divider" />

                  <button
                    type="button"
                    className="sheet-row sheet-row--interactive intro-choice"
                    aria-disabled={busyAction !== null && busyAction !== 'sync'}
                    data-testid="intro-notebook-sync"
                    onClick={() => void handleConnectSync()}
                  >
                    <FolderSync size={20} className="intro-choice__icon" aria-hidden="true" />
                    <div className="intro-choice__text">
                      <div className="settings-field-title">{t('introNotebookSync')}</div>
                      <div className="settings-field-desc">{t('introNotebookSyncDesc')}</div>
                    </div>
                    {busyAction === 'sync' ? (
                      <Spinner size={16} label={t('loading')} />
                    ) : (
                      <ChevronRight size={16} className="intro-choice__icon" aria-hidden="true" />
                    )}
                  </button>

                  <div className="sheet-divider" />

                  <button
                    type="button"
                    className="sheet-row sheet-row--interactive intro-choice"
                    aria-disabled={busyAction !== null && busyAction !== 'demo'}
                    data-testid="intro-notebook-demo"
                    onClick={() => void handleDemo()}
                  >
                    <BookOpen size={20} className="intro-choice__icon" aria-hidden="true" />
                    <div className="intro-choice__text">
                      <div className="settings-field-title">{t('introNotebookDemo')}</div>
                      <div className="settings-field-desc">{t('introNotebookDemoDesc')}</div>
                    </div>
                    {busyAction === 'demo' ? (
                      <Spinner size={16} label={t('loading')} />
                    ) : (
                      <ChevronRight size={16} className="intro-choice__icon" aria-hidden="true" />
                    )}
                  </button>
                </div>

                {actionError ? (
                  <div className="intro__error" role="alert">
                    <AlertCircle size={14} aria-hidden="true" />
                    <span>{actionError}</span>
                  </div>
                ) : null}

                <div className="intro__docs-row">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    icon={<BookOpen size={14} />}
                    loading={busyAction === 'docs'}
                    data-testid="intro-notebook-docs"
                    onClick={() => void handleDocs()}
                  >
                    {t('introNotebookDocs')}
                  </Button>
                </div>
              </div>
            ) : null}
          </div>

          <footer className="intro__footer">
            {stepIndex > 0 ? (
              <Button
                type="button"
                variant="ghost"
                data-testid="intro-back-btn"
                onClick={goBack}
              >
                {t('back')}
              </Button>
            ) : null}
            <span className="intro__footer-spacer" />
            {stepIndex < steps.length - 1 ? (
              <>
                <Button
                  type="button"
                  variant="ghost"
                  data-testid="intro-skip-btn"
                  onClick={goNext}
                >
                  {t('introSkip')}
                </Button>
                <Button
                  type="button"
                  variant="primary"
                  data-testid="intro-next-btn"
                  onClick={goNext}
                >
                  {t('introNext')}
                </Button>
              </>
            ) : introRerun && vaultPath ? (
              <Button
                type="button"
                variant="primary"
                data-testid="intro-next-btn"
                onClick={() => void finishIntro()}
              >
                {t('introNotebookKeep')}
              </Button>
            ) : null}
          </footer>

          <span className="sr-only" role="status" aria-live="polite" data-testid="intro-live">
            {liveMsg}
          </span>
        </div>
      </div>
    </div>
  );
}
