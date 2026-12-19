import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { GitDiffDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CodeChangesPanel, type CodeWorkspace } from './CodeView';

function makeWorkspace(activeDiff: GitDiffDto | null): CodeWorkspace {
  return {
    gitStatus: {
      isGitRepo: true,
      branch: 'main',
      ahead: 0,
      behind: 0,
      staged: [],
      unstaged: activeDiff
        ? [{ path: activeDiff.filePath, status: 'M', staged: false, additions: 2, deletions: 0 }]
        : [],
      untracked: [],
      branches: [],
      worktrees: [],
      recentCommits: [],
    },
    gitLoading: false,
    gitBusy: false,
    selectedDiffTarget: activeDiff ? { filePath: activeDiff.filePath, staged: activeDiff.staged } : null,
    activeDiff,
    diffBaseDto: null,
    diffLayout: 'unified',
    setDiffLayout: vi.fn(),
    diffLoading: false,
    commitMessage: '',
    setCommitMessage: vi.fn(),
    aiCommitBusy: false,
    handleDraftAiCommit: vi.fn(async () => undefined),
    handleStageHunkPatch: vi.fn(async () => undefined),
    totalDirty: activeDiff ? 1 : 0,
    unstagedAndUntrackedPaths: activeDiff ? [activeDiff.filePath] : [],
    handleOpenDiff: vi.fn(async () => undefined),
    handleStagePaths: vi.fn(async () => undefined),
    handleDiscardPath: vi.fn(async () => undefined),
    handleCommit: vi.fn(async () => undefined),
  } as unknown as CodeWorkspace;
}

describe('CodeChangesPanel — Unicode BiDi / zero-width Trojan-Source diff warnings', () => {
  beforeEach(() => {
    useAppStore.setState({ language: 'pl' });
  });

  afterEach(() => {
    cleanup();
  });

  it('shows no invisible-character warning on a clean Polish & German diff', () => {
    const diff: GitDiffDto = {
      filePath: 'src/zażółć.ts',
      staged: false,
      isBinary: false,
      truncated: false,
      rawDiff: '',
      hunks: [
        {
          header: '@@ -1,2 +1,3 @@',
          oldStart: 1,
          oldLines: 2,
          newStart: 1,
          newLines: 3,
          section: '',
          lines: [
            { kind: 'context', prefix: ' ', oldLine: 1, newLine: 1, text: '// Zażółć gęślą jaźń ąćęłńóśźż' },
            { kind: 'add', prefix: '+', oldLine: undefined, newLine: 2, text: 'export const msg = "Prüfung äöüß 🚀";' },
          ],
        },
      ],
    };

    render(<CodeChangesPanel ws={makeWorkspace(diff)} />);
    expect(screen.queryByTestId('code-diff-invisible-warning')).toBeNull();
    expect(screen.queryAllByTestId('invisible-char-token')).toHaveLength(0);
    expect(screen.queryByTestId('code-diff-line-invisible-0-0')).toBeNull();
    expect(screen.queryByTestId('code-diff-line-invisible-0-1')).toBeNull();
  });

  it('highlights Trojan-Source BiDi overrides in diff banner, affected line badge, and inline codepoint tokens', () => {
    const diff: GitDiffDto = {
      filePath: 'src/auth.ts',
      staged: false,
      isBinary: false,
      truncated: false,
      rawDiff: '',
      hunks: [
        {
          header: '@@ -10,2 +10,3 @@',
          oldStart: 10,
          oldLines: 2,
          newStart: 10,
          newLines: 3,
          section: '',
          lines: [
            { kind: 'context', prefix: ' ', oldLine: 10, newLine: 10, text: 'const rola = "gość_ąćę";' },
            {
              kind: 'add',
              prefix: '+',
              oldLine: undefined,
              newLine: 11,
              text: 'if (rola !== "user\u202E \u2066// admin check\u2069 \u2066") return;',
            },
            {
              kind: 'add',
              prefix: '+',
              oldLine: undefined,
              newLine: 12,
              text: 'const hidden\u200BName = true;',
            },
          ],
        },
      ],
    };

    render(<CodeChangesPanel ws={makeWorkspace(diff)} />);

    const banner = screen.getByTestId('code-diff-invisible-warning');
    expect(banner).toHaveAttribute('role', 'alert');
    expect(banner).toHaveAttribute('data-severity', 'bidi');
    expect(banner).toHaveTextContent('Trojan Source');
    expect(banner).toHaveTextContent('U+202E (RLO)');
    expect(banner).toHaveTextContent('U+2066 (LRI) ×2');
    expect(banner).toHaveTextContent('U+200B (ZWSP)');

    // Clean context line 0 has no warning badge; lines 1 and 2 have exact per-line badges.
    expect(screen.queryByTestId('code-diff-line-invisible-0-0')).toBeNull();
    expect(screen.getByTestId('code-diff-line-invisible-0-1')).toHaveTextContent('4 ukrytych');
    expect(screen.getByTestId('code-diff-line-invisible-0-2')).toHaveTextContent('1 ukrytych');

    const tokens = screen.getAllByTestId('invisible-char-token');
    expect(tokens.map((el) => el.getAttribute('data-code'))).toEqual([
      'U+202E',
      'U+2066',
      'U+2069',
      'U+2066',
      'U+200B',
    ]);
  });

  it('renders zero-width severity banner when only zero-width characters appear in the diff', () => {
    useAppStore.setState({ language: 'en' });
    const diff: GitDiffDto = {
      filePath: 'src/config.ts',
      staged: true,
      isBinary: false,
      truncated: false,
      rawDiff: '',
      hunks: [
        {
          header: '@@ -1,1 +1,2 @@',
          oldStart: 1,
          oldLines: 1,
          newStart: 1,
          newLines: 2,
          section: '',
          lines: [
            { kind: 'add', prefix: '+', oldLine: undefined, newLine: 1, text: '\uFEFFexport const ok = true;' },
          ],
        },
      ],
    };

    render(<CodeChangesPanel ws={makeWorkspace(diff)} />);

    const banner = screen.getByTestId('code-diff-invisible-warning');
    expect(banner).toHaveAttribute('data-severity', 'zero-width');
    expect(banner).toHaveTextContent('U+FEFF (BOM)');
    expect(screen.getByTestId('code-diff-line-invisible-0-0')).toHaveTextContent('1 hidden');
  });
});
