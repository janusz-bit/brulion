import { useCallback, useEffect, useMemo, useState } from 'react';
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

export interface PanelViewSpec {
  extensionId: string;
  extensionName: string;
  viewId: string;
  title: string;
  panel: 'page' | 'journal' | 'all';
}

/** Returns true when a rendered extension view tree has no visible content to show in a panel. */
export function isExtensionNodeEmpty(node: ExtNodeDto | null | undefined): boolean {
  if (!node) return true;
  const kind = (node as { type?: string }).type;
  if (kind === 'empty') return true;
  if (kind === 'stack' || kind === 'column' || kind === 'row' || kind === 'card' || kind === 'list') {
    const children = (node as { children?: ExtNodeDto[] }).children;
    if (!Array.isArray(children) || children.length === 0) return true;
    return children.every((child) => isExtensionNodeEmpty(child));
  }
  return false;
}

function PanelItem({
  spec,
  params,
  paramsKey,
}: {
  spec: PanelViewSpec;
  params: Record<string, unknown>;
  paramsKey: string;
}) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const language = useAppStore((s) => s.language);
  const dark = useAppStore((s) => s.dark);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const vaultRevision = useAppStore((s) => s.vaultRevision);
  const extensionsRevision = useAppStore((s) => s.extensionsRevision);
  const openPage = useAppStore((s) => s.openPage);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);

  const [result, setResult] = useState<ExtViewResultDto | null>(null);
  const [busy, setBusy] = useState(false);
  const useNativeVm = isTauriRuntime();

  const renderPanel = useCallback(
    async (viewId: string, nextParams: Record<string, unknown>) => {
      if (locked) {
        setResult(null);
        return;
      }
      setBusy(true);
      try {
        if (useNativeVm) {
          const res = await extVmRenderView({
            extensionId: spec.extensionId,
            viewId,
            locale: language,
            theme: dark ? 'dark' : 'light',
            params: nextParams,
          });
          setResult(res);
        } else if (client) {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId: spec.extensionId,
            viewId,
            payload: nextParams,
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
        }
      } catch {
        setResult(null);
      } finally {
        setBusy(false);
      }
    },
    [client, dark, language, locked, spec.extensionId, useNativeVm],
  );

  useEffect(() => {
    void renderPanel(spec.viewId, params);
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [spec.extensionId, spec.viewId, paramsKey, vaultRevision, extensionsRevision, locked, renderPanel]);

  const handleAction = useCallback(
    async (
      actionId: string,
      payload?: Record<string, unknown>,
      formState?: Record<string, unknown>,
    ) => {
      if (locked) return;
      setBusy(true);
      try {
        if (useNativeVm) {
          const res = await extVmDispatchAction({
            extensionId: spec.extensionId,
            viewId: spec.viewId,
            actionId,
            payload,
            formState,
          });
          setResult(res.view);
          if (res.mutatedPaths.length > 0) void refreshCoreData();
          if (res.error) {
            pushToast({
              id: `ext-panel-err-${Date.now()}`,
              message: t('extensionsLiveActionError', { error: res.error }),
              tone: 'danger',
            });
          }
        } else if (client) {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId: spec.extensionId,
            viewId: spec.viewId,
            action: actionId,
            payload: { ...params, ...payload, ...formState },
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
          void refreshCoreData();
        }
      } catch (err) {
        pushToast({
          id: `ext-panel-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setBusy(false);
      }
    },
    [client, locked, params, pushToast, refreshCoreData, spec.extensionId, spec.viewId, t, useNativeVm],
  );

  // Per docs/EXTENSIONS.md: omit panel sections when empty, failed, or locked (no dead empty tab).
  if (locked || !result || result.error || isExtensionNodeEmpty(result.root)) {
    return null;
  }

  return (
    <section
      className="inspector-section inspector-ext-panel"
      data-testid={`inspector-ext-panel-${spec.extensionId}-${spec.viewId}`}
    >
      <div className="inspector-section__head">
        <span>{spec.title || spec.extensionName}</span>
      </div>
      <ExtensionViewRenderer
        node={result.root}
        activeViewId={spec.viewId}
        vaultPath={vaultPath}
        disabled={busy}
        onAction={(actionId, payload, formState) => void handleAction(actionId, payload, formState)}
        onOpenView={(nextViewId, nextParams) => void renderPanel(nextViewId, { ...params, ...nextParams })}
        onRunCommand={(cmdId) => void runExtensionCommand(spec.extensionId, cmdId)}
        onOpenPage={(target) => void openPage(target)}
      />
    </section>
  );
}

export interface InspectorExtensionPanelsProps {
  /** True when the journal stream or a daily note is shown. */
  isJournal: boolean;
  /** True when an ordinary page is shown. */
  isPage: boolean;
  pageTitle?: string;
  pagePath?: string;
  date?: string;
}

export function InspectorExtensionPanels({
  isJournal,
  isPage,
  pageTitle,
  pagePath,
  date,
}: InspectorExtensionPanelsProps) {
  const extensions = useAppStore((s) => s.extensions);
  const locked = useAppStore((s) => s.lockStatus.locked);

  const panels = useMemo<PanelViewSpec[]>(() => {
    if (locked || (!isJournal && !isPage)) return [];
    const out: PanelViewSpec[] = [];
    for (const ext of extensions) {
      if (!ext.enabled || !ext.trusted || !ext.views) continue;
      for (const view of ext.views) {
        const placement = view.panel;
        if (placement !== 'page' && placement !== 'journal' && placement !== 'all') continue;
        const matches =
          placement === 'all' ||
          (placement === 'journal' && isJournal) ||
          (placement === 'page' && isPage && !isJournal);
        if (!matches) continue;
        out.push({
          extensionId: ext.id,
          extensionName: ext.name,
          viewId: view.id,
          title: view.title || ext.name,
          panel: placement,
        });
      }
    }
    return out;
  }, [extensions, isJournal, isPage, locked]);

  const params = useMemo<Record<string, unknown>>(() => {
    const out: Record<string, unknown> = {};
    if (pageTitle) out.page = pageTitle;
    if (pagePath) out.path = pagePath;
    if (date) out.date = date;
    return out;
  }, [date, pagePath, pageTitle]);

  const paramsKey = useMemo(() => JSON.stringify(params), [params]);

  if (panels.length === 0) return null;

  return (
    <>
      {panels.map((spec) => (
        <PanelItem
          key={`${spec.extensionId}/${spec.viewId}`}
          spec={spec}
          params={params}
          paramsKey={paramsKey}
        />
      ))}
    </>
  );
}
