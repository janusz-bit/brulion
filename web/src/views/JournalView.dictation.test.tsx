import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import { BrulionClient, createMockTransport } from '@/rpc';
import { LiveDictationBar } from '@/shell/LiveDictationBar';
import { useAppStore } from '@/store/appStore';

interface MockSpeechRecognitionInstance {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult:
    | ((ev: { results: ArrayLike<{ isFinal: boolean; 0: { transcript: string } }> }) => void)
    | null;
  onerror: ((ev: { error?: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
}

const initialState = useAppStore.getState();
let latestRecognition: MockSpeechRecognitionInstance | null = null;

function createMockSpeechRecognitionCtor() {
  return vi.fn(function MockSpeechRecognition() {
    const instance: MockSpeechRecognitionInstance = {
      continuous: false,
      interimResults: false,
      lang: '',
      onresult: null,
      onerror: null,
      onend: null,
      start: vi.fn(),
      stop: vi.fn(),
    };
    latestRecognition = instance;
    return instance;
  });
}

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

beforeEach(async () => {
  await loadLanguage('en');
  latestRecognition = null;
  vi.stubGlobal('SpeechRecognition', createMockSpeechRecognitionCtor());
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(initialState, true);
  window.localStorage.clear();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('Live dictation in Journal and unhandled views', () => {
  it('inserts combined committed + interim Polish text into today’s journal note', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport({ language: 'en', platform: 'linux' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    act(() => {
      useAppStore.getState().startDictation('editor');
    });
    await screen.findByTestId('dictation-bar');
    await waitFor(() => expect(latestRecognition).not.toBeNull());

    act(() => {
      latestRecognition?.onresult?.({
        results: [
          { isFinal: true, 0: { transcript: 'Zażółć gęślą' } },
          { isFinal: false, 0: { transcript: 'jaźń' } },
        ],
      });
    });

    const insertBtn = screen.getByTestId('dictation-insert');
    expect(insertBtn).toBeEnabled();
    fireEvent.click(insertBtn);

    // Today's journal note receives the full combined text including the provisional tail.
    await waitFor(() => {
      const today = useAppStore.getState().journalDays.find((d) => d.isToday);
      expect(today?.blocks.some((b) => b.text === 'Zażółć gęślą jaźń')).toBe(true);
    });
    expect(screen.getByText('Zażółć gęślą jaźń')).toBeInTheDocument();

    // Buffer clears and success toast appears after handled insert.
    expect(screen.getByTestId('dictation-insert')).toBeDisabled();
    expect(
      useAppStore
        .getState()
        .toasts.some((toast) => toast.tone === 'success' && toast.id.startsWith('dictation-inserted-')),
    ).toBe(true);
  });

  it('inserts full committed + interim text with Polish diacritics into an open PageView', async () => {
    setDesktopViewport();
    const client = new BrulionClient(createMockTransport({ language: 'en', platform: 'linux' }));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    await screen.findByTestId('page-view');

    act(() => {
      useAppStore.getState().startDictation('editor');
    });
    await screen.findByTestId('dictation-bar');
    await waitFor(() => expect(latestRecognition).not.toBeNull());

    act(() => {
      latestRecognition?.onresult?.({
        results: [
          { isFinal: true, 0: { transcript: 'Łódź ąćęłńóśźż' } },
          { isFinal: false, 0: { transcript: 'żółta' } },
        ],
      });
    });

    fireEvent.click(screen.getByTestId('dictation-insert'));

    await waitFor(() => {
      expect(useAppStore.getState().activePage?.content).toContain('Łódź ąćęłńóśźż żółta');
    });
    expect(screen.getByTestId('dictation-insert')).toBeDisabled();
    expect(
      useAppStore
        .getState()
        .toasts.some((toast) => toast.tone === 'success' && toast.id.startsWith('dictation-inserted-')),
    ).toBe(true);
  });

  it('does NOT clear the dictation buffer or toast success when no view handles dictation-insert', async () => {
    useAppStore.setState({
      platform: 'linux',
      language: 'en',
      activeDestination: 'calendar',
      toasts: [],
    });
    render(<LiveDictationBar />);

    act(() => {
      useAppStore.getState().startDictation('editor');
    });
    await screen.findByTestId('dictation-bar');
    await waitFor(() => expect(latestRecognition).not.toBeNull());

    act(() => {
      latestRecognition?.onresult?.({
        results: [
          { isFinal: true, 0: { transcript: 'Zażółć gęślą' } },
          { isFinal: false, 0: { transcript: 'jaźń' } },
        ],
      });
    });

    const transcript = screen.getByTestId('dictation-transcript');
    expect(transcript).toHaveTextContent('Zażółć gęślą');
    expect(transcript).toHaveTextContent('jaźń');

    fireEvent.click(screen.getByTestId('dictation-insert'));

    // Neither JournalView nor PageView is mounted, so the buffer MUST stay intact and no success toast fires.
    expect(screen.getByTestId('dictation-transcript')).toHaveTextContent('Zażółć gęślą');
    expect(screen.getByTestId('dictation-transcript')).toHaveTextContent('jaźń');
    expect(screen.getByTestId('dictation-insert')).toBeEnabled();
    expect(
      useAppStore
        .getState()
        .toasts.some((toast) => toast.id.startsWith('dictation-inserted-')),
    ).toBe(false);
  });
});
