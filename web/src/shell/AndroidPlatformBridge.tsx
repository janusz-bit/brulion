import { useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '@/i18n/useI18n';
import {
  publishAndroidWidgetSnapshot,
  refreshAndroidShortcuts,
  setAndroidAgentService,
  setAndroidSecureWindow,
  subscribeAndroidAutomationUri,
  subscribeAndroidShare,
  subscribeAndroidWidgetInbox,
  takeAndroidAutomationUri,
  takeAndroidSharePayload,
  takeAndroidWidgetInbox,
  type AndroidSharePayload,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  AndroidShareSheet,
  type AndroidInboxSummaryItem,
  type AndroidShareSaveRequest,
} from './AndroidShareSheet';

function formatShareContent(req: AndroidShareSaveRequest): string {
  const lines: string[] = [];
  const trimmed = req.text.trim();
  if (trimmed) {
    lines.push(trimmed);
  } else if (req.url) {
    lines.push(req.url);
  }
  for (const file of req.files) {
    const label = file.name || file.path || 'attachment';
    if (file.path) {
      lines.push(`- [${label}](${file.path})`);
    } else {
      lines.push(`- ${label}`);
    }
  }
  return lines.join('\n').trim();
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
  const drainWidgetInbox = useCallback(async () => {
    if (!isAndroid || !client || !vaultPath || lockStatus.locked) return;
    try {
      const inbox = await takeAndroidWidgetInbox();
      if (inbox.pendingCount <= 0 && inbox.doneKeys.length === 0) return;
      const applied = await client.call('widgets.applyInbox', {
        actionsJson: inbox.actionsJson,
        doneKeys: inbox.doneKeys,
      });
      const totalOk = applied.added + applied.doneToggled;
      if (applied.failed > 0) {
        failedRetryRef.current = { actionsJson: inbox.actionsJson, doneKeys: inbox.doneKeys };
        const items: AndroidInboxSummaryItem[] = [
          ...(totalOk > 0
            ? [
                {
                  id: 'ok-summary',
                  kind: 'task' as const,
                  text: t('androidShareInboxDone', { count: totalOk }),
                  ok: true,
                },
              ]
            : []),
          ...applied.errors.map((errMsg, idx) => ({
            id: `err-${idx}`,
            kind: 'automation' as const,
            text: errMsg,
            ok: false,
            error: errMsg,
          })),
        ];
        setSummaryItems(items);
        setSummaryOpen(true);
      } else if (totalOk > 0) {
        pushToast({
          id: `android-widget-inbox-${Date.now()}`,
          message: t('androidShareInboxDone', { count: totalOk }),
          tone: 'success',
        });
      }
      if (totalOk > 0) {
        await refreshCoreData();
        await publishWidgets();
      }
    } catch {
      // Ignore transient inbox drain errors.
    }
  }, [isAndroid, client, vaultPath, lockStatus.locked, pushToast, refreshCoreData, publishWidgets, t]);

  useEffect(() => {
    if (!isAndroid || lockStatus.locked) return;
    void drainWidgetInbox();
    return subscribeAndroidWidgetInbox(() => {
      void drainWidgetInbox();
    });
  }, [isAndroid, lockStatus.locked, drainWidgetInbox]);

  // 6. Save a share request into Journal, New page, or Current page (with optional Undo support).
  const saveShareRequest = useCallback(
    async (
      req: AndroidShareSaveRequest,
      options: { undoable?: boolean } = {},
    ): Promise<{ ok: boolean; error?: string }> => {
      if (!client) return { ok: false, error: 'Client not ready' };
      const body = formatShareContent(req);
      if (!body) return { ok: false, error: t('androidShareUnsupported') };

      try {
        let openedPageId: string | undefined;
        let savedTitle = '';
        let undoPageId: string | undefined;
        let undoPreviousContent: string | undefined;
        let createdPageId: string | undefined;

        if (req.target === 'newPage') {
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
          undoPageId = activePage.id;
          undoPreviousContent = activePage.content;
          const nextContent = activePage.content
            ? `${activePage.content.trimEnd()}\n\n${body}\n`
            : `${body}\n`;
          await client.call('page.write', { pageId: activePage.id, content: nextContent });
          openedPageId = activePage.id;
          savedTitle = activePage.title;
        } else {
          const today = new Date().toISOString().slice(0, 10);
          const journal = await client.call('journal.list', { limit: 1 });
          const todayPageId =
            journal.days.find((d) => d.isToday || d.date === today)?.pageId ??
            journal.days[0]?.pageId;
          if (todayPageId) {
            const page = await client.call('page.read', { pageId: todayPageId });
            undoPageId = page.id;
            undoPreviousContent = page.content;
            const nextContent = page.content
              ? `${page.content.trimEnd()}\n- ${body.replace(/\n/g, '\n  ')}\n`
              : `- ${body.replace(/\n/g, '\n  ')}\n`;
            await client.call('page.write', { pageId: page.id, content: nextContent });
            openedPageId = page.id;
          } else {
            const created = await client.call('page.create', { title: today });
            await client.call('page.write', {
              pageId: created.id,
              content: `- ${body.replace(/\n/g, '\n  ')}\n`,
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

  // 8. Route incoming brulion:// automation deep links.
  const handleAutomationUri = useCallback(
    async (uri: string) => {
      try {
        const parsed = new URL(uri);
        const host = parsed.hostname.toLowerCase();
        const path = parsed.pathname.replace(/^\/+/, '').toLowerCase();
        const action = host || path;
        const textParam = (
          parsed.searchParams.get('text') ??
          parsed.searchParams.get('content') ??
          ''
        ).trim();
        const pageParam = (
          parsed.searchParams.get('page') ??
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
          const match = allPages.find(
            (p) => p.id === pageParam || p.title.toLowerCase() === pageParam.toLowerCase(),
          );
          await openPage(match ? match.id : pageParam);
        } else if (
          action === 'add-task' ||
          action === 'add-note' ||
          action === 'capture' ||
          action === 'new'
        ) {
          const formatted =
            action === 'add-task' && textParam && !textParam.startsWith('TODO ')
              ? `TODO ${textParam}`
              : textParam;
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
        onRetryFailed={async () => {
          const retry = failedRetryRef.current;
          if (!client || !retry) return;
          const res = await client.call('widgets.applyInbox', retry);
          if (res.failed === 0) {
            failedRetryRef.current = null;
            setSummaryOpen(false);
            setSummaryItems([]);
            await refreshCoreData();
          }
        }}
        onClose={() => {
          setSummaryOpen(false);
          setSummaryItems([]);
        }}
      />
    );
  }

  return null;
}
