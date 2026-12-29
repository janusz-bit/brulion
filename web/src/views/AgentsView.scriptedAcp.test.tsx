import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BrulionClient, createMockTransport, type AgentThread } from '@/rpc';
import {
  createScriptedAcpHarness,
  SCRIPTED_ACP_SCENARIO_DATA,
  type ScriptedAcpHarnessController,
} from '@/rpc/scriptedAcpHarness';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';

function makeFlowThread(overrides: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'acp-flow-thread',
    title: 'Add tablespoons to unit converter',
    project: 'pantry',
    branch: 'main',
    model: 'bench-large',
    mode: 'build',
    state: 'waiting',
    updatedAgo: '1m',
    unread: false,
    changedFilesCount: 1,
    updatedAtMs: Date.UTC(2026, 11, 22, 12, 0, 0),
    notesAccess: true,
    acpAgentId: 'bench',
    acpSessionId: 'acp-scripted-acp-1',
    envMode: 'local',
    messages: [
      {
        id: 'acp-msg-user-1',
        role: 'user',
        text: 'Add tablespoons to pantry/units.py',
        timestamp: '2026-12-22T12:00:00Z',
      },
      {
        id: 'acp-msg-asst-1',
        role: 'assistant',
        text: 'I updated `pantry/units.py`. Please confirm rounding.',
        thinking: SCRIPTED_ACP_SCENARIO_DATA.codingThought,
        timestamp: '2026-12-22T12:00:10Z',
        changedFiles: ['pantry/units.py'],
        plan: [
          { id: 'plan-1', label: 'Read the unit converter', status: 'done' },
          { id: 'plan-2', label: 'Add tablespoons to the units', status: 'done' },
          { id: 'plan-3', label: 'Run the tests', status: 'waiting' },
        ],
        question: { ...SCRIPTED_ACP_SCENARIO_DATA.questionCard },
      },
    ],
    ...overrides,
  };
}

describe('AgentsView with opt-in scripted ACP browser harness', () => {
  let controller: ScriptedAcpHarnessController;

  beforeEach(() => {
    (window as Window & { __BRULION_FLOW_HARNESS_BOOT__?: unknown }).__BRULION_FLOW_HARNESS_BOOT__ =
      true;
    delete (window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    controller = createScriptedAcpHarness({ autoRegister: true, defaultDelayMs: 0 });
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    useAppStore.setState({
      client,
      ready: true,
      language: 'en',
      vaultPath: '/brulion-web',
      agentThreads: [makeFlowThread()],
      activeThreadId: 'acp-flow-thread',
      activeAiStream: null,
      toasts: [],
    });
  });

  afterEach(() => {
    cleanup();
    controller.dispose();
    delete (window as Window & { __BRULION_FLOW_HARNESS_BOOT__?: unknown })
      .__BRULION_FLOW_HARNESS_BOOT__;
  });

  it('renders question card, thought, plan, diff, and resolves approval allow in AgentsView', async () => {
    controller.configure({ scenario: 'approval', threadId: 'acp-flow-thread' });
    render(<AgentsView />);

    await waitFor(() => {
      expect(screen.getByTestId('acp-approval-card')).toBeTruthy();
    });
    expect(screen.getByTestId('chat-question')).toBeTruthy();
    expect(screen.getByTestId('acp-approval-diff').textContent).toContain('14.79');
    expect(screen.getByTestId('chat-stop')).toBeTruthy();

    fireEvent.click(screen.getByTestId('acp-approval-approve-btn'));
    await waitFor(() => {
      expect(screen.queryByTestId('acp-approval-card')).toBeNull();
    });
    expect(controller.getLog().some((r) => r.method === 'respondPermission' && r.approved === true)).toBe(
      true,
    );
  });

  it('cancels an active scripted ACP streaming turn when clicking chat-stop', async () => {
    controller.configure({ scenario: 'cancel', threadId: 'acp-flow-thread' });
    render(<AgentsView />);

    await waitFor(() => {
      expect(screen.getByTestId('chat-msg-acp-live')).toBeTruthy();
      expect(screen.getByTestId('chat-stop')).toBeTruthy();
    });

    fireEvent.click(screen.getByTestId('chat-stop'));
    await waitFor(() => {
      expect(controller.getLog().some((r) => r.method === 'cancelSession')).toBe(true);
    });
  });

  it('surfaces a scripted ACP error toast when sending an error prompt via store/bridge', async () => {
    controller.configure({ scenario: 'idle', threadId: 'acp-flow-thread' });
    render(<AgentsView />);

    await act(async () => {
      await useAppStore.getState().sendAgentMessage({
        threadId: 'acp-flow-thread',
        message: 'trigger error',
      });
    });

    await waitFor(() => {
      const toasts = useAppStore.getState().toasts;
      expect(toasts.some((t) => t.tone === 'danger' && t.message.includes('Scripted agent fault'))).toBe(
        true,
      );
    });
  });
});
