import type {
  AcpActivityDto,
  AcpApprovalRequestDto,
  AcpEventDto,
  AcpSessionInfoDto,
  AcpThreadSessionDto,
} from '@/rpc';

/** What the Agents view shows of the live ACP session linked to the open thread. */
export interface ThreadAcpSession {
  threadId: string;
  sessionId: string;
  agentId?: string;
  agentName: string;
  status: string;
  notesAccess?: boolean;
  workingDir?: string;
  worktreePath?: string;
  branch?: string;
  acpSessionId?: string;
  streamingText: string;
  streamingThoughts: string;
  pendingApprovals: AcpApprovalRequestDto[];
  sessionInfo: AcpSessionInfoDto | null;
  queuedPrompts: string[];
  queueHeld: boolean;
  activity: AcpActivityDto | null;
  error: string | null;
}

/** A session nothing is read of yet: its events fill it. */
export function blankThreadAcpSession(
  threadId: string,
  sessionId: string,
  agentName = 'ACP',
): ThreadAcpSession {
  return {
    threadId,
    sessionId,
    agentName,
    status: 'ready',
    streamingText: '',
    streamingThoughts: '',
    pendingApprovals: [],
    sessionInfo: null,
    queuedPrompts: [],
    queueHeld: false,
    activity: null,
    error: null,
  };
}

/** A turn under way waits while a question of its agent is not answered. */
const statusAtWork = (session: ThreadAcpSession) =>
  session.pendingApprovals.length > 0 ? 'waiting_approval' : 'working';

/** `session` after one event of its own; null once its agent is stopped. */
export function withAcpEvent(session: ThreadAcpSession, ev: AcpEventDto): ThreadAcpSession | null {
  const next = ev.sessionInfo ? { ...session, sessionInfo: ev.sessionInfo } : session;
  switch (ev.kind) {
    case 'delta':
      return {
        ...next,
        status: statusAtWork(next),
        streamingText: typeof ev.text === 'string' ? ev.text : next.streamingText + (ev.delta ?? ''),
        streamingThoughts: typeof ev.thoughts === 'string' ? ev.thoughts : next.streamingThoughts,
      };
    case 'activity':
      return ev.activity
        ? { ...next, status: statusAtWork(next), activity: ev.activity }
        : next;
    case 'toolApproval': {
      const { approval } = ev;
      return approval
        ? {
            ...next,
            status: 'waiting_approval',
            pendingApprovals: next.pendingApprovals.some((p) => p.requestId === approval.requestId)
              ? next.pendingApprovals
              : [...next.pendingApprovals, approval],
          }
        : next;
    }
    case 'done':
      return {
        ...next,
        status: 'ready',
        streamingText: '',
        streamingThoughts: '',
        pendingApprovals: [],
        activity: null,
        error: null,
      };
    case 'error':
      return { ...next, status: 'error', pendingApprovals: [], error: ev.error ?? next.error };
    case 'status':
      if (!ev.status) return next;
      if (ev.status === 'stopped') return null;
      return {
        ...next,
        status: ev.status,
        ...(ev.status === 'ready'
          ? { streamingText: '', streamingThoughts: '', pendingApprovals: [] }
          : {}),
      };
    default:
      return next;
  }
}

/**
 * The session as a reading of it (`acp_thread_session`) tells it, null when the thread has none.
 *
 * On a busy machine the answer of a reading comes after events that happened since it was read:
 * `heard` are all the events heard from the moment the reading began, and they are told again on
 * top of it. An event tells what is so from then on (the whole text, not only its new part), so one
 * the reading knows already changes nothing; without the others a question the agent asked
 * meanwhile would never be shown, and an answer that ended would stay half written for good.
 */
export function threadAcpSessionOf(
  threadId: string,
  reading: AcpThreadSessionDto,
  heard: readonly AcpEventDto[],
  model?: string,
): ThreadAcpSession | null {
  if (!reading.linked || !reading.sessionId) return null;
  const { sessionId } = reading;
  const read: ThreadAcpSession = {
    threadId,
    sessionId,
    agentId: reading.agentId,
    agentName: reading.agentName || model || reading.agentId || 'ACP',
    status: reading.status || 'ready',
    notesAccess: reading.notesAccess,
    workingDir: reading.workingDir,
    worktreePath: reading.worktreePath,
    branch: reading.branch,
    acpSessionId: reading.acpSessionId,
    streamingText: reading.streamingText || '',
    streamingThoughts: reading.streamingThoughts || '',
    pendingApprovals: reading.pendingApprovals,
    sessionInfo: reading.sessionInfo ?? null,
    queuedPrompts: reading.queuedPrompts ?? [],
    queueHeld: Boolean(reading.queueHeld),
    activity: reading.activity ?? null,
    error: reading.error ?? null,
  };
  return heard
    .filter((ev) => ev.sessionId === sessionId)
    .reduce<ThreadAcpSession | null>((session, ev) => session && withAcpEvent(session, ev), read);
}
