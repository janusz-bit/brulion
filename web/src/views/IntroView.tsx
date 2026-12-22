import {
  AlarmClock,
  AlertCircle,
  ArrowLeft,
  ArrowRight,
  Bell,
  BellRing,
  Check,
  Cloud,
  Folder,
  FolderOpen,
  Info,
  Monitor,
  Power,
  X,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { Badge, Button, Chip, Kbd, SegmentedControl } from '@/components';
import { useFocusReturn } from '@/components/overlay/useFocusReturn';
import { useI18n } from '@/i18n/useI18n';
import {
  getAndroidPermissions,
  getBrowserNotificationState,
  isAndroidTauri,
  isDesktopTauri,
  requestAndroidPermission,
  requestBrowserNotificationPermission,
  sendTestReminderNotification,
  type AccentName,
  type AndroidPermissionKind,
  type AndroidPermissionsState,
  type ThemeMode,
  type UiLanguage,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useOverlay } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { cancelJournalTodayFocus, journalFieldFocusWanted, requestJournalTodayFocus } from './JournalView';

type IntroStepId = 'language' | 'look' | 'permissions' | 'notes';
type ThemeTileId = 'graphite' | 'black' | 'light' | 'system';
type FontScaleOption = '90' | '100' | '115' | '125';

const STEPS: IntroStepId[] = ['language', 'look', 'permissions', 'notes'];

const LANG_OPTIONS: Array<{
  code: UiLanguage;
  nativeName: string;
  subKey: 'introLangGermanSub' | 'introLangEnglishSub' | 'introLangPolishSub';
}> = [
  { code: 'de', nativeName: 'Deutsch', subKey: 'introLangGermanSub' },
  { code: 'en', nativeName: 'English', subKey: 'introLangEnglishSub' },
  { code: 'pl', nativeName: 'Polski', subKey: 'introLangPolishSub' },
];

const ACCENT_OPTIONS: Array<{
  id: Exclude<AccentName, 'custom'>;
  labelKey:
    | 'accentCoral'
    | 'accentRed'
    | 'accentBlue'
    | 'accentGreen'
    | 'accentTeal'
    | 'accentViolet'
    | 'accentGraphite';
}> = [
  { id: 'coral', labelKey: 'accentCoral' },
  { id: 'red', labelKey: 'accentRed' },
  { id: 'blue', labelKey: 'accentBlue' },
  { id: 'green', labelKey: 'accentGreen' },
  { id: 'teal', labelKey: 'accentTeal' },
  { id: 'violet', labelKey: 'accentViolet' },
  { id: 'graphite', labelKey: 'accentGraphite' },
];

function shortenHomePath(path: string): string {
  const trimmed = path.trim();
  if (!trimmed) return '~/Brulion';
  const homeMatch = /^(?:\/home\/[^/]+|\/Users\/[^/]+|[A-Za-z]:\\Users\\[^\\]+)/.exec(trimmed);
  if (homeMatch) {
    const rest = trimmed.slice(homeMatch[0].length);
    return rest ? `~${rest.replace(/\\/g, '/')}` : '~';
  }
  return trimmed;
}

function nearestScaleOption(scale: number): FontScaleOption {
  const choices: Array<{ key: FontScaleOption; val: number }> = [
    { key: '90', val: 90 },
    { key: '100', val: 100 },
    { key: '115', val: 115 },
    { key: '125', val: 125 },
  ];
  let best = choices[1]!;
  for (const c of choices) {
    if (Math.abs(c.val - scale) < Math.abs(best.val - scale)) {
      best = c;
    }
  }
  return best.key;
}

function systemPrefersDarkNow(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return true;
  return window.matchMedia('(prefers-color-scheme: dark)').matches;
}

function dateHintExamples(lang: UiLanguage): [string, string] {
  if (lang === 'pl') return ['jutro 9:00', 'tomorrow 9:00'];
  if (lang === 'de') return ['morgen 9:00', 'tomorrow 9:00'];
  return ['tomorrow 9:00', 'next fri 17:30'];
}

export function IntroView() {
  const { t, language } = useI18n();
  const introOpen = useAppStore((s) => s.introOpen);
  const introRerun = useAppStore((s) => s.introRerun);
  const setIntroOpen = useAppStore((s) => s.setIntroOpen);
  const setStartScreenOpen = useAppStore((s) => s.setStartScreenOpen);
  const platform = useAppStore((s) => s.platform);
  const dark = useAppStore((s) => s.dark);
  const themeMode = useAppStore((s) => s.themeMode);
  const darkSurface = useAppStore((s) => s.darkSurface);
  const accent = useAppStore((s) => s.accent);
  const interfaceScale = useAppStore((s) => s.interfaceScale);
  const reduceMotion = useAppStore((s) => s.reduceMotion);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const defaultVaultPath = useAppStore((s) => s.defaultVaultPath);
  const settings = useAppStore((s) => s.settings);
  const desktopSettings = useAppStore((s) => s.desktopSettings);
  const pendingNotebookStyle = useAppStore((s) => s.pendingNotebookStyle);
  const setPendingNotebookStyle = useAppStore((s) => s.setPendingNotebookStyle);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const setAppearance = useAppStore((s) => s.setAppearance);
  const openOrCreateVault = useAppStore((s) => s.openOrCreateVault);
  const navigate = useAppStore((s) => s.navigate);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const loadDesktopSettings = useAppStore((s) => s.loadDesktopSettings);
  const saveDesktopSettings = useAppStore((s) => s.saveDesktopSettings);

  const isAndroid = isAndroidTauri(platform);
  const isDesktop = isDesktopTauri(platform);
  const isWeb = !isDesktop && !isAndroid;

  const [stepIndex, setStepIndex] = useState(0);
  const [liveMsg, setLiveMsg] = useState('');
  const [androidPerms, setAndroidPerms] = useState<AndroidPermissionsState>({
    allFiles: false,
    notifications: false,
    exactAlarms: false,
    fullScreenIntent: false,
  });
  const [webNotifPerm, setWebNotifPerm] = useState<NotificationPermission | 'unsupported'>(() =>
    getBrowserNotificationState(),
  );
  const [requestingPerm, setRequestingPerm] = useState<string | null>(null);
  const [testingNotification, setTestingNotification] = useState(false);
  const [testNotifFeedback, setTestNotifFeedback] = useState<{
    ok: boolean;
    message: string;
  } | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [actionError, setActionError] = useState('');

  const titleRef = useRef<HTMLHeadingElement | null>(null);
  const langRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const themeRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const styleRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const stepId = STEPS[Math.min(stepIndex, STEPS.length - 1)] ?? 'language';
  const isLastStep = stepIndex === STEPS.length - 1;

  const stepName = useCallback(
    (id: IntroStepId): string => {
      switch (id) {
        case 'language':
          return t('introStepLanguageName');
        case 'look':
          return t('introStepLookName');
        case 'permissions':
          return t('introStepPermsName');
        case 'notes':
          return t('introStepNotebookName');
      }
    },
    [t],
  );

  // Reset wizard state whenever opened
  useEffect(() => {
    if (!introOpen) return;
    setStepIndex(0);
    setActionError('');
    setBusyAction(null);
    setTestNotifFeedback(null);
    setWebNotifPerm(getBrowserNotificationState());
    if (isDesktop) {
      void loadDesktopSettings();
    }
  }, [introOpen, isDesktop, loadDesktopSettings]);

  // Announce step transitions & move focus to heading
  useEffect(() => {
    if (!introOpen) return;
    const current = stepIndex + 1;
    const total = STEPS.length;
    setLiveMsg(t('introStepAnnounce', { current, total, name: stepName(stepId) }));
    const raf = requestAnimationFrame(() => {
      titleRef.current?.focus();
    });
    return () => cancelAnimationFrame(raf);
  }, [introOpen, stepIndex, stepId, stepName, t]);

  // Refresh Android / browser permissions when returning from OS settings
  useEffect(() => {
    if (!introOpen) return;
    const refresh = () => {
      if (isAndroid) {
        void getAndroidPermissions().then(setAndroidPerms).catch(() => {});
      } else if (isWeb) {
        setWebNotifPerm(getBrowserNotificationState());
      }
    };
    refresh();
    const onVis = () => {
      if (document.visibilityState === 'visible') refresh();
    };
    document.addEventListener('visibilitychange', onVis);
    return () => document.removeEventListener('visibilitychange', onVis);
  }, [introOpen, isAndroid, isWeb]);

  const startFolder = useMemo(() => {
    if (vaultPath?.trim()) return vaultPath.trim();
    if (defaultVaultPath?.trim()) return defaultVaultPath.trim();
    return '~/Brulion';
  }, [vaultPath, defaultVaultPath]);

  const activeThemeTile: ThemeTileId = useMemo(() => {
    if (themeMode === 'system') return 'system';
    if (themeMode === 'light' || !dark) return 'light';
    if (darkSurface === 'black' || darkSurface === 'nocny2') return 'black';
    return 'graphite';
  }, [themeMode, dark, darkSurface]);

  const finishIntroAndOpenStart = useCallback(
    async (reason: 'first-run' | 'after-intro' | 'sync-focus') => {
      if (busyAction) return;
      setBusyAction('finish');
      try {
        await saveDesktopSettings({ onboardingCompleted: true });
        setIntroOpen(false);
        setStartScreenOpen(true, reason);
      } finally {
        setBusyAction(null);
      }
    },
    [busyAction, saveDesktopSettings, setIntroOpen, setStartScreenOpen],
  );

  const handleClose = useCallback(() => {
    if (!introRerun) return;
    setIntroOpen(false);
  }, [introRerun, setIntroOpen]);

  const handleStartWriting = useCallback(async () => {
    if (busyAction) return;
    setActionError('');
    setBusyAction('start');
    try {
      if (introRerun && vaultPath) {
        await saveDesktopSettings({ onboardingCompleted: true });
        setIntroOpen(false);
        return;
      }
      if (isDesktop) {
        // From here on what is typed is for today's journal: the keys wait for its field (the
        // notebook may still be made, the journal still loading).
        requestJournalTodayFocus({ editable: journalFieldFocusWanted(), fromIntro: true });
        if (vaultPath) {
          const client = useAppStore.getState().client;
          if (client) {
            await client
              .call('vault.setConfig', {
                journalMode: pendingNotebookStyle,
                pageMode: pendingNotebookStyle,
              })
              .catch(() => {});
          }
          await saveDesktopSettings({ onboardingCompleted: true });
          setIntroOpen(false);
          requestJournalTodayFocus({ editable: journalFieldFocusWanted(), fromIntro: true });
          await navigate({ destination: 'journal' });
          requestJournalTodayFocus({ editable: journalFieldFocusWanted(), fromIntro: true });
        } else {
          await openOrCreateVault(startFolder, { applyPendingStyle: true });
          await saveDesktopSettings({ onboardingCompleted: true });
          setIntroOpen(false);
          requestJournalTodayFocus({ editable: journalFieldFocusWanted(), fromIntro: true });
          await navigate({ destination: 'journal' });
          requestJournalTodayFocus({ editable: journalFieldFocusWanted(), fromIntro: true });
        }
      } else {
        await saveDesktopSettings({ onboardingCompleted: true });
        setIntroOpen(false);
        setStartScreenOpen(true, 'after-intro');
      }
    } catch (err) {
      cancelJournalTodayFocus();
      setActionError(err instanceof Error ? err.message : t('introNotebookError'));
    } finally {
      setBusyAction(null);
    }
  }, [
    busyAction,
    introRerun,
    isDesktop,
    navigate,
    openOrCreateVault,
    pendingNotebookStyle,
    saveDesktopSettings,
    setIntroOpen,
    setStartScreenOpen,
    startFolder,
    t,
    vaultPath,
  ]);

  const handleConnectNextcloud = useCallback(async () => {
    if (busyAction) return;
    setBusyAction('sync');
    try {
      await saveDesktopSettings({ onboardingCompleted: true });
      setIntroOpen(false);
      if (vaultPath) {
        await openSettingsSection('sync');
      } else {
        setStartScreenOpen(true, 'sync-focus');
      }
    } finally {
      setBusyAction(null);
    }
  }, [busyAction, openSettingsSection, saveDesktopSettings, setIntroOpen, setStartScreenOpen, vaultPath]);

  const goNext = useCallback(() => {
    if (stepIndex < STEPS.length - 1) {
      setStepIndex((i) => i + 1);
    } else {
      void handleStartWriting();
    }
  }, [handleStartWriting, stepIndex]);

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

  const dialogRef = useRef<HTMLDivElement | null>(null);
  useFocusReturn(introOpen && introRerun, dialogRef);

  useOverlay(introOpen, {
    blocking: true,
    onEscape: introRerun ? handleClose : undefined,
  });

  useEffect(() => {
    if (!introOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.altKey && event.key === 'ArrowLeft') {
        event.preventDefault();
        goBack();
        return;
      }
      if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
        event.preventDefault();
        goNext();
        return;
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [introOpen, goBack, goNext]);

  if (!introOpen) {
    return null;
  }

  const handleSelectLanguage = async (code: UiLanguage, nativeName: string) => {
    await updateSettings({ language: code });
    setLiveMsg(nativeName);
  };

  const handleLanguageKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>, idx: number) => {
    let next: number | null = null;
    if (e.key === 'ArrowDown' || e.key === 'ArrowRight') next = (idx + 1) % LANG_OPTIONS.length;
    else if (e.key === 'ArrowUp' || e.key === 'ArrowLeft')
      next = (idx - 1 + LANG_OPTIONS.length) % LANG_OPTIONS.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = LANG_OPTIONS.length - 1;
    if (next !== null) {
      e.preventDefault();
      const opt = LANG_OPTIONS[next]!;
      void handleSelectLanguage(opt.code, opt.nativeName);
      langRefs.current[next]?.focus();
    }
  };

  const selectThemeTile = (tileId: ThemeTileId) => {
    if (tileId === 'graphite') {
      void setAppearance({ themeMode: 'dark' as ThemeMode, dark: true, darkSurface: 'graphite' });
    } else if (tileId === 'black') {
      void setAppearance({ themeMode: 'dark' as ThemeMode, dark: true, darkSurface: 'black' });
    } else if (tileId === 'light') {
      void setAppearance({ themeMode: 'light' as ThemeMode, dark: false });
    } else {
      void setAppearance({ themeMode: 'system' as ThemeMode, dark: systemPrefersDarkNow() });
    }
  };

  const themeTiles: Array<{ id: ThemeTileId; label: string; testId: string; sub?: string }> = [
    { id: 'graphite', label: t('introThemeGraphite'), testId: 'intro-theme-graphite' },
    { id: 'black', label: t('introThemeBlack'), testId: 'intro-theme-dark' },
    { id: 'light', label: t('introThemeLight'), testId: 'intro-theme-light' },
    {
      id: 'system',
      label: t('introThemeSystem'),
      testId: 'intro-theme-system',
      sub: systemPrefersDarkNow() ? t('introThemeSystemNowDark') : t('introThemeSystemNowLight'),
    },
  ];

  const handleThemeKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>, idx: number) => {
    let next: number | null = null;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (idx + 1) % themeTiles.length;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp')
      next = (idx - 1 + themeTiles.length) % themeTiles.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = themeTiles.length - 1;
    if (next !== null) {
      e.preventDefault();
      const tile = themeTiles[next]!;
      selectThemeTile(tile.id);
      themeRefs.current[next]?.focus();
    }
  };

  const handleStyleKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>, idx: number) => {
    const modes: Array<'outline' | 'document'> = ['outline', 'document'];
    let next: number | null = null;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (idx + 1) % 2;
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (idx + 1) % 2;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = 1;
    if (next !== null) {
      e.preventDefault();
      setPendingNotebookStyle(modes[next]!);
      styleRefs.current[next]?.focus();
    }
  };

  const handleRequestAndroidPerm = async (kind: AndroidPermissionKind, label: string) => {
    setRequestingPerm(kind);
    try {
      await requestAndroidPermission(kind);
      const next = await getAndroidPermissions();
      setAndroidPerms(next);
      const granted =
        kind === 'notifications'
          ? next.notifications
          : kind === 'exactAlarms'
            ? next.exactAlarms
            : kind === 'fullScreenIntent'
              ? next.fullScreenIntent
              : next.allFiles;
      if (granted) {
        setLiveMsg(`${label}: ${t('settingsAndroidPermGranted')}`);
      }
    } finally {
      setRequestingPerm(null);
    }
  };

  const handleRequestWebNotif = async () => {
    setRequestingPerm('web-notifications');
    try {
      const next = await requestBrowserNotificationPermission();
      setWebNotifPerm(next);
      if (next === 'granted') {
        setLiveMsg(`${t('introPermsBrowserTitle')}: ${t('settingsAndroidPermGranted')}`);
      }
    } finally {
      setRequestingPerm(null);
    }
  };

  const handleTestNotification = async () => {
    if (testingNotification) return;
    setTestingNotification(true);
    setTestNotifFeedback(null);
    try {
      const res = await sendTestReminderNotification(false);
      setTestNotifFeedback({
        ok: res.ok,
        message: res.ok ? t('introPermsTestSent') : res.message || t('introPermsTestFailed'),
      });
    } catch {
      setTestNotifFeedback({ ok: false, message: t('introPermsTestFailed') });
    } finally {
      setTestingNotification(false);
    }
  };

  const remindersEnabled = settings?.remindersEnabled ?? true;
  const closeToTray = desktopSettings?.closeToTray ?? true;
  const startAtLogin = desktopSettings?.startAtLogin ?? false;

  const activeAccentEntry =
    ACCENT_OPTIONS.find((item) => item.id === accent) ?? ACCENT_OPTIONS[0]!;
  const [dateEx1, dateEx2] = dateHintExamples(language);

  const missingRequiredAndroidPerms =
    !androidPerms.notifications || !androidPerms.exactAlarms || !androidPerms.fullScreenIntent;

  const androidPermRows: Array<{
    kind: AndroidPermissionKind;
    testId: string;
    icon: typeof Bell;
    title: string;
    desc: string;
    granted: boolean;
    optional?: boolean;
  }> = [
    {
      kind: 'notifications',
      testId: 'intro-perm-notifications',
      icon: Bell,
      title: t('settingsAndroidPermNotificationsTitle'),
      desc: t('settingsAndroidPermNotificationsDesc'),
      granted: androidPerms.notifications,
    },
    {
      kind: 'exactAlarms',
      testId: 'intro-perm-exact-alarms',
      icon: AlarmClock,
      title: t('settingsAndroidPermExactAlarmsTitle'),
      desc: t('settingsAndroidPermExactAlarmsDesc'),
      granted: androidPerms.exactAlarms,
    },
    {
      kind: 'fullScreenIntent',
      testId: 'intro-perm-fullscreen',
      icon: BellRing,
      title: t('introPermsFullScreenTitle'),
      desc: t('introPermsFullScreenDesc'),
      granted: androidPerms.fullScreenIntent,
    },
    {
      kind: 'allFiles',
      testId: 'intro-perm-all-files',
      icon: Folder,
      title: t('settingsAndroidPermAllFilesTitle'),
      desc: t('settingsAndroidPermAllFilesDesc'),
      granted: androidPerms.allFiles,
      optional: true,
    },
  ];

  const stepMeta = (() => {
    switch (stepId) {
      case 'language':
        return { title: t('introLanguageTitle'), lead: t('introLanguageLead') };
      case 'look':
        return { title: t('introLookTitle'), lead: t('introLookLead') };
      case 'permissions':
        return {
          title: t('introPermsTitle'),
          lead: isAndroid
            ? t('introPermsLead')
            : isDesktop
              ? t('introPermsLeadDesktop')
              : t('introPermsLeadWeb'),
        };
      case 'notes':
        return { title: t('introNotebookTitle'), lead: t('introNotebookLead') };
    }
  })();

  const primaryCtaLabel = !isLastStep
    ? t('introNext')
    : introRerun && vaultPath
      ? t('introNotebookKeep')
      : isDesktop
        ? t('introStartWriting')
        : t('introChooseNotebook');

  return (
    <div
      ref={dialogRef}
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
            <div className="intro__brand">
              <img
                src={`${import.meta.env.BASE_URL}icons/icon-192.png`}
                alt=""
                width={24}
                height={24}
                className="intro__logo"
                aria-hidden="true"
              />
              <span className="intro__brand-name">Brulion</span>
            </div>
            <ol
              className="intro-stepper"
              aria-label={t('introStepperAria')}
              data-testid="intro-stepper"
            >
              {STEPS.map((id, idx) => {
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
              {t('introStepCount', { current: stepIndex + 1, total: STEPS.length })}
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
            ) : !isLastStep ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="intro-skip-btn"
                onClick={() => void finishIntroAndOpenStart('first-run')}
              >
                {t('introSkip')}
              </Button>
            ) : null}
          </header>

          <h1 id="intro-title" ref={titleRef} className="intro__title" tabIndex={-1}>
            {stepMeta.title}
          </h1>
          <p className="intro__lead">{stepMeta.lead}</p>

          <div className="intro__body" data-testid={`intro-step-${stepId}`}>
            {/* STEP 1: LANGUAGE */}
            {stepId === 'language' ? (
              <div className="intro-section">
                <div className="intro-section__label" id="intro-lang-label">
                  {t('introLanguageLabel')}
                </div>
                <div
                  className="sheet-list"
                  role="radiogroup"
                  aria-labelledby="intro-lang-label"
                >
                  {LANG_OPTIONS.map((opt, idx) => {
                    const selected = language === opt.code;
                    const translatedSub = t(opt.subKey);
                    const showSub = translatedSub !== opt.nativeName;
                    return (
                      <button
                        key={opt.code}
                        ref={(el) => {
                          langRefs.current[idx] = el;
                        }}
                        type="button"
                        role="radio"
                        aria-checked={selected}
                        tabIndex={selected ? 0 : -1}
                        className={`sheet-row sheet-row--interactive intro-lang-row ${selected ? 'sheet-row--active' : ''}`.trim()}
                        data-testid={`intro-lang-${opt.code}`}
                        onClick={() => void handleSelectLanguage(opt.code, opt.nativeName)}
                        onKeyDown={(e) => handleLanguageKeyDown(e, idx)}
                      >
                        <span className="intro-lang-row__names">
                          <span className="intro-lang-row__native">{opt.nativeName}</span>
                          {showSub ? (
                            <span className="intro-lang-row__sub">{translatedSub}</span>
                          ) : null}
                        </span>
                        {selected ? (
                          <Check size={16} className="intro-check-icon" aria-hidden="true" />
                        ) : null}
                      </button>
                    );
                  })}
                </div>

                <div className="intro-date-hint" data-testid="intro-date-hint">
                  <span className="intro-date-hint__label">{t('introDateHintLabel')}</span>
                  <div className="intro-date-hint__chips">
                    <Chip kind="reminder" icon={<AlarmClock size={12} aria-hidden="true" />}>
                      {dateEx1}
                    </Chip>
                    <Chip kind="reminder" icon={<AlarmClock size={12} aria-hidden="true" />}>
                      {dateEx2}
                    </Chip>
                  </div>
                </div>
              </div>
            ) : null}

            {/* STEP 2: LOOK */}
            {stepId === 'look' ? (
              <div className="intro-section">
                <div
                  className="intro-theme-grid"
                  role="radiogroup"
                  aria-label={t('settingsTheme')}
                >
                  {themeTiles.map((tile, idx) => {
                    const checked = activeThemeTile === tile.id;
                    return (
                      <button
                        key={tile.id}
                        ref={(el) => {
                          themeRefs.current[idx] = el;
                        }}
                        type="button"
                        role="radio"
                        aria-checked={checked}
                        tabIndex={checked ? 0 : -1}
                        className={`intro-theme-tile ${checked ? 'intro-theme-tile--selected' : ''}`.trim()}
                        data-testid={tile.testId}
                        onClick={() => selectThemeTile(tile.id)}
                        onKeyDown={(e) => handleThemeKeyDown(e, idx)}
                      >
                        <div className="intro-theme-tile__preview" aria-hidden="true">
                          {tile.id === 'system' ? (
                            <div className="intro-mini-split">
                              <div
                                className="intro-mini-ui intro-mini-ui--half"
                                data-surface-preview="graphite"
                              >
                                <span className="intro-mini-ui__rail" />
                                <span className="intro-mini-ui__content">
                                  <span className="intro-mini-ui__title" />
                                  <span className="intro-mini-ui__line" />
                                  <span className="intro-mini-ui__chip" />
                                </span>
                              </div>
                              <div
                                className="intro-mini-ui intro-mini-ui--half"
                                data-surface-preview="papier2"
                              >
                                <span className="intro-mini-ui__rail" />
                                <span className="intro-mini-ui__content">
                                  <span className="intro-mini-ui__title" />
                                  <span className="intro-mini-ui__line" />
                                  <span className="intro-mini-ui__chip" />
                                </span>
                              </div>
                            </div>
                          ) : (
                            <div
                              className="intro-mini-ui"
                              data-surface-preview={
                                tile.id === 'graphite'
                                  ? 'graphite'
                                  : tile.id === 'black'
                                    ? 'black'
                                    : 'papier2'
                              }
                            >
                              <span className="intro-mini-ui__rail">
                                <span className="intro-mini-ui__rail-dot" />
                              </span>
                              <span className="intro-mini-ui__content">
                                <span className="intro-mini-ui__title" />
                                <span className="intro-mini-ui__line-row">
                                  <span className="intro-mini-ui__margin-dot" />
                                  <span className="intro-mini-ui__line" />
                                </span>
                                <span className="intro-mini-ui__line intro-mini-ui__line--short" />
                                <span className="intro-mini-ui__chip" />
                              </span>
                            </div>
                          )}
                        </div>
                        <span className="intro-theme-tile__foot">
                          <span className="intro-theme-tile__titles">
                            <span className="intro-theme-tile__label">{tile.label}</span>
                            {tile.sub ? (
                              <span className="intro-theme-tile__sub">{tile.sub}</span>
                            ) : null}
                          </span>
                          {checked ? (
                            <Check size={14} className="intro-check-icon" aria-hidden="true" />
                          ) : null}
                        </span>
                      </button>
                    );
                  })}
                </div>

                <div className="sheet-list intro-look-rows">
                  <div className="sheet-row settings-row--stack-mobile">
                    <div>
                      <div className="settings-field-title">
                        {t('settingsAccent')}
                        <span className="intro-accent-current">
                          {' · '}
                          {t(activeAccentEntry.labelKey)}
                        </span>
                      </div>
                      <div className="settings-field-desc">{t('introAccentDesc')}</div>
                    </div>
                    <div
                      className="intro-accent-circles"
                      role="group"
                      aria-label={t('settingsAccent')}
                    >
                      {ACCENT_OPTIONS.map((item) => {
                        const active = accent === item.id;
                        const label = t(item.labelKey);
                        return (
                          <button
                            key={item.id}
                            type="button"
                            className={`intro-accent-btn ${active ? 'intro-accent-btn--active' : ''}`.trim()}
                            aria-pressed={active}
                            aria-label={label}
                            title={label}
                            data-accent={item.id}
                            data-testid={`intro-accent-${item.id}`}
                            onClick={() => void setAppearance({ accent: item.id })}
                          >
                            <span
                              className="intro-accent-btn__dot"
                              data-accent={item.id}
                              aria-hidden="true"
                            >
                              {active ? <Check size={13} aria-hidden="true" /> : null}
                            </span>
                            <span className="sr-only">{label}</span>
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  <div className="sheet-row settings-row--stack-mobile">
                    <div className="settings-field-title">{t('introTextSizeLabel')}</div>
                    <SegmentedControl<FontScaleOption>
                      role="radiogroup"
                      ariaLabel={t('introTextSizeLabel')}
                      testIdPrefix="intro-scale"
                      value={nearestScaleOption(interfaceScale)}
                      onChange={(val) => void setAppearance({ interfaceScale: Number(val) })}
                      options={[
                        { value: '90', label: t('introTextSizeSmall') },
                        { value: '100', label: t('introTextSizeNormal') },
                        { value: '115', label: t('introTextSizeLarge') },
                        { value: '125', label: t('introTextSizeLarger') },
                      ]}
                    />
                  </div>

                  <div className="sheet-row">
                    <div>
                      <div className="settings-field-title">{t('introReduceMotionLabel')}</div>
                      <div className="settings-field-desc">{t('introReduceMotionDesc')}</div>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={reduceMotion}
                      aria-label={t('introReduceMotionLabel')}
                      data-testid="intro-reduce-motion"
                      className={`b-switch ${reduceMotion ? 'b-switch--on' : ''}`.trim()}
                      onClick={() => void setAppearance({ reduceMotion: !reduceMotion })}
                    >
                      <span className="b-switch__track" aria-hidden="true">
                        <span className="b-switch__thumb" />
                      </span>
                    </button>
                  </div>
                </div>

                <div className="intro-preview" aria-hidden="true" data-testid="intro-preview">
                  <div className="intro-preview__title">{t('introPreviewTitle')}</div>
                  <p className="intro-preview__text">
                    <span className="intro-preview__margin-dot" />
                    <span>
                      {t('introPreviewText')
                        .split('[[')
                        .map((seg, i) => {
                          if (i === 0) return seg;
                          const [link, rest] = seg.split(']]');
                          return (
                            <span key={i}>
                              <span className="intro-preview__link">{link}</span>
                              {rest ?? ''}
                            </span>
                          );
                        })}
                    </span>
                  </p>
                  <div className="intro-preview__row">
                    <span className="intro-preview__check">
                      <Check size={10} />
                    </span>
                    <Chip kind="reminder" icon={<AlarmClock size={11} aria-hidden="true" />}>
                      17:30
                    </Chip>
                    <Chip kind="tag">#{t('introPreviewTag')}</Chip>
                  </div>
                </div>
              </div>
            ) : null}

            {/* STEP 3: PERMISSIONS & REMINDERS (Desktop, Android, Browser) */}
            {stepId === 'permissions' ? (
              <div className="intro-section">
                {isAndroid ? (
                  <div className="sheet-list">
                    {androidPermRows.map((perm) => {
                      const Icon = perm.icon;
                      return (
                        <div
                          key={perm.kind}
                          className="sheet-row settings-row--stack-mobile intro-perm-row"
                          data-testid={perm.testId}
                        >
                          <div className="intro-perm-row__lead">
                            <Icon
                              size={18}
                              className={
                                perm.granted ? 'intro-perm-icon intro-perm-icon--granted' : 'intro-perm-icon'
                              }
                              aria-hidden="true"
                            />
                            <div>
                              <div className="settings-field-title">{perm.title}</div>
                              <div className="settings-field-desc">{perm.desc}</div>
                            </div>
                          </div>
                          <div className="settings-perm-actions" aria-live="polite">
                            <Badge
                              kind={perm.granted ? 'success' : 'neutral'}
                              data-testid={`${perm.testId}-status`}
                            >
                              {perm.granted
                                ? t('settingsAndroidPermGranted')
                                : perm.optional
                                  ? t('introPermsOptional')
                                  : t('settingsAndroidPermActionNeeded')}
                            </Badge>
                            {!perm.granted ? (
                              <Button
                                type="button"
                                variant="secondary"
                                size="sm"
                                loading={requestingPerm === perm.kind}
                                data-testid={`${perm.testId}-grant-btn`}
                                onClick={() => void handleRequestAndroidPerm(perm.kind, perm.title)}
                              >
                                {t('settingsAndroidPermRequestBtn')}
                              </Button>
                            ) : null}
                          </div>
                        </div>
                      );
                    })}
                    {missingRequiredAndroidPerms ? (
                      <p className="intro__hint">{t('introPermsLaterHint')}</p>
                    ) : null}
                  </div>
                ) : null}

                {isWeb ? (
                  <div className="sheet-list">
                    {webNotifPerm === 'unsupported' ? (
                      <div className="intro-info-note" data-testid="intro-web-notif-unsupported">
                        <Info size={16} aria-hidden="true" />
                        <span>{t('introPermsBrowserUnsupported')}</span>
                      </div>
                    ) : (
                      <div
                        className="sheet-row settings-row--stack-mobile intro-perm-row"
                        data-testid="intro-perm-web-notifications"
                      >
                        <div className="intro-perm-row__lead">
                          <Bell
                            size={18}
                            className={
                              webNotifPerm === 'granted'
                                ? 'intro-perm-icon intro-perm-icon--granted'
                                : 'intro-perm-icon'
                            }
                            aria-hidden="true"
                          />
                          <div>
                            <div className="settings-field-title">{t('introPermsBrowserTitle')}</div>
                            <div className="settings-field-desc">{t('introPermsBrowserDesc')}</div>
                          </div>
                        </div>
                        <div className="settings-perm-actions" aria-live="polite">
                          <Badge kind={webNotifPerm === 'granted' ? 'success' : 'neutral'}>
                            {webNotifPerm === 'granted'
                              ? t('settingsAndroidPermGranted')
                              : t('settingsAndroidPermActionNeeded')}
                          </Badge>
                          {webNotifPerm !== 'granted' ? (
                            <Button
                              type="button"
                              variant="secondary"
                              size="sm"
                              loading={requestingPerm === 'web-notifications'}
                              data-testid="intro-perm-web-grant-btn"
                              onClick={() => void handleRequestWebNotif()}
                            >
                              {t('settingsAndroidPermRequestBtn')}
                            </Button>
                          ) : null}
                        </div>
                      </div>
                    )}
                  </div>
                ) : null}

                {isAndroid || isWeb ? <div className="sheet-divider intro-perms-divider" /> : null}

                <div className="sheet-list">
                  <div className="sheet-row">
                    <div className="intro-perm-row__lead">
                      <Bell size={18} className="intro-perm-icon" aria-hidden="true" />
                      <div>
                        <div className="settings-field-title">{t('introPermsRemindersTitle')}</div>
                        <div className="settings-field-desc">{t('introPermsRemindersDesc')}</div>
                      </div>
                    </div>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={remindersEnabled}
                      aria-label={t('introPermsRemindersTitle')}
                      data-testid="intro-reminders-switch"
                      className={`b-switch ${remindersEnabled ? 'b-switch--on' : ''}`.trim()}
                      onClick={() => void updateSettings({ remindersEnabled: !remindersEnabled })}
                    >
                      <span className="b-switch__track" aria-hidden="true">
                        <span className="b-switch__thumb" />
                      </span>
                    </button>
                  </div>

                  {isDesktop ? (
                    <>
                      <div className="sheet-row">
                        <div className="intro-perm-row__lead">
                          <Monitor size={18} className="intro-perm-icon" aria-hidden="true" />
                          <div>
                            <div className="settings-field-title">{t('introPermsTrayTitle')}</div>
                            <div className="settings-field-desc">{t('introPermsTrayDesc')}</div>
                          </div>
                        </div>
                        <button
                          type="button"
                          role="switch"
                          aria-checked={closeToTray}
                          aria-label={t('introPermsTrayTitle')}
                          data-testid="intro-tray-switch"
                          className={`b-switch ${closeToTray ? 'b-switch--on' : ''}`.trim()}
                          onClick={() => void saveDesktopSettings({ closeToTray: !closeToTray })}
                        >
                          <span className="b-switch__track" aria-hidden="true">
                            <span className="b-switch__thumb" />
                          </span>
                        </button>
                      </div>

                      <div className="sheet-row">
                        <div className="intro-perm-row__lead">
                          <Power size={18} className="intro-perm-icon" aria-hidden="true" />
                          <div>
                            <div className="settings-field-title">
                              {t('introPermsAutostartTitle')}
                            </div>
                            <div className="settings-field-desc">
                              {t('introPermsAutostartDesc')}
                            </div>
                          </div>
                        </div>
                        <button
                          type="button"
                          role="switch"
                          aria-checked={startAtLogin}
                          aria-label={t('introPermsAutostartTitle')}
                          data-testid="intro-autostart-switch"
                          className={`b-switch ${startAtLogin ? 'b-switch--on' : ''}`.trim()}
                          onClick={() => void saveDesktopSettings({ startAtLogin: !startAtLogin })}
                        >
                          <span className="b-switch__track" aria-hidden="true">
                            <span className="b-switch__thumb" />
                          </span>
                        </button>
                      </div>
                    </>
                  ) : null}

                  <div
                    className={`sheet-row settings-row--stack-mobile ${!remindersEnabled ? 'settings-system-group--disabled' : ''}`.trim()}
                  >
                    <div className="intro-perm-row__lead">
                      <BellRing size={18} className="intro-perm-icon" aria-hidden="true" />
                      <div>
                        <div className="settings-field-title">{t('introPermsTryTitle')}</div>
                        <div className="settings-field-desc">{t('introPermsTryDesc')}</div>
                      </div>
                    </div>
                    <div className="intro-test-action">
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={!remindersEnabled}
                        loading={testingNotification}
                        icon={<BellRing size={14} />}
                        data-testid="intro-test-notif-btn"
                        onClick={() => void handleTestNotification()}
                      >
                        {t('introPermsTestBtn')}
                      </Button>
                      {testNotifFeedback ? (
                        <span
                          className={`intro-test-feedback ${testNotifFeedback.ok ? '' : 'intro-test-feedback--err'}`.trim()}
                          role="status"
                          aria-live="polite"
                          data-testid="intro-test-notif-feedback"
                        >
                          {testNotifFeedback.message}
                        </span>
                      ) : null}
                    </div>
                  </div>
                </div>
              </div>
            ) : null}

            {/* STEP 4: NOTES (Outline vs Document + Default folder / Start screen / Nextcloud) */}
            {stepId === 'notes' ? (
              <div className="intro-section">
                <div
                  className="intro-style-grid"
                  role="radiogroup"
                  aria-label={t('introNotesStyleAria')}
                >
                  <button
                    ref={(el) => {
                      styleRefs.current[0] = el;
                    }}
                    type="button"
                    role="radio"
                    aria-checked={pendingNotebookStyle === 'outline'}
                    tabIndex={pendingNotebookStyle === 'outline' ? 0 : -1}
                    className={`intro-style-card ${pendingNotebookStyle === 'outline' ? 'intro-style-card--selected' : ''}`.trim()}
                    data-testid="intro-style-outline"
                    onClick={() => setPendingNotebookStyle('outline')}
                    onKeyDown={(e) => handleStyleKeyDown(e, 0)}
                  >
                    <div className="intro-style-preview" aria-hidden="true">
                      <div className="intro-style-preview__row">
                        <span className="intro-style-preview__chev">▾</span>
                        <span className="intro-style-preview__bullet" />
                        <span className="intro-style-preview__strong">
                          {t('introStylePreviewHeading')}
                        </span>
                      </div>
                      <div className="intro-style-preview__children">
                        <div className="intro-style-preview__row">
                          <span className="intro-style-preview__bullet intro-style-preview__bullet--sub" />
                          <span>{t('introStylePreviewBullet1')}</span>
                        </div>
                        <div className="intro-style-preview__row">
                          <span className="intro-style-preview__bullet intro-style-preview__bullet--sub" />
                          <span>{t('introStylePreviewBullet2')}</span>
                        </div>
                      </div>
                    </div>
                    <div className="intro-style-card__head">
                      <span className="settings-field-title">{t('introStyleOutlineTitle')}</span>
                      {pendingNotebookStyle === 'outline' ? (
                        <Check size={15} className="intro-check-icon" aria-hidden="true" />
                      ) : null}
                    </div>
                    <p className="settings-field-desc">{t('introStyleOutlineDesc')}</p>
                  </button>

                  <button
                    ref={(el) => {
                      styleRefs.current[1] = el;
                    }}
                    type="button"
                    role="radio"
                    aria-checked={pendingNotebookStyle === 'document'}
                    tabIndex={pendingNotebookStyle === 'document' ? 0 : -1}
                    className={`intro-style-card ${pendingNotebookStyle === 'document' ? 'intro-style-card--selected' : ''}`.trim()}
                    data-testid="intro-style-document"
                    onClick={() => setPendingNotebookStyle('document')}
                    onKeyDown={(e) => handleStyleKeyDown(e, 1)}
                  >
                    <div className="intro-style-preview intro-style-preview--doc" aria-hidden="true">
                      <div className="intro-style-preview__heading">
                        {t('introStylePreviewHeading')}
                      </div>
                      <div className="intro-style-preview__para">{t('introStylePreviewPara')}</div>
                    </div>
                    <div className="intro-style-card__head">
                      <span className="settings-field-title">{t('introStyleDocumentTitle')}</span>
                      {pendingNotebookStyle === 'document' ? (
                        <Check size={15} className="intro-check-icon" aria-hidden="true" />
                      ) : null}
                    </div>
                    <p className="settings-field-desc">{t('introStyleDocumentDesc')}</p>
                  </button>
                </div>

                {isDesktop ? (
                  <div className="sheet-list intro-notes-rows">
                    <div className="sheet-row settings-row--stack-mobile">
                      <div className="intro-perm-row__lead">
                        <Folder size={18} className="intro-perm-icon" aria-hidden="true" />
                        <div className="intro-folder-meta">
                          <div className="settings-field-title">{t('introFolderTitle')}</div>
                          <div
                            className="intro-folder-path voice-meta"
                            title={startFolder}
                            data-testid="intro-notebook-folder"
                          >
                            {shortenHomePath(startFolder)}
                          </div>
                        </div>
                      </div>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        icon={<FolderOpen size={14} />}
                        data-testid="intro-choose-another-btn"
                        onClick={() => void finishIntroAndOpenStart('after-intro')}
                      >
                        {t('introFolderChooseAnother')}
                      </Button>
                    </div>

                    <div className="sheet-row settings-row--stack-mobile">
                      <div className="intro-perm-row__lead">
                        <Cloud size={18} className="intro-perm-icon" aria-hidden="true" />
                        <div className="settings-field-title">{t('introNextcloudPrompt')}</div>
                      </div>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        icon={<Cloud size={14} />}
                        data-testid="intro-connect-nextcloud-btn"
                        onClick={() => void handleConnectNextcloud()}
                      >
                        {t('introNextcloudBtn')}
                      </Button>
                    </div>
                  </div>
                ) : null}

                {actionError ? (
                  <div className="intro__error" role="alert">
                    <AlertCircle size={14} aria-hidden="true" />
                    <span>{actionError}</span>
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>

          <footer className="intro__footer">
            {stepIndex > 0 ? (
              <Button
                type="button"
                variant="ghost"
                icon={<ArrowLeft size={15} />}
                data-testid="intro-back-btn"
                aria-label={t('back')}
                onClick={goBack}
              >
                <span className="intro-back-label">{t('back')}</span>
              </Button>
            ) : null}
            <span className="intro__footer-spacer" />
            <Button
              type="button"
              variant="primary"
              loading={busyAction === 'start'}
              data-testid="intro-next-btn"
              onClick={goNext}
            >
              <span className="intro-primary-cta">
                <span>{primaryCtaLabel}</span>
                <ArrowRight size={15} aria-hidden="true" />
                {isDesktop ? (
                  <Kbd className="intro-primary-kbd">Ctrl ↵</Kbd>
                ) : null}
              </span>
            </Button>
          </footer>

          <span className="sr-only" role="status" aria-live="polite" data-testid="intro-live">
            {liveMsg}
          </span>
        </div>
      </div>
    </div>
  );
}
