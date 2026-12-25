import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { BrulionClient } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AudioRecorderModal } from './AudioRecorderModal';

class FakeMediaRecorder {
  state: 'inactive' | 'recording' = 'inactive';
  mimeType = 'audio/webm';
  ondataavailable: ((ev: { data: Blob }) => void) | null = null;
  onstop: (() => void) | null = null;
  onerror: (() => void) | null = null;

  constructor(public readonly stream: MediaStream) {}

  start() {
    this.state = 'recording';
  }

  stop() {
    this.state = 'inactive';
    this.ondataavailable?.({ data: new Blob(['nagranie-żółć'], { type: this.mimeType }) });
    this.onstop?.();
  }
}

describe('AudioRecorderModal', () => {
  const originalState = useAppStore.getState();
  const originalMediaDevices = navigator.mediaDevices;
  const originalMediaRecorder = globalThis.MediaRecorder;
  const originalFileReader = globalThis.FileReader;

  beforeEach(() => {
    useAppStore.setState({ language: 'pl' });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      writable: true,
      value: originalMediaDevices,
    });
    globalThis.MediaRecorder = originalMediaRecorder;
    globalThis.FileReader = originalFileReader;
    useAppStore.setState({
      client: originalState.client,
      language: originalState.language,
    });
  });

  it('reports an error when Microphone API is unavailable and closes on Escape', async () => {
    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      writable: true,
      value: undefined,
    });
    const onClose = vi.fn();
    render(
      <AudioRecorderModal
        open
        pageId="Notatki/Żółć.md"
        onSaved={vi.fn()}
        onClose={onClose}
      />,
    );

    const modal = screen.getByTestId('audio-recorder-modal');
    expect(within(modal).getByText('00:00')).toBeInTheDocument();

    fireEvent.click(within(modal).getByRole('button', { name: 'Rozpocznij nagrywanie' }));
    expect(
      await within(modal).findByText('Microphone API unavailable in this environment'),
    ).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('displays permission error when getUserMedia rejects', async () => {
    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      writable: true,
      value: {
        getUserMedia: vi.fn(async () => {
          throw new Error('Brak uprawnień do mikrofonu — gęślą jaźń');
        }),
      },
    });

    render(
      <AudioRecorderModal
        open
        pageId="Notatki/Żółć.md"
        onSaved={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    const modal = screen.getByTestId('audio-recorder-modal');
    fireEvent.click(within(modal).getByRole('button', { name: 'Rozpocznij nagrywanie' }));
    expect(
      await within(modal).findByText('Brak uprawnień do mikrofonu — gęślą jaźń'),
    ).toBeInTheDocument();
  });

  it.each([
    // (Named, the shell put the link in as well: the note had it twice.)
    'Notatki/Żółć.md',
    'journals/2026-12-24.mdenc',
  ])('records, increments elapsed timer, saves attachment via RPC, and stops media tracks (%s)', async (pageId) => {
    vi.useFakeTimers();
    const stopTrack = vi.fn();
    const fakeStream = { getTracks: () => [{ stop: stopTrack }] } as unknown as MediaStream;
    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      writable: true,
      value: {
        getUserMedia: vi.fn(async () => fakeStream),
      },
    });
    globalThis.MediaRecorder = FakeMediaRecorder as unknown as typeof MediaRecorder;

    class InstantFileReader {
      result: string | null = null;
      onload: (() => void) | null = null;
      onerror: (() => void) | null = null;
      readAsDataURL(_blob: Blob) {
        this.result = 'data:audio/webm;base64,emHFvMOzxYLDhA==';
        queueMicrotask(() => this.onload?.());
      }
    }
    globalThis.FileReader = InstantFileReader as unknown as typeof FileReader;

    // A page that was locked meanwhile gets no recording that nothing links to.
    let isUnlocked = false;
    const saves: unknown[] = [];
    const call = vi.fn(async (method: string, params: unknown) => {
      if (method === 'encryption.status') return { isUnlocked };
      saves.push(params);
      return { embedMarkdown: '![[assets/nagranie-żółć.webm]]' };
    });
    const ask = vi.fn(async () => {});
    useAppStore.setState({
      client: { call } as unknown as BrulionClient,
      askEncryptedNotesLock: ask as never,
    });

    const onSaved = vi.fn();
    const onClose = vi.fn();
    render(
      <AudioRecorderModal
        open
        pageId={pageId}
        onSaved={onSaved}
        onClose={onClose}
      />,
    );

    const modal = screen.getByTestId('audio-recorder-modal');
    await act(async () => {
      fireEvent.click(within(modal).getByRole('button', { name: 'Rozpocznij nagrywanie' }));
      await Promise.resolve();
    });

    // Advance fake timer by 2 seconds to verify timer formatting deterministically.
    await act(async () => {
      vi.advanceTimersByTime(2000);
    });
    expect(within(modal).getByText('00:02')).toBeInTheDocument();
    // Who speaks uses the encrypted page.
    await act(async () => {
      vi.advanceTimersByTime(20_000);
    });
    const isEncrypted = pageId.endsWith('.mdenc');
    expect(ask).toHaveBeenCalledTimes(isEncrypted ? 2 : 0);

    await act(async () => {
      fireEvent.click(within(modal).getByRole('button', { name: 'Zatrzymaj i wstaw' }));
      await Promise.resolve();
      await Promise.resolve();
    });

    if (isEncrypted) {
      await act(async () => {});
      expect(within(modal).getByText(/„2026-12-24” jest zaszyfrowana i zablokowana/)).toBeVisible();
      expect(saves).toEqual([]);
      isUnlocked = true;
      await act(async () => {
        fireEvent.click(within(modal).getByRole('button', { name: 'Zapisz' }));
      });
    }
    expect(saves).toEqual([
      {
        base64Data: 'data:audio/webm;base64,emHFvMOzxYLDhA==',
        filename: expect.stringMatching(/^recording-.*\.webm$/),
      },
    ]);
    expect(onSaved).toHaveBeenCalledWith('![[assets/nagranie-żółć.webm]]');
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(stopTrack).toHaveBeenCalled();
  });

  it('shows RPC save error without closing and cleans up media tracks when modal closes mid-recording', async () => {
    const stopTrack = vi.fn();
    const fakeStream = { getTracks: () => [{ stop: stopTrack }] } as unknown as MediaStream;
    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      writable: true,
      value: {
        getUserMedia: vi.fn(async () => fakeStream),
      },
    });
    globalThis.MediaRecorder = FakeMediaRecorder as unknown as typeof MediaRecorder;

    class InstantFileReader {
      result: string | null = null;
      onload: (() => void) | null = null;
      onerror: (() => void) | null = null;
      readAsDataURL(_blob: Blob) {
        this.result = 'data:audio/webm;base64,AAAA';
        queueMicrotask(() => this.onload?.());
      }
    }
    globalThis.FileReader = InstantFileReader as unknown as typeof FileReader;

    const call = vi.fn(async () => {
      throw new Error('Błąd zapisu załącznika — brak miejsca');
    });
    useAppStore.setState({ client: { call } as unknown as BrulionClient });

    const onSaved = vi.fn();
    const onClose = vi.fn();
    const { rerender } = render(
      <AudioRecorderModal
        open
        pageId="Notatki/Łąka.md"
        onSaved={onSaved}
        onClose={onClose}
      />,
    );

    const modal = screen.getByTestId('audio-recorder-modal');
    fireEvent.click(within(modal).getByRole('button', { name: 'Rozpocznij nagrywanie' }));
    const stopBtn = await within(modal).findByRole('button', { name: 'Zatrzymaj i wstaw' });
    fireEvent.click(stopBtn);

    expect(
      await within(modal).findByText('Błąd zapisu załącznika — brak miejsca'),
    ).toBeInTheDocument();
    expect(onSaved).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    // Start recording again, then close modal externally -> stops tracks cleanly.
    stopTrack.mockClear();
    fireEvent.click(within(modal).getByRole('button', { name: 'Rozpocznij nagrywanie' }));
    await within(modal).findByRole('button', { name: 'Zatrzymaj i wstaw' });
    rerender(
      <AudioRecorderModal
        open={false}
        pageId="Notatki/Łąka.md"
        onSaved={onSaved}
        onClose={onClose}
      />,
    );
    await waitFor(() => expect(stopTrack).toHaveBeenCalledTimes(1));
  });
});
