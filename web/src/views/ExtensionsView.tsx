import {
  Clock,
  Cpu,
  Download,
  FilePlus2,
  Globe,
  Layers,
  RotateCcw,
  Settings2,
  ShieldAlert,
  ShieldCheck,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import {
  Badge,
  BrulionIcon,
  Button,
  Chip,
  EmptyState,
  SegmentedControl,
  Spinner,
} from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  extVmBloodScratchReset,
  extVmBloodStatus,
  extVmDispatchAction,
  extVmEvalConsole,
  extVmExercisesSearch,
  extVmExportEphemeral,
  extVmList,
  extVmRejectEphemeral,
  extVmRenderView,
  extVmRunCommand,
  extVmUnloadLive,
  isTauriRuntime,
  type BloodToolchainStatusDto,
  type ExerciseItemDto,
  type ExerciseMuscleGroupDto,
  type ExtConsoleResultDto,
  type ExtensionRuntimeDto,
  type ExtViewResultDto,
  type ExtVmListDto,
  type PendingEphemeralApprovalDto,
} from '@/rpc';
import { isLuauOfNotebook } from '@/shell/destinations';
import { ExtensionViewRenderer } from '@/shell/ExtensionViewRenderer';
import { extensionToastTone, useAppStore, whileExtensionWorks } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { bareVmCommandId } from './extensionCommandId';
import { PluginProfilePanel } from './PluginProfilePanel';
import '@/styles/views/ExtensionsView.css';

/** Why the reactions of an extension were stopped on this device (`reactionsStopped`). */
const REACTIONS_STOPPED: Partial<
  Record<
    string,
    'extReactionsStoppedWrites' | 'extReactionsStoppedModel' | 'extReactionsStoppedAnswers'
  >
> = {
  writes: 'extReactionsStoppedWrites',
  model: 'extReactionsStoppedModel',
  answers: 'extReactionsStoppedAnswers',
};

type ExtensionFilter = 'all' | 'enabled' | 'builtIn';
type ExtensionsSectionTab = 'installed' | 'profile' | 'live' | 'console';

interface ConsoleHistoryEntry {
  id: string;
  code: string;
  target: string;
  result: ExtConsoleResultDto;
}

/** The search word of the console's example snippet, in the interface language. */
const CONSOLE_SEARCH_WORDS: Record<string, string> = {
  en: 'workout',
  pl: 'trening',
  de: 'training',
};

export function consoleSnippets(language: string): Array<{ label: string; code: string }> {
  const word = CONSOLE_SEARCH_WORDS[language] ?? CONSOLE_SEARCH_WORDS.en!;
  return [
    { label: 'brulion.today()', code: 'brulion.today()' },
    { label: 'brulion.pages()', code: 'brulion.pages()' },
    { label: 'brulion.read("…")', code: 'brulion.read(brulion.today())' },
    { label: `brulion.search("${word}")`, code: `brulion.search("${word}", 5)` },
  ];
}

const BUILTIN_VM_ID_ALIASES: Record<string, string> = {
  'ext-gym': 'silownia',
  'ext-habits': 'nawyki',
  'ext-flashcards': 'fiszki',
  'ext-assistant': 'asystent',
};

/** Known identifiers of the built-in Gym / workout tracker plugin (`silownia`). */
const GYM_EXTENSION_IDS = ['silownia', 'ext-gym', 'gym'];
const GYM_VM_ID = 'silownia';
/** The Gym plugin's own command the quick-log button runs (`plugins/silownia`: "start a workout"). */
const GYM_QUICK_VM_COMMAND = 'start';

function isGymExtension(ext: { id: string; name: string }): boolean {
  if (GYM_EXTENSION_IDS.includes(ext.id)) return true;
  return /^(siłownia|silownia|gym)$/i.test(ext.name.trim());
}

export function ExtensionsView() {
  const { t, tp } = useI18n();
  const extensions = useAppStore((s) => s.extensions);
  const extensionsRevision = useAppStore((s) => s.extensionsRevision);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const toggleExtension = useAppStore((s) => s.toggleExtension);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const language = useAppStore((s) => s.language);
  const platform = useAppStore((s) => s.platform);
  // The browser build ships Gym as a built-in WebAssembly plugin (same as desktop/Android).
  const isWebPlatform = platform === 'web';
  const isAndroidPlatform = platform === 'android';
  const dark = useAppStore((s) => s.dark);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const preferredExtensionId = useAppStore((s) => s.preferredExtensionId);
  const clearPreferredExtensionId = useAppStore((s) => s.clearPreferredExtensionId);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const setRestrictedMode = useAppStore((s) => s.setRestrictedMode);
  const client = useAppStore((s) => s.client);
  const desktopSettings = useAppStore((s) => s.desktopSettings);
  const openExtensionApproval = useAppStore((s) => s.openExtensionApproval);
  const openEphemeralPluginApproval = useAppStore((s) => s.openEphemeralPluginApproval);
  const openExtensionSettings = useAppStore((s) => s.openExtensionSettings);
  const openExtensionQuestion = useAppStore((s) => s.openExtensionQuestion);

  const [sectionTab, setSectionTab] = useState<ExtensionsSectionTab>('installed');
  const [filter, setFilter] = useState<ExtensionFilter>('all');

  // Native WASM VM runtime state
  const [vmList, setVmList] = useState<ExtVmListDto | null>(null);
  const [vmLoading, setVmLoading] = useState(false);

  // Live View state
  const [activeExtId, setActiveExtId] = useState<string>('');
  const [activeViewId, setActiveViewId] = useState<string>('');
  const [liveView, setLiveView] = useState<ExtViewResultDto | null>(null);
  const [liveBusy, setLiveBusy] = useState(false);
  const [logsExpanded, setLogsExpanded] = useState(false);

  // Exercise Encyclopedia drawer (Gym Log offline catalog)
  const [exercisesOpen, setExercisesOpen] = useState(false);
  const [exerciseQuery, setExerciseQuery] = useState('');
  const [exerciseMuscle, setExerciseMuscle] = useState('');
  const [exerciseMuscles, setExerciseMuscles] = useState<ExerciseMuscleGroupDto[]>([]);
  const [exerciseItems, setExerciseItems] = useState<ExerciseItemDto[]>([]);
  const [exerciseTotal, setExerciseTotal] = useState(0);
  const [exerciseLoading, setExerciseLoading] = useState(false);
  const [expandedExerciseId, setExpandedExerciseId] = useState<string | null>(null);

  // Blood Scratch / REPL state
  const [consoleTarget, setConsoleTarget] = useState('');
  const [consoleCode, setConsoleCode] = useState('brulion.today()');
  const [consoleAllowWrite, setConsoleAllowWrite] = useState(false);
  const [consoleBusy, setConsoleBusy] = useState(false);
  const [consoleResetting, setConsoleResetting] = useState(false);
  const [consoleHistory, setConsoleHistory] = useState<ConsoleHistoryEntry[]>([]);
  const [bloodStatus, setBloodStatus] = useState<BloodToolchainStatusDto | null>(null);

  // Ephemeral plugin action busy flags
  const [exportingLiveId, setExportingLiveId] = useState<string | null>(null);
  const [rejectingPendingId, setRejectingPendingId] = useState<string | null>(null);

  // Gym quick access (direct launch from Command Palette / quick card)
  const gymCardRef = useRef<HTMLElement | null>(null);
  const [gymFocused, setGymFocused] = useState(false);
  const [pendingGymLaunch, setPendingGymLaunch] = useState(false);

  const isNative = isTauriRuntime();
  const sandboxAvailable = Boolean(!isNative && client);
  const vmAvailable = Boolean((isNative && vmList?.available) || sandboxAvailable);

  const mountedRef = useRef(true);
  const vmRequests = useLatestWins();
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  // The native VM is asked again when an extension was switched or approved, and after every
  // `extensions.changed` — code changed, or an extension loaded with `app load` or taken out.
  // Its answer brings that event only when it told the shell something new, so this ends.
  const extensionsSignature = useMemo(
    () =>
      extensions
        .map((ext) => `${ext.id}:${ext.enabled ? 1 : 0}:${ext.trusted ? 1 : 0}`)
        .join('|'),
    [extensions],
  );

  const buildSandboxVmList = useCallback((): ExtVmListDto => {
    const mapped: ExtensionRuntimeDto[] = extensions.map((ext) => {
      const vmId = BUILTIN_VM_ID_ALIASES[ext.id] ?? ext.id;
      const resolvedViews =
        ext.views && ext.views.length > 0
          ? ext.views.map((v) => ({ id: v.id, title: v.title }))
          : isLuauOfNotebook(ext.id)
            ? [] // (its code does not run in the browser)
            : [{ id: 'main', title: ext.name }];
      return {
        id: vmId,
        name: ext.name,
        description: ext.description,
        builtin: ext.builtIn,
        enabled: ext.enabled,
        permissions: ['read'],
        commands: ext.commands.map((c) => ({ id: c.id, label: c.title, title: c.title })),
        views: resolvedViews,
        errors: [],
      };
    });
    return {
      available: true,
      vmVersion: 'WASM Sandbox',
      extensions: mapped,
      activeVaultPath: vaultPath,
    };
  }, [extensions, vaultPath]);

  const refreshVmList = useCallback(async () => {
    if (!isTauriRuntime()) {
      setVmList(buildSandboxVmList());
      setVmLoading(false);
      return;
    }
    const ticket = vmRequests.begin();
    setVmLoading(true);
    try {
      const res = await extVmList(language);
      if (mountedRef.current && ticket.isCurrent()) {
        setVmList(res);
      }
    } catch (err) {
      if (mountedRef.current && ticket.isCurrent()) {
        pushToast({
          id: `ext-vm-list-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      }
    } finally {
      if (mountedRef.current && ticket.isCurrent()) {
        setVmLoading(false);
      }
    }
  }, [buildSandboxVmList, language, pushToast, vmRequests]);

  useEffect(() => {
    if (!isTauriRuntime()) {
      setVmList(buildSandboxVmList());
      setVmLoading(false);
    }
  }, [buildSandboxVmList]);

  useEffect(() => {
    // (Locked, the VM answers nothing: the list stays, and is asked for after the unlock.)
    if (!isTauriRuntime() || locked) return;
    const ticket = vmRequests.begin();
    setVmLoading(true);
    void extVmList(language)
      .then((res) => {
        if (mountedRef.current && ticket.isCurrent()) {
          setVmList(res);
        }
      })
      .catch((err) => {
        if (mountedRef.current && ticket.isCurrent()) {
          pushToast({
            id: `ext-vm-list-err-${Date.now()}`,
            message: err instanceof Error ? err.message : String(err),
            tone: 'danger',
          });
        }
      })
      .finally(() => {
        if (mountedRef.current && ticket.isCurrent()) {
          setVmLoading(false);
        }
      });
  }, [
    extensionsRevision,
    extensionsSignature,
    language,
    locked,
    pushToast,
    vaultPath,
    vmRequests,
  ]);

  const vmById = useMemo(() => {
    const map = new Map<string, ExtensionRuntimeDto>();
    for (const ext of vmList?.extensions ?? []) {
      map.set(ext.id, ext);
    }
    return map;
  }, [vmList]);

  const liveCapableExtensions = useMemo(() => {
    return (vmList?.extensions ?? []).filter((ext) => ext.enabled && ext.views.length > 0);
  }, [vmList]);

  const consoleEnabledExtensions = useMemo(() => {
    return (vmList?.extensions ?? []).filter((ext) => ext.enabled);
  }, [vmList]);

  const resolvePageIdByTitle = useCallback(
    (titleOrId: string): string => {
      const needle = titleOrId.trim().toLowerCase();
      if (!needle || !tree) return titleOrId;
      for (const folder of tree.folders) {
        for (const page of folder.pages) {
          if (
            page.id.toLowerCase() === needle ||
            page.title.toLowerCase() === needle
          ) {
            return page.id;
          }
        }
      }
      return titleOrId;
    },
    [tree],
  );

  const handleOpenPageTitle = useCallback(
    (pageTitle: string) => {
      const targetId = resolvePageIdByTitle(pageTitle);
      void openPage(targetId);
    },
    [openPage, resolvePageIdByTitle],
  );

  const loadLiveView = useCallback(
    async (extensionId: string, viewId?: string, params?: Record<string, unknown>) => {
      if (!extensionId) return;
      if (!isTauriRuntime()) {
        if (!client) return;
        setLiveBusy(true);
        try {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId,
            ...(viewId ? { viewId } : {}),
            ...(params ? { payload: params } : {}),
          });
          setActiveExtId(res.extensionId);
          setActiveViewId(res.viewId);
          setLiveView({
            extensionId: res.extensionId,
            viewId: res.viewId,
            title: res.title,
            root: res.root as ExtViewResultDto['root'],
            logs: res.logs,
            elapsedMs: res.durationMs,
            ...(res.error ? { error: res.error } : {}),
          });
          if (res.question) {
            openExtensionQuestion(res.question);
          }
        } catch (err) {
          pushToast({
            id: `ext-sb-view-err-${Date.now()}`,
            message: err instanceof Error ? err.message : String(err),
            tone: 'danger',
          });
        } finally {
          setLiveBusy(false);
        }
        return;
      }
      setLiveBusy(true);
      try {
        const res = await extVmRenderView({
          extensionId,
          viewId,
          locale: language,
          theme: dark ? 'dark' : 'light',
          params,
        });
        setActiveExtId(res.extensionId);
        setActiveViewId(res.viewId);
        setLiveView(res);
      } catch (err) {
        pushToast({
          id: `ext-vm-view-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setLiveBusy(false);
      }
    },
    [client, dark, language, openExtensionQuestion, pushToast],
  );

  const openExtensionLiveView = useCallback(
    (extensionId: string, viewId?: string) => {
      if (vmById.get(extensionId)?.enabled === false) return;
      setActiveExtId(extensionId);
      if (viewId) {
        setActiveViewId(viewId);
      }
      setSectionTab('live');
      void loadLiveView(extensionId, viewId);
    },
    [loadLiveView, vmById],
  );

  // Drop active Live View state if its extension is turned off.
  useEffect(() => {
    if (!vmList) return;
    if (activeExtId && !liveCapableExtensions.some((ext) => ext.id === activeExtId)) {
      setActiveExtId('');
      setActiveViewId('');
      setLiveView(null);
    }
  }, [activeExtId, liveCapableExtensions, vmList]);

  // Reset Console target to generic sandbox if the targeted extension is turned off.
  useEffect(() => {
    if (!vmList) return;
    if (consoleTarget && !consoleEnabledExtensions.some((ext) => ext.id === consoleTarget)) {
      setConsoleTarget('');
    }
  }, [consoleEnabledExtensions, consoleTarget, vmList]);

  // Auto-select first live-capable extension when user switches directly to Live View tab.
  useEffect(() => {
    if (sectionTab !== 'live' || !vmAvailable) return;
    if (
      activeExtId &&
      liveView?.extensionId === activeExtId &&
      liveCapableExtensions.some((ext) => ext.id === activeExtId)
    ) {
      return;
    }
    const initial =
      liveCapableExtensions.find((ext) => ext.id === activeExtId) ?? liveCapableExtensions[0];
    if (initial) {
      void loadLiveView(initial.id, activeViewId || initial.views[0]?.id);
    }
  }, [activeExtId, activeViewId, liveCapableExtensions, liveView?.extensionId, loadLiveView, sectionTab, vmAvailable]);

  // Fetch offline Exercise Encyclopedia matches whenever drawer is open or filters change.
  useEffect(() => {
    if (!exercisesOpen || !isTauriRuntime()) return;
    let cancelled = false;
    setExerciseLoading(true);
    void extVmExercisesSearch({
      query: exerciseQuery,
      muscleGroup: exerciseMuscle || undefined,
      locale: language,
      limit: 30,
    })
      .then((res) => {
        if (cancelled) return;
        setExerciseTotal(res.total);
        setExerciseItems(res.items);
        if (res.muscles.length > 0) {
          setExerciseMuscles(res.muscles);
        }
      })
      .catch((err) => {
        if (cancelled) return;
        pushToast({
          id: `ext-ex-search-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      })
      .finally(() => {
        if (!cancelled) setExerciseLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [exerciseMuscle, exerciseQuery, exercisesOpen, language, pushToast]);

  const handleLiveAction = useCallback(
    async (
      actionId: string,
      payload?: Record<string, unknown>,
      formState?: Record<string, unknown>,
    ) => {
      if (!activeExtId) return;
      if (!isTauriRuntime()) {
        if (!client) return;
        setLiveBusy(true);
        try {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId: activeExtId,
            ...(activeViewId ? { viewId: activeViewId } : {}),
            action: actionId,
            payload: { ...payload, ...formState },
          });
          setActiveExtId(res.extensionId);
          setActiveViewId(res.viewId);
          setLiveView({
            extensionId: res.extensionId,
            viewId: res.viewId,
            title: res.title,
            root: res.root as ExtViewResultDto['root'],
            logs: res.logs,
            elapsedMs: res.durationMs,
            ...(res.error ? { error: res.error } : {}),
          });
          if (res.error) {
            pushToast({
              id: `ext-sb-err-${Date.now()}`,
              message: t('extensionsLiveActionError', { error: res.error }),
              tone: 'danger',
            });
          } else if (res.question) {
            openExtensionQuestion(res.question);
          } else if (res.message) {
            pushToast({ id: `ext-sb-${Date.now()}`, message: res.message, tone: 'success' });
          }
        } catch (err) {
          pushToast({
            id: `ext-sb-act-err-${Date.now()}`,
            message: err instanceof Error ? err.message : String(err),
            tone: 'danger',
          });
        } finally {
          setLiveBusy(false);
        }
        return;
      }
      setLiveBusy(true);
      try {
        const res = await extVmDispatchAction({
          extensionId: activeExtId,
          viewId: activeViewId || undefined,
          actionId,
          payload,
          formState,
        });
        setLiveView(res.view);
        setActiveViewId(res.view.viewId);
        if (res.mutatedPaths.length > 0) {
          void refreshCoreData();
        }
        if (res.error) {
          pushToast({
            id: `ext-act-err-${Date.now()}`,
            message: t('extensionsLiveActionError', { error: res.error }),
            tone: 'danger',
          });
        } else if (res.question) {
          openExtensionQuestion(res.question, {
            nativeVm: true,
            isWasm: Boolean(res.question.isWasm),
            onResolved: () => {
              void loadLiveView(activeExtId, activeViewId || undefined);
              void refreshCoreData();
            },
          });
        } else if (res.toast) {
          pushToast({
            id: `ext-act-ok-${Date.now()}`,
            message: res.toast,
            tone:
              res.toastTone === 'success'
                ? 'success'
                : res.toastTone === 'warning'
                  ? 'warning'
                  : res.toastTone === 'error' || res.toastTone === 'danger'
                    ? 'danger'
                    : 'neutral',
            ...(res.openPage
              ? {
                  actionLabel: res.openPage,
                  onAction: () => handleOpenPageTitle(res.openPage!),
                }
              : {}),
          });
        } else if (res.mutatedPaths.length > 0) {
          pushToast({
            id: `ext-act-mut-${Date.now()}`,
            message: t('extensionsLiveMutatedToast', {
              paths: res.mutatedPaths.join(', '),
            }),
            tone: 'success',
          });
        }
      } catch (err) {
        pushToast({
          id: `ext-vm-act-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setLiveBusy(false);
      }
    },
    [
      activeExtId,
      activeViewId,
      client,
      handleOpenPageTitle,
      loadLiveView,
      openExtensionQuestion,
      pushToast,
      refreshCoreData,
      t,
    ],
  );

  const handleRunVmCommand = useCallback(
    async (extensionId: string, commandId: string, fallbackTitle?: string) => {
      const resolvedVmId = vmById.has(extensionId)
        ? extensionId
        : (BUILTIN_VM_ID_ALIASES[extensionId] ?? extensionId);
      try {
        if (!isTauriRuntime() || !vmById.has(resolvedVmId)) {
          await runExtensionCommand(extensionId, commandId);
          return;
        }
        const res = await whileExtensionWorks(
          useAppStore.getState,
          vmById.get(resolvedVmId)?.name ?? extensionId,
          () =>
            extVmRunCommand({
              extensionId: resolvedVmId,
              commandId: bareVmCommandId(resolvedVmId, commandId),
            }),
        );
        if (res.mutatedPaths.length > 0) {
          void refreshCoreData();
        }
        if (!res.ok && res.error) {
          pushToast({
            id: `ext-cmd-err-${Date.now()}`,
            message: res.error,
            tone: 'danger',
          });
        } else if (res.question) {
          openExtensionQuestion(res.question, {
            nativeVm: true,
            isWasm: Boolean(res.question.isWasm),
            onResolved: () => {
              if (sectionTab === 'live' && activeExtId === resolvedVmId) {
                void loadLiveView(resolvedVmId, activeViewId || undefined);
              }
              void refreshCoreData();
            },
          });
          return;
        } else {
          const message =
            res.toast ||
            (res.output && res.output !== 'nil'
              ? res.output
              : t('extensionsLiveCommandOk', { name: fallbackTitle || commandId }));
          pushToast({
            id: `ext-cmd-ok-${Date.now()}`,
            message,
            tone: res.toastTone ? extensionToastTone(res.toastTone, true) : 'success',
          });
        }
        if (sectionTab === 'live' && activeExtId === resolvedVmId) {
          void loadLiveView(resolvedVmId, activeViewId || undefined);
        }
      } catch (err) {
        pushToast({
          id: `ext-cmd-fail-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      }
    },
    [
      activeExtId,
      activeViewId,
      loadLiveView,
      openExtensionQuestion,
      pushToast,
      refreshCoreData,
      runExtensionCommand,
      sectionTab,
      t,
      vmById,
    ],
  );

  const handleExerciseQuickAction = useCallback(
    async (actionId: 'addToToday' | 'createPage', exerciseId: string) => {
      if (!isTauriRuntime()) return;
      setLiveBusy(true);
      try {
        const res = await extVmDispatchAction({
          extensionId: 'silownia',
          viewId: 'catalog',
          actionId,
          payload: { id: exerciseId },
        });
        if (res.mutatedPaths.length > 0) {
          void refreshCoreData();
        }
        if (res.question) {
          openExtensionQuestion(res.question, {
            nativeVm: true,
            isWasm: Boolean(res.question.isWasm),
            onResolved: () => {
              if (activeExtId === 'silownia') {
                void loadLiveView('silownia', activeViewId || 'today');
              }
              void refreshCoreData();
            },
          });
          return;
        }
        if (res.toast) {
          pushToast({
            id: `ext-ex-${Date.now()}`,
            message: res.toast,
            tone: res.ok ? 'success' : 'warning',
            ...(res.openPage
              ? {
                  actionLabel: res.openPage,
                  onAction: () => handleOpenPageTitle(res.openPage!),
                }
              : {}),
          });
        }
        if (activeExtId === 'silownia') {
          void loadLiveView('silownia', activeViewId || 'today');
        }
      } catch (err) {
        pushToast({
          id: `ext-ex-act-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setLiveBusy(false);
      }
    },
    [
      activeExtId,
      activeViewId,
      handleOpenPageTitle,
      loadLiveView,
      openExtensionQuestion,
      pushToast,
      refreshCoreData,
    ],
  );

  const refreshBloodStatus = useCallback(async () => {
    const status = await extVmBloodStatus();
    if (mountedRef.current) {
      setBloodStatus(status);
    }
  }, []);

  useEffect(() => {
    if (sectionTab !== 'console' || locked) return;
    void refreshBloodStatus();
  }, [sectionTab, locked, desktopSettings?.bloodToolchainPath, refreshBloodStatus]);

  const handleConsoleRun = useCallback(async () => {
    const trimmed = consoleCode.trim();
    if (!trimmed || consoleBusy) return;
    if (!isTauriRuntime()) {
      if (!client) return;
      setConsoleBusy(true);
      try {
        const res = await client.call('extensions.sandboxEvalConsole', {
          code: trimmed,
          ...(consoleTarget ? { extensionId: consoleTarget } : {}),
        });
        const unavailable = Boolean(res.error?.includes('blood_toolchain_unavailable'));
        const mapped: ExtConsoleResultDto = {
          ok: res.ok,
          status: res.ok ? 'ok' : unavailable ? 'blood_toolchain_unavailable' : 'error',
          output: res.output,
          value: res.output,
          logs: res.logs,
          elapsedMs: res.durationMs,
          mutatedPaths: res.mutatedPaths,
          ...(res.error ? { error: res.error } : {}),
        };
        setConsoleHistory((prev) => [
          {
            id: `eval-${Date.now()}-${prev.length}`,
            code: trimmed,
            target: consoleTarget || '*sandbox*',
            result: mapped,
          },
          ...prev,
        ]);
      } catch (err) {
        pushToast({
          id: `ext-console-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setConsoleBusy(false);
      }
      return;
    }
    setConsoleBusy(true);
    try {
      const result = await extVmEvalConsole(
        trimmed,
        consoleTarget || undefined,
        consoleAllowWrite,
      );
      setConsoleHistory((prev) => [
        {
          id: `eval-${Date.now()}-${prev.length}`,
          code: trimmed,
          target: consoleTarget || '*console*',
          result,
        },
        ...prev,
      ]);
      if (result.mutatedPaths.length > 0) {
        void refreshCoreData();
      }
    } catch (err) {
      pushToast({
        id: `ext-console-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setConsoleBusy(false);
    }
  }, [client, consoleAllowWrite, consoleBusy, consoleCode, consoleTarget, pushToast, refreshCoreData]);

  const handleConsoleReset = useCallback(async () => {
    if (consoleResetting) return;
    setConsoleResetting(true);
    try {
      if (isTauriRuntime()) {
        await extVmBloodScratchReset();
      }
      setConsoleHistory([]);
      pushToast({
        id: `blood-scratch-reset-${Date.now()}`,
        message: t('bloodScratchResetDone'),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({
        id: `blood-scratch-reset-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setConsoleResetting(false);
    }
  }, [consoleResetting, pushToast, t]);

  const handleConsoleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void handleConsoleRun();
    }
  };

  const pendingEphemeral = useMemo(
    () => vmList?.pendingEphemeral ?? [],
    [vmList?.pendingEphemeral],
  );

  // Merge RPC extensions list with any extra vault or ephemeral extensions discovered by the WASM VM.
  const mergedInstalled = useMemo(() => {
    const rpcIds = new Set(extensions.map((ext) => ext.id));
    const extras = (vmList?.extensions ?? [])
      .filter((vmExt) => !rpcIds.has(vmExt.id) && !vmExt.builtin)
      .map((vmExt) => ({
        id: vmExt.id,
        name: vmExt.name,
        description:
          vmExt.live === undefined && !vmExt.ephemeral
            ? vmExt.description
            : t('extensionsLiveDesc'),
        enabled: vmExt.enabled,
        builtIn: false,
        trusted: false,
        loadedForRun: vmExt.live !== undefined || Boolean(vmExt.ephemeral),
        commands: vmExt.commands.map((c) => ({ id: c.id, title: c.label })),
      }));
    return [...extensions, ...extras];
  }, [extensions, t, vmList]);

  const enabledCount = mergedInstalled.filter((ext) => ext.enabled).length;
  const visible = mergedInstalled.filter((ext) => {
    if (filter === 'enabled') return ext.enabled;
    if (filter === 'builtIn') return ext.builtIn;
    return true;
  });

  const activeVmExt = vmById.get(activeExtId);

  const removeLive = async (id: string, name: string) => {
    try {
      await extVmUnloadLive(id);
      await refreshVmList();
      pushToast({
        id: `ext-live-removed-${Date.now()}`,
        message: t('extensionsLiveRemoved', { name }),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({
        id: `ext-live-remove-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const exportLive = async (id: string) => {
    if (exportingLiveId) return;
    setExportingLiveId(id);
    try {
      const res = await extVmExportEphemeral(id);
      if (!res.ok) {
        pushToast({
          id: `ext-live-export-err-${Date.now()}`,
          message: t('extensionsLiveExportFailed', { message: res.error || 'error' }),
          tone: 'danger',
        });
        return;
      }
      await refreshCoreData();
      await refreshVmList();
      pushToast({
        id: `ext-live-exported-${Date.now()}`,
        message: t('extensionsLiveExportedToast', { path: res.path }),
        tone: 'success',
        ...(res.path
          ? {
              actionLabel: res.path,
              onAction: () => handleOpenPageTitle(res.path),
            }
          : {}),
      });
    } catch (err) {
      pushToast({
        id: `ext-live-export-err-${Date.now()}`,
        message: t('extensionsLiveExportFailed', {
          message: err instanceof Error ? err.message : String(err),
        }),
        tone: 'danger',
      });
    } finally {
      setExportingLiveId(null);
    }
  };

  const rejectPendingEphemeral = async (pending: PendingEphemeralApprovalDto) => {
    if (rejectingPendingId) return;
    setRejectingPendingId(pending.id);
    try {
      await extVmRejectEphemeral(pending.id);
      await refreshVmList();
      pushToast({
        id: `ext-ephemeral-rejected-${Date.now()}`,
        message: t('extEphemeralRejectedToast', { name: pending.title || pending.id }),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({
        id: `ext-ephemeral-reject-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setRejectingPendingId(null);
    }
  };

  // Restricted mode keeps the commands, views and items of notebook extensions out of the palette
  // and the menus, approved ones too: said here, or an approval would seem to do nothing.
  const restrictedHides =
    restrictedMode && mergedInstalled.some((ext) => !ext.builtIn && ext.enabled);

  const gymExtension = useMemo(
    () => mergedInstalled.find((ext) => isGymExtension(ext)) ?? null,
    [mergedInstalled],
  );
  const gymVmExt = useMemo(
    () =>
      vmById.get(GYM_VM_ID) ??
      (vmList?.extensions ?? []).find((ext) => isGymExtension(ext)) ??
      null,
    [vmById, vmList],
  );
  const gymLiveViewId = gymVmExt?.views[0]?.id;
  const gymCanLaunchLive = Boolean(
    isNative && vmAvailable && gymVmExt && gymLiveViewId && (gymExtension?.enabled ?? gymVmExt.enabled),
  );
  // The plugin's own "start a workout", as the VM or (in the browser) the shell lists it.
  const gymQuickCommand = useMemo(() => {
    if (isNative && vmAvailable && gymVmExt) {
      const vmCommand = gymVmExt.commands.find((c) => c.id === GYM_QUICK_VM_COMMAND);
      return vmCommand ? { id: vmCommand.id, title: vmCommand.label } : null;
    }
    return gymExtension?.commands.find((c) => c.id === GYM_QUICK_VM_COMMAND) ?? null;
  }, [gymExtension, gymVmExt, isNative, vmAvailable]);

  const focusGymCard = useCallback(() => {
    setGymFocused(true);
    const node = gymCardRef.current;
    if (node) {
      node.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' });
      node.focus({ preventScroll: true });
    }
  }, []);

  const launchGym = useCallback(() => {
    if (gymCanLaunchLive && gymVmExt) {
      setGymFocused(true);
      openExtensionLiveView(gymVmExt.id, gymLiveViewId);
      return;
    }
    setSectionTab('installed');
    setFilter('all');
    focusGymCard();
  }, [focusGymCard, gymCanLaunchLive, gymLiveViewId, gymVmExt, openExtensionLiveView]);

  // Consume a pending "open Gym" request coming from the store (Command Palette shortcut).
  useEffect(() => {
    if (preferredExtensionId !== 'gym') return;
    clearPreferredExtensionId();
    setPendingGymLaunch(true);
  }, [clearPreferredExtensionId, preferredExtensionId]);

  // Launch once the native VM list is known (immediately on web/WASM where no VM exists).
  useEffect(() => {
    if (!pendingGymLaunch) return;
    if (isNative && (vmLoading || vmList === null)) return;
    setPendingGymLaunch(false);
    launchGym();
  }, [isNative, launchGym, pendingGymLaunch, vmList, vmLoading]);

  return (
    <div className="view-container" data-testid="extensions-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navExtensions')}</h1>
          <p className="view-subtitle">{t('extensionsSubtitle')}</p>
        </div>
        <div className="ext-header-meta">
          <Badge
            kind="neutral"
            className="ext-runtime-badge"
            data-testid="ext-runtime-badge"
            data-runtime={isNative ? 'native' : 'wasm'}
            title={isNative ? t('extBadgeRuntimeNativeHint') : t('extBadgeRuntimeWasmHint')}
          >
            {isNative ? <Cpu size={12} /> : <Globe size={12} />}
            <span>{isNative ? t('extBadgeRuntimeNative') : t('extBadgeRuntimeWasm')}</span>
          </Badge>
          {vmAvailable && vmList?.vmVersion ? (
            <Badge kind="accent">{t('extensionsVmBadge', { version: vmList.vmVersion })}</Badge>
          ) : null}
          {vmAvailable ? (
            <Button
              variant="ghost"
              size="sm"
              loading={vmLoading}
              data-testid="ext-vm-reload-btn"
              icon={<BrulionIcon name="refresh-cw" size={13} />}
              onClick={() => void refreshVmList()}
            >
              {t('extensionsVmReloadBtn')}
            </Button>
          ) : null}
          <span className="voice-meta view-count-summary">
            {t('extensionsCountSummary', {
              enabled: enabledCount,
              total: mergedInstalled.length,
            })}
          </span>
        </div>
      </header>

      <div className="ext-top-tabs">
        <SegmentedControl<ExtensionsSectionTab>
          ariaLabel={t('extensionsTabsAria')}
          testIdPrefix="extensions-tab"
          value={sectionTab}
          onChange={setSectionTab}
          options={[
            {
              value: 'installed',
              label: t('extensionsTabInstalled'),
              icon: <BrulionIcon name="puzzle" size={14} />,
            },
            {
              value: 'profile',
              label: t('extensionsTabProfile'),
              icon: <Layers size={14} aria-hidden="true" />,
            },
            {
              value: 'live',
              label: t('extensionsTabLiveView'),
              icon: <BrulionIcon name="dumbbell" size={14} />,
            },
            {
              value: 'console',
              label: t('extensionsTabConsole'),
              icon: <BrulionIcon name="terminal" size={14} />,
            },
          ]}
        />
      </div>

      {!isNative ? (
        <div className="ext-runtime-notice" role="status" data-testid="ext-vm-web-notice">
          <BrulionIcon name="circle-alert" size={15} />
          <span>{t('extensionsVmDesktopOnlyNotice')}</span>
        </div>
      ) : null}

      <section
        ref={gymCardRef}
        className={`gym-quick-card ${gymFocused ? 'gym-quick-card--focused' : ''}`.trim()}
        data-testid="extensions-gym-quick-card"
        data-focused={gymFocused ? 'true' : 'false'}
        tabIndex={-1}
        aria-labelledby="gym-quick-card-title"
      >
        <span className="gym-quick-card__badge" aria-hidden="true">
          <BrulionIcon name="dumbbell" size={18} />
        </span>
        <div className="gym-quick-card__body">
          <div className="gym-quick-card__title-line">
            <h2 id="gym-quick-card-title" className="gym-quick-card__title">
              {t('gymQuickTitle')}
            </h2>
            {gymExtension ? (
              <Chip kind={gymExtension.enabled ? 'done' : 'neutral'}>
                {gymExtension.enabled ? t('gymQuickStatusReady') : t('gymQuickStatusDisabled')}
              </Chip>
            ) : null}
          </div>
          <p className="gym-quick-card__subtitle">
            {gymExtension
              ? gymCanLaunchLive
                ? t(isWebPlatform ? 'gymQuickSubtitleLiveWeb' : 'gymQuickSubtitleLive')
                : t(isWebPlatform ? 'gymQuickSubtitleWeb' : 'gymQuickSubtitle')
              : t(isWebPlatform ? 'gymQuickMissingWeb' : 'gymQuickMissing')}
          </p>
        </div>
        <div className="gym-quick-card__actions">
          {gymExtension && !gymExtension.enabled ? (
            <Button
              variant="primary"
              size="sm"
              data-testid="gym-quick-enable-btn"
              icon={<BrulionIcon name="plus" size={13} />}
              onClick={() => {
                void toggleExtension(gymExtension.id, true).catch((err) => {
                  pushToast({
                    id: `ext-toggle-err-${Date.now()}`,
                    message: err instanceof Error ? err.message : String(err),
                    tone: 'danger',
                  });
                });
              }}
            >
              {t('gymQuickEnableBtn')}
            </Button>
          ) : null}
          {gymExtension?.enabled && gymQuickCommand ? (
            <Button
              variant="secondary"
              size="sm"
              data-testid="gym-quick-log-btn"
              title={gymQuickCommand.title}
              icon={<BrulionIcon name="plus" size={13} />}
              onClick={() =>
                void handleRunVmCommand(gymExtension.id, gymQuickCommand.id, gymQuickCommand.title)
              }
            >
              {t('gymQuickLogBtn')}
            </Button>
          ) : null}
          <Button
            variant={gymExtension?.enabled ? 'primary' : 'secondary'}
            size="sm"
            data-testid="gym-quick-open-btn"
            disabled={!gymExtension}
            icon={<BrulionIcon name="play" size={13} />}
            onClick={launchGym}
          >
            {t('gymQuickOpenBtn')}
          </Button>
        </div>
      </section>

      {sectionTab === 'installed' ? (
        <>
          <div className="filter-row filter-row--wrap" role="group" aria-label={t('navExtensions')}>
            <Chip kind="neutral" active={filter === 'all'} onClick={() => setFilter('all')}>
              {t('extensionsFilterAll')}
            </Chip>
            <Chip kind="neutral" active={filter === 'enabled'} onClick={() => setFilter('enabled')}>
              {t('extensionsFilterEnabled')}
            </Chip>
            <Chip kind="neutral" active={filter === 'builtIn'} onClick={() => setFilter('builtIn')}>
              {t('extensionsFilterBuiltIn')}
            </Chip>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              className="ext-restricted-toggle"
              aria-pressed={restrictedMode}
              data-testid="extensions-restricted-mode-toggle"
              onClick={() => {
                setRestrictedMode(!restrictedMode);
              }}
            >
              {t('restrictedModeLabel')}: {restrictedMode ? t('settingsToggleOn') : t('settingsToggleOff')}
            </Button>
          </div>

          {restrictedHides ? (
            <div
              className="ext-runtime-notice"
              role="note"
              data-testid="extensions-restricted-hint"
            >
              <BrulionIcon name="circle-alert" size={15} />
              <span>{t('extensionsRestrictedHint')}</span>
            </div>
          ) : null}

          {pendingEphemeral.length > 0 ? (
            <section
              className="ext-ephemeral-pending"
              aria-label={t('extEphemeralPendingHeading')}
              data-testid="ext-ephemeral-pending-list"
            >
              <h2 className="ext-ephemeral-pending__heading">
                <ShieldAlert size={15} />
                <span>{t('extEphemeralPendingHeading')}</span>
              </h2>
              <div className="ext-ephemeral-pending__cards">
                {pendingEphemeral.map((pending) => (
                  <article
                    key={pending.id}
                    className="ext-ephemeral-pending__card"
                    data-testid={`ext-ephemeral-pending-${pending.id}`}
                  >
                    <div className="ext-ephemeral-pending__info">
                      <div className="ext-ephemeral-pending__title-line">
                        <strong className="extension-row__name">
                          {pending.title || pending.id}
                        </strong>
                        {pending.who ? (
                          <Badge kind="agent">
                            {t('extensionsLiveFrom', { who: pending.who })}
                          </Badge>
                        ) : null}
                        <Badge kind="warning">{t('extEphemeralSessionBadge')}</Badge>
                        <Badge kind="neutral">
                          {t('extAbiVersionBadge', { version: pending.abiVersion })}
                        </Badge>
                        {pending.sha256 ? (
                          <code className="pp-code-meta">{pending.sha256.slice(0, 12)}</code>
                        ) : null}
                      </div>
                      <div className="ext-ephemeral-pending__perms">
                        {pending.permissions.map((perm) => (
                          <Badge key={perm} kind="warning">
                            <ShieldCheck size={12} />
                            <span>{perm}</span>
                          </Badge>
                        ))}
                      </div>
                    </div>
                    <div className="ext-ephemeral-pending__actions">
                      <Button
                        variant="primary"
                        size="sm"
                        data-testid={`ext-ephemeral-approve-${pending.id}`}
                        onClick={() => openEphemeralPluginApproval(pending)}
                      >
                        {t('extEphemeralReviewApproveBtn')}
                      </Button>
                      <Button
                        variant="secondary"
                        size="sm"
                        loading={rejectingPendingId === pending.id}
                        data-testid={`ext-ephemeral-reject-${pending.id}`}
                        onClick={() => void rejectPendingEphemeral(pending)}
                      >
                        {t('extEphemeralDiscardBtn')}
                      </Button>
                    </div>
                  </article>
                ))}
              </div>
            </section>
          ) : null}

          {visible.length === 0 ? (
            <EmptyState message={t('extensionsEmpty')} />
          ) : (
            <div className="sheet-list">
              {visible.map((ext, index) => {
                const vmExt =
                  vmById.get(ext.id) ?? vmById.get(BUILTIN_VM_ID_ALIASES[ext.id] ?? '');
                const vmViews = vmExt?.views ?? [];
                const vmErrors = vmExt?.errors ?? [];
                const loadedForRun = 'loadedForRun' in ext && ext.loadedForRun;
                const isEphemeral = Boolean(vmExt?.ephemeral || vmExt?.live !== undefined);
                const reactionsStopped = REACTIONS_STOPPED[vmExt?.reactionsStopped ?? ''];
                // The commands of a page's plugin, and of live code in whatever place it runs, only
                // the VM knows.
                const commands =
                  isLuauOfNotebook(ext.id) || isEphemeral
                    ? (vmExt?.commands ?? []).map((c) => ({ id: c.id, title: c.label }))
                    : ext.commands;
                return (
                  <div key={ext.id} data-extension-id={ext.id}>
                    {index > 0 ? <div className="sheet-divider" /> : null}
                    <div
                      className={`extension-row ${gymFocused && isGymExtension(ext) ? 'extension-row--gym-focused' : ''}`.trim()}
                      data-gym-extension={isGymExtension(ext) ? 'true' : undefined}
                    >
                      <div className="extension-row__top">
                        <div className="extension-row__info">
                          <div className="extension-row__title-line">
                            <BrulionIcon
                              name={isGymExtension(ext) ? 'dumbbell' : 'puzzle'}
                              size={17}
                              className="extension-row__icon"
                            />
                            <span className="extension-row__name">{ext.name}</span>
                            {vmExt?.live !== undefined ? (
                              <Chip kind="agent">
                                {t('extensionsLiveFrom', { who: vmExt.live })}
                              </Chip>
                            ) : null}
                            {isEphemeral ? (
                              <Badge
                                kind="warning"
                                data-testid={`ext-ephemeral-badge-${ext.id}`}
                              >
                                <Clock size={11} />
                                <span>{t('extEphemeralSessionBadge')}</span>
                              </Badge>
                            ) : null}
                            {typeof vmExt?.generation === 'number' && vmExt.generation > 0 ? (
                              <Badge
                                kind="neutral"
                                data-testid={`ext-gen-badge-${ext.id}`}
                              >
                                {t('extGenerationBadge', { gen: vmExt.generation })}
                              </Badge>
                            ) : null}
                            {typeof vmExt?.abiVersion === 'number' && vmExt.abiVersion > 0 ? (
                              <Badge
                                kind="neutral"
                                data-testid={`ext-abi-badge-${ext.id}`}
                              >
                                {t('extAbiVersionBadge', { version: vmExt.abiVersion })}
                              </Badge>
                            ) : null}
                            {loadedForRun ? null : (
                              <>
                                <Chip kind="neutral">
                                  {ext.builtIn ? t('extensionsBuiltIn') : t('extensionsNotebook')}
                                </Chip>
                                <Chip
                                  kind={ext.trusted ? 'done' : 'reminder'}
                                  icon={
                                    ext.trusted ? (
                                      <BrulionIcon name="shield-check" size={12} />
                                    ) : (
                                      <ShieldAlert size={12} />
                                    )
                                  }
                                >
                                  {ext.trusted
                                    ? t('extensionsTrusted')
                                    : t('extensionsUntrusted')}
                                </Chip>
                              </>
                            )}
                            {vmViews.length > 0 ? (
                              <Badge kind="neutral">
                                {t('extensionsVmViewsCount', { count: vmViews.length })}
                              </Badge>
                            ) : null}
                          </div>
                          <p className="extension-row__desc">{ext.description}</p>
                          {!isNative && isLuauOfNotebook(ext.id) ? (
                            <p className="extension-row__desc" data-testid={`ext-not-here-${ext.id}`}>
                              {t('extLuauNotInBrowser')}
                            </p>
                          ) : null}
                          {!isNative && 'reactions' in ext && (ext.reactions?.length ?? 0) > 0 ? (
                            <p className="extension-row__desc" data-testid={`ext-no-reactions-${ext.id}`}>
                              {t('extReactionsNotInBrowser')}
                            </p>
                          ) : null}
                          {reactionsStopped !== undefined ? (
                            <p
                              className="extension-row__desc"
                              role="note"
                              data-testid={`ext-reactions-stopped-${ext.id}`}
                            >
                              {t(reactionsStopped)}
                            </p>
                          ) : null}
                        </div>

                        <div className="extension-row__controls">
                          {!ext.trusted && !ext.builtIn && !loadedForRun ? (
                            <button
                              type="button"
                              className="m9b-approve-btn"
                              aria-label={t('extBadgeApproveAria', { name: ext.name })}
                              onClick={() => openExtensionApproval(ext.id, vmExt?.path)}
                              data-testid={`ext-approve-btn-${ext.id}`}
                            >
                              <ShieldAlert size={13} />
                              <span>{t('extBadgeApprove')}</span>
                            </button>
                          ) : null}
                          {vmAvailable && vmExt && vmViews.length > 0 ? (
                            <Button
                              variant="secondary"
                              size="sm"
                              disabled={!ext.enabled}
                              icon={<BrulionIcon name="external-link" size={13} />}
                              onClick={() => openExtensionLiveView(vmExt.id, vmViews[0]?.id)}
                            >
                              {t('extensionsVmOpenLiveViewBtn')}
                            </Button>
                          ) : null}
                          {ext.builtIn ? (
                            // Only the built-ins' declared settings are served
                            // (`extensions.getSettings`); another extension's would be an error.
                            <Button
                              variant="icon"
                              size="sm"
                              aria-label={t('extPrefsOpenAria', { name: ext.name })}
                              title={t('extPrefsOpenAria', { name: ext.name })}
                              onClick={() => openExtensionSettings(vmExt?.id ?? ext.id, ext.name)}
                              data-testid={`ext-settings-btn-${ext.id}`}
                            >
                              <Settings2 size={15} />
                            </Button>
                          ) : null}
                          {isEphemeral ? (
                            <>
                              <Button
                                variant="secondary"
                                size="sm"
                                loading={exportingLiveId === ext.id}
                                icon={<Download size={13} />}
                                aria-label={t('extensionsLiveExportAria', { name: ext.name })}
                                data-testid={`ext-live-export-${ext.id}`}
                                onClick={() => void exportLive(ext.id)}
                              >
                                {t('extensionsLiveExport')}
                              </Button>
                              <Button
                                variant="secondary"
                                size="sm"
                                icon={<BrulionIcon name="x" size={13} />}
                                aria-label={t('extensionsLiveRemoveAria', { name: ext.name })}
                                data-testid={`ext-live-remove-${ext.id}`}
                                onClick={() => void removeLive(ext.id, ext.name)}
                              >
                                {t('extensionsLiveRemove')}
                              </Button>
                            </>
                          ) : null}
                          {loadedForRun ? null : (
                            <button
                              type="button"
                              role="switch"
                              aria-checked={ext.enabled}
                              aria-label={t('extensionsToggleAria', { name: ext.name })}
                              className={`b-switch ${ext.enabled ? 'b-switch--on' : ''}`.trim()}
                              onClick={() => {
                                if (!ext.enabled && restrictedMode && !ext.builtIn && !ext.trusted) {
                                  openExtensionApproval(ext.id, vmExt?.path);
                                  return;
                                }
                                void toggleExtension(ext.id, !ext.enabled).catch((err) => {
                                  pushToast({
                                    id: `ext-toggle-err-${Date.now()}`,
                                    message: err instanceof Error ? err.message : String(err),
                                    tone: 'danger',
                                  });
                                });
                              }}
                            >
                              <span className="b-switch__track" aria-hidden="true">
                                <span className="b-switch__thumb" />
                              </span>
                              <span className="b-switch__label">
                                {ext.enabled
                                  ? t('extensionsEnabledLabel')
                                  : t('extensionsDisabledLabel')}
                              </span>
                            </button>
                          )}
                        </div>
                      </div>

                      {vmErrors.length > 0 ? (
                        <div className="ext-row-errors" role="alert">
                          <strong>{t('extensionsVmErrorsLabel')}:</strong>
                          <ul>
                            {vmErrors.map((err, errIdx) => (
                              <li key={errIdx}>{err}</li>
                            ))}
                          </ul>
                        </div>
                      ) : null}

                      {commands.length > 0 ? (
                        <div className="extension-row__commands">
                          <span className="extension-row__commands-label">
                            {t('extensionsCommandsHeading')}
                          </span>
                          <div className="extension-row__command-list">
                            {commands.map((cmd) => (
                              <Button
                                key={cmd.id}
                                variant="secondary"
                                size="sm"
                                disabled={!ext.enabled}
                                icon={<BrulionIcon name="play" size={12} />}
                                onClick={() => void handleRunVmCommand(ext.id, cmd.id, cmd.title)}
                              >
                                {cmd.title}
                              </Button>
                            ))}
                          </div>
                        </div>
                      ) : null}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </>
      ) : null}

      {sectionTab === 'profile' ? <PluginProfilePanel /> : null}

      {sectionTab === 'live' ? (
        <section className="ext-live-section" data-testid="extensions-live-panel">
          {!vmAvailable ? (
            <EmptyState message={t('extensionsVmDesktopOnlyNotice')} />
          ) : liveCapableExtensions.length === 0 ? (
            <EmptyState message={t('extensionsLiveEmptyNoViews')} />
          ) : (
            <>
              <div className="ext-live-toolbar">
                <div className="ext-live-toolbar__pickers">
                  <div className="ext-live-ext-pills" role="group" aria-label={t('extensionsLiveSelectExtension')}>
                    {liveCapableExtensions.map((ext) => (
                      <Chip
                        key={ext.id}
                        kind="neutral"
                        active={ext.id === activeExtId}
                        onClick={() => openExtensionLiveView(ext.id, ext.views[0]?.id)}
                      >
                        {ext.name}
                      </Chip>
                    ))}
                  </div>

                  {activeVmExt && activeVmExt.views.length > 1 ? (
                    <div className="ext-live-subviews" role="group" aria-label={t('extensionsLiveSelectView')}>
                      {activeVmExt.views.map((view) => (
                        <Button
                          key={view.id}
                          variant={view.id === activeViewId ? 'primary' : 'ghost'}
                          size="sm"
                          disabled={liveBusy}
                          onClick={() => void loadLiveView(activeExtId, view.id)}
                        >
                          {view.title}
                        </Button>
                      ))}
                    </div>
                  ) : null}
                </div>

                <div className="ext-live-toolbar__actions">
                  {isNative && activeExtId === 'silownia' ? (
                    <Button
                      variant={exercisesOpen ? 'primary' : 'secondary'}
                      size="sm"
                      icon={<BrulionIcon name="book-open" size={13} />}
                      onClick={() => setExercisesOpen((open) => !open)}
                    >
                      {t('extensionsExercisesToggleBtn')}
                    </Button>
                  ) : null}
                  {liveView ? (
                    <Badge kind="neutral">
                      {t('extensionsLiveElapsedMs', { ms: liveView.elapsedMs })}
                    </Badge>
                  ) : null}
                  <Button
                    variant="secondary"
                    size="sm"
                    loading={liveBusy}
                    icon={<BrulionIcon name="refresh-cw" size={13} />}
                    onClick={() => void loadLiveView(activeExtId, activeViewId || undefined)}
                  >
                    {t('extensionsLiveRefreshBtn')}
                  </Button>
                </div>
              </div>

              {isNative && exercisesOpen && activeExtId === 'silownia' ? (
                <div
                  className="ext-exercises-drawer"
                  data-testid="exercise-encyclopedia-drawer"
                >
                  <div className="ext-exercises-drawer__header">
                    <div>
                      <h2 className="ext-exercises-drawer__title">
                        {t('extensionsExercisesTitle')}
                      </h2>
                      <p className="ext-exercises-drawer__subtitle">
                        {t('extensionsExercisesSubtitle')}
                      </p>
                    </div>
                    <Badge kind="neutral">
                      {t('extensionsExercisesResultsCount', { count: exerciseTotal })}
                    </Badge>
                  </div>

                  <div className="ext-exercises-drawer__filters">
                    <div className="ext-exercises-search-box">
                      <BrulionIcon name="search" size={14} />
                      <input
                        type="text"
                        className="ext-input"
                        value={exerciseQuery}
                        placeholder={t('extensionsExercisesSearchPlaceholder')}
                        aria-label={t('extensionsExercisesSearchPlaceholder')}
                        onChange={(e) => setExerciseQuery(e.target.value)}
                      />
                    </div>
                    <select
                      className="ext-select"
                      value={exerciseMuscle}
                      aria-label={t('extensionsExercisesAllMuscles')}
                      onChange={(e) => setExerciseMuscle(e.target.value)}
                    >
                      <option value="">{t('extensionsExercisesAllMuscles')}</option>
                      {exerciseMuscles.map((m) => (
                        <option key={m.id} value={m.id}>
                          {m.label} ({m.count})
                        </option>
                      ))}
                    </select>
                  </div>

                  {exerciseLoading ? (
                    <div className="ext-live-loading">
                      <Spinner />
                    </div>
                  ) : exerciseItems.length === 0 ? (
                    <EmptyState message={t('extensionsExercisesEmpty')} />
                  ) : (
                    <div className="ext-exercises-list">
                      {exerciseItems.map((item) => {
                        const isExpanded = expandedExerciseId === item.id;
                        return (
                          <article
                            key={item.id}
                            className="ext-exercise-card"
                            data-exercise-id={item.id}
                          >
                            <div className="ext-exercise-card__top">
                              <div className="ext-exercise-card__title-block">
                                <strong className="ext-exercise-card__name">{item.name}</strong>
                                <div className="ext-exercise-card__badges">
                                  {item.equipmentLabel ? (
                                    <Badge kind="neutral">{item.equipmentLabel}</Badge>
                                  ) : null}
                                  {item.levelLabel ? (
                                    <Badge kind="neutral">{item.levelLabel}</Badge>
                                  ) : null}
                                  {item.categoryLabel ? (
                                    <Badge kind="accent">{item.categoryLabel}</Badge>
                                  ) : null}
                                </div>
                              </div>
                              <div className="ext-exercise-card__actions">
                                <Button
                                  variant="secondary"
                                  size="sm"
                                  disabled={liveBusy}
                                  icon={<BrulionIcon name="plus" size={12} />}
                                  onClick={() =>
                                    void handleExerciseQuickAction('addToToday', item.id)
                                  }
                                >
                                  {t('extensionsExercisesAddToTodayBtn')}
                                </Button>
                                <Button
                                  variant="ghost"
                                  size="sm"
                                  disabled={liveBusy}
                                  icon={<FilePlus2 size={12} />}
                                  onClick={() =>
                                    void handleExerciseQuickAction('createPage', item.id)
                                  }
                                >
                                  {t('extensionsExercisesCreatePageBtn')}
                                </Button>
                              </div>
                            </div>

                            <div className="ext-exercise-card__muscles">
                              {item.primaryMuscleLabels.length > 0 ? (
                                <span>
                                  <strong>{t('extensionsExercisesPrimaryMuscles')}:</strong>{' '}
                                  {item.primaryMuscleLabels.join(', ')}
                                </span>
                              ) : null}
                              {item.secondaryMuscleLabels.length > 0 ? (
                                <span className="ext-exercise-card__secondary">
                                  <strong>{t('extensionsExercisesSecondaryMuscles')}:</strong>{' '}
                                  {item.secondaryMuscleLabels.join(', ')}
                                </span>
                              ) : null}
                            </div>

                            {item.instructions.length > 0 ? (
                              <div className="ext-exercise-card__instructions">
                                <Button
                                  variant="ghost"
                                  size="sm"
                                  aria-expanded={isExpanded}
                                  icon={
                                    isExpanded ? (
                                      <BrulionIcon name="chevron-up" size={13} />
                                    ) : (
                                      <BrulionIcon name="chevron-down" size={13} />
                                    )
                                  }
                                  onClick={() =>
                                    setExpandedExerciseId(isExpanded ? null : item.id)
                                  }
                                >
                                  {isExpanded
                                    ? t('extensionsExercisesHideInstructionsBtn')
                                    : tp('extensionsExercisesInstructionsBtn', item.instructions.length)}
                                </Button>
                                {isExpanded ? (
                                  <ol className="ext-exercise-steps">
                                    {item.instructions.map((step, sIdx) => (
                                      <li key={sIdx}>{step}</li>
                                    ))}
                                  </ol>
                                ) : null}
                              </div>
                            ) : null}
                          </article>
                        );
                      })}
                    </div>
                  )}
                </div>
              ) : null}

              <div className="ext-live-surface">
                {liveBusy && !liveView ? (
                  <div className="ext-live-loading">
                    <Spinner />
                  </div>
                ) : liveView ? (
                  <>
                    {liveView.error ? (
                      <div className="ext-row-errors" role="alert">
                        {liveView.error}
                      </div>
                    ) : null}
                    <ExtensionViewRenderer
                      node={liveView.root}
                      activeViewId={liveView.viewId}
                      vaultPath={vaultPath}
                      disabled={liveBusy}
                      activeTimer={liveView.timer}
                      onAction={(actionId, payload, formState) =>
                        void handleLiveAction(actionId, payload, formState)
                      }
                      onOpenView={(viewId, params) =>
                        void loadLiveView(activeExtId, viewId || activeViewId, params)
                      }
                      onRunCommand={(commandId) =>
                        void handleRunVmCommand(activeExtId, commandId)
                      }
                      onOpenPage={handleOpenPageTitle}
                    />

                    {liveView.logs.length > 0 ? (
                      <div className="ext-live-logs">
                        <button
                          type="button"
                          className="ext-live-logs__toggle"
                          aria-expanded={logsExpanded}
                          title={logsExpanded ? t('collapseBlock') : t('expandBlock')}
                          onClick={() => setLogsExpanded((prev) => !prev)}
                        >
                          {logsExpanded ? (
                            <BrulionIcon name="chevron-up" size={13} />
                          ) : (
                            <BrulionIcon name="chevron-down" size={13} />
                          )}
                          <span>
                            {t('extensionsLiveLogsHeading', { count: liveView.logs.length })}
                          </span>
                        </button>
                        {logsExpanded ? (
                          <pre className="ext-live-logs__body">{liveView.logs.join('\n')}</pre>
                        ) : null}
                      </div>
                    ) : null}
                  </>
                ) : (
                  <EmptyState message={t('extensionsLiveEmptyNoViews')} />
                )}
              </div>
            </>
          )}
        </section>
      ) : null}

      {sectionTab === 'console' ? (
        <section className="ext-console-section" data-testid="luau-console-panel">
          <div className="ext-console-header">
            <div>
              <div className="ext-console-header__title-row">
                <h2 className="ext-console-header__title">{t('extensionsConsoleTitle')}</h2>
                <Badge
                  kind={bloodStatus?.available ? 'success' : 'warning'}
                  data-testid="blood-toolchain-status"
                >
                  {bloodStatus?.available
                    ? t('bloodScratchStatusReady', {
                        version: bloodStatus.bloodVersion || 'Blood',
                      })
                    : t('bloodScratchStatusUnavailable')}
                </Badge>
              </div>
              <p className="ext-console-header__subtitle">{t('extensionsConsoleSubtitle')}</p>
            </div>
            <div className="ext-console-header__controls">
              <label className="ext-field ext-field--inline">
                <span className="ext-field__label">{t('extensionsConsoleTargetLabel')}</span>
                <select
                  className="ext-select"
                  value={consoleTarget}
                  disabled={!vmAvailable}
                  onChange={(e) => setConsoleTarget(e.target.value)}
                >
                  <option value="">{t('extensionsConsoleTargetSandbox')}</option>
                  {consoleEnabledExtensions.map((ext) => (
                    <option key={ext.id} value={ext.id}>
                      {ext.name} ({ext.id})
                    </option>
                  ))}
                </select>
              </label>
            </div>
          </div>

          {bloodStatus && !bloodStatus.available ? (
            <div
              className="ext-runtime-notice"
              role="status"
              data-testid="blood-toolchain-unavailable-notice"
            >
              <BrulionIcon name="circle-alert" size={15} />
              <span>
                {t('bloodScratchUnavailableNotice', {
                  code: bloodStatus.errorCode || 'blood_toolchain_unavailable',
                })}
                {isNative && !isAndroidPlatform
                  ? ` ${t('bloodScratchUnavailableDesktopHint')}`
                  : ''}
              </span>
            </div>
          ) : null}

          <div className="ext-console-snippets">
            <span className="ext-console-snippets__label">{t('extensionsConsoleSnippetsLabel')}:</span>
            {consoleSnippets(language).map((snippet) => (
              <Chip
                key={snippet.label}
                kind="neutral"
                onClick={() => setConsoleCode(snippet.code)}
              >
                {snippet.label}
              </Chip>
            ))}
          </div>

          <div className="ext-console-editor">
            <label htmlFor="luau-console-input" className="sr-only">
              {t('extensionsConsoleCodeLabel')}
            </label>
            <textarea
              id="luau-console-input"
              data-testid="luau-console-editor"
              className="ext-console-textarea"
              rows={5}
              spellCheck={false}
              value={consoleCode}
              placeholder={t('extensionsConsoleCodePlaceholder')}
              disabled={!vmAvailable || consoleBusy}
              onChange={(e) => setConsoleCode(e.target.value)}
              onKeyDown={handleConsoleKeyDown}
            />
            <div className="ext-console-actions">
              <Button
                variant="primary"
                size="sm"
                loading={consoleBusy}
                disabled={!vmAvailable || consoleCode.trim().length === 0}
                icon={<BrulionIcon name="play" size={13} />}
                onClick={() => void handleConsoleRun()}
              >
                {t('extensionsConsoleRunBtn')}
              </Button>
              <Button
                variant={consoleAllowWrite ? 'danger' : 'secondary'}
                size="sm"
                aria-pressed={consoleAllowWrite}
                aria-label={t('bloodScratchWriteToggleAria')}
                data-testid="blood-scratch-write-toggle"
                onClick={() => setConsoleAllowWrite((prev) => !prev)}
              >
                {consoleAllowWrite ? t('bloodScratchWriteEnabled') : t('bloodScratchReadOnly')}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                loading={consoleResetting}
                icon={<RotateCcw size={13} />}
                data-testid="blood-scratch-reset-btn"
                onClick={() => void handleConsoleReset()}
              >
                {t('bloodScratchResetBtn')}
              </Button>
              {consoleHistory.length > 0 ? (
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<BrulionIcon name="trash-2" size={13} />}
                  onClick={() => setConsoleHistory([])}
                >
                  {t('extensionsConsoleClearBtn')}
                </Button>
              ) : null}
            </div>
          </div>

          {consoleHistory.length === 0 ? (
            <EmptyState message={t('extensionsConsoleEmpty')} />
          ) : (
            <div className="ext-console-history" data-testid="luau-console-history">
              {consoleHistory.map((entry) => (
                <article key={entry.id} className="ext-console-entry">
                  <div className="ext-console-entry__meta">
                    <code className="ext-console-entry__target">{entry.target}</code>
                    <Badge kind={entry.result.ok ? 'success' : 'danger'}>
                      {entry.result.status}
                    </Badge>
                    <span className="ext-console-entry__time">
                      {t('extensionsLiveElapsedMs', { ms: entry.result.elapsedMs })}
                    </span>
                  </div>
                  <pre className="ext-console-entry__code">{entry.code}</pre>
                  {entry.result.logs.length > 0 ? (
                    <div className="ext-console-entry__block">
                      <span className="ext-console-entry__label">
                        {t('extensionsConsoleLogsLabel')}
                      </span>
                      <pre className="ext-console-entry__logs">
                        {entry.result.logs.join('\n')}
                      </pre>
                    </div>
                  ) : null}
                  {entry.result.ok ? (
                    <div className="ext-console-entry__block">
                      <span className="ext-console-entry__label">
                        {t('extensionsConsoleOutputLabel')}
                      </span>
                      <pre className="ext-console-entry__output">{entry.result.output}</pre>
                    </div>
                  ) : (
                    <div className="ext-console-entry__block">
                      <span className="ext-console-entry__label">
                        {t('extensionsConsoleErrorLabel')}
                      </span>
                      <pre className="ext-console-entry__error">
                        {entry.result.error || entry.result.status}
                      </pre>
                    </div>
                  )}
                  {entry.result.mutatedPaths.length > 0 ? (
                    <div className="ext-console-entry__mutated">
                      <span>{t('extensionsConsoleMutatedLabel')}:</span>
                      {entry.result.mutatedPaths.map((p) => (
                        <Badge key={p} kind="accent">
                          {p}
                        </Badge>
                      ))}
                    </div>
                  ) : null}
                </article>
              ))}
            </div>
          )}
        </section>
      ) : null}
    </div>
  );
}
