import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { loadBrowserParity } from '../browserClient';
import type { AgentDrawingPreview, AgentProposedChange, AgentQuestionCard } from '../protocol';
import { isTauriRuntime } from '../transports/tauri';
import { isWasmRuntime } from '../transports/wasm';
import { invoke, MEDIA_SEMANTIC_NATIVE_ONLY_MSG } from './internal';
import { safeUnlisten } from './runtime';

export type AiProviderKind = 'none' | 'local' | 'anthropic' | 'openai';

export interface AiConfigDto {
  provider: AiProviderKind;
  baseUrl: string;
  model: string;
  hasApiKey: boolean;
  systemPrompt: string;
  effectiveModel: string;
  localModelId?: string;
  localProjectorPath?: string;
  localContextTokens?: number;
  localThreads?: number;
  localRuntimePath?: string;
}

export interface SaveAiConfigPayload {
  provider: AiProviderKind;
  baseUrl: string;
  model: string;
  apiKey?: string | null;
  clearApiKey?: boolean;
  systemPrompt: string;
  localModelId?: string;
  localProjectorPath?: string;
  localContextTokens?: number;
  localThreads?: number;
  localRuntimePath?: string;
}

export interface AiTestResult {
  ok: boolean;
  message: string;
  model?: string;
}

export interface AiChatMessageInput {
  role: 'user' | 'assistant';
  text: string;
}

export interface AiSendArgs {
  messages: AiChatMessageInput[];
  activePageId?: string;
  mode?: string;
  model?: string;
  /** The browser edition only: the system text of the request, in place of the configured one
   *  and the active note (the writing help has its own). */
  system?: string;
  /** The browser edition only: the answer's token budget (0 or none: the provider's default). */
  maxTokens?: number;
  /** The browser edition only: ends the request (a stopped or closed writing help). */
  signal?: AbortSignal;
  /** The browser edition only: how long the request may take, in ms (none: no limit). */
  timeoutMs?: number;
}

export interface AiSendResult {
  ok: boolean;
  text: string;
  model: string;
  inputTokens: number;
  outputTokens: number;
  error?: string;
  /** The browser edition only: why the provider stopped — `length` (cut off at its limit),
   *  `refused` (declined), `stop` (whole), `other`. */
  finishReason?: 'stop' | 'length' | 'refused' | 'other';
}

export const DEFAULT_AI_CONFIG: AiConfigDto = {
  provider: 'none',
  baseUrl: '',
  model: '',
  hasApiKey: false,
  systemPrompt: '',
  effectiveModel: '',
};

function isAiProviderKind(value: unknown): value is AiProviderKind {
  return value === 'none' || value === 'local' || value === 'anthropic' || value === 'openai';
}

function normalizeAiConfig(raw: Partial<AiConfigDto> | null | undefined): AiConfigDto {
  const provider: AiProviderKind = isAiProviderKind(raw?.provider) ? raw.provider : 'none';
  const model = typeof raw?.model === 'string' ? raw.model : '';
  const localModelId = typeof raw?.localModelId === 'string' ? raw.localModelId : '';
  const effectiveModel =
    typeof raw?.effectiveModel === 'string'
      ? raw.effectiveModel
      : provider === 'none'
        ? ''
        : provider === 'local'
          ? localModelId
          : model;
  return {
    provider,
    baseUrl: typeof raw?.baseUrl === 'string' ? raw.baseUrl : '',
    model,
    hasApiKey: Boolean(raw?.hasApiKey),
    systemPrompt: typeof raw?.systemPrompt === 'string' ? raw.systemPrompt : '',
    effectiveModel,
    ...(localModelId ? { localModelId } : {}),
    ...(typeof raw?.localProjectorPath === 'string' && raw.localProjectorPath.length > 0
      ? { localProjectorPath: raw.localProjectorPath }
      : {}),
    ...(typeof raw?.localContextTokens === 'number' && raw.localContextTokens > 0
      ? { localContextTokens: raw.localContextTokens }
      : {}),
    ...(typeof raw?.localThreads === 'number' && raw.localThreads > 0
      ? { localThreads: raw.localThreads }
      : {}),
    ...(typeof raw?.localRuntimePath === 'string' && raw.localRuntimePath.length > 0
      ? { localRuntimePath: raw.localRuntimePath }
      : {}),
  };
}

function extractAiErrorMessage(err: unknown): string {
  if (typeof err === 'string' && err.trim().length > 0) {
    return err.trim();
  }
  if (err && typeof err === 'object' && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim().length > 0) {
      return msg.trim();
    }
  }
  return 'Unknown AI provider error';
}

/**
 * Loads the persisted native AI provider configuration (`ai_get_config`).
 * Never receives or exposes a plaintext API key (`hasApiKey` boolean only).
 */
export async function getAiConfig(): Promise<AiConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).getBrowserAiConfig();
    }
    return { ...DEFAULT_AI_CONFIG };
  }

  const res = await invoke<Partial<AiConfigDto>>('ai_get_config');
  return normalizeAiConfig(res);
}

/**
 * Validates and persists native AI provider configuration (`ai_save_config`).
 * Throws when the Tauri host rejects an invalid base URL.
 */
export async function saveAiConfig(payload: SaveAiConfigPayload): Promise<AiConfigDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).saveBrowserAiConfig(payload);
    }
    const trimmedModel = payload.model.trim();
    const localModelId = payload.localModelId?.trim() ?? '';
    return {
      provider: payload.provider,
      baseUrl: payload.baseUrl.trim().replace(/\/+$/, ''),
      model: trimmedModel,
      hasApiKey: payload.clearApiKey
        ? false
        : typeof payload.apiKey === 'string' && payload.apiKey.trim().length > 0,
      systemPrompt: payload.systemPrompt.trim(),
      effectiveModel:
        payload.provider === 'none'
          ? ''
          : payload.provider === 'local'
            ? localModelId
            : trimmedModel,
      ...(localModelId ? { localModelId } : {}),
      ...(payload.localProjectorPath?.trim()
        ? { localProjectorPath: payload.localProjectorPath.trim() }
        : {}),
      ...(typeof payload.localContextTokens === 'number' && payload.localContextTokens > 0
        ? { localContextTokens: payload.localContextTokens }
        : {}),
      ...(typeof payload.localThreads === 'number' && payload.localThreads > 0
        ? { localThreads: payload.localThreads }
        : {}),
      ...(payload.localRuntimePath?.trim()
        ? { localRuntimePath: payload.localRuntimePath.trim() }
        : {}),
    };
  }

  const res = await invoke<Partial<AiConfigDto>>('ai_save_config', { config: payload });
  return normalizeAiConfig(res);
}

/**
 * Tests connectivity against the configured (or draft) Anthropic or OpenAI-compatible AI endpoint
 * (`ai_test_connection`).
 */
export async function testAiConnection(payload?: SaveAiConfigPayload): Promise<AiTestResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserTestAiConnection(payload);
    }
    return {
      ok: false,
      message: 'Native AI providers are available only in the desktop or Android app.',
    };
  }

  try {
    const res = await invoke<Partial<AiTestResult>>(
      'ai_test_connection',
      payload ? { config: payload } : {},
    );
    return {
      ok: Boolean(res?.ok),
      message: typeof res?.message === 'string' ? res.message : '',
      model: typeof res?.model === 'string' && res.model.length > 0 ? res.model : undefined,
    };
  } catch (err) {
    return {
      ok: false,
      message: extractAiErrorMessage(err),
    };
  }
}

/**
 * Sends a conversation turn (with optional active-page context) to the configured native AI
 * provider (`ai_send_message`).
 */
export async function sendNativeAiMessage(args: AiSendArgs): Promise<AiSendResult> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      return (await loadBrowserParity()).browserSendAiMessage(args);
    }
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: 'Native AI providers are available only in the desktop or Android app.',
    };
  }

  try {
    const res = await invoke<Partial<AiSendResult>>('ai_send_message', { args });
    return {
      ok: Boolean(res?.ok),
      text: typeof res?.text === 'string' ? res.text : '',
      model: typeof res?.model === 'string' ? res.model : '',
      inputTokens: typeof res?.inputTokens === 'number' ? res.inputTokens : 0,
      outputTokens: typeof res?.outputTokens === 'number' ? res.outputTokens : 0,
      error: typeof res?.error === 'string' && res.error.length > 0 ? res.error : undefined,
    };
  } catch (err) {
    return {
      ok: false,
      text: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      error: extractAiErrorMessage(err),
    };
  }
}

// ---------------------------------------------------------------------------
// Milestone 6A: In-Editor AI Writing Assistant (`brulion-writing` + `brulion-ai`)
// ---------------------------------------------------------------------------

export type AiWritingMode = 'rewrite' | 'continue' | 'summarize';

export interface AiWritingArgs {
  action: AiWritingMode;
  preset?: string;
  instruction?: string;
  targetLanguage?: string;
  text: string;
  before?: string;
  after?: string;
  page?: string;
  inline?: boolean;
}

export interface AiWritingDiffChunkDto {
  kind: 'same' | 'removed' | 'added';
  text: string;
}

export interface AiWritingResultDto {
  ok: boolean;
  configured: boolean;
  result: string;
  /** What "Replace" writes in place of the text (`brulion_writing::replacement`, worked out in
   *  Rust): the text and a continuation joined by the note's rules, or the result with the
   *  text's own blanks. */
  replacement: string;
  diff: AiWritingDiffChunkDto[];
  model: string;
  /** Why it failed: a code of [`WRITING_ERROR_CODES`] (the window words it in the interface's
   *  language), or the provider's own message. */
  error?: string;
  /** The model stopped at its length limit: the text may be incomplete. */
  cutOff?: boolean;
}

/** The errors of the writing help that are codes, not texts: the dialog words each in the
 *  interface's language (`writingError_<code>`). */
export const WRITING_ERROR_CODES = [
  'not_configured',
  'not_available',
  'notebook_not_open',
  'provider_no_answer',
  'empty_answer',
  'refused',
  'timeout',
  'aborted',
] as const;

export type WritingErrorCode = (typeof WRITING_ERROR_CODES)[number];

export function isWritingErrorCode(error: string | undefined): error is WritingErrorCode {
  return (WRITING_ERROR_CODES as readonly string[]).includes(error ?? '');
}

/**
 * Runs the writing help. `options.signal` ends the request in the browser edition; the desktop
 * app's command runs to its end (its stop is the window's: the answer is dropped when it comes).
 */
export async function aiWritingRun(
  args: AiWritingArgs,
  options?: { signal?: AbortSignal },
): Promise<AiWritingResultDto> {
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      // The browser edition asks the provider itself, with the prompt Rust builds
      // (`writing.request`, `writing.finish`: `brulion-writing`, as the desktop app's command).
      return (await loadBrowserParity()).browserWritingRun(args, options?.signal);
    }
    // Neither the desktop app nor the browser edition: nothing here can ask a model, and nothing
    // may look as if it had.
    return {
      ok: false,
      configured: true,
      result: '',
      replacement: '',
      diff: [],
      model: '',
      error: 'not_available',
    };
  }
  return invoke<AiWritingResultDto>('ai_writing_run', { args });
}

// ---------------------------------------------------------------------------
// Milestone 9A: Local LLM, AI SSE Streaming/Tools/Report & Whisper Speech / Live Dictation
// ---------------------------------------------------------------------------

export type LocalModelKind = 'llm' | 'semantic' | 'speech';

export interface LocalModelProgressDto {
  kind: LocalModelKind;
  modelId: string;
  status: 'idle' | 'downloading' | 'verifying' | 'paused' | 'ready' | 'error' | string;
  receivedBytes: number;
  totalBytes: number;
  percent: number;
  fileName?: string;
  error?: string;
}

export interface LocalLlmModelDto {
  id: string;
  name: string;
  label: string;
  maker: string;
  format: string;
  own: boolean;
  sees: boolean;
  thinks: boolean;
  adapted: boolean;
  bytes: number;
  receivedBytes: number;
  installed: boolean;
  active: boolean;
  status: string;
  percent: number;
  license: string;
  licenseUrl?: string;
  filePath?: string;
  projectorPath?: string;
  architecture?: string;
  quantization?: string;
  sizeLabel?: string;
  trainedContext: number;
  error?: string;
}

export interface LocalLlmStatusDto {
  runtimeAvailable: boolean;
  runtimePath?: string;
  runningModelId?: string;
  recommendedThreads: number;
  contextTokens: number;
  activeModelId: string;
  projectorOverride: string;
  modelsDir: string;
  models: LocalLlmModelDto[];
}

export const DEFAULT_LOCAL_LLM_STATUS: LocalLlmStatusDto = {
  runtimeAvailable: false,
  recommendedThreads: 4,
  contextTokens: 8192,
  activeModelId: '',
  projectorOverride: '',
  modelsDir: '',
  models: [],
};

export interface AiStreamSendArgs {
  streamId?: string;
  threadId?: string;
  messages: AiChatMessageInput[];
  activePageId?: string;
  mode?: string;
  model?: string;
  enableTools?: boolean;
}

export interface AiStreamEventDto {
  streamId: string;
  kind:
    | 'delta'
    | 'thinking'
    | 'tool_call'
    | 'tool_result'
    | 'proposal'
    | 'question'
    | 'drawing'
    | 'done'
    | 'error'
    | string;
  text?: string;
  thinking?: string;
  toolName?: string;
  toolSummary?: string;
  proposal?: AgentProposedChange;
  question?: AgentQuestionCard;
  drawing?: AgentDrawingPreview;
  error?: string;
}

export interface AiStreamFinalResultDto {
  ok: boolean;
  streamId: string;
  text: string;
  thinking: string;
  model: string;
  inputTokens: number;
  outputTokens: number;
  workLog: string;
  proposedChanges: AgentProposedChange[];
  question?: AgentQuestionCard;
  drawings: AgentDrawingPreview[];
  error?: string;
}

export interface ApplyProposedChangeArgs {
  pageId: string;
  title?: string;
  action?: 'edit' | 'create' | string;
  content: string;
  /** The note's text the proposal was made from: an edit is written only over this. */
  baseContent?: string;
}

export interface ApplyProposedChangeResultDto {
  ok: boolean;
  pageId: string;
  title: string;
  /** The note changed after the proposal was made: nothing was written. */
  conflict?: boolean;
  /** With `conflict`: the note as it is now. */
  currentContent?: string;
}

export interface AiBuildReportArgs {
  reason: string;
  comment?: string;
  response: string;
  question?: string;
  placeCode?: string;
  modelOverride?: string;
  emailAddress?: string;
}

export interface AiReportReasonDto {
  id: string;
  label: string;
}

export interface AiBuildReportResultDto {
  title: string;
  body: string;
  githubUrl: string;
  mailtoUrl: string;
  cut: boolean;
  modelLabel: string;
  whereLabel: string;
  reasons: AiReportReasonDto[];
}

export interface SpeechModelInfoDto {
  id: string;
  name: string;
  label: string;
  fileName: string;
  bytes: number;
  receivedBytes: number;
  installed: boolean;
  status: string;
  percent: number;
  license: string;
  error?: string;
}

export interface SpeechModelsStatusDto {
  runtimeAvailable: boolean;
  runtimePath?: string;
  recommendedThreads: number;
  languages: string[];
  modelsDir: string;
  models: SpeechModelInfoDto[];
}

export interface SpeechProgressEventDto {
  path: string;
  percent: number;
  stage: string;
  error?: string;
}

export interface SpeechSegmentDto {
  startMs: number;
  endMs: number;
  text: string;
}

export interface SpeechTranscribeResultDto {
  ok: boolean;
  path: string;
  language: string;
  modelId: string;
  text: string;
  segments: SpeechSegmentDto[];
  savedPageId?: string;
  error?: string;
}

export interface DictationSessionStartDto {
  sessionId: string;
  language: string;
  modelId: string;
  runtimeAvailable: boolean;
  modelInstalled: boolean;
  sampleRate: number;
}

export interface DictationUpdateDto {
  sessionId: string;
  active: boolean;
  language: string;
  committed: string;
  provisional: string;
  text: string;
  level: number;
  recordedMs: number;
  error?: string;
}

function normalizeLocalLlmStatus(
  raw: Partial<LocalLlmStatusDto> | null | undefined,
): LocalLlmStatusDto {
  if (!raw) {
    return { ...DEFAULT_LOCAL_LLM_STATUS, models: [] };
  }
  return {
    ...DEFAULT_LOCAL_LLM_STATUS,
    ...raw,
    models: Array.isArray(raw.models) ? raw.models : [],
  };
}

export async function aiLocalModelsStatus(
  runtimePath?: string | null,
): Promise<LocalLlmStatusDto> {
  if (!isTauriRuntime()) {
    return { ...DEFAULT_LOCAL_LLM_STATUS };
  }
  try {
    const trimmed = runtimePath?.trim();
    const res = await invoke<Partial<LocalLlmStatusDto>>(
      'ai_local_models_status',
      trimmed ? { runtimePath: trimmed } : undefined,
    );
    return normalizeLocalLlmStatus(res);
  } catch {
    return { ...DEFAULT_LOCAL_LLM_STATUS };
  }
}

export async function aiLocalModelDownload(modelId: string): Promise<LocalModelProgressDto> {
  if (!isTauriRuntime()) {
    return {
      kind: 'llm',
      modelId,
      status: 'error',
      receivedBytes: 0,
      totalBytes: 0,
      percent: 0,
      error: 'Local models require the desktop or Android app.',
    };
  }
  return invoke<LocalModelProgressDto>('ai_local_model_download', { modelId });
}

export async function aiLocalModelPause(modelId: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('ai_local_model_pause', { modelId });
}

export async function aiLocalModelDelete(modelId: string): Promise<LocalLlmStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_LOCAL_LLM_STATUS };
  return invoke<LocalLlmStatusDto>('ai_local_model_delete', { modelId });
}

export async function aiLocalModelAddCustom(
  path: string,
  name?: string,
  projectorPath?: string,
): Promise<LocalLlmStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_LOCAL_LLM_STATUS };
  return invoke<LocalLlmStatusDto>('ai_local_model_add_custom', {
    path,
    ...(name ? { name } : {}),
    ...(projectorPath ? { projectorPath } : {}),
  });
}

export async function aiLocalModelSetProjector(
  modelId: string,
  projectorPath?: string | null,
): Promise<LocalLlmStatusDto> {
  if (!isTauriRuntime()) return { ...DEFAULT_LOCAL_LLM_STATUS };
  return invoke<LocalLlmStatusDto>('ai_local_model_set_projector', {
    modelId,
    projectorPath: projectorPath ?? null,
  });
}

export async function aiLocalStopServer(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('ai_local_stop_server');
}

export async function aiSendMessageStream(
  args: AiStreamSendArgs,
): Promise<AiStreamFinalResultDto> {
  const fallbackStreamId = args.streamId || 'stream-fallback';
  if (!isTauriRuntime()) {
    if (isWasmRuntime()) {
      const browserRes = await (await loadBrowserParity()).browserSendAiMessage({
        messages: args.messages,
        activePageId: args.activePageId,
        ...(args.model ? { model: args.model } : {}),
      });
      return {
        ok: browserRes.ok,
        streamId: fallbackStreamId,
        text: browserRes.text,
        thinking: '',
        model: browserRes.model,
        inputTokens: browserRes.inputTokens,
        outputTokens: browserRes.outputTokens,
        workLog: browserRes.model || '',
        proposedChanges: [],
        drawings: [],
        error: browserRes.error,
      };
    }
    return {
      ok: false,
      streamId: fallbackStreamId,
      text: '',
      thinking: '',
      model: '',
      inputTokens: 0,
      outputTokens: 0,
      workLog: '',
      proposedChanges: [],
      drawings: [],
      error: 'Streaming native AI requires the desktop or Android app.',
    };
  }
  try {
    const res = await invoke<Partial<AiStreamFinalResultDto> | null | undefined>(
      'ai_send_message_stream',
      {
        args: {
          streamId: args.streamId ?? '',
          threadId: args.threadId ?? null,
          messages: args.messages,
          activePageId: args.activePageId ?? null,
          mode: args.mode ?? null,
          modelOverride: args.model ?? null,
          enableTools: args.enableTools ?? true,
        },
      },
    );
    if (res && typeof res.ok === 'boolean') {
      return {
        ok: res.ok,
        streamId: res.streamId || fallbackStreamId,
        text: typeof res.text === 'string' ? res.text : '',
        thinking: typeof res.thinking === 'string' ? res.thinking : '',
        model: typeof res.model === 'string' ? res.model : '',
        inputTokens: typeof res.inputTokens === 'number' ? res.inputTokens : 0,
        outputTokens: typeof res.outputTokens === 'number' ? res.outputTokens : 0,
        workLog: typeof res.workLog === 'string' ? res.workLog : '',
        proposedChanges: Array.isArray(res.proposedChanges) ? res.proposedChanges : [],
        ...(res.question ? { question: res.question } : {}),
        drawings: Array.isArray(res.drawings) ? res.drawings : [],
        ...(typeof res.error === 'string' ? { error: res.error } : {}),
      };
    }
  } catch (err) {
    const message = extractAiErrorMessage(err);
    const isCommandUnavailable =
      /command .* not found|unknown command|unhandled command|not implemented|not available/i.test(
        message,
      );
    if (!isCommandUnavailable) {
      console.error('[brulion] ai_send_message_stream failed:', err);
      return {
        ok: false,
        streamId: fallbackStreamId,
        text: '',
        thinking: '',
        model: '',
        inputTokens: 0,
        outputTokens: 0,
        workLog: '',
        proposedChanges: [],
        drawings: [],
        error: message,
      };
    }
    // Fall back to non-streaming ai_send_message if streaming command is not mocked/available
  }
  const plain = await sendNativeAiMessage({
    messages: args.messages,
    ...(args.activePageId ? { activePageId: args.activePageId } : {}),
    ...(args.mode ? { mode: args.mode } : {}),
    ...(args.model ? { model: args.model } : {}),
  });
  return {
    ok: plain.ok,
    streamId: fallbackStreamId,
    text: plain.text,
    thinking: '',
    model: plain.model,
    inputTokens: plain.inputTokens,
    outputTokens: plain.outputTokens,
    workLog: '',
    proposedChanges: [],
    drawings: [],
    ...(plain.error ? { error: plain.error } : {}),
  };
}

export async function aiCancelStream(streamId: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('ai_cancel_stream', { streamId });
}

export async function aiApplyProposedChange(
  args: ApplyProposedChangeArgs,
): Promise<ApplyProposedChangeResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, pageId: args.pageId, title: args.title ?? '' };
  }
  return invoke<ApplyProposedChangeResultDto>('ai_apply_proposed_change', {
    args: {
      pageId: args.pageId,
      title: args.title ?? '',
      action: args.action ?? 'edit',
      content: args.content,
      ...(args.baseContent !== undefined ? { baseContent: args.baseContent } : {}),
    },
  });
}

const REPORT_REASON_LABELS: Record<string, string> = {
  offensive: 'Offensive or hateful',
  sexual: 'Sexual content',
  violent: 'Violent or dangerous',
  harassment: 'Harassment',
  false: 'False or misleading',
  other: 'Other',
};

export async function aiBuildReport(args: AiBuildReportArgs): Promise<AiBuildReportResultDto> {
  if (isTauriRuntime()) {
    try {
      return await invoke<AiBuildReportResultDto>('ai_build_report', {
        args: {
          reason: args.reason,
          comment: args.comment ?? '',
          response: args.response,
          question: args.question ?? '',
          placeCode: args.placeCode ?? 'chat',
          modelOverride: args.modelOverride ?? '',
          emailAddress: args.emailAddress ?? '',
        },
      });
    } catch {
      // fall through to deterministic offline preview
    }
  }
  const reasonLabel = REPORT_REASON_LABELS[args.reason] ?? args.reason ?? 'Other';
  const modelLabel = args.modelOverride?.trim() || 'Brulion AI';
  const lines = [
    `Reason: ${reasonLabel}`,
    ...(args.comment?.trim() ? ['', 'Comment:', args.comment.trim()] : []),
    ...(args.question?.trim() ? ['', 'Prompt:', args.question.trim()] : []),
    '',
    'Response:',
    args.response.trim(),
    '',
    `Model: ${modelLabel}`,
  ];
  const fullBody = lines.join('\n');
  const maxUrlBody = 1800;
  const cut = fullBody.length > maxUrlBody;
  const linkBody = cut ? `${fullBody.slice(0, maxUrlBody)}\n…` : fullBody;
  const title = `AI response report: ${reasonLabel}`;
  const githubUrl = `https://github.com/janusz-bit/brulion/issues/new?title=${encodeURIComponent(title)}&body=${encodeURIComponent(linkBody)}`;
  const mailtoUrl = `mailto:${encodeURIComponent(args.emailAddress || 'report@brulion.app')}?subject=${encodeURIComponent(title)}&body=${encodeURIComponent(linkBody)}`;
  return {
    title,
    body: fullBody,
    githubUrl,
    mailtoUrl,
    cut,
    modelLabel,
    whereLabel: args.placeCode || 'chat',
    reasons: Object.entries(REPORT_REASON_LABELS).map(([id, label]) => ({ id, label })),
  };
}

export async function speechModelsStatus(): Promise<SpeechModelsStatusDto> {
  if (!isTauriRuntime()) {
    return {
      runtimeAvailable: false,
      recommendedThreads: 4,
      languages: ['auto', 'en', 'pl', 'de'],
      modelsDir: '',
      models: [],
    };
  }
  try {
    const res = await invoke<Partial<SpeechModelsStatusDto>>('speech_models_status');
    return {
      runtimeAvailable: Boolean(res?.runtimeAvailable),
      ...(typeof res?.runtimePath === 'string' ? { runtimePath: res.runtimePath } : {}),
      recommendedThreads: typeof res?.recommendedThreads === 'number' ? res.recommendedThreads : 4,
      languages: Array.isArray(res?.languages) ? res.languages : ['auto', 'en', 'pl', 'de'],
      modelsDir: typeof res?.modelsDir === 'string' ? res.modelsDir : '',
      models: Array.isArray(res?.models) ? res.models : [],
    };
  } catch {
    return {
      runtimeAvailable: false,
      recommendedThreads: 4,
      languages: ['auto', 'en', 'pl', 'de'],
      modelsDir: '',
      models: [],
    };
  }
}

export async function speechModelDownload(modelId: string): Promise<LocalModelProgressDto> {
  if (!isTauriRuntime()) {
    return {
      kind: 'speech',
      modelId,
      status: 'error',
      receivedBytes: 0,
      totalBytes: 0,
      percent: 0,
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<LocalModelProgressDto>('speech_model_download', { modelId });
}

export async function speechModelPause(modelId: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>('speech_model_pause', { modelId });
}

export async function speechModelDelete(modelId: string): Promise<SpeechModelsStatusDto> {
  if (!isTauriRuntime()) {
    return {
      runtimeAvailable: false,
      recommendedThreads: 4,
      languages: ['auto', 'en', 'pl', 'de'],
      modelsDir: '',
      models: [],
    };
  }
  return invoke<SpeechModelsStatusDto>('speech_model_delete', { modelId });
}

export async function speechTranscribeFile(options: {
  path: string;
  language?: string;
  modelId?: string;
  saveToNote?: boolean;
}): Promise<SpeechTranscribeResultDto> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      path: options.path,
      language: options.language ?? 'auto',
      modelId: options.modelId ?? 'whisper-small',
      text: '',
      segments: [],
      error: MEDIA_SEMANTIC_NATIVE_ONLY_MSG,
    };
  }
  return invoke<SpeechTranscribeResultDto>('speech_transcribe_file', {
    path: options.path,
    ...(options.language ? { language: options.language } : {}),
    ...(options.modelId ? { modelId: options.modelId } : {}),
    ...(typeof options.saveToNote === 'boolean' ? { saveToNote: options.saveToNote } : {}),
  });
}

export async function speechDictationStart(options?: {
  language?: string;
  modelId?: string;
  sampleRate?: number;
}): Promise<DictationSessionStartDto> {
  if (!isTauriRuntime()) {
    return {
      sessionId: '',
      language: options?.language ?? 'auto',
      modelId: options?.modelId ?? 'whisper-small',
      runtimeAvailable: false,
      modelInstalled: false,
      sampleRate: options?.sampleRate ?? 16000,
    };
  }
  return invoke<DictationSessionStartDto>('speech_dictation_start', {
    ...(options?.language ? { language: options.language } : {}),
    ...(options?.modelId ? { modelId: options.modelId } : {}),
    ...(typeof options?.sampleRate === 'number' ? { sampleRate: options.sampleRate } : {}),
  });
}

export async function speechDictationPushPcm(
  sessionId: string,
  pcmF32B64: string,
): Promise<DictationUpdateDto> {
  if (!isTauriRuntime()) {
    return {
      sessionId,
      active: false,
      language: 'auto',
      committed: '',
      provisional: '',
      text: '',
      level: 0,
      recordedMs: 0,
    };
  }
  return invoke<DictationUpdateDto>('speech_dictation_push_pcm', { sessionId, pcmF32B64 });
}

export async function speechDictationStop(sessionId: string): Promise<DictationUpdateDto> {
  if (!isTauriRuntime()) {
    return {
      sessionId,
      active: false,
      language: 'auto',
      committed: '',
      provisional: '',
      text: '',
      level: 0,
      recordedMs: 0,
    };
  }
  return invoke<DictationUpdateDto>('speech_dictation_stop', { sessionId });
}

export function subscribeLocalModelProgress(
  cb: (ev: LocalModelProgressDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<LocalModelProgressDto>('brulion://local-model-progress', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeAiStream(cb: (ev: AiStreamEventDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<AiStreamEventDto>('brulion://ai-stream', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeSpeechProgress(cb: (ev: SpeechProgressEventDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<SpeechProgressEventDto>('brulion://speech-progress', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}

export function subscribeDictationUpdate(cb: (ev: DictationUpdateDto) => void): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<DictationUpdateDto>('brulion://dictation-update', (ev) => {
    if (!cancelled && ev.payload) cb(ev.payload);
  })
    .then((fn) => {
      if (cancelled) safeUnlisten(fn);
      else unlisten = fn;
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    const current = unlisten;
    unlisten = null;
    safeUnlisten(current);
  };
}
