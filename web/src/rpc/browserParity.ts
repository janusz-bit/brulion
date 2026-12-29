/**
 * Browser / WASM Feature Parity Layer (Milestone 10B).
 *
 * Brings previously Tauri-only capabilities to standalone browser & WASM PWA builds:
 * - WebDAV / Nextcloud sync via `fetch` (PROPFIND / GET / PUT) with CORS diagnostics
 * - Direct browser AI Chat (OpenAI-compatible / Ollama / OpenRouter & Anthropic)
 * - GitHub REST API v3 & CalDAV browser sync/connectivity
 * - Browser Import / Export & static HTML / password-protected `BRL1` Web Crypto publishing
 * - Pure-TypeScript hybrid TF-IDF + trigram semantic search over vault pages
 * - Browser-persisted reactive Vault Automations (`localStorage`)
 * - Browser PDF metadata / outline parser & persistent visual annotations
 */

import type { BrulionClient } from './client';
import type {
  AiConfigDto,
  AiSendArgs,
  AiSendResult,
  AiWritingArgs,
  AiWritingResultDto,
  AiTestResult,
  CalDavConfigDto,
  CalDavTestResult,
  ExportRunRequest,
  ExportRunResult,
  GitHubConfigDto,
  GitHubTestResult,
  ImportRunRequest,
  ImportRunResult,
  IoCapabilitiesDto,
  PdfAddAnnotationOptions,
  PdfAddAnnotationResultDto,
  PdfAnnotationDto,
  PdfInspectResultDto,
  PdfOutlineEntryDto,
  PublishFolderRequest,
  PublishFolderResult,
  PublishPreviewResult,
  PublishRequest,
  SaveAiConfigPayload,
  SaveCalDavConfigPayload,
  SaveGitHubConfigPayload,
  SemanticHitDto,
  SemanticReindexResultDto,
  SemanticSearchResultDto,
  SemanticStatusDto,
  VaultAutomationRuleDto,
  VaultAutomationRuleInput,
  VaultAutomationRuleListDto,
  VaultEventInput,
  VaultRuleActionKind,
  VaultRuleFireResultDto,
} from './nativeBridge';
import { createNewPage } from './createNewPage';
import type { TreePageRef } from './protocol';
import { getActiveBrowserClient } from './browserClient';
import { sendWebNotification } from './pwaRuntime';

export {
  browserCancelWebdavSync,
  browserGetPendingSyncDeletions,
  browserResolveSyncDeletionGuard,
  browserRunWebdavSync,
  browserTestSyncConnection,
  getBrowserSyncConfig,
  saveBrowserSyncConfig,
  type BrowserSyncRunOptions,
} from './browserWebdavSync';

const KEY_AI_CFG = 'brulion:browser-ai-cfg';
const KEY_AI_SECRET = 'brulion:browser-ai-secret';
/** The provider and server the stored AI key was given for. */
const KEY_AI_SECRET_FOR = 'brulion:browser-ai-secret-for';
const KEY_GH_CFG = 'brulion:browser-gh-cfg';
const KEY_GH_SECRET = 'brulion:browser-gh-secret';
const KEY_CALDAV_CFG = 'brulion:browser-caldav-cfg';
const KEY_CALDAV_SECRET = 'brulion:browser-caldav-secret';
const KEY_CALDAV_EXTRA_SECRET_PREFIX = 'brulion:browser-caldav-extra-secret:';
const KEY_RULES = 'brulion:browser-automation-rules';
const KEY_PDF_ANNS = 'brulion:browser-pdf-annotations';

export { getActiveBrowserClient, registerActiveBrowserClient } from './browserClient';

function readJson<T>(key: string, fallback: T): T {
  try {
    if (typeof localStorage === 'undefined') return fallback;
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, val: unknown): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(key, JSON.stringify(val));
    }
  } catch {
    // Ignore storage quota errors
  }
}

function readSecret(key: string): string {
  try {
    if (typeof sessionStorage !== 'undefined') {
      const s = sessionStorage.getItem(key);
      if (s !== null) return s;
    }
    if (typeof localStorage !== 'undefined') {
      return localStorage.getItem(key) ?? '';
    }
  } catch {
    // Ignore
  }
  return '';
}

function writeSecret(key: string, val: string | null | undefined, clear?: boolean): void {
  try {
    if (clear) {
      sessionStorage?.removeItem(key);
      localStorage?.removeItem(key);
      return;
    }
    if (typeof val === 'string' && val.length > 0) {
      sessionStorage?.setItem(key, val);
    }
  } catch {
    // Ignore
  }
}

/** The origin of `url`, or null when it has none: not a full web address. */
function webOrigin(url: string): string | null {
  try {
    const { origin } = new URL(url);
    return origin === 'null' ? null : origin;
  } catch {
    return null;
  }
}

/** What a secret saved for `url` is bound to: its origin, else the text itself. */
function destinationOf(url: string): string {
  return webOrigin(url) ?? url;
}

/** Where the destination of the secret under `key` is kept. */
const destinationKey = (key: string): string => `brulion:browser-destination-of:${key}`;

/**
 * The secret under `key` when it was given for `destination`, else ''. Both are read from the same
 * storage, this tab's session or the one shared by all tabs. `legacy` tells where the saved config
 * sends a secret stored before its destination was.
 */
function boundSecret(
  key: string,
  destination: string | null,
  legacy: () => string | null,
): string {
  try {
    const store = sessionStorage.getItem(key) !== null ? sessionStorage : localStorage;
    const secret = store.getItem(key) ?? '';
    let givenFor = store.getItem(destinationKey(key));
    // The shared config describes this secret only while no other tab has replaced it.
    if (givenFor === null && localStorage.getItem(key) === secret) givenFor = legacy();
    return destination !== null && givenFor === destination ? secret : '';
  } catch {
    return '';
  }
}

/** Stores `secret` for `destination`; an empty one removes what was stored under `key`. */
function writeBoundSecret(key: string, secret: string, destination: string): void {
  writeSecret(key, null, true);
  writeSecret(destinationKey(key), null, true);
  if (secret) {
    writeSecret(destinationKey(key), destination);
    writeSecret(key, secret);
  }
}

function base64EncodeUtf8(input: string): string {
  const bytes = new TextEncoder().encode(input);
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function bytesToBase64(bytes: Uint8Array): string {
  let bin = '';
  for (let i = 0; i < bytes.length; i += 1) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function formatCorsOrFetchError(err: unknown, service: string): string {
  const msg = err instanceof Error ? err.message : String(err);
  if (/failed to fetch|networkerror|load failed|cors/i.test(msg)) {
    return `${service} request blocked by browser CORS or network policy. Enable CORS on your server or use the desktop/Android app.`;
  }
  return msg;
}

async function listAllPages(client: BrulionClient): Promise<TreePageRef[]> {
  const tree = await client.call('tree.list', {});
  const seen = new Set<string>();
  const pages: TreePageRef[] = [];
  for (const folder of tree.folders) {
    for (const p of folder.pages) {
      if (!seen.has(p.id)) {
        seen.add(p.id);
        pages.push(p);
      }
    }
  }
  return pages;
}

function extractPageMarkdown(detail: { content?: string; blocks?: Array<{ text: string }> }): string {
  if (typeof detail.content === 'string' && detail.content.length > 0) {
    return detail.content;
  }
  return (detail.blocks ?? []).map((b) => `- ${b.text}`).join('\n');
}

/* -------------------------------------------------------------------------- */
/* 1. Browser WebDAV / Nextcloud Sync -> delegated to `./browserWebdavSync`   */
/* -------------------------------------------------------------------------- */

/* -------------------------------------------------------------------------- */
/* 2. Browser AI Chat (OpenAI-compatible / Ollama & Anthropic)                */
/* -------------------------------------------------------------------------- */

/** Where the requests of `provider`, and so its API key, go: the provider and the origin of
 * `baseUrl`, or of the provider's own address when it is empty (as `merge_ai_config` in
 * src-tauri/src/ai.rs). */
function aiKeyDestination(provider: string, baseUrl: string): string {
  const own =
    provider === 'anthropic'
      ? 'https://api.anthropic.com'
      : provider === 'openai'
        ? 'https://api.openai.com'
        : '';
  const base = baseUrl.trim() || own;
  try {
    const { origin } = new URL(base);
    return `${provider} ${origin === 'null' ? base : origin}`;
  } catch {
    return `${provider} ${base}`;
  }
}

/** The stored API key when it was given for where requests of this config go, else ''. */
function storedAiKey(provider: string, baseUrl: string): string {
  let givenFor = readSecret(KEY_AI_SECRET_FOR);
  if (!givenFor) {
    // A key stored before its destination was: the saved config's.
    const saved = readJson<Partial<AiConfigDto>>(KEY_AI_CFG, {});
    givenFor = aiKeyDestination(saved.provider ?? 'none', saved.baseUrl ?? '');
  }
  return givenFor === aiKeyDestination(provider, baseUrl) ? readSecret(KEY_AI_SECRET) : '';
}

export function getBrowserAiConfig(): AiConfigDto {
  const stored = readJson<Partial<AiConfigDto>>(KEY_AI_CFG, {});
  const provider =
    stored.provider === 'anthropic' || stored.provider === 'openai' || stored.provider === 'local'
      ? stored.provider
      : 'none';
  const model = stored.model ?? '';
  return {
    provider,
    baseUrl: stored.baseUrl ?? '',
    model,
    hasApiKey: Boolean(storedAiKey(provider, stored.baseUrl ?? '')),
    systemPrompt: stored.systemPrompt ?? '',
    effectiveModel: provider === 'none' ? '' : model,
  };
}

export function saveBrowserAiConfig(payload: SaveAiConfigPayload): AiConfigDto {
  // A key is never carried over to another provider or server without being given again.
  const apiKey = payload.clearApiKey
    ? ''
    : payload.apiKey?.trim() || storedAiKey(payload.provider, payload.baseUrl);
  writeSecret(KEY_AI_SECRET, null, true);
  writeSecret(KEY_AI_SECRET_FOR, null, true);
  if (apiKey) {
    writeSecret(KEY_AI_SECRET, apiKey);
    writeSecret(KEY_AI_SECRET_FOR, aiKeyDestination(payload.provider, payload.baseUrl));
  }
  const trimmedModel = payload.model.trim();
  const next: AiConfigDto = {
    provider: payload.provider,
    baseUrl: payload.baseUrl.trim().replace(/\/+$/, ''),
    model: trimmedModel,
    hasApiKey: Boolean(apiKey),
    systemPrompt: payload.systemPrompt.trim(),
    effectiveModel: payload.provider === 'none' ? '' : trimmedModel,
  };
  writeJson(KEY_AI_CFG, next);
  return next;
}

export async function browserSendAiMessage(
  args: AiSendArgs,
  override?: SaveAiConfigPayload,
): Promise<AiSendResult> {
  const apiKeyFor = (provider: string, baseUrl: string): string =>
    override?.clearApiKey ? '' : override?.apiKey?.trim() || storedAiKey(provider, baseUrl);
  const cfg: AiConfigDto = override
    ? {
        provider: override.provider,
        baseUrl: override.baseUrl.trim().replace(/\/+$/, ''),
        model: override.model.trim(),
        hasApiKey: Boolean(apiKeyFor(override.provider, override.baseUrl)),
        systemPrompt: override.systemPrompt.trim(),
        effectiveModel: override.provider === 'none' ? '' : override.model.trim(),
      }
    : getBrowserAiConfig();
  const apiKey = apiKeyFor(cfg.provider, cfg.baseUrl);

  if (cfg.provider === 'none') {
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: 'Select an AI provider (OpenAI-compatible, Ollama, or Anthropic) in Settings → AI.',
    };
  }
  if (cfg.provider === 'local') {
    return {
      ok: false,
      text: '',
      model: cfg.effectiveModel,
      inputTokens: 0,
      outputTokens: 0,
      error:
        'On-device GGUF models require the desktop/Android app. In the browser, connect to a local Ollama endpoint using the OpenAI-compatible provider.',
    };
  }

  const { signal: outerSignal, timeoutMs } = args;
  // One signal for the caller's stop and the time limit; `timedOut` tells the two apart.
  const controller = new AbortController();
  let timedOut = false;
  const timer =
    timeoutMs && timeoutMs > 0
      ? setTimeout(() => {
          timedOut = true;
          controller.abort();
        }, timeoutMs)
      : null;
  const onOuterAbort = () => {
    if (timer) clearTimeout(timer);
    controller.abort();
  };
  if (outerSignal?.aborted) controller.abort();
  else outerSignal?.addEventListener('abort', onOuterAbort, { once: true });
  const cleanup = () => {
    if (timer) clearTimeout(timer);
    outerSignal?.removeEventListener('abort', onOuterAbort);
  };

  // A request with a system text of its own (the writing help) is sent with that alone.
  const systemParts = args.system === undefined ? [cfg.systemPrompt] : [args.system];
  const activeBrowserClient = getActiveBrowserClient();
  if (args.system === undefined && args.activePageId && activeBrowserClient) {
    try {
      const detail = await activeBrowserClient.call('page.read', { pageId: args.activePageId });
      const excerpt = extractPageMarkdown(detail).slice(0, 4000);
      if (excerpt) {
        systemParts.push(`Active note "${detail.title}":\n${excerpt}`);
      }
    } catch {
      // Ignore context lookup failures
    }
  }
  const systemPrompt = systemParts.filter(Boolean).join('\n\n');

  try {
    if (cfg.provider === 'anthropic') {
      const endpoint = `${cfg.baseUrl || 'https://api.anthropic.com'}/v1/messages`;
      const model = args.model?.trim() || cfg.model || 'claude-sonnet-4-5';
      const res = await fetch(endpoint, {
        method: 'POST',
        signal: controller.signal,
        headers: {
          'Content-Type': 'application/json',
          'x-api-key': apiKey,
          'anthropic-version': '2023-06-01',
          'anthropic-dangerous-direct-browser-access': 'true',
        },
        body: JSON.stringify({
          model,
          max_tokens: args.maxTokens && args.maxTokens > 0 ? args.maxTokens : 1024,
          ...(systemPrompt ? { system: systemPrompt } : {}),
          messages: args.messages.map((m) => ({
            role: m.role === 'assistant' ? 'assistant' : 'user',
            content: m.text,
          })),
        }),
      });
      if (!res.ok) {
        return {
          ok: false,
          text: '',
          model,
          inputTokens: 0,
          outputTokens: 0,
          error: `Anthropic HTTP ${res.status}: ${await res.text()}`,
        };
      }
      const data = (await res.json()) as {
        content?: Array<{ text?: string }>;
        model?: string;
        stop_reason?: string;
        usage?: { input_tokens?: number; output_tokens?: number };
      };
      return {
        ok: true,
        text: (data.content ?? []).map((c) => c.text ?? '').join(''),
        model: data.model ?? model,
        inputTokens: data.usage?.input_tokens ?? 0,
        outputTokens: data.usage?.output_tokens ?? 0,
        finishReason: finishReasonOf(data.stop_reason),
      };
    }

    // OpenAI-compatible (OpenAI, Ollama, OpenRouter, vLLM, etc.)
    const base = cfg.baseUrl || 'https://api.openai.com/v1';
    const endpoint = base.endsWith('/chat/completions') ? base : `${base}/chat/completions`;
    const model = args.model?.trim() || cfg.model || 'gpt-4o-mini';
    const headers: Record<string, string> = { 'Content-Type': 'application/json' };
    if (apiKey) headers.Authorization = `Bearer ${apiKey}`;

    const messages: Array<{ role: string; content: string }> = [];
    if (systemPrompt) messages.push({ role: 'system', content: systemPrompt });
    for (const m of args.messages) {
      messages.push({ role: m.role === 'assistant' ? 'assistant' : 'user', content: m.text });
    }

    const res = await fetch(endpoint, {
      method: 'POST',
      signal: controller.signal,
      headers,
      body: JSON.stringify({
        model,
        messages,
        ...(args.maxTokens && args.maxTokens > 0 ? { max_tokens: args.maxTokens } : {}),
      }),
    });
    if (!res.ok) {
      return {
        ok: false,
        text: '',
        model,
        inputTokens: 0,
        outputTokens: 0,
        error: `AI endpoint HTTP ${res.status}: ${await res.text()}`,
      };
    }
    const data = (await res.json()) as {
      choices?: Array<{
        message?: { content?: string; refusal?: string | null };
        finish_reason?: string;
      }>;
      model?: string;
      usage?: { prompt_tokens?: number; completion_tokens?: number };
    };
    const choice = data.choices?.[0];
    return {
      ok: true,
      text: choice?.message?.content ?? '',
      model: data.model ?? model,
      inputTokens: data.usage?.prompt_tokens ?? 0,
      outputTokens: data.usage?.completion_tokens ?? 0,
      finishReason: choice?.message?.refusal ? 'refused' : finishReasonOf(choice?.finish_reason),
    };
  } catch (err) {
    // The caller's stop and the time limit are not network failures: a code of their own.
    if (controller.signal.aborted) {
      return {
        ok: false,
        text: '',
        model: cfg.model,
        inputTokens: 0,
        outputTokens: 0,
        error: timedOut ? 'timeout' : 'aborted',
      };
    }
    return {
      ok: false,
      text: '',
      model: cfg.model,
      inputTokens: 0,
      outputTokens: 0,
      error: formatCorsOrFetchError(err, 'AI provider'),
    };
  } finally {
    cleanup();
  }
}

/** A provider's stop reason (Anthropic's `stop_reason`, an OpenAI-compatible `finish_reason`). */
function finishReasonOf(reason: string | undefined): 'stop' | 'length' | 'refused' | 'other' {
  switch (reason) {
    case 'end_turn':
    case 'stop':
    case 'stop_sequence':
      return 'stop';
    case 'max_tokens':
    case 'length':
      return 'length';
    case 'refusal':
    case 'content_filter':
      return 'refused';
    default:
      return 'other';
  }
}

/** How long the provider may take for the writing help (the desktop app's limit). */
const WRITING_TIMEOUT_MS = 300_000;

/**
 * The writing help in the browser edition: Rust builds the prompt (`writing.request`), the page
 * asks the configured provider as it does for the chat ([`browserSendAiMessage`]), and Rust cleans
 * the answer and diffs it (`writing.finish`). Every failure — no provider, a provider error, an
 * unreachable endpoint, a refusal, an empty answer, a stop or the time limit — comes back as an
 * error (a code of `WRITING_ERROR_CODES` where the window words it); nothing is made up. An answer
 * the model cut off at its length limit is returned with `cutOff`.
 */
export async function browserWritingRun(
  args: AiWritingArgs,
  signal?: AbortSignal,
): Promise<AiWritingResultDto> {
  const cfg = getBrowserAiConfig();
  const failure = (error: string, configured = true): AiWritingResultDto => ({
    ok: false,
    configured,
    result: '',
    replacement: '',
    diff: [],
    model: cfg.effectiveModel,
    error,
  });
  if (cfg.provider === 'none') return failure('not_configured', false);
  const client = getActiveBrowserClient();
  if (!client) return failure('notebook_not_open');
  const { targetLanguage, ...rest } = args;
  const run = { ...rest, targetLanguage: targetLanguage ?? '' };
  // A stop is looked for before and after each step: nothing goes on for a request that ended.
  if (signal?.aborted) return failure('aborted');
  const built = await client.call('writing.request', run);
  if (signal?.aborted) return failure('aborted');
  if (built.problem) return failure(built.problem);
  const sent = await browserSendAiMessage({
    messages: [{ role: 'user', text: built.message }],
    system: built.system,
    maxTokens: built.maxTokens,
    timeoutMs: WRITING_TIMEOUT_MS,
    ...(signal ? { signal } : {}),
  });
  if (signal?.aborted) return failure('aborted');
  if (!sent.ok) {
    return { ...failure(sent.error ?? 'provider_no_answer'), model: sent.model || cfg.effectiveModel };
  }
  if (sent.finishReason === 'refused') return failure('refused');
  const done = await client.call('writing.finish', { ...run, answer: sent.text });
  if (signal?.aborted) return failure('aborted');
  if (done.problem) return failure(done.problem);
  // (An answer that is empty after cleaning is returned as it is: the dialog words it — "nothing
  // to add" for a continuation, an error for the others.)
  return {
    ok: true,
    configured: true,
    result: done.result,
    replacement: done.replacement,
    diff: done.diff.map((change) => ({
      kind: change.kind === 'added' ? 'added' : change.kind === 'removed' ? 'removed' : 'same',
      text: change.text,
    })),
    model: sent.model,
    ...(sent.finishReason === 'length' ? { cutOff: true } : {}),
  };
}

export async function browserTestAiConnection(
  payload?: SaveAiConfigPayload,
): Promise<AiTestResult> {
  const res = await browserSendAiMessage(
    { messages: [{ role: 'user', text: 'Reply with OK.' }] },
    payload,
  );
  return {
    ok: res.ok,
    message: res.ok ? `Connected (${res.model})` : (res.error ?? 'Connection failed'),
    model: res.model || undefined,
  };
}

/* -------------------------------------------------------------------------- */
/* 3. Browser GitHub & CalDAV Connectivity                                    */
/* -------------------------------------------------------------------------- */

const DEFAULT_GIT_API = {
  github: 'https://api.github.com',
  gitlab: 'https://gitlab.com',
  forgejo: 'https://codeberg.org',
} as const;

/** The server a Git host config names: an empty field means the host kind's own. */
function gitApiBase(hostKind: GitHubConfigDto['hostKind'], apiBaseUrl: string): string {
  const base = apiBaseUrl.trim().replace(/\/+$/, '');
  // GitHub's address under another kind is what a blank field used to be saved as.
  const blank = !base || (hostKind !== 'github' && base === DEFAULT_GIT_API.github);
  return blank ? DEFAULT_GIT_API[hostKind] : base;
}

/** The stored Git token when it was given for this host kind and the server of `url`, else ''. */
function storedGitToken(hostKind: GitHubConfigDto['hostKind'], url: string): string {
  return boundSecret(KEY_GH_SECRET, `${hostKind} ${destinationOf(url)}`, () => {
    const saved = readJson<Partial<GitHubConfigDto> | null>(KEY_GH_CFG, null);
    if (!saved) return null;
    const kind = saved.hostKind ?? 'github';
    return `${kind} ${destinationOf(gitApiBase(kind, saved.apiBaseUrl ?? ''))}`;
  });
}

export function getBrowserGithubConfig(): GitHubConfigDto {
  const stored = readJson<Partial<GitHubConfigDto>>(KEY_GH_CFG, {});
  const hostKind =
    stored.hostKind === 'gitlab' || stored.hostKind === 'forgejo' ? stored.hostKind : 'github';
  const apiBaseUrl = gitApiBase(hostKind, stored.apiBaseUrl ?? '');
  return {
    hostKind,
    apiBaseUrl,
    owner: stored.owner ?? '',
    repo: stored.repo ?? '',
    branch: stored.branch ?? 'main',
    subdir: stored.subdir ?? '',
    hasToken: Boolean(storedGitToken(hostKind, apiBaseUrl)),
    autoPullOnOpen: Boolean(stored.autoPullOnOpen),
    commitAuthorName: stored.commitAuthorName ?? '',
    commitAuthorEmail: stored.commitAuthorEmail ?? '',
    lastSyncedAt: stored.lastSyncedAt ?? '',
    lastCommitSha: stored.lastCommitSha ?? '',
  };
}

export function saveBrowserGithubConfig(payload: SaveGitHubConfigPayload): GitHubConfigDto {
  const prev = getBrowserGithubConfig();
  const apiBaseUrl = gitApiBase(payload.hostKind, payload.apiBaseUrl);
  // A token is never carried over to another host kind or server without being given again.
  const token = payload.clearToken
    ? ''
    : payload.token?.trim() || storedGitToken(payload.hostKind, apiBaseUrl);
  writeBoundSecret(KEY_GH_SECRET, token, `${payload.hostKind} ${destinationOf(apiBaseUrl)}`);
  const next: GitHubConfigDto = {
    hostKind: payload.hostKind,
    apiBaseUrl,
    owner: payload.owner.trim(),
    repo: payload.repo.trim(),
    branch: payload.branch.trim() || 'main',
    subdir: payload.subdir.trim(),
    hasToken: Boolean(token),
    autoPullOnOpen: Boolean(payload.autoPullOnOpen),
    commitAuthorName: (payload.commitAuthorName ?? '').trim(),
    commitAuthorEmail: (payload.commitAuthorEmail ?? '').trim(),
    lastSyncedAt: prev.lastSyncedAt,
    lastCommitSha: prev.lastCommitSha,
  };
  writeJson(KEY_GH_CFG, next);
  return next;
}

export async function browserTestGithubConnection(
  payload?: SaveGitHubConfigPayload,
): Promise<GitHubTestResult> {
  const saved = getBrowserGithubConfig();
  const cfg = payload
    ? {
        ...saved,
        hostKind: payload.hostKind,
        apiBaseUrl: gitApiBase(payload.hostKind, payload.apiBaseUrl),
        owner: payload.owner.trim(),
        repo: payload.repo.trim(),
        branch: payload.branch.trim() || 'main',
        subdir: payload.subdir.trim(),
      }
    : saved;
  if (!cfg.owner || !cfg.repo) {
    return {
      ok: false,
      message: 'Repository owner and name are required.',
      defaultBranch: '',
      headSha: '',
    };
  }
  let url: string;
  const headers: Record<string, string> = {};
  // A stored token goes only to the server it was given for.
  const tokenFor = (target: string): string =>
    payload?.clearToken ? '' : payload?.token?.trim() || storedGitToken(cfg.hostKind, target);
  if (cfg.hostKind === 'gitlab') {
    const root = cfg.apiBaseUrl.replace(/\/api\/v4$/i, '');
    const projectPath = encodeURIComponent(`${cfg.owner}/${cfg.repo}`);
    url = `${root}/api/v4/projects/${projectPath}`;
    headers.Accept = 'application/json';
    const token = tokenFor(url);
    if (token) headers['PRIVATE-TOKEN'] = token;
  } else if (cfg.hostKind === 'forgejo') {
    const root = cfg.apiBaseUrl.replace(/\/api\/v1$/i, '');
    url = `${root}/api/v1/repos/${encodeURIComponent(cfg.owner)}/${encodeURIComponent(cfg.repo)}`;
    headers.Accept = 'application/json';
    const token = tokenFor(url);
    if (token) headers.Authorization = `token ${token}`;
  } else {
    url = `${cfg.apiBaseUrl}/repos/${encodeURIComponent(cfg.owner)}/${encodeURIComponent(cfg.repo)}`;
    headers.Accept = 'application/vnd.github+json';
    const token = tokenFor(url);
    if (token) headers.Authorization = `Bearer ${token}`;
  }
  try {
    const res = await fetch(url, { headers });
    if (!res.ok) {
      return {
        ok: false,
        message: `Git host HTTP ${res.status}`,
        defaultBranch: '',
        headSha: '',
      };
    }
    const json = (await res.json()) as {
      full_name?: string;
      path_with_namespace?: string;
      default_branch?: string;
    };
    const displayName = json.full_name ?? json.path_with_namespace ?? `${cfg.owner}/${cfg.repo}`;
    return {
      ok: true,
      message: `Connected to ${displayName}`,
      defaultBranch: json.default_branch ?? cfg.branch,
      headSha: '',
    };
  } catch (err) {
    const serviceLabel =
      cfg.hostKind === 'gitlab' ? 'GitLab' : cfg.hostKind === 'forgejo' ? 'Forgejo' : 'GitHub';
    return {
      ok: false,
      message: formatCorsOrFetchError(err, serviceLabel),
      defaultBranch: '',
      headSha: '',
    };
  }
}

type CaldavAddresses = Partial<
  Pick<CalDavConfigDto, 'serverUrl' | 'calendarUrl' | 'taskListUrl'>
>;

/** What an account's password is bound to: its server, or without one its calendar's. */
function caldavDestination(account: CaldavAddresses): string {
  const { serverUrl, calendarUrl, taskListUrl } = account;
  return destinationOf(serverUrl?.trim() || calendarUrl?.trim() || taskListUrl?.trim() || '');
}

/**
 * The stored password of the primary account, or of the extra account `id`, when it was given for
 * `destination`, else ''.
 */
function storedCaldavPassword(id: string | null, destination: string | null): string {
  const key = id === null ? KEY_CALDAV_SECRET : `${KEY_CALDAV_EXTRA_SECRET_PREFIX}${id}`;
  return boundSecret(key, destination, () => {
    const saved = readJson<Partial<CalDavConfigDto> | null>(KEY_CALDAV_CFG, null);
    const account = id === null ? saved : saved?.extraAccounts?.find((a) => a.id === id);
    return account ? caldavDestination(account) : null;
  });
}

export function getBrowserCaldavConfig(): CalDavConfigDto {
  const stored = readJson<Partial<CalDavConfigDto>>(KEY_CALDAV_CFG, {});
  const extraAccounts = Array.isArray(stored.extraAccounts)
    ? stored.extraAccounts.map((acct) => ({
        ...acct,
        hasPassword: Boolean(storedCaldavPassword(acct.id, caldavDestination(acct))),
      }))
    : [];
  return {
    enabled: Boolean(stored.enabled),
    serverUrl: stored.serverUrl ?? '',
    username: stored.username ?? '',
    hasPassword: Boolean(storedCaldavPassword(null, caldavDestination(stored))),
    emailAddresses: Array.isArray(stored.emailAddresses) ? stored.emailAddresses : [],
    calendarUrl: stored.calendarUrl ?? '',
    taskListUrl: stored.taskListUrl ?? '',
    icsFeedUrls: Array.isArray(stored.icsFeedUrls) ? stored.icsFeedUrls : [],
    syncTasksBidirectional: Boolean(stored.syncTasksBidirectional),
    alarmsEnabled: stored.alarmsEnabled !== false,
    extraAccounts,
    lastSyncedAt: stored.lastSyncedAt ?? '',
  };
}

export function saveBrowserCaldavConfig(payload: SaveCalDavConfigPayload): CalDavConfigDto {
  const prev = getBrowserCaldavConfig();
  // A password is never carried over to another server without being given again.
  const destination = caldavDestination(payload);
  const password = payload.clearPassword
    ? ''
    : payload.password || storedCaldavPassword(null, destination);
  writeBoundSecret(KEY_CALDAV_SECRET, password, destination);
  const extraAccounts = (payload.extraAccounts ?? []).map((acct, idx) => {
    const id = acct.id?.trim() || `acct-${idx + 1}`;
    const secretKey = `${KEY_CALDAV_EXTRA_SECRET_PREFIX}${id}`;
    const acctDestination = caldavDestination(acct);
    const acctPassword = acct.clearPassword
      ? ''
      : acct.password || storedCaldavPassword(id, acctDestination);
    writeBoundSecret(secretKey, acctPassword, acctDestination);
    return {
      id,
      label: acct.label.trim(),
      enabled: acct.enabled !== false,
      serverUrl: acct.serverUrl.trim(),
      username: acct.username.trim(),
      hasPassword: Boolean(acctPassword),
      emailAddresses: (acct.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
      calendarUrl: acct.calendarUrl.trim(),
      calendarName: (acct.calendarName ?? '').trim(),
      taskListUrl: acct.taskListUrl.trim(),
      syncTasksBidirectional: Boolean(acct.syncTasksBidirectional),
      alarmsEnabled: acct.alarmsEnabled !== false,
    };
  });
  const nextIds = new Set(extraAccounts.map((a) => a.id));
  for (const prevAcct of prev.extraAccounts) {
    if (!nextIds.has(prevAcct.id)) {
      writeBoundSecret(`${KEY_CALDAV_EXTRA_SECRET_PREFIX}${prevAcct.id}`, '', '');
    }
  }
  const next: CalDavConfigDto = {
    enabled: Boolean(payload.enabled),
    serverUrl: payload.serverUrl.trim(),
    username: payload.username.trim(),
    hasPassword: Boolean(password),
    emailAddresses: (payload.emailAddresses ?? []).map((e) => e.trim()).filter(Boolean),
    calendarUrl: payload.calendarUrl.trim(),
    taskListUrl: payload.taskListUrl.trim(),
    icsFeedUrls: payload.icsFeedUrls.map((u) => u.trim()).filter(Boolean),
    syncTasksBidirectional: Boolean(payload.syncTasksBidirectional),
    alarmsEnabled: payload.alarmsEnabled !== false,
    extraAccounts,
    lastSyncedAt: prev.lastSyncedAt,
  };
  writeJson(KEY_CALDAV_CFG, next);
  return next;
}

export async function browserTestCaldavConnection(
  payload?: SaveCalDavConfigPayload,
): Promise<CalDavTestResult> {
  const saved = getBrowserCaldavConfig();
  const cfg = payload
    ? {
        ...saved,
        serverUrl: payload.serverUrl.trim(),
        username: payload.username.trim(),
      }
    : saved;
  if (!cfg.serverUrl) {
    return { ok: false, message: 'CalDAV server URL is required.', calendars: [] };
  }
  // A stored password goes only to the server it was given for, and only the tested account's.
  const accountId = payload?.accountId?.trim() || null;
  const password = payload?.clearPassword
    ? ''
    : payload?.password || storedCaldavPassword(accountId, webOrigin(cfg.serverUrl));
  const headers: Record<string, string> = { Depth: '0' };
  if (cfg.username && password) {
    headers.Authorization = `Basic ${base64EncodeUtf8(`${cfg.username}:${password}`)}`;
  }
  try {
    const res = await fetch(cfg.serverUrl, { method: 'PROPFIND', headers });
    if (res.ok || res.status === 207) {
      return {
        ok: true,
        message: `Connected (${res.status})`,
        calendars: [
          {
            url: cfg.serverUrl,
            displayName: 'Default Calendar',
            supportsEvents: true,
            supportsTasks: true,
          },
        ],
      };
    }
    return { ok: false, message: `CalDAV HTTP ${res.status}`, calendars: [] };
  } catch (err) {
    return { ok: false, message: formatCorsOrFetchError(err, 'CalDAV'), calendars: [] };
  }
}

/* -------------------------------------------------------------------------- */
/* 4. Browser Import / Export / Static HTML & BRL1 Web Crypto Publishing      */
/* -------------------------------------------------------------------------- */

export function browserListIoCapabilities(): IoCapabilitiesDto {
  return {
    importers: [
      {
        id: 'markdown',
        name: 'Markdown (.md)',
        description: 'Import plain Markdown files directly into the browser notebook',
        extensions: ['.md', '.markdown', '.txt'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
      {
        id: 'obsidian',
        name: 'Obsidian / Logseq notes',
        description: 'Import Markdown notes with wiki-links and YAML frontmatter',
        extensions: ['.md'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
      {
        id: 'csv',
        name: 'CSV table',
        description: 'Import CSV rows as a Markdown table page',
        extensions: ['.csv', '.tsv'],
        acceptsDirectory: false,
        acceptsFile: true,
      },
    ],
    exporters: [
      {
        id: 'markdown-json',
        name: 'Notebook JSON Bundle',
        description: 'Download every page as a portable JSON archive',
        defaultExtension: '.json',
        producesDirectory: false,
      },
      {
        id: 'html-static',
        name: 'Static HTML Site',
        description: 'Single-file offline HTML export (optional BRL1 password protection)',
        defaultExtension: '.html',
        producesDirectory: false,
      },
    ],
  };
}

/** True when `path` names a whole encrypted note (`.mdenc` or legacy `.encrypted`, any case). */
function isEncryptedNotePath(path: string): boolean {
  const lower = path.toLowerCase();
  return lower.endsWith('.mdenc') || lower.endsWith('.encrypted');
}

/**
 * Logical vault path stem of an encrypted note (`.mdenc`, legacy `.encrypted`, or
 * `.md.encrypted` / `.markdown.encrypted`, any letter case), or `null` when `path` is not an
 * encrypted note.
 */
function encryptedNoteStem(path: string): string | null {
  if (!isEncryptedNotePath(path)) return null;
  const withoutEnc = path.replace(/\.(mdenc|encrypted)$/i, '');
  const stem = withoutEnc.replace(/\.(md|markdown)$/i, '');
  const leaf = stem.split('/').pop() ?? '';
  return leaf.length > 0 ? stem : null;
}

/** Normalizes a folder path for import collision checks (`\` → `/`, trims slashes, NFC). */
function normalizeImportFolder(folder: string | undefined): string {
  if (!folder) return '';
  const cleaned = folder
    .normalize('NFC')
    .replace(/\\/g, '/')
    .replace(/^\/+|\/+$/g, '')
    .trim();
  return cleaned === '.' ? '' : cleaned;
}

/** Case- and NFC/NFD-insensitive comparison key for vault paths and page stems. */
function normalizeImportKey(path: string): string {
  return path.normalize('NFC').replace(/\\/g, '/').replace(/^\/+|\/+$/g, '').toLowerCase();
}

/** Canonical ISO date (`YYYY-MM-DD`) when `leaf` is a daily journal stem (`YYYY-MM-DD` or `YYYY_MM_DD`). */
function canonicalJournalDate(leaf: string): string | null {
  const m = /^(\d{4})[-_](\d{2})[-_](\d{2})$/.exec(leaf.normalize('NFC').trim());
  return m ? `${m[1]}-${m[2]}-${m[3]}` : null;
}

export async function browserImportTextFiles(
  files: Array<{ name: string; content: string }>,
  client: BrulionClient | null = getActiveBrowserClient(),
  options?: { importerId?: string; targetFolder?: string; dryRun?: boolean },
): Promise<ImportRunResult> {
  if (!client) {
    throw new Error('No active browser vault available.');
  }

  const explicitFolder = normalizeImportFolder(options?.targetFolder);
  let newPagesFolder = '';
  let journalsFolder = 'journals';
  try {
    const cfg = await client.call('vault.getConfig', {});
    newPagesFolder = normalizeImportFolder(cfg.newPagesFolder);
    journalsFolder = normalizeImportFolder(cfg.journalsFolder) || 'journals';
  } catch (err) {
    // Minimal or mock transports may not implement `vault.getConfig`.
    console.warn('[brulion] browserImportTextFiles: vault.getConfig failed; using default folders:', err);
  }
  const destFolder = explicitFolder || newPagesFolder;
  const destFolderKey = normalizeImportKey(destFolder);
  const journalsFolderKey = normalizeImportKey(journalsFolder);

  const encryptedByStem = new Map<string, string>();
  const encryptedJournalByDate = new Map<string, string>();
  try {
    const existingPages = await listAllPages(client);
    for (const page of existingPages) {
      if (!page.encrypted && !isEncryptedNotePath(page.id)) continue;
      const stem = encryptedNoteStem(page.id);
      if (!stem) continue;
      const normStem = normalizeImportKey(stem);
      if (!encryptedByStem.has(normStem)) {
        encryptedByStem.set(normStem, page.id);
      }
      const slash = stem.lastIndexOf('/');
      const pageFolderKey = slash >= 0 ? normalizeImportKey(stem.slice(0, slash)) : '';
      const pageLeaf = slash >= 0 ? stem.slice(slash + 1) : stem;
      const day = canonicalJournalDate(pageLeaf);
      if (day && pageFolderKey === journalsFolderKey && !encryptedJournalByDate.has(day)) {
        encryptedJournalByDate.set(day, page.id);
      }
    }
  } catch (err) {
    // Minimal transports may not support `tree.list`; `page.create` guard below still applies.
    console.warn('[brulion] browserImportTextFiles: tree.list failed; relying on page.create guard:', err);
  }

  let importedPages = 0;
  let skipped = 0;
  const samplePaths: string[] = [];
  const warnings: string[] = [];
  for (const file of files) {
    const cleanName = file.name.split(/[/\\]/).pop() || file.name;
    const title =
      cleanName.replace(/\.(md|markdown|txt|csv|tsv)$/i, '').trim() || `Import ${importedPages + 1}`;
    const targetStemKey = normalizeImportKey(destFolder ? `${destFolder}/${title}` : title);
    const targetDay = destFolderKey === journalsFolderKey ? canonicalJournalDate(title) : null;
    const conflictingEncrypted =
      encryptedByStem.get(targetStemKey) ??
      (targetDay ? encryptedJournalByDate.get(targetDay) : undefined);
    if (conflictingEncrypted) {
      skipped += 1;
      warnings.push(
        `Skipped "${cleanName}": encrypted page "${conflictingEncrypted}" already exists.`,
      );
      continue;
    }

    let name = title;
    if (!options?.dryRun) {
      const first = await client.call('page.create', {
        title,
        ...(explicitFolder ? { folderId: explicitFolder } : {}),
      });
      if (first.existing && (first.encrypted || isEncryptedNotePath(first.id))) {
        skipped += 1;
        warnings.push(`Skipped "${cleanName}": encrypted page "${first.id}" already exists.`);
        continue;
      }
      const created = first.existing
        ? await createNewPage(client, title, explicitFolder || undefined)
        : first;
      if (created.encrypted || isEncryptedNotePath(created.id)) {
        skipped += 1;
        warnings.push(`Skipped "${cleanName}": encrypted page "${created.id}" already exists.`);
        continue;
      }
      await client.call('page.write', { pageId: created.id, content: file.content });
      name = created.title;
    }
    importedPages += 1;
    if (samplePaths.length < 10) samplePaths.push(`${name}.md`);
  }
  return {
    importerId: options?.importerId || 'markdown',
    ...(options?.dryRun !== undefined ? { dryRun: options.dryRun } : {}),
    importedPages,
    importedAssets: 0,
    skipped,
    samplePaths,
    warnings,
    targetFolder: options?.targetFolder || '/',
  };
}

export async function browserRunImport(
  request: ImportRunRequest,
  client: BrulionClient | null = getActiveBrowserClient(),
): Promise<ImportRunResult> {
  if (!client) {
    throw new Error('Browser import requires an active notebook.');
  }
  if (Array.isArray(request.files) && request.files.length > 0) {
    return browserImportTextFiles(request.files, client, {
      importerId: request.importerId,
      targetFolder: request.targetFolder,
      dryRun: request.dryRun,
    });
  }
  if (typeof request.content === 'string' && request.content.length > 0) {
    const name = request.sourcePath.split(/[/\\]/).pop() || 'imported.md';
    return browserImportTextFiles([{ name, content: request.content }], client, {
      importerId: request.importerId,
      targetFolder: request.targetFolder,
      dryRun: request.dryRun,
    });
  }
  return {
    importerId: request.importerId || 'markdown',
    ...(request.dryRun !== undefined ? { dryRun: request.dryRun } : {}),
    importedPages: 0,
    importedAssets: 0,
    skipped: 1,
    samplePaths: [],
    warnings: [
      'Direct filesystem path import is unavailable in the browser. Select local Markdown/CSV files via the file picker to import their contents.',
    ],
    targetFolder: request.targetFolder || '/',
  };
}

/**
 * Encrypts plaintext into the exact Brulion `BRL1` sealed envelope using browser Web Crypto
 * (PBKDF2-HMAC-SHA256 600,000 iterations + AES-256-GCM).
 */
export async function sealBrl1Browser(plaintext: string, passphrase: string): Promise<string> {
  const subtle = globalThis.crypto?.subtle;
  if (!subtle) {
    throw new Error('Web Crypto SubtleCrypto is unavailable in this browser context.');
  }
  const enc = new TextEncoder();
  const salt = globalThis.crypto.getRandomValues(new Uint8Array(16));
  const iv = globalThis.crypto.getRandomValues(new Uint8Array(12));
  const keyMat = await subtle.importKey('raw', enc.encode(passphrase), 'PBKDF2', false, [
    'deriveKey',
  ]);
  const aesKey = await subtle.deriveKey(
    { name: 'PBKDF2', salt, iterations: 600_000, hash: 'SHA-256' },
    keyMat,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt'],
  );
  const cipherBuf = await subtle.encrypt({ name: 'AES-GCM', iv }, aesKey, enc.encode(plaintext));
  const cipher = new Uint8Array(cipherBuf);
  const magic = enc.encode('BRL1');
  const combined = new Uint8Array(magic.length + salt.length + iv.length + cipher.length);
  combined.set(magic, 0);
  combined.set(salt, magic.length);
  combined.set(iv, magic.length + salt.length);
  combined.set(cipher, magic.length + salt.length + iv.length);
  return bytesToBase64(combined);
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function triggerBrowserDownload(filename: string, content: string, mime: string): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined' || !URL.createObjectURL) {
    return;
  }
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  setTimeout(() => {
    if (typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
      URL.revokeObjectURL(url);
    }
  }, 1000);
}

interface ScopedPublishSelection {
  selected: Array<{ page: TreePageRef; markdown: string }>;
  excludedCount: number;
}

function pageMatchesTag(
  tags: string[] | undefined,
  markdown: string,
  normalizedTag: string,
): boolean {
  if (Array.isArray(tags)) {
    for (const t of tags) {
      if (t.trim().replace(/^#/, '').toLowerCase() === normalizedTag) {
        return true;
      }
    }
  }
  const re = /(?:^|[\s(])#([a-zA-Z0-9_\-/]+)/g;
  let m: RegExpExecArray | null = re.exec(markdown);
  while (m) {
    if ((m[1] ?? '').toLowerCase() === normalizedTag) {
      return true;
    }
    m = re.exec(markdown);
  }
  return false;
}

async function selectPagesForPublish(
  client: BrulionClient,
  request: { scope: PublishRequest['scope']; pageId?: string; tag?: string },
): Promise<ScopedPublishSelection> {
  const allPages = await listAllPages(client);
  let candidates: TreePageRef[];
  if (request.scope === 'page') {
    const targetId = request.pageId?.trim();
    candidates = targetId ? allPages.filter((p) => p.id === targetId) : [];
  } else {
    candidates = allPages;
  }

  const normalizedTag =
    request.scope === 'tag' ? (request.tag ?? '').trim().replace(/^#/, '').toLowerCase() : '';
  const selected: Array<{ page: TreePageRef; markdown: string }> = [];

  for (const p of candidates) {
    const detail = await client.call('page.read', { pageId: p.id });
    const markdown = extractPageMarkdown(detail);
    if (request.scope === 'tag') {
      if (!normalizedTag || !pageMatchesTag(detail.tags, markdown, normalizedTag)) {
        continue;
      }
    }
    selected.push({ page: p, markdown });
  }

  return {
    selected,
    excludedCount: Math.max(0, allPages.length - selected.length),
  };
}

function buildBrl1LockedHtml(title: string, sealed: string, passwordHint?: string): string {
  const hintHtml = passwordHint?.trim()
    ? `<p data-hint="true">${escapeHtml(passwordHint.trim())}</p>`
    : '';
  const unlockScript = `
(function(){
  var form = document.getElementById('brl1-unlock-form');
  var input = document.getElementById('brl1-pass');
  var status = document.getElementById('brl1-status');
  var main = document.querySelector('main[data-brl1]');
  if (!form || !input || !main) return;
  form.addEventListener('submit', async function(ev) {
    ev.preventDefault();
    var pass = input.value;
    if (!pass) return;
    if (!window.crypto || !window.crypto.subtle) {
      if (status) status.textContent = 'Web Crypto requires HTTPS or localhost to unlock this file.';
      return;
    }
    if (status) status.textContent = 'Unlocking...';
    try {
      var b64 = main.getAttribute('data-brl1') || '';
      var bin = atob(b64);
      var bytes = new Uint8Array(bin.length);
      for (var i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      var magic = new TextDecoder().decode(bytes.slice(0, 4));
      if (magic !== 'BRL1') throw new Error('Invalid BRL1 envelope');
      var salt = bytes.slice(4, 20);
      var iv = bytes.slice(20, 32);
      var cipher = bytes.slice(32);
      var keyMat = await crypto.subtle.importKey('raw', new TextEncoder().encode(pass), 'PBKDF2', false, ['deriveKey']);
      var aesKey = await crypto.subtle.deriveKey({ name: 'PBKDF2', salt: salt, iterations: 600000, hash: 'SHA-256' }, keyMat, { name: 'AES-GCM', length: 256 }, false, ['decrypt']);
      var plainBuf = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: iv }, aesKey, cipher);
      var html = new TextDecoder().decode(plainBuf);
      document.open();
      document.write(html);
      document.close();
    } catch (err) {
      if (status) status.textContent = 'Incorrect password or corrupt envelope.';
    }
  });
})();`.trim();
  return `<!doctype html><html><head><meta charset="utf-8"><meta name="color-scheme" content="light dark"><title>${escapeHtml(title)} (Locked)</title><style>body{font-family:system-ui,-apple-system,sans-serif;max-width:460px;margin:10vh auto;padding:24px;line-height:1.5;color:CanvasText;background:Canvas}main{border:1px solid GrayText;border-radius:12px;padding:24px}form{display:flex;gap:8px;margin-top:16px}input{flex:1;padding:8px 10px;border:1px solid GrayText;border-radius:6px;font-size:14px}button{padding:8px 14px;border:none;border-radius:6px;background:Highlight;color:HighlightText;font-size:14px;cursor:pointer}#brl1-status{margin-top:12px;font-size:13px;font-weight:600}</style></head><body><main data-brl1="${sealed}"><h1>${escapeHtml(title)}</h1>${hintHtml}<p>Protected with Brulion BRL1 (PBKDF2-SHA256 + AES-256-GCM).</p><form id="brl1-unlock-form"><input id="brl1-pass" type="password" placeholder="Password" autocomplete="current-password" required><button type="submit">Unlock</button></form><p id="brl1-status" role="status"></p></main><script>${unlockScript}</script></body></html>`;
}

export async function browserRunExport(
  request: ExportRunRequest,
  client: BrulionClient | null = getActiveBrowserClient(),
): Promise<ExportRunResult> {
  if (!client) throw new Error('No active browser vault available.');
  const allPages = await listAllPages(client);
  const filterIds =
    Array.isArray(request.pageIds) && request.pageIds.length > 0
      ? new Set(request.pageIds)
      : null;
  const pages = filterIds ? allPages.filter((p) => filterIds.has(p.id)) : allPages;
  const exported: Array<{ title: string; markdown: string }> = [];
  for (const p of pages) {
    const detail = await client.call('page.read', { pageId: p.id });
    exported.push({
      title: p.title,
      markdown: extractPageMarkdown(detail),
    });
  }
  const isHtml = request.exporterId.includes('html');
  const content = isHtml
    ? `<!doctype html><html><head><meta charset="utf-8"><title>Brulion Export</title></head><body>${exported
        .map(
          (e) =>
            `<article><h1>${escapeHtml(e.title)}</h1><pre>${escapeHtml(e.markdown)}</pre></article>`,
        )
        .join('\n')}</body></html>`
    : JSON.stringify({ version: '0.54.0', pages: exported }, null, 2);
  const outName = isHtml ? 'brulion-export.html' : 'brulion-export.json';
  triggerBrowserDownload(
    outName,
    content,
    isHtml ? 'text/html;charset=utf-8' : 'application/json',
  );
  return {
    exporterId: request.exporterId,
    filesWritten: exported.length,
    totalBytes: new TextEncoder().encode(content).byteLength,
    outputPath: outName,
    warnings: [],
  };
}

export async function browserPublishPreview(
  request: PublishRequest,
  client: BrulionClient | null = getActiveBrowserClient(),
): Promise<PublishPreviewResult> {
  if (!client) {
    return { pageCount: 0, assetCount: 0, totalBytes: 0, excludedCount: 0, samplePaths: [] };
  }
  const { selected, excludedCount } = await selectPagesForPublish(client, request);
  const enc = new TextEncoder();
  const totalBytes = selected.reduce(
    (sum, item) => sum + enc.encode(item.markdown).byteLength + 128,
    0,
  );
  return {
    pageCount: selected.length,
    assetCount: 0,
    totalBytes,
    excludedCount,
    samplePaths: selected.slice(0, 10).map((item) => `${item.page.title}.html`),
  };
}

export async function browserPublishStaticSite(
  request: PublishFolderRequest,
  client: BrulionClient | null = getActiveBrowserClient(),
): Promise<PublishFolderResult> {
  if (!client) throw new Error('No active browser vault available.');
  const { selected, excludedCount } = await selectPagesForPublish(client, request);
  const sections = selected.map(
    ({ page, markdown }) =>
      `<section><h2>${escapeHtml(page.title)}</h2><pre>${escapeHtml(markdown)}</pre></section>`,
  );
  const title = request.siteTitle || 'Brulion';
  const rawHtml = `<!doctype html><html><head><meta charset="utf-8"><title>${escapeHtml(title)}</title></head><body><h1>${escapeHtml(title)}</h1>${sections.join('\n')}</body></html>`;

  const isProtected = Boolean(request.password && request.password.trim().length > 0);
  let outputHtml = rawHtml;
  if (isProtected) {
    const sealed = await sealBrl1Browser(rawHtml, request.password!.trim());
    outputHtml = buildBrl1LockedHtml(title, sealed, request.passwordHint);
  }

  const fileName = `${title.replace(/\s+/g, '-').toLowerCase()}.html`;
  triggerBrowserDownload(fileName, outputHtml, 'text/html;charset=utf-8');
  return {
    filesWritten: selected.length > 0 ? 1 : 0,
    totalBytes: new TextEncoder().encode(outputHtml).byteLength,
    protected: isProtected,
    outputPath: fileName,
    indexPath: fileName,
    excludedCount,
  };
}

/* -------------------------------------------------------------------------- */
/* 5. Browser Hybrid Semantic Search (TF-IDF + cosine + trigram overlap)      */
/* -------------------------------------------------------------------------- */

function tokenizeTerms(text: string): string[] {
  return text
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .split(/[^a-z0-9]+/)
    .filter((tok) => tok.length >= 2);
}

function charTrigrams(text: string): Set<string> {
  const clean = text.toLowerCase().replace(/\s+/g, ' ').trim();
  const out = new Set<string>();
  for (let i = 0; i <= clean.length - 3; i += 1) {
    out.add(clean.slice(i, i + 3));
  }
  return out;
}

export async function browserSemanticStatus(
  client: BrulionClient | null = getActiveBrowserClient(),
): Promise<SemanticStatusDto> {
  const pages = client ? await listAllPages(client).catch(() => []) : [];
  return {
    indexedNotes: pages.length,
    indexedChunks: pages.length,
    vectorDim: 384,
    available: true,
    engine: 'browser-hybrid-tfidf',
    modelId: 'Browser Hybrid TF-IDF / Trigram',
    calibrated: true,
    modelDownloaded: true,
    runtimeAvailable: true,
  };
}

export async function browserSemanticReindex(
  client: BrulionClient | null = getActiveBrowserClient(),
): Promise<SemanticReindexResultDto> {
  const t0 = Date.now();
  const pages = client ? await listAllPages(client).catch(() => []) : [];
  return {
    ok: true,
    indexedNotes: pages.length,
    indexedChunks: pages.length,
    elapsedMs: Math.max(1, Date.now() - t0),
  };
}

export async function browserSemanticSearch(
  query: string,
  limit = 20,
  client: BrulionClient | null = getActiveBrowserClient(),
): Promise<SemanticSearchResultDto> {
  const trimmed = query.trim();
  if (!trimmed || !client) {
    return {
      query: trimmed,
      hits: [],
      indexedChunks: 0,
    };
  }
  const qTerms = tokenizeTerms(trimmed);
  const qGrams = charTrigrams(trimmed);
  const pages = await listAllPages(client);
  const docs: Array<{ pageId: string; path: string; title: string; text: string; terms: string[] }> =
    [];

  for (const p of pages.slice(0, 150)) {
    const detail = await client.call('page.read', { pageId: p.id });
    const text = extractPageMarkdown(detail);
    docs.push({
      pageId: p.id,
      path: `${p.folderName}/${p.title}.md`,
      title: p.title,
      text,
      terms: tokenizeTerms(`${p.title} ${text}`),
    });
  }

  const df = new Map<string, number>();
  for (const d of docs) {
    const unique = new Set(d.terms);
    for (const term of unique) {
      df.set(term, (df.get(term) ?? 0) + 1);
    }
  }

  const N = Math.max(1, docs.length);
  const hits: SemanticHitDto[] = [];
  for (const d of docs) {
    const tf = new Map<string, number>();
    for (const term of d.terms) tf.set(term, (tf.get(term) ?? 0) + 1);
    let lexical = 0;
    for (const qt of qTerms) {
      const f = tf.get(qt) ?? 0;
      if (f > 0) {
        const idf = Math.log(1 + N / (1 + (df.get(qt) ?? 0)));
        lexical += (1 + Math.log(f)) * idf;
      }
    }
    const dGrams = charTrigrams(`${d.title} ${d.text.slice(0, 600)}`);
    let overlap = 0;
    for (const g of qGrams) {
      if (dGrams.has(g)) overlap += 1;
    }
    const semantic =
      qGrams.size > 0 ? overlap / Math.sqrt(qGrams.size * Math.max(1, dGrams.size)) : 0;
    const score = Number((lexical * 0.5 + semantic * 2.5).toFixed(4));
    if (score > 0.05) {
      hits.push({
        pageId: d.pageId,
        path: d.path,
        title: d.title,
        snippet: d.text.slice(0, 180),
        score,
        semanticScore: Number(semantic.toFixed(4)),
        lexicalScore: Number(lexical.toFixed(4)),
      });
    }
  }
  hits.sort((a, b) => b.score - a.score);
  return {
    query: trimmed,
    hits: hits.slice(0, limit),
    indexedChunks: docs.length,
  };
}

/* -------------------------------------------------------------------------- */
/* 6. Browser Vault Automations (`localStorage` persisted)                    */
/* -------------------------------------------------------------------------- */

/** Stored rules; anything that is not an array of objects (corrupt storage) reads as none. */
function readRules(): VaultAutomationRuleDto[] {
  const raw = readJson<unknown>(KEY_RULES, []);
  if (!Array.isArray(raw)) return [];
  return raw.filter(
    (r): r is VaultAutomationRuleDto =>
      Boolean(r) && typeof r === 'object' && typeof (r as { id?: unknown }).id === 'string',
  );
}

export function browserListVaultRules(): VaultAutomationRuleListDto {
  const rules = readRules();
  return {
    rules,
    backgroundLoopActive: true,
    lastScheduleCheckAt: new Date().toISOString(),
  };
}

export function browserSaveVaultRule(input: VaultAutomationRuleInput): VaultAutomationRuleDto {
  const existing = readRules();
  const id = input.id && input.id.trim().length > 0 ? input.id.trim() : `rule-${Date.now()}`;
  const prev = existing.find((r) => r.id === id);
  const saved: VaultAutomationRuleDto = {
    id,
    name: input.name.trim() || 'Untitled rule',
    enabled: Boolean(input.enabled),
    trigger: input.trigger,
    filterFolder: (input.filterFolder ?? '').trim(),
    filterTag: (input.filterTag ?? '').trim(),
    filterContains: (input.filterContains ?? '').trim(),
    action: input.action,
    actionTarget: (input.actionTarget ?? '').trim(),
    actionPayload: (input.actionPayload ?? '').trim(),
    cooldownSeconds: Math.max(0, Math.floor(input.cooldownSeconds ?? 0)),
    runCount: prev?.runCount ?? 0,
    lastTriggeredAt: prev?.lastTriggeredAt ?? '',
    lastStatus: prev?.lastStatus ?? 'idle',
    lastError: prev?.lastError ?? '',
  };
  const next = prev ? existing.map((r) => (r.id === id ? saved : r)) : [...existing, saved];
  writeJson(KEY_RULES, next);
  return saved;
}

export function browserDeleteVaultRule(ruleId: string): { ok: boolean } {
  const existing = readRules();
  const next = existing.filter((r) => r.id !== ruleId);
  writeJson(KEY_RULES, next);
  return { ok: next.length < existing.length };
}

function ruleMatchesEvent(rule: VaultAutomationRuleDto, event: VaultEventInput): boolean {
  if (rule.trigger !== event.trigger) return false;
  if (rule.filterFolder && !(event.pagePath ?? '').startsWith(rule.filterFolder)) return false;
  if (rule.filterTag && (event.tag ?? '').toLowerCase() !== rule.filterTag.toLowerCase()) {
    return false;
  }
  if (
    rule.filterContains &&
    !(event.text ?? '').toLowerCase().includes(rule.filterContains.toLowerCase())
  ) {
    return false;
  }
  return true;
}

/** The only action the browser edition can carry out: it has no vault writer, AI or extension
 * host behind automations, so every other kind must be reported as not run. */
const BROWSER_SUPPORTED_RULE_ACTIONS: ReadonlySet<string> = new Set<VaultRuleActionKind>([
  'notify',
]);

function updateStoredRule(
  ruleId: string,
  patch: (r: VaultAutomationRuleDto) => VaultAutomationRuleDto,
): void {
  writeJson(KEY_RULES, readRules().map((r) => (r.id === ruleId ? patch(r) : r)));
}

async function executeBrowserRule(
  rule: VaultAutomationRuleDto,
  event: VaultEventInput,
): Promise<VaultRuleFireResultDto> {
  const nowMs = Date.now();
  const base = {
    ruleId: rule.id,
    ruleName: rule.name,
    trigger: rule.trigger,
    action: rule.action,
    targetPath: rule.actionTarget || event.pagePath || '',
    timestampMs: nowMs,
  };
  if (!BROWSER_SUPPORTED_RULE_ACTIONS.has(rule.action)) {
    const summary = `Rule "${rule.name}" did not run: action "${String(rule.action)}" is not supported in the browser (only "notify" is); use the desktop or Android app`;
    updateStoredRule(rule.id, (r) => ({ ...r, lastStatus: 'error', lastError: summary }));
    return { ...base, ok: false, summary };
  }
  await sendWebNotification({
    title: rule.name || 'Brulion Automation',
    body: rule.actionPayload || event.text || event.pagePath || '',
  });
  updateStoredRule(rule.id, (r) => ({
    ...r,
    runCount: (Number.isFinite(r.runCount) ? r.runCount : 0) + 1,
    lastTriggeredAt: new Date(nowMs).toISOString(),
    lastStatus: 'ok',
    lastError: '',
  }));
  return { ...base, ok: true, summary: `Rule "${rule.name}" ran in browser` };
}

/** True while an event-driven rule is inside its `cooldownSeconds` window after its last
 * successful run. An unset/zero cooldown, a missing or unparsable `lastTriggeredAt`, or one in
 * the future (clock moved back) never holds the rule back. */
function ruleInCooldown(rule: VaultAutomationRuleDto, nowMs: number): boolean {
  const cooldown = Number(rule.cooldownSeconds);
  if (!Number.isFinite(cooldown) || cooldown <= 0) return false;
  if (!rule.lastTriggeredAt) return false;
  const last = Date.parse(rule.lastTriggeredAt);
  if (!Number.isFinite(last)) return false;
  const elapsed = nowMs - last;
  return elapsed >= 0 && elapsed < cooldown * 1000;
}

/** Manual test-fire: runs the rule at once, ignoring `enabled`, filters and the cooldown. */
export async function browserTestFireVaultRule(
  ruleId: string,
  sampleEvent?: VaultEventInput,
): Promise<VaultRuleFireResultDto> {
  const rule = readRules().find((r) => r.id === ruleId);
  if (!rule) {
    return {
      ruleId,
      ruleName: ruleId,
      trigger: sampleEvent?.trigger ?? 'note_edited',
      action: 'notify',
      ok: false,
      targetPath: '',
      summary: 'Rule not found',
      timestampMs: Date.now(),
    };
  }
  return executeBrowserRule(rule, sampleEvent ?? { trigger: rule.trigger, text: 'Test event' });
}

/** An event from the vault: runs every enabled matching rule that is not in its cooldown. */
export async function browserFireVaultEvent(
  event: VaultEventInput,
): Promise<VaultRuleFireResultDto[]> {
  const nowMs = Date.now();
  const rules = readRules().filter(
    (r) => r.enabled && ruleMatchesEvent(r, event) && !ruleInCooldown(r, nowMs),
  );
  const results: VaultRuleFireResultDto[] = [];
  for (const rule of rules) {
    results.push(await executeBrowserRule(rule, event));
  }
  return results;
}

/* -------------------------------------------------------------------------- */
/* 7. Browser PDF Metadata & Persistent Annotations                           */
/* -------------------------------------------------------------------------- */

export function browserPdfInspect(
  relativePath: string,
  bytes?: Uint8Array,
): PdfInspectResultDto {
  const allAnns = readJson<Record<string, PdfAnnotationDto[]>>(KEY_PDF_ANNS, {});
  const annotations = allAnns[relativePath] ?? [];
  const outline: PdfOutlineEntryDto[] = [];

  if (bytes && bytes.length > 0) {
    const latin = new TextDecoder('latin1').decode(bytes);
    const titleMatches = Array.from(latin.matchAll(/\/Title\s*\(([^)]{1,120})\)/g));
    titleMatches.slice(0, 40).forEach((m, idx) => {
      outline.push({ title: m[1]!, page: idx + 1, level: 0, top: -1 });
    });
  }

  return {
    path: relativePath,
    sizeBytes: bytes?.byteLength ?? 0,
    outline,
    annotations,
  };
}

export function browserPdfAddAnnotation(
  options: PdfAddAnnotationOptions,
): PdfAddAnnotationResultDto {
  const allAnns = readJson<Record<string, PdfAnnotationDto[]>>(KEY_PDF_ANNS, {});
  const key = options.relativePath.trim();
  const list = allAnns[key] ?? [];
  const entry: PdfAnnotationDto = {
    page: Math.max(1, Math.floor(options.page)),
    index: list.length,
    kind: 'Text',
    text: options.text,
    author: options.author?.trim() || 'Browser',
    left: 0,
    top: 0,
    width: 0,
    height: 0,
  };
  const nextList = [...list, entry];
  allAnns[key] = nextList;
  writeJson(KEY_PDF_ANNS, allAnns);
  return {
    ok: true,
    annotationsCount: nextList.length,
  };
}
