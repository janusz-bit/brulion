import { AlertTriangle, Lock, Power, Puzzle } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  extVmDispatchAction,
  extVmRenderView,
  isTauriRuntime,
  type ExtNodeDto,
  type ExtViewResultDto,
  type RichExtensionViewBlock,
} from '@/rpc';
import { ExtensionViewRenderer } from '@/shell/ExtensionViewRenderer';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';

export interface ParsedExtensionViewSpec {
  extensionId: string;
  viewId: string;
  params: Record<string, string>;
  error?: string;
}

/** Pure-TS mirror of `rich_blocks::parse_extension_view_block` so ```view blocks never stall. */
export function parseExtensionViewBlockSource(source: string): ParsedExtensionViewSpec {
  const params: Record<string, string> = {};
  const lines = source
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  const header = lines[0];
  if (!header) {
    return {
      extensionId: '',
      viewId: '',
      params,
      error: 'Missing extension/view header.',
    };
  }
  const slashIdx = header.indexOf('/');
  if (slashIdx < 0) {
    return {
      extensionId: header,
      viewId: '',
      params,
      error: 'Expected <extension>/<view> on the first line.',
    };
  }
  const extensionId = header.slice(0, slashIdx).trim();
  const viewId = header.slice(slashIdx + 1).trim();
  if (!extensionId || !viewId) {
    return {
      extensionId,
      viewId,
      params,
      error: 'Expected <extension>/<view> on the first line.',
    };
  }
  for (let i = 1; i < lines.length; i += 1) {
    const line = lines[i]!;
    const colonIdx = line.indexOf(':');
    if (colonIdx <= 0) continue;
    const key = line.slice(0, colonIdx).trim();
    if (!key) continue;
    params[key] = line.slice(colonIdx + 1).trim();
  }
  return { extensionId, viewId, params };
}

function extractJournalDate(pagePath?: string): string | undefined {
  if (!pagePath) return undefined;
  const m = /(\d{4}-\d{2}-\d{2})/.exec(pagePath);
  return m ? m[1] : undefined;
}

export interface InlineExtensionViewBlockProps {
  source: string;
  parsed?: RichExtensionViewBlock;
  pageId?: string;
  pageTitle?: string;
  onOpenPage?: (pageId: string) => void;
}

export function InlineExtensionViewBlock({
  source,
  parsed,
  pageId,
  pageTitle,
  onOpenPage,
}: InlineExtensionViewBlockProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const language = useAppStore((s) => s.language);
  const dark = useAppStore((s) => s.dark);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const extensions = useAppStore((s) => s.extensions);
  const vaultRevision = useAppStore((s) => s.vaultRevision);
  const extensionsRevision = useAppStore((s) => s.extensionsRevision);
  const toggleExtension = useAppStore((s) => s.toggleExtension);
  const openExtensionApproval = useAppStore((s) => s.openExtensionApproval);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const navigate = useAppStore((s) => s.navigate);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const openPageStore = useAppStore((s) => s.openPage);
  const pushToast = useAppStore((s) => s.pushToast);

  const spec = useMemo<ParsedExtensionViewSpec>(() => {
    if (parsed) {
      return {
        extensionId: parsed.extensionId,
        viewId: parsed.viewId,
        params: parsed.params ?? {},
        ...(parsed.error ? { error: parsed.error } : {}),
      };
    }
    return parseExtensionViewBlockSource(source);
  }, [parsed, source]);

  const ext = useMemo(
    () =>
      spec.extensionId
        ? extensions.find(
            (item) =>
              item.id === spec.extensionId ||
              item.id.toLowerCase() === spec.extensionId.toLowerCase(),
          )
        : undefined,
    [extensions, spec.extensionId],
  );

  const mergedParams = useMemo<Record<string, unknown>>(() => {
    const out: Record<string, unknown> = {};
    if (pageTitle) out.page = pageTitle;
    if (pageId) out.path = pageId;
    const date = extractJournalDate(pageId);
    if (date) out.date = date;
    // Block-level `key: value` params override defaults per docs/EXTENSIONS.md.
    for (const [k, v] of Object.entries(spec.params)) {
      out[k] = v;
    }
    return out;
  }, [pageId, pageTitle, spec.params]);

  const paramsKey = useMemo(() => JSON.stringify(mergedParams), [mergedParams]);
  const [currentViewId, setCurrentViewId] = useState(spec.viewId);
  const [viewResult, setViewResult] = useState<ExtViewResultDto | null>(null);
  const [busy, setBusy] = useState(false);
  const renders = useLatestWins({ keepAfterUnmount: true });
  const useNativeVm = isTauriRuntime();

  const canRender =
    !locked && !spec.error && Boolean(spec.extensionId && spec.viewId && ext?.enabled && ext?.trusted);

  const renderView = useCallback(
    async (targetViewId: string, paramsObj: Record<string, unknown>) => {
      if (!spec.extensionId || !targetViewId) return;
      const ticket = renders.begin();
      setBusy(true);
      try {
        if (useNativeVm) {
          const res = await extVmRenderView({
            extensionId: spec.extensionId,
            viewId: targetViewId,
            locale: language,
            theme: dark ? 'dark' : 'light',
            params: paramsObj,
          });
          if (!ticket.isCurrent()) return;
          setViewResult(res);
          setCurrentViewId(res.viewId || targetViewId);
        } else if (client) {
          const res = await client.call('extensions.sandboxRenderView', {
            extensionId: spec.extensionId,
            viewId: targetViewId,
            payload: paramsObj,
          });
          if (!ticket.isCurrent()) return;
          setViewResult({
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
        const msg = err instanceof Error ? err.message : String(err);
        setViewResult({
          extensionId: spec.extensionId,
          viewId: targetViewId,
          title: ext?.name ?? spec.extensionId,
          error: msg,
          root: { type: 'alert', title: spec.extensionId, text: msg, tone: 'danger' },
          logs: [],
          elapsedMs: 0,
        });
      } finally {
        if (ticket.isCurrent()) setBusy(false);
      }
    },
    [client, dark, ext?.name, language, renders, spec.extensionId, useNativeVm],
  );

  useEffect(() => {
    setCurrentViewId(spec.viewId);
    if (!canRender) {
      setViewResult(null);
      return;
    }
    void renderView(spec.viewId, mergedParams);
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [canRender, spec.extensionId, spec.viewId, paramsKey, vaultRevision, extensionsRevision, renderView]);

  const handleAction = useCallback(
    async (
      actionId: string,
      payload?: Record<string, unknown>,
      formState?: Record<string, unknown>,
    ) => {
      if (!canRender) return;
      const ticket = renders.begin();
      setBusy(true);
      try {
        if (useNativeVm) {
          const res = await extVmDispatchAction({
            extensionId: spec.extensionId,
            viewId: currentViewId || spec.viewId,
            actionId,
            payload,
            formState,
          });
          if (!ticket.isCurrent()) return;
          setViewResult(res.view);
          if (res.mutatedPaths.length > 0) void refreshCoreData();
          if (res.error) {
            pushToast({
              id: `ext-view-err-${Date.now()}`,
              message: t('extensionsLiveActionError', { error: res.error }),
              tone: 'danger',
            });
          } else if (res.toast) {
            pushToast({
              id: `ext-view-toast-${Date.now()}`,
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
            extensionId: spec.extensionId,
            viewId: currentViewId || spec.viewId,
            action: actionId,
            payload: { ...mergedParams, ...payload, ...formState },
          });
          if (!ticket.isCurrent()) return;
          setViewResult({
            extensionId: res.extensionId,
            viewId: res.viewId,
            title: res.title,
            generation: res.generation ?? 0,
            error: res.error ?? undefined,
            root: res.root as unknown as ExtNodeDto,
            logs: res.logs,
            elapsedMs: res.durationMs,
          });
          if (res.message) {
            pushToast({
              id: `ext-view-msg-${Date.now()}`,
              message: res.message,
              tone: res.ok ? 'neutral' : 'warning',
            });
          }
          void refreshCoreData();
        }
      } catch (err) {
        if (!ticket.isCurrent()) return;
        pushToast({
          id: `ext-view-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        if (ticket.isCurrent()) setBusy(false);
      }
    },
    [
      canRender,
      client,
      currentViewId,
      mergedParams,
      pushToast,
      refreshCoreData,
      renders,
      spec.extensionId,
      spec.viewId,
      t,
      useNativeVm,
    ],
  );

  if (spec.error) {
    return (
      <div className="rich-error-banner" role="alert" data-testid="inline-ext-view-invalid">
        <AlertTriangle size={14} aria-hidden="true" />
        <span>{t('extViewInvalidHeader', { error: spec.error })}</span>
      </div>
    );
  }

  if (locked) {
    return (
      <div className="rbv-empty" data-testid="inline-ext-view-locked">
        <Lock size={14} aria-hidden="true" />
        <span>{t('extViewLocked')}</span>
      </div>
    );
  }

  if (!ext) {
    return (
      <div className="rich-error-banner" role="alert" data-testid="inline-ext-view-unknown">
        <Puzzle size={14} aria-hidden="true" />
        <span>{t('extViewUnknown', { name: `${spec.extensionId}/${spec.viewId}` })}</span>
        <Button size="sm" variant="secondary" onClick={() => void navigate({ destination: 'extensions' })}>
          {t('extMacroOpenExtensions')}
        </Button>
      </div>
    );
  }

  if (!ext.enabled) {
    return (
      <div className="rich-error-banner" role="status" data-testid="inline-ext-view-off">
        <Power size={14} aria-hidden="true" />
        <span>{t('extViewOff', { name: ext.name })}</span>
        <Button size="sm" variant="primary" onClick={() => void toggleExtension(ext.id, true)}>
          {t('extMacroSwitchOn')}
        </Button>
      </div>
    );
  }

  if (!ext.trusted) {
    return (
      <div className="rich-error-banner" role="status" data-testid="inline-ext-view-pending">
        <Lock size={14} aria-hidden="true" />
        <span>{t('extViewPending', { name: ext.name })}</span>
        <Button size="sm" variant="primary" onClick={() => openExtensionApproval(ext.id)}>
          {t('extMacroRun')}
        </Button>
      </div>
    );
  }

  if (!viewResult) {
    return (
      <div className="rbv-empty" data-testid="inline-ext-view-loading">
        {t('richInlineLoading')}
      </div>
    );
  }

  if (viewResult.error) {
    return (
      <div className="rich-error-banner" role="alert" data-testid="inline-ext-view-error">
        <AlertTriangle size={14} aria-hidden="true" />
        <span>{viewResult.error}</span>
      </div>
    );
  }

  const pluginGen = viewResult.generation ?? 0;

  return (
    <div
      className="inline-ext-view"
      data-testid="inline-ext-view-rendered"
      data-plugin={ext.id}
      data-plugin-gen={String(pluginGen)}
      data-slot="note.blockRenderer"
    >
      <ExtensionViewRenderer
        node={viewResult.root}
        activeViewId={currentViewId || spec.viewId}
        vaultPath={vaultPath}
        disabled={busy}
        pluginId={ext.id}
        pluginGen={pluginGen}
        slotId="note.blockRenderer"
        onAction={(actionId, payload, formState) => void handleAction(actionId, payload, formState)}
        onOpenView={(nextViewId, nextParams) => {
          setCurrentViewId(nextViewId);
          void renderView(nextViewId, { ...mergedParams, ...nextParams });
        }}
        onRunCommand={(cmdId) => void runExtensionCommand(ext.id, cmdId)}
        onOpenPage={(target) => void (onOpenPage ? onOpenPage(target) : openPageStore(target))}
      />
    </div>
  );
}
