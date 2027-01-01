import { describe, expect, it } from 'vitest';
import type { AgentThread } from '@/rpc';
import {
  findReusableEmptyThread,
  isDefaultEmptyThreadTitle,
  matchesNewThreadTarget,
  newThreadStartKey,
} from './agentsNewThread';

function makeThread(over: Partial<AgentThread> = {}): AgentThread {
  return {
    id: 'th-1',
    title: 'Nowy wątek',
    project: 'Notatki',
    model: 'Claude Code',
    mode: 'notes',
    state: 'idle',
    updatedAgo: '10:00',
    updatedAtMs: 1_765_000_000_000,
    unread: false,
    changedFilesCount: 0,
    messages: [],
    ...over,
  };
}

describe('agentsNewThread helpers', () => {
  it('coalesces localized default Notes project names into the same start key', () => {
    expect(newThreadStartKey('/vault', 'notes', 'Notes')).toBe(
      newThreadStartKey('/vault', 'notes', 'Notatki'),
    );
    expect(newThreadStartKey('/vault', 'notes', 'Notatki')).toBe(
      newThreadStartKey('/vault', 'notes', 'Notizen'),
    );
    expect(newThreadStartKey('/vault', 'notes', 'Alfa')).not.toBe(
      newThreadStartKey('/vault', 'notes', 'Beta'),
    );
    expect(newThreadStartKey('/vault', 'notes', 'brulion')).not.toBe(
      newThreadStartKey('/vault', 'project', 'brulion'),
    );
    expect(newThreadStartKey('/vault-a', 'notes', 'Notes')).not.toBe(
      newThreadStartKey('/vault-b', 'notes', 'Notes'),
    );
  });

  it('recognizes default empty titles in Polish, English, and German', () => {
    expect(isDefaultEmptyThreadTitle('')).toBe(true);
    expect(isDefaultEmptyThreadTitle('Nowy wątek')).toBe(true);
    expect(isDefaultEmptyThreadTitle('New thread')).toBe(true);
    expect(isDefaultEmptyThreadTitle('Neuer Thread')).toBe(true);
    expect(isDefaultEmptyThreadTitle('Plan na weekend')).toBe(false);
  });

  it('matches targets accurately across notes, project, and scratch threads', () => {
    const note = makeThread({ mode: 'notes', project: 'Notatki' });
    const proj = makeThread({ mode: 'build', project: 'brulion', envMode: 'local' });
    const scratch = makeThread({ mode: 'build', project: 'scratch', envMode: 'scratch' });

    expect(matchesNewThreadTarget(note, 'notes', 'Notes')).toBe(true);
    expect(matchesNewThreadTarget(note, 'project', 'Notatki')).toBe(false);
    expect(matchesNewThreadTarget(proj, 'project', 'Brulion')).toBe(true);
    expect(matchesNewThreadTarget(proj, 'scratch', 'scratch')).toBe(false);
    expect(matchesNewThreadTarget(scratch, 'scratch', 'scratch')).toBe(true);
    expect(matchesNewThreadTarget(scratch, 'project', 'scratch')).toBe(false);
  });

  it('reuses the active empty thread even if the user started typing a draft in it', () => {
    const activeEmpty = makeThread({ id: 'th-active', title: 'Nowy wątek', messages: [] });
    const found = findReusableEmptyThread({
      threads: [activeEmpty],
      activeThreadId: activeEmpty.id,
      kind: 'notes',
      project: 'Notes',
      isThreadBusy: () => false,
      hasUnsentDraft: () => true,
    });
    expect(found?.id).toBe('th-active');
  });

  it('reuses an untouched background empty thread when another thread with messages is active', () => {
    const oldThread = makeThread({
      id: 'th-old',
      title: 'Poprzednia rozmowa',
      messages: [{ id: 'm1', role: 'user', text: 'Cześć', timestamp: '10:00' }],
    });
    const emptyThread = makeThread({ id: 'th-empty', title: 'Nowy wątek', messages: [] });

    const found = findReusableEmptyThread({
      threads: [oldThread, emptyThread],
      activeThreadId: oldThread.id,
      kind: 'notes',
      project: 'Notatki',
      isThreadBusy: () => false,
      hasUnsentDraft: () => false,
    });
    expect(found?.id).toBe('th-empty');
  });

  it('does not reuse a background empty thread that has unsent draft text, custom title, or live session', () => {
    const oldThread = makeThread({
      id: 'th-old',
      messages: [{ id: 'm1', role: 'user', text: 'Cześć', timestamp: '10:00' }],
    });
    const drafted = makeThread({ id: 'th-drafted', title: 'Nowy wątek', messages: [] });
    const renamed = makeThread({ id: 'th-renamed', title: 'Plan tygodnia', messages: [] });
    const withWorktree = makeThread({
      id: 'th-wt',
      title: 'Nowy wątek',
      mode: 'build',
      project: 'brulion',
      worktreePath: '/tmp/wt',
      messages: [],
    });
    const forked = makeThread({
      id: 'th-fork',
      title: 'Nowy wątek',
      parentThreadId: oldThread.id,
      messages: [],
    });

    expect(
      findReusableEmptyThread({
        threads: [oldThread, drafted, renamed, forked],
        activeThreadId: oldThread.id,
        kind: 'notes',
        project: 'Notatki',
        isThreadBusy: () => false,
        hasUnsentDraft: (id) => id === 'th-drafted',
      }),
    ).toBeNull();

    expect(
      findReusableEmptyThread({
        threads: [withWorktree],
        activeThreadId: null,
        kind: 'project',
        project: 'brulion',
        isThreadBusy: () => false,
        hasUnsentDraft: () => false,
      }),
    ).toBeNull();
  });

  it('never reuses a thread that is busy, working, waiting, or already has messages', () => {
    const busy = makeThread({ id: 'th-busy', messages: [] });
    const working = makeThread({ id: 'th-working', state: 'working', messages: [] });
    const waiting = makeThread({ id: 'th-waiting', state: 'waiting', messages: [] });
    const used = makeThread({
      id: 'th-used',
      messages: [{ id: 'm1', role: 'user', text: 'Hej', timestamp: '10:00' }],
    });

    expect(
      findReusableEmptyThread({
        threads: [busy, working, waiting, used],
        activeThreadId: busy.id,
        kind: 'notes',
        project: 'Notatki',
        isThreadBusy: (id) => id === busy.id,
        hasUnsentDraft: () => false,
      }),
    ).toBeNull();
  });
});
