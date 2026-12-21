import { useMemo } from 'react';
import { create } from 'zustand';
import type { TranslationKey } from '@/i18n';
import {
  acpRemoteOverview,
  acpRemoteThreadStop,
  acpSessionCancel,
  acpThreadSession,
  type RemoteHostStateDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

/**
 * The agents at work that Android's `AgentService` keeps the app alive for: the turns of this
 * device's own threads and the running threads of the paired devices. The Agents view reports the
 * latter (it looks at the devices every few seconds); `AndroidPlatformBridge` shows them all in
 * the service's notification and ends them when its Stop is tapped.
 */

type Translate = (key: TranslationKey, params?: Record<string, string | number>) => string;

/** A running thread of a paired device, as its host last listed it. */
export interface RemoteAgentRun {
  key: string;
  deviceId: string;
  deviceName: string;
  path: string;
  name: string;
  /** When its host last said that it runs. */
  seenAtMs: number;
}

/** One agent at work. */
export type RunningAgent =
  | { key: string; kind: 'stream'; name: string }
  | { key: string; kind: 'thread'; name: string; threadId: string }
  | {
      key: string;
      kind: 'remote';
      name: string;
      deviceId: string;
      deviceName: string;
      path: string;
    };

/**
 * How long a thread still counts as running after its host stopped answering. One failed look at
 * the devices must not end the service: from the background Android does not let it start again.
 */
export const REMOTE_LOST_GRACE_MS = 180_000;

interface AgentActivityState {
  remoteRuns: RemoteAgentRun[];
  /** How many Agents views are open, each looking at the devices by itself. */
  watchers: number;
  /** Agents the user stopped from the notification, until they are seen not running. */
  stopped: ReadonlySet<string>;
}

const INITIAL_STATE: AgentActivityState = { remoteRuns: [], watchers: 0, stopped: new Set() };

export const useAgentActivity = create<AgentActivityState>(() => INITIAL_STATE);

export function resetAgentActivity(): void {
  useAgentActivity.setState(INITIAL_STATE);
}

/** The same words as the Agents view's own "running" of a remote thread. */
function isRemoteRunning(state: string): boolean {
  return state === 'running' || state === 'queued';
}

/** Takes over what a look at the paired devices (`acp_remote_overview`) found. */
export function reportRemoteHosts(hosts: RemoteHostStateDto[], nowMs: number = Date.now()): void {
  const answered = new Set<string>();
  const runs: RemoteAgentRun[] = [];
  for (const host of hosts) {
    if (!host.online || host.error) continue;
    answered.add(host.deviceId);
    // A device whose threads this one may only see: it neither waits for them nor can stop them.
    if (host.canSteer === false) continue;
    for (const chat of host.chats) {
      if (!isRemoteRunning(chat.state)) continue;
      runs.push({
        key: `remote:${host.deviceId}:${chat.path}`,
        deviceId: host.deviceId,
        deviceName: host.name,
        path: chat.path,
        name: chat.name,
        seenAtMs: nowMs,
      });
    }
  }
  const { remoteRuns } = useAgentActivity.getState();
  const unreached = remoteRuns.filter(
    (run) => !answered.has(run.deviceId) && nowMs - run.seenAtMs < REMOTE_LOST_GRACE_MS,
  );
  if (runs.length + unreached.length + remoteRuns.length === 0) return;
  useAgentActivity.setState({ remoteRuns: [...runs, ...unreached] });
}

/** Looks at the paired devices once, for when no Agents view does. */
export async function refreshRemoteRuns(): Promise<void> {
  reportRemoteHosts((await acpRemoteOverview()).devices);
}

/** Says that an open Agents view looks at the devices; returns its end. */
export function watchRemoteRuns(): () => void {
  useAgentActivity.setState((state) => ({ watchers: state.watchers + 1 }));
  return () => useAgentActivity.setState((state) => ({ watchers: Math.max(0, state.watchers - 1) }));
}

/** Every agent at work, this device's own first; also the ones already asked to stop. */
export function useWorkingAgents(): RunningAgent[] {
  const agentThreads = useAppStore((s) => s.agentThreads);
  const streamId = useAppStore((s) => s.activeAiStream?.streamId);
  const streamThreadId = useAppStore((s) => s.activeAiStream?.threadId);
  const streamLive = useAppStore(
    (s) =>
      s.activeAiStream !== null &&
      s.activeAiStream.status !== 'stopped' &&
      s.activeAiStream.status !== 'error',
  );
  const remoteRuns = useAgentActivity((s) => s.remoteRuns);
  return useMemo(() => {
    const working: RunningAgent[] = [];
    if (streamLive) {
      // An ACP agent's thread stays `idle` in the list while its turn streams: the stream counts.
      working.push({
        key: `stream:${streamId}`,
        kind: 'stream',
        name: agentThreads.find((th) => th.id === streamThreadId)?.title ?? '',
      });
    }
    for (const thread of agentThreads) {
      // The stream's own thread is counted above, or is being wound down.
      if (thread.state !== 'working' || thread.id === streamThreadId) continue;
      working.push({
        key: `thread:${thread.id}`,
        kind: 'thread',
        name: thread.title,
        threadId: thread.id,
      });
    }
    for (const { key, name, deviceId, deviceName, path } of remoteRuns) {
      working.push({ key, kind: 'remote', name, deviceId, deviceName, path });
    }
    return working;
  }, [agentThreads, remoteRuns, streamId, streamLive, streamThreadId]);
}

/** The agents at work that the user has not stopped from the notification. */
export function useRunningAgents(): RunningAgent[] {
  const working = useWorkingAgents();
  const stopped = useAgentActivity((s) => s.stopped);
  return useMemo(
    () => (stopped.size === 0 ? working : working.filter((agent) => !stopped.has(agent.key))),
    [stopped, working],
  );
}

/** Forgets the stopped agents that no longer run, so that their next turn counts again. */
export function forgetEndedStops(working: RunningAgent[]): void {
  const { stopped } = useAgentActivity.getState();
  if (stopped.size === 0) return;
  const left = new Set(working.filter((a) => stopped.has(a.key)).map((a) => a.key));
  if (left.size !== stopped.size) useAgentActivity.setState({ stopped: left });
}

async function stopAgent(agent: RunningAgent): Promise<void> {
  switch (agent.kind) {
    case 'stream':
      await useAppStore.getState().cancelActiveAiStream();
      return;
    case 'remote':
      await acpRemoteThreadStop(agent.deviceId, agent.path);
      return;
    case 'thread': {
      const session = await acpThreadSession({ threadId: agent.threadId });
      if (session.linked && session.sessionId && session.status !== 'ready') {
        await acpSessionCancel(session.sessionId);
      }
    }
  }
}

/**
 * Ends the turns of `agents`. They no longer count as running afterwards, also one whose device
 * could not be reached: the notification's Stop always ends the notification. Returns those that
 * could not be stopped.
 */
export async function stopRunningAgents(agents: RunningAgent[]): Promise<RunningAgent[]> {
  const results = await Promise.allSettled(agents.map(stopAgent));
  useAgentActivity.setState((state) => ({
    stopped: new Set([...state.stopped, ...agents.map((agent) => agent.key)]),
  }));
  if (agents.some((agent) => agent.kind === 'remote')) await refreshRemoteRuns();
  return agents.filter((_, i) => results[i]?.status === 'rejected');
}

/** An agent's name as the notification and the toast show it. */
export function runningAgentLabel(agent: RunningAgent): string {
  return agent.kind === 'remote' ? `${agent.name} · ${agent.deviceName}` : agent.name;
}

/** How many threads the notification names. */
const NAMED_AGENTS = 3;

export interface AgentServiceState {
  active: boolean;
  count: number;
  title?: string;
  body?: string;
  stop?: string;
}

/**
 * What the foreground service is told: whether to run and its notification's words. `hideNames`
 * while the app is locked: the threads' names are the notebook's content.
 */
export function agentServiceState(
  agents: RunningAgent[],
  enabled: boolean,
  hideNames: boolean,
  t: Translate,
): AgentServiceState {
  const count = agents.length;
  if (!enabled || count === 0) return { active: false, count };
  const names = hideNames ? [] : agents.map(runningAgentLabel).filter((name) => name.trim());
  const more = names.length > NAMED_AGENTS ? '…' : '';
  return {
    active: true,
    count,
    title: count === 1 ? t('androidAgentNotifSingle') : t('androidAgentNotifMultiple', { count }),
    body: names.slice(0, NAMED_AGENTS).join(', ') + more,
    stop: t(count === 1 ? 'androidAgentNotifStop' : 'androidAgentNotifStopAll'),
  };
}
