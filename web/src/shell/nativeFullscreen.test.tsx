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
