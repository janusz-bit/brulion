import { describe, expect, it } from 'vitest';
import {
  parseFileLinkHref,
  parseMarkdownLinkToken,
  resolveProjectFileLink,
  resolveVaultFileLink,
  safePercentDecode,
} from './markdownLinks';

describe('parseMarkdownLinkToken', () => {
  it('parses inline links with backtick code spans (including brackets), balanced parens, angle brackets, and titles', () => {
    expect(
      parseMarkdownLinkToken(
        '[`/home/dinosaur/Brulion/notatnik`](file:///home/dinosaur/Brulion/notatnik)',
      ),
    ).toEqual({
      kind: 'inline',
      label: '`/home/dinosaur/Brulion/notatnik`',
      target: 'file:///home/dinosaur/Brulion/notatnik',
    });

    expect(
      parseMarkdownLinkToken('[`arr[0]`](file:///repo/src/lib.rs#L10-L20)'),
    ).toEqual({
      kind: 'inline',
      label: '`arr[0]`',
      target: 'file:///repo/src/lib.rs#L10-L20',
    });

    expect(
      parseMarkdownLinkToken('[Rust](https://en.wikipedia.org/wiki/Rust_(programming_language))'),
    ).toEqual({
      kind: 'inline',
      label: 'Rust',
      target: 'https://en.wikipedia.org/wiki/Rust_(programming_language)',
    });

    expect(
      parseMarkdownLinkToken('[Note (1).md](file:///vault/Note%20(1).md)'),
    ).toEqual({
      kind: 'inline',
      label: 'Note (1).md',
      target: 'file:///vault/Note%20(1).md',
    });

    expect(
      parseMarkdownLinkToken('[My Note](<file:///home/user/My Note.md> "Vault note")'),
    ).toEqual({
      kind: 'inline',
      label: 'My Note',
      target: 'file:///home/user/My Note.md',
      title: 'Vault note',
    });

    expect(parseMarkdownLinkToken('[Brulion][docs]')).toEqual({
      kind: 'reference',
      label: 'Brulion',
      target: 'docs',
    });
  });
});

describe('safePercentDecode & parseFileLinkHref', () => {
  it('decodes mixed percent-encoding and raw Unicode safely without throwing on malformed %', () => {
    expect(
      safePercentDecode('Full%20Body%203×%20w%20tygodniu%20—%20Built%20With%20Science.md'),
    ).toBe('Full Body 3× w tygodniu — Built With Science.md');
    expect(safePercentDecode('100% ready %E0%A4%A %ZZ')).toBe('100% ready %E0%A4%A %ZZ');
  });

  it('parses Unix, localhost, and Windows file:// URIs with line ranges and heading fragments', () => {
    expect(
      parseFileLinkHref('file:///home/dinosaur/Brulion/notatnik/journals/2026-12-19.md'),
    ).toEqual({
      path: '/home/dinosaur/Brulion/notatnik/journals/2026-12-19.md',
      displayPath: '/home/dinosaur/Brulion/notatnik/journals/2026-12-19.md',
      headingFragment: '',
      hasTraversal: false,
    });

    expect(parseFileLinkHref('file://localhost/tmp/file.rs#L12-L34')).toEqual({
      path: '/tmp/file.rs',
      displayPath: '/tmp/file.rs:12-34',
      line: 12,
      endLine: 34,
      headingFragment: '',
      hasTraversal: false,
    });

    expect(parseFileLinkHref('file:///C:/Users/Jan/Notatki/Plan.md#Sekcja%201')).toEqual({
      path: 'C:/Users/Jan/Notatki/Plan.md',
      displayPath: 'C:/Users/Jan/Notatki/Plan.md',
      headingFragment: 'Sekcja 1',
      hasTraversal: false,
    });
  });

  it('rejects non-local hosts and control characters, and flags .. traversal (including percent-encoded)', () => {
    expect(parseFileLinkHref('file://evil.example/share/note.md')).toBeNull();
    expect(parseFileLinkHref('file:///tmp/bad\u0000.md')).toBeNull();
    expect(parseFileLinkHref('javascript:alert(1)')).toBeNull();

    expect(parseFileLinkHref('file:///vault/%2e%2e/secret.md')?.hasTraversal).toBe(true);
    expect(parseFileLinkHref('file:///vault/sub/../secret.md')?.hasTraversal).toBe(true);
  });
});

describe('resolveVaultFileLink', () => {
  const vaultPath = '/home/dinosaur/Brulion/notatnik';
  const pages = [
    { id: 'journals/2026-12-19.md', title: '2026-12-19' },
    {
      id: 'Import/Trilium/Zdrowie/Full Body 3× w tygodniu — Built With Science.md',
      title: 'Full Body 3× w tygodniu — Built With Science',
    },
    { id: 'system promt.md', title: 'system promt' },
    { id: 'partia z dominikiem.md', title: 'partia z dominikiem' },
  ];

  it('resolves notes inside the active vault including spaces and Unicode characters', () => {
    const journal = parseFileLinkHref(
      'file:///home/dinosaur/Brulion/notatnik/journals/2026-12-19.md',
    )!;
    expect(resolveVaultFileLink(journal, vaultPath, pages)).toEqual({
      kind: 'note',
      relPath: 'journals/2026-12-19.md',
      pageId: 'journals/2026-12-19.md',
      target: 'journals/2026-12-19',
    });

    const unicode = parseFileLinkHref(
      'file:///home/dinosaur/Brulion/notatnik/Import/Trilium/Zdrowie/Full%20Body%203×%20w%20tygodniu%20—%20Built%20With%20Science.md',
    )!;
    expect(resolveVaultFileLink(unicode, vaultPath, pages)).toEqual({
      kind: 'note',
      relPath: 'Import/Trilium/Zdrowie/Full Body 3× w tygodniu — Built With Science.md',
      pageId: 'Import/Trilium/Zdrowie/Full Body 3× w tygodniu — Built With Science.md',
      target: 'Import/Trilium/Zdrowie/Full Body 3× w tygodniu — Built With Science',
    });
  });

  it('returns null for the vault root directory, hidden vault dirs, traversal, and outside paths', () => {
    const rootDir = parseFileLinkHref('file:///home/dinosaur/Brulion/notatnik')!;
    expect(resolveVaultFileLink(rootDir, vaultPath, pages)).toBeNull();

    const hidden = parseFileLinkHref('file:///home/dinosaur/Brulion/notatnik/.brulion/config.json')!;
    expect(resolveVaultFileLink(hidden, vaultPath, pages)).toBeNull();

    const gitDir = parseFileLinkHref('file:///home/dinosaur/Brulion/notatnik/.git/HEAD')!;
    expect(resolveVaultFileLink(gitDir, vaultPath, pages)).toBeNull();

    const traversal = parseFileLinkHref('file:///home/dinosaur/Brulion/notatnik/%2e%2e/etc/passwd')!;
    expect(resolveVaultFileLink(traversal, vaultPath, pages)).toBeNull();

    const passwd = parseFileLinkHref('file:///etc/passwd')!;
    expect(resolveVaultFileLink(passwd, vaultPath, pages)).toBeNull();
  });

  it('resolves synced cross-device vault note paths by exact / suffix match against indexed pages', () => {
    const fromDesktop = parseFileLinkHref(
      'file:///home/dinosaur/Brulion/notatnik/journals/2026-12-19.md',
    )!;
    expect(resolveVaultFileLink(fromDesktop, '/data/user/0/brulion/files/vault', pages)).toEqual({
      kind: 'note',
      relPath: 'journals/2026-12-19.md',
      pageId: 'journals/2026-12-19.md',
      target: 'journals/2026-12-19',
    });
  });

  it('supports Windows vault roots case-insensitively and vault asset files like PDF/Canvas', () => {
    const winPdf = parseFileLinkHref('file:///C:/Users/Jan/Notatki/docs/Plan.pdf#page=3')!;
    expect(resolveVaultFileLink(winPdf, 'c:\\Users\\Jan\\Notatki', [])).toEqual({
      kind: 'asset',
      relPath: 'docs/Plan.pdf',
      target: 'docs/Plan.pdf#page=3',
      fragment: 'page=3',
    });
  });
});

describe('resolveProjectFileLink', () => {
  const projects = [
    { id: 'proj-main', rootPath: '/home/user/brulion' },
    { id: 'proj-wt', rootPath: '/home/user/brulion/wt-fix' },
  ];

  it('resolves project files with line numbers, preferring active project and longest nested root', () => {
    const parsed = parseFileLinkHref('file:///home/user/brulion/web/src/views/AgentsView.tsx#L399-L420')!;
    expect(resolveProjectFileLink(parsed, projects, 'proj-main')).toEqual({
      projectId: 'proj-main',
      relPath: 'web/src/views/AgentsView.tsx',
      line: 399,
      endLine: 420,
    });

    const wtFile = parseFileLinkHref('file:///home/user/brulion/wt-fix/Makefile')!;
    expect(resolveProjectFileLink(wtFile, projects, null)).toEqual({
      projectId: 'proj-wt',
      relPath: 'Makefile',
    });
  });

  it('rejects project directories, .git paths, and traversal', () => {
    const dir = parseFileLinkHref('file:///home/user/brulion/web/src')!;
    expect(resolveProjectFileLink(dir, projects, 'proj-main')).toBeNull();

    const git = parseFileLinkHref('file:///home/user/brulion/.git/config')!;
    expect(resolveProjectFileLink(git, projects, 'proj-main')).toBeNull();

    const traversal = parseFileLinkHref('file:///home/user/brulion/../secret.txt')!;
    expect(resolveProjectFileLink(traversal, projects, 'proj-main')).toBeNull();
  });
});
