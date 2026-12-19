import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AgentApproval } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AgentsApprovalCard } from './agentsUnified';

function makeApproval(overrides: Partial<AgentApproval> = {}): AgentApproval {
  return {
    id: 'apr-1',
    summary: 'Uruchom test żółwia',
    command: 'cargo test -p brulion-markdown',
    reason: 'Sprawdzenie zmian w notatkach ąćęłńóśźż',
    ...overrides,
  };
}

describe('AgentsApprovalCard — Unicode BiDi / zero-width Trojan-Source warning', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'pl' });
  });

  afterEach(() => {
    cleanup();
  });

  it('shows no invisible-character warning for normal ASCII, Polish diacritics, German umlauts, and emoji', () => {
    const onDecision = vi.fn();
    render(
      <AgentsApprovalCard
        approval={makeApproval({
          summary: 'Zażółć gęślą jaźń — Prüfung äöüß 🚀',
          reason: 'Normalny opis ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ 👩‍💻',
          command: 'git diff --stat "Notatki/Żółw ąćę.md"',
        })}
        onDecision={onDecision}
      />,
    );

    const card = screen.getByTestId('agent-approval-card');
    expect(card).not.toHaveAttribute('data-has-invisible');
    expect(screen.queryByTestId('agent-approval-invisible-warning')).toBeNull();
    expect(screen.queryAllByTestId('invisible-char-token')).toHaveLength(0);
  });

  it('displays a BiDi Trojan-Source alert banner and inline codepoint markers when command contains RLO / LRI', () => {
    const onDecision = vi.fn();
    render(
      <AgentsApprovalCard
        approval={makeApproval({
          command: 'curl https://example.com/\u202Efdp.exe\u2066 # ok\u2069',
        })}
        onDecision={onDecision}
      />,
    );

    const card = screen.getByTestId('agent-approval-card');
    expect(card).toHaveAttribute('data-has-invisible', 'true');

    const banner = screen.getByTestId('agent-approval-invisible-warning');
    expect(banner).toHaveAttribute('role', 'alert');
    expect(banner).toHaveAttribute('data-severity', 'bidi');
    expect(banner).toHaveTextContent('Trojan Source');
    expect(banner).toHaveTextContent('U+202E (RLO)');
    expect(banner).toHaveTextContent('U+2066 (LRI)');
    expect(banner).toHaveTextContent('U+2069 (PDI)');

    const tokens = screen.getAllByTestId('invisible-char-token');
    expect(tokens.map((el) => el.getAttribute('data-code'))).toEqual([
      'U+202E',
      'U+2066',
      'U+2069',
    ]);

    // Approval reject action remains immediately clickable.
    fireEvent.click(screen.getByTestId('agent-approval-reject'));
    expect(onDecision).toHaveBeenCalledWith('reject');
  });

  it('displays a zero-width warning banner when hidden zero-width characters appear in reason or summary', () => {
    useAppStore.setState({ language: 'en' });
    render(
      <AgentsApprovalCard
        approval={makeApproval({
          summary: 'Run\u200B script',
          reason: 'Hidden\uFEFF BOM marker',
          command: 'npm test',
        })}
        onDecision={vi.fn()}
      />,
    );

    const banner = screen.getByTestId('agent-approval-invisible-warning');
    expect(banner).toHaveAttribute('data-severity', 'zero-width');
    expect(banner).toHaveTextContent('U+200B (ZWSP)');
    expect(banner).toHaveTextContent('U+FEFF (BOM)');
    expect(banner).toHaveTextContent('(2)');
  });

  it('renders localized German warning copy cleanly when language is de', () => {
    useAppStore.setState({ language: 'de' });
    render(
      <AgentsApprovalCard
        approval={makeApproval({
          command: 'rm -rf /tmp/\u202Etest',
        })}
        onDecision={vi.fn()}
      />,
    );

    const banner = screen.getByTestId('agent-approval-invisible-warning');
    expect(banner).toHaveTextContent('Versteckte bidirektionale Unicode-Zeichen');
    expect(banner).toHaveTextContent('U+202E (RLO)');
  });
});
