// The Android app has no microphone and no camera permission on purpose (docs/PRIVACY.md,
// docs/GOOGLE_PLAY.md), so `getUserMedia()` in its WebView is refused at once, with no question
// to the person. No control there may lead to it; the desktop app keeps every one of them.
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import { BrulionClient, createMockTransport, type PlatformKind } from '@/rpc';
import { LiveDictationBar } from '@/shell/LiveDictationBar';
import { PageQrModal } from '@/shell/PageQrModal';
import { VoiceNoteStrip } from '@/shell/VoiceNoteStrip';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from '@/views/AgentsView';

const initialState = useAppStore.getState();
const originalMediaDevices = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices');

let getUserMedia: ReturnType<typeof vi.fn>;

/** What the WebView does: Android refuses, the desktop hands over a stream. */
function webViewOf(platform: PlatformKind) {
  getUserMedia = vi.fn(async () => {
    if (platform === 'android') throw new DOMException('Permission denied', 'NotAllowedError');
    return { getTracks: () => [] };
  });
  Object.defineProperty(navigator, 'mediaDevices', {
    configurable: true,
    value: { getUserMedia, enumerateDevices: vi.fn(async () => []) },
  });
  useAppStore.setState({ platform, language: 'en' });
}

function setWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

async function startApp(platform: PlatformKind, width: number) {
  webViewOf(platform);
  setWidth(width);
  render(<App client={new BrulionClient(createMockTransport({ language: 'en', platform }))} />);
  await screen.findByTestId('journal-view');
  expect(useAppStore.getState().platform).toBe(platform);
}

beforeEach(async () => {
  await loadLanguage('en');
  vi.stubGlobal(
    'MediaRecorder',
    class {
      state = 'inactive';
      start() {
        this.state = 'recording';
      }
      stop() {
        this.state = 'inactive';
      }
    },
  );
  vi.stubGlobal(
    'BarcodeDetector',
    class {
      detect() {
        return Promise.resolve([{ rawValue: 'Zażółć gęślą jaźń ąćęłńóśźż' }]);
      }
    },
  );
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => {});
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(initialState, true);
  window.localStorage.clear();
  delete window.__TAURI_INTERNALS__;
  if (originalMediaDevices) {
    Object.defineProperty(navigator, 'mediaDevices', originalMediaDevices);
  } else {
    delete (navigator as { mediaDevices?: unknown }).mediaDevices;
  }
  setWidth(1024);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('voice note strip', () => {
  it('offers no recording on Android', () => {
    webViewOf('android');
    const { container } = render(<VoiceNoteStrip recording={null} onChange={vi.fn()} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('still shows a voice note that exists on Android, and nothing once it is removed', () => {
    webViewOf('android');
    const note = {
      blob: new Blob(),
      base64Data: '',
      filename: 'notatka-głosowa.webm',
      durationSec: 3,
      objectUrl: '',
    };
    const { container, rerender } = render(<VoiceNoteStrip recording={note} onChange={vi.fn()} />);
    expect(screen.getByTestId('voice-filename')).toHaveTextContent('notatka-głosowa.webm');
    rerender(<VoiceNoteStrip recording={null} onChange={vi.fn()} />);
    expect(container).toBeEmptyDOMElement();
  });

  it('records on the desktop', async () => {
    webViewOf('linux');
    render(<VoiceNoteStrip recording={null} onChange={vi.fn()} />);
    fireEvent.click(screen.getByTestId('voice-record-btn'));
    expect(await screen.findByTestId('voice-stop-btn')).toBeInTheDocument();
    expect(getUserMedia).toHaveBeenCalledTimes(1);
  });

  it('never asks for the microphone from the quick capture’s shortcut on Android', async () => {
    await startApp('android', 412);
    act(() => useAppStore.getState().openQuickCapture('Kupić żółty ser'));
    const capture = await screen.findByTestId('quick-capture');
    expect(within(capture).queryByTestId('voice-strip')).not.toBeInTheDocument();
    await act(async () => {
      fireEvent.keyDown(capture, { key: 'R', ctrlKey: true, shiftKey: true });
    });
    expect(getUserMedia).not.toHaveBeenCalled();
    expect(within(capture).queryByRole('alert')).not.toBeInTheDocument();
    expect(within(capture).getByTestId('capture-save-btn')).toBeEnabled();
  });
});

describe('live dictation', () => {
  /** The app's own WebView with a Whisper model installed. */
  function withWhisper() {
    const invoke = vi.fn(async (cmd: string) =>
      cmd === 'speech_dictation_start'
        ? { sessionId: 'sesja-1', runtimeAvailable: true, modelInstalled: true }
        : {},
    );
    window.__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: (path: string) => path,
      transformCallback: () => 1,
    } as unknown as NonNullable<typeof window.__TAURI_INTERNALS__>;
    return invoke;
  }

  it('closes at once on Android, whatever opened it, without the microphone', async () => {
    webViewOf('android');
    const invoke = withWhisper();
    render(<LiveDictationBar />);
    await act(async () => useAppStore.getState().startDictation('editor'));
    expect(screen.queryByTestId('dictation-bar')).not.toBeInTheDocument();
    await waitFor(() => expect(useAppStore.getState().dictationOpen).toBe(false));
    expect(invoke.mock.calls.map(([cmd]) => cmd)).not.toContain('speech_dictation_start');
    expect(getUserMedia).not.toHaveBeenCalled();
  });

  it('listens on the desktop', async () => {
    webViewOf('linux');
    withWhisper();
    render(<LiveDictationBar />);
    await act(async () => useAppStore.getState().startDictation('editor'));
    await waitFor(() =>
      expect(screen.getByTestId('dictation-bar')).toHaveAttribute('data-state', 'listening'),
    );
    expect(getUserMedia).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['android', false],
    ['linux', true],
  ] as const)('Ctrl+Shift+D on %s opens it: %s', async (platform, opens) => {
    await startApp(platform, 1280);
    let opened = false;
    const unsubscribe = useAppStore.subscribe((s) => {
      opened ||= s.dictationOpen;
    });
    await act(async () => {
      fireEvent.keyDown(window, { key: 'D', code: 'KeyD', ctrlKey: true, shiftKey: true });
    });
    unsubscribe();
    expect(opened).toBe(opens);
    expect(screen.queryAllByTestId('dictation-bar')).toHaveLength(opens ? 1 : 0);
  });

  it.each([
    ['android', false],
    ['linux', true],
  ] as const)('the Agents composer on %s has its button: %s', async (platform, shown) => {
    webViewOf(platform);
    await useAppStore
      .getState()
      .bootstrap(new BrulionClient(createMockTransport({ language: 'en', platform })));
    render(<AgentsView />);
    expect(await screen.findByTestId('agents-floating-composer')).toBeInTheDocument();
    expect(screen.queryAllByTestId('agents-dictate-btn')).toHaveLength(shown ? 1 : 0);
  });

  it.each([
    ['android', false],
    ['linux', true],
  ] as const)('the keyboard toolbar on %s has its button: %s', async (platform, shown) => {
    await startApp(platform, 412);
    fireEvent.click(document.querySelector<HTMLElement>('.block-content--clickable')!);
    const input = await waitFor(() => {
      const el = document.querySelector<HTMLTextAreaElement>('textarea.block-input');
      expect(el).not.toBeNull();
      return el!;
    });
    fireEvent.focusIn(input);
    const bar = await screen.findByTestId('mobile-keyboard-bar');
    expect(within(bar).getByTestId('mkb-drawing')).toBeInTheDocument();
    expect(within(bar).queryAllByTestId('mkb-voice')).toHaveLength(shown ? 1 : 0);
  });

  it.each([
    ['android', false],
    ['linux', true],
  ] as const)('the page menu on %s records and dictates: %s', async (platform, shown) => {
    await startApp(platform, 1280);
    await act(async () => {
      await useAppStore.getState().openPage('page-nocny2');
    });
    const page = await screen.findByTestId('page-view');
    fireEvent.click(within(page).getByTestId('page-desktop-more-btn'));
    const menu = within(page).getByTestId('page-desktop-more-menu');
    expect(within(menu).getByTestId('page-drawing-btn')).toBeInTheDocument();
    expect(within(menu).queryAllByTestId('page-audio-btn')).toHaveLength(shown ? 1 : 0);
    expect(within(menu).queryAllByTestId('page-dictate-btn')).toHaveLength(shown ? 1 : 0);
  });
});

describe('receiving a note through QR codes', () => {
  function openScanTab() {
    render(<PageQrModal open pageId="page-a" pageTitle="Żółw" onClose={() => {}} />);
    fireEvent.click(screen.getByTestId('qr-mode-scan'));
  }

  it('has no live camera on Android and says how to read a code without it', async () => {
    webViewOf('android');
    vi.stubGlobal('createImageBitmap', vi.fn(async () => ({ close: () => {} })));
    openScanTab();
    expect(screen.queryByTestId('qr-scan-camera-btn')).not.toBeInTheDocument();
    expect(screen.queryByTestId('qr-scan-viewfinder')).not.toBeInTheDocument();
    expect(screen.getByTestId('qr-scan-camera-status')).toHaveTextContent(/camera app/i);

    // A picture of the code is read, and pasting is still there.
    expect(screen.getByTestId('qr-scan-image-btn')).toBeEnabled();
    expect(screen.getByTestId('qr-scan-paste-input')).toBeInTheDocument();
    fireEvent.change(screen.getByTestId('qr-scan-image-input'), {
      target: { files: [new File(['x'], 'kod.png', { type: 'image/png' })] },
    });
    expect(await screen.findByTestId('qr-scan-preview')).toHaveTextContent(
      'Zażółć gęślą jaźń ąćęłńóśźż',
    );
    expect(getUserMedia).not.toHaveBeenCalled();
  });

  it('promises no reading from a photo where the WebView cannot decode one', () => {
    webViewOf('android');
    vi.stubGlobal('BarcodeDetector', undefined);
    openScanTab();
    expect(screen.queryByTestId('qr-scan-camera-btn')).not.toBeInTheDocument();
    expect(screen.getByTestId('qr-scan-camera-status')).not.toHaveTextContent(/camera app/i);
    expect(screen.getByTestId('qr-scan-paste-input')).toBeInTheDocument();
  });

  it('keeps the live camera on the desktop', async () => {
    webViewOf('linux');
    openScanTab();
    fireEvent.click(screen.getByTestId('qr-scan-camera-btn'));
    expect(await screen.findByTestId('qr-scan-video')).toBeInTheDocument();
    expect(getUserMedia).toHaveBeenCalledTimes(1);
  });
});
