import type { AgentThread } from '@/rpc';

export type NewThreadKind = 'notes' | 'project' | 'scratch';

const DEFAULT_NOTES_PROJECTS = new Set(['notes', 'notatki', 'notizen']);
const DEFAULT_EMPTY_TITLES = new Set(['', 'nowy wątek', 'new thread', 'neuer thread']);

export function isNotesAgentThread(thread: AgentThread): boolean {
  return thread.mode === 'notes';
}

export function isScratchAgentThread(thread: AgentThread): boolean {
  return (
    thread.mode !== 'notes' &&
    (thread.envMode === 'scratch' || thread.project.trim().toLowerCase() === 'scratch')
  );
}

export function isDefaultEmptyThreadTitle(title: string): boolean {
  return DEFAULT_EMPTY_TITLES.has(title.trim().toLowerCase());
}

function normalizeProjectKey(project: string, kind: NewThreadKind): string {
  if (kind === 'scratch') return 'scratch';
  const normalized = project.trim().toLowerCase();
  if (kind === 'notes' && DEFAULT_NOTES_PROJECTS.has(normalized)) {
    return '__default_notes__';
  }
  return normalized;
}

/** Stable key identifying a new-thread target for in-flight creation coalescing. */
export function newThreadStartKey(
  vaultPath: string,
  kind: NewThreadKind,
  project: string,
): string {
  return `${vaultPath}\0${kind}\0${normalizeProjectKey(project, kind)}`;
}

export function matchesNewThreadTarget(
  thread: AgentThread,
  kind: NewThreadKind,
  project: string,
): boolean {
  if (kind === 'scratch') {
    return isScratchAgentThread(thread);
  }
  if (kind === 'notes') {
    if (!isNotesAgentThread(thread)) return false;
    return normalizeProjectKey(thread.project, 'notes') === normalizeProjectKey(project, 'notes');
  }
  if (isNotesAgentThread(thread) || isScratchAgentThread(thread)) return false;
  return normalizeProjectKey(thread.project, 'project') === normalizeProjectKey(project, 'project');
}

export interface FindReusableEmptyThreadInput {
  threads: readonly AgentThread[];
  activeThreadId: string | null;
  kind: NewThreadKind;
  project: string;
  /** Whether a thread is currently streaming, busy in ACP, or has an outgoing message in flight. */
  isThreadBusy: (threadId: string) => boolean;
  /** Whether a thread has unsent composer text or attached pictures. */
  hasUnsentDraft: (threadId: string) => boolean;
}

/**
 * Finds an existing empty draft thread for the requested target so repeated clicks on
 * "New thread" reuse it instead of creating duplicate empty threads:
 * 1. If the currently active thread is already a matching 0-message idle thread, reuse it
 *    (preserving any unsent draft text the user may have started typing in it).
 * 2. Otherwise, if an untouched matching 0-message idle thread (default empty title, no unsent
 *    draft, no attached worktree/ACP session) already exists, reuse it.
 */
export function findReusableEmptyThread(
  input: FindReusableEmptyThreadInput,
): AgentThread | null {
  const { threads, activeThreadId, kind, project, isThreadBusy, hasUnsentDraft } = input;

  const isEmptyIdleMatch = (thread: AgentThread): boolean =>
    matchesNewThreadTarget(thread, kind, project) &&
    thread.messages.length === 0 &&
    !thread.parentThreadId &&
    thread.state !== 'working' &&
    thread.state !== 'waiting' &&
    !isThreadBusy(thread.id);

  if (activeThreadId) {
    const active = threads.find((th) => th.id === activeThreadId) ?? null;
    if (active && isEmptyIdleMatch(active)) {
      return active;
    }
  }

  for (const thread of threads) {
    if (!isEmptyIdleMatch(thread)) continue;
    if (!isDefaultEmptyThreadTitle(thread.title)) continue;
    if (thread.worktreePath?.trim() || thread.acpSessionId?.trim()) continue;
    if (hasUnsentDraft(thread.id)) continue;
    return thread;
  }

  return null;
}
