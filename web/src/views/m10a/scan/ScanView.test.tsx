import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PlatformKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { ScanView } from './ScanView';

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
