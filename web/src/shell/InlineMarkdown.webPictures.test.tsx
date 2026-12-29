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
