import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  RpcCallError,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { TrayCalendarBody } from '@/shell/TrayCalendarPopup';
import { useAppStore } from '@/store/appStore';

// A day whose journal page is encrypted (`journals/2026-12-24.mdenc`): the journal leads to that
// page, and what is typed for the day stays where it was typed when the page is locked.

const initialState = useAppStore.getState();
const DRAFT_KEY = 'brulion.quickCapture.draft.v1';
/** The shell's `note_locked`, in the language of the app. */
const LOCKED =
  'The page “2026-12-24” is encrypted and locked. Unlock it, then try again.';

/** The mock notebook, with today's page encrypted and locked. */
function lockedToday() {
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const calls: Array<{ method: RpcMethodName; params: unknown }> = [];
  let todayId = '';
  const transport: RpcTransport = {
    kind: base.kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      const id = (params as { pageId?: string }).pageId;
      if (
        method === 'journal.capture' ||
        method === 'tasks.add' ||
        (method === 'editor.command' && id === todayId)
      ) {
        throw new RpcCallError(LOCKED, 'note_locked');
      }
      const answer = await base.call(method, params);
      if (method === 'journal.list') {
        const list = answer as RpcResult<'journal.list'>;
        const days = list.days.map((day) => {
          if (!day.isToday) return day;
          todayId = `journals/${day.date}.mdenc`;
          return { ...day, pageId: todayId, blocks: [], encrypted: true };
        });
        return { ...list, days } as RpcResult<M>;
      }
      return answer;
    },
    subscribe: (listener) => base.subscribe(listener),
  };
  return { client: new BrulionClient(transport), calls };
}

async function openApp() {
  const server = lockedToday();
  render(<App client={server.client} />);
  await screen.findByTestId('app-shell');
  await waitFor(() =>
    expect(useAppStore.getState().journalDays.some((day) => day.encrypted)).toBe(true),
  );
  return server;
}

const field = () => screen.getByTestId<HTMLTextAreaElement>('capture-textarea');

beforeEach(async () => {
  await loadLanguage('en');
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.localStorage.clear();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(initialState, true);
  window.localStorage.clear();
});

describe('today’s page is encrypted', () => {
  it('the journal shows no field for the day, and opens its page', async () => {
    const { calls } = await openApp();
    await act(() => useAppStore.getState().navigate({ destination: 'journal' }));
    const today = await screen.findByTestId('journal-day-today');
    expect(within(today).getByText('This note is encrypted')).toBeInTheDocument();
    expect(within(today).queryByTestId('outliner-append-input')).toBeNull();
    expect(within(today).queryByRole('textbox')).toBeNull();
    expect(within(today).queryByTestId('journal-today-insert-image-btn')).toBeNull();

    const { date, pageId } = useAppStore.getState().journalDays.find((day) => day.isToday)!;
    fireEvent.click(within(today).getByTestId(`journal-day-encrypted-open-${date}`));
    await waitFor(() =>
      expect(calls).toContainEqual({ method: 'page.read', params: { pageId } }),
    );
  }, 20_000);

  it('a quick capture says that it is locked and keeps the text, off the disk', async () => {
    await openApp();
    for (const target of ['journal', 'task']) {
      act(() => useAppStore.getState().openQuickCapture('Prezent dla Łucji'));
      await screen.findByTestId('quick-capture');
      fireEvent.click(screen.getByTestId(`capture-target-${target}`));
      fireEvent.click(screen.getByTestId('capture-save-btn'));
      expect(await screen.findByTestId('capture-error')).toHaveTextContent(LOCKED);
      expect(field().value).toBe('Prezent dla Łucji');
      // The storage is a file on the disk, and the day is one the user encrypted.
      expect(window.localStorage.getItem(DRAFT_KEY)).toBeNull();

      // Closed and opened again (to unlock the page), the text is still there.
      act(() => useAppStore.getState().closeQuickCapture());
      await waitFor(() => expect(screen.queryByTestId('quick-capture')).toBeNull());
      act(() => useAppStore.getState().openQuickCapture());
      await screen.findByTestId('quick-capture');
      expect(field().value).toBe('Prezent dla Łucji');
      act(() => useAppStore.getState().closeQuickCapture());
      await waitFor(() => expect(screen.queryByTestId('quick-capture')).toBeNull());
    }

    // A page of its own is a plain one: its draft outlives the app, as any other.
    act(() => useAppStore.getState().openQuickCapture('Prezent dla Łucji'));
    await screen.findByTestId('quick-capture');
    fireEvent.click(screen.getByTestId('capture-target-page'));
    await waitFor(() =>
      expect(window.localStorage.getItem(DRAFT_KEY)).toBe('Prezent dla Łucji'),
    );
  }, 30_000);

  it('the tray calendar names the lock and keeps the text', async () => {
    await openApp();
    render(<TrayCalendarBody host="modal" />);
    const input = await screen.findByTestId<HTMLInputElement>('tray-capture-input');
    fireEvent.change(input, { target: { value: 'Kupić żłobek' } });
    fireEvent.submit(input.closest('form')!);
    expect(await screen.findByText(LOCKED)).toBeInTheDocument();
    expect(input.value).toBe('Kupić żłobek');
  }, 20_000);

  it('a dictated text that could not go into the day is told and can be copied', async () => {
    await openApp();
    await act(() => useAppStore.getState().navigate({ destination: 'journal' }));
    await screen.findByTestId('journal-day-today');
    act(() => {
      window.dispatchEvent(
        new CustomEvent('brulion:dictation-insert', {
          detail: { text: 'Zażółć gęślą jaźń', target: 'editor' },
          cancelable: true,
        }),
      );
    });
    await waitFor(() => {
      const toast = useAppStore.getState().toasts.find((t) => t.message.includes('Zażółć'));
      expect(toast?.message).toContain(LOCKED);
      expect(toast?.actionLabel).toBe('Copy');
    });
  }, 20_000);
});
