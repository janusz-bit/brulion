import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  ACP_EVENT,
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { ShellExtensionApproval } from '@/shell/ShellExtensionApproval';
import { useAppStore } from '@/store/appStore';
import { AgentsView } from './AgentsView';
import { CodeView } from './CodeView';
import { ExtensionsView } from './ExtensionsView';
import { CodeSearchPanel } from './m10a/code/CodeModals';
import { SettingsView } from './SettingsView';
import { CredentialStorageBadge } from './SyncPanels';

function installMockTauri(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const listeners = new Map<string, Array<(ev: { event: string; payload: unknown }) => void>>();
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      const event = String(args.event ?? '');
      const id = cbId++;
      const handlerId = Number(args.handler ?? 0);
      const cb = (window as unknown as Record<string, unknown>).__cbMap as
        | Map<number, (ev: { event: string; payload: unknown }) => void>
        | undefined;
      const fn = cb?.get(handlerId);
      if (fn) {
        const list = listeners.get(event) ?? [];
        list.push(fn);
        listeners.set(event, list);
      }
      return id;
    }
    return handler(cmd, args);
  });
  const cbMap = new Map<number, (ev: { event: string; payload: unknown }) => void>();
  (window as unknown as Record<string, unknown>).__cbMap = cbMap;
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn((cb: (ev: { event: string; payload: unknown }) => void) => {
      const id = cbId++;
      cbMap.set(id, cb);
      return id;
    }),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return {
    invoke,
    emit(event: string, payload: unknown) {
      for (const fn of listeners.get(event) ?? []) {
        fn({ event, payload });
      }
    },
  };
}

function createSpyTransport(
  overrides?: (
    method: RpcMethodName,
    params: unknown,
    base: RpcTransport,
  ) => Promise<unknown> | undefined,
  kind: 'mock' | 'tauri' | 'wasm' = 'mock',
) {
  const base = createMockTransport({ language: 'en' });
  const calls: Array<{ method: string; params: unknown }> = [];
  const transport: RpcTransport = {
    kind,
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      if (overrides) {
        const custom = overrides(method, params, base);
        if (custom !== undefined) {
          return (await custom) as RpcResult<M>;
        }
      }
      return base.call(method, params);
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
  return { transport, calls };
}

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  delete (window as unknown as Record<string, unknown>).__BRULION_WASM__;
  delete (window as unknown as Record<string, unknown>).__cbMap;
  vi.restoreAllMocks();
});

describe('Wave 2 Worker B regressions', () => {
  it('routes .base and .canvas paths via openPage, navigate, and followLink instead of PageView', async () => {
    const { transport, calls } = createSpyTransport((method, params) => {
      if (method === 'canvas.read') {
        const p = params as { canvasId?: string };
        return Promise.resolve({
          id: p.canvasId ?? 'canvas-main',
          title: p.canvasId ?? 'Canvas',
          nodes: [],
          edges: [],
        });
      }
      return undefined;
    });
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });
    calls.length = 0;

    // 1. openPage on .base with heading fragment
    await act(async () => {
      await useAppStore.getState().openPage('Projekty.base#Table');
    });
    expect(useAppStore.getState().activeDestination).toBe('bases');
    expect(useAppStore.getState().activeBasePath).toBe('Projekty.base');
    expect(calls.some((c) => c.method === 'page.read')).toBe(false);

    // 2. navigate({ destination: 'page', pageId: 'Mapa.canvas' }) (Quick Switcher newTab path)
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'page', pageId: 'Mapa.canvas' });
    });
    expect(useAppStore.getState().activeDestination).toBe('canvas');
    await waitFor(() => {
      expect(useAppStore.getState().activeCanvas?.id).toBe('Mapa.canvas');
    });
    expect(calls.some((c) => c.method === 'page.read')).toBe(false);

    // 3. followLink on [[Folder/Tasks.base#Board|Tasks]]
    await act(async () => {
      await useAppStore.getState().followLink('Folder/Tasks.base#Board|Tasks');
    });
    expect(useAppStore.getState().activeDestination).toBe('bases');
    expect(useAppStore.getState().activeBasePath).toBe('Folder/Tasks.base');

    // 4. openPage on .canvas case-insensitive
    await act(async () => {
      await useAppStore.getState().openPage('Diagrams/Arch.CANVAS');
    });
    expect(useAppStore.getState().activeDestination).toBe('canvas');
    await waitFor(() => {
      expect(useAppStore.getState().activeCanvas?.id).toBe('Diagrams/Arch.CANVAS');
    });
    expect(calls.some((c) => c.method === 'page.read')).toBe(false);
  });

  it('collapses large base64 wasm+gzip blocks in ShellExtensionApproval with toggle and keeps footer pinned', async () => {
    const b64Line = 'H4sIAAAAAAAA/0tMSk5JTUvPyMzKzsnNyy8oLCouKS0rr6isqq6prQ==';
    const diffLines = [
      { kind: 'add' as const, oldLine: null, newLine: 1, text: '# Hello Plugin' },
      { kind: 'add' as const, oldLine: null, newLine: 2, text: '```wasm+gzip' },
      ...Array.from({ length: 120 }, (_, i) => ({
        kind: 'add' as const,
        oldLine: null,
        newLine: i + 3,
        text: b64Line,
      })),
      { kind: 'add' as const, oldLine: null, newLine: 123, text: '```' },
    ];
    const { transport } = createSpyTransport((method) => {
      if (method === 'extensions.approvalReview') {
        return Promise.resolve({
          id: 'hello',
          title: 'Hello',
          path: 'Wtyczki/Hello.md',
          hash: 'sha256-hello',
          before: null,
          added: diffLines.length,
          removed: 0,
          builtin: null,
          permissions: ['read'],
          newPermissions: ['read'],
          diffLines,
        });
      }
      return undefined;
    });
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.getState().openExtensionApproval('hello', 'Wtyczki/Hello.md');
    });

    render(<ShellExtensionApproval />);

    const summary = await screen.findByTestId('ext-approval-wasm-summary');
    expect(summary).toHaveTextContent(/Embedded WASM binary:/);
    expect(summary).toHaveTextContent(/120 lines/);
    expect(summary).toHaveTextContent(/SHA-256 verified/);
    // Raw base64 dump is collapsed by default
    expect(screen.queryByText(b64Line)).toBeNull();
    // Footer actions remain mounted inside bounded container
    expect(screen.getByTestId('ext-approval-run')).toBeInTheDocument();
    expect(screen.getByTestId('ext-approval-cancel')).toBeInTheDocument();

    // Toggling reveals raw binary lines and hides them again cleanly
    const toggleBtn = screen.getByTestId('ext-approval-wasm-toggle-wasm-block-0');
    fireEvent.click(toggleBtn);
    expect(screen.getAllByText(b64Line)).toHaveLength(120);
    fireEvent.click(toggleBtn);
    expect(screen.queryByText(b64Line)).toBeNull();
  });

  it('highlights 1-based UTF-16 search columns accurately for İ (never s) in CodeSearchPanel', async () => {
    installMockTauri((cmd) => {
      if (cmd === 'code_repo_search') {
        return {
          query: 'İ',
          totalMatches: 2,
          filesScanned: 1,
          truncated: false,
          matches: [
            { path: 'notes/tr.md', line: 1, column: 1, length: 1, text: 'İstanbul city' },
            { path: 'notes/tr.md', line: 2, column: 6, length: 1, text: 'city İstanbul' },
          ],
        };
      }
      return {};
    });

    const onOpenMatch = vi.fn();
    render(<CodeSearchPanel projectId="proj-1" onOpenMatch={onOpenMatch} />);

    fireEvent.change(screen.getByTestId('code-search-input'), { target: { value: 'İ' } });
    const match0 = await screen.findByTestId('code-search-match-0-0');
    const match1 = await screen.findByTestId('code-search-match-0-1');

    expect(match0.querySelector('mark')?.textContent).toBe('İ');
    expect(match1.querySelector('mark')?.textContent).toBe('İ');
  });

  it('renders localized diff truncation banner in CodeView when diff.truncated is true', async () => {
    installMockTauri((cmd) => {
      switch (cmd) {
        case 'code_projects_list':
          return [
            {
              id: 'proj-trunc',
              name: 'Demo',
              rootPath: '/repo',
              isGitRepo: true,
              currentBranch: 'main',
              dirtyCount: 1,
              addedAtMs: 1,
              lastOpenedAtMs: 2,
            },
          ];
        case 'code_git_status':
          return {
            isGitRepo: true,
            branch: 'main',
            upstream: null,
            ahead: 0,
            behind: 0,
            hasRemote: false,
            staged: [],
            unstaged: [{ path: 'huge.ts', status: 'M', staged: false, additions: 500, deletions: 0 }],
            untracked: [],
            branches: ['main'],
            commits: [],
            worktrees: [],
          };
        case 'code_git_checkpoint':
          return { ok: true, checkpoints: [], message: '' };
        case 'code_files_list':
          return { files: [], totalCount: 0, truncated: false };
        case 'code_scripts_load':
          return { scripts: [] };
        case 'code_git_diff':
          return {
            filePath: 'huge.ts',
            staged: false,
            isBinary: false,
            truncated: true,
            hunks: [
              {
                header: '@@ -1,1 +1,2 @@',
                oldStart: 1,
                oldLines: 1,
                newStart: 1,
                newLines: 2,
                section: '',
                lines: [{ kind: 'add', oldLine: null, newLine: 2, text: 'export const big = true;' }],
              },
            ],
            rawDiff: '',
          };
        case 'code_git_diff_base':
          return { filePath: 'huge.ts', baseRef: 'HEAD', isBinary: false, hunks: [], rawDiff: '' };
        default:
          return {};
      }
    });

    const { transport } = createSpyTransport(undefined, 'tauri');
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    render(<CodeView />);
    const openRow = await screen.findByTestId('code-diff-open-unstaged-huge.ts');
    fireEvent.click(openRow);

    const banner = await screen.findByTestId('code-diff-truncated-banner');
    expect(banner).toHaveTextContent(/256 KB/);
  });

  it('uses discovered ACP agent for new threads, pretty-prints ACP approval JSON, and collapses completed ACP tools with diff', async () => {
    const harness = installMockTauri((cmd) => {
      switch (cmd) {
        case 'ai_get_config':
          return {
            provider: 'openai',
            baseUrl: 'http://127.0.0.1:11434/v1',
            model: 'lfm3:1.7b-bf16',
            hasApiKey: false,
            systemPrompt: '',
            effectiveModel: 'lfm3:1.7b-bf16',
          };
        case 'acp_discover_agents':
          return {
            agents: [
              {
                id: 'claude',
                name: 'Claude Code',
                command: 'claude',
                args: [],
                installed: true,
                resolvedPath: '/usr/bin/claude',
                protocol: 'acp',
              },
            ],
          };
        case 'acp_thread_session':
          return {
            linked: true,
            sessionId: 'acp-sess-1',
            agentId: 'claude',
            agentName: 'Claude Code',
            workingDir: '/repo',
            status: 'waiting_approval',
            pendingApprovals: [
              {
                requestId: 'req-json-1',
                title: 'Run shell command',
                kind: 'execute',
                details: JSON.stringify({
                  description: 'Check git working tree status',
                  command: 'git status --short',
                  path: '/repo',
                }),
                plan: '',
                options: [],
                diffs: [],
              },
            ],
            activity: {
              status: 'working',
              plan: [],
              tools: [
                {
                  id: 'tool-edit-1',
                  title: 'Edit README.md',
                  kind: 'edit',
                  status: 'completed',
                  diff: { path: 'README.md', oldText: 'old line', newText: 'new line' },
                },
                {
                  id: 'tool-run-2',
                  title: 'Run tests',
                  kind: 'execute',
                  status: 'in_progress',
                  output: 'running vitest...',
                },
              ],
            },
          };
        case 'acp_session_start':
          return {
            sessionId: 'acp-sess-1',
            agentId: 'claude',
            workingDir: '/repo',
            status: 'waiting_approval',
            capabilities: { protocolVersion: 1, agentName: 'Claude Code', agentVersion: '1.0' },
          };
        case 'acp_session_poll':
          return {
            sessionId: 'acp-sess-1',
            agentId: 'claude',
            agentName: 'Claude Code',
            workingDir: '/repo',
            status: 'waiting_approval',
            capabilities: { protocolVersion: 1, agentName: 'Claude Code', agentVersion: '1.0' },
            messages: [{ id: 'm1', role: 'assistant', text: 'Done editing.', timestampMs: 1 }],
            pendingApprovals: [
              {
                requestId: 'req-json-1',
                title: 'Run shell command',
                kind: 'execute',
                details: JSON.stringify({
                  description: 'Check git working tree status',
                  command: 'git status --short',
                  path: '/repo',
                }),
                plan: '',
                options: [],
                diffs: [],
              },
            ],
            events: [],
            activity: {
              status: 'working',
              plan: [],
              tools: [
                {
                  id: 'tool-edit-1',
                  title: 'Edit README.md',
                  kind: 'edit',
                  status: 'completed',
                  diff: { path: 'README.md', oldText: 'old line', newText: 'new line' },
                },
                {
                  id: 'tool-run-2',
                  title: 'Run tests',
                  kind: 'execute',
                  status: 'in_progress',
                  output: 'running vitest...',
                },
              ],
            },
          };
        case 'acp_devices_manage':
          return { ok: true, message: '', devices: [], tailscale: { available: false, running: false, backendState: '', dnsName: '', hostName: '', login: '', displayName: '', tailnet: '', peers: [] } };
        case 'secret_drop_list_or_discard':
          return { drops: [], discardedCount: 0 };
        case 'agent_usage_summary':
          return { days: 30, pricesAsOf: '2026-12-01', inputTokens: 0, outputTokens: 0, cachedTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0, reasoningTokens: 0, totalTokens: 0, requests: 0, estimatedCostUsd: 0, costKnown: false, providers: [], models: [], daily: [] };
        case 'agent_limits_status':
          return { accounts: [] };
        case 'code_projects_list':
          return [];
        default:
          return {};
      }
    });

    const { transport, calls } = createSpyTransport(undefined, 'tauri');
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.getState().setAiConfig({
        provider: 'openai',
        baseUrl: 'http://127.0.0.1:11434/v1',
        model: 'lfm3:1.7b-bf16',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: 'lfm3:1.7b-bf16',
      });
    });

    render(<AgentsView />);

    // Discovered ACP agent is auto-selected and used for New Thread (direct aiConfig model is ignored)
    await waitFor(() => {
      expect(screen.getByTestId('agents-model-picker-btn')).toHaveTextContent('Claude Code');
    });
    expect(screen.getByTestId('agents-model-picker-btn')).not.toHaveTextContent('lfm3:1.7b-bf16');
    const newThreadBtn = screen.getByTestId('agents-new-note-thread-btn');
    fireEvent.click(newThreadBtn);
    await waitFor(() => {
      const sendCall = calls.find((c) => c.method === 'agents.send');
      expect(sendCall?.params).toMatchObject({ model: 'Claude Code' });
    });

    // Pretty-printed approval details + collapsible Raw JSON render inline in the unified thread canvas
    const approvalCard = await screen.findByTestId('acp-approval-card');
    expect(within(approvalCard).getByTestId('acp-approval-description')).toHaveTextContent(
      'Check git working tree status',
    );
    expect(within(approvalCard).getByTestId('acp-approval-command')).toHaveTextContent(
      'git status --short',
    );
    expect(within(approvalCard).getByTestId('acp-approval-path')).toHaveTextContent('/repo');
    const rawDetails = within(approvalCard).getByTestId('acp-approval-raw-json');
    expect(rawDetails.tagName.toLowerCase()).toBe('details');
    expect(rawDetails).not.toHaveAttribute('open');

    // In-progress tool call is auto-open; completed tools are collapsed behind the 1-line summary
    const runningTool = screen.getByTestId('acp-tool-call-1');
    expect(runningTool).toHaveAttribute('open');
    expect(screen.queryByTestId('acp-tool-call-0')).toBeNull();
    fireEvent.click(screen.getByTestId('agents-live-acp-tools-done-summary'));

    const completedTool = screen.getByTestId('acp-tool-call-0');
    expect(completedTool.tagName.toLowerCase()).toBe('details');
    expect(completedTool).not.toHaveAttribute('open');

    // Expanding completed Edit tool call reveals styled diff (oldText -> newText)
    fireEvent.click(screen.getByTestId('acp-tool-call-summary-0'));
    expect(completedTool).toHaveAttribute('open');
    const toolDiff = within(completedTool).getByTestId('acp-tool-diff-0');
    expect(toolDiff.querySelector('.chat-diff__line[data-kind="del"]')).toHaveTextContent('old line');
    expect(toolDiff.querySelector('.chat-diff__line[data-kind="add"]')).toHaveTextContent('new line');

    expect(harness.invoke).toHaveBeenCalledWith('acp_thread_session', expect.anything(), undefined);
    expect(ACP_EVENT).toBeTruthy();
  });

  it('settles ExtensionsView VM reload spinner without infinite loops and renders spaced keychain badge + clean WASM settings', async () => {
    let vmListCalls = 0;
    installMockTauri((cmd) => {
      if (cmd === 'ext_vm_list') {
        vmListCalls += 1;
        return {
          available: true,
          vmVersion: 'Luau 0.748',
          activeVaultPath: '/vault',
          extensions: [],
        };
      }
      return {};
    });

    const { transport } = createSpyTransport(undefined, 'tauri');
    const client = new BrulionClient(transport);
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
    });

    const extRender = render(<ExtensionsView />);
    const reloadBtn = await screen.findByTestId('ext-vm-reload-btn');
    await waitFor(() => {
      expect(reloadBtn).not.toBeDisabled();
      expect(reloadBtn.querySelector('.b-spinner')).toBeNull();
    });
    const callsAfterMount = vmListCalls;

    // Updating extensions store with an identical snapshot must NOT re-trigger ext_vm_list loop
    await act(async () => {
      const current = useAppStore.getState().extensions;
      useAppStore.setState({ extensions: current.map((e) => ({ ...e })) });
    });
    expect(vmListCalls).toBe(callsAfterMount);
    expect(reloadBtn).not.toBeDisabled();
    extRender.unmount();

    // Keychain badge renders dedicated spacing class
    const badgeRender = render(
      <CredentialStorageBadge
        keychain={{ backend: 'file-0600', available: false, storedKeys: 1 }}
        hasSecret
      />,
    );
    const badge = screen.getByTestId('sync-keychain-badge');
    expect(badge.className).toContain('settings-sync-keychain__badge');
    expect(badge).toHaveTextContent('In a local file');
    badgeRender.unmount();

    // Browser WASM Settings hides stale desktop-only IO notice and omits inverted 3/2 IO pill
    delete window.__TAURI_INTERNALS__;
    (window as unknown as Record<string, unknown>).__BRULION_WASM__ = {
      rpc: () => '{}',
      subscribe: () => () => {},
    };
    const wasmTransport = createSpyTransport(undefined, 'wasm').transport;
    const wasmClient = new BrulionClient(wasmTransport);
    await act(async () => {
      await useAppStore.getState().bootstrap(wasmClient);
      await useAppStore.getState().loadIoCapabilities();
    });

    render(<SettingsView />);
    // Anomalous 3/2 slash counter pill must not appear on IO nav item
    expect(screen.queryByTestId('settings-status-pill-io')).toBeNull();
    // Opening IO section in WASM must NOT display stale desktop-only notice
    fireEvent.click(screen.getByTestId('settings-nav-io'));
    await screen.findByTestId('settings-io-section');
    expect(screen.queryByTestId('io-web-only-notice')).toBeNull();
  });
});
