import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createAutoClient } from '@/rpc';
import { DrawingBoardModal } from '@/shell/DrawingBoardModal';
import { useAppStore } from '@/store/appStore';
import { CanvasView } from './CanvasView';
import { CodeView } from './CodeView';
import { DrawingBoard } from './DrawingBoard';
import { PdfTabView } from './PdfTabView';
import { ScanView } from './m10a/scan/ScanView';

function setMockTauri(invokeImpl: (cmd: string, args?: Record<string, unknown>) => unknown) {
  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
    invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => Promise.resolve(invokeImpl(cmd, args))),
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
  };
}

function clearMockTauri() {
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
}

describe('Milestone 10A — Full Views Parity (Scan, Drawing/Ink, PDF Canvas, Code PTY/Git, Canvas)', () => {
  beforeEach(async () => {
    clearMockTauri();
    const client = createAutoClient();
    useAppStore.setState({
      client,
      drawingBoardOpen: false,
      activeDrawingPath: null,
      drawingInsertTargetPageId: null,
      scanViewOpen: false,
      scanInsertTargetPageId: null,
    });
    await useAppStore.getState().bootstrap();
  });

  afterEach(() => {
    cleanup();
    clearMockTauri();
    vi.restoreAllMocks();
  });

  it('Surface 1: ScanView opens fallback dropzone without camera, imports photo, adjusts look/rotate & filmstrip', async () => {
    useAppStore.setState({ scanViewOpen: true, scanInsertTargetPageId: 'page-1' });
    render(<ScanView />);

    expect(screen.getByTestId('scan-view')).toBeTruthy();
    await waitFor(() => {
      expect(screen.getByTestId('scan-dropzone')).toBeTruthy();
    });

    // Simulate importing an image file via hidden file input
    const origFileReader = globalThis.FileReader;
    class FakeReader {
      result: string | null = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
      onload: (() => void) | null = null;
      readAsDataURL() {
        this.onload?.();
      }
    }
    vi.stubGlobal('FileReader', FakeReader);

    const file = new File(['abc'], 'receipt.png', { type: 'image/png' });
    fireEvent.change(screen.getByTestId('scan-file-input'), { target: { files: [file] } });

    await waitFor(() => {
      expect(screen.getByTestId('scan-photo')).toBeTruthy();
    });

    // Corner handles, look segmented control, and rotate buttons are interactive
    expect(screen.getByTestId('scan-handle-tl')).toBeTruthy();
    expect(screen.getByTestId('scan-handle-br')).toBeTruthy();
    fireEvent.click(screen.getByTestId('scan-look-bw'));
    fireEvent.click(screen.getByTestId('scan-rotate-right-btn'));
    fireEvent.click(screen.getByTestId('scan-keep-page-btn'));

    await waitFor(() => {
      expect(screen.getByTestId('scan-thumb-0')).toBeTruthy();
    });

    // Discard confirmation appears when closing with scanned pages
    fireEvent.click(screen.getByTestId('scan-close-btn'));
    expect(screen.getByTestId('scan-discard-confirm')).toBeTruthy();

    vi.stubGlobal('FileReader', origFileReader);
  });

  it('Surface 2: DrawingBoardModal & DrawingBoard support highlighter, selection, paper, zoom & palm rejection', async () => {
    useAppStore.setState({ drawingBoardOpen: true });
    render(<DrawingBoardModal />);

    expect(screen.getByTestId('drawing-board-modal')).toBeTruthy();
    expect(screen.getByTestId('drawing-style-panel')).toBeTruthy();
    expect(screen.getByTestId('drawing-tool-highlighter')).toBeTruthy();
    expect(screen.getByTestId('drawing-tool-select')).toBeTruthy();

    // Switch to highlighter and draw a stroke with stylus pressure (jsdom lacks native PointerEvent init)
    fireEvent.click(screen.getByTestId('drawing-tool-highlighter'));
    const canvas = screen.getByTestId('drawing-svg-canvas');
    const makePointerEv = (type: string, x: number, y: number, pointerType: string, pressure: number) => {
      const ev = new MouseEvent(type, { bubbles: true, clientX: x, clientY: y });
      Object.defineProperty(ev, 'pointerType', { value: pointerType });
      Object.defineProperty(ev, 'pressure', { value: pressure });
      return ev;
    };
    fireEvent(canvas, makePointerEv('pointerdown', 20, 20, 'pen', 0.8));
    fireEvent(canvas, makePointerEv('pointermove', 90, 50, 'pen', 0.9));
    fireEvent(canvas, makePointerEv('pointerup', 90, 50, 'pen', 0));

    // Stylus badge appears when pen input is detected
    expect(screen.getByTestId('drawing-stylus-badge')).toBeTruthy();

    // Open paper dialog and pick grid pattern without adding <rect> to drawing-svg-canvas
    const rectsBefore = canvas.querySelectorAll('rect').length;
    fireEvent.click(screen.getByTestId('drawing-paper-btn'));
    fireEvent.click(screen.getByTestId('drawing-paper-grid'));
    expect(canvas.querySelectorAll('rect').length).toBe(rectsBefore);

    // Format switch toggles extension between .svg and .excalidraw.md
    fireEvent.click(screen.getByTestId('drawing-format-excalidraw'));
    expect((screen.getByTestId('drawing-filename-input') as HTMLInputElement).value).toMatch(
      /\.excalidraw\.md$/,
    );

    // Zoom pill updates viewBox
    fireEvent.click(screen.getByTestId('drawing-zoom-in'));
    expect(screen.getByTestId('drawing-zoom-value').textContent).toBe('125%');

    cleanup();

    // Sketch DrawingBoard inside Canvas preserves pen default, palm rejection, and vault save bar
    render(<DrawingBoard />);
    expect(screen.getByTestId('drawing-board')).toBeTruthy();
    expect(screen.getByTestId('drawing-sketch-save-btn')).toBeTruthy();

    // Enable palm rejection and verify touch pointer does not create strokes
    fireEvent.click(screen.getByTestId('drawing-style-panel-toggle'));
    fireEvent.click(screen.getByTestId('drawing-palm-toggle'));
    expect(screen.getByTestId('drawing-palm-badge')).toBeTruthy();
    const sketchSvg = screen.getByTestId('drawing-svg');
    fireEvent(sketchSvg, makePointerEv('pointerdown', 10, 10, 'touch', 0.5));
    fireEvent(sketchSvg, makePointerEv('pointermove', 40, 40, 'touch', 0.5));
    fireEvent(sketchSvg, makePointerEv('pointerup', 40, 40, 'touch', 0));
    expect(sketchSvg.querySelectorAll('[data-stroke-id]').length).toBe(0);
  });

  it('Surface 3: PdfTabView renders real canvas PdfViewer with sidebar rail, search, tools & sticky notes', async () => {
    render(<PdfTabView />);
    await waitFor(() => {
      expect(screen.getByTestId('pdf-viewer')).toBeTruthy();
    });

    expect(screen.getByTestId('pdf-viewer').getAttribute('data-renderer')).toBe('canvas');
    expect(screen.getByTestId('pdf-page-canvas-1')).toBeTruthy();
    expect(screen.getByTestId('pdf-text-layer-1')).toBeTruthy();
    expect(screen.getByTestId('pdf-thumbnails')).toBeTruthy();

    // Switch sidebar tabs (Outline / Annotations)
    fireEvent.click(screen.getByTestId('pdf-rail-tab-outline'));
    fireEvent.click(screen.getByTestId('pdf-rail-tab-annotations'));

    // Open search bar & run query
    fireEvent.click(screen.getByTestId('pdf-search-btn'));
    expect(screen.getByTestId('pdf-search-bar')).toBeTruthy();
    fireEvent.change(screen.getByTestId('pdf-search-input'), { target: { value: 'pdf' } });

    // Switch to sticky note tool, click page to place pin, and save note
    fireEvent.click(screen.getByTestId('pdf-tool-note'));
    fireEvent.mouseUp(screen.getByTestId('pdf-page-1'), { clientX: 120, clientY: 120 });
    expect(screen.getByTestId('pdf-note-card')).toBeTruthy();
    fireEvent.change(screen.getByTestId('pdf-note-text'), { target: { value: 'Check section 2' } });
    fireEvent.click(screen.getByTestId('pdf-note-save-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('pdf-annotation-list').textContent).toContain('Check section 2');
    });
  });

  it('Surface 4: CodeView renders project header, stash, AI commit, hunk staging, repo search, picker, threads & PTY terminal', async () => {
    setMockTauri((cmd) => {
      if (cmd === 'code_projects_list') {
        return [
          {
            id: 'p1',
            name: 'brulion',
            rootPath: '/repo/brulion',
            isGitRepo: true,
            currentBranch: 'main',
            dirtyCount: 1,
            addedAt: 1,
          },
        ];
      }
      if (cmd === 'code_git_status') {
        return {
          isGitRepo: true,
          branch: 'main',
          ahead: 2,
          behind: 1,
          staged: [{ path: 'src/app.ts', status: 'modified', letter: 'M' }],
          unstaged: [{ path: 'src/app.ts', status: 'modified', letter: 'M' }],
          untracked: [],
          branches: [{ name: 'main', isCurrent: true, upstream: 'origin/main' }],
          worktrees: [{ path: '/repo/brulion', branch: 'main', head: 'abc1234', detached: false, bare: false }],
          recentCommits: [],
        };
      }
      if (cmd === 'code_git_checkpoint') return { ok: true, message: '', checkpoints: [] };
      if (cmd === 'code_files_list') {
        return { files: [{ path: 'src/app.ts', language: 'ts', size: 120 }], totalCount: 1 };
      }
      if (cmd === 'code_git_diff') {
        return {
          filePath: 'src/app.ts',
          staged: false,
          isBinary: false,
          hunks: [
            {
              header: '@@ -1,2 +1,2 @@',
              lines: [
                { kind: 'del', oldLine: 1, newLine: null, prefix: '-', text: 'const a = 1;' },
                { kind: 'add', oldLine: null, newLine: 1, prefix: '+', text: 'const a = 2;' },
              ],
            },
          ],
        };
      }
      if (cmd === 'code_git_diff_base') {
        return {
          filePath: 'src/app.ts',
          baseRef: 'HEAD',
          staged: false,
          language: 'ts',
          diffText: '',
          addedLines: 1,
          removedLines: 1,
          branches: ['main'],
          hunks: [
            {
              index: 0,
              header: '@@ -1,2 +1,2 @@',
              oldStart: 1,
              oldCount: 2,
              newStart: 1,
              newCount: 2,
              rawPatch: 'diff --git a/src/app.ts b/src/app.ts\n--- a/src/app.ts\n+++ b/src/app.ts\n@@ -1,2 +1,2 @@\n-const a = 1;\n+const a = 2;\n',
              lines: [
                { kind: 'del', oldLine: 1, newLine: null, text: 'const a = 1;', tokens: [{ start: 0, end: 5, kind: 'keyword' }] },
                { kind: 'add', oldLine: null, newLine: 1, text: 'const a = 2;', tokens: [{ start: 0, end: 5, kind: 'keyword' }] },
              ],
            },
          ],
        };
      }
      if (cmd === 'code_git_pr') {
        return {
          ok: true,
          action: 'draft_ai',
          message: '',
          draftedCommit: 'feat: update app value',
          draftedTitle: 'Update app',
          draftedBody: 'Details',
          pullRequests: [],
          ghAvailable: true,
        };
      }
      if (cmd === 'code_git_stash') return { ok: true, message: '', stashes: [], status: undefined };
      if (cmd === 'code_threads_list') {
        return {
          threads: [
            {
              path: 'threads/t1.md',
              title: 'Refactor parser',
              project: 'brulion',
              section: 'active',
              neverAutoSettle: false,
              updatedAtMs: Date.now(),
            },
          ],
        };
      }
      if (cmd === 'code_pty_spawn') {
        return {
          sessionId: 'pty-1',
          projectId: 'p1',
          title: 'Terminal 1',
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
          title: 'Terminal 1',
          cwd: '/repo/brulion',
          cols: 100,
          rows: 28,
          running: true,
          usesPty: true,
          altScreen: false,
          cursorRow: 0,
          cursorCol: 2,
          cursorVisible: true,
          cursorShape: 'block',
          historySize: 0,
          historyRows: [],
          screenRows: [{ index: 0, text: '$ ready', spans: [{ text: '$ ready', fg: 'green' }] }],
        };
      }
      if (cmd === 'code_repo_search') {
        return {
          query: 'const',
          totalMatches: 1,
          filesScanned: 1,
          truncated: false,
          matches: [{ path: 'src/app.ts', line: 1, column: 0, length: 5, text: 'const a = 2;' }],
        };
      }
      if (cmd === 'code_scripts_load') {
        return {
          scripts: [{ id: 'pkg-test', name: 'test', command: 'npm test', source: 'package.json' }],
        };
      }
      return { ok: true };
    });

    render(<CodeView />);
    await waitFor(() => {
      expect(screen.getByTestId('code-project-header')).toBeTruthy();
    });

    // Header ahead/behind counts & AI commit draft
    await waitFor(() => {
      expect(screen.getByTestId('code-ahead-count').textContent).toBe('2');
      expect(screen.getByTestId('code-behind-count').textContent).toBe('1');
    });
    fireEvent.click(screen.getByTestId('code-ai-commit-btn'));
    await waitFor(() => {
      expect((screen.getByTestId('code-commit-input') as HTMLTextAreaElement).value).toBe(
        'feat: update app value',
      );
    });

    // Open diff & verify hunk staging + line selection + split switcher
    fireEvent.click(screen.getByTestId('code-diff-open-unstaged-src/app.ts'));
    await waitFor(() => {
      expect(screen.getByTestId('code-hunk-stage-0')).toBeTruthy();
    });
    fireEvent.click(screen.getByTestId('code-line-pick-0-1'));
    expect(screen.getByTestId('code-lines-bar')).toBeTruthy();
    fireEvent.click(screen.getByTestId('code-diff-layout-split'));

    // Quick File Picker (Ctrl+P)
    fireEvent.click(screen.getByTestId('code-quick-open-btn'));
    expect(screen.getByTestId('code-picker-input')).toBeTruthy();
    fireEvent.click(screen.getByTestId('code-picker-row-0'));

    // Threads drawer
    fireEvent.click(screen.getByTestId('code-threads-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('code-threads-drawer')).toBeTruthy();
      expect(screen.getByTestId('code-thread-row-threads/t1.md')).toBeTruthy();
    });
    fireEvent.click(screen.getByTestId('code-threads-close-btn'));

    // Scripts modal -> Run in terminal switches to Terminal tab and spawns PTY
    fireEvent.click(screen.getByTestId('code-scripts-btn'));
    await waitFor(() => {
      expect(screen.getByTestId('code-scripts-modal')).toBeTruthy();
      expect(screen.getByTestId('code-script-run-pkg-0')).toBeTruthy();
    });
    fireEvent.click(screen.getByTestId('code-script-run-pkg-0'));

    await waitFor(() => {
      expect(screen.getByTestId('code-terminal-tabs')).toBeTruthy();
      expect(screen.getByTestId('code-terminal-output').textContent).toContain('$ ready');
    });
  });

  it('Surface 5: CanvasView supports multi-select, align/distribute, 100-step undo/redo & SVG/PNG export menu', async () => {
    useAppStore.setState({
      activeCanvas: {
        id: 'canvas-m10a',
        title: 'Architecture',
        nodes: [
          { id: 'n1', kind: 'text', x: 40, y: 60, width: 160, height: 80, text: 'Alpha' },
          { id: 'n2', kind: 'text', x: 260, y: 180, width: 160, height: 80, text: 'Beta' },
          { id: 'n3', kind: 'text', x: 520, y: 120, width: 160, height: 80, text: 'Gamma' },
        ],
        edges: [],
      },
    });

    render(<CanvasView />);

    const n1 = screen.getByTestId('canvas-node-n1');
    const n2 = screen.getByTestId('canvas-node-n2');
    const n3 = screen.getByTestId('canvas-node-n3');

    // Shift-click to multi-select all 3 cards
    fireEvent.click(n1);
    fireEvent.click(n2, { shiftKey: true });
    fireEvent.click(n3, { shiftKey: true });

    expect(screen.getByTestId('canvas-selection-bar')).toBeTruthy();
    expect(screen.getByTestId('canvas-selection-count').textContent).toBe('3');
    expect(screen.getByTestId('canvas-selection-box')).toBeTruthy();

    // Align top & check all cards now share y = 60
    fireEvent.click(screen.getByTestId('canvas-align-top'));
    expect(n2.style.top).toBe('60px');
    expect(n3.style.top).toBe('60px');

    // Undo restores previous y positions, Redo reapplies
    fireEvent.click(screen.getByTestId('canvas-undo-btn'));
    expect(n2.style.top).toBe('180px');
    fireEvent.click(screen.getByTestId('canvas-redo-btn'));
    expect(n2.style.top).toBe('60px');

    // Distribute horizontally evenly spaces middle card
    fireEvent.click(screen.getByTestId('canvas-distribute-horizontal'));
    expect(n2.style.left).toBe('280px');

    // Batch duplicate adds 3 new cards
    fireEvent.click(screen.getByTestId('canvas-duplicate-btn'));
    expect(screen.getAllByTestId(/^canvas-node-/).length).toBe(6);

    // Export menu exposes SVG, PNG & Selection only toggle
    fireEvent.click(screen.getByTestId('canvas-export-btn'));
    expect(screen.getByTestId('canvas-export-menu')).toBeTruthy();
    expect(screen.getByTestId('canvas-export-svg')).toBeTruthy();
    expect(screen.getByTestId('canvas-export-png')).toBeTruthy();
    expect(screen.getByTestId('canvas-export-selection-toggle')).toBeTruthy();
  });
});
