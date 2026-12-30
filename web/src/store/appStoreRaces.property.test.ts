import * as fc from 'fast-check';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type EncryptionStatusResult,
  type PageDetail,
  type RpcMethodName,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { createAnswerOrder, createLatestWins, type AnswerTicket, type LatestTicket } from '@/utils/latestWins';
import { useAppStore } from './appStore';

const NUM_RUNS = Number(process.env.BRULION_FC_RUNS ?? 60);
const SEED = Number(process.env.BRULION_FC_SEED ?? 0x4252554c);
const FC_PARAMS = { numRuns: NUM_RUNS, seed: SEED } as const;

interface HeldCall {
  id: number;
  method: string;
  pageId: string;
  vaultPath: string;
  resolve: (value?: unknown) => void;
  reject: (err: unknown) => void;
}

interface ControlledEnv {
  client: BrulionClient;
  vaultPath: () => string;
  setVaultPath: (path: string) => void;
  emit: (event: ShellEvent) => void;
  held: HeldCall[];
  releaseCall: (call: HeldCall) => Promise<void>;
  failCall: (call: HeldCall, message: string) => Promise<void>;
  setPageResponse: (pageId: string, page: PageDetail) => void;
  setEncryptionStatus: (pageId: string, status: EncryptionStatusResult) => void;
  setLocked: (locked: boolean) => void;
}

async function flushMicrotasks(rounds = 12): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    await Promise.resolve();
  }
}

function makeUnlockedEncryptedPage(id: string, title: string, secret: string): PageDetail {
  return {
    id,
    title,
    content: `# ${title}\n\n- ${secret}\n`,
    blocks: [{ id: `${id}-b1`, text: secret } as unknown as PageDetail['blocks'][number]],
    encrypted: true,
    unlocked: true,
    favorite: false,
    folderId: 'root',
    folderName: 'Notatki',
    mode: 'document' as PageDetail['mode'],
    properties: [{ key: 'sekret', value: secret } as unknown as PageDetail['properties'][number]],
    tags: ['tajne'],
    updatedAt: '2026-12-30T05:00:00Z',
  };
}

function makePlainPage(id: string, title: string, body: string): PageDetail {
  return {
    id,
    title,
    content: `# ${title}\n\n- ${body}\n`,
    blocks: [{ id: `${id}-b1`, text: body } as unknown as PageDetail['blocks'][number]],
    encrypted: false,
    unlocked: true,
    favorite: false,
    folderId: 'root',
    folderName: 'Notatki',
    mode: 'document' as PageDetail['mode'],
    properties: [],
    tags: [],
    updatedAt: '2026-12-30T05:00:00Z',
  };
}

function makeEncryptionStatus(pageId: string, isUnlocked: boolean): EncryptionStatusResult {
  return {
    pageId,
    path: pageId,
    hint: 'podpowiedź',
    isEncryptedNote: true,
    isUnlocked,
    keyringCount: isUnlocked ? 1 : 0,
    inlineSpans: [],
  };
}

function createControlledEnv(options: {
  holdMethods: readonly string[];
  initialVaultPath?: string;
}): ControlledEnv {
  const base = createMockTransport();
  const baseCall = base.call as (method: string, params: Record<string, unknown>) => Promise<unknown>;
  const listeners = new Set<(event: ShellEvent) => void>();
  const held: HeldCall[] = [];
  const pageOverrides = new Map<string, PageDetail>();
  const encOverrides = new Map<string, EncryptionStatusResult>();
  const holdSet = new Set(options.holdMethods);
  let currentVaultPath = options.initialVaultPath ?? '/notes/zeszyt-a';
  let locked = false;
  let nextId = 1;

  const emit = (event: ShellEvent) => {
    for (const listener of listeners) listener(event);
  };

  const computeResponse = async (
    method: string,
    params: Record<string, unknown>,
  ): Promise<unknown> => {
    const pageId = typeof params.pageId === 'string' ? params.pageId : '';
    if (method === 'lock.status') {
      const baseStatus = (await baseCall('lock.status', {})) as Record<string, unknown>;
      return { ...baseStatus, locked, keyringCount: locked ? 0 : (baseStatus.keyringCount ?? 0) };
    }
    if (method === 'page.read' && pageOverrides.has(pageId)) {
      return pageOverrides.get(pageId)!;
    }
    if (method === 'encryption.status' && encOverrides.has(pageId)) {
      return encOverrides.get(pageId)!;
    }
    if (method === 'encryption.lockNote') {
      return { ok: true, keyringCount: 0 };
    }
    if (method === 'page.backlinks') {
      return { linked: [], unlinked: [], outgoing: [], outgoingUnlinked: [] };
    }
    if (method === 'page.outline') {
      return { items: [] };
    }
    if (method === 'page.richBlocks') {
      return null;
    }
    if (method === 'stats.summary') {
      return null;
    }
    if (method === 'comments.list') {
      return null;
    }
    return baseCall(method, params);
  };

  const transport: RpcTransport = {
    kind: base.kind,
    call: ((method: RpcMethodName, rawParams: Record<string, unknown>) => {
      if (!holdSet.has(method)) {
        return computeResponse(method, rawParams);
      }
      const capturedVault = currentVaultPath;
      const pageId = typeof rawParams.pageId === 'string' ? rawParams.pageId : '';
      return new Promise<unknown>((resolve, reject) => {
        held.push({
          id: nextId++,
          method,
          pageId,
          vaultPath: capturedVault,
          resolve: (override) => {
            if (override !== undefined) {
              resolve(override);
              return;
            }
            void computeResponse(method, rawParams).then(resolve, reject);
          },
          reject,
        });
      });
    }) as RpcTransport['call'],
    subscribe: (listener) => {
      const stop = base.subscribe(listener);
      listeners.add(listener);
      return () => {
        stop();
        listeners.delete(listener);
      };
    },
    dispose: () => base.dispose?.(),
  };

  return {
    client: new BrulionClient(transport),
    vaultPath: () => currentVaultPath,
    setVaultPath: (path: string) => {
      currentVaultPath = path;
    },
    emit,
    held,
    releaseCall: async (call: HeldCall) => {
      const idx = held.indexOf(call);
      if (idx >= 0) held.splice(idx, 1);
      call.resolve();
      await flushMicrotasks();
    },
    failCall: async (call: HeldCall, message: string) => {
      const idx = held.indexOf(call);
      if (idx >= 0) held.splice(idx, 1);
      call.reject(new Error(message));
      await flushMicrotasks();
    },
    setPageResponse: (pageId, page) => {
      pageOverrides.set(pageId, page);
    },
    setEncryptionStatus: (pageId, status) => {
      encOverrides.set(pageId, status);
    },
    setLocked: (nextLocked: boolean) => {
      locked = nextLocked;
    },
  };
}

/** Deterministic permutation using Lehmer-like index selection from generated choices. */
function permuteByIndices<T>(items: readonly T[], choices: readonly number[]): T[] {
  const pool = [...items];
  const out: T[] = [];
  for (let i = 0; pool.length > 0; i += 1) {
    const raw = choices[i % Math.max(1, choices.length)] ?? 0;
    const idx = Math.abs(raw) % pool.length;
    out.push(pool.splice(idx, 1)[0]!);
  }
  return out;
}

const POLISH_PAGES = [
  { id: 'zażółć.md', title: 'Zażółć gęślą jaźń' },
  { id: 'łąka-światło.md', title: 'Łąka i światło ąćęłńóśźż' },
  { id: 'przysłowie-ćma.md', title: 'Przysłowie ćmy' },
  { id: 'źródło-róża.md', title: 'Źródło róży' },
] as const;

const ENCRYPTED_PAGES = [
  { id: 'sejf-a.mdenc', title: 'Sejf żółwia', secret: 'TAJNE-ŻÓŁW-ąćęłńóśźż' },
  { id: 'sejf-b.mdenc', title: 'Klucz ćmy', secret: 'TAJNE-ĆMA-ĄĆĘŁŃÓŚŹŻ' },
  { id: 'sejf-c.mdenc', title: 'Hasło źródła', secret: 'TAJNE-ŹRÓDŁO-śźż' },
] as const;

describe('latestWins and answerOrder invariants (fast-check)', () => {
  it('createLatestWins keeps at most the latest epoch current across arbitrary interleavings', async () => {
    await fc.assert(
      fc.property(
        fc.array(fc.constantFrom('begin', 'watch', 'invalidate'), { minLength: 1, maxLength: 40 }),
        (ops) => {
          const guard = createLatestWins();
          const tickets: Array<{ id: number; ticket: LatestTicket; epoch: number }> = [];
          let epoch = 0;

          for (let i = 0; i < ops.length; i += 1) {
            const op = ops[i]!;
            if (op === 'begin') {
              epoch += 1;
              tickets.push({ id: i, ticket: guard.begin(), epoch });
            } else if (op === 'watch') {
              // watch() tracks the current epoch token (even immediately after invalidate()).
              tickets.push({ id: i, ticket: guard.watch(), epoch });
            } else {
              epoch += 1;
              guard.invalidate();
            }

            for (const entry of tickets) {
              expect(entry.ticket.isCurrent()).toBe(entry.epoch === epoch);
            }
          }
        },
      ),
      FC_PARAMS,
    );
  });

  it('createAnswerOrder accepts monotonic advances and rejects older answers after a newer one is shown', async () => {
    await fc.assert(
      fc.property(
        fc.array(
          fc.oneof(
            fc.constant({ kind: 'begin' as const }),
            fc.record({ kind: fc.constant('take' as const), pick: fc.integer({ min: 0, max: 100 }) }),
          ),
          { minLength: 1, maxLength: 50 },
        ),
        (ops) => {
          const order = createAnswerOrder();
          const tickets: Array<{ seq: number; ticket: AnswerTicket }> = [];
          let seq = 0;
          let maxAccepted = 0;

          for (const op of ops) {
            if (op.kind === 'begin') {
              seq += 1;
              tickets.push({ seq, ticket: order.begin() });
              continue;
            }
            if (tickets.length === 0) continue;
            const chosen = tickets[op.pick % tickets.length]!;
            const accepted = chosen.ticket.take();
            expect(accepted).toBe(chosen.seq >= maxAccepted);
            if (accepted) {
              maxAccepted = chosen.seq;
            }
          }
        },
      ),
      FC_PARAMS,
    );
  });
});

describe('appStore async race invariants (fast-check)', () => {
  const initial = useAppStore.getState();

  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    useAppStore.getState().dispose();
    useAppStore.setState(initial, true);
    vi.restoreAllMocks();
  });

  it('out-of-order openPage / navigate completions never override the final destination or jump line', async () => {
    await fc.assert(
      fc.asyncProperty(
        fc.array(
          fc.oneof(
            fc.record({
              kind: fc.constant('page' as const),
              pageIndex: fc.integer({ min: 0, max: POLISH_PAGES.length - 1 }),
              line: fc.option(fc.integer({ min: 1, max: 200 }), { nil: null }),
            }),
            fc.record({
              kind: fc.constant('dest' as const),
              destination: fc.constantFrom('tasks' as const, 'calendar' as const, 'search' as const),
            }),
          ),
          { minLength: 2, maxLength: 6 },
        ),
        fc.array(fc.integer({ min: 0, max: 100 }), { minLength: 1, maxLength: 24 }),
        async (ops, releaseChoices) => {
          const env = createControlledEnv({
            holdMethods: ['page.read', 'tabs.open'],
          });
          for (const p of POLISH_PAGES) {
            env.setPageResponse(p.id, makePlainPage(p.id, p.title, `Treść ${p.title}`));
          }

          await useAppStore.getState().bootstrap(env.client);
          useAppStore.setState({ refreshCoreData: vi.fn().mockResolvedValue(undefined) });
          await flushMicrotasks();

          const pendingNavs: Promise<void>[] = [];
          for (const op of ops) {
            if (op.kind === 'page') {
              const page = POLISH_PAGES[op.pageIndex]!;
              pendingNavs.push(
                useAppStore
                  .getState()
                  .openPage(page.id, op.line !== null ? { line: op.line } : undefined),
              );
            } else {
              pendingNavs.push(useAppStore.getState().navigate({ destination: op.destination }));
            }
            await flushMicrotasks(6);
          }

          // Release every held call in an arbitrary fuzzed order until all complete.
          let step = 0;
          while (env.held.length > 0) {
            const ordered = permuteByIndices(env.held, releaseChoices.slice(step));
            step += 1;
            const next = ordered[0]!;
            await env.releaseCall(next);
          }
          await Promise.all(pendingNavs);
          await flushMicrotasks();

          const last = ops[ops.length - 1]!;
          const state = useAppStore.getState();
          if (last.kind === 'page') {
            const expectedPage = POLISH_PAGES[last.pageIndex]!;
            expect(state.activeDestination).toBe('page');
            expect(state.activePageId).toBe(expectedPage.id);
            expect(state.activePage?.id).toBe(expectedPage.id);
            if (last.line !== null) {
              expect(state.pendingJumpLine).toEqual({
                pageId: expectedPage.id,
                line: last.line,
              });
            } else {
              expect(state.pendingJumpLine).toBeNull();
            }
          } else {
            expect(state.activeDestination).toBe(last.destination);
            expect(state.activePageId).toBeNull();
            expect(state.pendingJumpLine).toBeNull();
          }

          useAppStore.getState().dispose();
          useAppStore.setState(initial, true);
        },
      ),
      { numRuns: Math.min(NUM_RUNS, 20), seed: SEED },
    );
  });

  it('pre-lock encrypted page.read responses never leak decrypted content after lock.changed', async () => {
    await fc.assert(
      fc.asyncProperty(
        fc.integer({ min: 0, max: ENCRYPTED_PAGES.length - 1 }),
        fc.integer({ min: 0, max: ENCRYPTED_PAGES.length - 1 }),
        fc.constantFrom('lock-event' as const, 'lock-all-notes' as const),
        fc.boolean(),
        fc.boolean(),
        fc.array(fc.integer({ min: 0, max: 50 }), { minLength: 1, maxLength: 16 }),
        async (firstIdx, secondIdx, lockKind, includeStackPush, includeSplitOpen, releaseChoices) => {
          const env = createControlledEnv({
            holdMethods: ['page.read', 'encryption.status'],
          });
          const first = ENCRYPTED_PAGES[firstIdx]!;
          const second = ENCRYPTED_PAGES[secondIdx]!;
          for (const p of ENCRYPTED_PAGES) {
            env.setPageResponse(p.id, makeUnlockedEncryptedPage(p.id, p.title, p.secret));
            env.setEncryptionStatus(p.id, makeEncryptionStatus(p.id, true));
          }

          await useAppStore.getState().bootstrap(env.client);
          useAppStore.setState({ refreshCoreData: vi.fn().mockResolvedValue(undefined) });
          await flushMicrotasks();

          const pending: Promise<void>[] = [
            useAppStore.getState().openPage(first.id),
          ];
          if (includeSplitOpen) {
            pending.push(useAppStore.getState().openInSplitPane(second.id));
          }
          if (includeStackPush) {
            pending.push(useAppStore.getState().pushToSidebarStack(second.id));
          }
          await flushMicrotasks(8);

          // Lock occurs BEFORE the pre-lock RPC responses arrive.
          env.setLocked(true);
          for (const p of ENCRYPTED_PAGES) {
            env.setEncryptionStatus(p.id, makeEncryptionStatus(p.id, false));
          }
          if (lockKind === 'lock-event') {
            env.emit({ type: 'lock.changed', locked: true });
          } else {
            pending.push(useAppStore.getState().lockEncryptedNote());
          }
          await flushMicrotasks(12);

          // Now release the pre-lock held calls in a fuzzed order.
          let step = 0;
          while (env.held.length > 0) {
            const ordered = permuteByIndices(env.held, releaseChoices.slice(step));
            step += 1;
            await env.releaseCall(ordered[0]!);
          }
          await Promise.all(pending);
          await flushMicrotasks();

          const state = useAppStore.getState();
          for (const p of ENCRYPTED_PAGES) {
            expect(state.activePage?.content ?? '').not.toContain(p.secret);
            expect(state.splitPage?.content ?? '').not.toContain(p.secret);
            for (const card of state.stackedPages) {
              expect(card.content).not.toContain(p.secret);
            }
          }
          if (state.activePage?.encrypted) {
            expect(state.activePage.unlocked).toBe(false);
          }
          if (state.activePageEncryption?.isEncryptedNote) {
            expect(state.activePageEncryption.isUnlocked).toBe(false);
          }

          useAppStore.getState().dispose();
          useAppStore.setState(initial, true);
        },
      ),
      { numRuns: Math.min(NUM_RUNS, 24), seed: SEED },
    );
  });

  it('pushToSidebarStack drops stale responses from an earlier notebook after vault switch and caps stack at 8', async () => {
    await fc.assert(
      fc.asyncProperty(
        fc.array(fc.integer({ min: 0, max: POLISH_PAGES.length - 1 }), { minLength: 1, maxLength: 5 }),
        fc.array(fc.integer({ min: 0, max: POLISH_PAGES.length - 1 }), { minLength: 1, maxLength: 5 }),
        fc.array(fc.integer({ min: 0, max: 50 }), { minLength: 1, maxLength: 20 }),
        async (vaultAPicks, vaultBPicks, releaseChoices) => {
          const env = createControlledEnv({
            holdMethods: ['page.read'],
            initialVaultPath: '/notes/zeszyt-a',
          });
          for (const p of POLISH_PAGES) {
            env.setPageResponse(p.id, makePlainPage(p.id, p.title, `ZESZYT-A:${p.id}`));
          }

          await useAppStore.getState().bootstrap(env.client);
          useAppStore.setState({
            vaultPath: '/notes/zeszyt-a',
            refreshCoreData: vi.fn().mockResolvedValue(undefined),
          });
          await flushMicrotasks();

          const pending: Promise<void>[] = [];
          for (const idx of vaultAPicks) {
            pending.push(useAppStore.getState().pushToSidebarStack(POLISH_PAGES[idx]!.id));
          }
          await flushMicrotasks(6);

          // Switch to vault B before vault A's page.read responses settle.
          const vaultACalls = [...env.held];
          env.setVaultPath('/notes/zeszyt-b');
          useAppStore.setState({ vaultPath: '/notes/zeszyt-b', stackedPages: [] });
          for (const p of POLISH_PAGES) {
            env.setPageResponse(p.id, makePlainPage(p.id, p.title, `ZESZYT-B:${p.id}`));
          }

          for (const idx of vaultBPicks) {
            pending.push(useAppStore.getState().pushToSidebarStack(POLISH_PAGES[idx]!.id));
          }
          await flushMicrotasks(6);

          // Release vault A calls mixed with vault B calls in fuzzed order.
          const ordered = permuteByIndices(env.held, releaseChoices);
          for (const call of ordered) {
            await env.releaseCall(call);
          }
          await Promise.all(pending);
          await flushMicrotasks();

          const state = useAppStore.getState();
          expect(state.vaultPath).toBe('/notes/zeszyt-b');
          expect(state.stackedPages.length).toBeLessThanOrEqual(8);
          for (const card of state.stackedPages) {
            expect(card.content).not.toContain('ZESZYT-A:');
          }
          // Every vault-A call must have been discarded by the vaultPath guard.
          expect(vaultACalls.length).toBeGreaterThan(0);
          expect(state.stackedPages.every((card) => !card.content.startsWith('# ') || card.content.includes('ZESZYT-B:'))).toBe(true);

          useAppStore.getState().dispose();
          useAppStore.setState(initial, true);
        },
      ),
      { numRuns: Math.min(NUM_RUNS, 20), seed: SEED },
    );
  });

  it('openInSplitPane drops responses from an earlier notebook after vault switch (seed 1112692044)', async () => {
    await fc.assert(
      fc.asyncProperty(
        fc.array(
          fc
            .string({ unit: fc.constantFrom(...'zażółćźródło-'), minLength: 1, maxLength: 10 })
            .map((s) => `${s}.md`),
          {
            minLength: 1,
            maxLength: 4,
          },
        ),
        async (pageIds) => {
          const env = createControlledEnv({
            holdMethods: ['page.read'],
            initialVaultPath: '/notes/a',
          });
          for (const id of pageIds) {
            env.setPageResponse(id, makePlainPage(id, id, `VAULT-A:${id}`));
          }

          await useAppStore.getState().bootstrap(env.client);
          useAppStore.setState({
            vaultPath: '/notes/a',
            splitPageId: null,
            splitPage: null,
            refreshCoreData: vi.fn().mockResolvedValue(undefined),
          });
          await flushMicrotasks();

          const pending = pageIds.map((id) => useAppStore.getState().openInSplitPane(id));
          await flushMicrotasks(6);

          env.setVaultPath('/notes/b');
          useAppStore.setState({
            vaultPath: '/notes/b',
            splitPageId: null,
            splitPage: null,
          });

          while (env.held.length > 0) {
            await env.releaseCall(env.held[0]!);
          }
          await Promise.all(pending);
          await flushMicrotasks();

          const state = useAppStore.getState();
          expect(state.vaultPath).toBe('/notes/b');
          expect(state.splitPageId).toBeNull();
          expect(state.splitPage).toBeNull();

          useAppStore.getState().dispose();
          useAppStore.setState(initial, true);
        },
      ),
      { numRuns: Math.min(NUM_RUNS, 20), seed: 1112692044 },
    );

    // Explicit regression case from #1316 (`seed: 1112692044`): ["zażółć.md"]
    const env = createControlledEnv({
      holdMethods: ['page.read'],
      initialVaultPath: '/notes/a',
    });
    env.setPageResponse('zażółć.md', makePlainPage('zażółć.md', 'Zażółć', 'VAULT-A'));
    await useAppStore.getState().bootstrap(env.client);
    useAppStore.setState({
      vaultPath: '/notes/a',
      splitPageId: null,
      splitPage: null,
      refreshCoreData: vi.fn().mockResolvedValue(undefined),
    });
    await flushMicrotasks();
    const pendingOpen = useAppStore.getState().openInSplitPane('zażółć.md');
    await flushMicrotasks(6);
    env.setVaultPath('/notes/b');
    useAppStore.setState({ vaultPath: '/notes/b', splitPageId: null, splitPage: null });
    await env.releaseCall(env.held[0]!);
    await pendingOpen;
    expect(useAppStore.getState().splitPageId).toBeNull();
    expect(useAppStore.getState().splitPage).toBeNull();
  });

  it('openInSplitPane keeps the latest requested page under out-of-order completions (seed 1112692044)', async () => {
    await fc.assert(
      fc.asyncProperty(
        fc.array(fc.constantFrom('zażółć.md', 'źródło.md', 'łąka-światło.md', 'przysłowie-ćma.md'), {
          minLength: 2,
          maxLength: 5,
        }),
        fc.array(fc.integer({ min: 0, max: 50 }), { minLength: 1, maxLength: 16 }),
        async (pageIds, releaseChoices) => {
          const env = createControlledEnv({
            holdMethods: ['page.read'],
            initialVaultPath: '/notes/a',
          });
          for (const id of pageIds) {
            env.setPageResponse(id, makePlainPage(id, id, `BODY:${id}`));
          }

          await useAppStore.getState().bootstrap(env.client);
          useAppStore.setState({
            vaultPath: '/notes/a',
            splitPageId: null,
            splitPage: null,
            refreshCoreData: vi.fn().mockResolvedValue(undefined),
          });
          await flushMicrotasks();

          const pending = pageIds.map((id) => useAppStore.getState().openInSplitPane(id));
          await flushMicrotasks(6);

          let step = 0;
          while (env.held.length > 0) {
            const ordered = permuteByIndices(env.held, releaseChoices.slice(step));
            step += 1;
            await env.releaseCall(ordered[0]!);
          }
          await Promise.all(pending);
          await flushMicrotasks();

          const expected = pageIds[pageIds.length - 1]!;
          expect(useAppStore.getState().splitPageId).toBe(expected);
          expect(useAppStore.getState().splitPage?.id).toBe(expected);

          useAppStore.getState().dispose();
          useAppStore.setState(initial, true);
        },
      ),
      { numRuns: Math.min(NUM_RUNS, 24), seed: 1112692044 },
    );

    // Explicit regression case from #1316 (`seed: 1112692044`): ["zażółć.md", "źródło.md"]
    const env = createControlledEnv({
      holdMethods: ['page.read'],
      initialVaultPath: '/notes/a',
    });
    env.setPageResponse('zażółć.md', makePlainPage('zażółć.md', 'Zażółć', 'OLD'));
    env.setPageResponse('źródło.md', makePlainPage('źródło.md', 'Źródło', 'NEW'));
    await useAppStore.getState().bootstrap(env.client);
    useAppStore.setState({
      vaultPath: '/notes/a',
      splitPageId: null,
      splitPage: null,
      refreshCoreData: vi.fn().mockResolvedValue(undefined),
    });
    await flushMicrotasks();
    const first = useAppStore.getState().openInSplitPane('zażółć.md');
    const second = useAppStore.getState().openInSplitPane('źródło.md');
    await flushMicrotasks(6);
    const firstCall = env.held.find((c) => c.pageId === 'zażółć.md')!;
    const secondCall = env.held.find((c) => c.pageId === 'źródło.md')!;
    await env.releaseCall(secondCall);
    expect(useAppStore.getState().splitPageId).toBe('źródło.md');
    await env.releaseCall(firstCall);
    await Promise.all([first, second]);
    expect(useAppStore.getState().splitPageId).toBe('źródło.md');
    expect(useAppStore.getState().splitPage?.id).toBe('źródło.md');
  });

  it('openInSplitPane cannot reopen after closeSplitPane invalidates the pending request', async () => {
    const env = createControlledEnv({
      holdMethods: ['page.read'],
      initialVaultPath: '/notes/a',
    });
    env.setPageResponse('zażółć.md', makePlainPage('zażółć.md', 'Zażółć', 'BODY'));
    await useAppStore.getState().bootstrap(env.client);
    useAppStore.setState({
      vaultPath: '/notes/a',
      splitPageId: 'other.md',
      splitPage: makePlainPage('other.md', 'Other', 'OTHER'),
      refreshCoreData: vi.fn().mockResolvedValue(undefined),
    });
    await flushMicrotasks();

    const pending = useAppStore.getState().openInSplitPane('zażółć.md');
    await flushMicrotasks(6);
    await useAppStore.getState().closeSplitPane();
    expect(useAppStore.getState().splitPageId).toBeNull();
    await env.releaseCall(env.held[0]!);
    await pending;
    expect(useAppStore.getState().splitPageId).toBeNull();
    expect(useAppStore.getState().splitPage).toBeNull();
  });

  it('navigate, openInSplitPane, and pushToSidebarStack blank decrypted page.read when keyring is locked without an event', async () => {
    const env = createControlledEnv({
      holdMethods: ['page.read', 'encryption.status'],
    });
    const note = ENCRYPTED_PAGES[0]!;
    env.setPageResponse(note.id, makeUnlockedEncryptedPage(note.id, note.title, note.secret));
    // Simulate lock occurring between page.read and encryption.status with no prior encryption.locked event.
    env.setEncryptionStatus(note.id, makeEncryptionStatus(note.id, false));

    await useAppStore.getState().bootstrap(env.client);
    useAppStore.setState({ refreshCoreData: vi.fn().mockResolvedValue(undefined) });
    await flushMicrotasks();

    const navPending = useAppStore.getState().openPage(note.id);
    const splitPending = useAppStore.getState().openInSplitPane(note.id);
    const stackPending = useAppStore.getState().pushToSidebarStack(note.id);
    await flushMicrotasks(8);

    // Release encryption.status (isUnlocked: false, keyringCount: 0) first, then stale unlocked page.read calls.
    const encCalls = env.held.filter((c) => c.method === 'encryption.status');
    for (const c of encCalls) {
      await env.releaseCall(c);
    }
    while (env.held.length > 0) {
      await env.releaseCall(env.held[0]!);
    }
    await Promise.all([navPending, splitPending, stackPending]);
    await flushMicrotasks();

    const state = useAppStore.getState();
    expect(state.activePage?.unlocked).toBe(false);
    expect(state.activePage?.content ?? '').not.toContain(note.secret);
    expect(state.activePageOutline).toEqual([]);
    expect(state.activePageRichBlocks).toBeNull();
    expect(state.activePageEncryption?.isUnlocked).toBe(false);
    expect(state.splitPage?.unlocked).toBe(false);
    expect(state.splitPage?.content ?? '').not.toContain(note.secret);
    for (const card of state.stackedPages) {
      expect(card.content).not.toContain(note.secret);
    }
  });

  it('clears a half-typed Vim command line when encrypted notes or the app lock', async () => {
    const env = createControlledEnv({ holdMethods: [] });
    const note = ENCRYPTED_PAGES[0]!;
    env.setPageResponse(note.id, makeUnlockedEncryptedPage(note.id, note.title, note.secret));
    env.setEncryptionStatus(note.id, makeEncryptionStatus(note.id, true));

    await useAppStore.getState().bootstrap(env.client);
    useAppStore.setState({ refreshCoreData: vi.fn().mockResolvedValue(undefined) });
    await useAppStore.getState().openPage(note.id);
    await flushMicrotasks();

    useAppStore.setState({
      vimModeEnabled: true,
      vimMode: 'normal',
      vimCommandBuffer: `:${note.secret}`,
      vimStatusText: `:${note.secret}`,
    });
    env.emit({ type: 'encryption.locked', pageId: note.id, timeOver: true, byHand: false });
    await flushMicrotasks();

    expect(useAppStore.getState().vimCommandBuffer).toBe('');
    expect(useAppStore.getState().vimStatusText).toBe('NORMAL');

    // App lock also clears any half-typed Vim command line even without an encrypted page open.
    useAppStore.setState({
      vimMode: 'normal',
      vimCommandBuffer: '/sekret',
      vimStatusText: '/sekret',
    });
    env.setLocked(true);
    env.emit({ type: 'lock.changed', locked: true });
    await flushMicrotasks();

    expect(useAppStore.getState().vimCommandBuffer).toBe('');
    expect(useAppStore.getState().vimStatusText).toBe('NORMAL');
  });
});
