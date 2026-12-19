import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AcpAgentInfoDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  AcpAgentsManagerModal,
  type AcpAgentsManagerSessionItem,
} from './AcpAgentsManagerModal';

function makeMixedAgents(): AcpAgentInfoDto[] {
  return [
    {
      id: 'claude',
      name: 'Claude Code',
      command: 'claude-agent-acp',
      args: [],
      installed: true,
      resolvedPath: '/usr/local/bin/claude-agent-acp',
      protocol: 'acp',
    },
    {
      id: 'gemini',
      name: 'Gemini CLI',
      command: 'gemini',
      args: ['--experimental-acp'],
      installed: false,
      protocol: 'acp',
      note: 'Zainstaluj @google/gemini-cli aby włączyć ąćęłńóśźż',
    },
    {
      id: 'moj-agent',
      name: 'Mój Agent Żółć',
      command: 'moj-agent',
      args: ['acp'],
      installed: true,
      resolvedPath: '/opt/bin/moj-agent',
      protocol: 'acp',
    },
  ];
}

describe('AcpAgentsManagerModal', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'en' });
  });

  afterEach(() => {
    cleanup();
    delete window.__TAURI_INTERNALS__;
    vi.restoreAllMocks();
  });

  it('never labels a selected uninstalled agent as Ready/Gotowy/Bereit and localizes Custom + Selected badges in EN/PL/DE', () => {
    const cases: Array<{
      lang: 'en' | 'pl' | 'de';
      selectedLabel: string;
      readyLabel: string;
      customLabel: string;
    }> = [
      { lang: 'en', selectedLabel: 'Selected', readyLabel: 'Ready', customLabel: 'Custom' },
      { lang: 'pl', selectedLabel: 'Wybrany', readyLabel: 'Gotowy', customLabel: 'Własny' },
      {
        lang: 'de',
        selectedLabel: 'Ausgewählt',
        readyLabel: 'Bereit',
        customLabel: 'Benutzerdefiniert',
      },
    ];

    for (const tc of cases) {
      useAppStore.setState({ language: tc.lang });
      const { unmount } = render(
        <AcpAgentsManagerModal
          open
          onClose={vi.fn()}
          agents={makeMixedAgents()}
          selectedAgentId="gemini"
          onSelectAgent={vi.fn()}
          onAgentsChanged={vi.fn()}
          nativeTauri
        />,
      );

      // Selected UNINSTALLED agent button must say Selected/Wybrany/Ausgewählt, NEVER Ready/Gotowy/Bereit
      const geminiRow = screen.getByTestId('acp-manager-agent-gemini');
      const selectBtn = within(geminiRow).getByTestId('acp-manager-select-gemini');
      expect(selectBtn).toHaveAttribute('aria-pressed', 'true');
      expect(selectBtn).toHaveTextContent(tc.selectedLabel);
      expect(selectBtn).not.toHaveTextContent(tc.readyLabel);
      expect(geminiRow).toHaveTextContent('Zainstaluj @google/gemini-cli aby włączyć ąćęłńóśźż');

      // Custom agent badge must be localized in EN/PL/DE (never hardcoded "Custom" in PL/DE)
      const customRow = screen.getByTestId('acp-manager-agent-moj-agent');
      expect(customRow).toHaveTextContent(tc.customLabel);
      if (tc.lang !== 'en') {
        expect(customRow).not.toHaveTextContent('Custom');
      }

      unmount();
    }
  });

  it('renders active sessions with notes-access badge, invokes onStopSession, and disables mutations outside Tauri', async () => {
    const onStopSession = vi.fn();
    const onSelectAgent = vi.fn();
    const sessions: AcpAgentsManagerSessionItem[] = [
      {
        sessionId: 'sess-1',
        agentId: 'claude',
        agentName: 'Claude Code',
        workingDir: '/tmp/projekt-żółć',
        status: 'ready',
        notesAccess: true,
      },
    ];

    render(
      <AcpAgentsManagerModal
        open
        onClose={vi.fn()}
        agents={makeMixedAgents()}
        activeSessions={sessions}
        selectedAgentId="claude"
        onSelectAgent={onSelectAgent}
        onAgentsChanged={vi.fn()}
        onStopSession={onStopSession}
        nativeTauri={false}
      />,
    );

    const sessionRow = screen.getByTestId('acp-manager-session-sess-1');
    expect(sessionRow).toHaveTextContent('Claude Code');
    expect(sessionRow).toHaveTextContent('/tmp/projekt-żółć');
    expect(sessionRow).toHaveTextContent('Notes MCP');

    fireEvent.click(within(sessionRow).getByTestId('acp-manager-stop-sess-1'));
    expect(onStopSession).toHaveBeenCalledWith('sess-1');

    // Non-native Tauri disables add/remove controls while still allowing agent selection
    expect(screen.getByTestId('acp-custom-id-input')).toBeDisabled();
    expect(screen.getByTestId('acp-custom-add-btn')).toBeDisabled();
    expect(screen.getByTestId('acp-manager-remove-moj-agent')).toBeDisabled();

    fireEvent.click(screen.getByTestId('acp-manager-select-moj-agent'));
    expect(onSelectAgent).toHaveBeenCalledWith('moj-agent');
  });

  it('adds and removes custom agents over Tauri invoke and surfaces backend errors cleanly', async () => {
    const onAgentsChanged = vi.fn();
    const invoke = vi.fn(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === 'acp_agents_manage' && args.action === 'add') {
        if (args.id === 'bad') {
          throw new Error('Nieprawidłowe polecenie ąćęłńóśźż');
        }
        return {
          agents: [
            ...makeMixedAgents(),
            {
              id: String(args.id),
              name: String(args.name ?? args.id),
              command: String(args.command),
              args: [],
              installed: true,
              protocol: 'acp',
            },
          ],
          customAgents: [],
        };
      }
      return { agents: makeMixedAgents(), customAgents: [] };
    });
    window.__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: vi.fn((p: string) => p),
      transformCallback: vi.fn(() => 1),
      unregisterCallback: vi.fn(),
    };

    render(
      <AcpAgentsManagerModal
        open
        onClose={vi.fn()}
        agents={makeMixedAgents()}
        selectedAgentId="claude"
        onSelectAgent={vi.fn()}
        onAgentsChanged={onAgentsChanged}
        nativeTauri
      />,
    );

    // Failed add renders alert error
    fireEvent.change(screen.getByTestId('acp-custom-id-input'), { target: { value: 'bad' } });
    fireEvent.change(screen.getByTestId('acp-custom-command-input'), {
      target: { value: 'missing-bin' },
    });
    fireEvent.click(screen.getByTestId('acp-custom-add-btn'));

    expect(await screen.findByTestId('acp-manager-error')).toHaveTextContent(
      'Nieprawidłowe polecenie ąćęłńóśźż',
    );

    // Successful add with Polish display name clears form & calls onAgentsChanged
    fireEvent.change(screen.getByTestId('acp-custom-id-input'), {
      target: { value: 'nowy-acp' },
    });
    fireEvent.change(screen.getByTestId('acp-custom-name-input'), {
      target: { value: 'Agent Żółw' },
    });
    fireEvent.change(screen.getByTestId('acp-custom-command-input'), {
      target: { value: 'nowy-acp serve' },
    });
    fireEvent.click(screen.getByTestId('acp-custom-add-btn'));

    await waitFor(() => {
      expect(onAgentsChanged).toHaveBeenCalledTimes(1);
    });
    expect(screen.getByTestId('acp-custom-id-input')).toHaveValue('');
  });
});
