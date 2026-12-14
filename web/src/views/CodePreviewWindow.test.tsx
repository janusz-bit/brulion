import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  codeOpenPreviewWindow,
  createAutoClient,
  normalizeCodePreviewUrl,
  type CodeScriptEntryDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CodeView } from './CodeView';
import { CodeScriptsModal } from './m10a/code/CodeModals';

function installMockTauri(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  const calls: Array<{ cmd: string; args: Record<string, unknown> }> = [];
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    calls.push({ cmd, args });
    return handler(cmd, args);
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

describe('Code mode previewUrl in-app window & scripts', () => {
  beforeEach(async () => {
    clearMockTauri();
    const client = createAutoClient();
    useAppStore.setState({ client });
    await useAppStore.getState().bootstrap();
  });

  afterEach(() => {
    cleanup();
    clearMockTauri();
    vi.restoreAllMocks();
  });

  it('normalizes valid http(s) preview URLs and rejects unsafe schemes, controls, empty hosts, and Tauri pseudo-hosts', () => {
    expect(normalizeCodePreviewUrl('http://127.0.0.1:5173/app?a=1')).toBe(
      'http://127.0.0.1:5173/app?a=1',
    );
    expect(normalizeCodePreviewUrl('  HTTPS://localhost:3000/dashboard  ')).toBe(
      'https://localhost:3000/dashboard',
    );
    for (const bad of [
      '',
      '   ',
      'javascript:alert(1)',
      'file:///etc/passwd',
      'data:text/html,<script>alert(1)</script>',
      'tauri://localhost',
      'asset://localhost/note.md',
      'http://',
      'http:///missing-host',
      'localhost:3000',
      'http://127.0.0.1:3000/\r\n',
      'http://127.0.0.1:3000/\nfoo',
      'http://127.0.0.1:3000\0',
      'http://tauri.localhost/',
      'https://ipc.localhost/rpc',
      'http://asset.localhost/vault',
    ]) {
      expect(normalizeCodePreviewUrl(bad), `expected rejection for ${JSON.stringify(bad)}`).toBeNull();
    }
  });

  it('invokes code_open_preview_window on Tauri desktop and falls back on mobile and web', async () => {
    // 1. Desktop Tauri opens in-app WebviewWindow
    const desktop = installMockTauri((cmd, args) => {
      if (cmd === 'code_open_preview_window') {
        return {
          openedInApp: true,
          fallbackToExternal: false,
          url: String(args.url),
          windowLabel: 'code-preview-123456789abc',
        };
      }
      return {};
    });

    const desktopRes = await codeOpenPreviewWindow('http://127.0.0.1:5173/', 'Dev Server');
    expect(desktopRes.openedInApp).toBe(true);
    expect(desktopRes.windowLabel).toBe('code-preview-123456789abc');
    expect(desktop.calls).toContainEqual({
      cmd: 'code_open_preview_window',
      args: {
        url: 'http://127.0.0.1:5173/',
        title: 'Dev Server',
      },
    });

    // 2. Mobile Tauri returns fallbackToExternal=true -> invokes plugin:opener|open_url
    const mobile = installMockTauri((cmd, args) => {
      if (cmd === 'code_open_preview_window') {
        return {
          openedInApp: false,
          fallbackToExternal: true,
          url: String(args.url),
        };
      }
      if (cmd === 'plugin:opener|open_url') {
        return undefined;
      }
      return {};
    });

    const mobileRes = await codeOpenPreviewWindow('https://example.com/preview', 'Preview');
    expect(mobileRes.openedInApp).toBe(false);
    expect(mobileRes.fallbackToExternal).toBe(true);
    expect(mobile.calls).toContainEqual({
      cmd: 'plugin:opener|open_url',
      args: {
        url: 'https://example.com/preview',
      },
    });

    // 3. Browser / WASM fallback calls window.open with noopener,noreferrer
    clearMockTauri();
    const openSpy = vi.spyOn(window, 'open').mockImplementation(() => null);
    const webRes = await codeOpenPreviewWindow('https://example.com/docs', 'Docs');
    expect(webRes.openedInApp).toBe(false);
    expect(webRes.fallbackToExternal).toBe(true);
    expect(openSpy).toHaveBeenCalledWith(
      'https://example.com/docs',
      '_blank',
      'noopener,noreferrer',
    );

    // 4. Invalid URL rejects before invoking Tauri or window.open
    openSpy.mockClear();
    const guard = installMockTauri(() => ({ ok: true }));
    await expect(codeOpenPreviewWindow('javascript:alert(1)', 'Evil')).rejects.toThrow();
    await expect(codeOpenPreviewWindow('file:///etc/passwd', 'Local')).rejects.toThrow();
    await expect(codeOpenPreviewWindow('tauri://localhost', 'Internal')).rejects.toThrow();
    expect(guard.invoke).not.toHaveBeenCalled();
    expect(openSpy).not.toHaveBeenCalled();
  });

  it('CodeScriptsModal edits, saves, opens previewUrl for custom & t3.json scripts, and rejects invalid URLs', async () => {
    let savedScripts: CodeScriptEntryDto[] = [];
    const { calls } = installMockTauri((cmd, args) => {
      if (cmd === 'code_scripts_load') {
        return {
          scripts: [
            {
              id: 's-dev',
              name: 'Podgląd żółwia',
              command: 'npm run dev',
              source: 'project',
              previewUrl: 'http://127.0.0.1:5173',
              autoOpenPreview: true,
            },
            {
              id: 't3-docs',
              name: 'Docs',
              command: 'npm run docs',
              source: 't3.json',
              previewUrl: 'http://127.0.0.1:4173/docs',
              autoOpenPreview: false,
            },
          ],
        };
      }
      if (cmd === 'code_scripts_save') {
        savedScripts = (args.scripts as CodeScriptEntryDto[]) ?? [];
        return { scripts: savedScripts };
      }
      if (cmd === 'code_open_preview_window') {
        return {
          openedInApp: true,
          fallbackToExternal: false,
          url: String(args.url),
          windowLabel: 'code-preview-abcdef012345',
        };
      }
      return {};
    });

    const onClose = vi.fn();
    const onRunScript = vi.fn();
    render(
      <CodeScriptsModal
        open
        projectId="proj-1"
        onClose={onClose}
        onRunScript={onRunScript}
      />,
    );

    // Wait for scripts to load
    const previewInput = (await screen.findByTestId(
      'code-script-preview-url-0',
    )) as HTMLInputElement;
    expect(previewInput.value).toBe('http://127.0.0.1:5173');
    expect(
      (screen.getByTestId('code-script-auto-preview-0') as HTMLInputElement).checked,
    ).toBe(true);

    // Click preview button on custom script -> invokes code_open_preview_window
    fireEvent.click(screen.getByTestId('code-script-preview-custom-0'));
    await waitFor(() => {
      expect(calls).toContainEqual({
        cmd: 'code_open_preview_window',
        args: {
          url: 'http://127.0.0.1:5173/',
          title: 'Podgląd żółwia',
        },
      });
    });

    // Click preview button on t3.json detected script -> invokes code_open_preview_window
    fireEvent.click(screen.getByTestId('code-script-preview-pkg-0'));
    await waitFor(() => {
      expect(calls).toContainEqual({
        cmd: 'code_open_preview_window',
        args: {
          url: 'http://127.0.0.1:4173/docs',
          title: 'Docs',
        },
      });
    });

    // Entering an invalid URL blocks preview invocation and shows an error
    calls.length = 0;
    fireEvent.change(previewInput, { target: { value: 'javascript:alert(1)' } });
    fireEvent.click(screen.getByTestId('code-script-preview-custom-0'));
    await waitFor(() => {
      expect(screen.getByTestId('code-scripts-error')).toBeTruthy();
    });
    expect(calls.some((c) => c.cmd === 'code_open_preview_window')).toBe(false);

    // Restoring a valid URL, adding a new script, and saving persists previewUrl & source='project'
    fireEvent.change(previewInput, { target: { value: 'http://127.0.0.1:5174/live' } });
    fireEvent.click(screen.getByTestId('code-scripts-save-btn'));
    await waitFor(() => {
      expect(onClose).toHaveBeenCalled();
    });
    expect(savedScripts).toHaveLength(1);
    expect(savedScripts[0]?.source).toBe('project');
    expect(savedScripts[0]?.previewUrl).toBe('http://127.0.0.1:5174/live');
    expect(savedScripts[0]?.autoOpenPreview).toBe(true);
  });

  it('CodeView exposes one-click header Preview button and auto-opens preview when running an autoOpenPreview script', async () => {
    const { calls } = installMockTauri((cmd, args) => {
      if (cmd === 'code_projects_list') {
        return [
          {
            id: 'p1',
            name: 'brulion',
            rootPath: '/repo/brulion',
            isGitRepo: true,
            currentBranch: 'main',
            dirtyCount: 0,
            addedAt: '2026-12-14',
          },
        ];
      }
      if (cmd === 'code_git_status') {
        return {
          isGitRepo: true,
          branch: 'main',
          ahead: 0,
          behind: 0,
          staged: [],
          unstaged: [],
          untracked: [],
          branches: [{ name: 'main', isCurrent: true, upstream: '' }],
          worktrees: [],
          recentCommits: [],
        };
      }
      if (cmd === 'code_git_checkpoint') return { ok: true, message: '', checkpoints: [] };
      if (cmd === 'code_files_list') return { files: [], totalCount: 0 };
      if (cmd === 'code_threads_list') return { threads: [] };
      if (cmd === 'code_scripts_load') {
        return {
          scripts: [
            {
              id: 'sc-preview',
              name: 'Dev',
              command: 'npm run dev',
              source: 'project',
              previewUrl: 'http://127.0.0.1:3000',
              autoOpenPreview: true,
            },
          ],
        };
      }
      if (cmd === 'code_pty_spawn') {
        return {
          sessionId: 'pty-1',
          projectId: 'p1',
          title: 'Dev',
          cwd: '/repo/brulion',
          shell: '/bin/sh',
          cols: 100,
          rows: 28,
          running: true,
          usesPty: true,
          altScreen: false,
        };
      }
      if (cmd === 'code_pty_snapshot') {
        return {
          sessionId: 'pty-1',
          projectId: 'p1',
          title: 'Dev',
          cwd: '/repo/brulion',
          cols: 100,
          rows: 28,
          running: true,
          usesPty: true,
          altScreen: false,
          cursorRow: 0,
          cursorCol: 0,
          cursorVisible: true,
          cursorShape: 'block',
          historySize: 0,
          historyRows: [],
          screenRows: [],
        };
      }
      if (cmd === 'code_open_preview_window') {
        return {
          openedInApp: true,
          fallbackToExternal: false,
          url: String(args.url),
          windowLabel: 'code-preview-111111111111',
        };
      }
      return { ok: true };
    });

    render(<CodeView />);

    // One-click Preview button appears in header once project scripts load
    const headerPreviewBtn = await screen.findByTestId('code-preview-btn');
    fireEvent.click(headerPreviewBtn);
    await waitFor(() => {
      expect(calls).toContainEqual({
        cmd: 'code_open_preview_window',
        args: {
          url: 'http://127.0.0.1:3000/',
          title: 'Dev',
        },
      });
    });

    // Running a script with autoOpenPreview=true spawns terminal AND opens preview window
    calls.length = 0;
    fireEvent.click(screen.getByTestId('code-scripts-btn'));
    const runBtn = await screen.findByTestId('code-script-run-custom-0');
    fireEvent.click(runBtn);

    await waitFor(() => {
      expect(calls).toContainEqual({
        cmd: 'code_open_preview_window',
        args: {
          url: 'http://127.0.0.1:3000/',
          title: 'Dev',
        },
      });
    });
  });
});
