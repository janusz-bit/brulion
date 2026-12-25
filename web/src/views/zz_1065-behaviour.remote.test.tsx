// A random walk over the fields of another computer: two threads, two start fields, two devices.
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type { RemoteHostStateDto } from '@/rpc';
import { draftSavesOnTheirWay } from '@/shell/draftFlush';
import { getPromptDraft, unsavedDrafts, type PromptPlace } from '@/shell/sessionDrafts';
import { useAppStore } from '@/store/appStore';
import { RemoteNewThreadComposer, RemoteThreadCanvas } from './RemoteThreadCanvas';

const env = (globalThis as { process?: { env: Record<string, string | undefined> } }).process?.env ?? {};
const FROM = Number(env.WALK_FROM ?? 1);
const SEEDS = Number(env.WALK_SEEDS ?? 60);
const STEPS = Number(env.WALK_STEPS ?? 60);

const host = (deviceId: string): RemoteHostStateDto => ({
  deviceId,
  name: deviceId,
  host: `${deviceId}.tail.ts.net`,
  url: `http://${deviceId}.tail.ts.net:8790`,
  online: true,
  appAvailable: true,
  features: ['chats', 'code', 'devices', 'terminal'],
  revision: 4,
  chats: [],
  agents: [{ id: 'acp:claude', name: 'Claude Code', running: 0 }],
  projects: [{ id: 'brulion', name: 'brulion', path: '/home/jan/brulion' }],
});

type Place =
  | { kind: 'thread'; device: string; path: string }
  | { kind: 'start'; device: string; project: string };
const keyOf = (p: Place) => (p.kind === 'thread' ? `${p.device}|t|${p.path}` : `${p.device}|s|${p.project}`);
const promptPlace = (p: Place): PromptPlace =>
  p.kind === 'thread'
    ? { of: 'remoteThread', deviceId: p.device, path: p.path }
    : { of: 'remoteStart', deviceId: p.device, project: p.project };

interface Sent {
  place: Place;
  text: string;
  resolve: (v: unknown) => void;
  reject: (e: unknown) => void;
}

const settle = (n = 6) =>
  act(async () => {
    for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
  });

function rng(seed: number) {
  let s = seed * 2654435761;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

beforeEach(async () => {
  window.localStorage.clear();
  await loadLanguage('en');
  useAppStore.setState({ language: 'en' });
});
const hanging: Array<() => void> = [];
afterEach(async () => {
  await act(async () => hanging.splice(0).forEach((f) => f()));
  await settle();
  cleanup();
  expect(draftSavesOnTheirWay()).toEqual([]);
  useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked: false } }));
  delete window.__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

const totals: Record<string, number> = {};

for (let seed = FROM; seed < FROM + SEEDS; seed++) {
  it(`seed ${seed}`, async () => {
    const random = rng(seed);
    const pick = <T,>(xs: T[]): T => xs[Math.floor(random() * xs.length)]!;
    const places: Place[] = [
      { kind: 'thread', device: `d${seed}a`, path: 'AI/Żółw.md' },
      { kind: 'thread', device: `d${seed}a`, path: 'AI/Ćma.md' },
      { kind: 'thread', device: `d${seed}b`, path: 'AI/Żółw.md' },
      { kind: 'start', device: `d${seed}a`, project: '' },
      { kind: 'start', device: `d${seed}a`, project: 'brulion' },
    ];
    const onWay: Sent[] = [];
    /** What each thread was told. */
    const told = new Map<string, string[]>();
    let nextWord = 1;
    let nextPath = 1;
    const words: Array<{ id: string; home: string }> = [];
    const log: string[] = [];
    const wrong: string[] = [];
    window.__TAURI_INTERNALS__ = {
      invoke: ((cmd: string, args: Record<string, unknown> = {}) => {
        if (cmd === 'acp_remote_thread_read') {
          if (Number(args.waitSecs ?? 0) > 0) return new Promise(() => {});
          return Promise.resolve({
            deviceId: args.deviceId,
            path: args.path,
            revision: 4,
            chat: { path: args.path, name: String(args.path).slice(3, -3), state: 'idle', project: 'brulion', worktree: '/w', messages: 0 },
            messages: [],
            pageLoaded: true,
          });
        }
        if (cmd === 'acp_remote_thread_send' || cmd === 'acp_remote_thread_start') {
          const flat = { ...args, ...((args.params ?? args.request ?? {}) as Record<string, unknown>) };
          return new Promise((resolve, reject) => {
            const place: Place =
              cmd === 'acp_remote_thread_send'
                ? { kind: 'thread', device: String(flat.deviceId), path: String(flat.path) }
                : { kind: 'start', device: String(flat.deviceId), project: String(shown && shown.kind === 'start' ? shown.project : '?') };
            onWay.push({ place, text: String(flat.text), resolve, reject });
            hanging.push(() => reject(new Error('koniec')));
          });
        }
        return Promise.resolve({ ok: true, branches: [] });
      }) as never,
      convertFileSrc: (p: string) => p,
      transformCallback: () => 1,
      unregisterCallback: () => {},
    } as never;

    let shown: Place | null = null;
    let view: ReturnType<typeof render> | null = null;
    const started: string[] = [];
    const element = (p: Place) =>
      p.kind === 'thread' ? (
        <RemoteThreadCanvas host={host(p.device)} path={p.path} onBack={() => {}} onRefreshOverview={() => {}} onNotify={() => {}} />
      ) : (
        <RemoteNewThreadComposer
          host={host(p.device)}
          initialProject={p.project}
          onCancel={() => {}}
          onNotify={() => {}}
          onStarted={(deviceId, path) => started.push(`${deviceId}|t|${path}`)}
        />
      );
    const field = () =>
      screen.queryByTestId<HTMLTextAreaElement>(
        shown?.kind === 'thread' ? 'remote-composer-input' : 'remote-new-prompt-input',
      );
    const isLocked = () => useAppStore.getState().lockStatus.locked;
    const count = (what: string) => (totals[what] = (totals[what] ?? 0) + 1);
    const show = async (p: Place) => {
      shown = p;
      if (view) view.rerender(element(p));
      else view = render(element(p));
      await settle();
    };
    await show(places[0]!);

    for (let step = 0; step < STEPS && wrong.length === 0; step++) {
      const doing = pick(
        ['type', 'type', 'type', 'type', 'send', 'send', 'accept', 'refuse', 'show', 'show', 'leave', 'lock', 'unlock'].filter(
          (s) =>
            s === 'unlock' ? isLocked() :
            s === 'lock' ? !isLocked() :
            s === 'accept' || s === 'refuse' ? onWay.length > 0 :
            isLocked() ? false :
            s === 'type' || s === 'send' || s === 'leave' ? shown !== null : true,
        ),
      );
      count(doing);
      if (doing === 'show') {
        const p = pick(places);
        log.push(`show ${keyOf(p)}`);
        await show(p);
      } else if (doing === 'leave') {
        log.push('leave');
        view!.unmount();
        view = null;
        shown = null;
        await settle();
      } else if (doing === 'type') {
        const id = `w${nextWord++}`;
        const now = field()!.value;
        log.push(`type ${id} in ${keyOf(shown!)} «${now}»`);
        words.push({ id, home: keyOf(shown!) });
        fireEvent.change(field()!, { target: { value: now ? `${now} ${id}` : id } });
        await settle(2);
        if (!field()!.value.split(/\s+/).includes(id)) wrong.push(`${id} was swallowed`);
      } else if (doing === 'send') {
        log.push(`send «${field()!.value}» in ${keyOf(shown!)}`);
        const before = onWay.length;
        // Twice: the second press must do nothing.
        fireEvent.submit(field()!.closest('form')!);
        fireEvent.submit(field()!.closest('form')!);
        await settle();
        if (onWay.length > before + 1) wrong.push('sent twice');
        for (const s of onWay.slice(before)) {
          if (keyOf(s.place) !== keyOf(shown!)) wrong.push(`sent to ${keyOf(s.place)} from ${keyOf(shown!)}`);
        }
      } else if (doing === 'accept') {
        const s = onWay.splice(Math.floor(random() * onWay.length), 1)[0]!;
        log.push(`accept «${s.text}» of ${keyOf(s.place)}`);
        if (s.place.kind === 'thread') {
          const k = keyOf(s.place);
          told.set(k, [...(told.get(k) ?? []), ...s.text.split(/\s+/)]);
          await act(async () => s.resolve({ ok: true, path: (s.place as { path: string }).path }));
        } else {
          const p: Place = { kind: 'thread', device: s.place.device, path: `AI/Nowy ${nextPath++}.md` };
          const from = keyOf(s.place);
          places.push(p);
          told.set(keyOf(p), s.text.split(/\s+/));
          for (const w of words) if (w.home === from) w.home = keyOf(p);
          await act(async () => s.resolve({ ok: true, path: p.path }));
        }
        await settle();
      } else if (doing === 'refuse') {
        const s = onWay.splice(Math.floor(random() * onWay.length), 1)[0]!;
        log.push(`refuse «${s.text}» of ${keyOf(s.place)}`);
        await act(async () => s.reject(new Error('Host śpi')));
        await settle();
      } else {
        const locked = doing === 'lock';
        log.push(doing);
        await act(async () => useAppStore.setState((st) => ({ lockStatus: { ...st.lockStatus, locked } })));
        await settle(2);
      }

      const text = new Map(places.map((p) => [keyOf(p), getPromptDraft(promptPlace(p)).text] as const));
      for (const w of words) {
        const at = [
          ...[...text].filter(([, v]) => v.split(/\s+/).includes(w.id)).map(([k]) => `field ${k}`),
          ...[...told].filter(([, v]) => v.includes(w.id)).map(([k]) => `told ${k}`),
        ];
        const twice = [...text.values()].some((v) => v.split(/\s+/).filter((x) => x === w.id).length > 1);
        if (at.length !== 1 || twice) wrong.push(`${w.id} of ${w.home} is at [${at.join(', ')}]${twice ? ' twice' : ''}`);
        else if (!at[0]!.endsWith(` ${w.home}`)) wrong.push(`${w.id} of ${w.home} is at ${at[0]}`);
      }
      const asked = unsavedDrafts().filter((d) => d.kind === 'prompt' || d.kind === 'newPrompt').length;
      const full = [...text.values()].filter((v) => v.trim()).length;
      if (asked !== full) wrong.push(`a quit asks about ${asked}, ${full} fields hold a text`);
      if (isLocked() && shown) {
        const seen = `${document.body.textContent} ${[...document.querySelectorAll<HTMLInputElement>('input,textarea')].map((e) => e.value).join(' ')}`;
        for (const w of words) if (new RegExp(`\\b${w.id}\\b`).test(seen)) wrong.push(`${w.id} is shown behind the lock`);
      }
    }
    if (seed === FROM + SEEDS - 1) console.log('REMOTE TOTALS', JSON.stringify({ ...totals, seeds: SEEDS }));
    if (wrong.length) throw new Error(`${wrong.join('\n')}\n--- steps\n${log.map((l, i) => `${i}. ${l}`).join('\n')}`);
  }, 60_000);
}
