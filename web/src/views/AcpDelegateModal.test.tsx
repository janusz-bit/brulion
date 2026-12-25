import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AcpAgentInfoDto, AgentThread } from '@/rpc';
import { handleAndroidBack } from '@/shell/androidBack';
import { useAppStore } from '@/store/appStore';
import { AcpDelegateModal, type AcpDelegateSubmitPayload } from './AcpDelegateModal';

function makeAgents(): AcpAgentInfoDto[] {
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
      id: 'codex',
      name: 'Codex',
      command: 'codex-acp',
      args: [],
      installed: true,
      resolvedPath: '/usr/local/bin/codex-acp',
      protocol: 'acp',
    },
    {
      id: 'opencode',
      name: 'OpenCode',
      command: 'opencode',
      args: ['acp'],
      installed: true,
      resolvedPath: '/usr/local/bin/opencode',
      protocol: 'acp',
    },
  ];
}

function makeThread(overrides: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'thread-parent-1',
    title: 'Główny wątek żółć',
    project: 'brulion',
    model: 'Claude Code',
    acpAgentId: 'claude',
    mode: 'build',
    notesAccess: false,
    envMode: 'local',
    state: 'working',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_000_000_000,
    unread: false,
    changedFilesCount: 0,
    messages: [],
    ...overrides,
  };
}

describe('AcpDelegateModal', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'en' });
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it('preserves typed prompt and form choices across background parentThread and agents refreshes while open', () => {
    const onClose = vi.fn();
    const onSubmit = vi.fn(async (_payload: AcpDelegateSubmitPayload) => {});
    const initialThread = makeThread();
    const initialAgents = makeAgents();

    const { rerender } = render(
      <AcpDelegateModal
        open
        onClose={onClose}
        parentThread={initialThread}
        agents={initialAgents}
        branches={['main', 'feat/żółć']}
        isCodeProject
        onSubmit={onSubmit}
      />,
    );

    const promptInput = screen.getByTestId('acp-delegate-prompt-input') as HTMLTextAreaElement;
    fireEvent.change(promptInput, {
      target: { value: 'Zbadaj wycieki procesów i napisz testy ąćęłńóśźż' },
    });
    fireEvent.click(screen.getByTestId('acp-delegate-agent-opencode'));
    fireEvent.click(screen.getByTestId('acp-delegate-env-worktree'));
    fireEvent.change(screen.getByTestId('acp-delegate-branch-select'), {
      target: { value: 'feat/żółć' },
    });
    const notesToggle = screen.getByTestId('acp-delegate-notes-access-toggle');
    expect(notesToggle).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(notesToggle);
    expect(notesToggle).toHaveAttribute('aria-pressed', 'true');

    // Simulate background streaming update producing new object references for parentThread and agents
    rerender(
      <AcpDelegateModal
        open
        onClose={onClose}
        parentThread={{
          ...initialThread,
          updatedAtMs: initialThread.updatedAtMs + 5_000,
          messages: [
            { id: 'm-live-1', role: 'assistant', text: 'Streaming delta…', timestamp: '10:01' },
          ],
        }}
        agents={makeAgents()}
        branches={['main', 'feat/żółć']}
        isCodeProject
        onSubmit={onSubmit}
      />,
    );

    // Every field typed/selected by the user MUST remain intact
    expect(screen.getByTestId('acp-delegate-prompt-input')).toHaveValue(
      'Zbadaj wycieki procesów i napisz testy ąćęłńóśźż',
    );
    expect(screen.getByTestId('acp-delegate-agent-opencode')).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('acp-delegate-env-worktree')).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByTestId('acp-delegate-branch-select')).toHaveValue('feat/żółć');
    expect(screen.getByTestId('acp-delegate-notes-access-toggle')).toHaveAttribute(
      'aria-pressed',
      'true',
    );
  });

  it('re-initializes cleanly on close->reopen or when parentThread.id changes', () => {
    const onClose = vi.fn();
    const onSubmit = vi.fn(async () => {});
    const threadA = makeThread({ id: 'th-a', title: 'Wątek A', notesAccess: false });
    const threadB = makeThread({ id: 'th-b', title: 'Wątek B', notesAccess: true });

    const { rerender } = render(
      <AcpDelegateModal
        open
        onClose={onClose}
        parentThread={threadA}
        initialPrompt="Pierwszy szkic"
        agents={makeAgents()}
        isCodeProject
        onSubmit={onSubmit}
      />,
    );

    fireEvent.change(screen.getByTestId('acp-delegate-prompt-input'), {
      target: { value: 'Zmieniony ręcznie' },
    });

    // Switching parentThread.id re-initializes the form for the new thread
    rerender(
      <AcpDelegateModal
        open
        onClose={onClose}
        parentThread={threadB}
        initialPrompt="Nowy prompt dla B"
        agents={makeAgents()}
        isCodeProject
        onSubmit={onSubmit}
      />,
    );
    expect(screen.getByTestId('acp-delegate-prompt-input')).toHaveValue('Nowy prompt dla B');
    expect(screen.getByTestId('acp-delegate-notes-access-toggle')).toHaveAttribute(
      'aria-pressed',
      'true',
    );

    // Closing and reopening resets user edits back to initialPrompt
    fireEvent.change(screen.getByTestId('acp-delegate-prompt-input'), {
      target: { value: 'Porzucona edycja' },
    });
    rerender(
      <AcpDelegateModal
        open={false}
        onClose={onClose}
        parentThread={threadB}
        initialPrompt="Świeże otwarcie"
        agents={makeAgents()}
        isCodeProject
        onSubmit={onSubmit}
      />,
    );
    rerender(
      <AcpDelegateModal
        open
        onClose={onClose}
        parentThread={threadB}
        initialPrompt="Świeże otwarcie"
        agents={makeAgents()}
        isCodeProject
        onSubmit={onSubmit}
      />,
    );
    expect(screen.getByTestId('acp-delegate-prompt-input')).toHaveValue('Świeże otwarcie');
  });

  it('supports Cancel button testid, Ctrl/Cmd+Enter submission, and displays submission errors without wiping prompt', async () => {
    const onClose = vi.fn();
    const onSubmit = vi
      .fn<(payload: AcpDelegateSubmitPayload) => Promise<void>>()
      .mockRejectedValueOnce(new Error('Błąd tworzenia worktree ąćęłńóśźż'))
      .mockResolvedValueOnce(undefined);

    render(
      <AcpDelegateModal
        open
        onClose={onClose}
        parentThread={makeThread()}
        fromMessageId="msg-abcdef123456"
        agents={makeAgents()}
        branches={['main', 'develop']}
        isCodeProject
        onSubmit={onSubmit}
      />,
    );

    // Cancel button exposes stable data-testid="acp-delegate-cancel"
    fireEvent.click(screen.getByTestId('acp-delegate-cancel'));
    expect(onClose).toHaveBeenCalledTimes(1);

    // Type Polish prompt and submit via Ctrl+Enter -> rejected with error, prompt preserved
    const input = screen.getByTestId('acp-delegate-prompt-input');
    fireEvent.change(input, { target: { value: 'Sprawdź regresję żółć' } });
    fireEvent.keyDown(input, { key: 'Enter', ctrlKey: true });

    expect(await screen.findByTestId('acp-delegate-error')).toHaveTextContent(
      'Błąd tworzenia worktree ąćęłńóśźż',
    );
    expect(input).toHaveValue('Sprawdź regresję żółć');
    expect(onClose).toHaveBeenCalledTimes(1);

    // Second submit succeeds and closes the modal
    fireEvent.click(screen.getByTestId('acp-delegate-submit-btn'));
    await waitFor(() => {
      expect(onSubmit).toHaveBeenCalledTimes(2);
      expect(onClose).toHaveBeenCalledTimes(2);
    });
    expect(onSubmit).toHaveBeenLastCalledWith({
      targetAgentId: 'codex',
      prompt: 'Sprawdź regresję żółć',
      notesAccess: false,
      envMode: 'same',
    });
  });

  describe('closed with a task in it', () => {
    const TASK = 'Zażółć gęślą jaźń — sprawdź regresję';
    const input = () => screen.getByTestId<HTMLTextAreaElement>('acp-delegate-prompt-input');
    const question = () => screen.queryByTestId('acp-delegate-discard');
    const WAYS: Array<[string, () => void]> = [
      ['Escape', () => fireEvent.keyDown(input(), { key: 'Escape' })],
      ['Back', () => act(() => void handleAndroidBack())],
      ['Close', () => fireEvent.click(screen.getByTestId('acp-delegate-close-btn'))],
      ['Cancel', () => fireEvent.click(screen.getByTestId('acp-delegate-cancel'))],
      [
        'a press beside it',
        () => fireEvent.mouseDown(screen.getByTestId('acp-delegate-modal').parentElement!),
      ],
    ];
    function open({ initialPrompt = '', onSubmit = vi.fn(async () => {}) } = {}) {
      const onClose = vi.fn();
      render(
        <AcpDelegateModal
          open
          onClose={onClose}
          parentThread={makeThread()}
          initialPrompt={initialPrompt}
          agents={makeAgents()}
          isCodeProject
          onSubmit={onSubmit}
        />,
      );
      return onClose;
    }

    it.each(WAYS)('asks on %s, and goes on with the task', (_way, close) => {
      const onClose = open();
      input().focus();
      fireEvent.change(input(), { target: { value: TASK } });
      close();
      expect(onClose).not.toHaveBeenCalled();
      expect(screen.getByTestId('acp-delegate-discard-keep')).toHaveFocus();
      fireEvent.click(screen.getByTestId('acp-delegate-discard-keep'));
      expect(question()).toBeNull();
      expect(input()).toHaveValue(TASK);
      expect(input()).toHaveFocus();
      expect(onClose).not.toHaveBeenCalled();
    });

    it.each(WAYS)('closes on %s at once with nothing written', (_way, close) => {
      const onClose = open();
      fireEvent.change(input(), { target: { value: '  ' } });
      close();
      expect(question()).toBeNull();
      expect(onClose).toHaveBeenCalledTimes(1);
    });

    it('asks also about the task it was opened with, and lets it go when told to', () => {
      const onClose = open({ initialPrompt: TASK });
      fireEvent.keyDown(input(), { key: 'Escape' });
      expect(question()).not.toBeNull();
      // (Escape answers the question: the task stays.)
      fireEvent.keyDown(input(), { key: 'Escape' });
      expect(question()).toBeNull();
      expect(onClose).not.toHaveBeenCalled();
      fireEvent.keyDown(input(), { key: 'Escape' });
      fireEvent.click(screen.getByTestId('acp-delegate-discard-confirm'));
      expect(onClose).toHaveBeenCalledTimes(1);
    });

    it('drops the question when the task is handed over after all, also when that fails', async () => {
      const onSubmit = vi.fn(async () => {
        throw new Error('Żółw odmawia');
      });
      open({ initialPrompt: TASK, onSubmit });
      fireEvent.keyDown(input(), { key: 'Escape' });
      fireEvent.keyDown(input(), { key: 'Enter', ctrlKey: true });
      expect(question()).toBeNull();
      expect(await screen.findByTestId('acp-delegate-error')).toHaveTextContent('Żółw odmawia');
      expect(question()).toBeNull();
      expect(screen.getByTestId('acp-delegate-submit-btn')).toBeEnabled();
      expect(input()).toHaveValue(TASK);
    });

    it('keeps the focus of the question over the press beside it', () => {
      open({ initialPrompt: TASK });
      // (Not prevented, a press moves the focus to the page.)
      const goesOn = fireEvent.mouseDown(screen.getByTestId('acp-delegate-modal').parentElement!);
      expect(goesOn).toBe(false);
    });

    it('waits for a task that is being handed over', async () => {
      let handedOver!: () => void;
      const onClose = open({
        initialPrompt: TASK,
        onSubmit: vi.fn(() => new Promise<void>((resolve) => (handedOver = resolve))),
      });
      fireEvent.click(screen.getByTestId('acp-delegate-submit-btn'));
      fireEvent.keyDown(input(), { key: 'Escape' });
      expect(question()).toBeNull();
      expect(onClose).not.toHaveBeenCalled();
      await act(async () => handedOver());
      expect(onClose).toHaveBeenCalledTimes(1);
    });
  });
});
