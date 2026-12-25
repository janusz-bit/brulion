// Scratch: a random walk over what can happen to a text written to an agent (desktop agents, ACP).
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterAll, afterEach, beforeEach, describe, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type AgentThread,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import {
  clearAllSessionDrafts,
  getOutgoingLine,
  getPromptDraft,
  unsavedDrafts,
  type PromptPlace,
} from '@/shell/sessionDrafts';
import { UnsavedSourceQuestion } from '@/shell/UnsavedSourceQuestion';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';

const state = useAppStore.getState;
const SEEDS = Number(process.env.WALK_SEEDS ?? 40);
const FROM = Number(process.env.WALK_FROM ?? 1);
const STEPS = Number(process.env.WALK_STEPS ?? 45);
const EVENT_FIRST = process.env.WALK_EVENT_FIRST === '1';

function rng(seed: number) {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function nativeStub(cmd: string): unknown {
  switch (cmd) {
    case 'ai_get_config':
      return { provider: 'none', baseUrl: '', model: '', hasApiKey: false, systemPrompt: '', effectiveModel: '' };
    case 'schedule_list':
      return { rules: [], dueCount: 0 };
    case 'webhook_list':
      return { listenerEnabled: false, listenerRunning: false, listenPort: 39481, baseUrl: 'http://127.0.0.1:39481', hooks: [] };
    case 'secret_drop_list_or_discard':
      return { drops: [], discardedCount: 0 };
    case 'agent_limits_status':
      return { accounts: [] };
    case 'acp_remote_overview':
      return { devices: [] };
    case 'acp_thread_session':
      return { linked: false, pendingApprovals: [] };
    case 'code_projects_list':
      return [];
    case 'code_threads_list':
      return { threads: [] };
    default:
      return {};
  }
}

const A = '/home/jan/Notatnik żółty';
const B = '/home/jan/Drugi żółty';
const beat = () => act(() => new Promise((r) => setTimeout(r, 0)));
const settle = async () => {
  for (let i = 0; i < 4; i++) await beat();
};

interface Held {
  notebook: string;
  args: { threadId?: string; prompt: string; project?: string; deliveryMode?: string };
  resolve: (v: unknown) => void;
  reject: (e: unknown) => void;
  afterDeletion: boolean;
}

interface Tok {
  id: string;
  notebook: string;
  threadId: string | null;
  start: string | null;
  dropped?: string;
  /** The thread it was in last. */
  at?: string;
}

class World {
  lists: Record<string, AgentThread[]> = { [A]: [], [B]: [] };
  held: Held[] = [];
  listeners = new Set<(event: ShellEvent) => void>();
  toks: Tok[] = [];
  deletedHere = new Set<string>();
  deletedElsewhere = new Set<string>();
  everThreads: Array<{ notebook: string; id: string }> = [];
  problems: string[] = [];
  log: string[] = [];
  nextThread = 1;
  nextTok = 1;
  nextMsg = 1;
  refusals = 0;
  shell = A;
  locked = false;

  copy(notebook: string) {
    return this.lists[notebook]!.map((th) => ({ ...th, messages: th.messages.map((m) => ({ ...m })) }));
  }
  make(notebook: string, project: string, title: string, id = `t${this.nextThread++}`): AgentThread {
    const th: AgentThread = {
      id,
      title,
      project,
      model: 'Claude Sonnet',
      mode: 'notes',
      state: 'idle',
      updatedAgo: '10:00',
      updatedAtMs: 1_765_000_000_000 + this.nextThread,
      unread: false,
      changedFilesCount: 0,
      messages: [],
    };
    this.lists[notebook]!.unshift(th);
    if (!this.everThreads.some((x) => x.id === id)) this.everThreads.push({ notebook, id });
    return th;
  }
  say(notebook: string, id: string, text: string) {
    const list = this.lists[notebook]!;
    const at = list.findIndex((th) => th.id === id);
    list[at] = {
      ...list[at]!,
      messages: [...list[at]!.messages, { id: `m${this.nextMsg++}`, role: 'user', text, timestamp: '10:00' }],
    };
  }
  emit(id: string) {
    for (const l of this.listeners) {
      l({ type: 'agent.status', threadId: id, state: 'idle', waitingCount: 0, runningCount: 0 } as unknown as ShellEvent);
    }
  }
}

async function start(world: World) {
  let nextId = 1;
  window.__TAURI_INTERNALS__ = {
    invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
      if (cmd === 'plugin:event|listen') return nextId++;
      if (cmd === 'plugin:event|unlisten') return undefined;
      if (cmd === 'acp_thread_send') {
        const a = args as unknown as Held['args'];
        const afterDeletion = Boolean(a.threadId && world.deletedHere.has(a.threadId));
        if (afterDeletion) world.problems.push(`sent to the deleted thread ${a.threadId}: ${a.prompt}`);
        return new Promise((resolve, reject) => {
          world.held.push({ notebook: world.shell, args: a, resolve, reject, afterDeletion });
        });
      }
      return nativeStub(cmd);
    }),
    convertFileSrc: vi.fn((p: string) => p),
    transformCallback: vi.fn(() => nextId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  const base = createMockTransport({ language: 'en', platform: 'linux' });
  const transport: RpcTransport = {
    kind: 'tauri',
    call: (async (method: string, params: Record<string, unknown>) => {
      const raw = base.call as (m: string, p: unknown) => Promise<unknown>;
      if (method === 'agents.list') {
        const res = (await raw(method, params)) as Record<string, unknown>;
        return { ...res, threads: world.copy(world.shell), devices: [], waitingCount: 0, runningCount: 0 };
      }
      if (method === 'agents.delete') {
        const list = world.lists[world.shell]!;
        const at = list.findIndex((th) => th.id === params.threadId);
        if (at >= 0) list.splice(at, 1);
        return { deleted: at >= 0, threadId: params.threadId };
      }
      if (method === 'agents.rename') {
        const list = world.lists[world.shell]!;
        const at = list.findIndex((th) => th.id === params.threadId);
        if (at < 0) throw new Error('no such thread');
        list[at] = { ...list[at]!, title: params.title as string };
        return { thread: { ...list[at]! } };
      }
      if (method === 'agents.send') {
        const id = params.threadId as string | undefined;
        let th = world.lists[world.shell]!.find((x) => x.id === id);
        if (!th) th = world.make(world.shell, (params.project as string) ?? 'Notes', 'Nowy wątek', id);
        if (typeof params.message === 'string' && params.message.trim()) {
          world.say(world.shell, th.id, params.message);
        }
        return { thread: { ...world.lists[world.shell]!.find((x) => x.id === th!.id)! } };
      }
      return raw(method, params);
    }) as RpcTransport['call'],
    subscribe(listener) {
      world.listeners.add(listener as (event: ShellEvent) => void);
      const off = base.subscribe(listener);
      return () => {
        world.listeners.delete(listener as (event: ShellEvent) => void);
        off();
      };
    },
  };
  await state().bootstrap(new BrulionClient(transport));
  useAppStore.setState({
    language: 'en',
    vaultPath: A,
    agentThreads: world.copy(A),
    activeThreadId: world.lists[A]![0]?.id ?? null,
    activeProjectFilter: null,
  });
}

const field = () => screen.queryByTestId<HTMLTextAreaElement>('chat-composer-input');

/** Every place a text can stand in. */
function places(world: World): Array<{ name: string; place: PromptPlace; notebook: string }> {
  const out: Array<{ name: string; place: PromptPlace; notebook: string }> = [];
  for (const { notebook, id } of world.everThreads) {
    out.push({ name: `thread ${id}`, notebook, place: { of: 'thread', vaultPath: notebook, threadId: id } });
  }
  for (const notebook of [A, B]) {
    for (const project of ['', 'Notes', 'Alfa', 'Beta', 'scratch']) {
      out.push({ name: `start «${project}»`, notebook, place: { of: 'start', vaultPath: notebook, project } });
    }
  }
  return out;
}

function whereIs(world: World, tok: Tok) {
  const found: Array<{ kind: 'field' | 'line' | 'server'; notebook: string; name: string }> = [];
  const has = (text: string) => text.split(/\s+/).includes(tok.id);
  const times = (text: string) => text.split(/\s+/).filter((w) => w === tok.id).length;
  for (const { name, place, notebook } of places(world)) {
    const text = getPromptDraft(place).text;
    for (let i = 0; i < times(text); i++) found.push({ kind: 'field', notebook, name });
    const line = getOutgoingLine(place);
    if (line) {
      line.messages.forEach((m, i) => {
        if (has(m.text) && !(i === 0 && line.isFirstTaken)) found.push({ kind: 'line', notebook, name });
      });
    }
  }
  for (const notebook of [A, B]) {
    for (const th of world.lists[notebook]!) {
      for (const m of th.messages) {
        for (let i = 0; i < times(m.text); i++) {
          found.push({ kind: 'server', notebook, name: `thread ${th.id} (${th.project})` });
        }
      }
    }
  }
  return found;
}

function check(world: World) {
  const wrong = (text: string) => world.problems.push(text);
  for (const tok of world.toks) {
    const at = whereIs(world, tok);
    const show = at.map((x) => `${x.kind}@${x.notebook === A ? 'A' : 'B'}/${x.name}`).join(' + ');
    if (tok.dropped) {
      if (at.length > 0 && at.some((x) => x.kind !== 'server')) wrong(`${tok.id} came back though ${tok.dropped}: ${show}`);
      continue;
    }
    if (at.length === 0) {
      const gone = (tok.threadId ?? tok.at) !== undefined && world.deletedElsewhere.has((tok.threadId ?? tok.at)!);
      if (!gone) wrong(`${tok.id} is lost (typed in ${tok.threadId ?? `start «${tok.start}»`})`);
      continue;
    }
    const inThread = /^thread (\S+)/.exec(at[0]!.name)?.[1];
    if (inThread) tok.at = inThread;
    if (at.length > 1) wrong(`${tok.id} is there ${at.length} times: ${show}`);
    for (const x of at) {
      if (x.notebook !== tok.notebook) wrong(`${tok.id} is in another notebook: ${show}`);
      if (tok.threadId && !x.name.startsWith(`thread ${tok.threadId}`)) {
        wrong(`${tok.id} written to ${tok.threadId} is at ${show}`);
      }
      if (tok.start !== null) {
        const m = /^thread (\S+)/.exec(x.name);
        if (m) {
          const th = world.lists[x.notebook]!.find((t) => t.id === m[1]);
          const wanted = tok.start === '' ? 'Notes' : tok.start;
          if (th && th.project !== wanted) wrong(`${tok.id} for «${tok.start}» went to ${th.id} of ${th.project}`);
          if (th?.title === 'Cudzy') wrong(`${tok.id} for «${tok.start}» went to a thread from elsewhere`);
        }
      }
    }
  }
  // Order of what each thread was told.
  for (const notebook of [A, B]) {
    for (const th of world.lists[notebook]!) {
      const said = th.messages.flatMap((m) => m.text.split(/\s+/).filter((w) => /^w\d+$/.test(w)));
      const own = said.filter((w) => world.toks.find((x) => x.id === w)?.threadId === th.id);
      const sorted = [...own].sort((a, b) => Number(a.slice(1)) - Number(b.slice(1)));
      if (world.refusals === 0 && own.join() !== sorted.join()) wrong(`${th.id} was told ${own.join(' ')}`);
    }
  }
  if (state().lockStatus.locked) {
    const shown = document.body.textContent ?? '';
    const typed = [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('textarea, input')]
      .map((el) => el.value)
      .join(' ');
    for (const tok of world.toks) {
      const isSaid = whereIs(world, tok).some((x) => x.kind === 'server');
      if (!isSaid && new RegExp(`\\b${tok.id}\\b`).test(`${shown} ${typed}`)) wrong(`${tok.id} is shown behind the lock`);
    }
  }
  // A quit asks about every text that is nowhere else.
  const asked = new Set(unsavedDrafts().map((d) => `${d.vaultPath}|${d.threadId ?? `start ${d.project}`}`));
  const needed = new Set<string>();
  for (const tok of world.toks) {
    for (const x of whereIs(world, tok)) {
      if (x.kind === 'server') continue;
      const thread = /^thread (\S+)/.exec(x.name)?.[1];
      const project = /«(.*)»/.exec(x.name)?.[1];
      needed.add(`${x.notebook}|${thread ?? `start ${project}`}`);
    }
  }
  for (const n of needed) if (!asked.has(n)) wrong(`a quit does not ask about ${n}`);
  for (const n of asked) if (!needed.has(n)) wrong(`a quit asks about ${n}, where nothing is`);
}

async function walk(seed: number): Promise<World> {
  const random = rng(seed);
  const pick = <T,>(xs: T[]): T => xs[Math.floor(random() * xs.length)]!;
  const world = new World();
  if (random() < 0.6) {
    world.make(A, 'Notes', 'Ogród');
    if (random() < 0.7) world.make(A, 'Alfa', 'Dom');
  }
  if (random() < 0.5) world.make(B, 'Notes', 'Inny');
  await start(world);
  let view: ReturnType<typeof render> | null = null;
  const open = () => {
    view = render(
      <>
        <AgentsView />
        <UnsavedSourceQuestion />
      </>,
    );
  };
  open();
  await settle();

  const shownPlace = () => {
    const { agentThreads, activeThreadId, activeProjectFilter } = state();
    const filtered = activeProjectFilter
      ? agentThreads.filter((th) => th.project === activeProjectFilter)
      : agentThreads;
    const active = filtered.find((th) => th.id === activeThreadId) ?? filtered[0] ?? null;
    return { threadId: active?.id ?? null, start: active ? null : activeProjectFilter ?? '' };
  };

  const answerOne = async (how: 'accept' | 'refuse') => {
    const before = field()?.value ?? '';
    const beforePlace = shownPlace();
    await answerOneOnly(how);
    const after = field()?.value ?? '';
    if (process.env.WALK_HAND === '1' && view && !world.locked && before.trim() && !after.includes(before)) {
      world.problems.push(
        `while «${before}» was being written in ${JSON.stringify(beforePlace)} the composer went to ${JSON.stringify(shownPlace())} «${after}»`,
      );
    }
  };
  const answerOneOnly = async (how: 'accept' | 'refuse') => {
    const at = Math.floor(random() * world.held.length);
    const [h] = world.held.splice(at, 1);
    if (!h) return;
    const { args } = h;
    if (how === 'refuse' || h.notebook !== world.shell || world.locked) {
      world.refusals++;
      world.log.push(`  refused: ${args.prompt} -> ${args.threadId ?? 'new'}`);
      await act(async () => h.reject('Żółw odmawia'));
      await settle();
      return;
    }
    let id = args.threadId;
    let th = world.lists[h.notebook]!.find((x) => x.id === id);
    if (!th) {
      th = world.make(h.notebook, args.project ?? 'Notes', args.prompt.slice(0, 20), id);
      id = th.id;
    }
    if (EVENT_FIRST) {
      await act(async () => world.emit(id!));
      await settle();
    }
    world.say(h.notebook, id!, args.prompt);
    world.log.push(`  accepted: ${args.prompt} -> ${id} (${th.project})`);
    await act(async () => {
      if (random() < 0.5) world.emit(id!);
      h.resolve({
        routed: true,
        sessionId: `s-${id}`,
        threadId: id,
        agentId: 'claude',
        agentName: 'Claude Code',
        queued: args.deliveryMode === 'queue',
        needsAcpSetup: false,
      });
    });
    await settle();
    act(() => useAppStore.setState({ activeAiStream: null, runningAgentsCount: 0 }));
    await settle();
  };

  type Op = [number, string, () => Promise<void> | void];
  const ops = (): Op[] => {
    const el = view ? field() : null;
    const canType = Boolean(el) && !world.locked && !el!.disabled;
    const list = world.lists[world.shell]!;
    return [
      [canType ? 10 : 0, 'type', async () => {
        const tok: Tok = { id: `w${world.nextTok++}`, notebook: world.shell, ...shownPlace() };
        const before = el!.value;
        world.toks.push(tok);
        world.log[world.log.length - 1] += ` ${tok.id} in ${tok.threadId ?? `start «${tok.start}»`}`;
        const value = before ? `${before} ${tok.id}` : tok.id;
        fireEvent.change(el!, { target: { value } });
        if (field()!.value !== value) world.problems.push(`typed «${value}», shown «${field()!.value}»`);
      }],
      [canType && el!.value.trim() ? 8 : 0, 'send', async () => {
        const button = screen.queryByTestId<HTMLButtonElement>('chat-send');
        world.log[world.log.length - 1] += ` «${el!.value}» from ${JSON.stringify(shownPlace())}`;
        if (button && !button.disabled) fireEvent.click(button);
        await settle();
      }],
      [world.held.length ? 6 : 0, 'accept', () => answerOne('accept')],
      [world.held.length ? 3 : 0, 'refuse', () => answerOne('refuse')],
      [list.length && !world.locked ? 5 : 0, 'select', async () => {
        const th = pick(list);
        world.log[world.log.length - 1] += ` ${th.id}`;
        act(() => state().selectAgentThread(th.id));
      }],
      [!world.locked ? 3 : 0, 'filter', async () => {
        const p = pick<string | null>([null, 'Notes', 'Alfa', 'Beta']);
        world.log[world.log.length - 1] += ` ${p}`;
        act(() => state().setActiveProjectFilter(p));
      }],
      [view && !world.locked ? 2 : 0, 'new thread', async () => {
        const button = screen.queryByTestId('agents-new-note-thread-btn') ?? screen.queryByTestId('agents-empty-new-thread-btn');
        if (button) fireEvent.click(button);
        await settle();
      }],
      [list.length && !world.locked ? 2 : 0, 'rename', async () => {
        const th = pick(list);
        await act(async () => void (await state().renameAgentThread(th.id, `Żywopłot ${world.nextMsg++}`)));
      }],
      [list.length && !world.locked ? 2 : 0, 'delete', async () => {
        const th = pick(list);
        world.log[world.log.length - 1] += ` ${th.id}`;
        // What stands in its field, and what is on its way to it, goes with it.
        const at = (tok: Tok) => whereIs(world, tok);
        const going = world.toks.filter((tok) => at(tok).some((x) => x.name.startsWith(`thread ${th.id}`) && x.notebook === world.shell));
        world.deletedHere.add(th.id);
        for (const tok of going) tok.dropped = `${th.id} was deleted`;
        await act(async () => void (await state().deleteAgentThread(th.id)));
        await settle();
      }],
      [list.length ? 1 : 0, 'delete elsewhere', async () => {
        const th = pick(list);
        world.log[world.log.length - 1] += ` ${th.id}`;
        for (const tok of world.toks) {
          if (whereIs(world, tok).some((x) => x.kind === 'server' && x.name.startsWith(`thread ${th.id} `))) {
            tok.dropped = `${th.id} was deleted elsewhere`;
          }
        }
        world.deletedElsewhere.add(th.id);
        list.splice(list.indexOf(th), 1);
        await act(async () => world.emit(th.id));
        await settle();
      }],
      [1, 'thread from elsewhere', async () => {
        const th = world.make(world.shell, pick(['Notes', 'Alfa']), 'Cudzy');
        world.say(world.shell, th.id, 'z wiersza poleceń');
        await act(async () => world.emit(th.id));
        await settle();
      }],
      [view ? 1 : 4, view ? 'leave the view' : 'open the view', async () => {
        if (view) {
          view.unmount();
          view = null;
        } else open();
        await settle();
      }],
      [!world.locked ? 2 : 0, 'other notebook', async () => {
        const to = world.shell === A ? B : A;
        world.shell = to;
        act(() =>
          useAppStore.setState({ vaultPath: to, agentThreads: [], activeThreadId: null, activeProjectFilter: null, activeAiStream: null }),
        );
        if (random() < 0.5) await beat();
        act(() =>
          useAppStore.setState({ agentThreads: world.copy(to), activeThreadId: world.lists[to]![0]?.id ?? null }),
        );
        await settle();
      }],
      [world.locked ? 6 : 1, world.locked ? 'unlock' : 'lock', async () => {
        world.locked = !world.locked;
        act(() => useAppStore.setState({ lockStatus: { ...state().lockStatus, locked: world.locked } }));
        await settle();
      }],
    ];
  };

  for (let i = 0; i < STEPS && world.problems.length === 0; i++) {
    const all = ops().filter(([w]) => w > 0);
    let r = random() * all.reduce((sum, [w]) => sum + w, 0);
    const op = all.find(([w]) => (r -= w) < 0) ?? all[all.length - 1]!;
    world.log.push(`${i}. ${op[1]}`);
    await op[2]();
    await beat();
    check(world);
  }
  // Nothing is left hanging for the next walk.
  for (let i = 0; i < 50 && world.held.length > 0; i++) {
    const h = world.held.shift()!;
    await act(async () => h.reject('koniec'));
    await settle();
  }
  return world;
}

beforeEach(async () => {
  window.localStorage.clear();
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  await loadLanguage('en');
});

afterEach(() => {
  cleanup();
  state().dispose();
  clearAllSessionDrafts();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown }).__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

const totals: Record<string, number> = {};
describe('a random walk', () => {
  afterAll(() => console.log('TOTALS', JSON.stringify(totals)));
  for (let seed = FROM; seed < FROM + SEEDS; seed++) {
    it(`seed ${seed}`, async () => {
      const world = await walk(seed);
      for (const line of world.log) {
        const what = /^\d+\. ([a-z ]+?)(?: [w«t{]|$| (?:Notes|Alfa|Beta|null)$)/.exec(line)?.[1] ?? line.trim().split(':')[0]!;
        totals[what] = (totals[what] ?? 0) + 1;
      }
      totals.tokens = (totals.tokens ?? 0) + world.toks.length;
      totals.dropped = (totals.dropped ?? 0) + world.toks.filter((x) => x.dropped).length;
      if (world.problems.length > 0) {
        throw new Error(`${world.problems.join('\n')}\n--- steps\n${world.log.join('\n')}`);
      }
    }, 60_000);
  }
});
