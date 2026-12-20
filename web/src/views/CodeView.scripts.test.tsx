import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createAutoClient, type CodeScriptEntryDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CodeView } from './CodeView';

// Regression tests for the project-scripts load racing a project switch: a slow
// `code_scripts_load` answer for the previously active project must never land
// under the project that is active now.

type Deferred<T> = {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
};

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

type Project = { id: string; name: string };

const PROJECT_A: Project = { id: 'pa', name: 'Projekt Łódź' };
const PROJECT_B: Project = { id: 'pb', name: 'Zażółć gęślą jaźń' };

function script(id: string, name: string, port: number): CodeScriptEntryDto {
  return {
    id,
    name,
    command: `npm run ${id}`,
    source: 'project',
    previewUrl: `http://127.0.0.1:${port}`,
    autoOpenPreview: false,
  };
}

const SCRIPT_A = script('dev-a', 'Serwer ąćęłńóśźż A', 4101);
const SCRIPT_B = script('dev-b', 'Podgląd żółwia B', 4102);

function installMockTauri(opts: {
  projects: () => Project[];
  scriptsLoad: (projectId: string) => Promise<unknown>;
}) {
  const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    switch (cmd) {
      case 'code_projects_list':
        return opts.projects().map((p) => ({
          id: p.id,
          name: p.name,
          rootPath: `/repo/${p.id}`,
          isGitRepo: false,
          currentBranch: '',
          dirtyCount: 0,
          addedAt: '2026-12-16',
        }));
      case 'code_projects_remove':
        return { ok: true, message: '' };
      case 'code_git_status':
        return {
          isGitRepo: false,
          branch: '',
          ahead: 0,
          behind: 0,
          staged: [],
          unstaged: [],
          untracked: [],
          branches: [],
          worktrees: [],
          recentCommits: [],
        };
      case 'code_git_checkpoint':
        return { ok: true, message: '', checkpoints: [] };
      case 'code_files_list':
        return { files: [], totalCount: 0 };
      case 'code_threads_list':
        return { threads: [] };
      case 'code_scripts_load':
        return opts.scriptsLoad(String(args.projectId));
      default:
        return { ok: true };
    }
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
  };
  return { invoke, calls };
}

function clearMockTauri() {
  delete window.__TAURI_INTERNALS__;
}

/** Deferred `code_scripts_load` answers, queued per project id in call order. */
function scriptsQueue() {
  const pending = new Map<string, Deferred<unknown>[]>();
  return {
    load(projectId: string) {
      const d = deferred<unknown>();
      const list = pending.get(projectId) ?? [];
      list.push(d);
      pending.set(projectId, list);
      return d.promise;
    },
    count(projectId: string) {
      return pending.get(projectId)?.length ?? 0;
    },
    take(projectId: string, index = 0) {
      const d = pending.get(projectId)?.[index];
      if (!d) throw new Error(`no pending code_scripts_load for ${projectId}#${index}`);
      return d;
    },
  };
}

/** The header Preview button names the only preview script, if any. */
function previewButtonLabel(): string | null {
  const btn = screen.queryByTestId('code-preview-btn');
  return btn ? btn.getAttribute('aria-label') : null;
}

async function settle() {
  await act(async () => {
    for (let i = 0; i < 5; i += 1) {
      await Promise.resolve();
    }
  });
}

describe('CodeView project scripts vs project switches', () => {
  let unhandled: unknown[] = [];
  const onUnhandled = (reason: unknown) => {
    unhandled.push(reason);
  };

  beforeEach(async () => {
    clearMockTauri();
    unhandled = [];
    process.on('unhandledRejection', onUnhandled);
    const client = createAutoClient();
    useAppStore.setState({ client });
    await useAppStore.getState().bootstrap();
  });

  afterEach(() => {
    cleanup();
    clearMockTauri();
    process.off('unhandledRejection', onUnhandled);
    vi.restoreAllMocks();
  });

  async function renderOnA(queue: ReturnType<typeof scriptsQueue>, projects?: () => Project[]) {
    const mock = installMockTauri({
      projects: projects ?? (() => [PROJECT_A, PROJECT_B]),
      scriptsLoad: (id) => queue.load(id),
    });
    render(<CodeView />);
    await waitFor(() => expect(queue.count(PROJECT_A.id)).toBe(1));
    return mock;
  }

  async function switchToB(queue: ReturnType<typeof scriptsQueue>) {
    const item = await screen.findByTestId(`code-project-${PROJECT_B.id}`);
    fireEvent.click(item.querySelector('button.code-project-item__select')!);
    await waitFor(() => expect(queue.count(PROJECT_B.id)).toBe(1));
  }

  it('keeps B’s scripts when A’s load answers after B’s (B then A)', async () => {
    const queue = scriptsQueue();
    await renderOnA(queue);
    await switchToB(queue);

    queue.take(PROJECT_B.id).resolve({ scripts: [SCRIPT_B] });
    await waitFor(() => expect(previewButtonLabel()).toContain(SCRIPT_B.name));

    queue.take(PROJECT_A.id).resolve({ scripts: [SCRIPT_A] });
    await settle();

    expect(previewButtonLabel()).toContain(SCRIPT_B.name);
    expect(document.body.textContent ?? '').not.toContain(SCRIPT_A.name);
    expect(screen.queryByText(new RegExp(SCRIPT_A.name))).toBeNull();
    expect(unhandled).toEqual([]);
  });

  it('shows B’s scripts when A’s load answers first (A then B)', async () => {
    const queue = scriptsQueue();
    await renderOnA(queue);
    await switchToB(queue);

    queue.take(PROJECT_A.id).resolve({ scripts: [SCRIPT_A] });
    await settle();
    // A is no longer active: its answer must not show up even briefly.
    expect(previewButtonLabel()).toBeNull();

    queue.take(PROJECT_B.id).resolve({ scripts: [SCRIPT_B] });
    await waitFor(() => expect(previewButtonLabel()).toContain(SCRIPT_B.name));
    expect(document.body.textContent ?? '').not.toContain(SCRIPT_A.name);
    // Project names with diacritics are rendered unchanged.
    expect(screen.getAllByText(PROJECT_A.name).length).toBeGreaterThan(0);
    expect(screen.getAllByText(PROJECT_B.name).length).toBeGreaterThan(0);
  });

  it('a stale rejection from A after switching to B neither clears B’s scripts nor goes unhandled', async () => {
    const queue = scriptsQueue();
    await renderOnA(queue);
    await switchToB(queue);

    queue.take(PROJECT_B.id).resolve({ scripts: [SCRIPT_B] });
    await waitFor(() => expect(previewButtonLabel()).toContain(SCRIPT_B.name));

    queue.take(PROJECT_A.id).reject(new Error('Błąd wczytywania skryptów: ąćęłńóśźż'));
    await settle();

    expect(previewButtonLabel()).toContain(SCRIPT_B.name);
    expect(unhandled).toEqual([]);
  });

  it('drops A’s late answer once no project is active (A → none)', async () => {
    const queue = scriptsQueue();
    let projects: Project[] = [PROJECT_A];
    await renderOnA(queue, () => projects);

    projects = [];
    fireEvent.click(await screen.findByTestId(`code-project-remove-${PROJECT_A.id}`));
    const confirmBar = await screen.findByTestId(`code-project-remove-confirm-${PROJECT_A.id}`);
    fireEvent.click(within(confirmBar).getByRole('button', { name: /usuń|delete/i }));
    await waitFor(() => expect(screen.getByTestId('code-projects-empty')).toBeTruthy());

    queue.take(PROJECT_A.id).resolve({ scripts: [SCRIPT_A] });
    await settle();

    expect(previewButtonLabel()).toBeNull();
    expect(document.body.textContent ?? '').not.toContain(SCRIPT_A.name);
    expect(unhandled).toEqual([]);
  });

  it('unmounting while the load is in flight causes no errors', async () => {
    const queue = scriptsQueue();
    const consoleError = vi.spyOn(console, 'error');
    await renderOnA(queue);
    cleanup();

    queue.take(PROJECT_A.id).resolve({ scripts: [SCRIPT_A] });
    await settle();

    expect(consoleError).not.toHaveBeenCalled();
    expect(unhandled).toEqual([]);
  });

  it('switching from a loaded A to B hides A’s scripts until B’s arrive', async () => {
    const queue = scriptsQueue();
    await renderOnA(queue);
    queue.take(PROJECT_A.id).resolve({ scripts: [SCRIPT_A] });
    await waitFor(() => expect(previewButtonLabel()).toContain(SCRIPT_A.name));

    await switchToB(queue);
    // While B is still loading, A's scripts are no longer shown.
    expect(previewButtonLabel()).toBeNull();

    queue.take(PROJECT_B.id).resolve({ scripts: [SCRIPT_B] });
    await waitFor(() => expect(previewButtonLabel()).toContain(SCRIPT_B.name));
  });
});
