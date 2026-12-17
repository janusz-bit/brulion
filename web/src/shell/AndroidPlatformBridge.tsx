import { convertFileSrc } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  publishAndroidWidgetSnapshot,
  refreshAndroidShortcuts,
  scheduleAndroidBackgroundCheck,
  setAndroidAgentService,
  setAndroidSecureWindow,
  subscribeAndroidAutomationUri,
  subscribeAndroidShare,
  subscribeAndroidWidgetInbox,
  takeAndroidAutomationUri,
  takeAndroidSharePayload,
  takeAndroidWidgetInbox,
  type AndroidSharePayload,
  type AndroidSharedFileDto,
  type BrulionClient,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { widgetInboxSavedCount, widgetInboxSummaryItems } from './widgetInbox';
import {
  AndroidShareSheet,
  type AndroidInboxSummaryItem,
  type AndroidShareSaveRequest,
} from './AndroidShareSheet';
import {
  saveShareToVault,
  ShareEmptyError,
  undoShareSave,
  type ShareSaved,
} from './androidShareSave';

/** How long the startup syncs below wait, so the journal's first frames are not shared with them. */
const STARTUP_SYNC_DEFER_MS = 400;

/** Debounce window for coalescing rapid in-app edits into a single Android widget snapshot publish. */
const WIDGET_REFRESH_DEBOUNCE_MS = 450;

/**
 * Runs `task` once the WebView has had a moment (and an idle slice) after it was asked for —
 * for the bridge calls that nothing on screen waits for (launcher shortcuts, the widget's
 * snapshot, the background check's schedule). Returns the cancel for effect cleanup.
 */
export function deferStartupSync(task: () => void): () => void {
  let idle: number | null = null;
  const timer = window.setTimeout(() => {
    if (typeof window.requestIdleCallback === 'function') {
      idle = window.requestIdleCallback(task, { timeout: 1500 });
    } else {
      task();
    }
  }, STARTUP_SYNC_DEFER_MS);
  return () => {
    window.clearTimeout(timer);
    if (idle !== null && typeof window.cancelIdleCallback === 'function') {
      window.cancelIdleCallback(idle);
    }
  };
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  const chunkSize = 0x8000;
  let binary = '';
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}

function sanitizeAttachmentName(name: string): string {
  const base = name.split(/[\\/]/).pop()?.trim() || 'attachment';
  return base.replace(/[^\p{L}\p{N}._-]+/gu, '-').replace(/^-+|-+$/g, '') || 'attachment';
}

function formatShareErrorWithSkipped(
  baseError: string | undefined,
  skippedFiles: AndroidSharedFileDto[],
): string {
  const message = baseError?.trim() || 'error';
  const skippedNames = skippedFiles
    .map((f) => f.name?.trim())
    .filter((name): name is string => Boolean(name));
  if (skippedNames.length === 0) return message;
  const missing = skippedNames.filter((name) => !message.includes(name));
  if (missing.length === 0) return message;
  return `${message} (${missing.join(', ')})`;
}

async function importSharedFileToVault(
  client: BrulionClient,
  file: AndroidSharedFileDto,
  pageId?: string,
): Promise<string> {
  const label = file.name?.trim() || file.path?.split(/[\\/]/).pop()?.trim() || 'attachment';
  const rawPath = file.path?.trim() ?? '';
  if (!rawPath) {
    throw new Error(`Missing file path for "${label}"`);
  }

  // Already a vault-relative asset path.
  if (rawPath.startsWith('assets/') && !rawPath.includes('..')) {
    return `- ![[${rawPath}]]`;
  }

  let base64Data: string | null = null;
  if (rawPath.startsWith('data:')) {
    const comma = rawPath.indexOf(',');
    if (comma === -1 || !rawPath.slice(0, comma).includes(';base64')) {
      throw new Error(`Unsupported data URL for "${label}"`);
    }
    base64Data = rawPath.slice(comma + 1);
  } else {
    if (typeof fetch !== 'function') {
      throw new Error(`Cannot read shared file "${label}": fetch is unavailable`);
    }
    const cleanFsPath = rawPath.replace(/^file:\/\//i, '');
    const fetchUrl =
      /^(?:blob:|asset:|https?:)/i.test(rawPath)
        ? rawPath
        : isTauriRuntime()
          ? convertFileSrc(cleanFsPath)
          : null;
    if (!fetchUrl) {
      throw new Error(`Cannot resolve shared file URL for "${label}"`);
    }
    const resp = await fetch(fetchUrl);
    if (!resp.ok) {
      throw new Error(`Could not read shared file "${label}" (HTTP ${resp.status})`);
    }
    const buf = await resp.arrayBuffer();
    if (buf.byteLength === 0) {
      throw new Error(`Shared file "${label}" is empty`);
    }
    base64Data = arrayBufferToBase64(buf);
  }

  if (!base64Data) {
    throw new Error(`Shared file "${label}" has no data`);
  }

  const saved = await client.call('page.saveAttachment', {
    filename: sanitizeAttachmentName(label),
    base64Data,
    ...(pageId ? { pageId } : {}),
  });
  if (saved.embedMarkdown) {
    return `- ${saved.embedMarkdown}`;
  }
  if (saved.path) {
    return `- [${label}](${saved.path})`;
  }
  throw new Error(`Could not save attachment "${label}"`);
}

async function formatShareContentWithAssets(
  client: BrulionClient,
  req: AndroidShareSaveRequest,
  pageId?: string,
): Promise<string> {
  const lines: string[] = [];
  const trimmed = req.text.trim();
  if (trimmed) {
    lines.push(trimmed);
  } else if (req.url) {
    lines.push(req.url);
  }
  for (const file of req.files) {
    lines.push(await importSharedFileToVault(client, file, pageId));
  }
  return lines.join('\n').trim();
}

function filterFailedInboxPayload(
  actionsJson: string,
  doneKeys: string[],
  failedIds: string[],
  savedCount: number,
): { actionsJson: string; doneKeys: string[] } | null {
  if (failedIds.length > 0) {
    const failedSet = new Set(failedIds);
    let failedActions: unknown[] = [];
    try {
      const parsed = JSON.parse(actionsJson);
      if (Array.isArray(parsed)) {
        failedActions = parsed.filter((item) => {
          if (!item || typeof item !== 'object') return false;
          const id = (item as { id?: unknown }).id;
          return typeof id === 'string' && failedSet.has(id);
        });
      }
    } catch {
      failedActions = [];
    }
    const failedDoneKeys = doneKeys.filter((k) => failedSet.has(k));
    if (failedActions.length > 0 || failedDoneKeys.length > 0) {
      return {
        actionsJson: JSON.stringify(failedActions),
        doneKeys: failedDoneKeys,
      };
    }
  }
  // Only fall back to retrying the raw payload when nothing succeeded at all (prevents duplicates).
  if (savedCount === 0) {
    return { actionsJson, doneKeys };
  }
  return null;
}

export function AndroidPlatformBridge() {
  const { t, language } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const widgetRevision = useAppStore((s) => s.widgetRevision);
  const settings = useAppStore((s) => s.settings);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const activePage = useAppStore((s) => s.activePage);
  const agentThreads = useAppStore((s) => s.agentThreads);
  const navigate = useAppStore((s) => s.navigate);
  const openPage = useAppStore((s) => s.openPage);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);

  const [shareQueue, setShareQueue] = useState<AndroidSharePayload[]>([]);
  const [shareSaving, setShareSaving] = useState(false);
  const [shareError, setShareError] = useState<string | null>(null);
  const [failedImmediateShare, setFailedImmediateShare] = useState<AndroidSharePayload | null>(
    null,
  );
  const [summaryItems, setSummaryItems] = useState<AndroidInboxSummaryItem[]>([]);
  const [summaryOpen, setSummaryOpen] = useState(false);
  const failedRetryRef = useRef<{ actionsJson: string; doneKeys: string[] } | null>(null);
  const immediateInFlightRef = useRef<AndroidSharePayload | null>(null);
  const mountedRef = useRef(true);
  const widgetStartupCancelRef = useRef<(() => void) | null>(null);
  const widgetDebounceTimerRef = useRef<number | null>(null);
  const widgetDirtyRef = useRef(false);
  const widgetPublishKeyRef = useRef<string | null>(null);
  const widgetPublishedRevisionRef = useRef(widgetRevision);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const isAndroid = platform === 'android';

  // 1. Sync FLAG_SECURE and Android 13+ recents screenshot protection with screenSecurity & lock status.
  useEffect(() => {
    if (!isAndroid) return;
    const mode = settings?.screenSecurity ?? 'off';
    const secure = mode === 'always' || (mode === 'whileLocked' && lockStatus.locked);
    const hideRecents = mode !== 'off' || lockStatus.pinConfigured;
    void setAndroidSecureWindow(secure, hideRecents);
  }, [isAndroid, settings?.screenSecurity, lockStatus.locked, lockStatus.pinConfigured]);

  // 1b. Schedule Android background check on startup and whenever its setting changes.
  useEffect(() => {
    if (!isAndroid || !settings) return;
    const enabled = settings.androidBackgroundCheckEnabled !== false;
    const intervalMinutes = settings.androidBackgroundCheckMinutes;
    return deferStartupSync(() => {
      void scheduleAndroidBackgroundCheck(enabled, intervalMinutes).catch(() => {});
    });
  }, [isAndroid, settings, settings?.androidBackgroundCheckEnabled, settings?.androidBackgroundCheckMinutes]);

  // 2. Keep dynamic launcher shortcuts synced with localized labels.
  useEffect(() => {
    if (!isAndroid) return;
    return deferStartupSync(() => {
      void refreshAndroidShortcuts({
        noteLabel: t('androidSetTileQuickNote'),
        taskLabel: t('androidSetTileQuickTask'),
        todayLabel: t('androidSetShortcutToday'),
        searchLabel: t('androidSetShortcutSearch'),
      });
    });
  }, [isAndroid, language, t]);

  // 3. Keep foreground AgentService synced with active AI/ACP sessions when enabled.
  useEffect(() => {
    if (!isAndroid) return;
    const enabled = settings?.androidAgentServiceEnabled !== false;
    const activeCount = agentThreads.filter(
      (th) => th.state === 'working' || th.state === 'waiting',
    ).length;
    void setAndroidAgentService({
      active: enabled && activeCount > 0,
      count: activeCount,
    });
  }, [isAndroid, settings?.androidAgentServiceEnabled, agentThreads]);

  const clearWidgetTimers = useCallback(() => {
    if (widgetStartupCancelRef.current) {
      widgetStartupCancelRef.current();
      widgetStartupCancelRef.current = null;
    }
    if (widgetDebounceTimerRef.current !== null) {
      window.clearTimeout(widgetDebounceTimerRef.current);
      widgetDebounceTimerRef.current = null;
    }
  }, []);

  useEffect(() => clearWidgetTimers, [clearWidgetTimers]);

  // 4. Publish updated widget snapshot on vault/lock change and debounced in-app edits on Android.
  // Never overwrite widgets with Docs vault data while viewing Docs.
  const publishWidgets = useCallback(async () => {
    const state = useAppStore.getState();
    if (!isAndroid || !client || !vaultPath || isDocsVault || state.isDocsVault) return;
    if (widgetDebounceTimerRef.current !== null) {
      window.clearTimeout(widgetDebounceTimerRef.current);
      widgetDebounceTimerRef.current = null;
    }
    widgetDirtyRef.current = false;
    widgetPublishedRevisionRef.current = state.widgetRevision;
    try {
      const snap = await client.call('widgets.snapshot', { locked: lockStatus.locked });
      const latest = useAppStore.getState();
      if (latest.isDocsVault || latest.vaultPath !== vaultPath || latest.client !== client) {
        return;
      }
      await publishAndroidWidgetSnapshot(snap.snapshotJson);
    } catch {
      // Widget refresh is best-effort; never interrupt foreground navigation.
    }
  }, [isAndroid, client, vaultPath, lockStatus.locked, isDocsVault]);

  useEffect(() => {
    if (!isAndroid || !client || !vaultPath) {
      clearWidgetTimers();
      widgetDirtyRef.current = false;
      widgetPublishKeyRef.current = null;
      return;
    }

    const nextKey = `${vaultPath}|${lockStatus.locked}|${isDocsVault}`;
    const prevKey = widgetPublishKeyRef.current;

    if (nextKey !== prevKey) {
      widgetPublishKeyRef.current = nextKey;
      widgetPublishedRevisionRef.current = widgetRevision;
      clearWidgetTimers();
      if (isDocsVault) {
        widgetDirtyRef.current = false;
        return;
      }
      widgetDirtyRef.current = prevKey !== null && prevKey.endsWith('|true');
      widgetStartupCancelRef.current = deferStartupSync(() => {
        widgetStartupCancelRef.current = null;
        void publishWidgets();
      });
      return;
    }

    if (isDocsVault || lockStatus.locked) {
      clearWidgetTimers();
      widgetDirtyRef.current = false;
      return;
    }

    if (widgetRevision !== widgetPublishedRevisionRef.current) {
      widgetDirtyRef.current = true;
      if (widgetDebounceTimerRef.current !== null) {
        window.clearTimeout(widgetDebounceTimerRef.current);
      }
      widgetDebounceTimerRef.current = window.setTimeout(() => {
        widgetDebounceTimerRef.current = null;
        void publishWidgets();
      }, WIDGET_REFRESH_DEBOUNCE_MS);
    }
  }, [
    isAndroid,
    client,
    vaultPath,
    lockStatus.locked,
    isDocsVault,
    widgetRevision,
    clearWidgetTimers,
    publishWidgets,
  ]);

  useEffect(() => {
    if (!isAndroid) return;
    const flushPendingWidgets = () => {
      if (!widgetDirtyRef.current) return;
      const state = useAppStore.getState();
      if (!state.client || !state.vaultPath || state.isDocsVault || state.lockStatus.locked) {
        return;
      }
      clearWidgetTimers();
      void publishWidgets();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden' || document.hidden) {
        flushPendingWidgets();
      }
    };
    const onPageHide = () => {
      flushPendingWidgets();
    };
    document.addEventListener('visibilitychange', onVisibilityChange);
    window.addEventListener('pagehide', onPageHide);
    return () => {
      document.removeEventListener('visibilitychange', onVisibilityChange);
      window.removeEventListener('pagehide', onPageHide);
    };
  }, [isAndroid, clearWidgetTimers, publishWidgets]);

  // 5. Drain Android widget inbox on boot/unlock and live widget-inbox-updated events.
  const drainWidgetInbox = useCallback(
    async (options?: { forceRefresh?: boolean }) => {
      if (!isAndroid || !client || !vaultPath || lockStatus.locked || isDocsVault) return;
      try {
        const inbox = await takeAndroidWidgetInbox();
        if (inbox.pendingCount <= 0 && inbox.doneKeys.length === 0) {
          if (options?.forceRefresh) {
            await refreshCoreData();
            await publishWidgets();
          }
          return;
        }
        const applied = await client.call('widgets.applyInbox', {
          actionsJson: inbox.actionsJson,
          doneKeys: inbox.doneKeys,
        });
        const totalOk = widgetInboxSavedCount(applied);
        if (applied.failed > 0) {
          failedRetryRef.current = filterFailedInboxPayload(
            inbox.actionsJson,
            inbox.doneKeys,
            applied.failedIds ?? [],
            totalOk,
          );
          const items = widgetInboxSummaryItems(applied, t);
          setSummaryItems(items);
          setSummaryOpen(true);
        } else if (totalOk > 0) {
          failedRetryRef.current = null;
          pushToast({
            id: `android-widget-inbox-${Date.now()}`,
            message: t('androidShareInboxDone', { count: totalOk }),
            tone: 'success',
          });
        }
        if (totalOk > 0 || options?.forceRefresh) {
          await refreshCoreData();
          await publishWidgets();
        }
      } catch {
        // Ignore transient inbox drain errors.
      }
    },
    [
      isAndroid,
      client,
      vaultPath,
      lockStatus.locked,
      isDocsVault,
      pushToast,
      refreshCoreData,
      publishWidgets,
      t,
    ],
  );

  useEffect(() => {
    if (!isAndroid || lockStatus.locked) return;
    void drainWidgetInbox();
    return subscribeAndroidWidgetInbox(() => {
      void drainWidgetInbox({ forceRefresh: true });
    });
  }, [isAndroid, lockStatus.locked, drainWidgetInbox]);

  // 6. Save a share request into Journal, New page, or Current page (with optional Undo support).
  const saveShareRequest = useCallback(
    async (
      req: AndroidShareSaveRequest,
      options: { undoable?: boolean } = {},
    ): Promise<{ ok: boolean; error?: string }> => {
      if (!client) return { ok: false, error: 'Client not ready' };

      try {
        let saved: ShareSaved;
        try {
          saved = await saveShareToVault(client, req, {
            currentPage: activePage ? { id: activePage.id, title: activePage.title } : null,
            formatBody: (pageId) => formatShareContentWithAssets(client, req, pageId),
            fallbackTitle: t('androidShareTitlePlaceholder'),
          });
        } catch (err) {
          if (err instanceof ShareEmptyError) {
            return { ok: false, error: t('androidShareUnsupported') };
          }
          throw err;
        }
        const openedPageId = saved.pageId;
        const savedTitle = saved.title;

        await refreshCoreData();
        await publishWidgets();

        const toastMsg =
          req.target === 'journal'
            ? t('androidShareSavedJournal')
            : t('androidShareSavedPage', { title: savedTitle });

        if (options.undoable) {
          pushToast({
            id: `android-share-saved-${Date.now()}`,
            message: toastMsg,
            tone: 'success',
            actionLabel: t('commonUndo'),
            onAction: () => {
              void (async () => {
                const outcome = await undoShareSave(client, saved);
                if (outcome === 'undone') await refreshCoreData();
                pushToast({
                  id: `android-share-undone-${Date.now()}`,
                  message:
                    outcome === 'undone'
                      ? t('androidShareUndone')
                      : outcome === 'changed'
                        ? t('androidShareUndoChanged')
                        : t('androidShareUndoFailed'),
                  tone:
                    outcome === 'undone'
                      ? 'neutral'
                      : outcome === 'changed'
                        ? 'warning'
                        : 'danger',
                });
              })();
            },
          });
        } else {
          pushToast({
            id: `android-share-saved-${Date.now()}`,
            message: toastMsg,
            tone: 'success',
            actionLabel: openedPageId ? t('androidShareOpenAction') : undefined,
            onAction: openedPageId
              ? () => {
                  void openPage(openedPageId);
                }
              : undefined,
          });
        }
        return { ok: true };
      } catch (err) {
        return { ok: false, error: err instanceof Error ? err.message : String(err) };
      }
    },
    [activePage, client, openPage, publishWidgets, pushToast, refreshCoreData, t],
  );

  // 7. Receive incoming Android shares (defer while locked; respect Save right away setting).
  const enqueueShare = useCallback((incoming: AndroidSharePayload) => {
    setShareQueue((prev) => [...prev, incoming]);
  }, []);

  useEffect(() => {
    if (!isAndroid) return;
    void takeAndroidSharePayload().then((pending) => {
      if (pending) enqueueShare(pending);
    });
    return subscribeAndroidShare(enqueueShare);
  }, [isAndroid, enqueueShare]);

  // Auto-save queued shares when unlocked & androidShareImmediate is enabled.
  useEffect(() => {
    if (!isAndroid || lockStatus.locked || !settings?.androidShareImmediate) return;
    const head = shareQueue[0];
    if (
      !head ||
      shareSaving ||
      failedImmediateShare === head ||
      immediateInFlightRef.current === head
    ) {
      return;
    }
    immediateInFlightRef.current = head;
    setShareSaving(true);
    setShareError(null);
    const defaultTarget =
      settings?.androidShareTargetMode === 'newNote' ? 'newPage' : 'journal';
    const validFiles = (head.files ?? []).filter((f) => !f.error && Boolean(f.path || f.name));
    const skippedFiles = (head.files ?? []).filter((f) => Boolean(f.error));
    void saveShareRequest(
      {
        target: defaultTarget,
        title: head.subject?.trim() || t('androidShareTitlePlaceholder'),
        text: head.text ?? '',
        files: validFiles,
      },
      { undoable: true },
    ).then((result) => {
      if (immediateInFlightRef.current === head) {
        immediateInFlightRef.current = null;
      }
      if (!mountedRef.current) return;
      setShareSaving(false);
      if (result.ok) {
        setFailedImmediateShare((prev) => (prev === head ? null : prev));
        setShareQueue((prev) => prev.filter((item) => item !== head));
        if (skippedFiles.length > 0) {
          const skippedMsg = skippedFiles
            .map((f) =>
              f.error === 'tooLarge'
                ? t('androidShareTooLarge', { name: f.name || 'file' })
                : `${f.name || 'file'}: ${t('androidShareUnsupported')}`,
            )
            .join(' · ');
          pushToast({
            id: `android-share-skipped-${Date.now()}`,
            message: skippedMsg,
            tone: 'warning',
          });
        }
      } else {
        const fullError = formatShareErrorWithSkipped(result.error, skippedFiles);
        setShareError(fullError);
        setFailedImmediateShare(head);
        pushToast({
          id: `android-share-failed-${Date.now()}`,
          message: t('androidShareSaveFailed', { error: fullError }),
          tone: 'danger',
        });
      }
    });
  }, [
    isAndroid,
    lockStatus.locked,
    settings?.androidShareImmediate,
    settings?.androidShareTargetMode,
    shareQueue,
    shareSaving,
    failedImmediateShare,
    pushToast,
    saveShareRequest,
    t,
  ]);

  // 8. Route incoming brulion:// automation deep links (including x-callback-url/<action>).
  const handleAutomationUri = useCallback(
    async (uri: string) => {
      try {
        const parsed = new URL(uri);
        const host = parsed.hostname.toLowerCase();
        const pathSegments = parsed.pathname
          .replace(/^\/+/, '')
          .split('/')
          .map((seg) => seg.trim().toLowerCase())
          .filter(Boolean);
        const action =
          host === 'x-callback-url'
            ? (pathSegments[0] ?? '')
            : host || (pathSegments[0] ?? '');
        const textParam = (
          parsed.searchParams.get('text') ??
          parsed.searchParams.get('content') ??
          ''
        ).trim();
        const pageParam = (
          parsed.searchParams.get('page') ??
          parsed.searchParams.get('file') ??
          parsed.searchParams.get('path') ??
          ''
        ).trim();
        const titleParam = (parsed.searchParams.get('title') ?? '').trim();

        if (action === 'today' || action === 'daily' || action === 'journal') {
          await navigate({ destination: 'journal' });
        } else if (action === 'search') {
          await navigate({ destination: 'search' });
        } else if (action === 'tasks') {
          await navigate({ destination: 'tasks' });
        } else if (action === 'calendar') {
          await navigate({ destination: 'calendar' });
        } else if (action === 'open' && pageParam) {
          const allPages = useAppStore.getState().tree?.folders.flatMap((f) => f.pages) ?? [];
          const normalized = pageParam.replace(/\.md$/i, '').toLowerCase();
          const match = allPages.find(
            (p) =>
              p.id === pageParam ||
              p.id.replace(/\.md$/i, '').toLowerCase() === normalized ||
              p.title.toLowerCase() === normalized,
          );
          await openPage(match ? match.id : pageParam);
        } else if (
          action === 'add-task' ||
          action === 'task' ||
          action === 'add-note' ||
          action === 'note' ||
          action === 'append' ||
          action === 'capture' ||
          action === 'new'
        ) {
          const isTaskAction = action === 'add-task' || action === 'task';
          const alreadyTask = /^(?:-\s+\[[ xX]\]\s+|TODO\s+)/.test(textParam);
          const formatted =
            isTaskAction && textParam && !alreadyTask
              ? `- [ ] ${textParam}`
              : textParam;
          if (action === 'append' && pageParam) {
            const allPages = useAppStore.getState().tree?.folders.flatMap((f) => f.pages) ?? [];
            const normalized = pageParam.replace(/\.md$/i, '').toLowerCase();
            const match = allPages.find(
              (p) =>
                p.id === pageParam ||
                p.id.replace(/\.md$/i, '').toLowerCase() === normalized ||
                p.title.toLowerCase() === normalized,
            );
            if (match) {
              await openPage(match.id);
            }
          }
          if (formatted || titleParam) {
            enqueueShare({
              subject: titleParam || undefined,
              text: formatted || titleParam,
            });
          } else {
            await navigate({ destination: 'journal' });
          }
        } else if (action === 'pair') {
          await navigate({ destination: 'agents' });
        }
      } catch {
        const lower = uri.toLowerCase();
        if (lower.includes('today') || lower.includes('daily')) {
          await navigate({ destination: 'journal' });
        } else if (lower.includes('search')) {
          await navigate({ destination: 'search' });
        }
      }
    },
    [enqueueShare, navigate, openPage],
  );

  useEffect(() => {
    if (!isAndroid || lockStatus.locked) return;
    void takeAndroidAutomationUri().then((uri) => {
      if (uri) void handleAutomationUri(uri);
    });
    return subscribeAndroidAutomationUri((uri) => {
      void handleAutomationUri(uri);
    });
  }, [isAndroid, lockStatus.locked, handleAutomationUri]);

  if (!isAndroid || lockStatus.locked) {
    return null;
  }

  const headShare = shareQueue[0] ?? null;
  const activeShare =
    headShare && (!settings?.androidShareImmediate || failedImmediateShare === headShare)
      ? headShare
      : null;
  const todayLabel = new Date().toLocaleDateString(undefined, {
    weekday: 'long',
    month: 'long',
    day: 'numeric',
  });

  if (activeShare) {
    const activeSkipped = (activeShare.files ?? []).filter((f) => Boolean(f.error));
    return (
      <AndroidShareSheet
        mode="review"
        payload={activeShare}
        queueIndex={1}
        queueTotal={shareQueue.length}
        defaultTarget={settings?.androidShareTargetMode === 'newNote' ? 'newNote' : 'journal'}
        todayLabel={todayLabel}
        currentPageTitle={activePage?.title ?? null}
        saving={shareSaving}
        error={shareError}
        onSave={async (req) => {
          setShareSaving(true);
          setShareError(null);
          const result = await saveShareRequest(req);
          setShareSaving(false);
          if (result.ok) {
            setFailedImmediateShare((prev) => (prev === activeShare ? null : prev));
            setShareQueue((prev) => prev.filter((item) => item !== activeShare));
          } else {
            setShareError(formatShareErrorWithSkipped(result.error, activeSkipped));
          }
        }}
        onClose={() => {
          setShareError(null);
          setFailedImmediateShare((prev) => (prev === activeShare ? null : prev));
          setShareQueue((prev) => prev.filter((item) => item !== activeShare));
        }}
      />
    );
  }

  if (summaryOpen && summaryItems.length > 0) {
    return (
      <AndroidShareSheet
        mode="summary"
        todayLabel={todayLabel}
        summaryItems={summaryItems}
        onSave={() => {}}
        onRetryFailed={
          failedRetryRef.current
            ? async () => {
                const retry = failedRetryRef.current;
                if (!client || !retry) return;
                const res = await client.call('widgets.applyInbox', retry);
                const retrySaved = widgetInboxSavedCount(res);
                if (res.failed === 0) {
                  failedRetryRef.current = null;
                  setSummaryOpen(false);
                  setSummaryItems([]);
                  await refreshCoreData();
                  await publishWidgets();
                } else {
                  failedRetryRef.current = filterFailedInboxPayload(
                    retry.actionsJson,
                    retry.doneKeys,
                    res.failedIds ?? [],
                    retrySaved,
                  );
                  setSummaryItems(widgetInboxSummaryItems(res, t));
                  if (retrySaved > 0) {
                    await refreshCoreData();
                    await publishWidgets();
                  }
                }
              }
            : undefined
        }
        onClose={() => {
          failedRetryRef.current = null;
          setSummaryOpen(false);
          setSummaryItems([]);
        }}
      />
    );
  }

  return null;
}
