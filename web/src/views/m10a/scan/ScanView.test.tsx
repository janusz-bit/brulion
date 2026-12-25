import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PlatformKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ScanView } from './ScanView';

// The desktop shell's part, for the tests of page previews; off unless a test turns it on.
const shell = vi.hoisted(() => ({
  tauri: false,
  detect: vi.fn(),
  process: vi.fn(),
  save: vi.fn(),
}));
vi.mock('@/rpc', async (original) => ({
  ...(await original<typeof import('@/rpc')>()),
  isTauriRuntime: () => shell.tauri,
  docscanDetectCorners: shell.detect,
  docscanProcessPage: shell.process,
  docscanSavePagesPdf: shell.save,
}));

// The scanner must never leave a camera track running once its request was superseded:
// closing the view, unmounting it, leaving capture mode or switching cameras while
// `enumerateDevices()` / `getUserMedia()` is still pending.

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

interface FakeStream {
  stream: MediaStream;
  stops: ReturnType<typeof vi.fn>[];
  label: string;
}

function fakeStream(label: string, trackCount = 2): FakeStream {
  const stops: ReturnType<typeof vi.fn>[] = [];
  const tracks = Array.from({ length: trackCount }, (_, i) => {
    const stop = vi.fn();
    stops.push(stop);
    return {
      kind: i === 0 ? 'video' : 'audio',
      label: `${label}-${i}`,
      stop,
      getCapabilities: () => ({}),
      applyConstraints: vi.fn(async () => {}),
    } as unknown as MediaStreamTrack;
  });
  const stream = {
    id: label,
    getTracks: () => tracks,
    getVideoTracks: () => tracks.filter((t) => t.kind === 'video'),
  } as unknown as MediaStream;
  return { stream, stops, label };
}

function device(kind: MediaDeviceKind, id: string): MediaDeviceInfo {
  return { kind, deviceId: id, groupId: 'g', label: id, toJSON: () => ({}) } as MediaDeviceInfo;
}

const TWO_CAMERAS = [device('videoinput', 'back'), device('videoinput', 'front'), device('audioinput', 'mic')];

let enumerateDevices: ReturnType<typeof vi.fn>;
let getUserMedia: ReturnType<typeof vi.fn>;
let gumQueue: Deferred<MediaStream>[];
let enumQueue: Deferred<MediaDeviceInfo[]>[];
const originalMediaDevices = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices');
const originalPlay = HTMLMediaElement.prototype.play;

/** Queue `getUserMedia()` answers; each call takes the next deferred (or creates one). */
function nextGum(): Deferred<MediaStream> {
  const d = deferred<MediaStream>();
  gumQueue.push(d);
  return d;
}

async function flush() {
  await act(async () => {
    for (let i = 0; i < 10; i += 1) await Promise.resolve();
  });
}

function allStopped(s: FakeStream) {
  return s.stops.every((stop) => stop.mock.calls.length > 0);
}

function noneStopped(s: FakeStream) {
  return s.stops.every((stop) => stop.mock.calls.length === 0);
}

function video(): HTMLVideoElement & { srcObject: unknown } {
  return screen.getByTestId('scan-video') as HTMLVideoElement & { srcObject: unknown };
}

function shutter(): HTMLButtonElement {
  return screen.getByTestId('scan-shutter-btn') as HTMLButtonElement;
}

const initialStoreState = useAppStore.getState();

function openScanner(language: 'en' | 'pl' | 'de' = 'en', platform: PlatformKind = 'linux') {
  useAppStore.setState({ language, platform });
  useAppStore.getState().openScanView();
  return render(<ScanView />);
}

beforeEach(() => {
  gumQueue = [];
  enumQueue = [];
  let gumCalls = 0;
  let enumCalls = 0;
  getUserMedia = vi.fn(() => {
    const d = gumQueue[gumCalls] ?? deferred<MediaStream>();
    gumQueue[gumCalls] = d;
    gumCalls += 1;
    return d.promise;
  });
  enumerateDevices = vi.fn(() => {
    const d = enumQueue[enumCalls];
    enumCalls += 1;
    return d ? d.promise : Promise.resolve(TWO_CAMERAS);
  });
  Object.defineProperty(navigator, 'mediaDevices', {
    configurable: true,
    value: { getUserMedia, enumerateDevices },
  });
  HTMLMediaElement.prototype.play = vi.fn(() => Promise.resolve());
});

afterEach(() => {
  useAppStore.setState(initialStoreState, true);
  if (originalMediaDevices) {
    Object.defineProperty(navigator, 'mediaDevices', originalMediaDevices);
  } else {
    delete (navigator as { mediaDevices?: unknown }).mediaDevices;
  }
  HTMLMediaElement.prototype.play = originalPlay;
});

describe('ScanView camera lifecycle', () => {
  it('stops a stream that arrives after the scanner was closed', async () => {
    const gum = nextGum();
    openScanner('pl');
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(1));
    const videoEl = video();
    expect(screen.getByText('Uruchamiam aparat…')).toBeInTheDocument();

    act(() => useAppStore.getState().closeScanView());
    expect(screen.queryByTestId('scan-view')).not.toBeInTheDocument();

    const leaked = fakeStream('leaked-after-close');
    gum.resolve(leaked.stream);
    await flush();

    expect(allStopped(leaked)).toBe(true);
    expect(videoEl.srcObject).not.toBe(leaked.stream);

    // Reopening asks for a fresh camera; the old one never comes back as "live".
    const reopened = nextGum();
    act(() => useAppStore.getState().openScanView());
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(2));
    expect(shutter()).toBeDisabled();
    expect(video().srcObject).not.toBe(leaked.stream);
    const fresh = fakeStream('fresh');
    reopened.resolve(fresh.stream);
    await waitFor(() => expect(shutter()).not.toBeDisabled());
    expect(video().srcObject).toBe(fresh.stream);
    expect(noneStopped(fresh)).toBe(true);
  });

  it('stops a stream that arrives after the scanner was unmounted', async () => {
    const gum = nextGum();
    const view = openScanner();
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(1));
    view.unmount();

    const leaked = fakeStream('leaked-after-unmount', 3);
    gum.resolve(leaked.stream);
    await flush();
    expect(allStopped(leaked)).toBe(true);
  });

  it('does not open the camera when closed while devices are still being listed', async () => {
    const devices = deferred<MediaDeviceInfo[]>();
    enumQueue.push(devices);
    openScanner();
    await waitFor(() => expect(enumerateDevices).toHaveBeenCalledTimes(1));

    act(() => useAppStore.getState().closeScanView());
    devices.resolve(TWO_CAMERAS);
    await flush();

    expect(getUserMedia).not.toHaveBeenCalled();
  });

  it.each([
    ['the newer camera answers first', 'newer-first'],
    ['the older camera answers first', 'older-first'],
  ] as const)('keeps only the last camera after two quick switches (%s)', async (_name, order) => {
    const first = nextGum();
    openScanner();
    const initial = fakeStream('initial');
    first.resolve(initial.stream);
    await waitFor(() => expect(shutter()).not.toBeDisabled());
    expect(video().srcObject).toBe(initial.stream);

    const gumA = nextGum();
    const gumB = nextGum();
    fireEvent.click(screen.getByTestId('scan-switch-camera-btn'));
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(2));
    expect(allStopped(initial)).toBe(true);
    fireEvent.click(screen.getByTestId('scan-switch-camera-btn'));
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(3));

    const a = fakeStream('A');
    const b = fakeStream('B');
    if (order === 'newer-first') {
      gumB.resolve(b.stream);
      await flush();
      gumA.resolve(a.stream);
    } else {
      gumA.resolve(a.stream);
      await flush();
      gumB.resolve(b.stream);
    }
    await flush();

    expect(allStopped(a)).toBe(true);
    expect(noneStopped(b)).toBe(true);
    expect(video().srcObject).toBe(b.stream);
    expect(shutter()).not.toBeDisabled();

    act(() => useAppStore.getState().closeScanView());
    expect(allStopped(b)).toBe(true);
  });

  it('ignores an error from a superseded camera request', async () => {
    const first = nextGum();
    openScanner('pl');
    first.resolve(fakeStream('initial').stream);
    await waitFor(() => expect(shutter()).not.toBeDisabled());

    const gumA = nextGum();
    const gumB = nextGum();
    fireEvent.click(screen.getByTestId('scan-switch-camera-btn'));
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(2));
    fireEvent.click(screen.getByTestId('scan-switch-camera-btn'));
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(3));

    const b = fakeStream('B');
    gumB.resolve(b.stream);
    await waitFor(() => expect(shutter()).not.toBeDisabled());

    gumA.reject(new DOMException('Odmowa dostępu do aparatu: ąćęłńóśźż', 'NotAllowedError'));
    await flush();

    expect(shutter()).not.toBeDisabled();
    expect(video().srcObject).toBe(b.stream);
    expect(noneStopped(b)).toBe(true);
    expect(screen.queryByTestId('scan-video')).toBeInTheDocument();
  });

  it('stops a stream that arrives after leaving capture mode', async () => {
    const gum = nextGum();
    openScanner('pl');
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(1));

    const files = [
      new File(['a'], 'skan-żółć-1.png', { type: 'image/png' }),
      new File(['b'], 'skan-ąćęłńóśźż-2.png', { type: 'image/png' }),
    ];
    fireEvent.change(screen.getByTestId('scan-file-input'), { target: { files } });
    await waitFor(() => expect(screen.queryByTestId('scan-video')).not.toBeInTheDocument());

    const leaked = fakeStream('leaked-after-mode');
    gum.resolve(leaked.stream);
    await flush();
    expect(allStopped(leaked)).toBe(true);
    expect(getUserMedia).toHaveBeenCalledTimes(1);
  });

  it.each([
    ['an empty device list', () => Promise.resolve([] as MediaDeviceInfo[])],
    ['a failing device listing', () => Promise.reject(new Error('enumerateDevices failed'))],
  ] as const)('still opens the camera with %s and hides the switch button', async (_name, devices) => {
    enumerateDevices.mockImplementationOnce(devices);
    const gum = nextGum();
    openScanner('pl');
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(1));
    const only = fakeStream('only');
    gum.resolve(only.stream);
    await waitFor(() => expect(shutter()).not.toBeDisabled());
    expect(video().srcObject).toBe(only.stream);
    expect(screen.queryByTestId('scan-switch-camera-btn')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Przełącz aparat' })).not.toBeInTheDocument();

    act(() => useAppStore.getState().closeScanView());
    expect(allStopped(only)).toBe(true);
  });
});

describe('ScanView Android vs desktop camera handling', () => {
  it('never calls getUserMedia or enumerateDevices on Android, hides dead retry/settings hint, and imports Polish photos', async () => {
    getUserMedia.mockImplementation(async () => {
      throw new DOMException('Permission denied', 'NotAllowedError');
    });
    openScanner('en', 'android');

    const dropzone = await screen.findByTestId('scan-dropzone');
    expect(getUserMedia).not.toHaveBeenCalled();
    expect(enumerateDevices).not.toHaveBeenCalled();
    expect(screen.queryByTestId('scan-video')).not.toBeInTheDocument();
    expect(screen.queryByTestId('scan-retry-camera-btn')).not.toBeInTheDocument();
    expect(screen.queryByTestId('scan-shutter-btn')).not.toBeInTheDocument();
    expect(dropzone).not.toHaveTextContent(/system settings/i);
    expect(dropzone).not.toHaveTextContent(/camera access was denied/i);
    expect(dropzone).not.toHaveTextContent(/no camera on this device/i);
    expect(screen.getByTestId('scan-import-btn')).toBeEnabled();

    const file = new File(['jpeg-bytes'], 'Faktura żółć.jpg', { type: 'image/jpeg' });
    fireEvent.change(screen.getByTestId('scan-file-input'), { target: { files: [file] } });

    await waitFor(() => expect(screen.getByTestId('scan-photo')).toBeInTheDocument());
    expect(getUserMedia).not.toHaveBeenCalled();

    // Keeping the page returns to capture mode without requesting WebView camera on Android.
    fireEvent.click(screen.getByTestId('scan-keep-page-btn'));
    await waitFor(() => expect(screen.getByTestId('scan-dropzone')).toBeInTheDocument());
    expect(screen.getByTestId('scan-thumb-0')).toBeInTheDocument();
    expect(getUserMedia).not.toHaveBeenCalled();
    expect(enumerateDevices).not.toHaveBeenCalled();
  });

  it.each([
    ['pl', /zdjęci/i, /ustawieniach systemu|brak dostępu do aparatu|nie ma aparatu/i],
    ['de', /foto/i, /systemeinstellungen|kamerazugriff wurde verweigert|keine kamera/i],
  ] as const)(
    'shows localized Android photo-import copy in %s without system-settings camera advice',
    async (language, expectedPattern, forbiddenPattern) => {
      getUserMedia.mockImplementation(async () => {
        throw new DOMException('Permission denied', 'NotAllowedError');
      });
      openScanner(language, 'android');
      const dropzone = await screen.findByTestId('scan-dropzone');
      expect(getUserMedia).not.toHaveBeenCalled();
      expect(dropzone).toHaveTextContent(expectedPattern);
      expect(dropzone).not.toHaveTextContent(forbiddenPattern);
    },
  );

  it('keeps live camera and denied-retry behavior intact on desktop linux', async () => {
    const first = nextGum();
    openScanner('en', 'linux');
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(1));
    first.reject(new DOMException('Permission denied', 'NotAllowedError'));

    const retryBtn = await screen.findByTestId('scan-retry-camera-btn');
    expect(screen.getByTestId('scan-dropzone')).toHaveTextContent(/system settings/i);

    const retry = nextGum();
    fireEvent.click(retryBtn);
    await waitFor(() => expect(getUserMedia).toHaveBeenCalledTimes(2));
    const liveStream = fakeStream('linux-live');
    retry.resolve(liveStream.stream);
    await waitFor(() => expect(shutter()).not.toBeDisabled());
    expect(video().srcObject).toBe(liveStream.stream);

    act(() => useAppStore.getState().closeScanView());
    expect(allStopped(liveStream)).toBe(true);
  });
});

// The corners are shares of the photo; the stage draws the photo, turned as the page is, and the
// handles stand at shares of the frame around it (the layout itself: tests/web, tests/desktop).
describe('ScanView corners on a turned photo', () => {
  const at = (corner: string) => {
    const { left, top } = screen.getByTestId(`scan-handle-${corner}`).style;
    return [parseFloat(left), parseFloat(top)].map(Math.round);
  };
  const frame = () => screen.getByTestId('scan-photo').parentElement as HTMLElement;
  const loadPhoto = (width: number, height: number) => {
    const img = screen.getByTestId('scan-photo');
    Object.defineProperty(img, 'naturalWidth', { configurable: true, value: width });
    Object.defineProperty(img, 'naturalHeight', { configurable: true, value: height });
    fireEvent.load(img);
  };

  async function importPhoto(name = 'Faktura żółć.jpg', bytes = 'jpeg-bytes') {
    const file = new File([bytes], name, { type: 'image/jpeg' });
    fireEvent.change(screen.getByTestId('scan-file-input'), { target: { files: [file] } });
    await waitFor(() => expect(screen.getByTestId('scan-handle-tl')).toBeInTheDocument());
  }

  const turnRight = () => fireEvent.click(screen.getByTestId('scan-rotate-right-btn'));

  it.each([
    [1, [94, 6], 'Prawy górny narożnik'],
    [2, [94, 94], 'Prawy dolny narożnik'],
    [3, [6, 94], 'Lewy dolny narożnik'],
  ] as const)(
    'after %i quarter turns the handle of the photo’s top left corner goes with it',
    async (turns, expected, label) => {
      openScanner('pl', 'android');
      await importPhoto();
      expect(at('tl')).toEqual([6, 6]);
      expect(screen.getByTestId('scan-handle-tl')).toHaveAccessibleName('Lewy górny narożnik');

      for (let i = 0; i < turns; i += 1) turnRight();

      expect(at('tl')).toEqual(expected);
      expect(screen.getByTestId('scan-handle-tl')).toHaveAccessibleName(label);
      const [x, y] = expected;
      const points = screen.getByTestId('scan-quad').querySelector('polygon')!.getAttribute('points')!;
      expect(points.split(' ')[0]!.split(',').map((v) => Math.round(Number(v)))).toEqual([x, y]);
    },
  );

  it.each([
    ['ArrowLeft', [-1, 0]],
    ['ArrowRight', [1, 0]],
    ['ArrowUp', [0, -1]],
    ['ArrowDown', [0, 1]],
  ] as const)('%s moves a handle the way it points, at every turn', async (key, [dx, dy]) => {
    openScanner('pl', 'android');
    await importPhoto();
    for (let turn = 0; turn < 4; turn += 1) {
      const handle = screen.getByTestId('scan-handle-br');
      const before = [parseFloat(handle.style.left), parseFloat(handle.style.top)];
      fireEvent.keyDown(handle, { key, shiftKey: true });
      expect(parseFloat(handle.style.left) - before[0]!).toBeCloseTo(3 * dx);
      expect(parseFloat(handle.style.top) - before[1]!).toBeCloseTo(3 * dy);
      turnRight();
    }
  });

  it('sizes the frame as the photo, its sides swapped on its side, and never by another photo', async () => {
    openScanner('pl', 'android');
    await importPhoto();
    expect(frame()).not.toHaveAttribute('data-sized');

    loadPhoto(3000, 4000);
    expect(frame()).toHaveAttribute('data-sized', 'true');
    expect(frame().style.getPropertyValue('--scan-photo-width')).toBe('3000px');
    expect(Number(frame().style.getPropertyValue('--scan-photo-ratio'))).toBeCloseTo(0.75);

    turnRight();
    expect(frame().style.getPropertyValue('--scan-photo-width')).toBe('4000px');
    expect(Number(frame().style.getPropertyValue('--scan-photo-ratio'))).toBeCloseTo(4 / 3);

    // The next page's photo is not loaded yet.
    fireEvent.click(screen.getByTestId('scan-keep-page-btn'));
    await importPhoto('Paragon źródło.jpg', 'other-bytes');
    expect(frame()).not.toHaveAttribute('data-sized');
  });
});

// A page's preview is its result: the thumbnail is the only place that shows it. It is made for the
// page, wherever the page is by then.
describe('ScanView page previews', () => {
  // The engine's decoder and canvas, which jsdom lacks: a photo of 3000×4000 loads a moment after its
  // address is set, bytes saying "zepsuty" do not. A preview's address says its size.
  let loading = 0;
  let mostAtOnce = 0;
  let lastLoaded = '';
  const broken = btoa('zepsuty');

  class Decoder {
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    naturalWidth = 3000;
    naturalHeight = 4000;
    set src(url: string) {
      loading += 1;
      lastLoaded = url;
      mostAtOnce = Math.max(mostAtOnce, loading);
      window.setTimeout(() => {
        loading -= 1;
        if (url.endsWith(broken)) this.onerror?.();
        else this.onload?.();
      }, 60);
    }
  }

  const originalContext = HTMLCanvasElement.prototype.getContext;
  const originalDataUrl = HTMLCanvasElement.prototype.toDataURL;

  beforeEach(() => {
    loading = 0;
    mostAtOnce = 0;
    lastLoaded = '';
    vi.stubGlobal('Image', Decoder);
    HTMLCanvasElement.prototype.getContext = vi.fn(() => ({
      save: () => {},
      restore: () => {},
      translate: () => {},
      rotate: () => {},
      drawImage: () => {},
      getImageData: (_x: number, _y: number, w: number, h: number) => ({ data: new Uint8ClampedArray(w * h * 4) }),
    })) as unknown as typeof originalContext;
    HTMLCanvasElement.prototype.toDataURL = function toDataURL(this: HTMLCanvasElement) {
      return `data:preview;${this.width}x${this.height}`;
    };
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    HTMLCanvasElement.prototype.getContext = originalContext;
    HTMLCanvasElement.prototype.toDataURL = originalDataUrl;
    shell.tauri = false;
    shell.detect.mockReset();
    shell.process.mockReset();
  });

  const photo = (name: string, bytes = name) => new File([bytes], name, { type: 'image/jpeg' });
  const importFiles = (...files: File[]) =>
    fireEvent.change(screen.getByTestId('scan-file-input'), { target: { files } });
  const thumbs = () =>
    screen.queryAllByTestId(/^scan-thumb-\d+$/).map((t) => t.querySelector('img')!.getAttribute('src'));
  const keep = () => fireEvent.click(screen.getByTestId('scan-keep-page-btn'));
  const toasts = () => useAppStore.getState().toasts.map((t) => t.message);
  /** The unreadable photo is being loaded for its preview. */
  const brokenOnItsWay = () => waitFor(() => expect([loading, lastLoaded.endsWith(broken)]).toEqual([1, true]));
  const allArrived = async () => {
    await waitFor(() => expect(loading).toBe(0));
    await flush();
  };
  // The default corners cut 2640×3520 of the photo; a preview's longer side is 1024.
  const UPRIGHT = 'data:preview;768x1024';
  const TURNED = 'data:preview;1024x768';

  async function importOne(name = 'Faktura żółć.jpg') {
    importFiles(photo(name));
    await waitFor(() => expect(screen.getByTestId('scan-handle-tl')).toBeInTheDocument());
  }

  it.each(['scan-keep-page-btn', 'scan-add-page-btn'])(
    'a page turned and left at once by %s still gets its thumbnail',
    async (leave) => {
      openScanner('pl', 'android');
      await importOne();
      fireEvent.click(screen.getByTestId('scan-rotate-right-btn'));
      fireEvent.click(screen.getByTestId(leave));
      await waitFor(() => expect(thumbs()).toEqual([TURNED]));
    },
  );

  it('several files at once all get one, one after another', async () => {
    openScanner('pl', 'android');
    importFiles(photo('pierwsza.jpg'), photo('druga źle.jpg'), photo('trzecia.jpg'));
    await waitFor(() => expect(thumbs()).toEqual([UPRIGHT, UPRIGHT, UPRIGHT]));
    expect(mostAtOnce).toBe(1);
  });

  it('a change made while a preview is on its way wins', async () => {
    openScanner('pl', 'android');
    await importOne();
    await waitFor(() => expect(loading).toBe(1));
    fireEvent.click(screen.getByTestId('scan-rotate-right-btn'));
    keep();
    await waitFor(() => expect(thumbs()).toEqual([TURNED]));
    expect(mostAtOnce).toBe(1);
  });

  it('nothing comes of a preview whose page was deleted or whose scanner was closed', async () => {
    openScanner('pl', 'android');
    // The last file's page is on the stage, so its preview is made first.
    importFiles(photo('pierwsza.jpg'), photo('druga.jpg', 'zepsuty'));
    await brokenOnItsWay();
    fireEvent.click(screen.getByTestId('scan-thumb-delete-1'));
    await waitFor(() => expect(thumbs()).toEqual([UPRIGHT]));
    expect(toasts().join()).not.toContain('druga.jpg');

    importFiles(photo('trzecia.jpg', 'zepsuty'));
    await brokenOnItsWay();
    act(() => useAppStore.getState().closeScanView());
    await allArrived();
    expect(toasts().join()).not.toContain('trzecia.jpg');
  });

  it('nothing comes of a preview into a scanner that was closed and opened again', async () => {
    // As the shell mounts it: while it is open only. The new one numbers its pages from 1 again.
    const Shell = () => (useAppStore((s) => s.scanViewOpen) ? <ScanView /> : null);
    useAppStore.setState({ language: 'pl', platform: 'android' });
    useAppStore.getState().openScanView();
    render(<Shell />);
    importFiles(photo('stara.jpg', 'zepsuty'));
    await brokenOnItsWay();
    act(() => useAppStore.getState().closeScanView());
    act(() => useAppStore.getState().openScanView());
    importFiles(photo('nowa.jpg'));
    await waitFor(() => expect(screen.getByTestId('scan-photo')).toBeInTheDocument());
    await allArrived();
    expect(toasts()).toEqual([]);
    expect(screen.getByTestId('scan-photo')).toBeInTheDocument();
  });

  it('a picture that cannot be read is said so by name and is no page', async () => {
    openScanner('pl', 'android');
    importFiles(photo('zdjęcie z telefonu.heic', 'zepsuty'));
    await waitFor(() => expect(toasts()).toContain('Pominięto zdjęcie z telefonu.heic: nie udało się odczytać obrazu'));
    expect(screen.queryByTestId('scan-photo')).not.toBeInTheDocument();
    expect(thumbs()).toEqual([]);
    expect(screen.getByTestId('scan-dropzone')).toBeInTheDocument();
  });

  it('the stage says so too, and goes on to the page that is left', async () => {
    openScanner('pl', 'android');
    importFiles(photo('dobra.jpg'), photo('zła.jpg'));
    await waitFor(() => expect(screen.getByTestId('scan-thumb-1')).toBeInTheDocument());
    fireEvent.click(screen.getByTestId('scan-thumb-btn-1'));
    fireEvent.error(screen.getByTestId('scan-photo'));
    expect(toasts()).toContain('Pominięto zła.jpg: nie udało się odczytać obrazu');
    expect(screen.getByTestId('scan-photo')).toBeInTheDocument();
    expect(screen.getAllByTestId(/^scan-thumb-\d+$/)).toHaveLength(1);
  });

  it('a photo of the camera has no name to say', async () => {
    const gum = nextGum();
    openScanner('pl');
    gum.resolve(fakeStream('camera').stream);
    await waitFor(() => expect(shutter()).not.toBeDisabled());
    fireEvent.click(shutter());
    fireEvent.error(await screen.findByTestId('scan-photo'));
    expect(toasts()).toEqual(['Pominięto zdjęcie: nie udało się go odczytać']);
    expect(screen.queryByTestId('scan-photo')).not.toBeInTheDocument();
  });

  it('corners found after the page was kept are the page’s corners, and its preview is made from them', async () => {
    shell.tauri = true;
    let found!: (value: unknown) => void;
    shell.detect.mockReturnValue(new Promise((resolve) => (found = resolve)));
    shell.process.mockImplementation(async (req: { corners: { x: number }[] }) => ({
      pngDataUrl: `data:straightened;${req.corners[0]!.x}`,
    }));
    openScanner('pl', 'android');
    await importOne();
    await waitFor(() => expect(shell.detect).toHaveBeenCalled());
    keep();
    const at = (x: number, y: number) => ({ x, y });
    await act(async () => found({ detected: true, corners: [at(0.2, 0.2), at(0.8, 0.2), at(0.8, 0.8), at(0.2, 0.8)] }));
    await waitFor(() => expect(thumbs()).toEqual(['data:straightened;0.2']));
  });

  it('corners moved while the search goes on stay where they were put', async () => {
    shell.tauri = true;
    let found!: (value: unknown) => void;
    shell.detect.mockReturnValue(new Promise((resolve) => (found = resolve)));
    shell.process.mockImplementation(async () => ({ pngDataUrl: 'data:straightened' }));
    openScanner('pl', 'android');
    await importOne();
    await waitFor(() => expect(shell.detect).toHaveBeenCalled());
    fireEvent.keyDown(screen.getByTestId('scan-handle-tl'), { key: 'ArrowRight', shiftKey: true });
    const at = (x: number, y: number) => ({ x, y });
    await act(async () => found({ detected: true, corners: [at(0.2, 0.2), at(0.8, 0.2), at(0.8, 0.8), at(0.2, 0.8)] }));
    expect(screen.getByTestId('scan-handle-tl').style.left).toBe('9%');
  });

  it.each([
    ['Notatki/Żółw.md', false],
    ['journals/2026-12-24.mdenc', true],
    ['journals/2026-12-25.md', false],
  ])('the link of a scan for %s goes in by who can write it', async (pageId, isEncrypted) => {
    const isUnwritten = pageId.endsWith('25.md');
    const isOfShell = isEncrypted || isUnwritten;
    // (Every photo can be read here.)
    vi.stubGlobal(
      'Image',
      class {
        onload = () => {};
        set src(_: string) {
          queueMicrotask(() => this.onload());
        }
      },
    );
    try {
      shell.tauri = true;
      shell.detect.mockResolvedValue({ detected: false, corners: [] });
      shell.process.mockResolvedValue({ pngDataUrl: 'data:straightened' });
      shell.save.mockReset().mockResolvedValue({
        savedPath: 'assets/Skan.pdf',
        markdownEmbed: '![[assets/Skan.pdf]]',
      });
      let isUnlocked = false;
      let refused = isUnwritten ? 'page.read' : '';
      const call = vi.fn(async (method: string) => {
        if (method === refused) throw new Error('strona tego dnia jest zaszyfrowana');
        return method === 'encryption.status' ? { isUnlocked } : {};
      });
      useAppStore.setState({
        client: { call } as never,
        loadAttachments: async () => {},
        refreshCoreData: async () => {},
        activePage: { id: pageId, unwritten: isUnwritten } as never,
      });
      useAppStore.setState({ language: 'pl', platform: 'android' });
      useAppStore.getState().openScanView({ insertIntoPageId: pageId });
      render(<ScanView />);
      await importOne();
      const save = () => fireEvent.click(screen.getByTestId('scan-save-btn'));
      const appended = () => call.mock.calls.filter(([method]) => method === 'page.append');
      if (isEncrypted) {
        // Locked: nothing is saved, and the pages stay.
        save();
        await waitFor(() =>
          expect(toasts()).toEqual([
            'Strona „2026-12-24” jest zaszyfrowana i zablokowana. Odblokuj ją, a potem spróbuj ponownie.',
          ]),
        );
        expect(shell.save).not.toHaveBeenCalled();
        isUnlocked = true;
      }
      if (isUnwritten) {
        save();
        await waitFor(() => expect(toasts()).toEqual(['strona tego dnia jest zaszyfrowana']));
        expect(shell.save).not.toHaveBeenCalled();
      }
      // The page may be locked once the scan is saved: it is said where that is, and not saved twice.
      refused = isOfShell ? 'page.append' : '';
      await waitFor(() => expect(screen.getByTestId('scan-save-btn')).toBeEnabled());
      save();
      await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
      expect(shell.save).toHaveBeenCalledOnce();
      expect(toasts().at(-1)).toBe(
        isOfShell
          ? 'Zapisano assets/Skan.pdf, ale link nie trafił do żadnej notatki: strona tego dnia jest zaszyfrowana'
          : 'Zapisano assets/Skan.pdf',
      );
      const { insertIntoPageId } = shell.save.mock.calls[0]![0] as { insertIntoPageId?: string };
      expect(insertIntoPageId).toBe(isOfShell ? undefined : pageId);
      expect(appended()).toEqual(
        isOfShell
          ? [['page.append', { pageId, text: '- ![[assets/Skan.pdf]]', separator: 'line' }]]
          : [],
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
