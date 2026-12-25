import { act, cleanup, fireEvent, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import {
  MINUTE,
  openNote,
  pass,
  PLAIN_PAGE,
  run,
  show,
  startTimedShell,
  state,
  type TimedShell,
  unlockNote,
  Watcher,
} from '@/test/timedShell';
import { RpcCallError } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { PageView } from '@/views/PageView';

let shell: TimedShell;

beforeEach(async () => {
  vi.useFakeTimers({ now: new Date('2026-12-23T10:00:00') });
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  vi.stubGlobal(
    'MediaRecorder',
    class {
      state = 'inactive';
      mimeType = 'audio/webm';
      ondataavailable?: (ev: { data: Blob }) => void;
      onstop?: () => void;
      start() {
        this.state = 'recording';
      }
      stop() {
        this.state = 'inactive';
        this.ondataavailable?.({ data: new Blob(['żółć']) });
        this.onstop?.();
      }
    },
  );
  vi.stubGlobal(
    'FileReader',
    class {
      result = 'data:audio/webm;base64,emE=';
      onload?: () => void;
      readAsDataURL() {
        this.onload?.();
      }
    },
  );
  const getUserMedia = async () => ({ getTracks: () => [{ stop: () => {} }] });
  vi.stubGlobal('navigator', Object.assign(navigator, { mediaDevices: { getUserMedia } }));
  shell = await startTimedShell();
});

afterEach(() => {
  cleanup();
  state().dispose();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const button = (name: string) =>
  within(screen.getByTestId('audio-recorder-modal')).getByRole('button', { name });
const openRecorder = async () => {
  await run(() => fireEvent.click(screen.getByTestId('page-desktop-more-btn')));
  await run(() => fireEvent.click(screen.getByTestId('page-audio-btn')));
};

it('a long recording keeps its page open, and one refused by a lock waits for the unlock', async () => {
  await openNote();
  await show(
    <>
      <Watcher />
      <PageView />
    </>,
  );
  await openRecorder();
  await run(() => fireEvent.click(button('Rozpocznij nagrywanie')));
  await pass(12 * MINUTE);
  expect(state().activePage?.unlocked).toBe(true);

  await run(() => shell.lock());
  await run(() => fireEvent.click(button('Zatrzymaj i wstaw')));
  const saves = () => shell.calls.filter(({ method }) => method === 'page.saveAttachment');
  expect(saves()).toHaveLength(0);
  // The password field is behind the dialog.
  act(() => void fireEvent.keyDown(window, { key: 'Escape' }));
  expect(screen.queryByTestId('audio-recorder-modal')).toBeNull();
  await unlockNote();
  await openRecorder();
  await run(() => fireEvent.click(button('Zapisz')));
  expect(saves()).toHaveLength(1);
  expect(screen.queryByTestId('audio-recorder-modal')).toBeNull();
  expect(state().activePage?.content).toMatch(/!\[\[assets\/recording-.*\.webm\]\]/);
});

it('a refused recording is still there after another view took the place of its page', async () => {
  await run(() => state().openPage(PLAIN_PAGE));
  const Main = () => (useAppStore((s) => s.activeDestination) === 'page' ? <PageView /> : null);
  await show(<Main />);
  shell.answers.set('page.saveAttachment', () => {
    throw new RpcCallError('dysk pełny', 'io');
  });
  await openRecorder();
  await run(() => fireEvent.click(button('Rozpocznij nagrywanie')));
  await run(() => fireEvent.click(button('Zatrzymaj i wstaw')));
  shell.answers.delete('page.saveAttachment');
  await run(() => state().navigate({ destination: 'tasks' }));
  expect(screen.queryByTestId('audio-recorder-modal')).toBeNull();
  await run(() => state().openPage(PLAIN_PAGE));
  await openRecorder();
  await run(() => fireEvent.click(button('Zapisz')));
  expect(state().activePage?.content.match(/!\[\[assets\/recording/g)).toHaveLength(1);
});

it('a refused recording says why, waits for its own page, and is saved once', async () => {
  await run(() => state().openPage(PLAIN_PAGE));
  await show(
    <>
      <Watcher />
      <PageView />
    </>,
  );
  const saves = () => shell.calls.filter(({ method }) => method === 'page.saveAttachment').length;
  const offered = () =>
    within(screen.getByTestId('audio-recorder-modal')).queryByRole('button', { name: 'Zapisz' });
  const close = () => act(() => void fireEvent.keyDown(window, { key: 'Escape' }));
  const record = async () => {
    await run(() => fireEvent.click(button('Rozpocznij nagrywanie')));
    await run(() => fireEvent.click(button('Zatrzymaj i wstaw')));
  };
  shell.answers.set('page.saveAttachment', () => {
    throw new RpcCallError('dysk pełny', 'io');
  });
  await openRecorder();
  await record();
  close();
  shell.answers.delete('page.saveAttachment');

  // Without a microphone nothing takes its place.
  await openRecorder();
  const { mediaDevices } = navigator;
  const refuse = async () => {
    throw new Error('brak mikrofonu');
  };
  Object.assign(navigator, { mediaDevices: { getUserMedia: refuse } });
  await run(() => fireEvent.click(button('Rozpocznij nagrywanie')));
  Object.assign(navigator, { mediaDevices });
  expect(offered()).toBeEnabled();
  close();

  // Another page has a recording of its own.
  await run(() => state().openPage('page-inline-secret'));
  await openRecorder();
  expect(offered()).toBeNull();
  await record();
  await run(() => state().openPage(PLAIN_PAGE));
  await openRecorder();
  expect(screen.getByTestId('audio-recorder-modal')).toHaveTextContent('dysk pełny');

  // A dialog that is opened again while it is saved waits for that.
  const before = saves();
  shell.hold('page.saveAttachment');
  await run(() => fireEvent.click(offered()!));
  close();
  await openRecorder();
  expect(offered()).toBeDisabled();
  expect(button('Rozpocznij nagrywanie')).toBeDisabled();
  await run(() => shell.release('page.saveAttachment'));
  expect(saves()).toBe(before + 1);
  expect(state().activePage?.content.match(/!\[\[assets\/recording/g)).toHaveLength(1);
});
