import { useEffect, useRef } from 'react';
import {
  desktopTakePendingDeepLinks,
  diagLogEvent,
  ipcTakePendingActions,
  isDesktopTauri,
  isTauriRuntime,
  normalizeRpcError,
  subscribeDeepLink,
  subscribeIpcAction,
  subscribeIpcUiRequest,
  subscribeTrayAction,
  type DeepLinkActionDto,
  type DestinationKind,
  type IpcActionPayload,
  type PlatformKind,
} from '@/rpc';
import { translate } from '@/i18n';
import { useAppStore } from '@/store/appStore';
import { getExtensionCommands, getPluginDestinations } from './destinations';
import { startIpcToastLog } from './ipcToastLog';
import { handleIpcUiRequest } from './ipcUiRequests';
import { executeUiPaletteAction } from './uiPaletteActions';

const DESTINATIONS = new Set<DestinationKind>([
  'journal',
  'calendar',
  'tasks',
  'flashcards',
  'habits',
  'gym',
  'canvas',
  'bases',
  'pdf',
  'webViewer',
  'allPages',
  'tags',
  'graph',
  'search',
  'attachments',
  'agents',
  'projects',
  'extensions',
  'extension',
  'settings',
  'page',
]);

/**
 * The numbers of the links acted on (`DeepLinkActionDto.seq`). The app both emits a link and
 * keeps it for a page that was not listening yet, so a page that hears a link and later takes
 * the kept ones meets it twice. Of the page, not of a component: it must outlive a remount.
 */
const actedOnLinks = new Set<number>();

/** Acts on a `brulion://` link; false when it is left for later (no notebook is open yet). */
function handleDeepLink(action: DeepLinkActionDto): boolean {
  const store = useAppStore.getState();
  if (!store.ready) {
    // The app keeps it: it is taken once a notebook is open.
    return false;
  }
  const seq = typeof action.seq === 'number' ? action.seq : 0;
  if (seq > 0) {
    if (actedOnLinks.has(seq)) {
      return true;
    }
    actedOnLinks.add(seq);
  }
  switch (action.kind) {
    case 'today':
      void store.navigate({ destination: 'journal' });
      break;
    case 'open': {
      const wanted = (action.page || action.path || '').trim();
      if (!wanted) break;
      const allPages = store.tree?.folders.flatMap((f) => f.pages) ?? [];
      const match = allPages.find(
        (p) => p.id === wanted || p.title.toLowerCase() === wanted.toLowerCase(),
      );
      void store.openPage(match ? match.id : wanted);
      break;
    }
    case 'new': {
      void store
        .createNewPage(action.title, action.folder)
        .then((created) => {
          if (created && action.content) {
            return useAppStore
              .getState()
              .savePageContent(created.id, action.content, created.title);
          }
          return undefined;
        })
        .catch((err: unknown) => {
          useAppStore.getState().pushToast({
            id: `deep-link-new-err-${Date.now()}`,
            message: err instanceof Error ? err.message : String(err),
            tone: 'danger',
          });
        });
      break;
    }
    case 'capture':
      store.openQuickCapture(action.text || action.content || '');
      break;
    case 'pair': {
      const host = action.host?.trim() || undefined;
      const code = action.code?.trim() || undefined;
      const raw =
        host && code
          ? `brulion://pair?url=${encodeURIComponent(host)}&code=${encodeURIComponent(code)}`
          : code || host || '';
      store.setPendingPairOffer({
        ...(host ? { host } : {}),
        ...(code ? { code } : {}),
        ...(raw ? { raw } : {}),
      });
      void store.navigate({ destination: 'agents' });
      if (code) {
        store.pushToast({
          id: `deep-link-pair-${Date.now()}`,
          message: `${host ? `${host} · ` : ''}${code}`,
          tone: 'neutral',
        });
      }
      break;
    }
    case 'navigate': {
      const dest = action.destination as DestinationKind | undefined;
      if (dest && DESTINATIONS.has(dest)) {
        void store.navigate({ destination: dest });
      }
      break;
    }
  }
  return true;
}

/** Acts on the links the app kept, each once. */
function takeKeptLinks(): void {
  void desktopTakePendingDeepLinks().then((kept) => {
    for (const action of kept) handleDeepLink(action);
  });
}

/** A link as the app emits it. */
function onDeepLink(action: DeepLinkActionDto): void {
  if (handleDeepLink(action) && (action.seq ?? 0) > 0) {
    // The app keeps this link too. Taken now, a page loaded later does not meet it again.
    takeKeptLinks();
  }
}

function handleTrayAction(payload: { action: string; pageId?: string }): void {
  const store = useAppStore.getState();
  if (!store.ready) return;
  if (payload.action === 'sync') {
    void store.triggerSync();
  } else if (payload.action === 'capture') {
    store.openQuickCapture();
  } else if (
    payload.action === 'open-page' &&
    !store.lockStatus.locked &&
    typeof payload.pageId === 'string' &&
    payload.pageId.trim()
  ) {
    void store.openPage(payload.pageId.trim()).catch((err: unknown) => {
      useAppStore.getState().pushToast({
        id: `tray-open-page-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    });
  }
}

/**
 * At most this many of the shell's `open` and `navigate` are kept while no notebook is open:
 * only where they lead matters, and the last ones say that.
 */
const MAX_EARLY_IPC_ACTIONS = 32;

/** Whether the page keeps `payload` for later when it comes before a notebook is open. */
function keptUntilReady(payload: IpcActionPayload): boolean {
  return payload.action === 'open' || payload.action === 'navigate';
}

/**
 * The numbers of the shell's `open` and `navigate` acted on (`IpcActionPayload.seq`). The app
 * both emits them and keeps them for a page that was not listening yet, so a page that hears one
 * and later takes the kept ones meets it twice. Of the page, not of a component: it must outlive
 * a remount.
 */
const actedOnIpcActions = new Set<number>();

/** The number the app kept `payload` under; 0 for an action that is only emitted. */
function ipcActionSeq(payload: IpcActionPayload): number {
  return typeof payload.seq === 'number' && payload.seq > 0 ? payload.seq : 0;
}

/**
 * `app command ext.<extension>.<name>` or `extview.…`: the command or view of an extension, only
 * when the palette offers it too (Restricted mode is the window's own setting).
 */
async function runOfferedExtension(payload: IpcActionPayload): Promise<void> {
  const extensionId = payload.params?.extensionId;
  const commandId = payload.params?.commandId;
  const viewId = payload.params?.viewId;
  if (typeof extensionId !== 'string') return;
  // The list as it is now: what `app load` brought may be on its way to the window.
  await useAppStore.getState().refreshExtensionList();
  const store = useAppStore.getState();
  const offered = {
    overlay: store.extensionOverlay,
    extensions: store.extensions,
    restrictedMode: store.restrictedMode,
  };
  const report = (err: unknown) =>
    store.pushToast({
      id: `ext-ipc-err-${Date.now()}`,
      message: err instanceof Error ? err.message : String(err),
      tone: 'danger',
    });
  if (
    typeof commandId === 'string' &&
    getExtensionCommands(offered).some(
      (cmd) => cmd.extension === extensionId && cmd.commandId === commandId,
    )
  ) {
    void store.runExtensionCommand(extensionId, commandId).catch(report);
  } else if (
    typeof viewId === 'string' &&
    getPluginDestinations(offered).some(
      (dest) => dest.extension === extensionId && dest.viewId === viewId,
    )
  ) {
    void store.navigate({ destination: 'extension', extensionId, viewId }).catch(report);
  } else {
    report(translate(store.language, 'extCommandNotOffered', { id: payload.id ?? extensionId }));
  }
}

/** What a client of the control socket asked the window to do (`navigate`, `open`, …). */
function handleIpcAction(payload: IpcActionPayload): void {
  const store = useAppStore.getState();
  if (!store.ready) return;
  const seq = ipcActionSeq(payload);
  if (seq > 0) {
    if (actedOnIpcActions.has(seq)) return;
    actedOnIpcActions.add(seq);
  }
  if (payload.action === 'navigate') {
    const dest = (payload.target?.destination ?? payload.destination) as DestinationKind | undefined;
    if (dest && DESTINATIONS.has(dest)) {
      const t = payload.target;
      const line =
        typeof t?.line === 'number' && Number.isFinite(t.line)
          ? t.line
          : typeof payload.params?.line === 'number' && Number.isFinite(payload.params.line)
            ? payload.params.line
            : undefined;
      const heading =
        (typeof t?.heading === 'string' && t.heading.trim()) ||
        (typeof payload.params?.heading === 'string' && payload.params.heading.trim()) ||
        undefined;
      const query =
        (typeof t?.query === 'string' && t.query.trim()) ||
        (typeof payload.params?.query === 'string' && payload.params.query.trim()) ||
        undefined;
      if (payload.side && t?.pageId) {
        void store.openInSplitPane(t.pageId);
      } else if (dest === 'page' && t?.pageId && !t.blockId && (line !== undefined || heading)) {
        void store.openPage(t.pageId, {
          ...(line !== undefined ? { line } : {}),
          ...(heading ? { heading } : {}),
        });
      } else {
        const navPromise = store.navigate({
          destination: dest,
          ...(t?.pageId ? { pageId: t.pageId } : {}),
          ...(t?.blockId ? { blockId: t.blockId } : {}),
          ...(t?.threadId ? { threadId: t.threadId } : {}),
          ...(t?.project ? { project: t.project } : {}),
          ...(t?.tag ? { tag: t.tag } : {}),
          ...(t?.date ? { date: t.date } : {}),
          ...(t?.canvasId ? { canvasId: t.canvasId } : {}),
          ...(t?.baseId ? { baseId: t.baseId } : {}),
          ...(t?.filePath ? { filePath: t.filePath } : {}),
          ...(t?.url ? { url: t.url } : {}),
          ...(t?.extensionId ? { extensionId: t.extensionId } : {}),
          ...(t?.viewId ? { viewId: t.viewId } : {}),
        });
        if (dest === 'search' && query) {
          void navPromise.then(() =>
            useAppStore.getState().runSearch(query).catch((err) => {
              void diagLogEvent('search', 'warning', `search.query failed: ${normalizeRpcError(err).message}`);
            }),
          );
        } else {
          void navPromise;
        }
      }
    }
  } else if (payload.action === 'open') {
    const pageId = payload.id || payload.path || payload.target?.pageId;
    if (pageId) {
      const targetDest = payload.target?.destination;
      const line =
        typeof payload.target?.line === 'number' && Number.isFinite(payload.target.line)
          ? payload.target.line
          : typeof payload.params?.line === 'number' && Number.isFinite(payload.params.line)
            ? payload.params.line
            : undefined;
      const heading =
        (typeof payload.target?.heading === 'string' && payload.target.heading.trim()) ||
        (typeof payload.params?.heading === 'string' && payload.params.heading.trim()) ||
        undefined;
      if (targetDest === 'pdf') {
        const pageMatch = heading ? /^page=(\d+)$/i.exec(heading) : null;
        const filePath =
          pageMatch && !pageId.includes('#page=') ? `${pageId}#page=${pageMatch[1]}` : pageId;
        void store.navigate({ destination: 'pdf', filePath });
      } else if (targetDest === 'drawing') {
        store.openDrawingBoard({ path: pageId, insertIntoPageId: null });
      } else if (targetDest === 'attachments') {
        void store.navigate({ destination: 'attachments', filePath: pageId });
      } else if (payload.side) {
        void store.openInSplitPane(pageId);
      } else if (payload.target?.blockId) {
        void store.navigate({
          destination: 'page',
          pageId,
          blockId: payload.target.blockId,
        });
      } else if (line !== undefined || heading) {
        void store.openPage(pageId, {
          ...(line !== undefined ? { line } : {}),
          ...(heading ? { heading } : {}),
        });
      } else {
        void store.openPage(pageId);
      }
    }
  } else if (payload.action === 'command' && payload.id) {
    const arg =
      typeof payload.params?.arg === 'string'
        ? payload.params.arg
        : typeof payload.params?.argument === 'string'
          ? payload.params.argument
          : undefined;
    if (!executeUiPaletteAction(payload.id, { arg, fromIpc: true })) {
      void store.runCommand(payload.id, arg);
    }
  } else if (payload.action === 'extension') {
    void runOfferedExtension(payload);
  } else if (payload.action === 'quick-capture') {
    store.openQuickCapture(typeof payload.params?.text === 'string' ? payload.params.text : '');
  } else if (payload.action === 'logs') {
    store.setLogsOpen(true);
  }
}

/**
 * The desktop app's events for the main window: the control socket's requests for the page
 * (`find`, `click`, … — docs/CLI.md "Remote control") and for the shell (`navigate`, `open`),
 * `brulion://` links, and the tray's actions.
 *
 * They are subscribed to once, for the life of the page, and act on the store as it is when an
 * event comes. Subscribing takes a call across to the native side, and an event that comes
 * before it is answered is lost — so this must not be done again whenever the notebook changes,
 * as it was while the subscriptions hung on the page tree: a control request sent in that
 * moment waited out its time for no answer, and the start-up work beside them (the update
 * check, the kept links) ran again with every change.
 */
export function useNativeAppEvents(ready: boolean, platform: PlatformKind): void {
  // The shell's `open` and `navigate` that came while no notebook was open, or while the ones the
  // app kept were being taken: the shell has answered them already, so the page acts on them once
  // one is (`brulion-cli app open …` right after the app started). Of this page's subscription: a
  // page that goes away forgets them (what the app kept, it takes again).
  const earlyIpcActions = useRef<IpcActionPayload[]>([]);
  // Whether the page acts on the shell's `open` and `navigate` as they come: not before it took
  // what the app kept for it since the notebook opened, so that they are acted on in order.
  const ipcActionsLive = useRef(false);
  const takingIpcActions = useRef(false);

  // Takes the `open` and `navigate` the app kept (those that came before the page listened among
  // them), acts on them and then on the ones heard meanwhile, in order and each once.
  const takeKeptIpcActions = useRef(() => {
    if (takingIpcActions.current) return;
    takingIpcActions.current = true;
    ipcActionsLive.current = false;
    void ipcTakePendingActions().then((kept) => {
      takingIpcActions.current = false;
      const early = earlyIpcActions.current;
      // In the order the app emitted them; one only heard (no number) after, as it came.
      const queue = [...kept, ...early.splice(0)].sort(
        (a, b) =>
          (ipcActionSeq(a) || Number.MAX_SAFE_INTEGER) - (ipcActionSeq(b) || Number.MAX_SAFE_INTEGER),
      );
      if (!useAppStore.getState().ready) {
        // The notebook closed meanwhile: taken from the app, they wait for the next one here.
        early.push(...queue.slice(-MAX_EARLY_IPC_ACTIONS));
        return;
      }
      for (const payload of queue) handleIpcAction(payload);
      ipcActionsLive.current = true;
    });
  });

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const early = earlyIpcActions.current;
    const onIpcAction = (payload: IpcActionPayload) => {
      if (!keptUntilReady(payload)) {
        handleIpcAction(payload);
        return;
      }
      // Behind the actions kept so far, until they have been acted on: in the order they came.
      if (!useAppStore.getState().ready || !ipcActionsLive.current || early.length > 0) {
        early.push(payload);
        if (early.length > MAX_EARLY_IPC_ACTIONS) early.shift();
        return;
      }
      handleIpcAction(payload);
      if (ipcActionSeq(payload) > 0) {
        // The app keeps this action too. Taken now, a page loaded later does not meet it again.
        takeKeptIpcActions.current();
      }
    };
    const stops = [
      startIpcToastLog(),
      subscribeIpcUiRequest(handleIpcUiRequest),
      subscribeIpcAction(onIpcAction),
      subscribeDeepLink(onDeepLink),
      subscribeTrayAction(handleTrayAction),
    ];
    return () => {
      for (const stop of stops) stop();
      early.length = 0;
    };
  }, []);

  // The links that came while no notebook was open, or before the page listened; and the
  // shell's actions that came while none was open — each taken from the list before it is acted
  // on, so none is acted on twice.
  useEffect(() => {
    if (!isTauriRuntime()) return;
    if (!ready) {
      ipcActionsLive.current = false;
      return;
    }
    takeKeptLinks();
    takeKeptIpcActions.current();
  }, [ready]);

  // The update check of a start of the app, where the user left it on.
  useEffect(() => {
    if (!ready || !isDesktopTauri(platform)) return;
    const store = useAppStore.getState();
    void store.loadDesktopSettings().then((cfg) => {
      if (cfg?.checkUpdates) {
        void useAppStore.getState().checkForUpdates({ silent: true });
      }
    });
  }, [ready, platform]);
}

/** Parses a `brulion://` URL clicked inside a note and dispatches it to the shell. */
export function parseBrulionDeepLinkUrl(rawUrl: string): DeepLinkActionDto | null {
  try {
    const parsed = new URL(rawUrl.trim());
    if (parsed.protocol.toLowerCase() !== 'brulion:') return null;
    const kind = (parsed.hostname || parsed.pathname.replace(/^\/+/, '')).toLowerCase();
    const p = parsed.searchParams;
    switch (kind) {
      case 'today':
        return { kind: 'today', rawUrl };
      case 'open':
        return {
          kind: 'open',
          rawUrl,
          page: p.get('page') ?? p.get('note') ?? p.get('title') ?? undefined,
          path: p.get('path') ?? p.get('file') ?? undefined,
        };
      case 'new':
        return {
          kind: 'new',
          rawUrl,
          title: p.get('title') ?? p.get('name') ?? undefined,
          folder: p.get('folder') ?? undefined,
          content: p.get('content') ?? p.get('text') ?? undefined,
        };
      case 'capture':
        return {
          kind: 'capture',
          rawUrl,
          text: p.get('text') ?? p.get('content') ?? undefined,
        };
      case 'pair':
        return {
          kind: 'pair',
          rawUrl,
          host: p.get('url') ?? p.get('host') ?? undefined,
          code: p.get('code') ?? p.get('token') ?? undefined,
        };
      case 'navigate':
      case 'go':
        return {
          kind: 'navigate',
          rawUrl,
          destination: p.get('destination') ?? p.get('to') ?? undefined,
        };
      default:
        return null;
    }
  } catch {
    return null;
  }
}

export function dispatchBrulionDeepLinkUrl(rawUrl: string): boolean {
  const action = parseBrulionDeepLinkUrl(rawUrl);
  if (!action) return false;
  return handleDeepLink(action);
}

/** For tests: forgets which links were acted on. */
export function forgetHandledDeepLinks(): void {
  actedOnLinks.clear();
}

/** For tests: forgets which of the shell's `open` and `navigate` were acted on. */
export function forgetHandledIpcActions(): void {
  actedOnIpcActions.clear();
}
