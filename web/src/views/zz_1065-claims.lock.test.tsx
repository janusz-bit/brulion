// Probe: "Lock in the background", with a message on its way to an agent, through the real App.
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { App } from '@/App';
import { loadLanguage } from '@/i18n';
import { BrulionClient, createMockTransport, type RpcTransport } from '@/rpc';
import { draftSave } from '@/shell/draftFlush';
import { useAppStore } from '@/store/appStore';

const state = useAppStore.getState;
const held: Array<() => void> = [];
const events: string[] = [];

function setVisible(visible: boolean) {
  Object.defineProperty(document, 'visibilityState', {
    configurable: true,
    value: visible ? 'visible' : 'hidden',
  });
  document.dispatchEvent(new Event('visibilitychange'));
}
const wait = (ms: number) => act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));

async function startApp() {
  const base = createMockTransport({ language: 'en', platform: 'android' });
  const transport: RpcTransport = {
    ...base,
    call: (async (method: string, params: Record<string, unknown>) => {
      if (method === 'lock.activity') events.push(params.event as string);
      if (method === 'agents.send') await new Promise<void>((resolve) => held.push(resolve));
      return (base.call as (m: string, p: unknown) => Promise<unknown>)(method, params);
    }) as RpcTransport['call'],
  };
  render(<App client={new BrulionClient(transport)} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await state().configureAppLock({ lockOnBackground: true });
  });
  await act(async () => {
    await state().navigate({ destination: 'agents' });
  });
  return screen.findByTestId<HTMLTextAreaElement>('chat-composer-input', {}, { timeout: 10_000 });
}

beforeEach(async () => {
  window.localStorage.clear();
  events.length = 0;
  setVisible(true);
  await loadLanguage('en');
});
afterEach(async () => {
  await act(async () => held.splice(0).forEach((answer) => answer()));
  await wait(50);
  cleanup();
  setVisible(true);
  state().dispose();
});

describe('left for a moment, with "lock in the background"', () => {
  it.each([
    ['nothing on its way', false, 300],
    ['a message on its way', true, 300],
    ['a message on its way, away longer than the wait', true, 1300],
    ['a slow save (a drawing) on its way', false, 300],
  ])('%s', async (name, sends, away) => {
    const field = await startApp();
    expect(state().lockStatus).toMatchObject({ locked: false, lockOnBackground: true });
    if (sends) {
      fireEvent.change(field, { target: { value: 'Zażółć gęślą jaźń' } });
      fireEvent.click(screen.getByTestId('chat-send'));
      await waitFor(() => expect(held).toHaveLength(1));
    }
    if (name.includes('slow save')) draftSave(new Promise<void>((resolve) => held.push(resolve)));
    events.length = 0;
    act(() => setVisible(false));
    await wait(away);
    act(() => setVisible(true));
    await wait(100);
    const lockedOnReturn = state().lockStatus.locked;
    await wait(1500);
    console.log(
      'PROBE LOCK',
      JSON.stringify({ name, away, told: events.filter((e) => e !== 'activity'), lockedOnReturn, lockedLater: state().lockStatus.locked }),
    );
  }, 30_000);
});
