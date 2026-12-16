// Brulion's native messaging host (docs/CLIPPER.md "The host"): brulion-cli, which the browser starts
// when the clipper sends it a message (the host manifest that `brulion-cli clip install` writes tells
// the browser where it is). Short requests (hello, folders, pages, headings, preview, open) are one
// message and one answer; a clip goes over a port, so the host can tell how its pictures download.

import { api } from './api.js';

export const HOST_NAME = 'io.github.januszbit.brulion';
/** The messages' version this extension speaks (the host's `hello` says its own). */
export const PROTOCOL = 1;

/**
 * The largest message the host reads, in UTF-8 bytes of its JSON (`MAX_INCOMING_BYTES` in
 * rust/crates/brulion-clipper/src/nativemessaging.rs); a browser sends no more than 64 MiB either.
 */
export const MAX_MESSAGE_BYTES = 64 * 1024 * 1024;

/**
 * A failure the host reported (`code` from it), `not_connected` when there is no host,
 * `disconnected` when the connection to a started host ended, `too_large` for a clip larger than
 * the host reads.
 */
export class HostError extends Error {
  constructor(code, message, details) {
    super(message || code);
    this.name = 'HostError';
    this.code = code;
    this.details = details ?? {};
  }
}

let nextId = 1;
function newId() {
  return `${Date.now().toString(36)}-${(nextId++).toString(36)}`;
}

/** The browser's text for a host that cannot be started: no manifest, or no program. */
function connectionError(error) {
  return new HostError('not_connected', errorText(error));
}

function errorText(error) {
  return String(error?.message ?? error ?? '');
}

/**
 * What the browsers say when they cannot start the host at all (Chromium: no manifest, a manifest
 * that does not allow the extension, a program that does not start; Firefox: no such application).
 */
const NOT_STARTED = /not found|forbidden|failed to start|no such native application/i;

/**
 * The bytes `text` takes in UTF-8, as the browser sends it (a lone surrogate becomes U+FFFD, three
 * bytes), without encoding it.
 */
export function utf8Length(text) {
  let bytes = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    if (c < 0x80) bytes += 1;
    else if (c < 0x800) bytes += 2;
    else if (c >= 0xd800 && c <= 0xdbff && i + 1 < text.length) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        i++;
      } else bytes += 3;
    } else bytes += 3;
  }
  return bytes;
}

/** One request, one answer. Rejects with HostError. */
export async function request(type, fields = {}) {
  const message = { ...fields, type, id: newId() };
  let answer;
  try {
    answer = await api.runtime.sendNativeMessage(HOST_NAME, message);
  } catch (error) {
    throw connectionError(error);
  }
  if (!answer || typeof answer !== 'object') throw new HostError('no_answer', 'The host gave no answer');
  if (answer.type === 'error') throw new HostError(answer.code, answer.message, answer.details);
  return answer;
}

/**
 * Save a clip: `{vault, clip}` over a port; `onProgress(done, total)` while pictures download.
 * Resolves with the host's result ({path, title, …}). Rejects with HostError: the host's own code
 * (also for an error it gives without an id: a message it could not read), `too_large` before
 * anything is sent when the clip is larger than `maxBytes` (the host's limit), `not_connected` when
 * the host cannot be started, `disconnected` when the connection ends before the answer.
 */
export function clip(message, onProgress, { maxBytes = MAX_MESSAGE_BYTES } = {}) {
  return new Promise((resolve, reject) => {
    const id = newId();
    const outgoing = { ...message, type: 'clip', id, progress: true };
    const bytes = utf8Length(JSON.stringify(outgoing));
    if (bytes > maxBytes) {
      reject(new HostError('too_large', `A clip of ${bytes} bytes is larger than the host reads (${maxBytes})`));
      return;
    }
    let port;
    try {
      port = api.runtime.connectNative(HOST_NAME);
    } catch (error) {
      reject(connectionError(error));
      return;
    }
    let settled = false;
    // The host has answered something: it was started, so an end of the port is a disconnection.
    let heard = false;
    const fail = (error) => {
      if (settled) return;
      settled = true;
      try {
        port.disconnect();
      } catch {
        // Already gone.
      }
      reject(error);
    };
    port.onMessage.addListener((answer) => {
      if (settled || !answer || typeof answer !== 'object') return;
      heard = true;
      // An error without an id is about a message the host could not read (too large, no JSON):
      // ours, since this port carries one.
      if (answer.type === 'error' && answer.id == null) {
        fail(new HostError(answer.code, answer.message, answer.details));
        return;
      }
      if (answer.id !== id) return;
      if (answer.type === 'progress') {
        onProgress?.(answer.done, answer.total);
        return;
      }
      if (answer.type === 'error') {
        fail(new HostError(answer.code, answer.message, answer.details));
        return;
      }
      settled = true;
      port.disconnect();
      resolve({ ...answer.result, warnings: answer.warnings ?? [] });
    });
    port.onDisconnect.addListener((p) => {
      if (settled) return;
      const text = errorText(p?.error ?? api.runtime.lastError ?? 'The host ended');
      const notStarted = !heard && (!text || NOT_STARTED.test(text));
      fail(notStarted ? new HostError('not_connected', text) : new HostError('disconnected', text));
    });
    try {
      port.postMessage(outgoing);
    } catch (error) {
      fail(new HostError('disconnected', errorText(error)));
    }
  });
}
