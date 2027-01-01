import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react';
import {
  diagLogEvent,
  extVmDispatchAction,
  extVmRenderView,
  isTauriRuntime,
  type ExtNodeDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { ExtensionViewRenderer, type RenderableExtNode } from './ExtensionViewRenderer';
import {
  getOverlayDecorators,
  MAX_WRAP_DEPTH,
  resolveChainSlot,
  resolveKeyedSlot,
  resolveWrapSlot,
  type SlotDecoratorEntry,
} from './slotResolver';

/** Hard timeout for decorator view execution before falling back to `<BuiltIn />`. */
export const DECORATOR_RENDER_TIMEOUT_MS = 5000;

export function slotModifierClass(slot: string): string {
  switch (slot) {
    case 'page.header':
      return 'ext-slot--page-header';
    case 'page.footer':
      return 'ext-slot--page-footer';
    case 'agents.composer.controls':
      return 'ext-slot--composer-controls';
    case 'agents.composer.below':
      return 'ext-slot--composer-below';
    default:
      return `ext-slot--${slot.replace(/[^a-zA-Z0-9_-]+/g, '-').toLowerCase()}`;
  }
}

function asPlainObject(value: unknown): Record<string, unknown> {
  if (typeof value === 'object' && value !== null && !Array.isArray(value)) {
    return value as Record<string, unknown>;
  }
  return {};
}

function withTimeout<T>(promise: Promise<T>, timeoutMs: number, label: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error(`Decorator render timed out after ${timeoutMs}ms (${label})`));
    }, timeoutMs);
    promise.then(
      (value) => {
        clearTimeout(timer);
        resolve(value);
      },
      (err) => {
        clearTimeout(timer);
        reject(err);
      },
    );
  });
}

interface RenderedDecoratorView {
  root: RenderableExtNode;
  viewId: string;
  generation: number;
}

async function fetchDecoratorView(options: {
  decorator: SlotDecoratorEntry;
  viewId: string;
  params: Record<string, unknown>;
  language: string;
  dark: boolean;
  client: ReturnType<typeof useAppStore.getState>['client'];
  timeoutMs: number;
}): Promise<RenderedDecoratorView> {
  const { decorator, viewId, params, language, dark, client, timeoutMs } = options;
  const label = `${decorator.extension}/${viewId}`;

  if (isTauriRuntime()) {
    const res = await withTimeout(
      extVmRenderView({
        extensionId: decorator.extension,
        viewId,
        locale: language,
        theme: dark ? 'dark' : 'light',
        params,
      }),
      timeoutMs,
      label,
    );
    if (res.error) {
      throw new Error(res.error);
    }
    if (!res.root) {
      throw new Error(`Decorator returned empty root (${label})`);
    }
    return {
      root: res.root,
      viewId: res.viewId || viewId,
      generation: res.generation ?? decorator.generation ?? 0,
    };
  }

  if (!client) {
    throw new Error(`RPC client unavailable for decorator (${label})`);
  }

  const res = await withTimeout(
    client.call('extensions.sandboxRenderView', {
      extensionId: decorator.extension,
      viewId,
      payload: params,
    }),
    timeoutMs,
    label,
  );
  if (res.error || res.ok === false) {
    throw new Error(res.error || `Decorator failed (${label})`);
  }
  if (!res.root) {
    throw new Error(`Decorator returned empty root (${label})`);
  }
  return {
    root: res.root as unknown as ExtNodeDto,
    viewId: res.viewId || viewId,
    generation: res.generation ?? decorator.generation ?? 0,
  };
}

interface DecoratorViewHostProps {
  decorator: SlotDecoratorEntry;
  slot: string;
  params: Record<string, unknown>;
  depth?: number;
  entryKey?: string;
  testId: string;
  className?: string;
  timeoutMs: number;
  builtinContent: ReactNode;
}

function DecoratorViewHost({
  decorator,
  slot,
  params,
  depth,
  entryKey,
  testId,
  className,
  timeoutMs,
  builtinContent,
}: DecoratorViewHostProps) {
  const client = useAppStore((s) => s.client);
  const language = useAppStore((s) => s.language);
  const dark = useAppStore((s) => s.dark);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const vaultRevision = useAppStore((s) => s.vaultRevision);
  const extensionsRevision = useAppStore((s) => s.extensionsRevision);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);

  const mergedParams = useMemo<Record<string, unknown>>(
    () => ({
      ...asPlainObject(decorator.params),
      ...params,
      slot,
      ...(entryKey !== undefined ? { entryKey } : {}),
    }),
    [decorator.params, entryKey, params, slot],
  );
  const paramsKey = useMemo(() => JSON.stringify(mergedParams), [mergedParams]);

  const [rendered, setRendered] = useState<RenderedDecoratorView | null>(null);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [activeViewId, setActiveViewId] = useState(decorator.view);
  const renders = useLatestWins({ keepAfterUnmount: true });

  const loadView = useCallback(
    async (targetViewId: string, viewParams: Record<string, unknown>) => {
      const ticket = renders.begin();
      setBusy(true);
      try {
        const next = await fetchDecoratorView({
          decorator,
          viewId: targetViewId,
          params: viewParams,
          language,
          dark,
          client,
          timeoutMs,
        });
        if (!ticket.isCurrent()) return;
        setFailed(false);
        setRendered(next);
        setActiveViewId(next.viewId);
      } catch (err) {
        if (!ticket.isCurrent()) return;
        const message = err instanceof Error ? err.message : String(err);
        setFailed(true);
        setRendered(null);
        void diagLogEvent(
          'plugin-slot',
          'warning',
          `Fallback to built-in for slot=${slot} plugin=${decorator.extension} view=${targetViewId}: ${message}`,
        );
      } finally {
        if (ticket.isCurrent()) setBusy(false);
      }
    },
    [client, dark, decorator, language, renders, slot, timeoutMs],
  );

  useEffect(() => {
    setActiveViewId(decorator.view);
    setFailed(false);
    void loadView(decorator.view, mergedParams);
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [
    decorator.extension,
    decorator.id,
    decorator.view,
    decorator.generation,
    paramsKey,
    vaultRevision,
    extensionsRevision,
    loadView,
  ]);

  const handleAction = useCallback(
    async (
      actionId: string,
      payload?: Record<string, unknown>,
      formState?: Record<string, unknown>,
    ) => {
      const ticket = renders.begin();
      setBusy(true);
      try {
        if (isTauriRuntime()) {
          const res = await withTimeout(
            extVmDispatchAction({
              extensionId: decorator.extension,
              viewId: activeViewId || decorator.view,
              actionId,
              payload,
              formState,
            }),
            timeoutMs,
            `${decorator.extension}/${activeViewId}:${actionId}`,
          );
          if (!ticket.isCurrent()) return;
          if (res.mutatedPaths.length > 0) void refreshCoreData();
          if (res.error) {
            void diagLogEvent(
              'plugin-slot',
              'warning',
              `Decorator action error slot=${slot} plugin=${decorator.extension}: ${res.error}`,
            );
            return;
          }
          if (res.view?.root && !res.view.error) {
            setRendered({
              root: res.view.root,
              viewId: res.view.viewId || activeViewId,
              generation: res.view.generation ?? decorator.generation ?? 0,
            });
          }
          if (res.toast) {
            pushToast({
              id: `ext-slot-toast-${Date.now()}`,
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
          const res = await withTimeout(
            client.call('extensions.sandboxRenderView', {
              extensionId: decorator.extension,
              viewId: activeViewId || decorator.view,
              action: actionId,
              payload: { ...mergedParams, ...payload, ...formState },
            }),
            timeoutMs,
            `${decorator.extension}/${activeViewId}:${actionId}`,
          );
          if (!ticket.isCurrent()) return;
          if (res.error || !res.root) {
            void diagLogEvent(
              'plugin-slot',
              'warning',
              `Decorator sandbox action failed slot=${slot} plugin=${decorator.extension}: ${res.error ?? 'empty root'}`,
            );
            return;
          }
          setRendered({
            root: res.root as unknown as ExtNodeDto,
            viewId: res.viewId || activeViewId,
            generation: res.generation ?? decorator.generation ?? 0,
          });
          if (res.message) {
            pushToast({
              id: `ext-slot-msg-${Date.now()}`,
              message: res.message,
              tone: res.ok ? 'neutral' : 'warning',
            });
          }
          void refreshCoreData();
        }
      } catch (err) {
        if (!ticket.isCurrent()) return;
        void diagLogEvent(
          'plugin-slot',
          'warning',
          `Decorator action threw slot=${slot} plugin=${decorator.extension}: ${err instanceof Error ? err.message : String(err)}`,
        );
      } finally {
        if (ticket.isCurrent()) setBusy(false);
      }
    },
    [
      activeViewId,
      client,
      decorator.extension,
      decorator.generation,
      decorator.view,
      mergedParams,
      pushToast,
      refreshCoreData,
      renders,
      slot,
      timeoutMs,
    ],
  );

  // While loading or after a trap/timeout/error, keep the built-in subtree visible without flash.
  if (failed || !rendered) {
    return <>{builtinContent}</>;
  }

  return (
    <div
      className={`ext-slot-boundary ${slotModifierClass(slot)} ${className ?? ''}`.trim()}
      data-slot={slot}
      data-plugin={decorator.extension}
      data-plugin-gen={String(rendered.generation)}
      data-wrap-depth={depth !== undefined ? String(depth) : undefined}
      data-entry-key={entryKey}
      data-testid={testId}
    >
      <ExtensionViewRenderer
        node={rendered.root}
        activeViewId={rendered.viewId}
        vaultPath={vaultPath}
        disabled={busy}
        pluginId={decorator.extension}
        pluginGen={rendered.generation}
        slotId={slot}
        wrapDepth={depth ?? 0}
        renderBuiltinSlot={() => builtinContent}
        fallbackOnError={builtinContent}
        onAction={(actionId, payload, formState) => void handleAction(actionId, payload, formState)}
        onOpenView={(nextViewId, nextParams) => {
          setActiveViewId(nextViewId);
          void loadView(nextViewId, { ...mergedParams, ...nextParams });
        }}
        onRunCommand={(cmdId) => void runExtensionCommand(decorator.extension, cmdId)}
        onOpenPage={(target) => void openPage(target)}
        onOpenJournal={(date) => void navigate({ destination: 'journal', date })}
      />
    </div>
  );
}

export interface ExtensionWrapSlotProps {
  slot: string;
  params?: Record<string, unknown>;
  className?: string;
  timeoutMs?: number;
  children?: ReactNode;
}

const EMPTY_PARAMS: Record<string, unknown> = {};

function WrapChainRecursive({
  chain,
  index,
  visited,
  slot,
  params,
  className,
  timeoutMs,
  children,
}: {
  chain: readonly SlotDecoratorEntry[];
  index: number;
  visited: ReadonlySet<string>;
  slot: string;
  params: Record<string, unknown>;
  className?: string;
  timeoutMs: number;
  children?: ReactNode;
}) {
  if (index >= chain.length || index >= MAX_WRAP_DEPTH) {
    return <>{children}</>;
  }
  const dec = chain[index]!;
  const cycleKey = `${dec.extension}\0${dec.view}`;
  if (visited.has(cycleKey)) {
    return (
      <WrapChainRecursive
        chain={chain}
        index={index + 1}
        visited={visited}
        slot={slot}
        params={params}
        className={className}
        timeoutMs={timeoutMs}
      >
        {children}
      </WrapChainRecursive>
    );
  }
  const nextVisited = new Set(visited);
  nextVisited.add(cycleKey);

  const innerNode = (
    <WrapChainRecursive
      chain={chain}
      index={index + 1}
      visited={nextVisited}
      slot={slot}
      params={params}
      className={className}
      timeoutMs={timeoutMs}
    >
      {children}
    </WrapChainRecursive>
  );

  return (
    <DecoratorViewHost
      decorator={dec}
      slot={slot}
      params={params}
      depth={index}
      testId={`ext-wrap-${slot}-${dec.id}`}
      className={className}
      timeoutMs={timeoutMs}
      builtinContent={innerNode}
    />
  );
}

/**
 * Wraps a built-in UI subtree with active `wrap` decorators ordered outer-to-inner
 * (up to `MAX_WRAP_DEPTH = 4` with cycle guard, timeout, and automatic trap fallback).
 * Renders `children` directly with zero wrapper DOM when no decorator is active.
 */
export function ExtensionWrapSlot({
  slot,
  params = EMPTY_PARAMS,
  className,
  timeoutMs = DECORATOR_RENDER_TIMEOUT_MS,
  children,
}: ExtensionWrapSlotProps) {
  const overlay = useAppStore((s) => s.extensionOverlay);
  const extensions = useAppStore((s) => s.extensions);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const locked = useAppStore((s) => s.lockStatus.locked);

  const resolved = useMemo(
    () =>
      resolveWrapSlot(getOverlayDecorators(overlay), slot, {
        extensions,
        overlay,
        restrictedMode,
      }),
    [extensions, overlay, restrictedMode, slot],
  );

  if (locked || resolved.chain.length === 0) {
    return <>{children}</>;
  }

  return (
    <WrapChainRecursive
      chain={resolved.chain}
      index={0}
      visited={new Set()}
      slot={slot}
      params={params}
      className={className}
      timeoutMs={timeoutMs}
    >
      {children}
    </WrapChainRecursive>
  );
}

export interface ExtensionKeyedSlotProps {
  slot: string;
  entryKey: string;
  params?: Record<string, unknown>;
  fallback: ReactNode;
  className?: string;
  timeoutMs?: number;
}

/**
 * Renders a `keyed` decorator matching `entryKey` (or `"*"` wildcard), optionally wrapped by any
 * active `wrap` decorators on `slot`. Falls back cleanly to `fallback` on miss, trap, timeout,
 * or Restricted Mode, with zero wrapper DOM when idle.
 */
export function ExtensionKeyedSlot({
  slot,
  entryKey,
  params = EMPTY_PARAMS,
  fallback,
  className,
  timeoutMs = DECORATOR_RENDER_TIMEOUT_MS,
}: ExtensionKeyedSlotProps) {
  const overlay = useAppStore((s) => s.extensionOverlay);
  const extensions = useAppStore((s) => s.extensions);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const locked = useAppStore((s) => s.lockStatus.locked);

  const { keyed, hasWraps } = useMemo(() => {
    const decorators = getOverlayDecorators(overlay);
    const opts = { extensions, overlay, restrictedMode };
    return {
      keyed: resolveKeyedSlot(decorators, slot, entryKey, opts),
      hasWraps: resolveWrapSlot(decorators, slot, opts).chain.length > 0,
    };
  }, [entryKey, extensions, overlay, restrictedMode, slot]);

  if (locked || (!keyed && !hasWraps)) {
    return <>{fallback}</>;
  }

  const content = keyed ? (
    <DecoratorViewHost
      decorator={keyed}
      slot={slot}
      entryKey={entryKey}
      params={params}
      testId={`ext-keyed-${slot}-${keyed.id}`}
      className={className}
      timeoutMs={timeoutMs}
      builtinContent={fallback}
    />
  ) : (
    fallback
  );

  if (!hasWraps) {
    return <>{content}</>;
  }

  return (
    <ExtensionWrapSlot
      slot={slot}
      params={{ ...params, entryKey }}
      className={className}
      timeoutMs={timeoutMs}
    >
      {content}
    </ExtensionWrapSlot>
  );
}

export interface ExtensionChainSlotProps {
  slot: string;
  params?: Record<string, unknown>;
  fallback?: ReactNode;
  className?: string;
  timeoutMs?: number;
}

/**
 * Evaluates active `chain` decorators in deterministic priority order, rendering the first
 * candidate that succeeds within `timeoutMs` and falling back to `fallback` if none succeed.
 */
export function ExtensionChainSlot({
  slot,
  params = EMPTY_PARAMS,
  fallback = null,
  className,
  timeoutMs = DECORATOR_RENDER_TIMEOUT_MS,
}: ExtensionChainSlotProps) {
  const client = useAppStore((s) => s.client);
  const language = useAppStore((s) => s.language);
  const dark = useAppStore((s) => s.dark);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const overlay = useAppStore((s) => s.extensionOverlay);
  const extensions = useAppStore((s) => s.extensions);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const vaultRevision = useAppStore((s) => s.vaultRevision);
  const extensionsRevision = useAppStore((s) => s.extensionsRevision);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);

  const candidates = useMemo(
    () =>
      resolveChainSlot(getOverlayDecorators(overlay), slot, {
        extensions,
        overlay,
        restrictedMode,
      }),
    [extensions, overlay, restrictedMode, slot],
  );
  const paramsKey = useMemo(() => JSON.stringify(params), [params]);
  const [winner, setWinner] = useState<{
    decorator: SlotDecoratorEntry;
    rendered: RenderedDecoratorView;
  } | null>(null);
  const runs = useLatestWins({ keepAfterUnmount: true });

  useEffect(() => {
    if (locked || candidates.length === 0) {
      setWinner(null);
      return;
    }
    const ticket = runs.begin();
    void (async () => {
      for (const candidate of candidates) {
        try {
          const rendered = await fetchDecoratorView({
            decorator: candidate,
            viewId: candidate.view,
            params: { ...asPlainObject(candidate.params), ...params, slot },
            language,
            dark,
            client,
            timeoutMs,
          });
          if (!ticket.isCurrent()) return;
          setWinner({ decorator: candidate, rendered });
          return;
        } catch (err) {
          void diagLogEvent(
            'plugin-slot',
            'warning',
            `Chain candidate failed slot=${slot} plugin=${candidate.extension}: ${err instanceof Error ? err.message : String(err)}`,
          );
        }
      }
      if (ticket.isCurrent()) setWinner(null);
    })();
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [candidates, client, dark, extensionsRevision, language, locked, paramsKey, runs, slot, timeoutMs, vaultRevision]);

  if (locked || !winner) {
    return <>{fallback}</>;
  }

  return (
    <div
      className={`ext-slot-boundary ${slotModifierClass(slot)} ${className ?? ''}`.trim()}
      data-slot={slot}
      data-plugin={winner.decorator.extension}
      data-plugin-gen={String(winner.rendered.generation)}
      data-testid={`ext-chain-${slot}-${winner.decorator.id}`}
    >
      <ExtensionViewRenderer
        node={winner.rendered.root}
        activeViewId={winner.rendered.viewId}
        vaultPath={vaultPath}
        pluginId={winner.decorator.extension}
        pluginGen={winner.rendered.generation}
        slotId={slot}
        renderBuiltinSlot={() => fallback}
        fallbackOnError={fallback}
        onAction={() => undefined}
        onOpenView={() => undefined}
        onRunCommand={(cmdId) => void runExtensionCommand(winner.decorator.extension, cmdId)}
        onOpenPage={(target) => void openPage(target)}
        onOpenJournal={(date) => void navigate({ destination: 'journal', date })}
      />
    </div>
  );
}
