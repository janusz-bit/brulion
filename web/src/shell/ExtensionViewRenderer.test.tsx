import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ExtNodeDto, ExtPictureDto } from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { ExtensionViewRenderer } from './ExtensionViewRenderer';

// An extension view's `pictures` node (`brulion.ui.pictures`) and Settings → Editor → "Show
// pictures from the web": a picture from the internet is not fetched until the user allows it,
// since loading it tells its server the device's IP address.

const HOST = 'raw.githubusercontent.com';
const BASE = `https://${HOST}/yuhonas/free-exercise-db/main/exercises/Barbell_Squat/`;
const START = `${BASE}0.jpg`;
const END = `${BASE}1.jpg`;

function web(src: string, caption = '', alt = ''): ExtPictureDto {
  let host = '';
  try {
    host = new URL(src).host;
  } catch {
    host = '';
  }
  return { src, alt, caption, web: true, host };
}

function local(src: string, caption = '', alt = ''): ExtPictureDto {
  return { src, alt, caption, web: false, host: '' };
}

function pictures(items: ExtPictureDto[], label = ''): ExtNodeDto {
  return { type: 'pictures', label, items };
}

const handlers = {
  onAction: vi.fn(),
  onOpenView: vi.fn(),
  onRunCommand: vi.fn(),
  onOpenPage: vi.fn(),
};

function view(node: ExtNodeDto, activeViewId = 'exercise') {
  return (
    <ExtensionViewRenderer
      node={node}
      activeViewId={activeViewId}
      vaultPath="/home/jan/Brulion"
      {...handlers}
    />
  );
}

function setWebPicturesShown(shown: boolean, language: 'en' | 'pl' | 'de' = 'en') {
  useAppStore.setState({ language, settings: mockAppSettings({ webPicturesShown: shown }) });
}

/** Every `<img>` of the document, by its address. */
function imageSources(): string[] {
  return Array.from(document.querySelectorAll('img')).map((img) => img.getAttribute('src') ?? '');
}

/** The Tauri runtime's part a notebook picture needs: a file's `asset:` address. */
function installTauriAssets() {
  const convertFileSrc = vi.fn((path: string) => `asset://localhost/${encodeURIComponent(path)}`);
  window.__TAURI_INTERNALS__ = { convertFileSrc };
  return convertFileSrc;
}

describe('an extension view’s pictures and “Show pictures from the web”', () => {
  const initialState = useAppStore.getState();

  beforeEach(() => {
    useAppStore.setState({ language: 'en' });
  });

  afterEach(() => {
    delete window.__TAURI_INTERNALS__;
    useAppStore.setState(initialState, true);
    vi.clearAllMocks();
  });

  it('fetches nothing from the web while the setting is off, and names the host', () => {
    setWebPicturesShown(false);
    render(view(pictures([web(START, 'Start'), web(END, 'Koniec: żółw')], 'Zdjęcia ćwiczenia')));

    expect(imageSources()).toEqual([]);
    expect(document.body.innerHTML).not.toContain(START);
    expect(document.body.innerHTML).not.toContain(END);

    const waiting = screen.getAllByTestId('ext-picture-waiting');
    expect(waiting).toHaveLength(2);
    for (const box of waiting) {
      expect(box).toHaveTextContent(`Picture from ${HOST}`);
    }
    // What the extension said about them stays: the label above, a caption under each.
    expect(screen.getByText('Zdjęcia ćwiczenia')).toBeInTheDocument();
    expect(screen.getByText('Start')).toBeInTheDocument();
    expect(screen.getByText('Koniec: żółw')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Show the pictures' })).toBeInTheDocument();
  });

  it('shows them after “Show the pictures”, without a referrer', () => {
    setWebPicturesShown(false);
    render(view(pictures([web(START, 'Start', 'Przysiad: początek'), web(END, 'Koniec')])));
    expect(imageSources()).toEqual([]);

    fireEvent.click(screen.getByTestId('ext-pictures-show'));

    expect(imageSources()).toEqual([START, END]);
    const first = screen.getByAltText('Przysiad: początek');
    expect(first).toHaveAttribute('referrerpolicy', 'no-referrer');
    expect(screen.queryByTestId('ext-picture-waiting')).toBeNull();
    expect(screen.queryByTestId('ext-pictures-show')).toBeNull();
    expect(screen.queryByTestId('ext-pictures-web-off')).toBeNull();
  });

  it('shows them at once while the setting is on', () => {
    setWebPicturesShown(true);
    render(view(pictures([web(START), web(END)])));

    expect(imageSources()).toEqual([START, END]);
    expect(screen.queryByTestId('ext-pictures-show')).toBeNull();
    expect(screen.queryByTestId('ext-picture-waiting')).toBeNull();
  });

  it('waits while the settings are not known yet', () => {
    useAppStore.setState({ settings: null });
    render(view(pictures([web(START)])));

    expect(imageSources()).toEqual([]);
    expect(screen.getByTestId('ext-pictures-show')).toBeInTheDocument();
  });

  it('follows the setting when it is switched on later', () => {
    setWebPicturesShown(false);
    render(view(pictures([web(START)])));
    expect(imageSources()).toEqual([]);

    act(() => setWebPicturesShown(true));
    expect(imageSources()).toEqual([START]);
    expect(screen.queryByTestId('ext-pictures-show')).toBeNull();
  });

  it('loads the notebook’s pictures at once, whatever the setting', () => {
    const convertFileSrc = installTauriAssets();
    setWebPicturesShown(false);
    render(view(pictures([local('assets/żółw.jpg', 'Żółw błotny'), local('./Zdjęcia/gęś.png')])));

    const żółw = `asset://localhost/${encodeURIComponent('/home/jan/Brulion/assets/żółw.jpg')}`;
    const gęś = `asset://localhost/${encodeURIComponent('/home/jan/Brulion/Zdjęcia/gęś.png')}`;
    expect(imageSources()).toEqual([żółw, gęś]);
    expect(convertFileSrc).toHaveBeenCalledWith('/home/jan/Brulion/assets/żółw.jpg', 'asset');
    expect(screen.getByAltText('Żółw błotny')).toBeInTheDocument();
    // Nothing waits, so nothing is asked.
    expect(screen.queryByTestId('ext-pictures-show')).toBeNull();
    expect(screen.queryByTestId('ext-picture-waiting')).toBeNull();
  });

  it('keeps a notebook picture shown beside web pictures that wait', () => {
    installTauriAssets();
    setWebPicturesShown(false);
    render(view(pictures([local('assets/kot.jpg', 'Kot'), web(START, 'Start')])));

    const kot = `asset://localhost/${encodeURIComponent('/home/jan/Brulion/assets/kot.jpg')}`;
    expect(imageSources()).toEqual([kot]);
    expect(screen.getAllByTestId('ext-picture-waiting')).toHaveLength(1);

    fireEvent.click(screen.getByTestId('ext-pictures-show'));
    expect(imageSources()).toEqual([kot, START]);
  });

  it.each([
    ['javascript:alert(1)'],
    ['JavaScript:alert(1)'],
    [' javascript:alert(1)'],
    ['data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg"/>'],
    ['data:text/html,<script>alert(1)</script>'],
    ['blob:https://example.com/1'],
    ['file:///etc/passwd'],
    ['mailto:jan@example.com'],
    ['vbscript:msgbox(1)'],
    ['https://'],
  ])('refuses %s as a picture, named as from the web or not', (src) => {
    installTauriAssets();
    for (const shown of [false, true]) {
      setWebPicturesShown(shown);
      const { unmount } = render(
        view(
          pictures([
            { src, alt: 'zły', caption: 'zły podpis', web: true, host: 'example.com' },
            { src, alt: 'zły', caption: 'zły podpis', web: false, host: '' },
          ]),
        ),
      );
      expect(imageSources()).toEqual([]);
      expect(document.querySelector('figure')).toBeNull();
      expect(screen.queryByText('zły podpis')).toBeNull();
      expect(screen.queryByTestId('ext-picture-waiting')).toBeNull();
      expect(screen.queryByTestId('ext-pictures-show')).toBeNull();
      unmount();
    }
  });

  it('goes by the address, not by the node’s word for it', () => {
    installTauriAssets();
    setWebPicturesShown(false);
    // A tree that calls a web address a notebook file (`web: false`, no host) waits all the same,
    // and the host shown is the address's own, not the one the tree claims.
    render(
      view(
        pictures([
          local('http://tracker.example:8080/p.gif?n=żółw'),
          { src: START, alt: '', caption: '', web: true, host: 'przyjazny.example' },
        ]),
      ),
    );

    expect(imageSources()).toEqual([]);
    const waiting = screen.getAllByTestId('ext-picture-waiting');
    expect(waiting[0]).toHaveTextContent('Picture from tracker.example:8080');
    expect(waiting[1]).toHaveTextContent(`Picture from ${HOST}`);
    expect(document.body).not.toHaveTextContent('przyjazny.example');
  });

  it('allows only the hosts that were named: another host still waits', () => {
    setWebPicturesShown(false);
    const other = 'https://obrazki.example/łąka.png';
    render(
      view({
        type: 'stack',
        children: [pictures([web(START), web(END)]), pictures([web(other, 'Łąka')])],
      }),
    );
    expect(screen.getAllByTestId('ext-pictures-show')).toHaveLength(2);

    const [first, second] = screen.getAllByTestId('ext-pictures');
    fireEvent.click(within(first!).getByTestId('ext-pictures-show'));

    expect(imageSources()).toEqual([START, END]);
    expect(within(second!).getByTestId('ext-picture-waiting')).toHaveTextContent(
      'Picture from obrazki.example',
    );

    fireEvent.click(within(second!).getByTestId('ext-pictures-show'));
    expect(imageSources()).toEqual([START, END, new URL(other).toString()]);
  });

  it('asks once per view: its next tree shows that host’s pictures, another view asks', () => {
    setWebPicturesShown(false);
    const { rerender } = render(view(pictures([web(START)])));
    fireEvent.click(screen.getByTestId('ext-pictures-show'));
    expect(imageSources()).toEqual([START]);

    // The view drawn anew (another exercise): the same host, already allowed here.
    const deadlift = `https://${HOST}/yuhonas/free-exercise-db/main/exercises/Deadlift/0.jpg`;
    rerender(view(pictures([web(deadlift)])));
    expect(imageSources()).toEqual([deadlift]);
    expect(screen.queryByTestId('ext-pictures-show')).toBeNull();

    // Another view of the same renderer was never asked about.
    rerender(view(pictures([web(deadlift)]), 'catalog'));
    expect(imageSources()).toEqual([]);
    expect(screen.getByTestId('ext-pictures-show')).toBeInTheDocument();
  });

  it('says it in Polish', () => {
    setWebPicturesShown(false, 'pl');
    render(view(pictures([web('https://zdjęcia.example/gęś.jpg', 'Gęś zbożowa')])));

    expect(imageSources()).toEqual([]);
    expect(screen.getByTestId('ext-picture-waiting')).toHaveTextContent(
      'Obraz z xn--zdjcia-y4a.example',
    );
    expect(screen.getByText('Obrazy z sieci są wyłączone.')).toBeInTheDocument();
    expect(screen.getByText('Gęś zbożowa')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Pokaż obrazy' }));
    expect(imageSources()).toHaveLength(1);
  });

  it('says it in German', () => {
    setWebPicturesShown(false, 'de');
    render(view(pictures([web(START, 'Größe: mittel')])));

    expect(imageSources()).toEqual([]);
    expect(screen.getByTestId('ext-picture-waiting')).toHaveTextContent(`Bild von ${HOST}`);
    expect(screen.getByText('Bilder aus dem Web sind ausgeschaltet.')).toBeInTheDocument();
    expect(screen.getByText('Größe: mittel')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Bilder anzeigen' }));
    expect(imageSources()).toEqual([START]);
  });

  it('draws a tree whose pictures are not a list of pictures', () => {
    setWebPicturesShown(false);
    const broken = { type: 'pictures', label: 'Źle', items: [null, 7, { src: 12 }, START] };
    render(view(broken as unknown as ExtNodeDto));

    expect(screen.queryByTestId('render-error')).toBeNull();
    expect(imageSources()).toEqual([]);
    expect(screen.getByTestId('ext-picture-waiting')).toHaveTextContent(`Picture from ${HOST}`);
  });

  it('requires explicit consent for private-network hosts even when webPicturesShown is on', () => {
    setWebPicturesShown(true);
    const privateA = 'http://127.0.0.1:8080/a.png';
    const privateB = 'http://nas.local/b.png';
    const privateC = 'http://[::1]:8080/c.png';
    const privateD = 'http://192.168.1.50/d.png';

    render(
      view(
        pictures([
          web(START, 'Public'),
          web(privateA, 'Localhost'),
          web(privateB, 'NAS'),
          web(privateC, 'IPv6 loopback'),
          web(privateD, 'LAN'),
        ]),
      ),
    );

    // Only the public host renders immediately.
    expect(imageSources()).toEqual([START]);
    const waiting = screen.getAllByTestId('ext-picture-waiting');
    expect(waiting).toHaveLength(4);
    expect(waiting[0]).toHaveAttribute('data-private-host', 'true');
    expect(waiting[0]).toHaveTextContent('Picture from 127.0.0.1:8080 (private network)');
    expect(waiting[1]).toHaveTextContent('Picture from nas.local (private network)');
    expect(waiting[2]).toHaveTextContent('Picture from [::1]:8080 (private network)');
    expect(waiting[3]).toHaveTextContent('Picture from 192.168.1.50 (private network)');
    // The setting is on, so the banner must not claim web pictures are off.
    expect(screen.queryByText('Pictures from the web are off.')).toBeNull();

    fireEvent.click(screen.getByTestId('ext-pictures-show'));
    expect(imageSources()).toEqual([START, privateA, privateB, privateC, privateD]);
    expect(screen.queryByTestId('ext-picture-waiting')).toBeNull();

    // Turning webPicturesShown off hides the unconsented public host again while keeping consented hosts.
    act(() => setWebPicturesShown(false));
    expect(imageSources()).toEqual([privateA, privateB, privateC, privateD]);
    expect(screen.getAllByTestId('ext-picture-waiting')).toHaveLength(1);
    expect(screen.getByTestId('ext-picture-waiting')).toHaveTextContent(`Picture from ${HOST}`);
  });
});

describe('ExtensionViewRenderer — builtinSlot, isolation attributes, and fallbackOnError', () => {
  const initialState = useAppStore.getState();

  afterEach(() => {
    useAppStore.setState(initialState, true);
    vi.clearAllMocks();
  });

  it('renders builtinSlot via renderBuiltinSlot and emits data-plugin/data-plugin-gen/data-slot', () => {
    useAppStore.setState({ language: 'en' });
    render(
      <ExtensionViewRenderer
        node={{
          type: 'stack',
          children: [
            { type: 'text', text: 'Plugin banner', icon: '', tone: '', muted: false },
            { type: 'builtinSlot', slot: 'page.footer' } as unknown as ExtNodeDto,
          ],
        }}
        activeViewId="footer_wrap"
        pluginId="wasm:smoke"
        pluginGen={4}
        slotId="page.footer"
        wrapDepth={0}
        renderBuiltinSlot={(slot) => <span data-testid="embedded-builtin">Built-in {slot}</span>}
        {...handlers}
      />,
    );

    const root = screen.getByTestId('extension-view-renderer');
    expect(root).toHaveAttribute('data-plugin', 'wasm:smoke');
    expect(root).toHaveAttribute('data-plugin-gen', '4');
    expect(root).toHaveAttribute('data-slot', 'page.footer');
    expect(screen.getByTestId('ext-builtin-slot-page.footer')).toHaveAttribute(
      'data-builtin-slot',
      'page.footer',
    );
    expect(screen.getByTestId('embedded-builtin')).toHaveTextContent('Built-in page.footer');
  });

  it('renders custom fallback or localized unavailable notice when builtinSlot is standalone or exceeds MAX_WRAP_DEPTH', () => {
    useAppStore.setState({ language: 'pl' });
    const { rerender } = render(
      <ExtensionViewRenderer
        node={{ type: 'builtinSlot', slot: 'page.header' }}
        activeViewId="standalone"
        {...handlers}
      />,
    );
    expect(screen.getByTestId('ext-builtin-slot-page.header')).toHaveTextContent(
      'Wbudowany slot „page.header” jest tutaj niedostępny.',
    );

    rerender(
      <ExtensionViewRenderer
        node={{ type: 'builtinSlot', slot: 'page.header', fallback: 'Własny tekst zastępczy' }}
        activeViewId="standalone"
        wrapDepth={4}
        renderBuiltinSlot={() => <span data-testid="should-not-render">Blocked</span>}
        {...handlers}
      />,
    );
    expect(screen.queryByTestId('should-not-render')).toBeNull();
    expect(screen.getByTestId('ext-builtin-slot-page.header')).toHaveTextContent(
      'Własny tekst zastępczy',
    );
  });

  it('renders fallbackOnError when renderBuiltinSlot throws during render', () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    try {
      render(
        <ExtensionViewRenderer
          node={{ type: 'builtinSlot', slot: 'page.footer' }}
          activeViewId="throwing"
          pluginId="wasm:bad"
          slotId="page.footer"
          renderBuiltinSlot={() => {
            throw new Error('boom inside slot');
          }}
          fallbackOnError={<div data-testid="recovered-builtin">Recovered Built-in</div>}
          {...handlers}
        />,
      );
      expect(screen.getByTestId('recovered-builtin')).toBeInTheDocument();
      expect(screen.queryByTestId('render-error')).toBeNull();
    } finally {
      errSpy.mockRestore();
    }
  });
});
