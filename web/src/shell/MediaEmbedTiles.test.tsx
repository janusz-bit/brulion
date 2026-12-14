import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  MediaEmbedTile,
  canPlayEmbeddedMedia,
  resetEmbeddedMediaSupport,
} from '@/shell/MediaEmbedTiles';

const ASSET_URL = 'asset://localhost/%2Fhome%2Fja%2FBrulion%2Fassets%2Fklip-%C5%BC%C3%B3%C5%82w.mp4';

/** The app's own WebView: `isTauriRuntime()` reads this. */
function inTauri(on: boolean) {
  const holder = window as unknown as { __TAURI_INTERNALS__?: unknown };
  if (on) {
    holder.__TAURI_INTERNALS__ = { invoke: vi.fn() };
  } else {
    delete holder.__TAURI_INTERNALS__;
  }
}

/** What the WebView says it plays: `answers[type]`, "" for everything else. */
function webViewPlays(answers: Record<string, CanPlayTypeResult>) {
  return vi
    .spyOn(HTMLMediaElement.prototype, 'canPlayType')
    .mockImplementation((type: string) => answers[type] ?? '');
}

describe('MediaEmbedTile: a recording that cannot play never takes the page down', () => {
  beforeEach(() => {
    resetEmbeddedMediaSupport();
    inTauri(false);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    resetEmbeddedMediaSupport();
    inTauri(false);
  });

  it('makes a player and follows it: loading, ready, playing, paused, ended', () => {
    render(<MediaEmbedTile index={0} kind="video" src={ASSET_URL} name="klip-żółw.mp4" />);
    const tile = screen.getByTestId('media-embed-0');
    const player = screen.getByTestId('media-embed-player-0') as HTMLVideoElement;
    expect(player.tagName).toBe('VIDEO');
    expect(player).toHaveAttribute('src', ASSET_URL);
    expect(player).toHaveAttribute('preload', 'metadata');
    expect(tile).toHaveAttribute('data-state', 'loading');

    Object.defineProperty(player, 'duration', { value: 65, configurable: true });
    fireEvent.loadedMetadata(player);
    expect(tile).toHaveAttribute('data-state', 'ready');
    expect(tile).toHaveTextContent('01:05');

    fireEvent.playing(player);
    expect(tile).toHaveAttribute('data-state', 'playing');
    fireEvent.pause(player);
    expect(tile).toHaveAttribute('data-state', 'paused');
    // Metadata arriving again (a seek far ahead) does not put a playing tile back to "ready".
    fireEvent.playing(player);
    fireEvent.loadedMetadata(player);
    expect(tile).toHaveAttribute('data-state', 'playing');
    // WebKit pauses at the end, then says it ended.
    Object.defineProperty(player, 'ended', { value: true, configurable: true });
    fireEvent.pause(player);
    fireEvent.ended(player);
    expect(tile).toHaveAttribute('data-state', 'ended');
    expect(screen.queryByTestId('media-embed-error-0')).toBeNull();
  });

  it("shows the tile's error instead of a dead player when the file cannot be read or decoded", () => {
    render(<MediaEmbedTile index={3} kind="audio" src="/vault/brak-pliku.ogg" name="brak-pliku.ogg" />);
    const tile = screen.getByTestId('media-embed-3');
    fireEvent.error(screen.getByTestId('media-embed-player-3'));
    expect(tile).toHaveAttribute('data-state', 'error');
    expect(screen.queryByTestId('media-embed-player-3')).toBeNull();
    expect(screen.getByTestId('media-embed-error-3')).toHaveTextContent('Nie można odtworzyć tego pliku.');
    expect(screen.getByRole('alert')).toBe(screen.getByTestId('media-embed-error-3'));
    // The tile itself stays: its name and the transcript toggle.
    expect(tile).toHaveTextContent('brak-pliku.ogg');
    expect(screen.getByTestId('media-transcript-toggle-3')).toBeInTheDocument();
  });

  it('starts over when the tile is given another file', () => {
    const { rerender } = render(
      <MediaEmbedTile index={0} kind="video" src="/vault/zepsuty.mp4" name="zepsuty.mp4" />,
    );
    fireEvent.error(screen.getByTestId('media-embed-player-0'));
    expect(screen.getByTestId('media-embed-0')).toHaveAttribute('data-state', 'error');
    rerender(<MediaEmbedTile index={0} kind="video" src="/vault/dobry.mp4" name="dobry.mp4" />);
    expect(screen.getByTestId('media-embed-0')).toHaveAttribute('data-state', 'loading');
    expect(screen.getByTestId('media-embed-player-0')).toHaveAttribute('src', '/vault/dobry.mp4');
  });

  it("makes no player in the app's WebView when it has no media backend (Linux without GStreamer plugins)", () => {
    inTauri(true);
    const canPlayType = webViewPlays({});
    const created = vi.spyOn(document, 'createElement');
    render(
      <div>
        <MediaEmbedTile index={0} kind="audio" src={ASSET_URL} name="nagranie.webm" />
        <MediaEmbedTile index={1} kind="video" src={ASSET_URL} name="film.mp4" />
      </div>,
    );
    for (const index of [0, 1]) {
      expect(screen.getByTestId(`media-embed-${index}`)).toHaveAttribute('data-state', 'unsupported');
      expect(screen.queryByTestId(`media-embed-player-${index}`)).toBeNull();
      expect(screen.getByTestId(`media-embed-error-${index}`)).toHaveTextContent(
        'Nie można odtworzyć tego pliku.',
      );
    }
    // Nothing that could load a file was made: no <video>, and no <audio> but the one asked.
    expect(document.querySelector('video')).toBeNull();
    expect(document.querySelectorAll('audio')).toHaveLength(0);
    expect(created.mock.calls.filter(([tag]) => tag === 'video')).toHaveLength(0);
    // Asked once for the whole page, both spellings of WAV.
    expect(canPlayType.mock.calls.map(([type]) => type)).toEqual(['audio/wav', 'audio/x-wav']);

    // Play (a timestamp of the note, a transcript line) does nothing and throws nothing.
    act(() => {
      window.dispatchEvent(new CustomEvent('brulion:media-seek', { detail: { seconds: 0, src: ASSET_URL } }));
    });
    expect(screen.getByTestId('media-embed-0')).toHaveAttribute('data-state', 'unsupported');
    // Another file changes nothing about the WebView.
    expect(canPlayEmbeddedMedia()).toBe(false);
  });

  it("makes the player in the app's WebView when it plays WAV", () => {
    inTauri(true);
    const canPlayType = webViewPlays({ 'audio/x-wav': 'maybe' });
    render(<MediaEmbedTile index={0} kind="video" src={ASSET_URL} name="film.mp4" />);
    expect(screen.getByTestId('media-embed-0')).toHaveAttribute('data-state', 'loading');
    expect(screen.getByTestId('media-embed-player-0')).toBeInTheDocument();
    expect(canPlayEmbeddedMedia()).toBe(true);
    // The answer is kept: the tile's own question and no more.
    expect(canPlayType).toHaveBeenCalledTimes(2);
  });

  it('does not ask outside the app: a browser always has a media backend', () => {
    const canPlayType = webViewPlays({});
    expect(canPlayEmbeddedMedia()).toBe(true);
    render(<MediaEmbedTile index={0} kind="audio" src="/vault/memo.mp3" name="memo.mp3" />);
    expect(screen.getByTestId('media-embed-player-0')).toBeInTheDocument();
    expect(canPlayType).not.toHaveBeenCalled();
  });

  it('treats a WebView whose question itself fails as one that plays', () => {
    inTauri(true);
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation(() => {
      throw new Error('not implemented');
    });
    expect(canPlayEmbeddedMedia()).toBe(true);
  });
});
