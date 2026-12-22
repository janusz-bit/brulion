// What is typed right after Ctrl+J, before today's journal has its field, is held for that field
// and for nothing else (N1): never while App Lock is up, a dialog or overlay is open or a field
// of the person's own (a password, a search) has the focus, and never past Esc, Enter, a click, a
// change of view or notebook. A second Ctrl+J keeps it (N7).
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { heldTypeAhead, typeAheadArmed, disarmTypeAhead } from '@/shell/typeAhead';
import { useAppStore } from '@/store/appStore';

async function startOnTasks() {
  render(<App client={new BrulionClient(createMockTransport())} />);
  await screen.findByTestId('journal-day-today');
  await act(async () => {
    await useAppStore.getState().navigate({ destination: 'tasks' });
  });
  await screen.findByTestId('tasks-view');
  (document.activeElement as HTMLElement | null)?.blur?.();
}

const ctrlJ = () => fireEvent.keyDown(window, { key: 'j', ctrlKey: true });
const typeKeys = (text: string) => {
  const prevented: boolean[] = [];
  for (const ch of text) {
    prevented.push(!fireEvent.keyDown(document.activeElement ?? document.body, { key: ch }));
  }
  return prevented;
};

/** Every text field and text area of the page. */
const fieldValues = () =>
  Array.from(document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input, textarea')).map(
    (el) => el.value,
  );

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  disarmTypeAhead();
  cleanup();
  useAppStore.getState().dispose();
  document.querySelectorAll('[data-test-extra]').forEach((el) => el.remove());
});

describe('keys typed ahead after Ctrl+J are for today’s journal alone', () => {
  it('are kept and arrive in the field when nothing else has the keyboard (the baseline)', async () => {
    await startOnTasks();
    ctrlJ();
    expect(typeKeys('Zażółć')).toEqual([true, true, true, true, true, true]);
    const field = await screen.findByTestId('outliner-append-input');
    await waitFor(() => expect((field as HTMLTextAreaElement).value).toBe('Zażółć'));
  });

  it('are dropped when App Lock comes up: the lock screen’s keys are its own, the journal never sees them', async () => {
    await startOnTasks();
    ctrlJ();
    typeKeys('ab');
    expect(heldTypeAhead()).toBe('ab');
    act(() => {
      useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked: true } }));
    });
    expect(typeAheadArmed()).toBe(false);
    // The real lock screen is up, and what is typed is not held for the journal.
    await screen.findByTestId('lock-screen-overlay');
    expect(typeKeys('tajne')).toEqual([false, false, false, false, false]);
    act(() => {
      useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked: false } }));
    });
    await waitFor(() => expect(screen.queryByTestId('journal-day-today')).not.toBeNull());
    expect(fieldValues().join('|')).not.toMatch(/ab|tajne/);
  });

  it('are not held for the keys that come once the lock is up, even without the store telling (checked at every key)', async () => {
    await startOnTasks();
    ctrlJ();
    typeKeys('ab');
    // A window the store never heard of: a dialog in the page.
    const dialog = document.createElement('div');
    dialog.setAttribute('role', 'dialog');
    dialog.setAttribute('data-test-extra', '');
    document.body.append(dialog);
    expect(typeKeys('hasło')).toEqual([false, false, false, false, false]);
    expect(typeAheadArmed()).toBe(false);
    dialog.remove();
    await waitFor(() => expect(screen.queryByTestId('journal-day-today')).not.toBeNull());
    expect(fieldValues().join('|')).not.toMatch(/ab|hasło/);
  });

  it('are dropped when a field of the person’s own takes the focus (a password), and the journal does not take the focus back', async () => {
    await startOnTasks();
    ctrlJ();
    typeKeys('ab');
    const password = document.createElement('input');
    password.type = 'password';
    password.setAttribute('data-test-extra', '');
    document.body.append(password);
    password.focus();
    expect(typeAheadArmed()).toBe(false);
    expect(typeKeys('sekret')).toEqual([false, false, false, false, false, false]);
    await waitFor(() => expect(screen.queryByTestId('journal-day-today')).not.toBeNull());
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50));
    });
    expect(document.activeElement).toBe(password);
    expect(
      Array.from(document.querySelectorAll<HTMLTextAreaElement>('textarea')).map((el) => el.value),
    ).not.toContain('ab');
  });

  it.each([['Enter'], ['Escape'], ['Tab']])('%s ends the wait and drops what was held', async (k) => {
    await startOnTasks();
    ctrlJ();
    typeKeys('ab');
    fireEvent.keyDown(document.body, { key: k });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 10));
    });
    expect(typeAheadArmed()).toBe(false);
    await waitFor(() => expect(screen.queryByTestId('journal-day-today')).not.toBeNull());
    expect(fieldValues().join('|')).not.toContain('ab');
  });

  it('a click ends the wait and drops what was held', async () => {
    await startOnTasks();
    ctrlJ();
    typeKeys('ab');
    fireEvent.pointerDown(document.body);
    expect(typeAheadArmed()).toBe(false);
    expect(heldTypeAhead()).toBe('');
  });

  it('a change of view ends the wait; so does a change of notebook', async () => {
    await startOnTasks();
    ctrlJ();
    typeKeys('ab');
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'tags' });
    });
    expect(typeAheadArmed()).toBe(false);
    expect(typeKeys('cd')).toEqual([false, false]);

    cleanup();
    useAppStore.getState().dispose();
    await startOnTasks();
    ctrlJ();
    typeKeys('ab');
    act(() => {
      useAppStore.setState({ vaultPath: '/inny/notatnik' });
    });
    expect(typeAheadArmed()).toBe(false);
  });

  it('a second Ctrl+J keeps what was typed after the first (N7), while the journal is still not there and after', async () => {
    await startOnTasks();
    ctrlJ();
    typeKeys('ab');
    // The journal mounts in what follows; the person presses the shortcut again as they type.
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    const field = await screen.findByTestId('outliner-append-input');
    await waitFor(() => expect((field as HTMLTextAreaElement).value).toBe('ab'));
    ctrlJ();
    // Typing now is the field's own (no key is held back or taken), and it keeps its text.
    expect(typeKeys('cd')).toEqual([false, false]);
    expect((field as HTMLTextAreaElement).value).toBe('ab');
    expect(document.activeElement).toBe(field);
  });

  it('letters through every system’s AltGr / Option are kept (N2), through the real shortcut handler', async () => {
    await startOnTasks();
    ctrlJ();
    // Windows: Control, Alt, then the letter with both down.
    fireEvent.keyDown(document.body, { key: 'Control', ctrlKey: true });
    fireEvent.keyDown(document.body, { key: 'Alt', ctrlKey: true, altKey: true });
    fireEvent.keyDown(document.body, { key: 'ą', ctrlKey: true, altKey: true });
    fireEvent.keyDown(document.body, { key: 'ż', ctrlKey: true, altKey: true });
    // macOS: Alt, then the letter.
    fireEvent.keyDown(document.body, { key: 'Alt', altKey: true });
    fireEvent.keyDown(document.body, { key: 'ł', altKey: true });
    typeKeys('x');
    const field = await screen.findByTestId('outliner-append-input');
    await waitFor(() => expect((field as HTMLTextAreaElement).value).toBe('ążłx'));
  });
});
