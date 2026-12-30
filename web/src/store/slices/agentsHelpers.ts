import { translate } from '@/i18n';
import {
  type AcpDeliveryDto,
  type AcpEventDto,
  acpThreadSession,
  type AcpToolCallDto,
  type AgentThread,
  type UiLanguage,
} from '@/rpc';
import { getPromptDraft, giveBackPrompt, movePromptDraft, writtenThreadIds } from '@/shell/sessionDrafts';
import { holdQuitFor, isThreadGone } from '@/shell/useTypedDrafts';
import { agentsListOrder, getBoundStore, logSwallowedError, orNull, pad2, rt } from './shared';
import type { ActiveAiToolStep, AppState, OpenConversation, StartAcpTurnStreamParams } from './types';

export function cleanupActiveAcpThreadStream(): void {
  const fn = rt.activeAcpThreadStreamCleanup;
  rt.activeAcpThreadStreamCleanup = null;
  fn?.();
}

export function mapAcpToolsToStreamSteps(
  tools: AcpToolCallDto[],
  startedAtMs: number,
): ActiveAiToolStep[] {
  return tools.map((tool, idx) => {
    const norm = (tool.status || '').trim().toLowerCase();
    const status: ActiveAiToolStep['status'] =
      norm === 'completed' || norm === 'done' || norm === 'success'
        ? 'done'
        : norm === 'failed' || norm === 'error'
          ? 'failed'
          : 'running';
    return {
      id: tool.id || `acp-step-${idx + 1}`,
      toolName: tool.kind || 'tool',
      summary: tool.title || tool.kind || 'Running…',
      status,
      startedAtMs,
    };
  });
}

export function defaultAcpSetupMessage(language: UiLanguage, setupReason?: string): string {
  const trimmed = setupReason?.trim();
  if (trimmed) return trimmed;
  return translate(language, 'agentsAcpNoInstalledHint');
}

export function defaultAcpQueuedToast(language: UiLanguage, agentName?: string): string {
  return translate(language, 'agentsQueuedToast', {
    agent: agentName?.trim() || 'ACP',
  });
}

/** What is open now. (Asked for a message once that has left its field.) */
export function openConversation(): OpenConversation {
  const { vaultPath, activeThreadId, activeProjectFilter } = getBoundStore().getState();
  const typed =
    activeThreadId === null
      ? ''
      : getPromptDraft({ of: 'thread', vaultPath, threadId: activeThreadId }).text;
  return { vaultPath, activeThreadId, activeProjectFilter, typed };
}

/** Whether nothing else was opened since `then`, nor anything written to the thread that was open. */
export function isStillOpen(then: OpenConversation): boolean {
  const now = openConversation();
  return (
    now.vaultPath === then.vaultPath &&
    now.activeThreadId === then.activeThreadId &&
    now.typed === then.typed &&
    now.activeProjectFilter === then.activeProjectFilter
  );
}

/**
 * Opens the thread of a message, or one just made, unless something else was opened since the message
 * was written, or the open thread was written to: the rest of that text would go elsewhere. `null`:
 * the message is of a chat beside the view, and opens nothing.
 */
export function openedThread(
  atSend: OpenConversation | null,
  threadId: string,
): Partial<Pick<AppState, 'activeThreadId'>> {
  return atSend !== null && isStillOpen(atSend) ? { activeThreadId: threadId } : {};
}

/** The list just read, with those of them that it does not know yet. */
export function withAnsweredThreads(shown: AgentThread[], listed: AgentThread[]): AgentThread[] {
  const isListed = (id: string) => listed.some((th) => th.id === id);
  return [...shown.filter(({ id }) => rt.answeredThreadIds.has(id) && !isListed(id)), ...listed];
}

/**
 * Another window or computer deleted threads that are written to here: the text goes on in the start
 * field of Agents, for no field would show it. Told once the threads just read are in the list.
 */
export function freeTextOfGoneThreads(get: () => AppState): void {
  const { vaultPath } = get();
  for (const threadId of writtenThreadIds(vaultPath)) {
    void isThreadGone(vaultPath, threadId).then((isGone) => {
      // (A new thread the built-in AI still answers is in no list yet.)
      if (!isGone || rt.answeredThreadIds.has(threadId) || rt.deletedHere.has(threadId)) return;
      if (get().lockStatus.locked) return;
      const start = { of: 'start', vaultPath, project: '' } as const;
      movePromptDraft({ of: 'thread', vaultPath, threadId }, start, '');
    });
  }
}

export function workingThreadsCount(threads: readonly AgentThread[]): number {
  return threads.filter((th) => th.state === 'working').length;
}

/**
 * The message of a thread that waited for its turn, or was written in a dialog, goes into the
 * thread's own field when the paired computer cannot be given it, and the user hears why.
 */
export function giveBackToThread(
  get: () => AppState,
  notebook: string,
  threadId: string,
  text: string,
  delivery: Promise<AcpDeliveryDto>,
): void {
  void delivery.then(async ({ givenBack, reason, order }) => {
    if (reason) {
      const id = `agents-not-sent-${threadId}`;
      get().pushToast({ id, message: reason, tone: 'danger' });
    }
    if (!givenBack) return;
    // (It is in no field until the thread was looked for: a quit waits for that.)
    const settle = holdQuitFor();
    try {
      // (Of a thread deleted meanwhile the messages went with it.)
      if (await isThreadGone(notebook, threadId)) return;
      const thread = get().agentThreads.find((th) => th.id === threadId);
      giveBackPrompt({ of: 'thread', vaultPath: notebook, threadId }, thread?.title ?? '', {
        order,
        text,
      });
    } finally {
      settle();
    }
  });
}

/** Shows the turn in its thread; nothing where another notebook was opened meanwhile. */
export async function startAcpTurnStream(params: StartAcpTurnStreamParams): Promise<void> {
  const {
    get,
    set,
    acpRouted,
    trimmedMessage,
    knownMessageIds,
    notebook,
    fallbackThreadId,
    effectiveProject,
    effectiveMode,
    effectiveModel,
    explicitAgentId,
    explicitNotesAccess,
    explicitEnvMode,
    explicitTargetDeviceId,
    delivery,
    unsubAcp,
    earlyEvents,
    bindSubscription,
  } = params;

  const { client, language } = get();
  cleanupActiveAcpThreadStream();

  const acpSessionId = acpRouted.sessionId;
  const targetThreadId =
    acpRouted.threadId ||
    fallbackThreadId ||
    `acp-thread-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
  const resolvedAgentName =
    acpRouted.agentName || effectiveModel || acpRouted.agentId || explicitAgentId || 'ACP';
  const resolvedAgentId = acpRouted.agentId ?? explicitAgentId;
  const resolvedNotesAccess = acpRouted.notesAccess ?? explicitNotesAccess;
  const resolvedEnvMode = acpRouted.envMode ?? explicitEnvMode;
  const now = new Date();
  const timestamp = `${pad2(now.getHours())}:${pad2(now.getMinutes())}`;
  const streamId = `acp-stream-${acpSessionId}-${Date.now()}`;
  const replyMessageId = `acp-assistant-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
  const startedAtMs = Date.now();

  const listTicket = agentsListOrder.begin();
  const listRead = client ? await client.call('agents.list', {}).catch(orNull('agents.list')) : null;
  if (get().vaultPath !== notebook) {
    // (Another one was opened meanwhile: the shell keeps the thread of its own.)
    unsubAcp();
    return;
  }
  const listAfterSend = listRead && listTicket.take() ? listRead : null;
  const baseThreads = listAfterSend ? listAfterSend.threads : get().agentThreads;
  const existingIdx = baseThreads.findIndex((th) => th.id === targetThreadId);
  let nextThreads: AgentThread[];
  let baseMessageCount = 0;

  if (existingIdx >= 0) {
    const current = baseThreads[existingIdx]!;
    // The message is recorded before the send returns; a quick agent's answer may stand after it
    // already.
    const promptIdx = current.messages.findLastIndex(
      (msg) =>
        msg.role === 'user' && msg.text.trim() === trimmedMessage && !knownMessageIds.has(msg.id),
    );
    const nextMessages =
      promptIdx >= 0
        ? current.messages
        : [
            ...current.messages,
            {
              id: `acp-user-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
              role: 'user' as const,
              text: trimmedMessage,
              timestamp,
            },
          ];
    baseMessageCount = promptIdx >= 0 ? promptIdx + 1 : nextMessages.length;
    const mergedNotesAccess = resolvedNotesAccess ?? current.notesAccess;
    const mergedAgentId = resolvedAgentId ?? current.acpAgentId;
    const mergedAcpSessionId = acpRouted.acpSessionId ?? current.acpSessionId;
    const mergedWorktreePath = acpRouted.worktreePath ?? current.worktreePath;
    const mergedBranch = acpRouted.branch ?? current.branch;
    const mergedEnvMode = resolvedEnvMode ?? current.envMode;
    const mergedTargetDeviceId = explicitTargetDeviceId ?? current.targetDeviceId;
    const updated: AgentThread = {
      ...current,
      model: resolvedAgentName,
      updatedAgo: timestamp,
      unread: false,
      messages: nextMessages,
      ...(typeof mergedNotesAccess === 'boolean' ? { notesAccess: mergedNotesAccess } : {}),
      ...(mergedAgentId ? { acpAgentId: mergedAgentId } : {}),
      ...(mergedAcpSessionId ? { acpSessionId: mergedAcpSessionId } : {}),
      ...(mergedWorktreePath ? { worktreePath: mergedWorktreePath } : {}),
      ...(mergedBranch ? { branch: mergedBranch } : {}),
      ...(mergedEnvMode ? { envMode: mergedEnvMode } : {}),
      ...(mergedTargetDeviceId ? { targetDeviceId: mergedTargetDeviceId } : {}),
    };
    nextThreads = baseThreads.map((th, idx) => (idx === existingIdx ? updated : th));
  } else {
    const created: AgentThread = {
      id: targetThreadId,
      title:
        trimmedMessage.length > 48
          ? `${trimmedMessage.slice(0, 48).trimEnd()}…`
          : trimmedMessage,
      project: effectiveProject ?? translate(language, 'agentsUnifiedSectionNotes'),
      model: resolvedAgentName,
      mode: effectiveMode ?? 'build',
      state: 'idle',
      updatedAgo: timestamp,
      updatedAtMs: startedAtMs,
      unread: false,
      changedFilesCount: 0,
      ...(typeof resolvedNotesAccess === 'boolean' ? { notesAccess: resolvedNotesAccess } : {}),
      ...(resolvedAgentId ? { acpAgentId: resolvedAgentId } : {}),
      ...(acpRouted.acpSessionId ? { acpSessionId: acpRouted.acpSessionId } : {}),
      ...(acpRouted.worktreePath ? { worktreePath: acpRouted.worktreePath } : {}),
      ...(acpRouted.branch ? { branch: acpRouted.branch } : {}),
      ...(resolvedEnvMode ? { envMode: resolvedEnvMode } : {}),
      ...(explicitTargetDeviceId ? { targetDeviceId: explicitTargetDeviceId } : {}),
      messages: [
        {
          id: `acp-user-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
          role: 'user',
          text: trimmedMessage,
          timestamp,
        },
      ],
    };
    baseMessageCount = 1;
    nextThreads = [created, ...baseThreads];
  }

  set({
    ...openedThread(params.openedAtSend, targetThreadId),
    agentThreads: nextThreads,
    acpSetupNotice: null,
    ...(listAfterSend
      ? {
          agentDevices: listAfterSend.devices,
          waitingAgentsCount: listAfterSend.waitingCount,
        }
      : {}),
    runningAgentsCount: Math.max(
      listAfterSend?.runningCount ?? 0,
      nextThreads.filter((th) => th.state === 'working').length,
      1,
    ),
    activeAiStream: {
      streamId,
      acpSessionId,
      threadId: targetThreadId,
      messageId: replyMessageId,
      status: 'connecting',
      text: '',
      thinking: '',
      toolSteps: [],
      proposedChanges: [],
      drawings: [],
      startedAtMs,
    },
  });
  // (At once: what was typed on meanwhile is in the thread's field before that is drawn.)
  params.onThread?.(targetThreadId, !delivery);

  let settled = false;
  let sawTurnActivity = false;
  let sawLinkedPoll = false;
  let pollTimer: number | null = null;

  const teardown = () => {
    if (pollTimer !== null) {
      window.clearInterval(pollTimer);
      pollTimer = null;
    }
    unsubAcp();
    if (rt.activeAcpThreadStreamCleanup === teardown) {
      rt.activeAcpThreadStreamCleanup = null;
    }
  };
  rt.activeAcpThreadStreamCleanup = teardown;

  const finalizeAcpTurn = async (outcome: {
    kind: 'done' | 'error' | 'cancelled' | 'givenBack';
    text?: string;
    error?: string;
  }) => {
    if (settled) return;
    settled = true;
    teardown();
    // (A message given back is no turn that failed: the thread does not hold it.)
    if ((await delivery)?.givenBack) outcome = { kind: 'givenBack' };

    const activeStream = get().activeAiStream;
    const streamSnapshot = activeStream?.streamId === streamId ? activeStream : null;
    await acpThreadSession({
      threadId: targetThreadId,
      ...(effectiveProject ? { project: effectiveProject } : {}),
      ...(effectiveMode ? { mode: effectiveMode } : {}),
      ...(effectiveModel ? { model: effectiveModel } : {}),
      sync: true,
    });
    const currentClient = get().client;
    const ticket = agentsListOrder.begin();
    const refreshed = currentClient
      ? await currentClient.call('agents.list', {}).catch(orNull('agents.list'))
      : null;
    const isNewestList = refreshed !== null && ticket.take();

    const refreshedThread = refreshed?.threads.find((th) => th.id === targetThreadId);
    const backendRecordedReply = Boolean(
      refreshedThread &&
        refreshedThread.messages.length > baseMessageCount &&
        refreshedThread.messages.at(-1)?.role === 'assistant',
    );

    const replyTime = new Date();
    const replyTimestamp = `${pad2(replyTime.getHours())}:${pad2(replyTime.getMinutes())}`;
    const finalText = outcome.text || streamSnapshot?.text || '';
    const finalThinking = streamSnapshot?.thinking || undefined;
    const errMsg = outcome.error || streamSnapshot?.error || 'ACP agent error';

    if (get().vaultPath !== notebook) {
      // Another notebook is open: nothing of this thread belongs there. The shell writes the
      // answer into its own once that is open again.
      set((state) => (state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}));
    } else if (outcome.kind === 'givenBack') {
      set((state) => {
        const threads = refreshed
          ? isNewestList
            ? refreshed.threads
            : state.agentThreads.map((th) => (th.id === targetThreadId ? (refreshedThread ?? th) : th))
          : state.agentThreads.map((th) =>
              th.id === targetThreadId
                ? { ...th, messages: th.messages.slice(0, baseMessageCount - 1) }
                : th,
            );
        return {
          ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
          agentThreads: threads,
          runningAgentsCount: workingThreadsCount(threads),
        };
      });
    } else if (backendRecordedReply && refreshed && refreshedThread) {
      set((state) => ({
        ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
        ...(isNewestList
          ? {
              agentThreads: refreshed.threads,
              agentDevices: refreshed.devices,
              waitingAgentsCount: refreshed.waitingCount,
              runningAgentsCount: refreshed.runningCount,
            }
          : {
              agentThreads: state.agentThreads.map((th) =>
                th.id === targetThreadId && th.messages.length < refreshedThread.messages.length
                  ? refreshedThread
                  : th,
              ),
              runningAgentsCount: workingThreadsCount(state.agentThreads),
            }),
      }));
    } else if (outcome.kind === 'error') {
      const errorText = failedAiReplyText(get().language, finalText, errMsg);
      const trimmedThinking = finalThinking?.trim() ? finalThinking : undefined;
      let persistedThread: AgentThread | null = null;
      if (currentClient) {
        try {
          const backendHasUserPrompt = Boolean(
            refreshedThread &&
              refreshedThread.messages.at(-1)?.role === 'user' &&
              refreshedThread.messages.at(-1)?.text.trim() === trimmedMessage,
          );
          const persisted = await currentClient.call('agents.recordTurn', {
            threadId: targetThreadId,
            title:
              refreshedThread?.title ??
              get().agentThreads.find((th) => th.id === targetThreadId)?.title,
            project: effectiveProject ?? translate(get().language, 'agentsUnifiedSectionNotes'),
            model: resolvedAgentName,
            mode: effectiveMode ?? 'build',
            ...(typeof resolvedNotesAccess === 'boolean' ? { notesAccess: resolvedNotesAccess } : {}),
            ...(resolvedAgentId ? { acpAgentId: resolvedAgentId } : {}),
            ...(acpRouted.acpSessionId ? { acpSessionId: acpRouted.acpSessionId } : {}),
            ...(acpRouted.worktreePath ? { worktreePath: acpRouted.worktreePath } : {}),
            ...(acpRouted.branch ? { branch: acpRouted.branch } : {}),
            ...(resolvedEnvMode ? { envMode: resolvedEnvMode } : {}),
            ...(explicitTargetDeviceId ? { targetDeviceId: explicitTargetDeviceId } : {}),
            ...(backendHasUserPrompt ? {} : { userMessage: trimmedMessage }),
            assistantMessage: errorText,
            ...(trimmedThinking ? { thinking: trimmedThinking } : {}),
            workLog: resolvedAgentName,
          });
          persistedThread = { ...persisted.thread, state: 'failed' };
        } catch (err) {
  logSwallowedError('startAcpTurnStream: vault is not writable, keeping in-memory thread', err);
}
      }

      set((state) => {
        if (persistedThread) {
          const mergedThread = persistedThread;
          const hasTarget = state.agentThreads.some(
            (th) => th.id === mergedThread.id || th.id === targetThreadId,
          );
          const updatedThreads = hasTarget
            ? state.agentThreads
                .map((th) =>
                  th.id === mergedThread.id || th.id === targetThreadId ? mergedThread : th,
                )
                .filter((th, idx, arr) => arr.findIndex((item) => item.id === th.id) === idx)
            : [mergedThread, ...state.agentThreads];
          return {
            ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
            ...(state.activeThreadId === targetThreadId
              ? { activeThreadId: mergedThread.id }
              : {}),
            agentThreads: updatedThreads,
            runningAgentsCount: updatedThreads.filter((th) => th.state === 'working').length,
          };
        }
        const errorMessage = {
          id: replyMessageId,
          role: 'assistant' as const,
          text: errorText,
          timestamp: replyTimestamp,
          ...(trimmedThinking ? { thinking: trimmedThinking } : {}),
          workLog: resolvedAgentName,
        };
        const updatedThreads = state.agentThreads.map((th) =>
          th.id === targetThreadId
            ? {
                ...th,
                state: 'failed' as const,
                updatedAgo: replyTimestamp,
                messages: [...th.messages, errorMessage],
              }
            : th,
        );
        return {
          ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
          agentThreads: updatedThreads,
          runningAgentsCount: updatedThreads.filter((th) => th.state === 'working').length,
        };
      });
    } else if (finalText) {
      const assistantMessage = {
        id: replyMessageId,
        role: 'assistant' as const,
        text: finalText,
        timestamp: replyTimestamp,
        ...(finalThinking ? { thinking: finalThinking } : {}),
        workLog: resolvedAgentName,
      };
      set((state) => {
        const updatedThreads = state.agentThreads.map((th) =>
          th.id === targetThreadId
            ? {
                ...th,
                model: resolvedAgentName,
                state: 'idle' as const,
                updatedAgo: replyTimestamp,
                messages: [...th.messages, assistantMessage],
              }
            : th,
        );
        return {
          ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
          agentThreads: updatedThreads,
          runningAgentsCount: updatedThreads.filter((th) => th.state === 'working').length,
        };
      });
    } else {
      set((state) => ({
        ...(state.activeAiStream?.streamId === streamId ? { activeAiStream: null } : {}),
        ...(refreshed && isNewestList
          ? {
              agentThreads: refreshed.threads,
              agentDevices: refreshed.devices,
              waitingAgentsCount: refreshed.waitingCount,
              runningAgentsCount: refreshed.runningCount,
            }
          : { runningAgentsCount: workingThreadsCount(state.agentThreads) }),
      }));
    }

    if (outcome.kind === 'error') {
      get().pushToast({
        id: `acp-error-${Date.now()}`,
        message: translate(get().language, 'agentsAiErrorToast', { message: errMsg }),
        tone: 'danger',
      });
    }
  };

  const handleAcpEvent = (ev: AcpEventDto) => {
    if (settled || ev.sessionId !== acpSessionId) return;
    const cur = get().activeAiStream;
    if (!cur || cur.streamId !== streamId) {
      teardown();
      return;
    }
    if (ev.kind === 'delta') {
      sawTurnActivity = true;
      set((state) => {
        const active = state.activeAiStream;
        if (!active || active.streamId !== streamId) return {};
        return {
          activeAiStream: {
            ...active,
            status: 'streaming',
            text: typeof ev.text === 'string' ? ev.text : active.text + (ev.delta ?? ''),
            thinking: typeof ev.thoughts === 'string' ? ev.thoughts : active.thinking,
          },
        };
      });
      return;
    }
    if (ev.kind === 'activity' && ev.activity) {
      sawTurnActivity = true;
      const activity = ev.activity;
      set((state) => {
        const active = state.activeAiStream;
        if (!active || active.streamId !== streamId) return {};
        return {
          activeAiStream: {
            ...active,
            status: 'tool',
            toolSteps: mapAcpToolsToStreamSteps(activity.tools, active.startedAtMs),
          },
        };
      });
      return;
    }
    if (ev.kind === 'toolApproval') {
      sawTurnActivity = true;
      set((state) => {
        const active = state.activeAiStream;
        if (!active || active.streamId !== streamId) return {};
        return {
          activeAiStream: {
            ...active,
            status: 'tool',
          },
        };
      });
      return;
    }
    if (ev.kind === 'done') {
      void finalizeAcpTurn({ kind: 'done', text: ev.text });
      return;
    }
    if (ev.kind === 'error') {
      void finalizeAcpTurn({ kind: 'error', error: ev.error });
      return;
    }
    if (ev.kind === 'status') {
      if (ev.status === 'working' || ev.status === 'waiting_approval') {
        sawTurnActivity = true;
      } else if (
        ev.status === 'stopped' ||
        (ev.status === 'ready' && (sawTurnActivity || cur.status === 'stopped'))
      ) {
        void finalizeAcpTurn({
          kind: cur.status === 'stopped' ? 'cancelled' : 'done',
        });
      }
    }
  };

  void delivery?.then(({ givenBack }) => {
    if (givenBack) void finalizeAcpTurn({ kind: 'givenBack' });
  });
  bindSubscription(acpSessionId, handleAcpEvent);
  for (const queued of earlyEvents) {
    handleAcpEvent(queued);
  }

  if (!settled) {
    pollTimer = window.setInterval(() => {
      if (settled) return;
      void acpThreadSession({
        threadId: targetThreadId,
        ...(effectiveProject ? { project: effectiveProject } : {}),
        ...(effectiveMode ? { mode: effectiveMode } : {}),
        ...(effectiveModel ? { model: effectiveModel } : {}),
        sync: false,
      }).then((info) => {
        if (settled) return;
        if (info.linked) {
          sawLinkedPoll = true;
          if (info.status === 'error') {
            void finalizeAcpTurn({ kind: 'error', error: info.error });
          } else if (info.status === 'ready' || info.status === 'stopped') {
            const active = get().activeAiStream;
            void finalizeAcpTurn({
              kind: active?.status === 'stopped' ? 'cancelled' : 'done',
            });
          }
        } else if (sawLinkedPoll) {
          void finalizeAcpTurn({ kind: 'done' });
        }
      });
    }, 1500);
  }
}

/** The reply of an AI turn that failed: what had been written before it broke off, then the error. */
export function failedAiReplyText(language: UiLanguage, partialText: string, message: string): string {
  const notice = translate(language, 'agentsAiErrorReply', { message });
  const partial = partialText.trimEnd();
  return partial ? `${partial}\n\n${notice}` : notice;
}
