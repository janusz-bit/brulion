import { act, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { ImageLightbox } from '@/shell/OfmBlocks';
import {
  ImageEmbed,
  MediaEmbedTile,
  canPlayEmbeddedMedia,
  embeddedMediaKind,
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

describe('embeddedMediaKind: a sound or a video, by the file\'s name', () => {
  it.each([
    ['Wykład.MP3', 'audio'],
    ['assets/notatka-głosowa.m4a', 'audio'],
    ['szum.wav', 'audio'],
    ['ptaki.ogg', 'audio'],
    ['żaba.opus', 'audio'],
    ['koncert.flac', 'audio'],
    ['stare.3gp', 'audio'],
    ['film.mp4', 'video'],
    ['assets/klip-żółw.webm', 'video'],
    ['ZAĆMIENIE.WEBM', 'video'],
    ['spacer.mov', 'video'],
    ['łąka.mkv', 'video'],
    ['klip.ogv', 'video'],
    ['klip.m4v', 'video'],
    // The names the app's own recorders give a voice note: a sound from the start.
    ['recording-2026-12-14T09-05-00.webm', 'audio'],
    ['assets/Recording-2026-12-14T09-05-00.webm', 'audio'],
    ['Dziennik\\recording-2026-12-14T09-05-00 2.webm', 'audio'],
    // Anything else named alike is a video like every other `.webm`.
    ['recording-of-a-żółw.webm', 'video'],
    ['screen-recording-2026-12-14T09-05-00.webm', 'video'],
    ['recording-2026-12-14T09-05-00.webm/klip.webm', 'video'],
    ['notatka.md', null],
    ['zdjęcie.webp', null],
    ['webm', null],
    ['', null],
  ])('%s → %s', (path, kind) => {
    expect(embeddedMediaKind(path)).toBe(kind);
  });
});

describe('MediaEmbedTile: a .webm is a video, and a sound once it turns out to have no picture', () => {
  const WEBM_URL = '/vault/assets/wyk%C5%82ad-%C5%BC%C3%B3%C5%82wie.webm';

  /** What the player found in the file: jsdom itself knows no picture. */
  function pictureIs(player: HTMLElement, width: number, height: number) {
    Object.defineProperty(player, 'videoWidth', { value: width, configurable: true });
    Object.defineProperty(player, 'videoHeight', { value: height, configurable: true });
  }

  beforeEach(() => {
    resetEmbeddedMediaSupport();
    inTauri(false);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    resetEmbeddedMediaSupport();
    inTauri(false);
  });

  it('stays a <video> when the file has a picture', () => {
    render(
      <MediaEmbedTile index={0} kind="video" soundWithoutPicture src={WEBM_URL} name="wykład-żółwie.webm" />,
    );
    const tile = screen.getByTestId('media-embed-0');
    const player = screen.getByTestId('media-embed-player-0');
    expect(player.tagName).toBe('VIDEO');
    expect(tile).toHaveAttribute('data-kind', 'video');
    expect(tile).toHaveAccessibleName('Wideo: wykład-żółwie.webm');

    pictureIs(player, 64, 64);
    Object.defineProperty(player, 'duration', { value: 1, configurable: true });
    fireEvent.loadedMetadata(player);
    expect(screen.getByTestId('media-embed-player-0')).toBe(player);
    expect(tile).toHaveAttribute('data-kind', 'video');
    expect(tile).toHaveAttribute('data-state', 'ready');
    expect(document.querySelector('audio')).toBeNull();
  });

  it('becomes a sound, in an <audio>, when the file has no picture', () => {
    render(
      <MediaEmbedTile index={0} kind="video" soundWithoutPicture src={WEBM_URL} name="wykład-żółwie.webm" />,
    );
    const tile = screen.getByTestId('media-embed-0');
    const video = screen.getByTestId('media-embed-player-0');
    expect(video.tagName).toBe('VIDEO');

    pictureIs(video, 0, 0);
    fireEvent.loadedMetadata(video);
    const audio = screen.getByTestId('media-embed-player-0');
    expect(audio.tagName).toBe('AUDIO');
    expect(audio).toHaveAttribute('src', WEBM_URL);
    expect(document.querySelector('video')).toBeNull();
    expect(tile).toHaveAttribute('data-kind', 'audio');
    expect(tile).toHaveAccessibleName('Dźwięk: wykład-żółwie.webm');
    // The sound player reads the file itself.
    expect(tile).toHaveAttribute('data-state', 'loading');
    Object.defineProperty(audio, 'duration', { value: 65, configurable: true });
    fireEvent.loadedMetadata(audio);
    expect(tile).toHaveAttribute('data-state', 'ready');
    expect(tile).toHaveTextContent('01:05');
    expect(screen.getByTestId('media-embed-player-0')).toBe(audio);
  });

  it('keeps a moment asked for before the picture was known: the sound player goes there and plays', () => {
    const play = vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
    render(
      <MediaEmbedTile index={0} kind="video" soundWithoutPicture src={WEBM_URL} name="wykład-żółwie.webm" />,
    );
    const video = screen.getByTestId('media-embed-player-0') as HTMLVideoElement;
    act(() => {
      window.dispatchEvent(
        new CustomEvent('brulion:media-seek', { detail: { seconds: 83, src: WEBM_URL } }),
      );
    });
    expect(play).toHaveBeenCalledTimes(1);
    // (A player asked to play is no longer paused; jsdom's never plays.)
    Object.defineProperty(video, 'currentTime', { value: 83, configurable: true });
    Object.defineProperty(video, 'paused', { value: false, configurable: true });
    pictureIs(video, 0, 0);
    fireEvent.loadedMetadata(video);

    const audio = screen.getByTestId('media-embed-player-0') as HTMLAudioElement;
    expect(audio.tagName).toBe('AUDIO');
    expect(play).toHaveBeenCalledTimes(1);
    fireEvent.loadedMetadata(audio);
    expect(audio.currentTime).toBe(83);
    expect(play).toHaveBeenCalledTimes(2);
    expect(play.mock.contexts[1]).toBe(audio);
  });

  it('asks only where told to: another video without a known picture stays a <video>', () => {
    render(<MediaEmbedTile index={0} kind="video" src="/vault/film.mp4" name="film.mp4" />);
    const player = screen.getByTestId('media-embed-player-0');
    pictureIs(player, 0, 0);
    fireEvent.loadedMetadata(player);
    expect(screen.getByTestId('media-embed-player-0')).toBe(player);
    expect(screen.getByTestId('media-embed-0')).toHaveAttribute('data-kind', 'video');
  });

  it('starts over as a video when the tile is given another file', () => {
    const { rerender } = render(
      <MediaEmbedTile index={0} kind="video" soundWithoutPicture src={WEBM_URL} name="wykład-żółwie.webm" />,
    );
    fireEvent.loadedMetadata(screen.getByTestId('media-embed-player-0'));
    expect(screen.getByTestId('media-embed-player-0').tagName).toBe('AUDIO');
    rerender(
      <MediaEmbedTile index={0} kind="video" soundWithoutPicture src="/vault/klip.webm" name="klip.webm" />,
    );
    expect(screen.getByTestId('media-embed-player-0').tagName).toBe('VIDEO');
    expect(screen.getByTestId('media-embed-0')).toHaveAttribute('data-kind', 'video');
  });

  it("makes no player for a .webm in the app's WebView without a media backend", () => {
    inTauri(true);
    webViewPlays({});
    render(
      <MediaEmbedTile index={0} kind="video" soundWithoutPicture src={WEBM_URL} name="wykład-żółwie.webm" />,
    );
    expect(screen.getByTestId('media-embed-0')).toHaveAttribute('data-state', 'unsupported');
    expect(document.querySelector('audio, video')).toBeNull();
    expect(screen.getByTestId('media-embed-error-0')).toHaveTextContent('Nie można odtworzyć tego pliku.');
  });
});

describe('ImageEmbed: a picture whose address changes after a failed load', () => {
  it('drops the error as soon as it is given another address, without being remounted', () => {
    const bad = 'asset://localhost/%2Fvault%2Fzdj%C4%99cie-%C5%BC%C3%B3%C5%82w.png';
    const good = 'asset://localhost/vault/assets/zdjęcie-żółw.png';
    const { rerender } = render(<ImageEmbed index={0} src={bad} alt="zdjęcie-żółw" />);
    const figure = screen.getByTestId('image-embed-0');
    const first = figure.querySelector('img');
    expect(first).not.toBeNull();
    fireEvent.error(first as HTMLImageElement);
    expect(screen.getByRole('alert').textContent).toMatch(
      /Nie udało się wczytać obrazu|Image could not be loaded/,
    );
    expect(figure.querySelector('img')).toBeNull();

    rerender(<ImageEmbed index={0} src={good} alt="zdjęcie-żółw" />);
    // The same figure (not a new mount) shows the picture at its new address at once.
    expect(screen.getByTestId('image-embed-0')).toBe(figure);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(figure.querySelector('img')?.getAttribute('src')).toBe(good);

    // A real failure of the new address is still shown.
    fireEvent.error(figure.querySelector('img') as HTMLImageElement);
    expect(screen.getByRole('alert')).not.toBeNull();
  });
});

describe('ImageEmbed: copy, save and reveal actions for notebook images', () => {
  afterEach(() => {
    inTauri(false);
    vi.restoreAllMocks();
  });

  it('exposes data-vault-path and notebook image action buttons on vault images, and invokes vault_copy_image on desktop Tauri', async () => {
    const invoke = vi.fn().mockResolvedValue({ ok: true, status: 'copied' });
    (window as unknown as { __TAURI_INTERNALS__?: { invoke: unknown } }).__TAURI_INTERNALS__ = {
      invoke,
    };
    const { useAppStore } = await import('@/store/appStore');
    useAppStore.setState({ platform: 'linux' });

    const onOpenLightbox = vi.fn();
    render(
      <ImageEmbed
        index={0}
        src="asset://localhost/vault/assets/zdj.png"
        alt="zdjęcie-żółw.png"
        vaultPath="assets/zdjęcie-żółw.png"
        onOpenLightbox={onOpenLightbox}
      />,
    );

    const img = screen.getByRole('img', { name: 'zdjęcie-żółw.png' });
    expect(img).toHaveAttribute('data-vault-path', 'assets/zdjęcie-żółw.png');

    fireEvent.click(img);
    expect(onOpenLightbox).toHaveBeenCalledWith(
      'asset://localhost/vault/assets/zdj.png',
      'zdjęcie-żółw.png',
      'assets/zdjęcie-żółw.png',
    );

    expect(screen.getByTestId('image-copy-0')).toBeInTheDocument();
    expect(screen.getByTestId('image-save-0')).toBeInTheDocument();
    expect(screen.getByTestId('image-reveal-0')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('image-copy-0'));
    await act(async () => {
      await Promise.resolve();
    });
    expect(invoke).toHaveBeenCalledWith(
      'vault_copy_image',
      { relPath: 'assets/zdjęcie-żółw.png' },
      undefined,
    );

    useAppStore.setState({ platform: 'web' });
  });

  it('keeps web image toolbar focused on web URL actions', () => {
    render(
      <ImageEmbed
        index={1}
        src="https://example.org/pic.png"
        alt="Web pic"
        isWebImage
      />,
    );
    expect(screen.queryByTestId('image-copy-1')).toBeNull();
    expect(screen.getByTestId('image-copy-url-1')).toBeInTheDocument();
  });
});

describe('ImageEmbed: keyboard focus & clickable toolbar toggle without pure :hover', () => {
  it('reveals image-toolbar via image-toolbar-toggle without opening lightbox and closes via Escape or outside click', async () => {
    const { getQaCoverageSnapshot, resetQaCoverage } = await import('@/shell/qaCoverage');
    resetQaCoverage();
    const onOpenLightbox = vi.fn();

    render(
      <div>
        <button type="button" data-testid="outside-target">
          Zewnętrzny przycisk ąćęłńóśźż
        </button>
        <ImageEmbed
          index={0}
          src="asset://localhost/vault/assets/wykres-żółw.png"
          alt="Wykres żółw ąćęłńóśźż"
          vaultPath="assets/wykres-żółw.png"
          onOpenLightbox={onOpenLightbox}
        />
      </div>,
    );

    const figure = screen.getByTestId('image-embed-0');
    const toggle = screen.getByTestId('image-toolbar-toggle-0');
    const toolbar = screen.getByTestId('image-toolbar-0');

    expect(figure).toHaveAttribute('tabindex', '0');
    expect(figure).toHaveAttribute('data-bar-open', 'false');
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(toggle).toHaveAttribute('aria-controls', 'image-toolbar-0');
    expect(toolbar).toHaveAttribute('id', 'image-toolbar-0');

    // Clicking the toggle opens the toolbar without launching the fullscreen lightbox.
    fireEvent.click(toggle);
    expect(figure).toHaveAttribute('data-bar-open', 'true');
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(onOpenLightbox).not.toHaveBeenCalled();
    expect(getQaCoverageSnapshot().menus).toContain('image-embed-toolbar');

    // Pressing Escape dismisses the toolbar and drops focus inside the figure.
    toggle.focus();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(figure).toHaveAttribute('data-bar-open', 'false');
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(figure.contains(document.activeElement)).toBe(false);

    // Keyboard Enter / Space on the focused figure toggles the toolbar.
    figure.focus();
    fireEvent.keyDown(figure, { key: 'Enter' });
    expect(figure).toHaveAttribute('data-bar-open', 'true');

    // Clicking outside the figure closes the toolbar cleanly.
    fireEvent.mouseDown(screen.getByTestId('outside-target'));
    expect(figure).toHaveAttribute('data-bar-open', 'false');
  });

  it('keeps image-toolbar-toggle reachable on desktop while hiding it on mobile to avoid covering images', async () => {
    const { readStylesheet } = await import('@/test/stylesheets');
    const css = readStylesheet('rich-blocks-views.css');
    expect(css).toContain('.met-img__bar-toggle');
    expect(css).toMatch(/\.met-img__bar-toggle\s*\{[^}]*opacity:\s*0\.[5-9]/);
    expect(css).toMatch(/:root\[data-mobile-shell='true'\]\s+\.met-img__bar-toggle\s*\{[^}]*display:\s*none/);
    expect(css).toMatch(
      /:root\[data-mobile-shell='true'\]\s+\.met-img\[data-bar-open='true'\]\s+\.met-img__bar\s*\{[^}]*pointer-events:\s*auto/,
    );
  });
});

describe('ImageEmbed: the viewer opened from the toolbar closes with one Escape', () => {
  function Harness() {
    const [open, setOpen] = useState(false);
    return (
      <div>
        <ImageEmbed
          index={0}
          src="asset://localhost/vault/assets/wykres-żółw.png"
          alt="Wykres żółw ąćęłńóśźż"
          vaultPath="assets/wykres-żółw.png"
          onOpenLightbox={() => setOpen(true)}
        />
        {open ? (
          <ImageLightbox
            images={[{ src: 'asset://localhost/vault/assets/wykres-żółw.png', alt: 'Wykres' }]}
            initialIndex={0}
            onClose={() => setOpen(false)}
          />
        ) : null}
      </div>
    );
  }

  it('closes the toolbar when the viewer opens, so the first Escape reaches the viewer', () => {
    render(<Harness />);
    const figure = screen.getByTestId('image-embed-0');
    fireEvent.click(screen.getByTestId('image-toolbar-toggle-0'));
    expect(figure).toHaveAttribute('data-bar-open', 'true');

    fireEvent.click(screen.getByTestId('image-open-0'));
    expect(screen.getByTestId('ofm-image-lightbox')).toBeInTheDocument();
    expect(figure).toHaveAttribute('data-bar-open', 'false');
    expect(screen.getByTestId('image-toolbar-toggle-0')).toHaveAttribute('aria-expanded', 'false');

    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });
    expect(screen.queryByTestId('ofm-image-lightbox')).toBeNull();
  });

  it('closes the toolbar when a click on the picture opens the viewer', () => {
    render(<Harness />);
    const figure = screen.getByTestId('image-embed-0');
    fireEvent.click(screen.getByTestId('image-toolbar-toggle-0'));
    expect(figure).toHaveAttribute('data-bar-open', 'true');

    fireEvent.click(figure.querySelector('img')!);
    expect(screen.getByTestId('ofm-image-lightbox')).toBeInTheDocument();
    expect(figure).toHaveAttribute('data-bar-open', 'false');
  });

  it('still lets Escape close the open toolbar when no viewer is open', () => {
    render(<Harness />);
    const figure = screen.getByTestId('image-embed-0');
    fireEvent.click(screen.getByTestId('image-toolbar-toggle-0'));
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(figure).toHaveAttribute('data-bar-open', 'false');
    expect(screen.queryByTestId('ofm-image-lightbox')).toBeNull();
  });
});

describe('MediaEmbedTile: remote http(s) consent and private-host gate', () => {
  const initialState = useAppStore.getState();

  afterEach(() => {
    useAppStore.setState(initialState, true);
  });

  it('gates remote audio/video when webPicturesShown is off and asks again when src changes', () => {
    useAppStore.setState({ language: 'en', settings: mockAppSettings({ webPicturesShown: false }) });
    const first = 'https://example.org/one.mp3';
    const second = 'https://example.org/two.mp3';
    const { container, rerender } = render(
      <MediaEmbedTile index={0} kind="audio" src={first} name="one.mp3" />,
    );

    expect(container.querySelector('audio')).toBeNull();
    expect(screen.getByTestId('web-media-gate')).toHaveTextContent('Audio from example.org');
    expect(container.querySelector('.met-media')).not.toHaveAttribute('data-media-src');

    fireEvent.click(screen.getByTestId('web-media-show'));
    expect(container.querySelector('audio')).toHaveAttribute('src', first);
    expect(container.querySelector('.met-media')).toHaveAttribute('data-media-src', first);

    rerender(<MediaEmbedTile index={0} kind="audio" src={second} name="two.mp3" />);
    expect(container.querySelector('audio')).toBeNull();
    expect(screen.getByTestId('web-media-gate')).toBeInTheDocument();
  });

  it('gates private-network remote video even when webPicturesShown is on', () => {
    useAppStore.setState({ language: 'en', settings: mockAppSettings({ webPicturesShown: true }) });
    const url = 'http://192.168.1.5:8080/klip-żółw.mp4';
    const { container } = render(
      <MediaEmbedTile index={0} kind="video" src={url} name="klip-żółw.mp4" />,
    );

    expect(container.querySelector('video')).toBeNull();
    const gate = screen.getByTestId('web-media-gate');
    expect(gate).toHaveAttribute('data-private-host', 'true');
    expect(gate).toHaveTextContent('Video from 192.168.1.5:8080 (private network)');

    fireEvent.click(screen.getByTestId('web-media-show'));
    expect(container.querySelector('video')).toHaveAttribute('src', url);
  });
});
