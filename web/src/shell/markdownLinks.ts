/**
 * Pure Markdown link token parsing and safe `file://` URI resolution for notes and Code projects.
 *
 * Security invariants (docs/THREAT_MODEL.md Boundary 1 & Boundary 2):
 * - Never emits executable or navigable `file://` hrefs to the browser/WebView or OS opener.
 * - Rejects traversal (`..`), NUL/control characters, non-local `file://host/...` hosts, and
 *   hidden internal directories (`.brulion/`, `.git/`, `.trash/`).
 * - Only resolves paths that fall strictly inside the active notebook (`vaultPath`), an already
 *   indexed vault page (`tree`), or a known Code project root.
 */

export interface ParsedMarkdownLinkToken {
  kind: 'inline' | 'reference';
  label: string;
  /** Raw link destination (for `inline`) or reference ID (for `reference`). */
  target: string;
  /** Optional Markdown link title (`[label](url "title")`). */
  title?: string;
}

export interface ParsedFileLink {
  /** Decoded, normalized `/` path (`C:/Users/...` on Windows, `/home/...` on Unix). */
  path: string;
  /** Human-readable path with optional `:line` / `:start-end` suffix for tooltips. */
  displayPath: string;
  /** Optional 1-based start line from `#L10` or `#L10-L20`. */
  line?: number;
  /** Optional 1-based end line from `#L10-L20`. */
  endLine?: number;
  /** Optional heading or `^block-id` fragment (empty when fragment was a `#L...` line range). */
  headingFragment: string;
  /** True if any path segment is `..`. */
  hasTraversal: boolean;
}

export interface VaultPageRefLike {
  id: string;
  title: string;
}

export interface ResolvedVaultFileLink {
  kind: 'note' | 'asset';
  /** Vault-relative path using `/` separators. */
  relPath: string;
  /** Target string suitable for `onOpenLink` / `followLink`. */
  target: string;
  /** Exact existing page ID in `tree`, if matched. */
  pageId?: string;
  line?: number;
  fragment?: string;
}

export interface CodeProjectRootLike {
  id: string;
  rootPath: string;
}

export interface ResolvedProjectFileLink {
  projectId: string;
  /** Project-relative path using `/` separators. */
  relPath: string;
  line?: number;
  endLine?: number;
}

/**
 * Regex source fragment for a Markdown link label `[...]` supporting inline code spans
 * (including `]` inside backticks) and backslash escapes, with strictly disjoint branches so
 * matching is linear-time (no ReDoS).
 */
export const MD_LINK_LABEL_SRC = '(?:`[^`\\n]+`|\\\\[^\\n]|[^`\\\\\\]\\n])+';

/**
 * Regex source fragment for a Markdown link destination inside `(...)`:
 * - `<...>` CommonMark angle-bracketed destinations (spaces allowed)
 * - Regular destinations with balanced single-level parentheses (`Rust_(lang)`, `Note%20(1).md`)
 * - Optional `"title"` or `'title'`
 */
export const MD_LINK_DEST_SRC = String.raw`(?:<[^>\n]+>|(?:[^\s()]|\([^\s()]*\))+)(?:\s+(?:"[^"\n]*"|'[^'\n]*'))?`;

const INLINE_MD_LINK_RE = new RegExp(
  `^\\[(${MD_LINK_LABEL_SRC})\\]\\((${MD_LINK_DEST_SRC})\\)$`,
);

const REF_MD_LINK_RE = new RegExp(`^\\[(${MD_LINK_LABEL_SRC})\\]\\[([^\\]\\n]+)\\]$`);

const DEST_WITH_TITLE_RE =
  /^(?:<([^>\n]+)>|((?:[^\s()]|\([^\s()]*\))+))(?:\s+(?:"([^"\n]*)"|'([^'\n]*)'))?$/;

const LINE_FRAGMENT_RE = /^L(\d+)(?:-L?(\d+))?$/i;

const WINDOWS_DRIVE_PREFIX_RE = /^\/([A-Za-z]:\/.*)$/;
const WINDOWS_DRIVE_PATH_RE = /^[A-Za-z]:\//;

const VAULT_NOTE_EXT_RE = /\.(?:md|mdenc)$/i;
const VAULT_ASSET_EXT_RE = /\.(?:pdf|base|canvas|svg|excalidraw|excalidraw\.md)$/i;

const HIDDEN_VAULT_SEGMENTS = new Set(['.brulion', '.git', '.trash', '.', '..']);
const HIDDEN_PROJECT_SEGMENTS = new Set(['.git', '.', '..']);

/**
 * Parses a single `[label](dest)` or `[label][ref]` Markdown link token.
 */
export function parseMarkdownLinkToken(token: string): ParsedMarkdownLinkToken | null {
  const inlineMatch = INLINE_MD_LINK_RE.exec(token);
  if (inlineMatch) {
    const label = inlineMatch[1] ?? '';
    const rawDest = (inlineMatch[2] ?? '').trim();
    const destMatch = DEST_WITH_TITLE_RE.exec(rawDest);
    if (!destMatch) return null;
    const target = (destMatch[1] ?? destMatch[2] ?? '').trim();
    if (!target) return null;
    const title = destMatch[3] ?? destMatch[4];
    return title !== undefined
      ? { kind: 'inline', label, target, title }
      : { kind: 'inline', label, target };
  }
  const refMatch = REF_MD_LINK_RE.exec(token);
  if (refMatch) {
    return {
      kind: 'reference',
      label: refMatch[1] ?? '',
      target: refMatch[2] ?? '',
    };
  }
  return null;
}

/**
 * Decodes valid UTF-8 percent-encoded runs (`%20`, `%C3%97`) while preserving already-decoded
 * Unicode characters and leaving malformed `%` sequences untouched.
 */
export function safePercentDecode(input: string): string {
  if (!input.includes('%')) return input;
  return input.replace(/(?:%[0-9A-Fa-f]{2})+/g, (run) => {
    try {
      return decodeURIComponent(run);
    } catch {
      return run;
    }
  });
}

function normalizePosixPath(raw: string): string {
  let path = raw.replaceAll('\\', '/');
  const winDrive = WINDOWS_DRIVE_PREFIX_RE.exec(path);
  if (winDrive) {
    path = winDrive[1]!;
  }
  path = path.replace(/\/{2,}/g, '/');
  if (path.length > 1 && !/^[A-Za-z]:\/$/.test(path) && path.endsWith('/')) {
    path = path.slice(0, -1);
  }
  return path;
}

function hasControlChar(input: string): boolean {
  for (let i = 0; i < input.length; i += 1) {
    const code = input.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f) return true;
  }
  return false;
}

/**
 * Parses a local `file://` URI (`file:///path`, `file://localhost/path`, `file:///C:/path`).
 * Rejects control characters and remote/non-local hosts (`file://evil.example/...`).
 */
export function parseFileLinkHref(href: string): ParsedFileLink | null {
  const trimmed = href.trim();
  if (!/^file:\/\//i.test(trimmed)) return null;
  if (hasControlChar(trimmed)) return null;

  const rest = trimmed.slice('file://'.length);
  const hashIdx = rest.indexOf('#');
  const beforeHash = hashIdx >= 0 ? rest.slice(0, hashIdx) : rest;
  const rawFragment = hashIdx >= 0 ? rest.slice(hashIdx + 1) : '';

  const queryIdx = beforeHash.indexOf('?');
  const authorityAndPath = queryIdx >= 0 ? beforeHash.slice(0, queryIdx) : beforeHash;

  let rawPath: string;
  if (authorityAndPath.startsWith('/')) {
    rawPath = authorityAndPath;
  } else if (/^localhost\//i.test(authorityAndPath)) {
    rawPath = authorityAndPath.slice('localhost'.length);
  } else if (/^[A-Za-z]:[\\/]/.test(authorityAndPath)) {
    rawPath = authorityAndPath;
  } else {
    // Non-local authority (e.g. file://evil.example/share/file) is rejected.
    return null;
  }

  const decodedPath = safePercentDecode(rawPath);
  if (!decodedPath || hasControlChar(decodedPath)) return null;

  const normalized = normalizePosixPath(decodedPath);
  const segments = normalized.split('/').filter((s) => s.length > 0);
  const hasTraversal = segments.some((s) => s === '..');

  const decodedFragment = rawFragment ? safePercentDecode(rawFragment).trim() : '';
  let line: number | undefined;
  let endLine: number | undefined;
  let headingFragment = '';
  if (decodedFragment) {
    const lineMatch = LINE_FRAGMENT_RE.exec(decodedFragment);
    if (lineMatch) {
      const start = Number.parseInt(lineMatch[1]!, 10);
      if (Number.isFinite(start) && start >= 1) {
        line = start;
      }
      if (lineMatch[2]) {
        const end = Number.parseInt(lineMatch[2], 10);
        if (Number.isFinite(end) && end >= (line ?? 1)) {
          endLine = end;
        }
      }
    } else {
      headingFragment = decodedFragment;
    }
  }

  const lineSuffix =
    line !== undefined ? (endLine !== undefined && endLine !== line ? `:${line}-${endLine}` : `:${line}`) : '';
  const displayPath = `${normalized}${lineSuffix}`;

  return {
    path: normalized,
    displayPath,
    ...(line !== undefined ? { line } : {}),
    ...(endLine !== undefined ? { endLine } : {}),
    headingFragment,
    hasTraversal,
  };
}

function stripRootPrefix(normalizedPath: string, rawRoot: string): string | null {
  const rootTrimmed = rawRoot.trim();
  if (!rootTrimmed) return null;
  const root = normalizePosixPath(rootTrimmed);
  if (!root) return null;

  const caseInsensitive = WINDOWS_DRIVE_PATH_RE.test(root);
  const cmpPath = caseInsensitive ? normalizedPath.toLowerCase() : normalizedPath;
  const cmpRoot = caseInsensitive ? root.toLowerCase() : root;

  if (cmpPath === cmpRoot) {
    // Points to the root directory itself, not a file inside it.
    return null;
  }
  const prefix = cmpRoot.endsWith('/') ? cmpRoot : `${cmpRoot}/`;
  if (!cmpPath.startsWith(prefix)) return null;

  const rel = normalizedPath.slice(prefix.length);
  return rel.length > 0 ? rel : null;
}

function hasHiddenSegment(relPath: string, hidden: Set<string>): boolean {
  const segments = relPath.split('/');
  return segments.some((seg) => !seg || hidden.has(seg.toLowerCase()));
}

function findMatchingPage(
  relPath: string,
  pages: readonly VaultPageRefLike[],
): VaultPageRefLike | undefined {
  const nfcRel = relPath.normalize('NFC');
  const lowerRel = nfcRel.toLowerCase();
  const exact = pages.find((p) => p.id.replaceAll('\\', '/').normalize('NFC') === nfcRel);
  if (exact) return exact;
  return pages.find((p) => p.id.replaceAll('\\', '/').normalize('NFC').toLowerCase() === lowerRel);
}

/**
 * Resolves a parsed `file://` URI to an openable note or asset inside the active vault.
 *
 * 1. Direct containment check against `vaultPath` (blocks `..`, `.brulion/`, `.git/`, `.trash/`).
 * 2. Cross-device fallback (e.g. phone viewing a remote desktop thread, or browser WASM where
 *    `vaultPath` is empty): matches an existing page `id` in `pages` by exact `/`-boundary suffix,
 *    preferring the longest path match. Never creates new pages or reads paths outside the vault.
 */
export function resolveVaultFileLink(
  parsed: ParsedFileLink,
  vaultPath: string,
  pages: readonly VaultPageRefLike[],
): ResolvedVaultFileLink | null {
  if (parsed.hasTraversal) return null;

  const relFromVault = stripRootPrefix(parsed.path, vaultPath);
  if (relFromVault) {
    if (hasHiddenSegment(relFromVault, HIDDEN_VAULT_SEGMENTS)) return null;

    const existingPage = findMatchingPage(relFromVault, pages);
    if (existingPage) {
      const base = existingPage.id.replace(/\.md$/i, '');
      const target = parsed.headingFragment ? `${base}#${parsed.headingFragment}` : base;
      return {
        kind: 'note',
        relPath: existingPage.id,
        pageId: existingPage.id,
        target,
        ...(parsed.line !== undefined ? { line: parsed.line } : {}),
        ...(parsed.headingFragment ? { fragment: parsed.headingFragment } : {}),
      };
    }

    if (VAULT_NOTE_EXT_RE.test(relFromVault)) {
      const base = relFromVault.replace(/\.md$/i, '');
      const target = parsed.headingFragment ? `${base}#${parsed.headingFragment}` : base;
      return {
        kind: 'note',
        relPath: relFromVault,
        target,
        ...(parsed.line !== undefined ? { line: parsed.line } : {}),
        ...(parsed.headingFragment ? { fragment: parsed.headingFragment } : {}),
      };
    }

    if (VAULT_ASSET_EXT_RE.test(relFromVault)) {
      const target = parsed.headingFragment
        ? `${relFromVault}#${parsed.headingFragment}`
        : relFromVault;
      return {
        kind: 'asset',
        relPath: relFromVault,
        target,
        ...(parsed.headingFragment ? { fragment: parsed.headingFragment } : {}),
      };
    }

    return null;
  }

  // Cross-device / synced-vault fallback: only match existing indexed pages in the open vault.
  if (pages.length === 0 || !VAULT_NOTE_EXT_RE.test(parsed.path)) return null;
  const nfcPath = parsed.path.normalize('NFC');
  const lowerPath = nfcPath.toLowerCase();

  let bestExact: VaultPageRefLike | null = null;
  let bestExactLen = -1;
  let bestFolded: VaultPageRefLike | null = null;
  let bestFoldedLen = -1;

  for (const page of pages) {
    const normId = page.id.replaceAll('\\', '/').normalize('NFC');
    if (!normId || hasHiddenSegment(normId, HIDDEN_VAULT_SEGMENTS)) continue;
    const suffix = `/${normId}`;
    if (nfcPath.endsWith(suffix) && normId.length > bestExactLen) {
      bestExact = page;
      bestExactLen = normId.length;
    } else if (lowerPath.endsWith(suffix.toLowerCase()) && normId.length > bestFoldedLen) {
      bestFolded = page;
      bestFoldedLen = normId.length;
    }
  }

  const matched = bestExact ?? bestFolded;
  if (!matched) return null;

  const base = matched.id.replace(/\.md$/i, '');
  const target = parsed.headingFragment ? `${base}#${parsed.headingFragment}` : base;
  return {
    kind: 'note',
    relPath: matched.id,
    pageId: matched.id,
    target,
    ...(parsed.line !== undefined ? { line: parsed.line } : {}),
    ...(parsed.headingFragment ? { fragment: parsed.headingFragment } : {}),
  };
}

const EXTENSIONLESS_FILE_NAMES = new Set([
  'makefile',
  'dockerfile',
  'containerfile',
  'license',
  'licence',
  'readme',
  'changelog',
  'authors',
  'notice',
  'copying',
  'gemfile',
  'rakefile',
  'procfile',
  'justfile',
  'brewfile',
  'jenkinsfile',
  'vagrantfile',
  'cmakelists',
  'flake',
]);

function looksLikeProjectFile(relPath: string, hasLineAnchor: boolean): boolean {
  if (hasLineAnchor) return true;
  const slash = relPath.lastIndexOf('/');
  const base = slash >= 0 ? relPath.slice(slash + 1) : relPath;
  if (!base) return false;
  if (base.includes('.')) return true;
  return EXTENSIONLESS_FILE_NAMES.has(base.toLowerCase());
}

/**
 * Resolves a parsed `file://` URI to a file strictly inside a known Code project root.
 * Checks `preferredProjectId` first (e.g. the active thread's project/worktree), then any other
 * registered project root (preferring the longest matching root for nested worktrees).
 */
export function resolveProjectFileLink(
  parsed: ParsedFileLink,
  projects: readonly CodeProjectRootLike[],
  preferredProjectId?: string | null,
): ResolvedProjectFileLink | null {
  if (parsed.hasTraversal || projects.length === 0) return null;
  const hasLineAnchor = parsed.line !== undefined;

  if (preferredProjectId) {
    const preferred = projects.find((p) => p.id === preferredProjectId);
    if (preferred) {
      const rel = stripRootPrefix(parsed.path, preferred.rootPath);
      if (
        rel &&
        !hasHiddenSegment(rel, HIDDEN_PROJECT_SEGMENTS) &&
        looksLikeProjectFile(rel, hasLineAnchor)
      ) {
        return {
          projectId: preferred.id,
          relPath: rel,
          ...(parsed.line !== undefined ? { line: parsed.line } : {}),
          ...(parsed.endLine !== undefined ? { endLine: parsed.endLine } : {}),
        };
      }
    }
  }

  let best: ResolvedProjectFileLink | null = null;
  let bestRootLen = -1;
  for (const project of projects) {
    const normRoot = normalizePosixPath(project.rootPath.trim());
    if (!normRoot || normRoot.length <= bestRootLen) continue;
    const rel = stripRootPrefix(parsed.path, normRoot);
    if (
      rel &&
      !hasHiddenSegment(rel, HIDDEN_PROJECT_SEGMENTS) &&
      looksLikeProjectFile(rel, hasLineAnchor)
    ) {
      best = {
        projectId: project.id,
        relPath: rel,
        ...(parsed.line !== undefined ? { line: parsed.line } : {}),
        ...(parsed.endLine !== undefined ? { endLine: parsed.endLine } : {}),
      };
      bestRootLen = normRoot.length;
    }
  }

  return best;
}
