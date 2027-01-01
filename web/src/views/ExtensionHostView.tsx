import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BrulionIcon, Button, EmptyState, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  extVmDispatchAction,
  extVmRenderView,
  isTauriRuntime,
  type DestinationKind,
  type ExtNodeDto,
  type ExtViewResultDto,
} from '@/rpc';
import { findViewReplacement } from '@/shell/destinations';
import { ExtensionViewRenderer } from '@/shell/ExtensionViewRenderer';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';

export interface ExtensionHostViewProps {
  extensionId: string;
  viewId?: string;
  /** Optional title fallback while the view loads. */
  title?: string;
  /** Set when this screen replaces a built-in destination via `brulion.app.replaceView`. */
  replacedBuiltin?: string;
  onUseBuiltin?: () => void;
}

export function ExtensionHostView({
  extensionId,
  viewId = 'main',
  title,
  replacedBuiltin,
  onUseBuiltin,
}: ExtensionHostViewProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const language = useAppStore((s) => s.language);
  const dark = useAppStore((s) => s.dark);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const extensions = useAppStore((s) => s.extensions);
  const extensionOverlay = useAppStore((s) => s.extensionOverlay);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const activePageId = useAppStore((s) => s.activePageId);
  const todayDate = useAppStore((s) => s.todaySummary?.date ?? s.calendarToday ?? '');
  const selectedCalendarDate = useAppStore((s) => s.selectedCalendarDate);
  const activeTag = useAppStore((s) => s.activeTag);
  const searchQuery = useAppStore((s) => s.searchQuery);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const openExtensionQuestion = useAppStore((s) => s.openExtensionQuestion);

  const replacementParams = useMemo<Record<string, unknown> | undefined>(() => {
    if (!replacedBuiltin) return undefined;
    const match = findViewReplacement({
      destination: replacedBuiltin as DestinationKind,
      overlay: extensionOverlay,
      extensions,
      restrictedMode,
    });
    const base =
      match &&
      typeof match === 'object' &&
      'params' in match &&
      match.params &&
      typeof match.params === 'object' &&
      !Array.isArray(match.params)
        ? (match.params as Record<string, unknown>)
        : {};
    const route: Record<string, unknown> = {};
    if (replacedBuiltin === 'journal') {
      const date = activePageId?.startsWith('journal:')
        ? activePageId.slice('journal:'.length)
        : todayDate;
      if (date) route.date = date;
    } else if (replacedBuiltin === 'calendar') {
      if (selectedCalendarDate) route.date = selectedCalendarDate;
    } else if (replacedBuiltin === 'tags') {
      if (activeTag) route.tag = activeTag;
    } else if (replacedBuiltin === 'search') {
      if (searchQuery) route.query = searchQuery;
    }
    const replaces = match?.builtin ?? (replacedBuiltin === 'journal' ? 'journals' : replacedBuiltin);
    return { ...base, ...route, replaces };
  }, [
    activePageId,
    activeTag,
    extensionOverlay,
    extensions,
    replacedBuiltin,
    restrictedMode,
    searchQuery,
    selectedCalendarDate,
    todayDate,
  ]);
  const replacementParamsRef = useRef(replacementParams);
  replacementParamsRef.current = replacementParams;
  const replacementParamsKey = useMemo(
    () => (replacementParams ? JSON.stringify(replacementParams) : ''),
    [replacementParams],
  );

  const [currentViewId, setCurrentViewId] = useState(viewId);
  const [result, setResult] = useState<ExtViewResultDto | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const renders = useLatestWins({ keepAfterUnmount: true });

  // Desktop Tauri uses persistent VmSession for both Luau and WASM (`wasm:*`) plugins.
  const useNativeLuauVm = isTauriRuntime();

  const renderView = useCallback(
    async (targetViewId: string, params?: Record<string, unknown>) => {
      if (!extensionId) return;
      const ticket = renders.begin();
      setBusy(true);
      try {
        if (useNativeLuauVm) {
          const res = await extVmRenderView({
            extensionId,
            viewId: targetViewId,
            locale: language,
            theme: dark ? 'dark' : 'light',
            params,
          });
          if (!ticket.isCurrent()) return;
          setResult(res);
          setCurrentViewId(res.viewId || targetViewId);
        } else if (client) {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId,
            viewId: targetViewId,
            ...(params ? { payload: params } : {}),
          });
          if (!ticket.isCurrent()) return;
          setResult({
            extensionId: res.extensionId,
            viewId: res.viewId,
            title: res.title,
            generation: res.generation ?? 0,
            error: res.error ?? undefined,
            root: res.root as unknown as ExtNodeDto,
            logs: res.logs,
            elapsedMs: res.durationMs,
          });
          setCurrentViewId(res.viewId || targetViewId);
        }
      } catch (err) {
        if (!ticket.isCurrent()) return;
        pushToast({
          id: `ext-host-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        if (ticket.isCurrent()) {
          setLoading(false);
          setBusy(false);
        }
      }
    },
    [client, dark, extensionId, language, pushToast, renders, useNativeLuauVm],
  );

  // Single authoritative effect on prop changes: clear stale result immediately, reset viewId,
  // and fetch the target screen without racing `openView(nextViewId, params)` calls.
  useEffect(() => {
    setResult(null);
    setCurrentViewId(viewId);
    setLoading(true);
    void renderView(viewId, replacementParamsRef.current);
  }, [extensionId, viewId, replacementParamsKey, renderView]);

  // The VM runs nothing while the app is locked: what met the lock (a request to the AI model, a
  // new look) is drawn again after the unlock.
  const wasLocked = useRef(locked);
  useEffect(() => {
    if (wasLocked.current && !locked) void renderView(currentViewId, replacementParamsRef.current);
    wasLocked.current = locked;
  }, [currentViewId, locked, renderView]);

  const handleAction = useCallback(
    async (
      actionId: string,
      payload?: Record<string, unknown>,
      formState?: Record<string, unknown>,
    ) => {
      if (!extensionId) return;
      const ticket = renders.begin();
      setBusy(true);
      try {
        // User formState overrides default action payload fields.
        const mergedPayload = { ...payload, ...formState };
        if (useNativeLuauVm) {
          const res = await extVmDispatchAction({
            extensionId,
            viewId: currentViewId,
            actionId,
            payload,
            formState,
          });
          if (!ticket.isCurrent()) return;
          setResult(res.view);
          setCurrentViewId(res.view.viewId || currentViewId);
          if (res.mutatedPaths.length > 0) {
            void refreshCoreData();
          }
          if (res.question) {
            openExtensionQuestion(res.question, {
              nativeVm: true,
              isWasm: Boolean(res.question.isWasm),
              onResolved: (resolved) => {
                void renderView(currentViewId, replacementParamsRef.current);
                if (resolved.mutatedPaths.length > 0) void refreshCoreData();
              },
            });
          } else if (res.error) {
            pushToast({
              id: `ext-act-err-${Date.now()}`,
              message: t('extensionsLiveActionError', { error: res.error }),
              tone: 'danger',
            });
          } else if (res.toast) {
            pushToast({
              id: `ext-act-toast-${Date.now()}`,
              message: res.toast,
              tone:
                res.toastTone === 'success' || res.toastTone === 'warning'
                  ? res.toastTone
                  : res.toastTone === 'error'
                    ? 'danger'
                    : 'neutral',
            });
          }
        } else if (client) {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId,
            viewId: currentViewId,
            action: actionId,
            payload: mergedPayload,
          });
          if (!ticket.isCurrent()) return;
          setResult({
            extensionId: res.extensionId,
            viewId: res.viewId,
            title: res.title,
            generation: res.generation ?? 0,
            error: res.error ?? undefined,
            root: res.root as unknown as ExtNodeDto,
            logs: res.logs,
            elapsedMs: res.durationMs,
          });
          if (res.question) {
            openExtensionQuestion(res.question);
          } else if (res.message) {
            pushToast({
              id: `ext-act-msg-${Date.now()}`,
              message: res.message,
              tone: res.ok ? 'neutral' : 'warning',
            });
          }
        }
      } catch (err) {
        if (!ticket.isCurrent()) return;
        pushToast({
          id: `ext-act-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        if (ticket.isCurrent()) {
          setBusy(false);
        }
      }
    },
    [
      client,
      currentViewId,
      extensionId,
      openExtensionQuestion,
      pushToast,
      refreshCoreData,
      renderView,
      renders,
      t,
      useNativeLuauVm,
    ],
  );

  const pluginGen = result?.generation ?? 0;

  return (
    <div
      className="view-container"
      data-testid="extension-host-view"
      data-extension-id={extensionId}
      data-view-id={currentViewId}
      data-plugin={extensionId || undefined}
      data-plugin-gen={extensionId ? String(pluginGen) : undefined}
      data-slot={replacedBuiltin || 'app.view'}
    >
      <header className="view-header">
        <div>
          <h1 className="view-title">{title ?? extensionId}</h1>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          {replacedBuiltin && onUseBuiltin ? (
            <Button
              variant="secondary"
              size="sm"
              data-testid="ext-replace-use-builtin"
              onClick={onUseBuiltin}
            >
              {t('extUseBuiltinView')}
            </Button>
          ) : null}
          <Button
            variant="ghost"
            size="sm"
            loading={busy}
            icon={<BrulionIcon name="refresh-cw" size={14} />}
            onClick={() => void renderView(currentViewId)}
          >
            {t('extensionsVmReloadBtn')}
          </Button>
        </div>
      </header>

      {loading && !result ? (
        <div style={{ padding: 32, display: 'flex', justifyContent: 'center' }}>
          <Spinner size={20} label={t('loading')} />
        </div>
      ) : result?.root ? (
        <ExtensionViewRenderer
          node={result.root}
          activeViewId={currentViewId}
          vaultPath={vaultPath}
          disabled={busy}
          pluginId={extensionId}
          pluginGen={pluginGen}
          slotId={replacedBuiltin || 'app.view'}
          onAction={(actionId, payload, formState) => void handleAction(actionId, payload, formState)}
          onOpenView={(nextViewId, params) => void renderView(nextViewId, params)}
          onRunCommand={(cmdId) => void runExtensionCommand(extensionId, cmdId)}
          onOpenPage={(page) => void openPage(page)}
          onOpenJournal={(date) => void navigate({ destination: 'journal', date })}
        />
      ) : (
        <EmptyState message={result?.error ?? t('extensionsEmpty')} />
      )}
    </div>
  );
}
