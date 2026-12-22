import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';

// Chunks that never come: their placeholders stay.
vi.mock('./ShortcutsModal', () => new Promise(() => {}));
vi.mock('./ChatSidePane', () => new Promise(() => {}));

function setViewport(width: number) {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: width });
  window.dispatchEvent(new Event('resize'));
}

async function renderApp(width: number) {
  setViewport(width);
  render(<App client={new BrulionClient(createMockTransport({ language: 'pl' }))} />);
  await screen.findByTestId('journal-view');
}

/** Whether a letter typed now is dropped (`fireEvent` answers false for a prevented key). */
const keysAreHeld = () => !fireEvent.keyDown(document.body, { key: 'ż' });

describe('the shell while the chunk of a window loads', () => {
  it('holds the keys for a dialog, but not once the lock screen asks for its passphrase', async () => {
    await renderApp(1280);
    expect(keysAreHeld()).toBe(false);

    act(() => useAppStore.setState({ shortcutsOpen: true }));
    expect(keysAreHeld()).toBe(true);

    act(() =>
      useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, pinConfigured: true, locked: true } })),
    );
    expect(keysAreHeld()).toBe(false);
  });

  it('holds them for the assistant where it is a dialog, on a phone, and not beside the note', async () => {
    await renderApp(1280);
    act(() => useAppStore.setState({ chatSidePaneOpen: true }));
    expect(keysAreHeld()).toBe(false);

    act(() => setViewport(412));
    expect(keysAreHeld()).toBe(true);
  });
});
