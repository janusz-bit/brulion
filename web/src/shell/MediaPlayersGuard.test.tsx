// The app's players other than a note's tile (MediaEmbedTiles.test.tsx): the now-playing bar,
// the fullscreen player, a voice note played back, the Gym view's exercise videos and the
// Attachments view's preview. In the app's WebView without a media backend (Linux without
// GStreamer's plugins) a player that loads a file ends the page's process, so none of them may
// make an `<audio>`, a `<video>` or an `Audio` there (docs/TAURI.md "Embedded audio and video on
// Linux").
import { fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type AttachmentItem,
  type GymMediaDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { resetEmbeddedMediaSupport } from '@/shell/MediaEmbedTiles';
import { MediaFullscreen } from '@/shell/MediaFullscreen';
import { MediaNowPlaying } from '@/shell/MediaNowPlaying';
import { VoiceNoteStrip, type RecordedVoiceNote } from '@/shell/VoiceNoteStrip';
import { useAppStore, type GlobalMediaTrack } from '@/store/appStore';
import { ExerciseMedia } from '@/views/GymExerciseMedia';

const VAULT = '/home/ja/Brulion';
const CANNOT_PLAY = 'Nie można odtworzyć tego pliku.';

function assetUrl(relPath: string): string {
  return `asset://localhost/${encodeURIComponent(`${VAULT}/${relPath}`)}`;
}

/**
 * The app's own WebView (`isTauriRuntime()` reads `__TAURI_INTERNALS__`) and what it says it
 * plays: a working media backend plays PCM in a WAV file, one without GStreamer's plugins
 * answers "" to everything.
 */
function appWebView({ plays }: { plays: boolean }) {
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn().mockResolvedValue(undefined),
    convertFileSrc: vi.fn((filePath: string) => `asset://localhost/${encodeURIComponent(filePath)}`),
    transformCallback: vi.fn(() => 1),
  };
  vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation((type: string) =>
    plays && type === 'audio/wav' ? 'maybe' : '',
  );
  // jsdom has no player behind its media elements.
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => {});
}

/** No element that could load a file is in the page. */
function expectNoPlayerElement() {
  expect(document.querySelector('audio, video')).toBeNull();
}

const TRACK: GlobalMediaTrack = {
  id: 'att-wyklad',
  path: 'assets/wykład-żółwie.webm',
  title: 'wykład-żółwie.webm',
  src: assetUrl('assets/wykład-żółwie.webm'),
  kind: 'video',
  sourcePageId: 'page-zolwie',
  sourcePageTitle: 'Żółwie błotne',
};

describe('players outside a note never load a file the WebView cannot play', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    resetEmbeddedMediaSupport();
    useAppStore.setState({ language: 'pl', vaultPath: VAULT, attachments: [] }, false);
  });

  afterEach(() => {
    useAppStore.setState(initialState, true);
    delete window.__TAURI_INTERNALS__;
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    resetEmbeddedMediaSupport();
  });

  describe('MediaNowPlaying', () => {
    it('makes no <audio> and says the file cannot be played', () => {
      appWebView({ plays: false });
      useAppStore.setState({ mediaPlayer: { ...TRACK, fullscreenOpen: false } }, false);
      render(<MediaNowPlaying />);

      const bar = screen.getByTestId('media-np');
      expectNoPlayerElement();
      expect(bar).toHaveAttribute('data-state', 'error');
      expect(screen.getByTestId('media-np-title')).toHaveTextContent(CANNOT_PLAY);

      // Play has nothing to start: it is off, and the keyboard's Play changes nothing either.
      const play = screen.getByTestId('media-np-play');
      expect(play).toBeDisabled();
      fireEvent.click(play);
      fireEvent.keyDown(bar, { key: ' ' });
      expect(play).toHaveAttribute('aria-pressed', 'false');
      expect(bar).toHaveAttribute('data-state', 'error');
      expectNoPlayerElement();
      expect(HTMLMediaElement.prototype.play).not.toHaveBeenCalled();
      // The bar still closes.
      fireEvent.click(screen.getByTestId('media-np-close'));
      expect(useAppStore.getState().mediaPlayer).toBeNull();
    });

    it('makes its <audio> where the WebView plays', () => {
      appWebView({ plays: true });
      useAppStore.setState({ mediaPlayer: { ...TRACK, fullscreenOpen: false } }, false);
      render(<MediaNowPlaying />);

      const audio = document.querySelector('audio');
      expect(audio).toHaveAttribute('src', TRACK.src);
      expect(screen.getByTestId('media-np')).not.toHaveAttribute('data-state', 'error');
      expect(screen.getByTestId('media-np-title')).toHaveTextContent('wykład-żółwie.webm');
      expect(screen.getByTestId('media-np-play')).toBeEnabled();
    });
  });

  describe('MediaFullscreen', () => {
    it('makes no <video> and says the file cannot be played', () => {
      appWebView({ plays: false });
      useAppStore.setState({ mediaPlayer: { ...TRACK, fullscreenOpen: true } }, false);
      render(<MediaFullscreen />);

      const dialog = screen.getByTestId('media-fs');
      expectNoPlayerElement();
      expect(screen.queryByTestId('media-fs-video')).toBeNull();
      const error = within(dialog).getByRole('alert');
      expect(error).toHaveTextContent(CANNOT_PLAY);
      expect(error).toHaveClass('rich-error-inline');
      expect(screen.getByTestId('media-fs-title')).toHaveTextContent('wykład-żółwie.webm');

      // Play, by the button or the keyboard, has nothing to start and throws nothing.
      expect(screen.getByTestId('media-fs-play')).toBeDisabled();
      fireEvent.keyDown(window, { key: ' ' });
      fireEvent.keyDown(window, { key: 'ArrowRight' });
      expectNoPlayerElement();
      expect(HTMLMediaElement.prototype.play).not.toHaveBeenCalled();
      // The dialog still closes.
      fireEvent.click(screen.getByTestId('media-fs-close'));
      expect(useAppStore.getState().mediaPlayer?.fullscreenOpen).toBe(false);
    });

    it('makes its <video> where the WebView plays', () => {
      appWebView({ plays: true });
      useAppStore.setState({ mediaPlayer: { ...TRACK, fullscreenOpen: true } }, false);
      render(<MediaFullscreen />);

      const video = screen.getByTestId('media-fs-video');
      expect(video.tagName).toBe('VIDEO');
      expect(video).toHaveAttribute('src', TRACK.src);
      expect(within(screen.getByTestId('media-fs')).queryByRole('alert')).toBeNull();
      expect(screen.getByTestId('media-fs-play')).toBeEnabled();
    });
  });

  describe('VoiceNoteStrip', () => {
    const RECORDING: RecordedVoiceNote = {
      blob: new Blob(['głos'], { type: 'audio/webm' }),
      base64Data: 'data:audio/webm;base64,Z8WCb3M=',
      filename: 'recording-2026-12-14T09-05-00.webm',
      durationSec: 7,
      objectUrl: 'blob:brulion/notatka-głosowa',
    };

    /** Every `new Audio(src)` of the page. */
    function countAudioObjects(): string[] {
      const made: string[] = [];
      class FakeAudio {
        src: string;
        currentTime = 0;
        ontimeupdate: (() => void) | null = null;
        onended: (() => void) | null = null;
        constructor(src = '') {
          this.src = src;
          made.push(src);
        }
        play() {
          return Promise.resolve();
        }
        pause() {}
      }
      vi.stubGlobal('Audio', FakeAudio);
      return made;
    }

    it('makes no Audio and says the recording cannot be played; it can still be removed', () => {
      appWebView({ plays: false });
      const made = countAudioObjects();
      const onChange = vi.fn();
      render(<VoiceNoteStrip recording={RECORDING} onChange={onChange} />);

      expect(screen.getByTestId('voice-strip')).toHaveAttribute('data-state', 'recorded');
      // No Play to press: the strip says why instead.
      expect(screen.queryByTestId('voice-play-btn')).toBeNull();
      const error = screen.getByRole('alert');
      expect(error).toHaveTextContent(CANNOT_PLAY);
      expect(error).toHaveClass('rich-error-inline');
      expect(made).toEqual([]);
      expectNoPlayerElement();

      // The recording itself is kept: its name, its length, and Remove.
      expect(screen.getByTestId('voice-filename')).toHaveTextContent(RECORDING.filename);
      expect(screen.getByTestId('voice-duration')).toHaveTextContent('00:07');
      fireEvent.click(screen.getByTestId('voice-remove-btn'));
      expect(onChange).toHaveBeenCalledWith(null);
      expect(made).toEqual([]);
    });

    it('plays the recording where the WebView plays', async () => {
      appWebView({ plays: true });
      const made = countAudioObjects();
      render(<VoiceNoteStrip recording={RECORDING} onChange={vi.fn()} />);

      expect(screen.queryByRole('alert')).toBeNull();
      const play = screen.getByTestId('voice-play-btn');
      expect(made).toEqual([]);
      fireEvent.click(play);
      expect(made).toEqual([RECORDING.objectUrl]);
      expect(await screen.findByRole('button', { name: 'Wstrzymaj odtwarzanie' })).toHaveAttribute(
        'aria-pressed',
        'true',
      );
    });
  });

  describe('ExerciseMedia (Gym)', () => {
    const MEDIA: GymMediaDto[] = [
      {
        kind: 'video',
        src: 'assets/przysiad-żabka.webm',
        remote: false,
        missing: false,
        label: 'przysiad-żabka.webm',
      },
      { kind: 'image', src: 'Ćwiczenia/łydki.jpg', remote: false, missing: false, label: 'łydki.jpg' },
    ];

    it('offers no player for a video and says it cannot be played here', () => {
      appWebView({ plays: false });
      render(<ExerciseMedia name="Przysiad" media={MEDIA} testIdPrefix="gm" />);

      // Not even the tile that would make a player on a click.
      expect(screen.queryByTestId('gm-video-0')).toBeNull();
      expect(screen.getByTestId('gm-video-failed-0')).toHaveTextContent(
        'Tego filmu nie da się tu odtworzyć · przysiad-żabka.webm',
      );
      expectNoPlayerElement();
      // Pictures are no players: the note's photo is still there.
      expect(screen.getByTestId('gm-image-1')).toBeInTheDocument();
    });

    it('plays a video once asked where the WebView plays', () => {
      appWebView({ plays: true });
      render(<ExerciseMedia name="Przysiad" media={MEDIA} testIdPrefix="gm" />);

      expect(screen.queryByTestId('gm-video-failed-0')).toBeNull();
      expectNoPlayerElement();
      fireEvent.click(screen.getByTestId('gm-video-0'));
      const video = screen.getByTestId('gm-video-player-0');
      expect(video.tagName).toBe('VIDEO');
      expect(video).toHaveAttribute('src', assetUrl('assets/przysiad-żabka.webm'));
    });
  });

  describe('AttachmentsView preview', () => {
    // What the backend lists for a `.webm`: neither a picture, a PDF nor one of its sounds.
    const VIDEO_ITEM: AttachmentItem = {
      id: 'att-klip-zolw',
      path: 'assets/klip-żółw.webm',
      name: 'klip-żółw.webm',
      kind: 'other',
      sizeBytes: 6_144,
      updatedAt: '2026-12-14 09:00',
      referencedBy: [],
    };
    const VOICE_ITEM: AttachmentItem = {
      id: 'att-notatka-glosowa',
      path: 'assets/recording-2026-12-14T09-05-00.webm',
      name: 'recording-2026-12-14T09-05-00.webm',
      kind: 'other',
      sizeBytes: 4_096,
      updatedAt: '2026-12-14 09:05',
      referencedBy: [],
    };

    async function openAttachments() {
      Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
      window.dispatchEvent(new Event('resize'));
      const base = createMockTransport();
      const transport: RpcTransport = {
        kind: 'tauri',
        async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
          const res = await base.call(method, params);
          if (method === 'app.bootstrap') {
            return {
              ...(res as RpcResult<'app.bootstrap'>),
              platform: 'linux',
              vaultPath: VAULT,
            } as RpcResult<M>;
          }
          if (method === 'attachments.list') {
            const list = res as RpcResult<'attachments.list'>;
            return { ...list, items: [...list.items, VIDEO_ITEM, VOICE_ITEM] } as RpcResult<M>;
          }
          return res;
        },
        subscribe(listener) {
          return base.subscribe(listener);
        },
      };
      render(<App client={new BrulionClient(transport)} />);
      await screen.findByTestId('journal-view');
      fireEvent.click(
        within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
      );
      return screen.findByTestId('attachments-view');
    }

    /** Opens the attachment's preview; its player panel. */
    async function openPreview(view: HTMLElement, id: string, name: string) {
      fireEvent.click(
        within(within(view).getByTestId(`attachment-card-${id}`)).getByRole('button', { name }),
      );
      const drawer = await within(view).findByTestId('attachment-preview-drawer');
      return within(drawer).getByTestId('media-player-panel');
    }

    function closePreview(view: HTMLElement) {
      fireEvent.click(
        within(within(view).getByTestId('attachment-preview-drawer')).getByRole('button', {
          name: 'Zamknij',
        }),
      );
      expect(within(view).queryByTestId('attachment-preview-drawer')).toBeNull();
    }

    it('makes no <audio> or <video> for a recording and says the file cannot be played', async () => {
      appWebView({ plays: false });
      const view = await openAttachments();

      for (const [id, name] of [
        ['att-voice-standup', 'notatka-glosowa-2026-12-07.m4a'],
        [VIDEO_ITEM.id, VIDEO_ITEM.name],
        [VOICE_ITEM.id, VOICE_ITEM.name],
      ] as const) {
        const panel = await openPreview(view, id, name);
        expectNoPlayerElement();
        const error = within(panel).getByRole('alert');
        expect(error).toHaveTextContent(CANNOT_PLAY);
        expect(error).toHaveClass('rich-error-inline');
        closePreview(view);
      }
    });

    it('previews a sound in <audio>, a .webm in <video> and a voice note .webm in <audio>', async () => {
      appWebView({ plays: true });
      const view = await openAttachments();

      let panel = await openPreview(view, 'att-voice-standup', 'notatka-glosowa-2026-12-07.m4a');
      expect(within(panel).getByTestId('media-audio-player').tagName).toBe('AUDIO');
      expect(within(panel).queryByRole('alert')).toBeNull();
      closePreview(view);

      panel = await openPreview(view, VIDEO_ITEM.id, VIDEO_ITEM.name);
      const video = within(panel).getByTestId('media-video-player');
      expect(video.tagName).toBe('VIDEO');
      expect(video).toHaveAttribute('src', assetUrl(VIDEO_ITEM.path));
      expect(within(panel).getByTestId('media-open-fullscreen-btn')).toBeInTheDocument();
      closePreview(view);

      // The app's own voice note is a sound although its file is a `.webm`.
      panel = await openPreview(view, VOICE_ITEM.id, VOICE_ITEM.name);
      const audio = within(panel).getByTestId('media-audio-player');
      expect(audio.tagName).toBe('AUDIO');
      expect(audio).toHaveAttribute('src', assetUrl(VOICE_ITEM.path));
      expect(within(panel).queryByTestId('media-open-fullscreen-btn')).toBeNull();
    });
  });
});
