// Ctrl+J puts the caret into today's journal as soon as the field is there. Nothing typed before
// that is held for it, and the request is over for good when anything else has or takes the
// keyboard by then: the lock screen, a window, a field of the person's own, a click, Esc, another
// view or notebook. Keys are typed with `user-event`, which changes the value of the field that
// has the focus (or of none), as a browser does.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import userEvent, { type UserEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { mayTakeFocus } from '@/shell/focusGuard';
import { pushOverlay, resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';

const PIN = 'tajne-ąę-7391';
const store = () => useAppStore.getState();
/** App Lock for real (the mock shell's), with a PIN. */
const setPin = () =>
  act(() => store().configureAppLock({ currentPassphrase: 'brulion', newPassphrase: PIN }));
const lock = () => act(() => store().lockVault());
const settle = (ms: number) => act(() => new Promise<void>((done) => setTimeout(done, ms)));
const frame = () => act(() => new Promise<void>((done) => requestAnimationFrame(() => done())));
const appendField = () => screen.queryByTestId<HTMLTextAreaElement>('outliner-append-input');
const pinField = () => document.querySelector<HTMLInputElement>('.lock-form__input');
const journalTexts = () =>
  Array.from(document.querySelectorAll<HTMLTextAreaElement>('textarea'))
    .map((el) => el.value)
    .concat(store().journalDays.flatMap((day) => day.blocks.map((b) => b.text)))
    .join('\n');

let user: UserEvent;
let extra: HTMLElement[] = [];

/** A field of the page that is neither the journal's nor a window's (a search, a password). */
function addField(type: string): HTMLInputElement {
  const field = document.createElement('input');
  field.type = type;
  document.body.append(field);
  extra.push(field);
  return field;
}

async function startOn(open: () => Promise<unknown>) {
  render(<App client={new BrulionClient(createMockTransport())} />);
  await screen.findByTestId('journal-day-today');
  await act(async () => {
    await open();
  });
  await waitFor(() => expect(screen.queryByTestId('journal-day-today')).toBeNull());
  (document.activeElement as HTMLElement | null)?.blur?.();
}
const onTasks = () => store().navigate({ destination: 'tasks' });
const onPage = () => store().openPage('page-nocny2');
const ctrlJ = () => user.keyboard('{Control>}j{/Control}');
/**
 * Ctrl+J while the journal's days are still being read (a start with another view, a notebook
 * just made): the request waits. `daysCome` is the answer.
 */
let daysCome = () => {};
const ctrlJBeforeTheDays = () => {
  const days = store().journalDays;
  act(() => useAppStore.setState({ journalDays: [] }));
  daysCome = () => act(() => useAppStore.setState({ journalDays: days }));
  fireEvent.keyDown(document.body, { key: 'j', ctrlKey: true });
  expect(appendField()).toBeNull();
};

beforeEach(() => {
  window.localStorage.clear();
  user = userEvent.setup({ delay: null });
});

afterEach(() => {
  vi.restoreAllMocks();
  cleanup();
  extra.forEach((el) => el.remove());
  extra = [];
  resetOverlayStackForTests();
  store().dispose();
});

describe('Ctrl+J', () => {
  it.each([
    ['Tasks', onTasks],
    ['a page', onPage],
  ])('from %s: the caret is in today’s add-a-block field and typing goes there', async (_, open) => {
    await startOn(open);
    await ctrlJ();
    await waitFor(() => expect(appendField()).toHaveFocus());
    await user.keyboard('Zażółć gęślą');
    expect(appendField()).toHaveValue('Zażółć gęślą');
  });

  it('from a search field: that field gives the keyboard up at once and gets no key after it', async () => {
    await startOn(onTasks);
    const search = addField('search');
    search.focus();
    await user.keyboard('szukam');
    await ctrlJ();
    expect(search).not.toHaveFocus();
    await waitFor(() => expect(appendField()).toHaveFocus());
    await user.keyboard('wpis');
    expect(search).toHaveValue('szukam');
    expect(appendField()).toHaveValue('wpis');
  });

  it('from an open block of another day: it reaches today, though a late focus of today would not take the keyboard from there', async () => {
    render(<App client={new BrulionClient(createMockTransport())} />);
    const today = await screen.findByTestId('journal-day-today');
    const other = document.querySelector<HTMLElement>('.journal-day:not(.journal-day--today) .block-content')!;
    await user.click(other);
    await waitFor(() => expect(document.activeElement?.tagName).toBe('TEXTAREA'));
    expect(today.contains(document.activeElement)).toBe(false);
    expect(mayTakeFocus(today)).toBe(false);
    await ctrlJ();
    await waitFor(() => expect(appendField()).toHaveFocus());
    expect(today.contains(appendField())).toBe(true);
  });

  it('twice: the second one keeps the field, its text and its caret', async () => {
    await startOn(onTasks);
    await ctrlJ();
    await ctrlJ();
    await waitFor(() => expect(appendField()).toHaveFocus());
    await user.keyboard('ab');
    await ctrlJ();
    await frame();
    await user.keyboard('cd');
    expect(appendField()).toHaveFocus();
    expect(appendField()).toHaveValue('abcd');
  });

  it('with a window open over the page: the window keeps the keyboard, also after it closes', async () => {
    await startOn(onTasks);
    const close = pushOverlay({ id: 'test-window', blocking: true });
    await ctrlJ();
    await screen.findByTestId('journal-day-today');
    await settle(50);
    close();
    await settle(50);
    expect(appendField()).toBeNull();
    expect(document.body).toHaveFocus();
  });

  it('before the journal has its days: the caret comes with them, what was typed until then is nowhere', async () => {
    await startOn(onTasks);
    ctrlJBeforeTheDays();
    await user.keyboard('abc');
    await settle(20);
    daysCome();
    await waitFor(() => expect(appendField()).toHaveFocus());
    await user.keyboard('def');
    expect(appendField()).toHaveValue('def');
    expect(journalTexts()).not.toContain('abc');
  });

  it.each<[string, () => unknown]>([
    ['a click', () => fireEvent.pointerDown(document.body)],
    ['Esc', () => fireEvent.keyDown(document.body, { key: 'Escape' })],
    ['the window left for another one', () => act(() => window.dispatchEvent(new Event('blur')))],
    ['a password field', () => addField('password').focus()],
    ['an iframe', () => {
      const page = document.createElement('iframe');
      document.body.append(page);
      extra.push(page);
      page.focus();
    }],
    ['another notebook', () => act(() => useAppStore.setState({ vaultPath: '/inny/notatnik' }))],
  ])('is over for good after %s', async (_, meanwhile) => {
    await startOn(onTasks);
    ctrlJBeforeTheDays();
    meanwhile();
    const active = document.activeElement;
    daysCome();
    await screen.findByTestId('journal-day-today');
    await settle(60);
    expect(document.activeElement).toBe(active);
    expect(appendField()).toBeNull();
    await user.keyboard('xyz');
    expect(journalTexts()).not.toContain('xyz');
  });

  it('is over when the person goes to another view before the journal is there', async () => {
    await startOn(onTasks);
    ctrlJBeforeTheDays();
    await act(() => store().navigate({ destination: 'tags' }));
    daysCome();
    await act(() => store().navigate({ destination: 'journal' }));
    await screen.findByTestId('journal-day-today');
    await settle(60);
    expect(appendField()).toBeNull();
  });
});

describe('the lock screen has the keyboard for itself', () => {
  // The journal's days come after three turns of the event loop, the lock at every step on the way
  // from the key to the caret and a little after it.
  it.each([
    ...[0, 1, 2, 3, 4, 5, 6, 8].map((n) => [`after ${n} turns`, n] as const),
    ['when the caret is in the field', null] as const,
  ])('Ctrl+J, the lock %s, the PIN: every character is the lock’s', async (_, turns) => {
    await startOn(onTasks);
    await setPin();
    ctrlJBeforeTheDays();
    let came = false;
    const until = turns ?? 3;
    for (let turn = 0; turn <= until; turn += 1) {
      if (turn === 3) {
        daysCome();
        came = true;
      }
      if (turn < until) await settle(0);
    }
    if (turns === null) await waitFor(() => expect(appendField()).toHaveFocus());
    await lock();
    // From the moment it is drawn no field behind it has the keyboard.
    expect(screen.getByTestId('lock-screen-overlay').contains(document.activeElement)).toBe(true);
    if (!came) daysCome();
    await waitFor(() => expect(pinField()).toHaveFocus());
    for (const ch of PIN) {
      await user.keyboard(ch);
      await settle(0);
    }
    expect(pinField()).toHaveValue(PIN);
    await user.keyboard('{Escape}');
    await user.tab();
    expect(screen.getByTestId('lock-screen-overlay').contains(document.activeElement)).toBe(true);
    await user.click(pinField()!);
    await user.keyboard('{Enter}');
    await waitFor(() => expect(screen.queryByTestId('lock-screen-overlay')).toBeNull());
    await screen.findByTestId('journal-day-today');
    await settle(60);
    // The request did not wait for the lock to go.
    expect(document.body).toHaveFocus();
    expect(journalTexts()).not.toMatch(/tajne|7391/);
  });

  it('Tab and Shift+Tab go round inside it', async () => {
    // jsdom has no layout: every attached element counts as shown.
    vi.spyOn(HTMLElement.prototype, 'offsetParent', 'get').mockReturnValue(document.body);
    await startOn(onTasks);
    await setPin();
    await lock();
    await waitFor(() => expect(pinField()).toHaveFocus());
    const overlay = screen.getByTestId('lock-screen-overlay');
    const last = Array.from(overlay.querySelectorAll('button')).at(-1);
    await user.tab({ shift: true });
    expect(last).toHaveFocus();
    await user.tab();
    expect(pinField()).toHaveFocus();
  });

  it('takes the keyboard back from whatever takes it behind its back', async () => {
    await startOn(onTasks);
    await setPin();
    const search = addField('search');
    search.focus();
    await lock();
    expect(search).not.toHaveFocus();
    await waitFor(() => expect(pinField()).toHaveFocus());
    await user.keyboard('12');
    act(() => search.focus());
    await user.keyboard('34');
    expect(search).toHaveValue('');
    expect(pinField()).toHaveValue('1234');
  });
});
