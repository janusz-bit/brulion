import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type { CodeProjectDto, CodeScriptEntryDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { CodeCloneDialog, CodeProjectHeader, type CodeProjectHeaderProps } from './CodeModals';

const rpcMock = vi.hoisted(() => ({
  cloneResolve: null as ((proj: CodeProjectDto) => void) | null,
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    codeGitStash: vi.fn(async () => ({ stashes: [] })),
    codeGitWorktrees: vi.fn(async () => ({ worktrees: [] })),
    codeGitClone: vi.fn(
      () =>
        new Promise<CodeProjectDto>((resolve) => {
          rpcMock.cloneResolve = resolve;
        }),
    ),
  };
});

function makeProject(overrides: Partial<CodeProjectDto> = {}): CodeProjectDto {
  return {
    id: overrides.id ?? 'p1',
    name: overrides.name ?? 'brulion',
    rootPath: overrides.rootPath ?? '/tmp/brulion',
    addedAt: overrides.addedAt ?? '2026-12-20',
    isGitRepo: overrides.isGitRepo ?? true,
    currentBranch: overrides.currentBranch ?? 'main',
    dirtyCount: overrides.dirtyCount ?? 0,
  };
}

function makeHeaderProps(overrides: Partial<CodeProjectHeaderProps> = {}): CodeProjectHeaderProps {
  const activeProject = makeProject();
  const previewScripts: CodeScriptEntryDto[] = [
    {
      id: 's1',
      name: 'Dev',
      command: 'npm run dev',
      source: 'package.json',
      previewUrl: 'http://localhost:5173',
    },
    {
      id: 's2',
      name: 'Docs',
      command: 'npm run docs',
      source: 'package.json',
      previewUrl: 'http://localhost:4000',
    },
  ];
  return {
    projects: [activeProject, makeProject({ id: 'p2', name: 'żółw', rootPath: '/tmp/zolw' })],
    activeProject,
    branch: 'main',
    baseBranch: null,
    branches: ['main', 'feat/agents'],
    ahead: 0,
    behind: 0,
    hasRemote: true,
    remoteBusy: null,
    activeThreadsCount: 1,
    threadsOpen: false,
    onSelectProject: vi.fn(),
    onAddProject: vi.fn(),
    onBaseBranchChange: vi.fn(),
    onRemoteOp: vi.fn(),
    onOpenPr: vi.fn(),
    onOpenClone: vi.fn(),
    onOpenScripts: vi.fn(),
    previewScripts,
    onOpenPreview: vi.fn(),
    onOpenInIde: vi.fn(),
    onQuickOpen: vi.fn(),
    onToggleThreads: vi.fn(),
    onStashChanged: vi.fn(),
    ...overrides,
  };
}

beforeEach(async () => {
  rpcMock.cloneResolve = null;
  await loadLanguage('en');
  useAppStore.setState({ language: 'en' });
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('CodeProjectHeader popovers', () => {
  it('enforces mutual exclusion across all six header popovers', async () => {
    render(<CodeProjectHeader {...makeHeaderProps()} />);

    const popovers: Array<{ trigger: string; menu: string }> = [
      { trigger: 'code-project-switcher', menu: 'code-project-menu' },
      { trigger: 'code-branch-pill', menu: 'code-base-popover' },
      { trigger: 'code-stash-btn', menu: 'code-stash-popover' },
      { trigger: 'code-preview-btn', menu: 'code-preview-menu' },
      { trigger: 'code-open-in-btn', menu: 'code-open-in-menu' },
      { trigger: 'code-header-more-btn', menu: 'code-header-more-menu' },
    ];

    for (const current of popovers) {
      fireEvent.click(screen.getByTestId(current.trigger));
      expect(await screen.findByTestId(current.menu)).toBeInTheDocument();
      for (const other of popovers) {
        if (other.menu !== current.menu) {
          expect(screen.queryByTestId(other.menu)).toBeNull();
        }
      }
    }
  });

  it('dismisses the open popover on Escape key', () => {
    render(<CodeProjectHeader {...makeHeaderProps()} />);

    fireEvent.click(screen.getByTestId('code-project-switcher'));
    expect(screen.getByTestId('code-project-menu')).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('code-project-menu')).toBeNull();
  });

  it('dismisses the open popover on outside pointer-down click without dismissing on inside click', () => {
    render(
      <div>
        <div data-testid="outside-area">Outside</div>
        <CodeProjectHeader {...makeHeaderProps()} />
      </div>,
    );

    fireEvent.click(screen.getByTestId('code-branch-pill'));
    const popover = screen.getByTestId('code-base-popover');
    expect(popover).toBeInTheDocument();

    // Pointer-down inside the popover keeps it open
    fireEvent.pointerDown(popover);
    expect(screen.getByTestId('code-base-popover')).toBeInTheDocument();

    // Pointer-down outside closes it
    fireEvent.pointerDown(screen.getByTestId('outside-area'));
    expect(screen.queryByTestId('code-base-popover')).toBeNull();
  });
});

describe('CodeCloneDialog progress', () => {
  it('renders an honest indeterminate progressbar without a fake 50% while cloning', async () => {
    const onCloned = vi.fn();
    render(
      <CodeCloneDialog
        open
        projectId="p1"
        branches={['main']}
        onClose={vi.fn()}
        onCloned={onCloned}
        onOpenWorktree={vi.fn()}
        onWorktreesChanged={vi.fn()}
      />,
    );

    fireEvent.change(screen.getByTestId('code-clone-url-input'), {
      target: { value: 'https://github.com/janusz-bit/brulion.git' },
    });
    fireEvent.change(screen.getByTestId('code-clone-dest-input'), {
      target: { value: '/tmp/clones' },
    });
    fireEvent.click(screen.getByTestId('code-clone-submit-btn'));

    const progress = await screen.findByTestId('code-clone-progress');
    expect(progress).toHaveAttribute('role', 'progressbar');
    expect(progress).toHaveAttribute('data-indeterminate', 'true');
    expect(progress).not.toHaveAttribute('aria-valuenow');
    expect(progress.textContent).not.toContain('50');
    expect(progress.textContent).not.toContain('%');

    rpcMock.cloneResolve?.(makeProject({ id: 'p3', rootPath: '/tmp/clones/brulion' }));
    await waitFor(() => {
      expect(onCloned).toHaveBeenCalledTimes(1);
    });
    expect(screen.queryByTestId('code-clone-progress')).toBeNull();
  });
});
