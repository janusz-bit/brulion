// Clipping a tab (docs/CLIPPER.md): read it (content/extract.js in the page's isolated world), take a
// picture of its visible part, and hand the clip to Brulion's host. Used by the popup (it reads the
// page to fill its form) and the background (context menus, the shortcut, the popup's clips, which
// go on when the popup closes).

import { api } from './api.js';
import * as host from './host.js';

/** Is `frameId` a frame's id (0 is the top frame) that the browser can be asked for? */
export function isFrameId(frameId) {
  return Number.isInteger(frameId) && frameId >= 0;
}

/**
 * Read the tab: {url, title, author, articleHtml, selectionHtml, …}, or null when the browser lets no
 * extension read the page (its own pages, the extension store, a PDF viewer). `frameId` (a context
 * menu's info.frameId) reads that frame of the tab instead of the top one; null also when that frame
 * may not be read (another origin the extension has no access to, a sandboxed frame).
 */
export async function extractFromTab(tabId, { page = false, article = true, frameId } = {}) {
  const target = isFrameId(frameId) ? { tabId, frameIds: [frameId] } : { tabId };
  try {
    await api.scripting.executeScript({ target, files: ['vendor/Readability.js', 'content/extract.js'] });
    const [result] = await api.scripting.executeScript({
      target,
      func: (options) => globalThis.brulionClipperExtract(options),
      args: [{ page, article }],
    });
    return result?.result ?? null;
  } catch {
    return null;
  }
}

/**
 * What a "Clip selection" from the context menu clips: the selection of the frame it was made in.
 * A selection inside a frame (an embedded Gist, a docs iframe, a comment widget) is read from that
 * frame, with the top page's address, title and author (the page the user is on); when the frame
 * cannot be read or gives no selection, the browser's own `info.selectionText` is the selection.
 * Never the top page's article instead of what was selected: the result has no article. When no
 * selection is known at all, the top page as extractFromTab reads it (chooseKind picks as before).
 */
export async function extractSelection(tabId, { frameId, selectionText = '' } = {}) {
  const inFrame = isFrameId(frameId) && frameId !== 0;
  // The top page as before (its article gives the author and the site), only its article is not clipped.
  const top = await extractFromTab(tabId);
  const frame = inFrame ? await extractFromTab(tabId, { article: false, frameId }) : top;
  const text = String(selectionText ?? '');
  const selected = frame?.selectionHtml || frame?.selectionText;
  if (!selected && !text) return top;
  const out = { ...(top ?? {}), articleHtml: '', articleLength: 0, pageHtml: '' };
  if (selected) {
    out.selectionHtml = frame.selectionHtml || '';
    out.selectionText = frame.selectionText || text;
    // Addresses in the frame's selection are its own (content/extract.js made them absolute).
    if (frame !== top && frame.baseUrl) out.baseUrl = frame.baseUrl;
  } else {
    out.selectionHtml = '';
    out.selectionText = text;
  }
  return out;
}

/** The visible part of the tab's window as a PNG data: URL. */
export async function captureVisible(windowId) {
  return api.tabs.captureVisibleTab(windowId, { format: 'png' });
}

/** Save `clip` into `vault` ("" = Brulion's current notebook). */
export async function saveClip(vault, clip, onProgress) {
  return host.clip({ vault, clip }, onProgress);
}

/** Show `path` (a page of `vault`) in Brulion. */
export async function openInBrulion(vault, path, line = 0) {
  return host.request('open', { vault, path, line });
}
