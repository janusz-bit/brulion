import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type {
  RemoteHostStateDto,
  RemoteThreadDetailDto,
  RemoteThreadMessageDto,
  RemoteThreadSummaryDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { RemoteThreadCanvas } from './RemoteThreadCanvas';

// Switching the open remote thread (or host) keeps the canvas mounted: whatever the thread
// before it still had in flight must land nowhere.

const THREAD_A = 'AI/Wątek żółw — łąka.md';
const THREAD_B = 'AI/Wątek ćma — źdźbło.md';
const DEV_A = 'dev_nixos';
const DEV_B = 'dev_łódź';
const TYPED = 'Zażółć gęślą jaźń — dopisek w locie';

function createHost(deviceId = DEV_A): RemoteHostStateDto {
  return {
    deviceId,
    name: deviceId === DEV_A ? 'nixos' : 'łódź',
    host: `${deviceId}.tail.ts.net`,
    url: `http://${deviceId}.tail.ts.net:8790`,
    online: true,
    appAvailable: true,
    features: ['chats', 'devices'],
    revision: 4,
    chats: [],
    agents: [],
    projects: [],
  };
}

function summary(path: string, name: string, messages = 1): RemoteThreadSummaryDto {
  return {
    path,
    name,
    partner: '',
    partnerName: '',
    state: 'idle',
    status: '',
    question: '',
    failure: '',
    project: '',
    worktree: '',
    branch: '',
    messages,
    waiting: 0,
    held: false,
    ended: '',
    changed: 0,
  };
}

function detail(path: string, messages: number, state = 'idle'): RemoteThreadDetailDto {
  return {
    path,
    state,
    status: '',
    partial: '',
    partialCut: false,
    thoughts: '',
    failure: '',
    tools: [],
    plan: [],
    waiting: [],
    held: false,
    options: [],
    messages,
  };
}

function msg(id: string, text: string): RemoteThreadMessageDto {
  return { id, role: 'user', text, timestamp: '2026-12-16T10:00:00' };
}

function page(deviceId: string, path: string, name: string, revision: number, texts: string[]) {
  return {
    deviceId,
    path,
    revision,
    chat: summary(path, name, texts.length),
    detail: detail(path, texts.length),
    messages: texts.map((text, i) => msg(`${name}-${i}`, text)),
    pageLoaded: true,
  };
}

interface Pending {
  cmd: string;
  args: Record<string, unknown>;
  resolve: (value: unknown) => void;
  reject: (err: unknown) => void;
  settled: boolean;
}

let pending: Pending[] = [];

/** Every command waits until the test answers it. */
function installTauri() {
  pending = [];
  const invoke = vi.fn(
    (cmd: string, args: Record<string, unknown> = {}) =>
      new Promise((resolve, reject) => {
        const p: Pending = {
          cmd,
          args,
          settled: false,
          resolve: (v) => {
            p.settled = true;
            resolve(v);
          },
          reject: (e) => {
            p.settled = true;
            reject(e);
          },
        };
        pending.push(p);
      }),
  );
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
  };
}

type Kind = 'initial' | 'poll' | 'page';

function matches(p: Pending, cmd: string, deviceId: string, path: string, kind?: Kind) {
  if (p.cmd !== cmd || p.args.deviceId !== deviceId || p.args.path !== path) return false;
  if (!kind) return true;
  const wait = Number(p.args.waitSecs ?? 0);
  if (kind === 'poll') return wait > 0;
  if (kind === 'initial' || kind === 'page') return wait === 0 && p.args.includePage === true;
  return false;
}

/** The oldest unanswered `cmd` for (deviceId, path), once it has been asked. */
async function next(cmd: string, deviceId: string, path: string, kind?: Kind): Promise<Pending> {
  let found: Pending | undefined;
  await waitFor(() => {
    found = pending.find((p) => !p.settled && matches(p, cmd, deviceId, path, kind));
    expect(found).toBeDefined();
  });
  return found!;
}

async function answer(p: Pending, value: unknown) {
  await act(async () => {
    p.resolve(value);
    await Promise.resolve();
  });
}

async function fail(p: Pending, err: unknown) {
  await act(async () => {
    p.reject(err);
    await Promise.resolve();
  });
}

function canvas(deviceId: string, path: string, initial: RemoteThreadSummaryDto | null = null) {
  return (
    <RemoteThreadCanvas
      host={createHost(deviceId)}
      path={path}
      initialSummary={initial}
      onBack={() => {}}
      onRefreshOverview={() => {}}
      onNotify={() => {}}
    />
  );
}

/** A beat for any late promise to (wrongly) write its state. */
async function settle() {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0));
  });
}

function transcript(): string[] {
  return screen.queryAllByTestId('remote-msg-user').map((el) => el.textContent ?? '');
}

beforeEach(async () => {
  window.localStorage.clear();
  await loadLanguage('en');
  useAppStore.setState({ language: 'en' });
});

afterEach(() => {
  cleanup();
  delete window.__TAURI_INTERNALS__;
  useAppStore.setState({ language: 'en' });
  vi.restoreAllMocks();
});

describe('RemoteThreadCanvas switching threads', () => {
  it('drops the previous thread’s late initial snapshot and error', async () => {
    installTauri();
    const view = render(canvas(DEV_A, THREAD_A));
    const aInitial = await next('acp_remote_thread_read', DEV_A, THREAD_A, 'initial');

    view.rerender(canvas(DEV_A, THREAD_B));
    const bInitial = await next('acp_remote_thread_read', DEV_A, THREAD_B, 'initial');
    await answer(bInitial, page(DEV_A, THREAD_B, 'Ćma', 10, ['Źdźbło trawy']));
    await waitFor(() => expect(transcript()).toEqual(['Źdźbło trawy']));

    await answer(aInitial, page(DEV_A, THREAD_A, 'Żółw', 99, ['Łąka pełna żółwi']));
    await settle();
    expect(transcript()).toEqual(['Źdźbło trawy']);
    expect(screen.getByTestId('remote-thread-title')).toHaveTextContent('Ćma');
    expect(screen.queryByTestId('remote-thread-error')).toBeNull();

    // B's long poll goes on from B's own revision.
    const bPoll = await next('acp_remote_thread_read', DEV_A, THREAD_B, 'poll');
    expect(bPoll.args.since).toBe(10);
  });

  it('drops a late error of the previous thread', async () => {
    installTauri();
    const view = render(canvas(DEV_A, THREAD_A));
    const aInitial = await next('acp_remote_thread_read', DEV_A, THREAD_A, 'initial');

    view.rerender(canvas(DEV_A, THREAD_B));
    const bInitial = await next('acp_remote_thread_read', DEV_A, THREAD_B, 'initial');
    await answer(bInitial, page(DEV_A, THREAD_B, 'Ćma', 10, ['Źdźbło trawy']));
    await waitFor(() => expect(transcript()).toEqual(['Źdźbło trawy']));

    await fail(aInitial, new Error('Żółw nie odpowiada'));
    await settle();
    expect(screen.queryByTestId('remote-thread-error')).toBeNull();
    expect(transcript()).toEqual(['Źdźbło trawy']);
  });

  it('drops a long poll and its follow-up page of the previous thread; the revision never leaks', async () => {
    installTauri();
    const view = render(canvas(DEV_A, THREAD_A));
    await answer(
      await next('acp_remote_thread_read', DEV_A, THREAD_A, 'initial'),
      page(DEV_A, THREAD_A, 'Żółw', 5, ['Łąka']),
    );
    await waitFor(() => expect(transcript()).toEqual(['Łąka']));
    const aPoll = await next('acp_remote_thread_read', DEV_A, THREAD_A, 'poll');
    expect(aPoll.args.since).toBe(5);

    view.rerender(canvas(DEV_A, THREAD_B));
    await answer(
      await next('acp_remote_thread_read', DEV_A, THREAD_B, 'initial'),
      page(DEV_A, THREAD_B, 'Ćma', 10, ['Źdźbło trawy']),
    );
    await waitFor(() => expect(transcript()).toEqual(['Źdźbło trawy']));
    const bPoll1 = await next('acp_remote_thread_read', DEV_A, THREAD_B, 'poll');
    expect(bPoll1.args.since).toBe(10);

    // A's long poll comes back late with more messages than A had.
    await answer(aPoll, {
      deviceId: DEV_A,
      path: THREAD_A,
      revision: 99,
      chat: summary(THREAD_A, 'Żółw', 2),
      detail: detail(THREAD_A, 2),
      messages: [],
      pageLoaded: false,
    });
    await settle();
    // Its follow-up page (if one is even asked for) changes nothing either.
    const aPage = pending.find(
      (p) => !p.settled && matches(p, 'acp_remote_thread_read', DEV_A, THREAD_A, 'page'),
    );
    if (aPage) {
      await answer(aPage, page(DEV_A, THREAD_A, 'Żółw', 100, ['Łąka', 'Żółw idzie']));
    }
    await settle();
    expect(transcript()).toEqual(['Źdźbło trawy']);
    expect(screen.getByTestId('remote-thread-title')).toHaveTextContent('Ćma');

    // B's poll fails: its next one must still ask from B's revision, never A's.
    await fail(bPoll1, new Error('sieć'));
    const bPoll2 = await next('acp_remote_thread_read', DEV_A, THREAD_B, 'poll');
    expect(bPoll2.args.since).toBe(10);
  });

  it('drops the previous host’s late snapshot for the same path', async () => {
    installTauri();
    const view = render(canvas(DEV_A, THREAD_A));
    const oldHost = await next('acp_remote_thread_read', DEV_A, THREAD_A, 'initial');

    view.rerender(canvas(DEV_B, THREAD_A));
    await answer(
      await next('acp_remote_thread_read', DEV_B, THREAD_A, 'initial'),
      page(DEV_B, THREAD_A, 'Żółw z Łodzi', 3, ['Łódź']),
    );
    await waitFor(() => expect(transcript()).toEqual(['Łódź']));

    await answer(oldHost, page(DEV_A, THREAD_A, 'Żółw z nixos', 77, ['nixos']));
    await settle();
    expect(transcript()).toEqual(['Łódź']);
    expect(screen.getByTestId('remote-thread-title')).toHaveTextContent('Żółw z Łodzi');
    const poll = await next('acp_remote_thread_read', DEV_B, THREAD_A, 'poll');
    expect(poll.args.since).toBe(3);
  });

  it('does not reset the open thread when only the summary object changes', async () => {
    installTauri();
    const view = render(canvas(DEV_A, THREAD_A, summary(THREAD_A, 'Żółw')));
    await answer(
      await next('acp_remote_thread_read', DEV_A, THREAD_A, 'initial'),
      page(DEV_A, THREAD_A, 'Żółw', 5, ['Łąka']),
    );
    await waitFor(() => expect(transcript()).toEqual(['Łąka']));
    fireEvent.change(screen.getByTestId('remote-composer-input'), { target: { value: TYPED } });

    view.rerender(canvas(DEV_A, THREAD_A, summary(THREAD_A, 'Żółw')));
    await settle();
    expect(transcript()).toEqual(['Łąka']);
    expect(screen.getByTestId('remote-composer-input')).toHaveValue(TYPED);
    const initials = pending.filter((p) =>
      matches(p, 'acp_remote_thread_read', DEV_A, THREAD_A, 'initial'),
    );
    expect(initials).toHaveLength(1);
  });

  it('is quiet when unmounted with a read in flight', async () => {
    installTauri();
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    const view = render(canvas(DEV_A, THREAD_A));
    const aInitial = await next('acp_remote_thread_read', DEV_A, THREAD_A, 'initial');
    view.unmount();
    await answer(aInitial, page(DEV_A, THREAD_A, 'Żółw', 5, ['Łąka']));
    await settle();
    // Nothing more is asked for the thread that is gone.
    expect(
      pending.filter((p) => matches(p, 'acp_remote_thread_read', DEV_A, THREAD_A, 'poll')),
    ).toHaveLength(0);
    expect(errors).not.toHaveBeenCalled();
  });
});

describe('RemoteThreadCanvas sending', () => {
  async function openA() {
    const view = render(canvas(DEV_A, THREAD_A));
    await answer(
      await next('acp_remote_thread_read', DEV_A, THREAD_A, 'initial'),
      page(DEV_A, THREAD_A, 'Żółw', 5, ['Łąka']),
    );
    await waitFor(() => expect(transcript()).toEqual(['Łąka']));
    return view;
  }

  it('keeps what is typed while a send is in flight', async () => {
    installTauri();
    await openA();
    const input = screen.getByTestId('remote-composer-input');
    fireEvent.change(input, { target: { value: 'Pierwsza wiadomość' } });
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send', DEV_A, THREAD_A);
    expect(send.args.text).toBe('Pierwsza wiadomość');

    // The user goes on typing while the remote host takes its time.
    fireEvent.change(screen.getByTestId('remote-composer-input'), {
      target: { value: `Pierwsza wiadomość ${TYPED}` },
    });
    await answer(send, { ok: true, path: THREAD_A });
    await answer(
      await next('acp_remote_thread_read', DEV_A, THREAD_A, 'page'),
      page(DEV_A, THREAD_A, 'Żółw', 6, ['Łąka', 'Pierwsza wiadomość']),
    );
    await waitFor(() => expect(transcript()).toEqual(['Łąka', 'Pierwsza wiadomość']));
    expect(screen.getByTestId('remote-composer-input')).toHaveValue(TYPED);
  });

  it('keeps the whole draft when the send fails', async () => {
    installTauri();
    await openA();
    fireEvent.change(screen.getByTestId('remote-composer-input'), {
      target: { value: 'Pierwsza wiadomość' },
    });
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send', DEV_A, THREAD_A);
    fireEvent.change(screen.getByTestId('remote-composer-input'), {
      target: { value: `Pierwsza wiadomość ${TYPED}` },
    });
    await fail(send, new Error('Host śpi'));
    await waitFor(() =>
      expect(screen.getByTestId('remote-thread-error')).toHaveTextContent('Host śpi'),
    );
    expect(screen.getByTestId('remote-composer-input')).toHaveValue(
      `Pierwsza wiadomość ${TYPED}`,
    );
  });

  it.each([
    ['completes', true],
    ['fails', false],
  ])('leaves the newly opened thread alone when a send of the previous one %s', async (_, ok) => {
    installTauri();
    const view = await openA();
    fireEvent.change(screen.getByTestId('remote-composer-input'), {
      target: { value: 'Do żółwia' },
    });
    fireEvent.click(screen.getByTestId('remote-send-btn'));
    const send = await next('acp_remote_thread_send', DEV_A, THREAD_A);

    view.rerender(canvas(DEV_A, THREAD_B));
    await answer(
      await next('acp_remote_thread_read', DEV_A, THREAD_B, 'initial'),
      page(DEV_A, THREAD_B, 'Ćma', 10, ['Źdźbło trawy']),
    );
    await waitFor(() => expect(transcript()).toEqual(['Źdźbło trawy']));
    fireEvent.change(screen.getByTestId('remote-composer-input'), { target: { value: TYPED } });

    if (ok) await answer(send, { ok: true, path: THREAD_A });
    else await fail(send, new Error('Żółw nie przyjął'));
    await settle();
    // No page of A is loaded into B; B's draft and transcript stay.
    const aPage = pending.find(
      (p) => !p.settled && matches(p, 'acp_remote_thread_read', DEV_A, THREAD_A, 'page'),
    );
    if (aPage) await answer(aPage, page(DEV_A, THREAD_A, 'Żółw', 6, ['Łąka', 'Do żółwia']));
    await settle();
    expect(transcript()).toEqual(['Źdźbło trawy']);
    expect(screen.getByTestId('remote-thread-title')).toHaveTextContent('Ćma');
    expect(screen.getByTestId('remote-composer-input')).toHaveValue(TYPED);
    expect(screen.queryByTestId('remote-thread-error')).toBeNull();
    // B can send its own message right away.
    expect(screen.getByTestId('remote-send-btn')).toBeEnabled();
  });
});
