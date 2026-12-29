import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { InlineMarkdown } from './InlineMarkdown';

function setWebPicturesShown(shown: boolean, language: 'en' | 'pl' | 'de' = 'en') {
  useAppStore.setState({ language, settings: mockAppSettings({ webPicturesShown: shown }) });
}

function imageSources(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll('img')).map((img) => img.getAttribute('src') ?? '');
}

describe('InlineMarkdown web pictures gate', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({ language: 'en', settings: mockAppSettings({ webPicturesShown: false }) });
  });

  afterEach(() => {
    useAppStore.setState(initialState, true);
    vi.restoreAllMocks();
  });

  it('fetches nothing for ![]() and ![[]] while webPicturesShown is off, and shows each only after clicking Show', () => {
    const firstUrl = 'https://images.example.org/cat-secret-token.jpg';
    const secondUrl = 'https://cdn.example.net/dog-secret-token.png';
    const onParentClick = vi.fn();

    const { container } = render(
      <div role="presentation" onClick={onParentClick}>
        <InlineMarkdown text={`First: ![Cat](${firstUrl}) Second: ![[${secondUrl}]]`} />
      </div>,
    );

    expect(imageSources(container)).toEqual([]);
    expect(container.innerHTML).not.toContain(firstUrl);
    expect(container.innerHTML).not.toContain(secondUrl);

    const gates = screen.getAllByTestId('web-image-gate');
    expect(gates).toHaveLength(2);
    expect(gates[0]).toHaveTextContent('Picture from images.example.org');
    expect(gates[1]).toHaveTextContent('Picture from cdn.example.net');

    const showButtons = screen.getAllByTestId('web-image-show');
    expect(showButtons).toHaveLength(2);
    fireEvent.click(showButtons[0]!);

    expect(onParentClick).not.toHaveBeenCalled();
    expect(imageSources(container)).toEqual([firstUrl]);
    const loadedImg = container.querySelector('img');
    expect(loadedImg).toHaveAttribute('referrerpolicy', 'no-referrer');
    expect(screen.getAllByTestId('web-image-gate')).toHaveLength(1);
    expect(container.innerHTML).not.toContain(secondUrl);

    fireEvent.click(screen.getByTestId('web-image-show'));
    expect(imageSources(container)).toEqual([firstUrl, secondUrl]);
    expect(screen.queryByTestId('web-image-gate')).toBeNull();
  });

  it('waits for Show while settings have not loaded yet', () => {
    useAppStore.setState({ settings: null });
    const url = 'https://example.org/wait.png';
    const { container } = render(<InlineMarkdown text={`![Wait](${url})`} />);

    expect(imageSources(container)).toEqual([]);
    expect(screen.getByTestId('web-image-gate')).toHaveTextContent('Picture from example.org');
  });

  it('renders public web pictures immediately when webPicturesShown is on, and hides them again when turned off', () => {
    setWebPicturesShown(true);
    const mdUrl = 'https://example.org/public-md.png';
    const wikiUrl = 'https://example.org/public-wiki.jpg';
    const { container } = render(
      <InlineMarkdown text={`![Public](${mdUrl}) ![[${wikiUrl}]]`} />,
    );

    expect(imageSources(container)).toEqual([mdUrl, wikiUrl]);
    expect(screen.queryByTestId('web-image-gate')).toBeNull();
    for (const img of Array.from(container.querySelectorAll('img'))) {
      expect(img).toHaveAttribute('referrerpolicy', 'no-referrer');
    }

    act(() => setWebPicturesShown(false));
    expect(imageSources(container)).toEqual([]);
    expect(screen.getAllByTestId('web-image-gate')).toHaveLength(2);
  });

  it.each([
    'http://localhost:8080/a.png',
    'http://sub.localhost/a.png',
    'http://localhost./a.png',
    'http://127.0.0.1/a.png',
    'http://0.0.0.0/a.png',
    'http://10.0.0.5/a.png',
    'http://100.64.0.1/a.png',
    'http://172.16.0.1/a.png',
    'http://192.168.1.50/a.png',
    'http://169.254.1.1/a.png',
    'http://[::1]:8080/a.png',
    'http://[::]/a.png',
    'http://[::ffff:127.0.0.1]/a.png',
    'http://[::ffff:192.168.1.5]/a.png',
    'http://[fd00::1]/a.png',
    'http://[fe80::1]/a.png',
    'http://[fec0::1]/a.png',
    'http://nas/shot.jpg',
    'http://cam.local/shot.jpg',
    'http://server.lan/a.png',
    'http://printer.home.arpa/a.png',
    'http://api.internal/a.png',
    'http://router.fritz.box/a.png',
    'http://0x7f000001/a.png',
    'http://2130706433/a.png',
    'http://127.1/a.png',
  ])('waits for Show on private-network URL %s even when webPicturesShown is on', (url) => {
    setWebPicturesShown(true);
    const { container } = render(<InlineMarkdown text={`![Private](${url})`} />);

    expect(imageSources(container)).toEqual([]);
    const gate = screen.getByTestId('web-image-gate');
    expect(gate).toHaveAttribute('data-private-host', 'true');
    expect(gate).toHaveTextContent('(private network)');

    fireEvent.click(screen.getByTestId('web-image-show'));
    expect(imageSources(container)).toEqual([url]);
    expect(screen.queryByTestId('web-image-gate')).toBeNull();
  });

  it('asks again when an allowed picture URL changes to a different address', () => {
    const first = 'https://example.org/one.png';
    const second = 'https://example.org/two.png';
    const { container, rerender } = render(<InlineMarkdown text={`![One](${first})`} />);

    fireEvent.click(screen.getByTestId('web-image-show'));
    expect(imageSources(container)).toEqual([first]);

    rerender(<InlineMarkdown text={`![Two](${second})`} />);
    expect(imageSources(container)).toEqual([]);
    expect(screen.getByTestId('web-image-gate')).toBeInTheDocument();
  });

  it('keeps local notebook images shown immediately while webPicturesShown is off', () => {
    const { container } = render(
      <InlineMarkdown
        text="![[local.png]] ![Asset](assets/other.jpg)"
        resolveAssetUrl={(target) => `/vault/${target}`}
      />,
    );

    expect(imageSources(container)).toEqual(['/vault/local.png', '/vault/assets/other.jpg']);
    expect(screen.queryByTestId('web-image-gate')).toBeNull();
  });

  it('refuses non-http(s) image destinations such as mailto:, ftp:, and data:', () => {
    const { container } = render(
      <InlineMarkdown text="![mail](mailto:a@example.com) ![ftp](ftp://example.com/a.png) ![data](data:image/png;base64,AAAA)" />,
    );

    expect(imageSources(container)).toEqual([]);
    expect(screen.queryByTestId('web-image-gate')).toBeNull();
  });
});

describe('InlineMarkdown remote audio/video gate', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({ language: 'en', settings: mockAppSettings({ webPicturesShown: false }) });
  });

  afterEach(() => {
    useAppStore.setState(initialState, true);
    vi.restoreAllMocks();
  });

  it('mounts no <audio> or <video> for remote URLs while webPicturesShown is off or null, and loads after Show', () => {
    const audioUrl = 'https://example.org/nagranie-żółw.mp3?token=SECRET_A';
    const videoUrl = 'https://cdn.example.net/demo-ąćęłńóśźż.mp4?token=SECRET_V';
    const mdAudioUrl = 'https://example.org/clip.mp3?token=SECRET_M';

    useAppStore.setState({ settings: null });
    const { container } = render(
      <InlineMarkdown
        text={`![[${audioUrl}|Nagranie żółw]] ![[${videoUrl}]] ![](${mdAudioUrl})`}
      />,
    );

    expect(container.querySelectorAll('audio, video, img')).toHaveLength(0);
    expect(container.innerHTML).not.toContain('SECRET_A');
    expect(container.innerHTML).not.toContain('SECRET_V');
    expect(container.innerHTML).not.toContain('SECRET_M');

    const gates = screen.getAllByTestId('web-media-gate');
    expect(gates).toHaveLength(3);
    expect(gates[0]).toHaveTextContent('Audio from example.org');
    expect(gates[1]).toHaveTextContent('Video from cdn.example.net');
    expect(gates[2]).toHaveTextContent('Audio from example.org');
    // Polish caption / filename preserved.
    expect(container.textContent).toContain('Nagranie żółw');
    expect(container.textContent).toContain('demo-ąćęłńóśźż.mp4');

    const buttons = screen.getAllByTestId('web-media-show');
    fireEvent.click(buttons[0]!);
    expect(container.querySelectorAll('audio')).toHaveLength(1);
    expect(container.querySelector('audio')).toHaveAttribute('src', audioUrl);
    expect(container.querySelectorAll('video')).toHaveLength(0);
    expect(screen.getAllByTestId('web-media-gate')).toHaveLength(2);

    fireEvent.click(screen.getAllByTestId('web-media-show')[0]!);
    expect(container.querySelector('video')).toHaveAttribute('src', videoUrl);

    fireEvent.click(screen.getByTestId('web-media-show'));
    expect(container.querySelectorAll('audio')).toHaveLength(2);
    expect(container.querySelectorAll('audio')[1]).toHaveAttribute('src', mdAudioUrl);
  });

  it('waits for Show on private-network remote audio/video even when webPicturesShown is on', () => {
    setWebPicturesShown(true);
    const localAudio = 'http://localhost:8080/a.mp3';
    const lanVideo = 'http://192.168.1.5/v.mp4';
    const nasMdAudio = 'http://nas.local/c.mp3';

    const { container } = render(
      <InlineMarkdown text={`![[${localAudio}]] ![[${lanVideo}]] ![](${nasMdAudio})`} />,
    );

    expect(container.querySelectorAll('audio, video, img')).toHaveLength(0);
    const gates = screen.getAllByTestId('web-media-gate');
    expect(gates).toHaveLength(3);
    for (const gate of gates) {
      expect(gate).toHaveAttribute('data-private-host', 'true');
      expect(gate).toHaveTextContent('(private network)');
    }

    fireEvent.click(screen.getAllByTestId('web-media-show')[0]!);
    expect(container.querySelector('audio')).toHaveAttribute('src', localAudio);
    expect(screen.getAllByTestId('web-media-gate')).toHaveLength(2);
  });

  it('renders public remote audio/video when webPicturesShown is on and gates again when turned off', () => {
    setWebPicturesShown(true);
    const audioUrl = 'https://example.org/a.mp3';
    const { container } = render(<InlineMarkdown text={`![[${audioUrl}]]`} />);

    expect(container.querySelector('audio')).toHaveAttribute('src', audioUrl);
    expect(screen.queryByTestId('web-media-gate')).toBeNull();

    act(() => setWebPicturesShown(false));
    expect(container.querySelectorAll('audio')).toHaveLength(0);
    expect(screen.getByTestId('web-media-gate')).toBeInTheDocument();
  });

  it('keeps local vault audio/video rendered directly while webPicturesShown is off', () => {
    setWebPicturesShown(false);
    const { container } = render(
      <InlineMarkdown
        text="![[nagranie-żółw.mp3]] ![[film.mp4]]"
        resolveAssetUrl={(target) => `/vault/${target}`}
      />,
    );

    expect(container.querySelector('audio')).toHaveAttribute('src', '/vault/nagranie-żółw.mp3');
    expect(container.querySelector('video')).toHaveAttribute('src', '/vault/film.mp4');
    expect(screen.queryByTestId('web-media-gate')).toBeNull();
  });

  it('refuses non-http(s) remote audio/video schemes cleanly', () => {
    setWebPicturesShown(true);
    const { container } = render(
      <InlineMarkdown
        text="![[ftp://example.org/a.mp3]] ![[mailto:a@example.com/a.mp3]] ![[javascript:alert(1)//a.mp4]] ![[file:///etc/a.mp3]]"
        resolveAssetUrl={(target) => `/vault/${target}`}
      />,
    );

    expect(container.querySelectorAll('audio, video')).toHaveLength(0);
    expect(screen.queryByTestId('web-media-gate')).toBeNull();
  });
});
