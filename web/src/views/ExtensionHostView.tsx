import { useCallback, useEffect, useState } from 'react';
import { BrulionIcon, Button, EmptyState, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  extVmDispatchAction,
  extVmRenderView,
  isTauriRuntime,
  type ExtNodeDto,
  type ExtViewResultDto,
} from '@/rpc';
import { ExtensionViewRenderer } from '@/shell/ExtensionViewRenderer';
import { useAppStore } from '@/store/appStore';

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
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);

  const [currentViewId, setCurrentViewId] = useState(viewId);
  const [result, setResult] = useState<ExtViewResultDto | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setCurrentViewId(viewId);
  }, [extensionId, viewId]);

  const useNativeLuauVm = isTauriRuntime() && !extensionId.startsWith('wasm:');

  const renderView = useCallback(
    async (targetViewId: string, params?: Record<string, unknown>) => {
      if (!extensionId) return;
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
          setResult(res);
          setCurrentViewId(res.viewId || targetViewId);
        } else if (client) {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId,
            viewId: targetViewId,
            ...(params ? { payload: params } : {}),
          });
          setResult({
            extensionId: res.extensionId,
            viewId: res.viewId,
            title: res.title,
            error: res.error ?? undefined,
            root: res.root as unknown as ExtNodeDto,
            logs: res.logs,
            elapsedMs: res.durationMs,
          });
          setCurrentViewId(res.viewId || targetViewId);
        }
      } catch (err) {
        pushToast({
          id: `ext-host-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setLoading(false);
        setBusy(false);
      }
    },
    [client, dark, extensionId, language, pushToast, useNativeLuauVm],
  );

  useEffect(() => {
    setLoading(true);
    void renderView(currentViewId);
  }, [extensionId, currentViewId, renderView]);

  const handleAction = useCallback(
    async (
      actionId: string,
      payload?: Record<string, unknown>,
      formState?: Record<string, unknown>,
    ) => {
      if (!extensionId) return;
      setBusy(true);
      try {
        const mergedPayload = { ...formState, ...payload };
        if (useNativeLuauVm) {
          const res = await extVmDispatchAction({
            extensionId,
            viewId: currentViewId,
            actionId,
            payload,
            formState,
          });
          setResult(res.view);
          setCurrentViewId(res.view.viewId || currentViewId);
          if (res.mutatedPaths.length > 0) {
            void refreshCoreData();
          }
          if (res.toast) {
            pushToast({
              id: `ext-act-toast-${Date.now()}`,
              message: res.toast,
              tone: 'neutral',
            });
          }
        } else if (client) {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId,
            viewId: currentViewId,
            action: actionId,
            payload: mergedPayload,
          });
          setResult({
            extensionId: res.extensionId,
            viewId: res.viewId,
            title: res.title,
            error: res.error ?? undefined,
            root: res.root as unknown as ExtNodeDto,
            logs: res.logs,
            elapsedMs: res.durationMs,
          });
          if (res.message) {
            pushToast({
              id: `ext-act-msg-${Date.now()}`,
              message: res.message,
              tone: res.ok ? 'neutral' : 'warning',
            });
          }
        }
      } catch (err) {
        pushToast({
          id: `ext-act-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setBusy(false);
      }
    },
    [client, currentViewId, extensionId, pushToast, refreshCoreData, useNativeLuauVm],
  );

  return (
    <div
      className="view-container"
      data-testid="extension-host-view"
      data-extension-id={extensionId}
      data-view-id={currentViewId}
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
