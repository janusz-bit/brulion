// The clipper's background (docs/CLIPPER.md): the context menus (article, selection, page,
// screenshot, link, picture), the quick-clip shortcut, the popup's clips (saved here, so closing the
// popup does not stop them) and the notifications with "Open in Brulion". A service worker in
// Chromium browsers, an event page in Firefox.

import { api, t, isFirefox } from './lib/api.js';
import { captureVisible, extractFromTab, extractSelection, openInBrulion, saveClip } from './lib/clip.js';
import { HostError } from './lib/host.js';
import { buildClipRequest, chooseKind } from './lib/request.js';
import { loadSettings, templateFor } from './lib/settings.js';

const MENUS = [
  { id: 'clip-article', contexts: ['page', 'frame'], title: 'menuArticle' },
  { id: 'clip-selection', contexts: ['selection'], title: 'menuSelection' },
  { id: 'clip-page', contexts: ['page', 'frame'], title: 'menuPage' },
  { id: 'clip-screenshot', contexts: ['page', 'frame'], title: 'menuScreenshot' },
  { id: 'clip-link', contexts: ['link'], title: 'menuLink' },
  { id: 'clip-picture', contexts: ['image'], title: 'menuPicture' },
];

async function createMenus() {
  await api.contextMenus.removeAll();
  for (const menu of MENUS) api.contextMenus.create({ id: menu.id, contexts: menu.contexts, title: t(menu.title) });
}

api.runtime.onInstalled.addListener(() => createMenus());
api.runtime.onStartup?.addListener(() => createMenus());

/**
 * Where finished clips can be opened from their notification: id → {vault, path, line}. The
 * browser stops the background when it is idle (a Manifest V3 service worker after ~30 s, a Firefox
 * event page when it unloads) while the notification stays on screen, so the pages are kept in
 * storage.session (until the browser quits; nothing written to disk), keyed by the notification;
 * the map only serves a browser without storage.session while this background lives.
 */
const notified = new Map();
const NOTIFIED_PREFIX = 'notified:';
/** The most pages remembered: notifications the browser drops without onClosed do not pile up. */
const NOTIFIED_MAX = 50;

async function rememberTarget(id, target) {
  notified.set(id, target);
  const session = api.storage?.session;
  if (!session) return;
  try {
    await session.set({ [NOTIFIED_PREFIX + id]: { ...target, at: Date.now() } });
    const all = Object.entries(await session.get(null)).filter(([key]) => key.startsWith(NOTIFIED_PREFIX));
    if (all.length > NOTIFIED_MAX) {
      all.sort(([, a], [, b]) => (a?.at ?? 0) - (b?.at ?? 0));
      await session.remove(all.slice(0, all.length - NOTIFIED_MAX).map(([key]) => key));
    }
  } catch {
    // Only the map then: the notification opens while this background lives.
  }
}

async function recallTarget(id) {
  if (notified.has(id)) return notified.get(id);
  try {
    const stored = (await api.storage?.session?.get(NOTIFIED_PREFIX + id))?.[NOTIFIED_PREFIX + id];
    if (stored?.path) return { vault: stored.vault ?? '', path: stored.path, line: stored.line ?? 0 };
  } catch {
    // Not known: nothing to open.
  }
  return undefined;
}

async function forgetTarget(id) {
  notified.delete(id);
  try {
    await api.storage?.session?.remove(NOTIFIED_PREFIX + id);
  } catch {
    // Gone with the browser's session anyway.
  }
}

function notify(id, title, message, openable) {
  const options = { type: 'basic', iconUrl: api.runtime.getURL('icons/brulion-128.png'), title, message };
  // Firefox's notifications have no buttons: a click opens the page.
  if (openable && !isFirefox()) options.buttons = [{ title: t('openInBrulion') }];
  api.notifications.create(id, options);
}

function errorText(error) {
  if (error instanceof HostError) {
    const known = t(`hostError_${error.code}`);
    if (known !== `hostError_${error.code}`) return known;
    return error.message || error.code;
  }
  return String(error?.message ?? error);
}

/** The popups that are open (a clip they started notifies only when its popup is gone). */
const popups = new Set();
api.runtime.onConnect.addListener((port) => {
  if (port.name !== 'popup') return;
  popups.add(port);
  port.onDisconnect.addListener(() => popups.delete(port));
});

async function runClip({ vault, clip, notifyAlways, token }) {
  const id = `clip-${token}`;
  try {
    const result = await saveClip(vault, clip, (done, total) => {
      api.runtime.sendMessage({ type: 'clip-progress', token, done, total }).catch(() => {});
    });
    await rememberTarget(id, { vault, path: result.open?.path ?? result.path, line: result.open?.line ?? 0 });
    if (notifyAlways || popups.size === 0) {
      const failed = result.pictures?.failed?.length ?? 0;
      const message = failed > 0 ? t('savedWithFailedPictures', [result.path, String(failed)]) : t('savedTo', [result.path]);
      notify(id, t('savedTitle'), message, true);
    }
    return { ok: true, result };
  } catch (error) {
    if (notifyAlways || popups.size === 0) notify(id, t('failedTitle'), errorText(error), false);
    return { ok: false, code: error?.code ?? 'error', message: errorText(error), details: error?.details ?? {} };
  }
}

/** A clip from a context menu or the shortcut, with the settings' defaults. */
async function quickClip(tab, kind, info = {}) {
  if (!tab?.id) return;
  const settings = await loadSettings();
  const wantsPage = kind === 'page';
  let extraction = null;
  // A selection is read from the frame it was made in (info.frameId); the browser's selectionText
  // when that frame cannot be read.
  if (kind === 'selection') extraction = await extractSelection(tab.id, { frameId: info.frameId, selectionText: info.selectionText });
  else if (kind !== 'link' && kind !== 'picture') extraction = await extractFromTab(tab.id, { page: wantsPage });
  const extra = {};
  if (kind === 'screenshot') {
    try {
      extra.screenshot = await captureVisible(tab.windowId);
    } catch (error) {
      notify(`clip-${Date.now()}`, t('failedTitle'), errorText(error), false);
      return;
    }
  }
  if (kind === 'link') {
    extra.linkUrl = info.linkUrl ?? '';
    extra.linkText = info.selectionText || info.linkText || '';
  }
  if (kind === 'picture') extra.pictureUrl = info.srcUrl ?? '';
  const chosen = ['link', 'picture', 'screenshot'].includes(kind) ? kind : chooseKind(extraction, kind ?? 'auto');
  const place = settings.place;
  const form = {
    kind: chosen,
    title: kind === 'link' ? extra.linkText : '',
    place,
    folder: settings.folder ?? t('defaultFolder'),
    headingPage: settings.headingPage,
    heading: settings.heading,
    journalLink: settings.journalLink,
    template: templateFor(settings, place),
    tags: settings.tags,
    downloadPictures: settings.downloadPictures,
  };
  const clip = buildClipRequest({
    extraction,
    form,
    tab: { url: tab.url, title: tab.title },
    extra,
    customTemplates: settings.customTemplates,
  });
  if (kind === 'link' && info.pageUrl) clip.url = clip.url || info.pageUrl;
  await runClip({ vault: settings.notebook, clip, notifyAlways: true, token: Date.now().toString(36) });
}

api.contextMenus.onClicked.addListener((info, tab) => {
  const kind = String(info.menuItemId).replace(/^clip-/, '');
  quickClip(tab, kind, info);
});

api.commands.onCommand.addListener(async (command, tab) => {
  if (command !== 'quick-clip') return;
  const active = tab ?? (await api.tabs.query({ active: true, currentWindow: true }))[0];
  quickClip(active, 'auto');
});

/**
 * A click on a notification (or its "Open in Brulion"): open its clip's page, and clear it — also
 * one whose page is not known (a failure's notification, or one from before the browser restarted).
 */
async function openFromNotification(id) {
  const target = await recallTarget(id);
  if (target) {
    try {
      await openInBrulion(target.vault, target.path, target.line);
    } catch (error) {
      notify(`${id}-open`, t('failedTitle'), errorText(error), false);
    }
  }
  await forgetTarget(id);
  await api.notifications.clear(id);
}
// The listeners are added at once when the background starts, so a click wakes it up.
api.notifications.onClicked.addListener((id) => openFromNotification(id));
api.notifications.onButtonClicked?.addListener((id) => openFromNotification(id));
api.notifications.onClosed?.addListener((id) => forgetTarget(id));

api.runtime.onMessage.addListener((message, sender, sendResponse) => {
  if (sender.id !== api.runtime.id || message?.type !== 'clip') return false;
  runClip({ vault: message.vault ?? '', clip: message.clip, notifyAlways: false, token: message.token }).then(sendResponse);
  return true; // the answer comes later
});

// Tests (tests/web/clipper.e2e.mjs, clipper/test/notification.test.mjs) start a clip as a context menu
// would and click a notification.
globalThis.brulionClipper = { quickClip, runClip, openFromNotification };
