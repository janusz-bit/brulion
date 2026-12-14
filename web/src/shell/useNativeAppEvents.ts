import { useEffect, useRef } from 'react';
import {
  desktopTakePendingDeepLinks,
  isDesktopTauri,
  isTauriRuntime,
  subscribeDeepLink,
  subscribeIpcAction,
  subscribeIpcUiRequest,
  subscribeTrayAction,
  type DeepLinkActionDto,
  type DestinationKind,
  type IpcActionPayload,
  type PlatformKind,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { startIpcToastLog } from './ipcToastLog';
import { handleIpcUiRequest } from './ipcUiRequests';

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
      void store.createPage(action.title, action.folder).then((created) => {
        if (created && action.content) {
          void useAppStore.getState().savePageContent(created.id, action.content, created.title);
        }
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

function handleTrayAction(payload: { action: string }): void {
  const store = useAppStore.getState();
  if (!store.ready) return;
  if (payload.action === 'sync') {
    void store.triggerSync();
  } else if (payload.action === 'capture') {
    store.openQuickCapture();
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

/** What a client of the control socket asked the window to do (`navigate`, `open`, …). */
function handleIpcAction(payload: IpcActionPayload): void {
  const store = useAppStore.getState();
  if (!store.ready) return;
  if (payload.action === 'navigate') {
    const dest = (payload.target?.destination ?? payload.destination) as DestinationKind | undefined;
    if (dest && DESTINATIONS.has(dest)) {
      const t = payload.target;
      if (payload.side && t?.pageId) {
        void store.openInSplitPane(t.pageId);
      } else {
        void store.navigate({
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
        });
      }
    }
  } else if (payload.action === 'open') {
    const pageId = payload.id || payload.path || payload.target?.pageId;
    if (pageId) {
      if (payload.side) {
        void store.openInSplitPane(pageId);
      } else if (payload.target?.blockId) {
        void store.navigate({
          destination: 'page',
          pageId,
          blockId: payload.target.blockId,
        });
      } else {
        void store.openPage(pageId);
      }
    }
  } else if (payload.action === 'command' && payload.id) {
    void store.runCommand(payload.id);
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
  // The shell's `open` and `navigate` that came while no notebook was open: the shell has
  // answered them already, so the page acts on them once one is (`brulion-cli app open …` right
  // after the app started). Of this page's subscription: a page that goes away forgets them.
  const earlyIpcActions = useRef<IpcActionPayload[]>([]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const early = earlyIpcActions.current;
    const onIpcAction = (payload: IpcActionPayload) => {
      // Behind the actions kept so far, until they have been acted on: in the order they came.
      if (keptUntilReady(payload) && (!useAppStore.getState().ready || early.length > 0)) {
        early.push(payload);
        if (early.length > MAX_EARLY_IPC_ACTIONS) early.shift();
        return;
      }
      handleIpcAction(payload);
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
    if (!ready || !isTauriRuntime()) return;
    takeKeptLinks();
    for (const payload of earlyIpcActions.current.splice(0)) handleIpcAction(payload);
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
