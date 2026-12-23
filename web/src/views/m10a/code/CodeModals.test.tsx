import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type { CodeProjectDto, CodeScriptEntryDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { listStylesheets, readRawStylesheet } from '@/test/stylesheets';
import {
  CodeCloneDialog,
  CodePrDialog,
  CodeProjectHeader,
  CodeScriptsModal,
  type CodeProjectHeaderProps,
} from './CodeModals';

const rpcMock = vi.hoisted(() => ({
  cloneResolve: null as ((proj: CodeProjectDto) => void) | null,
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    codeGitStash: vi.fn(async () => ({ stashes: [] })),
    codeGitWorktrees: vi.fn(async () => ({
      worktrees: [
        { path: '/tmp/żółw', branch: 'main', isMain: true },
        { path: '/tmp/żółw-poprawka', branch: 'poprawka/jaźń', isMain: false },
      ],
    })),
    codeGitPr: vi.fn(async () => ({
      pullRequests: [
        {
          number: 7,
          title: 'Popraw żółwia',
          state: 'OPEN',
          isDraft: false,
          headRef: 'poprawka/jaźń',
          baseRef: 'main',
          url: 'https://example.com/7',
        },
      ],
    })),
    codeScriptsLoad: vi.fn(async () => ({
      scripts: [
        { id: 'c1', name: 'serwer', command: 'npm run dev', source: 'project', previewUrl: '' },
        { id: 'p1', name: 'build', command: 'vite build', source: 'package.json' },
      ],
    })),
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

describe('The dialogs of Code mode', () => {
  /** Class names that no stylesheet has a rule for. */
  function classesWithoutRule(root: HTMLElement): string[] {
    const css = listStylesheets().map(readRawStylesheet).join('\n');
    const names = new Set<string>();
    for (const el of [root, ...root.querySelectorAll<HTMLElement>('*')]) {
      for (const name of el.classList) if (/^(cide|m10a|ink)-/.test(name)) names.add(name);
    }
    return [...names].filter((name) => !new RegExp(`\\.${name}(?![\\w-])`).test(css)).sort();
  }

  /** Every field has the shared look and a name of its own. */
  function expectSharedFields(root: HTMLElement) {
    const fields = [
      ...root.querySelectorAll<HTMLInputElement>('input:not([type=checkbox]), select, textarea'),
    ];
    expect(fields.length).toBeGreaterThan(0);
    for (const field of fields) {
      expect(field).toHaveClass('b-field');
      expect(field.labels?.[0]?.textContent).toBeTruthy();
    }
  }

  const noop = () => {};

  it('clone and worktrees: shared title row, fields and rows, closed by its button', async () => {
    const onClose = vi.fn();
    render(
      <CodeCloneDialog
        open
        projectId="p1"
        branches={['main']}
        onClose={onClose}
        onCloned={noop}
        onOpenWorktree={noop}
        onWorktreesChanged={noop}
      />,
    );
    const dialog = screen.getByRole('dialog');
    expectSharedFields(dialog);
    expect(screen.getByLabelText('Repository URL')).toBe(screen.getByTestId('code-clone-url-input'));
    expect(classesWithoutRule(dialog)).toEqual([]);

    fireEvent.click(screen.getByTestId('code-clone-tabs-worktrees'));
    expect(await screen.findByText('/tmp/żółw-poprawka')).toBeInTheDocument();
    expectSharedFields(dialog);
    expect(classesWithoutRule(dialog)).toEqual([]);
    fireEvent.click(screen.getByTestId('code-clone-close'));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('pull requests: every tab has the shared look', async () => {
    const onClose = vi.fn();
    render(
      <CodePrDialog
        open
        projectId="p1"
        projectName="Żółw"
        currentBranch="poprawka/jaźń"
        branches={['main']}
        hasRemote
        onClose={onClose}
        onSwitchBranch={noop}
      />,
    );
    const dialog = screen.getByRole('dialog');
    expectSharedFields(dialog);
    expect(classesWithoutRule(dialog)).toEqual([]);

    fireEvent.click(screen.getByTestId('code-pr-tabs-open'));
    expect(await screen.findByText('Popraw żółwia')).toBeInTheDocument();
    expect(classesWithoutRule(dialog)).toEqual([]);

    fireEvent.click(screen.getByTestId('code-pr-tabs-publish'));
    expect(screen.getByLabelText('Repository name')).toHaveValue('Żółw');
    expectSharedFields(dialog);
    fireEvent.click(screen.getByTestId('code-pr-close'));
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('project scripts: the list and the JSON have the shared look', async () => {
    const onClose = vi.fn();
    render(<CodeScriptsModal open projectId="p1" onClose={onClose} onRunScript={noop} />);
    const dialog = screen.getByRole('dialog');
    expect(await screen.findByDisplayValue('npm run dev')).toBeInTheDocument();
    expect(screen.getByText('vite build')).toBeInTheDocument();
    expectSharedFields(dialog);
    expect(classesWithoutRule(dialog)).toEqual([]);

    fireEvent.click(screen.getByTestId('code-scripts-raw-toggle'));
    expectSharedFields(dialog);
    expect(classesWithoutRule(dialog)).toEqual([]);
    fireEvent.click(screen.getByTestId('code-scripts-close'));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
