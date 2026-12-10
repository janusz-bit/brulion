import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockTransport, BrulionClient } from '@/rpc';
import { ChatSidePane } from '@/shell/ChatSidePane';
import { LiveDictationBar } from '@/shell/LiveDictationBar';
import { MediaFullscreen } from '@/shell/MediaFullscreen';
import { MediaNowPlaying } from '@/shell/MediaNowPlaying';
import { ShellAiReportDialog } from '@/shell/ShellAiReportDialog';
import { useAppStore } from '@/store/appStore';
import { AcpTargetPicker } from './AcpSharePanel';
import {
  ChatChanges,
  ChatDrawingPreview,
  ChatQuestionOptions,
  ChatThinking,
  ChatWorklog,
  sanitizeSvgMarkup,
} from './ChatRichCards';
import { SettingsAiLocalSection } from './SettingsAiLocalSection';

describe('Milestone 9A — Local LLM, AI Chat Tools, Report, ACP, Dictation & Media Player', () => {
  beforeEach(async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    useAppStore.setState({
      chatSidePaneOpen: false,
      aiReportTarget: null,
      mediaPlayer: null,
      dictationOpen: false,
      activeAiStream: null,
    });
  });

  it('renders SettingsAiLocalSection runtime strip, context selector, and custom GGUF card', () => {
    const onSelectModel = vi.fn();
    const onChangeContext = vi.fn();
    const onChangeRuntime = vi.fn();

    render(
      <SettingsAiLocalSection
        activeModelId=""
        contextTokens={8192}
        runtimePath=""
        onSelectModel={onSelectModel}
        onChangeContextTokens={onChangeContext}
        onChangeRuntimePath={onChangeRuntime}
      />,
    );

    expect(screen.getByTestId('settings-ai-local')).toBeInTheDocument();
    expect(screen.getByTestId('settings-ai-local-runtime')).toBeInTheDocument();
    expect(screen.getByTestId('settings-ai-local-catalog')).toBeInTheDocument();
    expect(screen.getByTestId('settings-ai-local-custom')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('settings-ai-local-ctx-16384'));
    expect(onChangeContext).toHaveBeenCalledWith(16384);
  });

  it('renders ChatChanges, ChatQuestionOptions (with keyboard shortcut), and sanitized ChatDrawingPreview', async () => {
    const onApply = vi.fn().mockResolvedValue(true);
    const onReject = vi.fn();
    const onOpenPage = vi.fn();
    const onAnswer = vi.fn();
    const onSaveDrawing = vi.fn().mockResolvedValue('Plan');

    render(
      <div>
        <ChatWorklog
          steps={[
            {
              id: 's1',
              toolName: 'search_notes',
              summary: 'Searched notes',
              status: 'done',
              startedAtMs: 1000,
              finishedAtMs: 2200,
            },
          ]}
          streaming={false}
          startedAtMs={1000}
        />
        <ChatThinking thinking="Step by step reasoning" streaming={false} durationSec={3} />
        <ChatChanges
          changes={[
            {
              id: 'chg-1',
              pageId: 'notes/plan.md',
              title: 'Plan',
              action: 'edit',
              before: 'Line A\nOld line',
              after: 'Line A\nNew line',
              addedLines: 1,
              removedLines: 1,
              summary: 'Updated line',
              status: 'pending',
            },
          ]}
          onOpenPage={onOpenPage}
          onApply={onApply}
          onReject={onReject}
        />
        <ChatQuestionOptions
          question={{
            id: 'q-1',
            prompt: 'Which folder should hold the summary?',
            options: [
              { id: 'opt-1', label: 'Journal', description: 'Today note' },
              { id: 'opt-2', label: 'Projects' },
            ],
            allowCustom: true,
          }}
          isLatest={true}
          onAnswer={onAnswer}
        />
        <ChatDrawingPreview
          drawing={{
            id: 'drw-1',
            title: 'Architecture',
            svg: '<svg viewBox="0 0 100 60"><script>alert(1)</script><rect width="80" height="40" /></svg>',
            caption: 'Flow diagram',
          }}
          onSaveToNote={onSaveDrawing}
        />
      </div>,
    );

    expect(screen.getByTestId('chat-worklog')).toBeInTheDocument();
    expect(screen.getByTestId('chat-thinking')).toBeInTheDocument();
    expect(screen.getByTestId('chat-changes')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('chat-change-0-apply'));
    await waitFor(() => expect(onApply).toHaveBeenCalledTimes(1));

    // Press number key '2' to pick second option
    fireEvent.keyDown(window, { key: '2' });
    expect(onAnswer).toHaveBeenCalledWith({ optionId: 'opt-2', displayLabel: 'Projects' });

    // SVG sanitizer removes script tags
    const sanitized = sanitizeSvgMarkup('<svg><script>bad()</script><circle r="5" /></svg>');
    expect(sanitized).not.toContain('<script');
    expect(sanitized).toContain('<circle');

    fireEvent.click(screen.getByTestId('chat-drawing-save'));
    await waitFor(() => expect(screen.getByTestId('chat-drawing-saved')).toBeInTheDocument());
  });

  it('validates reason selection and builds live report preview in ShellAiReportDialog', async () => {
    useAppStore.getState().openAiReportDialog({
      responseText: 'Suspicious AI answer text',
      promptText: 'Original user question',
      modelName: 'LFM3-VL 2B',
      placeCode: 'chat',
    });

    render(<ShellAiReportDialog />);

    expect(screen.getByTestId('ai-report-dialog')).toBeInTheDocument();

    // Clicking Copy without picking a reason displays validation error
    fireEvent.click(screen.getByTestId('ai-report-copy'));
    expect(screen.getByTestId('ai-report-error')).toBeInTheDocument();

    // Pick a reason and verify live Markdown preview populates
    fireEvent.click(screen.getByTestId('ai-report-reason-false'));
    await waitFor(() => {
      expect(screen.getByTestId('ai-report-markdown').textContent).toContain(
        'Suspicious AI answer text',
      );
    });
  });

  it('lets the user switch between local and paired remote ACP devices in AcpTargetPicker', () => {
    const onSelect = vi.fn();
    render(
      <AcpTargetPicker
        devices={[
          {
            id: 'dev-1',
            name: 'Mac Studio',
            host: 'mac.tailnet.ts.net',
            url: 'https://mac.tailnet.ts.net:8790',
            hasToken: true,
            tailnetTrusted: true,
            trustReason: 'tailnet',
            deviceKind: 'desktop',
            scopes: ['notes', 'code', 'agents'],
            agents: ['claude'],
            pairedAt: '2026-12-10T00:00:00Z',
          },
        ]}
        selectedDeviceId={null}
        onSelectDevice={onSelect}
      />,
    );

    fireEvent.click(screen.getByTestId('acp-target-seg-dev-1'));
    expect(onSelect).toHaveBeenCalledWith('dev-1');
  });

  it('persists forked, renamed, and deleted chat threads via RPC and opens ChatSidePane', async () => {
    const store = useAppStore.getState();
    const recorded = await store.recordAgentTurn({
      title: 'Initial M9A Chat',
      userMessage: 'Hello',
      assistantMessage: 'World',
    });
    expect(recorded).not.toBeNull();

    const forked = await store.forkAgentThread(recorded!.id, recorded!.messages[0]!.id);
    expect(forked?.parentThreadId).toBe(recorded!.id);
    expect(forked?.messages.length).toBe(1);

    const renamed = await store.renameAgentThread(forked!.id, 'Branch Alpha');
    expect(renamed?.title).toBe('Branch Alpha');

    useAppStore.getState().setChatSidePaneOpen(true);
    render(<ChatSidePane />);
    expect(screen.getByTestId('chat-pane')).toHaveAttribute('data-open', 'true');
    expect(screen.getByTestId('chat-pane-context')).toBeInTheDocument();

    const deleted = await useAppStore.getState().deleteAgentThread(forked!.id);
    expect(deleted).toBe(true);
  });

  it('renders LiveDictationBar, MediaNowPlaying, and MediaFullscreen transcript theater', () => {
    useAppStore.getState().startDictation('editor');
    useAppStore.getState().playGlobalMedia({
      id: 'att-vid-1',
      path: 'assets/demo.mp4',
      title: 'Demo Recording',
      src: 'https://example.invalid/demo.mp4',
      kind: 'video',
      sourcePageId: 'page-nocny2',
      sourcePageTitle: 'Nocny 2',
      transcript: [
        { startMs: 0, endMs: 4000, text: 'Welcome to Brulion.' },
        { startMs: 4000, endMs: 9000, text: 'Local speech works offline.' },
      ],
      fullscreenOpen: false,
    });

    render(
      <div>
        <LiveDictationBar />
        <MediaNowPlaying />
        <MediaFullscreen />
      </div>,
    );

    expect(screen.getByTestId('dictation-bar')).toBeInTheDocument();
    expect(screen.getByTestId('media-np')).toBeInTheDocument();
    expect(screen.getByTestId('media-np-title')).toHaveTextContent('Demo Recording');

    // Cycle playback speed from 1× to 1.25×
    fireEvent.click(screen.getByTestId('media-np-rate'));
    expect(screen.getByTestId('media-np-rate')).toHaveTextContent('1.25×');

    // Open dark video theater fullscreen with transcript drawer
    fireEvent.click(screen.getByTestId('media-np-fullscreen'));
    expect(screen.getByTestId('media-fs')).toBeInTheDocument();
    expect(screen.getByTestId('media-fs-seg-0')).toHaveTextContent('Welcome to Brulion.');
    expect(screen.getByTestId('media-fs-seg-1')).toHaveTextContent('Local speech works offline.');

    // Close fullscreen via close button -> returns to MediaNowPlaying
    fireEvent.click(screen.getByTestId('media-fs-close'));
    expect(screen.queryByTestId('media-fs')).not.toBeInTheDocument();
    expect(screen.getByTestId('media-np')).toBeInTheDocument();
  });
});
