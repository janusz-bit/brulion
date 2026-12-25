import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DocScanPageOptions, PlatformKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ScanView } from './ScanView';

// The desktop shell's part, for the tests of page previews; off unless a test turns it on.
const shell = vi.hoisted(() => ({
  tauri: false,
  detect: vi.fn(),
  process: vi.fn(),
  save: vi.fn(),
  pdf: vi.fn(),
}));
vi.mock('@/rpc', async (original) => ({
  ...(await original<typeof import('@/rpc')>()),
  isTauriRuntime: () => shell.tauri,
  docscanDetectCorners: shell.detect,
  docscanProcessPage: shell.process,
  docscanSavePagesPdf: shell.save,
  docscanPagesPdf: shell.pdf,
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

describe('ScanView keys and the box for the link', () => {
  it('Enter and Space press the button that has the focus, and take a photo only where none has', async () => {
    const context = vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    const gum = nextGum();
    openScanner('pl');
    gum.resolve(fakeStream('klawisze').stream);
    await waitFor(() => expect(shutter()).not.toBeDisabled());
    const fire = () => document.querySelector('.scan-stage__flash')!.getAttribute('data-fire');
    for (const button of ['scan-import-btn', 'scan-switch-camera-btn', 'scan-close-btn', 'scan-add-page-btn']) {
      for (const key of ['Enter', ' ']) {
        // (Not prevented: the browser goes on to press the button.)
        expect(fireEvent.keyDown(screen.getByTestId(button), { key }), `${button} ${key}`).toBe(true);
        expect(fire(), `${button} ${key}`).toBeNull();
      }
    }
    fireEvent.keyDown(screen.getByTestId('scan-stage'), { key: 'Enter' });
    expect(fire()).toBe('true');
    context.mockRestore();
  });

  it('an unticked box for the link stays unticked through the pages', async () => {
    shell.tauri = true;
    useAppStore.setState({ language: 'pl', platform: 'linux' });
    useAppStore.getState().openScanView({ insertIntoPageId: 'Notatki/Żółw.md' });
    render(<ScanView />);
    const box = screen.getByTestId('scan-insert-checkbox');
    expect(box).toBeChecked();
    fireEvent.click(box);
    const file = new File(['x'], 'Paragon źródło.jpg', { type: 'image/jpeg' });
    fireEvent.change(screen.getByTestId('scan-file-input'), { target: { files: [file] } });
    fireEvent.click(await screen.findByTestId('scan-keep-page-btn'));
    await flush();
    expect(box).not.toBeChecked();
    shell.tauri = false;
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
  /** What was drawn on canvases: the picture's place and size there. */
  let drawn: number[][] = [];
  /** What was painted, one after another: a colour and where, or a photo. */
  let grounds: string[] = [];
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
        // (Longer for the one a test has to act on while it is on its way: `waitFor` looks every 50 ms.)
      }, url.endsWith(broken) ? 200 : 60);
    }
  }

  const originalContext = HTMLCanvasElement.prototype.getContext;
  const originalDataUrl = HTMLCanvasElement.prototype.toDataURL;

  beforeEach(() => {
    loading = 0;
    mostAtOnce = 0;
    lastLoaded = '';
    drawn = [];
    grounds = [];
    vi.stubGlobal('Image', Decoder);
    HTMLCanvasElement.prototype.getContext = vi.fn(() => ({
      fillStyle: '',
      fillRect(this: { fillStyle: string }, ...where: number[]) {
        grounds.push([this.fillStyle, ...where].join());
      },
      drawImage: (_img: unknown, ...where: number[]) => {
        drawn.push(where);
        grounds.push('photo');
      },
    })) as unknown as typeof originalContext;
    HTMLCanvasElement.prototype.toDataURL = function toDataURL(this: HTMLCanvasElement) {
      return `data:image/jpeg;${this.width}x${this.height}`;
    };
    shell.detect.mockResolvedValue({ detected: false, corners: [] });
    // The Rust core's page: its name says what it was made of.
    shell.process.mockImplementation(async (part: string, options: DocScanPageOptions) => ({
      jpegDataUrl: `page:${part.split(';')[1]}:${options.look}:${options.rotationSteps}`,
    }));
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    HTMLCanvasElement.prototype.getContext = originalContext;
    HTMLCanvasElement.prototype.toDataURL = originalDataUrl;
    shell.tauri = false;
    shell.detect.mockReset();
    shell.process.mockReset();
    shell.save.mockReset();
    shell.pdf.mockReset();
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
  const UPRIGHT = 'page:768x1024:color:0';
  const TURNED = 'page:768x1024:color:1';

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
    openScanner('pl', 'android');
    await importOne();
    await waitFor(() => expect(shell.detect).toHaveBeenCalled());
    keep();
    const at = (x: number, y: number) => ({ x, y });
    await act(async () => found({ detected: true, corners: [at(0.2, 0.2), at(0.8, 0.2), at(0.8, 0.8), at(0.2, 0.8)] }));
    // 0.6 of the photo each way: 1800×2400.
    await waitFor(() => expect(thumbs()).toEqual(['page:768x1024:color:0']));
    expect(drawn.at(-1)![0]).toBeCloseTo((-0.2 * 3000 * 1024) / 2400);
  });

  it('corners moved while the search goes on stay where they were put', async () => {
    shell.tauri = true;
    let found!: (value: unknown) => void;
    shell.detect.mockReturnValue(new Promise((resolve) => (found = resolve)));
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
    shell.tauri = true;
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
          'Nie udało się zapisać PDF: Strona „2026-12-24” jest zaszyfrowana i zablokowana. Odblokuj ją, a potem spróbuj ponownie.',
        ]),
      );
      expect(shell.save).not.toHaveBeenCalled();
      isUnlocked = true;
    }
    if (isUnwritten) {
      save();
      await waitFor(() => expect(toasts()).toEqual(['Nie udało się zapisać PDF: strona tego dnia jest zaszyfrowana']));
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
  });

  // ---- What is saved is what was shown, and nothing photographed is lost -------------------------

  const count = (n: number) => waitFor(() => expect(screen.getByTestId('scan-page-count')).toHaveTextContent(`Strony: ${n}`));
  const save = () => fireEvent.click(screen.getByTestId('scan-save-btn'));
  const settled = () => waitFor(() => expect(screen.getByTestId('scan-photo').parentElement!.querySelector('[data-detecting]')).toBeNull());
  /** The pages given to the shell for the PDF. */
  const savedPages = () => (shell.save.mock.calls[0]![0] as { jpegDataUrls: string[] }).jpegDataUrls;
  const inShell = () => {
    shell.tauri = true;
    shell.save.mockResolvedValue({ savedPath: 'assets/Skan żółty.pdf', markdownEmbed: '![[assets/Skan żółty.pdf]]' });
    useAppStore.setState({ loadAttachments: async () => {}, refreshCoreData: async () => {} });
  };

  it('the PDF gets each page as its thumbnail shows it, only larger', async () => {
    inShell();
    openScanner('pl', 'android');
    await importOne('pierwsza.jpg');
    await settled();
    fireEvent.click(screen.getByTestId('scan-look-bw'));
    fireEvent.click(screen.getByTestId('scan-rotate-left-btn'));
    fireEvent.change(screen.getByTestId('scan-brightness-slider'), { target: { value: '20' } });
    fireEvent.change(screen.getByTestId('scan-contrast-slider'), { target: { value: '-10' } });
    keep();
    await waitFor(() => expect(thumbs()).toEqual(['page:768x1024:bw:3']));
    const { maxSide: small, ...shown } = shell.process.mock.calls.at(-1)![1] as DocScanPageOptions;
    save();
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    const { maxSide: large, ...kept } = shell.process.mock.calls.at(-1)![1] as DocScanPageOptions;
    expect(shown).toMatchObject({ look: 'bw', rotationSteps: 3, brightness: 20, contrast: -10 });
    // (The corners are shares of the cut part, whose edges are whole pixels.)
    expect(kept).toEqual(shown);
    expect([small, large]).toEqual([1024, 3508]);
    expect(savedPages()).toEqual(['page:2631x3508:bw:3']);
    expect(toasts()).toContain('Zapisano assets/Skan żółty.pdf');
  });

  it('a page the core cannot make is not saved as something else', async () => {
    inShell();
    openScanner('pl', 'android');
    await importOne();
    shell.process.mockRejectedValue('EINVAL: narożniki nie wyznaczają strony');
    save();
    await waitFor(() => expect(toasts()).toContain('Nie udało się zapisać PDF: EINVAL: narożniki nie wyznaczają strony'));
    expect(shell.save).not.toHaveBeenCalled();
    await count(1);
    expect(screen.getByTestId('scan-save-btn')).toBeEnabled();
  });

  it('the photo is drawn whole and moved, never cut out of its picture', async () => {
    openScanner('pl', 'android');
    await importOne();
    keep();
    await waitFor(() => expect(thumbs()).toEqual([UPRIGHT]));
    // WebKitGTK takes a source rectangle from another place of a photo with an EXIF turn.
    for (const where of drawn) expect(where).toHaveLength(4);
    const [x, y, width, height] = drawn.at(-1)!;
    // 0.06 … 0.94 of the photo is 1024 high.
    expect(height).toBeCloseTo(1024 / 0.88, -1);
    expect(width! / height!).toBeCloseTo(0.75, 2);
    expect(x! / width!).toBeCloseTo(-0.06, 2);
    expect(y! / height!).toBeCloseTo(-0.06, 2);
  });

  it('several photos are pages in the order they were chosen in, each with its corners looked for', async () => {
    // The first takes longest to read.
    const originalRead = FileReader.prototype.readAsDataURL;
    const read = vi.spyOn(FileReader.prototype, 'readAsDataURL').mockImplementation(function (this: FileReader, blob: Blob) {
      window.setTimeout(() => originalRead.call(this, blob), (blob as File).name.startsWith('1') ? 80 : 0);
    });
    const at = (x: number, y: number) => ({ x, y });
    shell.detect.mockResolvedValue({ detected: true, corners: [at(0.2, 0.2), at(0.8, 0.2), at(0.8, 0.8), at(0.2, 0.8)] });
    openScanner('pl', 'android');
    importFiles(photo('1 ósma.jpg', 'a'), photo('2.jpg', 'b'));
    // Another choice while the first is read comes after it.
    importFiles(photo('3 źdźbło.jpg', 'c'), photo('notatki.txt.jpg', 'd'));
    await count(4);
    const order = [];
    for (let i = 0; i < 4; i += 1) {
      fireEvent.click(screen.getByTestId(`scan-thumb-btn-${i}`));
      order.push(atob(screen.getByTestId('scan-photo').getAttribute('src')!.split(',')[1]!));
      await waitFor(() => expect(screen.getByTestId('scan-handle-tl').style.left).toBe('20%'));
    }
    expect(order).toEqual(['a', 'b', 'c', 'd']);
    expect(shell.detect).toHaveBeenCalledTimes(4);
    read.mockRestore();
  });

  it('a file that is no picture is said so beside the pictures', async () => {
    openScanner('pl', 'android');
    importFiles(new File(['x'], 'umowa źródłowa.pdf', { type: 'application/pdf' }), photo('dobra.jpg'));
    await count(1);
    expect(toasts()).toEqual(['Pominięto umowa źródłowa.pdf: to nie jest obraz']);
  });

  it.each([
    ['a thumbnail is clicked', () => fireEvent.click(screen.getByTestId('scan-thumb-btn-0')), 2],
    ['another photo comes in', () => importFiles(photo('następna.jpg', 'n')), 3],
    ['several photos come in', () => importFiles(photo('n1.jpg', 'n'), photo('n2.jpg', 'm')), 4],
  ] as const)('the page on the stage stays when %s', async (_name, leave, pagesThen) => {
    openScanner('pl', 'android');
    await importOne('pierwsza.jpg');
    keep();
    await importOne('druga żółta.jpg');
    await settled();
    fireEvent.click(screen.getByTestId('scan-rotate-right-btn'));
    await count(2);
    leave();
    await count(pagesThen);
    // Kept as it was turned, after the page before it.
    await waitFor(() => expect(thumbs().slice(0, 2)).toEqual([UPRIGHT, TURNED]));
  });

  it('a save whose scanner was closed neither saves nor touches the next one', async () => {
    inShell();
    openScanner('pl', 'android');
    await importOne('stara.jpg');
    await settled();
    let made!: (page: unknown) => void;
    shell.process.mockImplementation(() => new Promise((resolve) => (made = resolve)));
    save();
    await waitFor(() => expect(shell.process).toHaveBeenCalled());
    fireEvent.click(screen.getByTestId('scan-close-btn'));
    fireEvent.click(screen.getByText('Odrzuć'));
    expect(useAppStore.getState().scanViewOpen).toBe(false);

    act(() => useAppStore.getState().openScanView());
    await importOne('nowa.jpg');
    await act(async () => made({ jpegDataUrl: 'stara strona' }));
    await flush();
    expect(shell.save).not.toHaveBeenCalled();
    expect(useAppStore.getState().scanViewOpen).toBe(true);
    expect(toasts()).toEqual([]);
    await count(1);
    expect(screen.getByTestId('scan-save-btn')).toBeEnabled();
  });

  it('a save that was written after its scanner was closed leaves the next one open', async () => {
    inShell();
    let written!: (res: unknown) => void;
    shell.save.mockReturnValue(new Promise((resolve) => (written = resolve)));
    openScanner('pl', 'android');
    await importOne('stara.jpg');
    save();
    await waitFor(() => expect(shell.save).toHaveBeenCalled());
    act(() => useAppStore.getState().closeScanView());
    act(() => useAppStore.getState().openScanView());
    await act(async () => written({ savedPath: 'assets/Stary skan.pdf' }));
    await flush();
    expect(useAppStore.getState().scanViewOpen).toBe(true);
    // The file is there, and that is said by its name.
    expect(toasts()).toEqual(['Zapisano assets/Stary skan.pdf']);
  });

  it('one save at a time, and a photo that arrives during it stays', async () => {
    inShell();
    let written!: (res: unknown) => void;
    shell.save.mockReturnValue(new Promise((resolve) => (written = resolve)));
    openScanner('pl', 'android');
    await importOne('pierwsza.jpg');
    await settled();
    const saveKey = () => fireEvent.keyDown(screen.getByTestId('scan-view'), { key: 's', ctrlKey: true });
    saveKey();
    saveKey();
    await waitFor(() => expect(shell.save).toHaveBeenCalled());
    saveKey();
    // (Prevented all the same: the browser would save its own page.)
    expect(saveKey()).toBe(false);
    // The stage and its tools rest: a change now would not be in the PDF.
    expect(screen.getByTestId('scan-photo').closest('[inert]')).not.toBeNull();
    expect(screen.getByTestId('scan-title-input')).toHaveAttribute('readonly');
    importFiles(photo('spóźniona.jpg', 's'));
    await count(2);
    await act(async () => written({ savedPath: 'assets/Skan.pdf' }));
    await count(1);
    expect(shell.save).toHaveBeenCalledOnce();
    expect(savedPages()).toHaveLength(1);
    expect(useAppStore.getState().scanViewOpen).toBe(true);
    expect(atob(screen.getByTestId('scan-photo').getAttribute('src')!.split(',')[1]!)).toBe('s');
  });

  it('the browser downloads all pages as one PDF and says that no note gets a link', async () => {
    const pdf = new Uint8Array([37, 80, 68, 70]);
    shell.pdf.mockResolvedValue(pdf);
    const links: string[] = [];
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      links.push(`${this.download} ${this.href}`);
    });
    URL.createObjectURL = vi.fn(() => 'blob:pdf');
    openScanner('pl', 'web');
    expect(screen.queryByTestId('scan-insert-checkbox')).not.toBeInTheDocument();
    expect(screen.getByTestId('scan-browser-note')).toHaveTextContent('Przeglądarka pobierze PDF. Nie trafi on do notatnika.');
    importFiles(photo('1.jpg', 'a'), photo('2.jpg', 'b'));
    await count(2);
    fireEvent.click(screen.getByTestId('scan-look-gray'));
    fireEvent.change(screen.getByTestId('scan-title-input'), { target: { value: 'Umowa: najem / żółć' } });
    save();
    await waitFor(() => expect(screen.getByTestId('scan-save-btn')).toHaveTextContent('Zapisuję stronę 2 z 2…'));
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    expect(shell.pdf).toHaveBeenCalledExactlyOnceWith(['page:2631x3508:color:0', 'page:2631x3508:document:0']);
    expect(links).toEqual(['Umowa-najem-żółć.pdf blob:pdf']);
    expect(toasts()).toContain('Pobrano Umowa-najem-żółć.pdf');
    click.mockRestore();
    delete (URL as { createObjectURL?: unknown }).createObjectURL;
  });

  it('corners looked for on demand: none found leaves those set by hand, a late answer finds its page', async () => {
    openScanner('pl', 'android');
    await importOne('pierwsza.jpg');
    await settled();
    fireEvent.keyDown(screen.getByTestId('scan-handle-tl'), { key: 'ArrowRight', shiftKey: true });
    fireEvent.click(screen.getByTestId('scan-auto-detect-btn'));
    await waitFor(() => expect(toasts()).toEqual(['Nie znaleziono krawędzi strony. Ustaw narożniki ręcznie.']));
    expect(screen.getByTestId('scan-handle-tl').style.left).toBe('9%');

    let found!: (value: unknown) => void;
    shell.detect.mockReturnValue(new Promise((resolve) => (found = resolve)));
    fireEvent.click(screen.getByTestId('scan-auto-detect-btn'));
    await waitFor(() => expect(shell.detect).toHaveBeenCalledTimes(3));
    keep();
    await importOne('druga.jpg');
    const at = (x: number, y: number) => ({ x, y });
    shell.detect.mockResolvedValue({ detected: false, corners: [] });
    await act(async () => found({ detected: true, corners: [at(0.2, 0.2), at(0.8, 0.2), at(0.8, 0.8), at(0.2, 0.8)] }));
    await settled();
    expect(screen.getByTestId('scan-handle-tl').style.left).toBe('6%');
    fireEvent.click(screen.getByTestId('scan-thumb-btn-0'));
    expect(screen.getByTestId('scan-handle-tl').style.left).toBe('20%');
  });

  it('a second finger moves no corner, and a corner is not dragged past another', async () => {
    openScanner('pl', 'android');
    await importOne();
    await settled();
    const handle = screen.getByTestId('scan-handle-tl');
    const frame = screen.getByTestId('scan-photo').parentElement!;
    frame.getBoundingClientRect = () => ({ left: 0, top: 0, width: 100, height: 100 }) as DOMRect;
    // (jsdom's pointer events carry no pointerId.)
    const pointer = (el: Element, type: string, pointerId: number, x = 0, y = 0) =>
      fireEvent(el, Object.assign(new MouseEvent(type, { bubbles: true, clientX: x, clientY: y }), { pointerId }));
    const place = () => [parseFloat(handle.style.left), parseFloat(handle.style.top)];
    pointer(handle, 'pointerdown', 1);
    pointer(frame, 'pointermove', 1, 20, 30);
    pointer(screen.getByTestId('scan-handle-br'), 'pointerdown', 2);
    pointer(frame, 'pointermove', 2, 50, 50);
    pointer(frame, 'pointerup', 2);
    expect(place()).toEqual([20, 30]);
    expect(screen.getByTestId('scan-handle-br').style.left).toBe('94%');
    pointer(frame, 'pointermove', 1, 100, 100);
    const [x, y] = place();
    // Three corners on a line are the least a page could be: the diagonal is not crossed.
    expect(x! + y!).toBeLessThan(100);
    expect(x! + y!).toBeGreaterThan(95);
    pointer(frame, 'pointerup', 1);
    pointer(frame, 'pointermove', 1, 10, 10);
    expect(place()).toEqual([x, y]);
  });

  it('a preview that fails does not stop those of the pages after it', async () => {
    shell.process.mockImplementationOnce(() => {
      throw new Error('jednorazowa awaria');
    });
    openScanner('pl', 'android');
    importFiles(photo('1.jpg', 'a'), photo('2.jpg', 'b'));
    await count(2);
    await waitFor(() => expect(thumbs().filter((src) => src === UPRIGHT)).toHaveLength(1));
  });

  const FOUND = [[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]].map(([x, y]) => ({ x: x!, y: y! }));

  it('saved at once, every page still has its corners looked for first', async () => {
    inShell();
    shell.detect.mockResolvedValue({ detected: true, corners: FOUND });
    openScanner('pl', 'android');
    importFiles(photo('1.jpg', 'a'), photo('2.jpg', 'b'), photo('3.jpg', 'c'));
    await waitFor(() => expect(screen.getByTestId('scan-save-btn')).toBeEnabled());
    save();
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    expect(shell.detect).toHaveBeenCalledTimes(3);
    // 1800×2400 of each photo, not the 2640×3520 of the corners a page starts with.
    expect(savedPages()).toEqual(Array(3).fill('page:1800x2400:color:0'));
    expect(mostAtOnce).toBe(1);
  });

  it('a photo that is still being read is saved with the others, and asked about before closing', async () => {
    inShell();
    const originalRead = FileReader.prototype.readAsDataURL;
    let release = () => {};
    const read = vi.spyOn(FileReader.prototype, 'readAsDataURL').mockImplementation(function (this: FileReader, blob: Blob) {
      if ((blob as File).name === 'z chmury.jpg') release = () => originalRead.call(this, blob);
      else originalRead.call(this, blob);
    });
    openScanner('pl', 'android');
    importFiles(photo('z chmury.jpg', 'x'));
    fireEvent.click(screen.getByTestId('scan-close-btn'));
    expect(screen.getByTestId('scan-discard-confirm')).toHaveTextContent('(1)');
    fireEvent.click(screen.getByText('Skanuj dalej'));
    await flush();
    release();
    await count(1);
    importFiles(photo('2.jpg', 'b'), photo('z chmury.jpg', 'y'));
    await count(2);
    save();
    // (Long enough for the two that are there.)
    await act(() => new Promise((resolve) => window.setTimeout(resolve, 600)));
    expect(shell.save).not.toHaveBeenCalled();
    release();
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    expect(savedPages()).toHaveLength(3);
    read.mockRestore();
  });

  it('a scan is saved once, though the lists cannot be read again', async () => {
    inShell();
    useAppStore.setState({ loadAttachments: async () => Promise.reject(new Error('brak dostępu')) });
    openScanner('pl', 'android');
    await importOne();
    save();
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    expect(toasts()).toEqual(['Zapisano assets/Skan żółty.pdf']);
  });

  it('a drag ends when another page comes to the stage', async () => {
    openScanner('pl', 'android');
    await importOne('pierwsza.jpg');
    await settled();
    const pointer = (el: Element, type: string, pointerId: number, x = 0, y = 0) =>
      fireEvent(el, Object.assign(new MouseEvent(type, { bubbles: true, clientX: x, clientY: y }), { pointerId }));
    const frame = () => {
      const el = screen.getByTestId('scan-photo').parentElement!;
      el.getBoundingClientRect = () => ({ left: 0, top: 0, width: 100, height: 100 }) as DOMRect;
      return el;
    };
    pointer(screen.getByTestId('scan-handle-tl'), 'pointerdown', 1);
    pointer(frame(), 'pointermove', 1, 20, 20);
    importFiles(photo('druga.jpg', 'd'));
    await count(2);
    pointer(frame(), 'pointermove', 1, 30, 30);
    expect(screen.getByTestId('scan-handle-tl').style.left).toBe('6%');
    expect(screen.queryByTestId('scan-loupe')).not.toBeInTheDocument();
    // And the next touch moves a corner again.
    pointer(screen.getByTestId('scan-handle-tl'), 'pointerdown', 2);
    pointer(frame(), 'pointermove', 2, 10, 10);
    expect(screen.getByTestId('scan-handle-tl').style.left).toBe('10%');
  });

  it('a page deleted beside the one on the stage takes no other away', async () => {
    openScanner('pl', 'android');
    await importOne('pierwsza.jpg');
    keep();
    fireEvent.click(screen.getByTestId('scan-thumb-btn-0'));
    importFiles(photo('druga.jpg', 'd'));
    await count(2);
    fireEvent.click(screen.getByTestId('scan-thumb-delete-0'));
    await count(1);
    expect(atob(screen.getByTestId('scan-photo').getAttribute('src')!.split(',')[1]!)).toBe('d');
  });

  it('"Undo" of a deleted page goes with its scanner', async () => {
    openScanner('pl', 'android');
    await importOne();
    keep();
    fireEvent.click(screen.getByTestId('scan-thumb-delete-0'));
    expect(toasts()).toEqual(['Usunięto stronę']);
    fireEvent.click(screen.getByTestId('scan-close-btn'));
    expect(useAppStore.getState().scanViewOpen).toBe(false);
    expect(toasts()).toEqual([]);
  });

  it('the focus comes back to where it was when a save failed', async () => {
    inShell();
    shell.save.mockRejectedValue(new Error('dysk pełny'));
    openScanner('pl', 'android');
    await importOne();
    await settled();
    const handle = screen.getByTestId('scan-handle-tl');
    handle.focus();
    fireEvent.keyDown(handle, { key: 's', ctrlKey: true });
    expect(screen.getByText('Anuluj')).toHaveFocus();
    await waitFor(() => expect(toasts()).toEqual(['Nie udało się zapisać PDF: dysk pełny']));
    await waitFor(() => expect(handle).toHaveFocus());
  });

  /** Photos whose name begins with "z chmury" are read when the test says so. */
  function slowPhotos() {
    const originalRead = FileReader.prototype.readAsDataURL;
    const waiting: (() => void)[] = [];
    vi.spyOn(FileReader.prototype, 'readAsDataURL').mockImplementation(function (this: FileReader, blob: Blob) {
      if ((blob as File).name.startsWith('z chmury')) waiting.push(() => originalRead.call(this, blob));
      else originalRead.call(this, blob);
    });
    return { arrive: () => waiting.shift()!(), waiting };
  }
  afterEach(() => vi.restoreAllMocks());

  it('a photo chosen during a save and still being read at its end keeps the scanner open', async () => {
    inShell();
    let written!: (res: unknown) => void;
    shell.save.mockReturnValue(new Promise((resolve) => (written = resolve)));
    const { arrive, waiting } = slowPhotos();
    openScanner('pl', 'android');
    await importOne();
    save();
    await waitFor(() => expect(shell.save).toHaveBeenCalled());
    importFiles(photo('z chmury.jpg', 'x'));
    await waitFor(() => expect(waiting).toHaveLength(1));
    await act(async () => written({ savedPath: 'assets/Skan.pdf' }));
    await count(0);
    expect(useAppStore.getState().scanViewOpen).toBe(true);
    arrive();
    await count(1);
  });

  it.each(['android', 'web'] as const)('nothing is saved behind an open question (%s)', async (platform) => {
    if (platform === 'android') inShell();
    shell.pdf.mockResolvedValue(new Uint8Array([37]));
    URL.createObjectURL = vi.fn(() => 'blob:pdf');
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
    const { arrive, waiting } = slowPhotos();
    openScanner('pl', platform);
    await importOne();
    keep();
    importFiles(photo('z chmury.jpg', 'x'));
    await waitFor(() => expect(waiting).toHaveLength(1));
    save();
    fireEvent.click(screen.getByTestId('scan-close-btn'));
    arrive();
    await count(2);
    await act(() => new Promise((resolve) => window.setTimeout(resolve, 600)));
    // The question stays through the photo's arrival, and the save waits for its answer.
    expect(screen.getByTestId('scan-discard-confirm')).toBeInTheDocument();
    expect(shell.save).not.toHaveBeenCalled();
    expect(click).not.toHaveBeenCalled();
    if (platform === 'web') fireEvent.click(screen.getByText('Odrzuć'));
    else fireEvent.click(screen.getByText('Skanuj dalej'));
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    await flush();
    expect(click).not.toHaveBeenCalled();
    expect(shell.save).toHaveBeenCalledTimes(platform === 'web' ? 0 : 1);
    delete (URL as { createObjectURL?: unknown }).createObjectURL;
  });

  it('a photo found unreadable by a save stops it: the scan without it is seen first', async () => {
    inShell();
    openScanner('pl', 'android');
    importFiles(photo('dobra.jpg', 'a'), photo('zła.jpg', 'zepsuty'));
    await count(2);
    save();
    await waitFor(() => expect(toasts()).toEqual(['Pominięto zła.jpg: nie udało się odczytać obrazu']));
    await waitFor(() => expect(screen.getByTestId('scan-save-btn')).toBeEnabled());
    expect(shell.save).not.toHaveBeenCalled();
    await count(1);
    save();
    await waitFor(() => expect(savedPages()).toHaveLength(1));
  });

  // ---- Guards that no test noticed the loss of ---------------------------------------------------

  const onStage = () => atob(screen.getByTestId('scan-photo').getAttribute('src')!.split(',')[1]!);
  /** The photos in the order of their pages, each looked at on the stage. */
  const photosInOrder = (n: number) =>
    Array.from({ length: n }, (_, i) => {
      fireEvent.click(screen.getByTestId(`scan-thumb-btn-${i}`));
      return onStage();
    });

  it.each([
    [true, { insertIntoPageId: 'Notatki/Żółw.md' }],
    [false, {}],
  ])('the shell is told the title, and the note only with the box ticked (%s)', async (ticked, link) => {
    inShell();
    useAppStore.setState({ language: 'pl', platform: 'android' });
    useAppStore.getState().openScanView({ insertIntoPageId: 'Notatki/Żółw.md' });
    render(<ScanView />);
    await importOne();
    await settled();
    if (!ticked) fireEvent.click(screen.getByTestId('scan-insert-checkbox'));
    fireEvent.change(screen.getByTestId('scan-title-input'), { target: { value: '  Umowa żółć ' } });
    save();
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    expect(shell.save).toHaveBeenCalledExactlyOnceWith({
      jpegDataUrls: ['page:2631x3508:color:0'],
      outputName: 'Umowa żółć',
      ...link,
    });
  });

  it('pages moved by the buttons and by dragging are saved in the new order', async () => {
    inShell();
    openScanner('pl', 'android');
    importFiles(photo('1.jpg', 'a'), photo('2.jpg', 'b'), photo('3.jpg', 'c'));
    await count(3);
    ['original', 'gray', 'bw'].forEach((look, i) => {
      fireEvent.click(screen.getByTestId(`scan-thumb-btn-${i}`));
      fireEvent.click(screen.getByTestId(`scan-look-${look}`));
    });
    fireEvent.click(screen.getByTestId('scan-thumb-move-right-0'));
    expect(photosInOrder(3)).toEqual(['b', 'a', 'c']);
    fireEvent.dragStart(screen.getByTestId('scan-thumb-2'));
    fireEvent.drop(screen.getByTestId('scan-thumb-0'));
    expect(photosInOrder(3)).toEqual(['c', 'b', 'a']);
    save();
    await waitFor(() => expect(useAppStore.getState().scanViewOpen).toBe(false));
    expect(savedPages().map((page) => page.split(':')[2])).toEqual(['bw', 'document', 'original']);
  });

  it('"Undo" puts a page back in its place, and the one on the stage stays', async () => {
    openScanner('pl', 'android');
    importFiles(photo('1.jpg', 'a'), photo('2.jpg', 'b'), photo('3.jpg', 'c'));
    await count(3);
    importFiles(photo('4.jpg', 'd'));
    await count(4);
    fireEvent.click(screen.getByTestId('scan-thumb-delete-1'));
    await count(3);
    act(() => useAppStore.getState().toasts.find((toast) => toast.actionLabel === 'Cofnij')!.onAction!());
    await count(4);
    expect(onStage()).toBe('b');
    expect(photosInOrder(4)).toEqual(['a', 'b', 'c', 'd']);
  });

  it('keys and tools rest while a save goes on', async () => {
    inShell();
    let refuse!: (err: Error) => void;
    shell.save.mockReturnValue(new Promise((_, reject) => (refuse = reject)));
    openScanner('pl', 'android');
    await importOne('pierwsza.jpg');
    keep();
    fireEvent.click(screen.getByTestId('scan-thumb-btn-0'));
    await settled();
    save();
    await waitFor(() => expect(shell.save).toHaveBeenCalled());
    for (const part of ['scan-thumb-btn-0', 'scan-rotate-right-btn', 'scan-keep-page-btn', 'scan-handle-tl']) {
      expect(screen.getByTestId(part).closest('[inert]'), part).not.toBeNull();
    }
    for (const key of [']', '4']) fireEvent.keyDown(screen.getByTestId('scan-view'), { key });
    await act(async () => refuse(new Error('dysk pełny')));
    await waitFor(() => expect(thumbs()).toEqual([UPRIGHT]));
    expect(screen.getByTestId('scan-photo').closest('[inert]')).toBeNull();
  });

  it.each([
    ['corners of no page found', { detected: false, corners: FOUND }],
    ['crossed corners', { detected: true, corners: [FOUND[1], FOUND[0], FOUND[2], FOUND[3]] }],
  ])('%s are not taken', async (_name, answer) => {
    shell.detect.mockResolvedValue(answer);
    openScanner('pl', 'android');
    await importOne();
    await settled();
    expect(screen.getByTestId('scan-handle-tl').style.left).toBe('6%');
  });

  it('a preview of the page as it was before a change is never shown', async () => {
    const answers: ((page: unknown) => void)[] = [];
    shell.process.mockImplementation(() => new Promise((resolve) => answers.push(resolve)));
    openScanner('pl', 'android');
    await importOne();
    keep();
    await waitFor(() => expect(answers).toHaveLength(1));
    fireEvent.click(screen.getByTestId('scan-thumb-btn-0'));
    fireEvent.click(screen.getByTestId('scan-rotate-right-btn'));
    await act(async () => answers[0]!({ jpegDataUrl: 'dawna' }));
    expect(thumbs()).not.toContain('dawna');
    await waitFor(() => expect(answers).toHaveLength(2));
    await act(async () => answers[1]!({ jpegDataUrl: 'nowa' }));
    expect(thumbs()).toEqual(['nowa']);
  });

  it('a photo that was being read when the scanner was closed is not in the next one', async () => {
    const { arrive, waiting } = slowPhotos();
    openScanner('pl', 'android');
    importFiles(photo('z chmury.jpg', 'x'));
    await waitFor(() => expect(waiting).toHaveLength(1));
    act(() => useAppStore.getState().closeScanView());
    act(() => useAppStore.getState().openScanView());
    arrive();
    await importOne('nowa.jpg');
    await count(1);
    expect(onStage()).toBe('nowa.jpg');
  });

  it('what is see-through in a picture is white paper', async () => {
    openScanner('pl', 'android');
    await importOne();
    keep();
    await waitFor(() => expect(thumbs()).toEqual([UPRIGHT]));
    // (A search of the test before may still draw here: a photo and its ground are one step.)
    expect(grounds).toContain('white,0,0,768,1024');
    grounds.forEach((ground, i) => expect(ground).toMatch(i % 2 ? /^photo$/ : /^white,0,0,/));
  });

  it('a photo that never comes is given up, and holds neither the next ones nor the save', async () => {
    inShell();
    // The half minute without a byte passes when the test says so.
    const later = window.setTimeout.bind(window);
    const stalled: (() => void)[] = [];
    vi.spyOn(window, 'setTimeout').mockImplementation(((run: () => void, ms?: number) =>
      ms === 30_000 ? stalled.push(run) && 0 : later(run, ms)) as unknown as typeof window.setTimeout);
    const { waiting } = slowPhotos();
    openScanner('pl', 'android');
    importFiles(photo('1.jpg', 'a'), photo('z chmury żółtej.jpg', 'x'), photo('3.jpg', 'c'));
    await waitFor(() => expect(waiting).toHaveLength(1));
    await count(1);
    save();
    await flush();
    await act(async () => stalled.at(-1)!());
    await waitFor(() => expect(toasts()).toEqual(['Pominięto z chmury żółtej.jpg: nie udało się odczytać obrazu']));
    await count(2);
    await waitFor(() => expect(screen.getByTestId('scan-save-btn')).toBeEnabled());
    expect(shell.save).not.toHaveBeenCalled();
    save();
    await waitFor(() => expect(savedPages()).toHaveLength(2));
  });

  it('the search is no longer announced when its page was taken back', async () => {
    let found!: (value: unknown) => void;
    shell.detect.mockReturnValue(new Promise((resolve) => (found = resolve)));
    openScanner('pl', 'android');
    await importOne();
    await waitFor(() => expect(shell.detect).toHaveBeenCalled());
    const said = () => screen.getByTestId('scan-live-region').textContent;
    expect(said()).toBe('Szukam krawędzi strony…');
    fireEvent.click(screen.getByTestId('scan-retake-btn'));
    await act(async () => found({ detected: false, corners: [] }));
    await waitFor(() => expect(said()).toBe(''));
  });
});
