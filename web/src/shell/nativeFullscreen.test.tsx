import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Modal } from '@/components';
import * as rpc from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { AndroidShareSheet } from './AndroidShareSheet';
import { LockScreenOverlay } from './LockScreenOverlay';
import { MediaFullscreen } from './MediaFullscreen';
import { useUnsavedSources } from './sourceSaves';
import { UnsavedSourceQuestion } from './UnsavedSourceQuestion';

/**
 * What the browser shows in its full screen lies in the top layer, over the lock screen and over
 * every question. (Which level everything else stands at is held by styles/scaleRatchet.test.ts.)
 */

const initialState = useAppStore.getState();
const initialQuestion = useUnsavedSources.getState();
let shown: Element | null = null;

/** The browser's full screen, which jsdom does not have. */
function show(element: Element | null) {
  shown = element;
  document.dispatchEvent(new Event('fullscreenchange'));
}
const setLocked = (locked: boolean) =>
  act(() => useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked } })));

/** As WebKit does it: nothing outside the full screen takes the focus, and leaving it takes time. */
function takeTime() {
  const { focus } = HTMLElement.prototype;
  vi.spyOn(HTMLElement.prototype, 'focus').mockImplementation(function (this: HTMLElement) {
    if (!shown || shown.contains(this)) focus.call(this);
  });
  document.exitFullscreen = vi.fn(async () => {
    await new Promise((resolve) => setTimeout(resolve, 80));
    act(() => show(null));
  });
}

beforeEach(() => {
  useAppStore.setState({
    language: 'pl',
    mediaPlayer: {
      id: 'att-wykład',
      path: 'assets/wykład-żółwie.webm',
      title: 'wykład-żółwie.webm',
      src: 'asset://localhost/wykład-żółwie.webm',
      kind: 'video',
      fullscreenOpen: true,
    },
  });
  Object.defineProperty(document, 'fullscreenElement', { configurable: true, get: () => shown });
  document.exitFullscreen = vi.fn(async () => show(null));
  Element.prototype.requestFullscreen = vi.fn(async function (this: Element) {
    show(this);
  });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  shown = null;
  Reflect.deleteProperty(document, 'fullscreenElement');
  Reflect.deleteProperty(document, 'exitFullscreen');
  Reflect.deleteProperty(Element.prototype, 'requestFullscreen');
  useUnsavedSources.setState(initialQuestion, true);
  useAppStore.setState(initialState, true);
});

describe('the browser’s full screen', () => {
  it('is left when the app locks, and is not entered behind the lock', async () => {
    render(
      <>
        <MediaFullscreen />
        <LockScreenOverlay />
      </>,
    );
    const toggle = screen.getByTestId('media-fs-fullscreen');
    fireEvent.click(toggle);
    expect(shown).toBe(screen.getByTestId('media-fs'));
    expect(toggle).toHaveAccessibleName('Wyłącz pełny ekran');

    setLocked(true);
    expect(shown).toBeNull();
    expect(toggle).toHaveAccessibleName('Włącz pełny ekran');

    // The player's own key, and a request that is granted only now.
    fireEvent.keyDown(document.body, { key: 'f' });
    expect(Element.prototype.requestFullscreen).toHaveBeenCalledTimes(1);
    act(() => show(screen.getByTestId('media-fs')));
    expect(shown).toBeNull();

    setLocked(false);
    fireEvent.keyDown(document.body, { key: 'f' });
    expect(shown).toBe(screen.getByTestId('media-fs'));
  });

  it('leaves the keyboard to the field for the PIN', async () => {
    takeTime();
    useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, pinConfigured: true } }));
    render(
      <>
        <MediaFullscreen />
        <LockScreenOverlay />
      </>,
    );
    const toggle = screen.getByTestId('media-fs-fullscreen');
    fireEvent.click(toggle);
    toggle.focus();
    setLocked(true);
    expect(toggle).toHaveFocus();
    await waitFor(() => expect(shown).toBeNull());
    expect(screen.getByLabelText('Hasło odblokowujące')).toHaveFocus();
  });

  it('leaves the keyboard to a question', async () => {
    takeTime();
    render(
      <>
        <MediaFullscreen />
        <UnsavedSourceQuestion />
      </>,
    );
    const toggle = screen.getByTestId('media-fs-fullscreen');
    fireEvent.click(toggle);
    toggle.focus();
    act(() => useUnsavedSources.setState({ asked: [], askedDrafts: [] }));
    expect(toggle).toHaveFocus();
    await waitFor(() => expect(shown).toBeNull());
    expect(screen.getByRole('button', { name: 'Edytuj dalej' })).toHaveFocus();
  });

  it('that is not left hides no question for good', async () => {
    document.exitFullscreen = vi.fn(async () => {
      throw new TypeError('Not in fullscreen mode');
    });
    vi.spyOn(rpc, 'diagLogEvent').mockResolvedValue(undefined);
    render(
      <>
        <MediaFullscreen />
        <UnsavedSourceQuestion />
      </>,
    );
    fireEvent.click(screen.getByTestId('media-fs-fullscreen'));
    act(() => useUnsavedSources.setState({ asked: [], askedDrafts: [] }));
    await waitFor(() => expect(document.exitFullscreen).toHaveBeenCalled());
    expect(shown).not.toBeNull();
    expect(screen.getByRole('alertdialog')).toBeInTheDocument();
  });

  it('is not on in an engine that has none', () => {
    Reflect.deleteProperty(document, 'fullscreenElement');
    render(<MediaFullscreen />);
    expect(screen.getByTestId('media-fs-fullscreen')).toHaveAccessibleName('Włącz pełny ekran');
  });

  it('hides the Full screen button when document.fullscreenEnabled is false', () => {
    Object.defineProperty(document, 'fullscreenEnabled', { configurable: true, get: () => false });
    try {
      render(<MediaFullscreen />);
      expect(screen.queryByTestId('media-fs-fullscreen')).toBeNull();

      // Double-click and 'f' must not attempt requestFullscreen when fullscreen is unavailable.
      fireEvent.doubleClick(screen.getByTestId('media-fs-video'));
      fireEvent.keyDown(window, { key: 'f' });
      expect(Element.prototype.requestFullscreen).not.toHaveBeenCalled();
    } finally {
      Reflect.deleteProperty(document, 'fullscreenEnabled');
    }
  });

  it('hides the Full screen button when webkitFullscreenEnabled is false and fullscreenEnabled is undefined', () => {
    Reflect.deleteProperty(document, 'fullscreenEnabled');
    Object.defineProperty(document, 'webkitFullscreenEnabled', {
      configurable: true,
      get: () => false,
    });
    try {
      render(<MediaFullscreen />);
      expect(screen.queryByTestId('media-fs-fullscreen')).toBeNull();
    } finally {
      Reflect.deleteProperty(document, 'webkitFullscreenEnabled');
    }
  });

  it('renders and toggles the Full screen button when document.fullscreenEnabled is true', () => {
    Object.defineProperty(document, 'fullscreenEnabled', { configurable: true, get: () => true });
    try {
      render(<MediaFullscreen />);
      const toggle = screen.getByTestId('media-fs-fullscreen');
      expect(toggle).toHaveAccessibleName('Włącz pełny ekran');
      fireEvent.click(toggle);
      expect(Element.prototype.requestFullscreen).toHaveBeenCalledTimes(1);
      expect(toggle).toHaveAccessibleName('Wyłącz pełny ekran');
    } finally {
      Reflect.deleteProperty(document, 'fullscreenEnabled');
    }
  });

  it('that is not left is in the log, with the reason', async () => {
    document.exitFullscreen = vi.fn(async () => {
      throw new TypeError('Not in fullscreen mode');
    });
    const log = vi.spyOn(rpc, 'diagLogEvent').mockResolvedValue(undefined);
    render(
      <>
        <MediaFullscreen />
        <LockScreenOverlay />
      </>,
    );
    fireEvent.click(screen.getByTestId('media-fs-fullscreen'));
    setLocked(true);
    await waitFor(() =>
      expect(log.mock.calls).toEqual([
        ['app', 'warning', 'the full screen was not left: Not in fullscreen mode'],
      ]),
    );
  });

  it('is left when the window asks about work that is not saved', () => {
    render(
      <>
        <MediaFullscreen />
        <UnsavedSourceQuestion />
      </>,
    );
    fireEvent.click(screen.getByTestId('media-fs-fullscreen'));
    act(() => useUnsavedSources.setState({ asked: [], askedDrafts: [] }));
    expect(screen.getByRole('alertdialog')).toBeInTheDocument();
    expect(shown).toBeNull();
    fireEvent.keyDown(document.body, { key: 'f' });
    expect(shown).toBeNull();
  });
});

it('what is shared to the app comes over the dialog that is open', () => {
  const dialog = (
    <Modal open onClose={() => {}} ariaLabel="Ustawienia">
      Żółw
    </Modal>
  );
  const sheet = <AndroidShareSheet mode="summary" todayLabel="czwartek" onSave={() => {}} onClose={() => {}} />;
  const { rerender } = render(<div>{dialog}</div>);
  rerender(
    <div>
      {dialog}
      {sheet}
    </div>,
  );
  // Both stand at one level (`--brulion-z-modal`): the later one in the document is on top.
  const scrim = screen.getByTestId('android-share-scrim');
  const below = screen.getByRole('dialog', { name: 'Ustawienia' });
  expect(below.compareDocumentPosition(scrim)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
});
