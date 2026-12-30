import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isTauriRuntime } from '../transports/tauri';
import {
  type AcpDeliveryDto,
  type AcpThreadDelegateArgs,
  type AcpThreadNotesAccessDto,
  type AcpThreadSendArgs,
  type AcpThreadSendResultDto,
  type AcpThreadSessionDto,
  getScriptedAcpHarness,
} from './acp';
import { narrowPtyRows, type CodeOkDto, type PtyKeyModifiersDto, type PtyRowDto } from './codeMode';
import { diagLogEvent } from './desktop';
import { invokeTyped } from './internal';
import type { TauriCommandArgs, TauriCommandResult } from '../tauriCommands.generated';
import { safeUnlisten } from './runtime';

// ---------------------------------------------------------------------------
// Cross-Device Remote Threads & Projects (`remote_threads.rs`)
// ---------------------------------------------------------------------------

export interface RemoteThreadSummaryDto {
  path: string;
  name: string;
  partner: string;
  partnerName: string;
  state: 'running' | 'queued' | 'asking' | 'failed' | 'idle' | string;
  status: string;
  question: string;
  failure: string;
  project: string;
  worktree: string;
  branch: string;
  messages: number;
  waiting: number;
  held: boolean;
  ended: string;
  changed: number;
}

export interface RemoteThreadQuestionDto {
  text: string;
  details: string;
  options: string[];
  plan: string;
  file: string;
  oldText: string;
  newText: string;
}

export interface RemoteThreadToolDto {
  title: string;
  status: string;
  kind: string;
}

export interface RemoteThreadStepDto {
  content: string;
  status: string;
}

export interface RemoteThreadOptionChoiceDto {
  value: string;
  name: string;
  group: string;
}

export interface RemoteThreadOptionDto {
  id: string;
  name: string;
  description: string;
  boolean: boolean;
  current: string;
  currentName: string;
  choices: RemoteThreadOptionChoiceDto[];
}

export interface RemoteThreadDetailDto {
  path: string;
  state: string;
  status: string;
  partial: string;
  partialCut: boolean;
  thoughts: string;
  failure: string;
  tools: RemoteThreadToolDto[];
  plan: RemoteThreadStepDto[];
  question?: RemoteThreadQuestionDto;
  waiting: string[];
  held: boolean;
  options: RemoteThreadOptionDto[];
  messages: number;
}

export interface RemoteChatPartnerDto {
  id: string;
  name: string;
  running: number;
}

export interface RemoteProjectDto {
  id: string;
  name: string;
  path: string;
}

export interface RemoteHostStateDto {
  deviceId: string;
  name: string;
  host: string;
  url: string;
  online: boolean;
  appAvailable: boolean;
  features: string[];
  revision: number;
  chats: RemoteThreadSummaryDto[];
  detail?: RemoteThreadDetailDto;
  agents: RemoteChatPartnerDto[];
  projects: RemoteProjectDto[];
  error?: string;
  /**
   * Set for a device that publishes its threads through a host (a phone, the browser), not for a
   * host itself: that host's id among the paired ones — `self` for this app's own `acp serve` —
   * and its name. Such a device's `deviceId` is `<host>~<device>`.
   */
  viaDeviceId?: string;
  viaName?: string;
  /** What a published device is. */
  kind?: 'phone' | 'browser' | 'computer' | string;
  /** A published device's connection as its host knows it. */
  connection?: 'online' | 'asleep' | 'offline' | string;
  /** When the host last heard of a published device (ISO 8601, UTC). */
  lastSeen?: string;
  /** What this device may do on a published device's threads. */
  canSteer?: boolean;
  canStart?: boolean;
  /** True when hydrated from the device-local offline cache. */
  cached?: boolean;
  /** When this device's remote overview was last synced live (ISO 8601, UTC). */
  lastSyncedAt?: string;
}

export interface RemoteOverviewDto {
  devices: RemoteHostStateDto[];
}

/** A picture sent with a message of a remote thread, as its host's notebook names it. */
export interface RemoteThreadPictureDto {
  /** Its file in the host's notebook (`assets/chat-<token>-photo.jpg`). */
  path: string;
  /** Its own name (`photo.jpg`). */
  name: string;
}

export interface RemoteThreadMessageDto {
  id: string;
  role: 'user' | 'assistant' | string;
  /** The message without its pictures' lines. */
  text: string;
  timestamp: string;
  pictures?: RemoteThreadPictureDto[];
}

/** A picture the composer sends with a message: its file's name and bytes in base64. */
export interface RemotePictureInput {
  name: string;
  data: string;
}

/** The bytes of a remote thread's picture (`acp_remote_thread_picture`). */
export interface RemotePictureDto {
  path: string;
  mimeType: string;
  /** Base64. */
  data: string;
}

export interface RemoteThreadSnapshotDto {
  deviceId: string;
  path: string;
  revision: number;
  chat?: RemoteThreadSummaryDto;
  detail?: RemoteThreadDetailDto;
  messages: RemoteThreadMessageDto[];
  pageLoaded: boolean;
  error?: string;
  /** True when returned from the device-local offline cache. */
  cached?: boolean;
  /** When this transcript was last synced live (ISO 8601, UTC). */
  lastSyncedAt?: string;
}

export interface RemoteActionResultDto {
  ok: boolean;
  path: string;
  flag?: boolean;
  message?: string;
}

export interface RemoteStartResultDto {
  ok: boolean;
  path: string;
  worktree?: string;
  branch?: string;
  message?: string;
}

export interface RemoteBranchDto {
  name: string;
  remote: boolean;
  current: boolean;
  isDefault: boolean;
}

export interface RemoteBranchesResultDto {
  ok: boolean;
  branches: RemoteBranchDto[];
  error?: string;
}

export interface RemoteFileChangeDto {
  path: string;
  oldPath?: string;
  change: string;
  additions: number;
  deletions: number;
  binary: boolean;
}

export interface RemoteProjectChangesDto {
  ok: boolean;
  changes: RemoteFileChangeDto[];
  truncated: boolean;
  error?: string;
}

export type RemoteTerminalState =
  | 'running'
  | 'reconnecting'
  | 'exited'
  | 'disconnected'
  | 'failed'
  | 'closed';

export interface RemoteTerminalSnapshotDto {
  sessionId: string;
  remoteTerminalId: string;
  deviceId: string;
  project: string;
  worktree?: string;
  title: string;
  cwd: string;
  cols: number;
  rows: number;
  state: RemoteTerminalState;
  running: boolean;
  exitCode?: number | null;
  reconnectAttempt: number;
  error?: string;
  errorCode?: string;
  altScreen: boolean;
  cursorRow: number;
  cursorCol: number;
  cursorVisible: boolean;
  cursorShape: string;
  historySize: number;
  historyRows: PtyRowDto[];
  screenRows: PtyRowDto[];
}

function normalizeAcpThreadSendResult(
  res: Partial<AcpThreadSendResultDto> | null | undefined,
): AcpThreadSendResultDto {
  if (!res || res.routed !== true || typeof res.sessionId !== 'string' || !res.sessionId) {
    return {
      routed: false,
      ...(typeof res?.needsAcpSetup === 'boolean' ? { needsAcpSetup: res.needsAcpSetup } : {}),
      ...(typeof res?.setupReason === 'string' && res.setupReason.length > 0
        ? { setupReason: res.setupReason }
        : {}),
    };
  }
  return {
    routed: true,
    sessionId: res.sessionId,
    ...(typeof res.path === 'string' && res.path.length > 0 ? { path: res.path } : {}),
    ...(typeof res.threadId === 'string' && res.threadId.length > 0
      ? { threadId: res.threadId }
      : {}),
    ...(typeof res.agentId === 'string' && res.agentId.length > 0 ? { agentId: res.agentId } : {}),
    ...(typeof res.agentName === 'string' && res.agentName.length > 0
      ? { agentName: res.agentName }
      : {}),
    ...(typeof res.status === 'string' && res.status.length > 0 ? { status: res.status } : {}),
    ...(typeof res.notesAccess === 'boolean' ? { notesAccess: res.notesAccess } : {}),
    ...(typeof res.workingDir === 'string' && res.workingDir.length > 0
      ? { workingDir: res.workingDir }
      : {}),
    ...(typeof res.worktreePath === 'string' && res.worktreePath.length > 0
      ? { worktreePath: res.worktreePath }
      : {}),
    ...(typeof res.branch === 'string' && res.branch.length > 0 ? { branch: res.branch } : {}),
    ...(typeof res.envMode === 'string' && res.envMode.length > 0 ? { envMode: res.envMode } : {}),
    ...(typeof res.acpSessionId === 'string' && res.acpSessionId.length > 0
      ? { acpSessionId: res.acpSessionId }
      : {}),
    ...(typeof res.queued === 'boolean' ? { queued: res.queued } : {}),
    ...(Array.isArray(res.queuedPrompts)
      ? {
          queuedPrompts: res.queuedPrompts.filter((p): p is string => typeof p === 'string'),
        }
      : {}),
    ...(res.sessionInfo ? { sessionInfo: res.sessionInfo } : {}),
    ...(typeof res.needsAcpSetup === 'boolean' ? { needsAcpSetup: res.needsAcpSetup } : {}),
    ...(typeof res.setupReason === 'string' && res.setupReason.length > 0
      ? { setupReason: res.setupReason }
      : {}),
    ...(typeof res.deliveryId === 'string' && res.deliveryId.length > 0
      ? { deliveryId: res.deliveryId }
      : {}),
  };
}

/**
 * Answers once it is known what became of the message `deliveryId`: the paired computer has it, or
 * it is given back, and this window has it alone. Ask once, and at once: a message nobody asks
 * about stays in its thread.
 */
export async function acpMessageDelivery(deliveryId: string): Promise<AcpDeliveryDto> {
  let isTakenBack = false;
  let delivery: Partial<AcpDeliveryDto> | null | undefined;
  try {
    delivery = await invokeTyped('acp_message_delivery', {
      deliveryId,
    });
    // (A page that is gone by now takes nothing, and the thread keeps the message.)
    if (delivery?.givenBack === true) {
      isTakenBack = (await invokeTyped('acp_message_take_back', { deliveryId })) === true;
    }
  } catch (err) {
    // (Its thread keeps a message nobody takes back.)
    const reason = err instanceof Error ? err.message : String(err);
    void diagLogEvent('app', 'warning', `a message's delivery is not known: ${reason}`);
  }
  return {
    givenBack: isTakenBack,
    ...(typeof delivery?.reason === 'string' && delivery.reason.length > 0
      ? { reason: delivery.reason }
      : {}),
    order: typeof delivery?.order === 'number' ? delivery.order : 0,
  };
}

export async function acpThreadSession(args: {
  threadId: string;
  project?: string;
  mode?: string;
  model?: string;
  sync?: boolean;
}): Promise<AcpThreadSessionDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.threadSession(args);
  }
  if (!isTauriRuntime() || !args.threadId.trim()) {
    return { linked: false, pendingApprovals: [] };
  }
  try {
    const res = await invokeTyped(
      'acp_thread_session',
      {
        threadId: args.threadId,
        ...(args.project ? { project: args.project } : {}),
        ...(args.mode ? { mode: args.mode } : {}),
        ...(args.model ? { model: args.model } : {}),
        ...(typeof args.sync === 'boolean' ? { sync: args.sync } : {}),
      },
    );
    if (!res || res.linked !== true || typeof res.sessionId !== 'string' || !res.sessionId) {
      return { linked: false, pendingApprovals: [] };
    }
    return {
      linked: true,
      sessionId: res.sessionId,
      ...(typeof res.path === 'string' && res.path.length > 0 ? { path: res.path } : {}),
      ...(typeof res.threadId === 'string' && res.threadId.length > 0
        ? { threadId: res.threadId }
        : { threadId: args.threadId }),
      ...(typeof res.agentId === 'string' && res.agentId.length > 0 ? { agentId: res.agentId } : {}),
      ...(typeof res.agentName === 'string' && res.agentName.length > 0
        ? { agentName: res.agentName }
        : {}),
      ...(typeof res.status === 'string' && res.status.length > 0 ? { status: res.status } : {}),
      ...(typeof res.notesAccess === 'boolean' ? { notesAccess: res.notesAccess } : {}),
      ...(typeof res.workingDir === 'string' && res.workingDir.length > 0
        ? { workingDir: res.workingDir }
        : {}),
      ...(typeof res.worktreePath === 'string' && res.worktreePath.length > 0
        ? { worktreePath: res.worktreePath }
        : {}),
      ...(typeof res.branch === 'string' && res.branch.length > 0 ? { branch: res.branch } : {}),
      ...(typeof res.acpSessionId === 'string' && res.acpSessionId.length > 0
        ? { acpSessionId: res.acpSessionId }
        : {}),
      ...(typeof res.streamingText === 'string' && res.streamingText.length > 0
        ? { streamingText: res.streamingText }
        : {}),
      ...(typeof res.streamingThoughts === 'string' && res.streamingThoughts.length > 0
        ? { streamingThoughts: res.streamingThoughts }
        : {}),
      pendingApprovals: Array.isArray(res.pendingApprovals) ? res.pendingApprovals : [],
      ...(res.sessionInfo ? { sessionInfo: res.sessionInfo } : {}),
      ...(res.activity ? { activity: res.activity } : {}),
      ...(Array.isArray(res.queuedPrompts)
        ? {
            queuedPrompts: res.queuedPrompts.filter((p): p is string => typeof p === 'string'),
          }
        : {}),
      ...(typeof res.queueHeld === 'boolean' ? { queueHeld: res.queueHeld } : {}),
      ...(typeof res.error === 'string' && res.error.length > 0 ? { error: res.error } : {}),
    };
  } catch {
    return { linked: false, pendingApprovals: [] };
  }
}

export async function acpThreadSend(args: AcpThreadSendArgs): Promise<AcpThreadSendResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.threadSend(args);
  }
  if (!isTauriRuntime() || !args.prompt.trim()) {
    return { routed: false };
  }
  const payload: TauriCommandArgs<'acp_thread_send'> = { prompt: args.prompt };
  if (args.threadId) payload.threadId = args.threadId;
  if (args.project) payload.project = args.project;
  if (args.mode) payload.mode = args.mode;
  if (args.model) payload.model = args.model;
  if (args.agentId) payload.agentId = args.agentId;
  if (typeof args.notesAccess === 'boolean') payload.notesAccess = args.notesAccess;
  if (args.envMode) payload.envMode = args.envMode;
  if (args.baseBranch) payload.baseBranch = args.baseBranch;
  if (args.targetDeviceId) payload.targetDeviceId = args.targetDeviceId;
  if (args.deliveryMode) payload.deliveryMode = args.deliveryMode;
  if (typeof args.autoStart === 'boolean') payload.autoStart = args.autoStart;
  if (args.sessionOptions && Object.keys(args.sessionOptions).length > 0) {
    payload.sessionOptions = args.sessionOptions;
  }
  const res = await invokeTyped(
    'acp_thread_send',
    payload,
  );
  return normalizeAcpThreadSendResult(res);
}

export async function acpThreadSetNotesAccess(
  threadId: string,
  notesAccess: boolean,
): Promise<AcpThreadNotesAccessDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.threadSetNotesAccess(threadId, notesAccess);
  }
  if (!isTauriRuntime() || !threadId.trim()) {
    return { ok: false, threadId, notesAccess, restarted: false };
  }
  const res = await invokeTyped(
    'acp_thread_set_notes_access',
    { threadId, notesAccess },
  );
  return {
    ok: Boolean(res?.ok),
    threadId: typeof res?.threadId === 'string' && res.threadId.length > 0 ? res.threadId : threadId,
    notesAccess: typeof res?.notesAccess === 'boolean' ? res.notesAccess : notesAccess,
    ...(typeof res?.sessionId === 'string' && res.sessionId.length > 0
      ? { sessionId: res.sessionId }
      : {}),
    restarted: Boolean(res?.restarted),
  };
}

export async function acpThreadDelegate(
  args: AcpThreadDelegateArgs,
): Promise<AcpThreadSendResultDto> {
  const harness = getScriptedAcpHarness();
  if (harness) {
    return harness.threadDelegate(args);
  }
  if (!isTauriRuntime() || !args.parentThreadId.trim() || !args.prompt.trim()) {
    return { routed: false };
  }
  const payload: TauriCommandArgs<'acp_thread_delegate'> = {
    parentThreadId: args.parentThreadId,
    targetAgentId: args.targetAgentId,
    prompt: args.prompt,
  };
  if (args.fromMessageId) payload.fromMessageId = args.fromMessageId;
  if (typeof args.notesAccess === 'boolean') payload.notesAccess = args.notesAccess;
  if (args.envMode) payload.envMode = args.envMode;
  if (args.baseBranch) payload.baseBranch = args.baseBranch;
  if (args.targetDeviceId) payload.targetDeviceId = args.targetDeviceId;
  const res = await invokeTyped(
    'acp_thread_delegate',
    payload,
  );
  return normalizeAcpThreadSendResult(res);
}

export const DEFAULT_REMOTE_OVERVIEW: RemoteOverviewDto = { devices: [] };

export async function acpRemoteOverview(options?: {
  watchDeviceId?: string;
  watchPath?: string;
}): Promise<RemoteOverviewDto> {
  if (!isTauriRuntime()) return { devices: [] };
  try {
    const res = await invokeTyped('acp_remote_overview', {
      ...(options?.watchDeviceId ? { watchDeviceId: options.watchDeviceId } : {}),
      ...(options?.watchPath ? { watchPath: options.watchPath } : {}),
    });
    return {
      devices: Array.isArray(res?.devices) ? res.devices : [],
    };
  } catch {
    return { devices: [] };
  }
}

/** How publishing this device's own threads to one paired host goes. */
export interface DevicePublishLinkDto {
  /** The paired host's id (`acp_devices_manage`'s). */
  deviceId: string;
  name: string;
  state: 'connecting' | 'publishing' | 'oldHost' | 'unpaired' | 'offline' | string;
  /** How many of this device's threads another device follows there now. */
  watched: number;
  lastPublished?: string;
  error?: string;
}

export interface DevicePublishStatusDto {
  /** Whether this device publishes its threads (a phone; a computer serves instead). */
  enabled: boolean;
  kind: 'phone' | 'computer' | '' | string;
  links: DevicePublishLinkDto[];
}

export const DEFAULT_DEVICE_PUBLISH_STATUS: DevicePublishStatusDto = {
  enabled: false,
  kind: '',
  links: [],
};

/**
 * Whether this device publishes its own threads to the hosts it is paired with
 * (`POST /acp/v1/devices/publish`, `GET /acp/v1/devices/inbox`), and how that goes per host.
 */
export async function acpDevicePublishStatus(): Promise<DevicePublishStatusDto> {
  if (!isTauriRuntime()) return DEFAULT_DEVICE_PUBLISH_STATUS;
  try {
    const res = await invokeTyped('acp_device_publish_status');
    return {
      enabled: res?.enabled === true,
      kind: typeof res?.kind === 'string' ? res.kind : '',
      links: Array.isArray(res?.links) ? res.links : [],
    };
  } catch {
    return DEFAULT_DEVICE_PUBLISH_STATUS;
  }
}

export async function acpRemoteThreadRead(args: {
  deviceId: string;
  path: string;
  since?: number;
  waitSecs?: number;
  includePage?: boolean;
}): Promise<RemoteThreadSnapshotDto> {
  if (!isTauriRuntime()) {
    return {
      deviceId: args.deviceId,
      path: args.path,
      revision: 0,
      messages: [],
      pageLoaded: false,
      error: 'Remote threads require the desktop or Android app.',
    };
  }
  const res = await invokeTyped('acp_remote_thread_read', {
    deviceId: args.deviceId,
    path: args.path,
    ...(typeof args.since === 'number' ? { since: args.since } : {}),
    ...(typeof args.waitSecs === 'number' ? { waitSecs: args.waitSecs } : {}),
    ...(typeof args.includePage === 'boolean' ? { includePage: args.includePage } : {}),
  });
  return {
    deviceId: res?.deviceId ?? args.deviceId,
    path: res?.path ?? args.path,
    revision: typeof res?.revision === 'number' ? res.revision : 0,
    ...(res?.chat ? { chat: res.chat } : {}),
    ...(res?.detail ? { detail: res.detail } : {}),
    messages: Array.isArray(res?.messages) ? res.messages : [],
    pageLoaded: Boolean(res?.pageLoaded),
    ...(typeof res?.error === 'string' ? { error: res.error } : {}),
    ...(typeof res?.cached === 'boolean' ? { cached: res.cached } : {}),
    ...(typeof res?.lastSyncedAt === 'string' ? { lastSyncedAt: res.lastSyncedAt } : {}),
  };
}

/**
 * Sends, queues or steers a message in a remote thread, with the pictures attached to it. Pictures
 * the host refuses (no PNG, JPEG, WebP or GIF, or too large) fail with an error that starts with
 * `bad_pictures:`.
 * `id`: the message's own; sent again under the same one it arrives once. An error is for the user,
 * in their language.
 */
export async function acpRemoteThreadSend(args: {
  deviceId: string;
  path: string;
  text: string;
  id?: string;
  mode?: '' | 'queue' | 'steer';
  pictures?: RemotePictureInput[];
}): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Remote threads require the desktop or Android app.');
  }
  return invokeTyped('acp_remote_thread_send', {
    deviceId: args.deviceId,
    path: args.path,
    text: args.text,
    ...(args.id ? { id: args.id } : {}),
    ...(args.mode ? { mode: args.mode } : {}),
    ...(args.pictures && args.pictures.length > 0 ? { pictures: args.pictures } : {}),
  });
}

/** Reads a picture sent with a message of a remote thread (`GET /acp/v1/chats/picture`). */
export async function acpRemoteThreadPicture(args: {
  deviceId: string;
  picturePath: string;
}): Promise<RemotePictureDto> {
  if (!isTauriRuntime()) {
    throw new Error('Remote threads require the desktop or Android app.');
  }
  return invokeTyped('acp_remote_thread_picture', {
    deviceId: args.deviceId,
    picturePath: args.picturePath,
  });
}

/** Starts a thread on another computer. `id` and its errors: as `acpRemoteThreadSend`'s. */
export async function acpRemoteThreadStart(args: {
  deviceId: string;
  text: string;
  id?: string;
  project?: string;
  partner?: string;
  worktree?: string;
  branch?: string;
  createWorktree?: boolean;
}): Promise<RemoteStartResultDto> {
  if (!isTauriRuntime()) {
    throw new Error('Remote threads require the desktop or Android app.');
  }
  return invokeTyped('acp_remote_thread_start', {
    deviceId: args.deviceId,
    text: args.text,
    ...(args.id ? { id: args.id } : {}),
    ...(args.project ? { project: args.project } : {}),
    ...(args.partner ? { partner: args.partner } : {}),
    ...(args.worktree ? { worktree: args.worktree } : {}),
    ...(args.branch ? { branch: args.branch } : {}),
    ...(typeof args.createWorktree === 'boolean' ? { createWorktree: args.createWorktree } : {}),
  });
}

export async function acpRemoteThreadStop(
  deviceId: string,
  path: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invokeTyped('acp_remote_thread_stop', { deviceId, path });
}

export async function acpRemoteThreadAnswer(
  deviceId: string,
  path: string,
  option: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invokeTyped('acp_remote_thread_answer', { deviceId, path, option });
}

export async function acpRemoteThreadOption(
  deviceId: string,
  path: string,
  option: string,
  value: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invokeTyped('acp_remote_thread_option', {
    deviceId,
    path,
    option,
    value,
  });
}

export async function acpRemoteThreadResume(
  deviceId: string,
  path: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invokeTyped('acp_remote_thread_resume', { deviceId, path });
}

export async function acpRemoteThreadDelete(
  deviceId: string,
  path: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invokeTyped('acp_remote_thread_delete', { deviceId, path });
}

export async function acpRemoteThreadRename(
  deviceId: string,
  path: string,
  title: string,
): Promise<RemoteActionResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, path };
  }
  return invokeTyped('acp_remote_thread_rename', { deviceId, path, title });
}

export async function acpRemoteProjectBranches(
  deviceId: string,
  project: string,
): Promise<RemoteBranchesResultDto> {
  if (!isTauriRuntime()) {
    return { ok: false, branches: [] };
  }
  return invokeTyped('acp_remote_project_branches', { deviceId, project });
}

export async function acpRemoteProjectChanges(
  deviceId: string,
  project: string,
  worktree?: string,
): Promise<RemoteProjectChangesDto> {
  if (!isTauriRuntime()) {
    return { ok: false, changes: [], truncated: false };
  }
  return invokeTyped('acp_remote_project_changes', {
    deviceId,
    project,
    ...(worktree ? { worktree } : {}),
  });
}

function emptyRemoteTerminalSnapshot(
  sessionId: string,
  deviceId: string,
  project: string,
  cols = 100,
  rows = 28,
): RemoteTerminalSnapshotDto {
  return {
    sessionId,
    remoteTerminalId: '',
    deviceId,
    project,
    title: project || 'Terminal',
    cwd: '',
    cols,
    rows,
    state: 'failed',
    running: false,
    exitCode: null,
    reconnectAttempt: 0,
    altScreen: false,
    cursorRow: 0,
    cursorCol: 0,
    cursorVisible: false,
    cursorShape: 'block',
    historySize: 0,
    historyRows: [],
    screenRows: [],
  };
}

function narrowRemoteTerminalSnapshot(
  raw: TauriCommandResult<'acp_remote_terminal_open'>,
): RemoteTerminalSnapshotDto {
  const state: RemoteTerminalState =
    raw.state === 'running' ||
    raw.state === 'reconnecting' ||
    raw.state === 'exited' ||
    raw.state === 'disconnected' ||
    raw.state === 'closed'
      ? raw.state
      : 'failed';
  return {
    ...raw,
    state,
    historyRows: narrowPtyRows(raw.historyRows),
    screenRows: narrowPtyRows(raw.screenRows),
  };
}

export async function acpRemoteTerminalOpen(params: {
  deviceId: string;
  project: string;
  worktree?: string;
  thread?: string;
  cols?: number;
  rows?: number;
  title?: string;
}): Promise<RemoteTerminalSnapshotDto> {
  if (!isTauriRuntime()) {
    return {
      ...emptyRemoteTerminalSnapshot('', params.deviceId, params.project, params.cols, params.rows),
      error: 'Remote terminals require the native desktop or Android app',
      errorCode: 'no_terminals',
    };
  }
  return narrowRemoteTerminalSnapshot(
    await invokeTyped('acp_remote_terminal_open', {
      deviceId: params.deviceId,
      project: params.project,
      ...(params.worktree ? { worktree: params.worktree } : {}),
      ...(params.thread ? { thread: params.thread } : {}),
      ...(params.cols != null ? { cols: params.cols } : {}),
      ...(params.rows != null ? { rows: params.rows } : {}),
      ...(params.title ? { title: params.title } : {}),
    }),
  );
}

export async function acpRemoteTerminalInput(params: {
  sessionId: string;
  data?: string;
  keyName?: string;
  modifiers?: PtyKeyModifiersDto;
  isPaste?: boolean;
}): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  return invokeTyped('acp_remote_terminal_input', params);
}

export async function acpRemoteTerminalResize(
  sessionId: string,
  cols: number,
  rows: number,
): Promise<RemoteTerminalSnapshotDto> {
  if (!isTauriRuntime()) {
    return emptyRemoteTerminalSnapshot(sessionId, '', '', cols, rows);
  }
  return narrowRemoteTerminalSnapshot(
    await invokeTyped('acp_remote_terminal_resize', {
      sessionId,
      cols,
      rows,
    }),
  );
}

export async function acpRemoteTerminalSnapshot(
  sessionId: string,
): Promise<RemoteTerminalSnapshotDto> {
  if (!isTauriRuntime()) {
    return emptyRemoteTerminalSnapshot(sessionId, '', '');
  }
  return narrowRemoteTerminalSnapshot(
    await invokeTyped('acp_remote_terminal_snapshot', { sessionId }),
  );
}

export async function acpRemoteTerminalClose(sessionId: string): Promise<CodeOkDto> {
  if (!isTauriRuntime()) {
    return { ok: false };
  }
  return invokeTyped('acp_remote_terminal_close', { sessionId });
}

export function subscribeRemoteTerminalOutput(
  cb: (snap: RemoteTerminalSnapshotDto) => void,
): () => void {
  if (!isTauriRuntime()) return () => {};
  let unlisten: UnlistenFn | null = null;
  let cancelled = false;
  void listen<RemoteTerminalSnapshotDto>('brulion://remote-terminal-output', (ev) => {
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
