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

function formatLocalIsoDate(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, '0');
  const d = String(date.getDate()).padStart(2, '0');
  return `${y}-${m}-${d}`;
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

function isEphemeralAndroidSharePath(path: string): boolean {
  const trimmed = path.trim();
  return (
    trimmed.startsWith('/data/') ||
    trimmed.startsWith('/storage/') ||
    trimmed.startsWith('/cache/') ||
    trimmed.startsWith('/tmp/') ||
    trimmed.startsWith('file://') ||
    trimmed.includes('/share-in/') ||
    trimmed.includes('\\share-in\\')
  );
}

function sanitizeAttachmentName(name: string): string {
  const base = name.split(/[\\/]/).pop()?.trim() || 'attachment';
  return base.replace(/[^\p{L}\p{N}._-]+/gu, '-').replace(/^-+|-+$/g, '') || 'attachment';
}

async function importSharedFileToVault(
  client: BrulionClient,
  file: AndroidSharedFileDto,
  pageId?: string,
): Promise<string> {
  const label = file.name?.trim() || file.path?.split(/[\\/]/).pop()?.trim() || 'attachment';
  const rawPath = file.path?.trim() ?? '';
  if (!rawPath) {
    return `- ${label}`;
  }

  // Already a vault-relative asset path.
  if (rawPath.startsWith('assets/') && !rawPath.includes('..')) {
    return `- ![[${rawPath}]]`;
  }

  try {
    let base64Data: string | null = null;
    if (rawPath.startsWith('data:')) {
      const comma = rawPath.indexOf(',');
      if (comma !== -1 && rawPath.slice(0, comma).includes(';base64')) {
        base64Data = rawPath.slice(comma + 1);
      }
    } else if (typeof fetch === 'function') {
      const cleanFsPath = rawPath.replace(/^file:\/\//i, '');
      const fetchUrl =
        /^(?:blob:|asset:|https?:)/i.test(rawPath)
          ? rawPath
          : isTauriRuntime()
            ? convertFileSrc(cleanFsPath)
            : null;
      if (fetchUrl) {
        const resp = await fetch(fetchUrl);
        if (resp.ok) {
          const buf = await resp.arrayBuffer();
          if (buf.byteLength > 0) {
            base64Data = arrayBufferToBase64(buf);
          }
        }
      }
    }

    if (base64Data) {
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
    }
  } catch {
    // Never fall through to writing ephemeral /data/user/0/.../share-in/... paths.
  }

  if (!isEphemeralAndroidSharePath(rawPath) && !rawPath.startsWith('/')) {
    return `- [${label}](${rawPath})`;
  }
  return `- ${label}`;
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
  const [summaryItems, setSummaryItems] = useState<AndroidInboxSummaryItem[]>([]);
  const [summaryOpen, setSummaryOpen] = useState(false);
  const failedRetryRef = useRef<{ actionsJson: string; doneKeys: string[] } | null>(null);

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
    void scheduleAndroidBackgroundCheck(enabled, intervalMinutes).catch(() => {});
  }, [isAndroid, settings, settings?.androidBackgroundCheckEnabled, settings?.androidBackgroundCheckMinutes]);

  // 2. Keep dynamic launcher shortcuts synced with localized labels.
  useEffect(() => {
    if (!isAndroid) return;
    void refreshAndroidShortcuts({
      noteLabel: t('androidSetTileQuickNote'),
      taskLabel: t('androidSetTileQuickTask'),
      todayLabel: t('androidSetShortcutToday'),
      searchLabel: t('androidSetShortcutSearch'),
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

  // 4. Publish updated widget snapshot whenever vault or lock status changes on Android.
  const publishWidgets = useCallback(async () => {
    if (!isAndroid || !client || !vaultPath) return;
    try {
      const snap = await client.call('widgets.snapshot', { locked: lockStatus.locked });
      await publishAndroidWidgetSnapshot(snap.snapshotJson);
    } catch {
      // Widget refresh is best-effort; never interrupt foreground navigation.
    }
  }, [isAndroid, client, vaultPath, lockStatus.locked]);

  useEffect(() => {
    void publishWidgets();
  }, [publishWidgets]);

  // 5. Drain Android widget inbox on boot/unlock and live widget-inbox-updated events.
  const drainWidgetInbox = useCallback(
    async (options?: { forceRefresh?: boolean }) => {
      if (!isAndroid || !client || !vaultPath || lockStatus.locked) return;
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
    [isAndroid, client, vaultPath, lockStatus.locked, pushToast, refreshCoreData, publishWidgets, t],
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
        let openedPageId: string | undefined;
        let savedTitle = '';
        let undoPageId: string | undefined;
        let undoPreviousContent: string | undefined;
        let createdPageId: string | undefined;

        if (req.target === 'newPage') {
          const body = await formatShareContentWithAssets(client, req);
          if (!body) return { ok: false, error: t('androidShareUnsupported') };
          const created = await client.call('page.create', {
            title: req.title.trim() || t('androidShareTitlePlaceholder'),
          });
          await client.call('page.write', {
            pageId: created.id,
            content: body,
            title: created.title,
          });
          openedPageId = created.id;
          createdPageId = created.id;
          savedTitle = created.title;
        } else if (req.target === 'currentPage' && activePage) {
          const body = await formatShareContentWithAssets(client, req, activePage.id);
          if (!body) return { ok: false, error: t('androidShareUnsupported') };
          undoPageId = activePage.id;
          undoPreviousContent = activePage.content;
          const nextContent = activePage.content
            ? `${activePage.content.trimEnd()}\n\n${body}\n`
            : `${body}\n`;
          await client.call('page.write', { pageId: activePage.id, content: nextContent });
          openedPageId = activePage.id;
          savedTitle = activePage.title;
        } else {
          const today = formatLocalIsoDate(new Date());
          let todayPageId: string | undefined;
          let dayExists = false;
          try {
            const dayPage = await client.call('journal.dayPage', { date: today });
            if (dayPage?.pageId) {
              todayPageId = dayPage.pageId;
              dayExists = dayPage.exists;
            }
          } catch {
            // Fall back to journal.list below.
          }
          if (!todayPageId) {
            const journal = await client.call('journal.list', { limit: 1 });
            const matchedDay =
              journal.days.find((d) => d.isToday || d.date === today) ?? journal.days[0];
            todayPageId = matchedDay?.pageId;
            dayExists = Boolean(todayPageId);
          }

          const body = await formatShareContentWithAssets(client, req, todayPageId);
          if (!body) return { ok: false, error: t('androidShareUnsupported') };
          const bulletBody = `- ${body.replace(/\n/g, '\n  ')}\n`;

          if (todayPageId) {
            let existingContent = '';
            if (dayExists) {
              try {
                const page = await client.call('page.read', { pageId: todayPageId });
                existingContent = page.content ?? '';
              } catch {
                existingContent = '';
              }
            }
            if (dayExists) {
              undoPageId = todayPageId;
              undoPreviousContent = existingContent;
            } else {
              createdPageId = todayPageId;
            }
            const nextContent = existingContent
              ? `${existingContent.trimEnd()}\n${bulletBody}`
              : bulletBody;
            await client.call('page.write', { pageId: todayPageId, content: nextContent });
            openedPageId = todayPageId;
          } else {
            const created = await client.call('page.create', { title: today });
            await client.call('page.write', {
              pageId: created.id,
              content: bulletBody,
            });
            openedPageId = created.id;
            createdPageId = created.id;
          }
        }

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
                try {
                  if (createdPageId) {
                    await client.call('page.delete', { pageId: createdPageId });
                  } else if (undoPageId !== undefined && undoPreviousContent !== undefined) {
                    await client.call('page.write', {
                      pageId: undoPageId,
                      content: undoPreviousContent,
                    });
                  }
                  await refreshCoreData();
                  pushToast({
                    id: `android-share-undone-${Date.now()}`,
                    message: t('androidShareUndone'),
                    tone: 'neutral',
                  });
                } catch {
                  // Ignore undo failures.
                }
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
    if (!head || shareSaving) return;
    setShareSaving(true);
    const defaultTarget =
      settings?.androidShareTargetMode === 'newNote' ? 'newPage' : 'journal';
    void saveShareRequest(
      {
        target: defaultTarget,
        title: head.subject?.trim() || t('androidShareTitlePlaceholder'),
        text: head.text ?? '',
        files: (head.files ?? []).filter((f) => !f.error),
      },
      { undoable: true },
    ).finally(() => {
      setShareSaving(false);
      setShareQueue((prev) => prev.slice(1));
    });
  }, [
    isAndroid,
    lockStatus.locked,
    settings?.androidShareImmediate,
    settings?.androidShareTargetMode,
    shareQueue,
    shareSaving,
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

  const activeShare = !settings?.androidShareImmediate ? shareQueue[0] ?? null : null;
  const todayLabel = new Date().toLocaleDateString(undefined, {
    weekday: 'long',
    month: 'long',
    day: 'numeric',
  });

  if (activeShare) {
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
            setShareQueue((prev) => prev.slice(1));
          } else {
            setShareError(result.error ?? 'error');
          }
        }}
        onClose={() => {
          setShareError(null);
          setShareQueue((prev) => prev.slice(1));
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
