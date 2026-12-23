import {
  AlertCircle,
  Bookmark,
  BookOpen,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  FileText,
  Filter,
  Paperclip,
  Plus,
  RefreshCw,
  Replace,
  Search,
  SlidersHorizontal,
  Sparkles,
  X,
} from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, Chip, EmptyState, Menu, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useLatestWins } from '@/utils/latestWins';
import {
  DEFAULT_SEMANTIC_STATUS,
  diagLogEvent,
  isTauriRuntime,
  normalizeRpcError,
  semanticReindex,
  semanticSearch,
  semanticStatus,
  type SearchAttachment,
  type SearchResult,
  type SemanticHitDto,
  type SemanticStatusDto,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useItemContextMenu } from '@/shell/itemContextMenu';
import { pageOpenEntries, usePageActionDeps } from '@/shell/pageActions';
import { renderTaskTokens } from '@/shell/taskTokens';
import { useViewport } from '@/shell/useViewport';
import { useAppStore } from '@/store/appStore';

function normalizeSearchMatch(input: string): string {
  return input
    .toLowerCase()
    .replaceAll('ł', 'l')
    .replaceAll('ß', 'ss')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
}

const OBSIDIAN_OPERATOR_RX =
  /(^|\s)-?(?:tag|path|file|folder|status|has|line|block|section|task|task-todo|task-done|content|created|modified|due|prop|match-case|ignore-case):(?:"[^"]*"|\([^)]*\)|[^\s)]+)/gi;

/**
 * Extracts searchable plain text terms from a query after stripping Obsidian / Brulion
 * operators (`tag:`, `path:`, `file:`, `-excluded`, `[prop:val]`, `/regex/`, boolean keywords).
 */
export function extractHighlightTerms(rawQuery: string): string[] {
  const stripped = rawQuery
    .replace(OBSIDIAN_OPERATOR_RX, ' ')
    .replace(/\[[^\]]+\]/g, ' ')
    .replace(/(^|\s)\/(?:\\.|[^/\s])+\/[gimsuy]*(?=\s|$)/g, ' ')
    .replace(/(^|\s)-(?:"[^"]*"|\S+)/g, ' ');

  const terms: string[] = [];
  const tokenRx = /"([^"]+)"|(\S+)/g;
  let match: RegExpExecArray | null;
  while ((match = tokenRx.exec(stripped)) !== null) {
    const raw = (match[1] ?? match[2] ?? '').replace(/^[()]+|[()]+$/g, '').trim();
    if (!raw || raw === '-' || raw === 'OR' || raw === 'AND' || raw === 'NOT') continue;
    terms.push(raw);
  }
  return terms;
}

function foldCharForHighlight(ch: string): string {
  return ch
    .toLowerCase()
    .replaceAll('ł', 'l')
    .replaceAll('ß', 'ss')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
}

export function highlightText(snippet: string, terms: string[]): ReactNode {
  const foldedTerms = terms
    .map((term) => normalizeSearchMatch(term.trim()))
    .filter((term) => term.length > 0);
  if (foldedTerms.length === 0) return snippet;

  // Build folded text while mapping every folded character back to its original UTF-16 span.
  let folded = '';
  const origStart: number[] = [];
  const origEnd: number[] = [];
  for (let i = 0; i < snippet.length; ) {
    const cp = snippet.codePointAt(i)!;
    const ch = String.fromCodePoint(cp);
    const nextIdx = i + ch.length;
    if (/\p{Mn}/u.test(ch)) {
      if (origEnd.length > 0) {
        origEnd[origEnd.length - 1] = nextIdx;
      }
      i = nextIdx;
      continue;
    }
    const mapped = foldCharForHighlight(ch);
    for (let k = 0; k < mapped.length; k += 1) {
      folded += mapped[k]!;
      origStart.push(i);
      origEnd.push(nextIdx);
    }
    i = nextIdx;
  }

  const ranges: Array<[number, number]> = [];
  for (const term of foldedTerms) {
    let from = 0;
    while (from <= folded.length - term.length) {
      const idx = folded.indexOf(term, from);
      if (idx === -1) break;
      const start = origStart[idx]!;
      const end = origEnd[idx + term.length - 1]!;
      if (end > start) {
        ranges.push([start, end]);
      }
      from = idx + Math.max(1, term.length);
    }
  }
  if (ranges.length === 0) return snippet;

  ranges.sort((a, b) => a[0] - b[0] || b[1] - a[1]);
  const merged: Array<[number, number]> = [];
  for (const [s, e] of ranges) {
    const prev = merged[merged.length - 1];
    if (!prev || s > prev[1]) {
      merged.push([s, e]);
    } else if (e > prev[1]) {
      prev[1] = e;
    }
  }

  const nodes: ReactNode[] = [];
  let cursor = 0;
  merged.forEach(([s, e], idx) => {
    if (s > cursor) {
      nodes.push(snippet.slice(cursor, s));
    }
    nodes.push(
      <mark key={`m-${idx}-${s}`} className="search-mark">
        {snippet.slice(s, e)}
      </mark>,
    );
    cursor = e;
  });
  if (cursor < snippet.length) {
    nodes.push(snippet.slice(cursor));
  }
  return nodes;
}

export function splitSnippetBreadcrumb(snippet: string): { ancestors: string[]; body: string } {
  if (!snippet.includes(' › ')) {
    return { ancestors: [], body: snippet };
  }
  const parts = snippet
    .split(' › ')
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
  if (parts.length <= 1) {
    return { ancestors: [], body: snippet };
  }
  return {
    ancestors: parts.slice(0, -1),
    body: parts[parts.length - 1]!,
  };
}

function renderSnippetBreadcrumb(ancestors: string[]): ReactNode {
  if (ancestors.length === 0) return null;
  return (
    <div className="search-result__breadcrumb" data-testid="search-result-breadcrumb">
      {ancestors.map((crumb, idx) => (
        <span key={`${idx}-${crumb}`} className="search-result__crumb">
          {idx > 0 ? (
            <span className="search-result__crumb-sep" aria-hidden="true">
              ›
            </span>
          ) : null}
          <span>{crumb}</span>
        </span>
      ))}
      <span className="search-result__crumb-sep" aria-hidden="true">
        ›
      </span>
    </div>
  );
}

/** While attachments are still being read, the search is asked again this often. */
const ATTACHMENTS_POLL_MS = 150;

type Translate = ReturnType<typeof useI18n>['t'];

/** "PDF", "DOCX", …: the file type as its extension says it; a picture by its word. */
export function attachmentFormatLabel(t: Translate, attachment: SearchAttachment): string {
  return attachment.format === 'picture'
    ? t('searchAttachmentPicture')
    : attachment.format.toUpperCase();
}

/**
 * Where in the file the text was found: a PDF's page, a presentation's slide, a spreadsheet's
 * sheet, a document's part — "page 3 of 12" — or that only the file's name matched.
 */
export function attachmentPlaceLabel(t: Translate, attachment: SearchAttachment): string {
  const { page, pageCount } = attachment;
  if (page === undefined) return t('searchAttachmentNameMatch');
  const unit =
    attachment.format === 'pdf'
      ? 'Page'
      : attachment.format === 'pptx' || attachment.format === 'ppt' || attachment.format === 'odp'
        ? 'Slide'
        : attachment.format === 'xlsx' || attachment.format === 'ods'
          ? 'Sheet'
          : 'Part';
  return pageCount !== undefined && pageCount >= page
    ? t(`searchAttachment${unit}Of`, { page, total: pageCount })
    : t(`searchAttachment${unit}`, { page });
}

function toPercent(value: number): number {
  const clamped = Math.max(0, Math.min(1, Number.isFinite(value) ? value : 0));
  return Math.round(clamped * 100);
}

interface ExtraMatchLine {
  id: string;
  text: string;
}

/** One condition a note's line must meet to count as another match ("+K more in this note"). */
type LineMatcher = { kind: 'text'; value: string } | { kind: 'regex'; value: RegExp | null };

function compileLineRegex(pattern: string, caseSensitive: boolean): RegExp | null {
  try {
    return new RegExp(pattern, caseSensitive ? 'u' : 'iu');
  } catch {
    // A malformed pattern matches nothing, as the search itself treats it.
    return null;
  }
}

/**
 * The query's conditions on a line, under the search's options: with "Match case" the text is
 * compared as typed, otherwise case and diacritics are folded; in regex mode every plain word is
 * a pattern (a `[…]` is then a character class, not a property filter), and a `/pattern/` is one
 * in either mode.
 */
function lineMatchers(
  rawQuery: string,
  opts: { caseSensitive: boolean; regex: boolean },
): LineMatcher[] {
  const matchers: LineMatcher[] = [];
  const stripped = rawQuery
    .replace(OBSIDIAN_OPERATOR_RX, ' ')
    .replace(/(^|\s)-(?:"[^"]*"|\S+)/g, ' ');
  const tokenRx = /"([^"]+)"|(\S+)/g;
  let match: RegExpExecArray | null;
  while ((match = tokenRx.exec(stripped)) !== null) {
    const quoted = match[1];
    const raw = match[2] ?? '';
    if (quoted !== undefined) {
      if (quoted.trim()) matchers.push({ kind: 'text', value: quoted });
      continue;
    }
    if (!raw || raw === '-' || raw === 'OR' || raw === 'AND' || raw === 'NOT') continue;
    if (raw.length >= 3 && raw.startsWith('/') && raw.endsWith('/')) {
      matchers.push({ kind: 'regex', value: compileLineRegex(raw.slice(1, -1), opts.caseSensitive) });
    } else if (opts.regex) {
      matchers.push({ kind: 'regex', value: compileLineRegex(raw, opts.caseSensitive) });
    } else if (!(raw.startsWith('[') && raw.endsWith(']'))) {
      const word = raw.replace(/^[()]+|[()]+$/g, '').trim();
      if (word) matchers.push({ kind: 'text', value: word });
    }
  }
  return matchers;
}

function lineMatches(line: string, matchers: LineMatcher[], caseSensitive: boolean): boolean {
  const folded = caseSensitive ? line : normalizeSearchMatch(line);
  return matchers.every((m) => {
    if (m.kind === 'regex') return m.value !== null && m.value.test(line);
    return folded.includes(caseSensitive ? m.value : normalizeSearchMatch(m.value));
  });
}

type BuilderFilterKind = 'tag' | 'folder' | 'status' | 'has';

interface ParsedQueryFilter {
  key: BuilderFilterKind;
  value: string;
  negated: boolean;
  rawToken: string;
}

function parseVisualQueryFilters(query: string): ParsedQueryFilter[] {
  const out: ParsedQueryFilter[] = [];
  const rx = /(^|\s)(-?)(tag|folder|path|status|has):(?:"([^"]+)"|([^\s]+))/gi;
  let m: RegExpExecArray | null;
  while ((m = rx.exec(query)) !== null) {
    const negated = m[2] === '-';
    const rawKey = (m[3] ?? '').toLowerCase();
    const key: BuilderFilterKind = rawKey === 'path' ? 'folder' : (rawKey as BuilderFilterKind);
    const value = (m[4] ?? m[5] ?? '').replace(/^#/, '').trim();
    if (!value) continue;
    out.push({
      key,
      value,
      negated,
      rawToken: m[0].trim(),
    });
  }
  return out;
}

function formatFilterToken(key: BuilderFilterKind, value: string, negated: boolean): string {
  const prefix = negated ? '-' : '';
  const clean = value.trim();
  const renderedVal =
    key === 'tag'
      ? clean.startsWith('#')
        ? clean
        : `#${clean}`
      : /\s/.test(clean)
        ? `"${clean}"`
        : clean;
  return `${prefix}${key}:${renderedVal}`;
}

const INVALID_REGEX_PREFIX = /^invalid regular expression(?::\s*(.*))?$/i;

function formatSearchError(raw: string, t: Translate): string {
  const trimmed = raw.trim();
  const match = INVALID_REGEX_PREFIX.exec(trimmed);
  if (match) {
    const detail = (match[1] ?? '').trim();
    return detail ? t('searchInvalidRegexDetail', { detail }) : t('searchInvalidRegex');
  }
  return trimmed;
}

/** The page a search result's context menu acts on, fixed when the menu opens. */
interface SearchMenuTarget {
  pageId: string;
  title: string;
  line?: number;
}

export function SearchView() {
  const { t, tp, language } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const query = useAppStore((s) => s.searchQuery);
  const semantic = useAppStore((s) => s.searchSemantic);
  const results = useAppStore((s) => s.searchResults);
  const attachmentsPending = useAppStore((s) => s.searchAttachmentsPending);
  const searchExplain = useAppStore((s) => s.searchExplain);
  const searchError = useAppStore((s) => s.searchError);
  const tree = useAppStore((s) => s.tree);
  const tags = useAppStore((s) => s.tags);
  const savedSearches = useAppStore((s) => s.savedSearches);
  const runSearch = useAppStore((s) => s.runSearch);
  const loadSavedSearches = useAppStore((s) => s.loadSavedSearches);
  const saveSearch = useAppStore((s) => s.saveSearch);
  const deleteSavedSearch = useAppStore((s) => s.deleteSavedSearch);
  const pushToast = useAppStore((s) => s.pushToast);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const loadAttachments = useAppStore((s) => s.loadAttachments);
  const setGlobalReplaceOpen = useAppStore((s) => s.setGlobalReplaceOpen);
  const { usesPill: compact, width: viewportWidth } = useViewport();
  const isMobileViewport = viewportWidth < 600;
  const pageActionDeps = usePageActionDeps();
  const resultMenu = useItemContextMenu<SearchMenuTarget>();
  const [mobileOptionsOpen, setMobileOptionsOpen] = useState(false);

  const [addFilterOpen, setAddFilterOpen] = useState(false);
  const [addFilterKind, setAddFilterKind] = useState<BuilderFilterKind | null>(null);
  const [addFilterVal, setAddFilterVal] = useState('');
  const [addFilterNegate, setAddFilterNegate] = useState(false);
  const [savePopoverOpen, setSavePopoverOpen] = useState(false);
  const [saveNameDraft, setSaveNameDraft] = useState('');
  const queryInputRef = useRef<HTMLInputElement>(null);

  useAndroidBackHandler(addFilterOpen, BACK_PRIORITY.POPOVER, () => {
    setAddFilterOpen(false);
    setAddFilterKind(null);
    setAddFilterVal('');
    setAddFilterNegate(false);
  });
  useAndroidBackHandler(savePopoverOpen, BACK_PRIORITY.POPOVER, () => {
    setSavePopoverOpen(false);
    setSaveNameDraft('');
  });
  useAndroidBackHandler(isMobileViewport && mobileOptionsOpen, BACK_PRIORITY.MODAL, () => {
    setMobileOptionsOpen(false);
  });

  // Shown, the search takes the keys with its query selected, so a click on Search (or its
  // shortcut) is followed by typing. On a phone only an empty search does: the keyboard would
  // cover the results the user came back to (docs/UI.md "Navigation", `search`).
  useEffect(() => {
    const input = queryInputRef.current;
    if (!input || (compact && input.value.length > 0)) return;
    input.focus();
    input.select();
    // Only when the view is shown, not on every change of the layout.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    void loadSavedSearches();
  }, [loadSavedSearches, vaultPath]);

  const parsedFilters = useMemo(() => parseVisualQueryFilters(query), [query]);
  const folderNames = useMemo(
    () => (tree?.folders ?? []).map((f) => f.name).filter(Boolean),
    [tree],
  );

  const isNative = isTauriRuntime();
  const mode: 'fulltext' | 'hybrid' = semantic ? 'hybrid' : 'fulltext';

  const [semStatus, setSemStatus] = useState<SemanticStatusDto>(DEFAULT_SEMANTIC_STATUS);
  const [reindexing, setReindexing] = useState(false);
  const [reindexMessage, setReindexMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const [hybridHits, setHybridHits] = useState<SemanticHitDto[]>([]);
  // A live search can drop the result a menu was opened on: the menu goes with it.
  const closeResultMenu = resultMenu.close;
  const menuPageId = resultMenu.menuState?.payload.pageId ?? null;
  const isNativeHybridMode = isNative && mode === 'hybrid';
  useEffect(() => {
    if (menuPageId === null) return;
    const listed = isNativeHybridMode
      ? hybridHits.some((hit) => hit.pageId === menuPageId)
      : results.some((res) => res.kind !== 'attachment' && res.pageId === menuPageId);
    if (!listed) closeResultMenu();
  }, [menuPageId, isNativeHybridMode, results, hybridHits, closeResultMenu]);
  const [hybridLoading, setHybridLoading] = useState(false);
  const [hybridError, setHybridError] = useState<string | null>(null);
  const [caseSensitive, setCaseSensitive] = useState(false);
  const [regexMode, setRegexMode] = useState(false);
  const [sortOrder, setSortOrder] = useState<'relevance' | 'nameAsc' | 'nameDesc' | 'modifiedDesc'>('relevance');
  const [showExplain, setShowExplain] = useState(false);

  // Expandable "+K more in this note" inline matching lines per page
  const [expandedPages, setExpandedPages] = useState<Record<string, boolean>>({});
  const [loadingExtraPages, setLoadingExtraPages] = useState<Record<string, boolean>>({});
  const [extraLinesByPage, setExtraLinesByPage] = useState<Record<string, ExtraMatchLine[]>>({});

  // Each read of a note's other matches belongs to one (query, case, regex) generation and is
  // the newest for its note; one that comes back after either moved on is dropped.
  const extraReads = useLatestWins();
  const extraRequestRef = useRef<Record<string, number>>({});
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    extraReads.invalidate();
    extraRequestRef.current = {};
    setExpandedPages({});
    setLoadingExtraPages({});
    setExtraLinesByPage({});
  }, [extraReads, query, caseSensitive, regexMode]);

  const addFilterAnchorRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!addFilterOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (
        addFilterAnchorRef.current &&
        !addFilterAnchorRef.current.contains(event.target as Node)
      ) {
        setAddFilterOpen(false);
        setAddFilterKind(null);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setAddFilterOpen(false);
        setAddFilterKind(null);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [addFilterOpen]);

  useEffect(() => {
    if (!isNative) return;
    let cancelled = false;
    void semanticStatus()
      .then((status) => {
        if (!cancelled) {
          setSemStatus(status);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setSemStatus(DEFAULT_SEMANTIC_STATUS);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [isNative, vaultPath]);

  useEffect(() => {
    if (!isNative || mode !== 'hybrid') {
      setHybridLoading(false);
      setHybridError(null);
      return;
    }
    const trimmed = query.trim();
    if (!trimmed) {
      setHybridHits([]);
      setHybridLoading(false);
      setHybridError(null);
      return;
    }
    let cancelled = false;
    setHybridLoading(true);
    setHybridError(null);
    void semanticSearch(trimmed, 20)
      .then((res) => {
        if (cancelled) return;
        setHybridLoading(false);
        if (res.error) {
          setHybridError(res.error);
          setHybridHits([]);
        } else {
          setHybridHits(res.hits);
          if (res.indexedChunks > 0) {
            setSemStatus((prev) => ({
              ...prev,
              available: true,
              indexedChunks: res.indexedChunks,
            }));
          }
        }
      })
      .catch((err) => {
        if (cancelled) return;
        setHybridLoading(false);
        setHybridHits([]);
        setHybridError(normalizeRpcError(err).message);
      });
    return () => {
      cancelled = true;
    };
  }, [isNative, mode, query]);

  const logSearchFailure = (err: unknown) => {
    void diagLogEvent('search', 'warning', `search.query failed: ${normalizeRpcError(err).message}`);
  };

  // Attachments are read while the search is asked: as long as some are left, the same query
  // is asked again, and the files found meanwhile join the list (each answer restarts the wait).
  useEffect(() => {
    if (attachmentsPending <= 0 || query.trim().length === 0) return;
    const timer = window.setTimeout(() => {
      void runSearch(query, semantic, { caseSensitive, regex: regexMode, sort: sortOrder }).catch(
        logSearchFailure,
      );
    }, ATTACHMENTS_POLL_MS);
    return () => window.clearTimeout(timer);
  }, [attachmentsPending, results, query, semantic, caseSensitive, regexMode, sortOrder, runSearch]);

  // A PDF opens in its viewer at the page the text is on; any other file is shown in
  // Attachments, the list narrowed to it.
  const openAttachmentHit = async (attachment: SearchAttachment, name: string) => {
    if (attachment.format === 'pdf') {
      const filePath =
        attachment.page !== undefined
          ? `${attachment.path}#page=${attachment.page}`
          : attachment.path;
      await navigate({ destination: 'pdf', filePath });
      return;
    }
    await loadAttachments('all', name);
    await navigate({ destination: 'attachments' });
  };

  const handleModeChange = (nextMode: 'fulltext' | 'hybrid') => {
    const nextSemantic = nextMode === 'hybrid';
    void runSearch(query, nextSemantic, { caseSensitive, regex: regexMode, sort: sortOrder }).catch(
      logSearchFailure,
    );
  };

  const handleQueryChange = (nextQuery: string) => {
    void runSearch(nextQuery, semantic, { caseSensitive, regex: regexMode, sort: sortOrder }).catch(
      logSearchFailure,
    );
  };

  const triggerSearchWithOpts = (
    nextCase: boolean,
    nextRegex: boolean,
    nextSort: 'relevance' | 'nameAsc' | 'nameDesc' | 'modifiedDesc',
  ) => {
    setCaseSensitive(nextCase);
    setRegexMode(nextRegex);
    setSortOrder(nextSort);
    if (query.trim().length > 0) {
      void runSearch(query, semantic, {
        caseSensitive: nextCase,
        regex: nextRegex,
        sort: nextSort,
      }).catch(logSearchFailure);
    }
  };

  const appendOperator = (op: string) => {
    const prefix = query.trim().length > 0 ? `${query.trimEnd()} ` : '';
    handleQueryChange(`${prefix}${op}`);
  };

  const removeFilterChip = (chip: ParsedQueryFilter) => {
    const next = query.replace(chip.rawToken, '').replace(/\s{2,}/g, ' ').trim();
    handleQueryChange(next);
  };

  const clearAllFilterChips = () => {
    let next = query;
    for (const chip of parsedFilters) {
      next = next.replace(chip.rawToken, '');
    }
    handleQueryChange(next.replace(/\s{2,}/g, ' ').trim());
  };

  const applyNewFilter = (kind: BuilderFilterKind, value: string, negated: boolean) => {
    const trimmed = value.trim();
    if (!trimmed) return;
    const token = formatFilterToken(kind, trimmed, negated);
    appendOperator(token);
    setAddFilterOpen(false);
    setAddFilterKind(null);
    setAddFilterVal('');
    setAddFilterNegate(false);
  };

  const handleSaveCurrentSearch = async () => {
    const cleanQuery = query.trim();
    if (!cleanQuery) return;
    const name = saveNameDraft.trim() || cleanQuery;
    await saveSearch({ name, query: cleanQuery, semantic });
    setSavePopoverOpen(false);
    setSaveNameDraft('');
    pushToast({
      id: `search-saved-${Date.now()}`,
      message: t('searchSavedSaved'),
      tone: 'success',
    });
  };

  const handleDeleteSaved = async (id: string) => {
    await deleteSavedSearch(id);
    pushToast({
      id: `search-del-${Date.now()}`,
      message: t('searchSavedDeleted'),
      tone: 'neutral',
    });
  };

  // What the hybrid list shows right now: the store's query and mode, not the ones a handler
  // closed over when it started (a reindex takes long, the user types meanwhile).
  const liveHybridQuery = (): string | null => {
    const { searchQuery, searchSemantic } = useAppStore.getState();
    const trimmed = searchQuery.trim();
    return searchSemantic && trimmed.length > 0 ? trimmed : null;
  };

  const handleReindex = async () => {
    if (!isNative || reindexing) return;
    setReindexing(true);
    setReindexMessage(null);
    try {
      const res = await semanticReindex();
      if (!mountedRef.current) return;
      if (res.ok) {
        setReindexMessage({
          ok: true,
          text: t('searchSemanticReindexedDone', {
            notes: tp('countNotes', res.indexedNotes),
            chunks: tp('countChunks', res.indexedChunks),
            ms: res.elapsedMs,
          }),
        });
        const updatedStatus = await semanticStatus();
        if (!mountedRef.current) return;
        setSemStatus(updatedStatus);
        // Refresh the hits of the query shown now (never of the one the reindex started with),
        // and keep them only if it is still the one shown when they come back.
        const asked = liveHybridQuery();
        if (asked !== null) {
          const refreshed = await semanticSearch(asked, 20);
          if (mountedRef.current && !refreshed.error && liveHybridQuery() === asked) {
            setHybridHits(refreshed.hits);
          }
        }
      } else {
        setReindexMessage({
          ok: false,
          text: res.error ?? t('attachmentsNativeOnlyNotice'),
        });
      }
    } catch (err) {
      if (!mountedRef.current) return;
      setReindexMessage({
        ok: false,
        text: normalizeRpcError(err).message,
      });
    } finally {
      if (mountedRef.current) setReindexing(false);
    }
  };

  const handleToggleExtraMatches = async (res: SearchResult) => {
    const isCurrentlyOpen = Boolean(expandedPages[res.pageId]);
    if (isCurrentlyOpen) {
      setExpandedPages((prev) => ({ ...prev, [res.pageId]: false }));
      return;
    }

    setExpandedPages((prev) => ({ ...prev, [res.pageId]: true }));
    if (extraLinesByPage[res.pageId] || !client) {
      return;
    }

    const generation = extraReads.watch();
    const request = (extraRequestRef.current[res.pageId] ?? 0) + 1;
    extraRequestRef.current[res.pageId] = request;
    // Late answers of an older query, older options, an older read of this note or a closed view
    // are dropped: the reset above already cleared what they would fill.
    const isCurrent = () =>
      mountedRef.current &&
      generation.isCurrent() &&
      extraRequestRef.current[res.pageId] === request;
    const matchers = lineMatchers(query, { caseSensitive, regex: regexMode });

    setLoadingExtraPages((prev) => ({ ...prev, [res.pageId]: true }));
    let finalLines: ExtraMatchLine[] = [];
    try {
      const page = await client.call('page.read', { pageId: res.pageId });
      if (!isCurrent()) return;
      // A malformed pattern found nothing: show no lines rather than the note's other text.
      const invalidPattern = matchers.some((m) => m.kind === 'regex' && m.value === null);
      const matchingBlocks = invalidPattern
        ? []
        : page.blocks.filter(
            (block) =>
              block.text.trim().length > 0 &&
              lineMatches(`${block.text} ${(block.tags ?? []).join(' ')}`, matchers, caseSensitive),
          );
      // Exclude the first snippet already rendered above (if it matches one of the blocks)
      const primaryBody = splitSnippetBreadcrumb(res.snippet).body;
      let skippedPrimary = false;
      const extras: ExtraMatchLine[] = [];
      for (const block of matchingBlocks) {
        if (!skippedPrimary && (block.text === res.snippet || block.text === primaryBody)) {
          skippedPrimary = true;
          continue;
        }
        extras.push({ id: block.id, text: block.text });
      }
      // Fallback: if the title matched all blocks, show remaining non-empty blocks
      finalLines =
        extras.length > 0 || invalidPattern
          ? extras
          : page.blocks
              .filter(
                (b) =>
                  b.text.trim().length > 0 && b.text !== res.snippet && b.text !== primaryBody,
              )
              .slice(0, Math.max(1, res.extraMatches))
              .map((b) => ({ id: b.id, text: b.text }));
    } catch {
      if (!isCurrent()) return;
      finalLines = [];
    }
    setExtraLinesByPage((prev) => ({ ...prev, [res.pageId]: finalLines }));
    setLoadingExtraPages((prev) => ({ ...prev, [res.pageId]: false }));
  };

  const showNativeHybrid = isNative && mode === 'hybrid';
  const attachmentsCount = showNativeHybrid
    ? 0
    : results.filter((res) => res.kind === 'attachment').length;
  const notesCount = showNativeHybrid ? hybridHits.length : results.length - attachmentsCount;
  // (The notes' matches: a file found is counted among the attachments.)
  const matchesCount = showNativeHybrid
    ? hybridHits.length
    : results.reduce(
        (sum, res) => (res.kind === 'attachment' ? sum : sum + 1 + Math.max(0, res.extraMatches)),
        0,
      );
  const queryTerms = useMemo(() => extractHighlightTerms(query), [query]);
  const activeOptionsCount =
    (caseSensitive ? 1 : 0) +
    (regexMode ? 1 : 0) +
    (showExplain ? 1 : 0) +
    (sortOrder !== 'relevance' ? 1 : 0);
  const showSecondaryChrome = !isMobileViewport || mobileOptionsOpen;

  return (
    <div className="view-container" data-testid="search-view">
      <div className="view-header">
        <h1 className="view-title">{t('navSearch')}</h1>
        {query.trim().length > 0 && (showNativeHybrid || !searchError) ? (
          <span
            style={{ display: 'inline-flex', flexWrap: 'wrap', justifyContent: 'flex-end', gap: 6 }}
          >
            <span data-testid="search-results-count">
              <Badge>
                {t('searchNotesMatchesCount', {
                  notes: tp('countNotes', notesCount),
                  matches: tp('countMatches', matchesCount),
                })}
              </Badge>
            </span>
            {attachmentsCount > 0 ? (
              <span data-testid="search-attachments-count">
                <Badge>{t('searchAttachmentsCount', { count: attachmentsCount })}</Badge>
              </span>
            ) : null}
          </span>
        ) : null}
      </div>

      <div className="search-bar">
        <div className="search-bar__field">
          <Search size={16} className="search-bar__icon" aria-hidden="true" />
          <input
            ref={queryInputRef}
            type="search"
            // The WebView keeps no history of searches (they may name encrypted notes' words).
            autoComplete="off"
            className="b-field b-field--page b-field--capsule search-bar__input"
            placeholder={t('searchPlaceholder')}
            aria-label={t('searchPlaceholder')}
            value={query}
            onChange={(e) => handleQueryChange(e.target.value)}
          />
          {query.length > 0 ? (
            <button
              type="button"
              className="search-bar__clear"
              data-testid="search-clear-btn"
              aria-label={t('searchClearAria')}
              onClick={() => handleQueryChange('')}
            >
              <X size={15} />
            </button>
          ) : null}
        </div>
        <div className="search-bar__controls">
          <div data-testid="search-mode-toggle" className="search-bar__mode">
            <SegmentedControl<'fulltext' | 'hybrid'>
              ariaLabel={t('navSearch')}
              value={mode}
              onChange={handleModeChange}
              options={[
                {
                  value: 'fulltext',
                  label: t('searchModeFullText'),
                  icon: <Search size={13} aria-hidden="true" />,
                },
                {
                  value: 'hybrid',
                  label: t('searchModeHybridSemantic'),
                  icon: <Sparkles size={13} aria-hidden="true" />,
                },
              ]}
            />
          </div>
          <Button
            variant="secondary"
            size="sm"
            className="search-bar__replace-btn"
            data-testid="search-open-replace-btn"
            icon={<Replace size={14} />}
            onClick={() => setGlobalReplaceOpen(true)}
          >
            {t('replaceOpenFromSearch')}
          </Button>
        </div>
      </div>

      {/* Visual Query Builder strip */}
      <div
        className="sq-builder"
        role="group"
        aria-label={t('searchBuilderAria')}
        data-testid="search-query-builder"
      >
        {parsedFilters.map((chip, idx) => (
          <span
            key={`${chip.rawToken}-${idx}`}
            className={`b-chip b-chip--interactive sq-chip${chip.negated ? ' sq-chip--negated' : ''}`}
            data-filter-key={chip.key}
            data-testid={`search-filter-chip-${idx}`}
            aria-label={
              chip.negated
                ? t('searchBuilderChipNotAria', { key: chip.key, value: chip.value })
                : t('searchBuilderChipAria', { key: chip.key, value: chip.value })
            }
          >
            <span className="sq-chip__key">{chip.key}:</span>
            <span className="sq-chip__value">{chip.value}</span>
            <button
              type="button"
              className="sq-chip__x"
              data-testid={`search-filter-chip-remove-${idx}`}
              aria-label={t('searchBuilderChipRemove', { key: chip.key, value: chip.value })}
              onClick={() => removeFilterChip(chip)}
            >
              <X size={11} aria-hidden="true" />
            </button>
          </span>
        ))}

        <div ref={addFilterAnchorRef} className="sq-popover-anchor">
          <button
            type="button"
            className="rbv-quiet-pill sq-add"
            data-testid="search-add-filter-btn"
            aria-haspopup="menu"
            aria-expanded={addFilterOpen}
            aria-label={t('searchBuilderAddFilterAria')}
            onClick={() => {
              setAddFilterOpen((v) => !v);
              setAddFilterKind(null);
              setAddFilterVal('');
              setAddFilterNegate(false);
            }}
          >
            <Filter size={11} aria-hidden="true" />
            <span>+ {t('searchBuilderAddFilter')}</span>
          </button>

          {addFilterOpen ? (
            <div
              className="rbv-popover eo-popover sq-popover"
              role="menu"
              data-testid="search-add-filter-popover"
            >
              {addFilterKind === null ? (
                <>
                  {(
                    [
                      { kind: 'tag', label: t('searchBuilderKindTag'), hint: t('searchBuilderHintTag') },
                      {
                        kind: 'folder',
                        label: t('searchBuilderKindFolder'),
                        hint: t('searchBuilderHintFolder'),
                      },
                      {
                        kind: 'status',
                        label: t('searchBuilderKindStatus'),
                        hint: t('searchBuilderHintStatus'),
                      },
                      { kind: 'has', label: t('searchBuilderKindHas'), hint: t('searchBuilderHintHas') },
                    ] as const
                  ).map((item) => (
                    <button
                      key={item.kind}
                      type="button"
                      role="menuitem"
                      className="eo-menu__item"
                      data-testid={`search-filter-kind-${item.kind}`}
                      onClick={() => setAddFilterKind(item.kind)}
                    >
                      <span>{item.label}</span>
                      <span className="eo-menu__hint">{item.hint}</span>
                    </button>
                  ))}
                </>
              ) : (
                <>
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                    <button
                      type="button"
                      className="b-btn b-btn--ghost b-btn--sm"
                      onClick={() => setAddFilterKind(null)}
                    >
                      ← {t('searchBuilderBack')}
                    </button>
                    <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 12 }}>
                      <span>{t('searchBuilderExclude')}</span>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={addFilterNegate}
                        aria-label={t('searchBuilderExclude')}
                        className={`b-switch${addFilterNegate ? ' b-switch--on' : ''}`}
                        data-testid="search-filter-negate-switch"
                        onClick={() => setAddFilterNegate((v) => !v)}
                      >
                        <span className="b-switch__track" aria-hidden="true">
                          <span className="b-switch__thumb" />
                        </span>
                      </button>
                    </label>
                  </div>

                  {addFilterKind === 'status' ? (
                    (
                      [
                        { v: 'todo', label: t('searchBuilderStatusTodo') },
                        { v: 'doing', label: t('searchBuilderStatusDoing') },
                        { v: 'done', label: t('searchBuilderStatusDone') },
                        { v: 'cancelled', label: t('searchBuilderStatusCancelled') },
                      ] as const
                    ).map((opt) => (
                      <button
                        key={opt.v}
                        type="button"
                        role="menuitemradio"
                        aria-checked={false}
                        className="eo-menu__item"
                        data-testid={`search-filter-value-option-${opt.v}`}
                        onClick={() => applyNewFilter('status', opt.v, addFilterNegate)}
                      >
                        {opt.label}
                      </button>
                    ))
                  ) : addFilterKind === 'has' ? (
                    (
                      [
                        { v: 'task', label: t('searchBuilderHasTask') },
                        { v: 'reminder', label: t('searchBuilderHasReminder') },
                        { v: 'attachment', label: t('searchBuilderHasAttachment') },
                        { v: 'link', label: t('searchBuilderHasLink') },
                        { v: 'image', label: t('searchBuilderHasImage') },
                        { v: 'code', label: t('searchBuilderHasCode') },
                      ] as const
                    ).map((opt) => (
                      <button
                        key={opt.v}
                        type="button"
                        role="menuitemcheckbox"
                        aria-checked={false}
                        className="eo-menu__item"
                        data-testid={`search-filter-value-option-${opt.v}`}
                        onClick={() => applyNewFilter('has', opt.v, addFilterNegate)}
                      >
                        {opt.label}
                      </button>
                    ))
                  ) : (
                    <>
                      <input
                        type="text"
                        className="b-field"
                        // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                        autoFocus
                        autoComplete="off"
                        data-testid="search-filter-value-input"
                        placeholder={t('searchBuilderValuePlaceholder')}
                        value={addFilterVal}
                        onChange={(e) => setAddFilterVal(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault();
                            applyNewFilter(addFilterKind, addFilterVal, addFilterNegate);
                          }
                        }}
                      />
                      {(addFilterKind === 'tag'
                        ? tags.map((tg) => tg.name)
                        : folderNames
                      )
                        .filter((opt) =>
                          addFilterVal.trim()
                            ? opt.toLowerCase().includes(addFilterVal.trim().toLowerCase())
                            : true,
                        )
                        .slice(0, 6)
                        .map((opt) => (
                          <button
                            key={opt}
                            type="button"
                            className="eo-menu__item"
                            data-testid={`search-filter-value-option-${opt}`}
                            onClick={() => applyNewFilter(addFilterKind, opt, addFilterNegate)}
                          >
                            {opt}
                          </button>
                        ))}
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-testid="search-filter-apply"
                        disabled={!addFilterVal.trim()}
                        onClick={() => applyNewFilter(addFilterKind, addFilterVal, addFilterNegate)}
                      >
                        {t('searchBuilderApply')}
                      </Button>
                    </>
                  )}
                </>
              )}
            </div>
          ) : null}
        </div>

        {parsedFilters.length > 0 ? (
          <button
            type="button"
            className="b-btn b-btn--ghost b-btn--sm sq-clear"
            data-testid="search-filters-clear"
            onClick={clearAllFilterChips}
          >
            {t('searchBuilderClear')}
          </button>
        ) : null}

        {isMobileViewport ? (
          <button
            type="button"
            className={`rbv-quiet-pill sq-mobile-options-toggle${
              mobileOptionsOpen || activeOptionsCount > 0 ? ' sq-mobile-options-toggle--active' : ''
            }`}
            data-testid="search-mobile-options-toggle"
            aria-expanded={mobileOptionsOpen}
            aria-controls="search-secondary-controls"
            onClick={() => setMobileOptionsOpen((prev) => !prev)}
          >
            <SlidersHorizontal size={11} aria-hidden="true" />
            <span>
              {t('tasksFiltersToggle')}
              {activeOptionsCount > 0 ? ` (${activeOptionsCount})` : ''}
            </span>
            {mobileOptionsOpen ? (
              <ChevronUp size={12} aria-hidden="true" />
            ) : (
              <ChevronDown size={12} aria-hidden="true" />
            )}
          </button>
        ) : null}
      </div>

      {showSecondaryChrome ? (
        <div id="search-secondary-controls" className="search-secondary-controls">
      {/* Saved Searches strip */}
      <div
        className="sq-saved"
        role="list"
        aria-label={t('searchSavedStripAria')}
        data-testid="search-saved-strip"
      >
        <span className="voice-meta sq-saved__label">{t('searchSavedLabel')}</span>
        {savedSearches.map((item) => {
          const isCurrent = item.query.trim() === query.trim() && item.semantic === semantic;
          return (
            <span
              key={item.id}
              role="listitem"
              className={`b-chip b-chip--interactive sq-saved__item${isCurrent ? ' b-chip--active' : ''}`}
              aria-current={isCurrent ? 'true' : undefined}
              data-testid={`search-saved-item-${item.id}`}
            >
              <button
                type="button"
                style={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 4,
                  border: 0,
                  background: 'transparent',
                  color: 'inherit',
                  padding: 0,
                  cursor: 'pointer',
                }}
                aria-label={t('searchSavedApplyAria', { name: item.name })}
                onClick={() =>
                  void runSearch(item.query, item.semantic, {
                    caseSensitive,
                    regex: regexMode,
                    sort: sortOrder,
                  }).catch(logSearchFailure)
                }
              >
                <Bookmark size={11} aria-hidden="true" />
                <span>{item.name}</span>
              </button>
              <button
                type="button"
                className="sq-saved__x"
                data-testid={`search-saved-delete-${item.id}`}
                aria-label={t('searchSavedDeleteAria', { name: item.name })}
                onClick={() => void handleDeleteSaved(item.id)}
              >
                <X size={11} aria-hidden="true" />
              </button>
            </span>
          );
        })}

        <div className="sq-popover-anchor">
          <button
            type="button"
            className="rbv-quiet-pill sq-saved__save"
            data-testid="search-saved-save-btn"
            disabled={!query.trim()}
            onClick={() => {
              setSaveNameDraft(query.trim());
              setSavePopoverOpen((v) => !v);
            }}
          >
            <Plus size={11} aria-hidden="true" />
            <span>{t('searchSavedSave')}</span>
          </button>

          {savePopoverOpen ? (
            <form
              className="rbv-popover sq-popover"
              autoComplete="off"
              onSubmit={(e) => {
                e.preventDefault();
                void handleSaveCurrentSearch();
              }}
            >
              <input
                type="text"
                className="b-field"
                // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                autoFocus
                autoComplete="off"
                data-testid="search-saved-name-input"
                placeholder={t('searchSavedNamePlaceholder')}
                aria-label={t('searchSavedNamePlaceholder')}
                value={saveNameDraft}
                onChange={(e) => setSaveNameDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') setSavePopoverOpen(false);
                }}
              />
              <Button
                type="submit"
                variant="secondary"
                size="sm"
                data-testid="search-saved-save-confirm"
              >
                {t('searchSavedConfirm')}
              </Button>
            </form>
          ) : null}
        </div>
      </div>

      <div className="search-obsidian-bar" data-testid="search-obsidian-operators">
        <div className="search-obsidian-bar__toggles">
          <Button
            type="button"
            size="sm"
            variant={caseSensitive ? 'primary' : 'secondary'}
            onClick={() => triggerSearchWithOpts(!caseSensitive, regexMode, sortOrder)}
          >
            Aa {t('searchCaseSensitive')}
          </Button>
          <Button
            type="button"
            size="sm"
            variant={regexMode ? 'primary' : 'secondary'}
            onClick={() => triggerSearchWithOpts(caseSensitive, !regexMode, sortOrder)}
          >
            .* {t('searchRegex')}
          </Button>
          <Button
            type="button"
            size="sm"
            variant={showExplain ? 'primary' : 'secondary'}
            onClick={() => setShowExplain((v) => !v)}
          >
            {t('searchExplainToggle')}
          </Button>
          <select
            className="bases-select"
            aria-label={t('a11ySortSearchResults')}
            value={sortOrder}
            onChange={(e) =>
              triggerSearchWithOpts(
                caseSensitive,
                regexMode,
                e.target.value as 'relevance' | 'nameAsc' | 'nameDesc' | 'modifiedDesc',
              )
            }
          >
            <option value="relevance">{t('searchSortRelevance')}</option>
            <option value="nameAsc">{t('searchSortNameAsc')}</option>
            <option value="nameDesc">{t('searchSortNameDesc')}</option>
            <option value="modifiedDesc">{t('searchSortModifiedDesc')}</option>
          </select>
        </div>
        <div
          className="search-obsidian-bar__chips"
          role="group"
          aria-label={t('searchOperatorsAria')}
          data-testid="search-operator-chips"
        >
          {[
            'path:',
            'file:',
            'tag:#',
            'line:()',
            'task-todo:',
            'task-done:',
            '[status:]',
            'in:pdf',
            'in:attachments',
            'OR',
          ].map((op) => (
            <button
              key={op}
              type="button"
              className="search-op-chip"
              data-testid="search-op-chip"
              title={t('searchOperatorInsertTitle', { op })}
              onClick={() => appendOperator(op)}
            >
              {op}
            </button>
          ))}
        </div>
      </div>
        </div>
      ) : null}

      {showExplain && searchExplain ? (
        <div className="base-card__notice" data-testid="search-explain-banner">
          {searchExplain}
        </div>
      ) : null}

      {isNative && (mode === 'hybrid' || !compact || semStatus.indexedChunks > 0) ? (
        <div className="search-semantic-strip" data-testid="search-semantic-strip">
          <div className="search-semantic-strip__meta">
            <span data-testid="search-semantic-status-badge">
              {semStatus.indexedChunks > 0 ? (
                <Badge kind="accent">
                  {t('searchSemanticChunksBadge', {
                    chunks: tp('countChunks', semStatus.indexedChunks),
                    notes: tp('countNotes', semStatus.indexedNotes),
                  })}
                </Badge>
              ) : (
                // A sentence, not a count: the interface's font, not a badge's mono.
                <span className="search-semantic-strip__empty">
                  {t('searchSemanticEmptyIndex')}
                </span>
              )}
            </span>
            {semStatus.lastIndexedAt ? (
              <span className="voice-meta">{semStatus.lastIndexedAt}</span>
            ) : null}
          </div>
          <Button
            variant="secondary"
            size="sm"
            data-testid="search-semantic-reindex-btn"
            disabled={reindexing}
            icon={<RefreshCw size={13} />}
            onClick={() => void handleReindex()}
          >
            {reindexing ? t('searchSemanticReindexing') : t('searchSemanticReindexBtn')}
          </Button>
        </div>
      ) : null}

      {reindexMessage ? (
        <p
          className={`search-semantic-status-note ${reindexMessage.ok ? '' : 'search-semantic-status-note--error'}`.trim()}
          data-testid="search-semantic-reindex-feedback"
        >
          {reindexMessage.text}
        </p>
      ) : null}

      {hybridError ? (
        <p
          className="search-semantic-status-note search-semantic-status-note--error"
          role="alert"
          data-testid="search-semantic-error"
        >
          {hybridError}
        </p>
      ) : null}

      {!showNativeHybrid && searchError ? (
        <div
          className="search-semantic-status-note search-semantic-status-note--error"
          role="alert"
          data-testid="search-error"
          style={{ display: 'flex', alignItems: 'flex-start', gap: 'var(--brulion-space-2)' }}
        >
          <AlertCircle size={15} style={{ flexShrink: 0, marginTop: 2 }} aria-hidden="true" />
          <span>{formatSearchError(searchError, t)}</span>
        </div>
      ) : null}

      {attachmentsPending > 0 && results.length > 0 && !showNativeHybrid ? (
        <p
          className="search-semantic-status-note"
          style={{ display: 'flex', alignItems: 'center', gap: 8 }}
          role="status"
          data-testid="search-attachments-indexing"
        >
          <Spinner />
          {t('searchAttachmentsIndexing', { count: attachmentsPending })}
        </p>
      ) : null}

      {query.trim().length === 0 ? (
        <div className="search-empty-discovery" data-testid="search-discovery">
          {(tree?.recent.length ?? 0) > 0 ? (
            <section className="search-discovery-section">
              <h2 className="search-discovery-section__title">{t('searchRecentPagesHeading')}</h2>
              <div className="sheet-list">
                {tree!.recent.slice(0, 5).map((page) => (
                  <button
                    key={page.id}
                    type="button"
                    className="sheet-row sheet-row--interactive"
                    onClick={() => void openPage(page.id)}
                  >
                    <span className="search-discovery-row__main">
                      <FileText size={15} aria-hidden="true" />
                      <span>{page.title}</span>
                    </span>
                    {page.folderName ? (
                      <span className="voice-meta search-result__meta">{page.folderName}</span>
                    ) : null}
                  </button>
                ))}
              </div>
            </section>
          ) : null}

          {tags.length > 0 ? (
            <section className="search-discovery-section">
              <h2 className="search-discovery-section__title">{t('searchPopularTagsHeading')}</h2>
              <div className="search-discovery-tags">
                {tags.slice(0, 10).map((tag) => (
                  <Chip
                    key={tag.name}
                    kind="tag"
                    title={`#${tag.name}`}
                    onClick={() => handleQueryChange(`#${tag.name}`)}
                  >
                    #{tag.name} <span className="voice-meta">{tag.count}</span>
                  </Chip>
                ))}
              </div>
            </section>
          ) : null}

          {(tree?.recent.length ?? 0) === 0 && tags.length === 0 ? (
            <EmptyState message={t('searchEmptyPrompt')} />
          ) : null}
        </div>
      ) : showNativeHybrid ? (
        hybridLoading ? (
          <EmptyState message={t('searchSemanticSearching')} />
        ) : hybridHits.length === 0 ? (
          <EmptyState message={t('searchNoResults', { query })} />
        ) : (
          <div className="sheet-list" data-testid="search-hybrid-results">
            {hybridHits.map((hit) => {
              const { ancestors, body } = splitSnippetBreadcrumb(hit.snippet);
              return (
                <button
                  key={hit.pageId}
                  type="button"
                  className="search-result"
                  data-testid={`semantic-hit-${hit.pageId}`}
                  onClick={() => void openPage(hit.pageId)}
                  {...resultMenu.bind({ pageId: hit.pageId, title: hit.title })}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <Sparkles size={15} style={{ color: 'var(--brulion-accent)' }} />
                    <span style={{ fontWeight: 600 }}>{hit.title}</span>
                    <span className="voice-meta search-result__meta">{hit.path}</span>
                  </div>
                  {renderSnippetBreadcrumb(ancestors)}
                  <div className="voice-reading" style={{ fontSize: 15, color: 'var(--brulion-fg-muted)' }}>
                    {renderTaskTokens(body, language, (part) => highlightText(part, queryTerms))}
                  </div>
                  <div className="search-semantic-scores">
                    <Badge kind="accent">
                      {t('searchSemanticScoreLabel', { score: toPercent(hit.score) })}
                    </Badge>
                    <span className="voice-meta search-result__meta">
                      {t('searchSemanticBreakdown', {
                        semantic: toPercent(hit.semanticScore),
                        lexical: toPercent(hit.lexicalScore),
                      })}
                    </span>
                  </div>
                </button>
              );
            })}
          </div>
        )
      ) : !showNativeHybrid && searchError ? null : results.length === 0 && attachmentsPending > 0 ? (
        // Nothing found yet, and files still to read: not "no results".
        <EmptyState message={t('searchAttachmentsIndexing', { count: attachmentsPending })} />
      ) : results.length === 0 ? (
        <EmptyState message={t('searchNoResults', { query })} />
      ) : (
        <div className="sheet-list">
          {results.map((res) => {
            if (res.kind === 'attachment' && res.attachment) {
              const attachment = res.attachment;
              // (A file found by its name alone has no text to show under it.)
              const hasSnippet = attachment.page !== undefined && res.snippet !== res.pageTitle;
              return (
                <div
                  key={res.id}
                  className="search-result-card"
                  data-testid={`search-result-${res.pageId}`}
                  data-kind="attachment"
                >
                  <button
                    type="button"
                    className="search-result"
                    onClick={() => void openAttachmentHit(attachment, res.pageTitle)}
                  >
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <Paperclip
                        size={15}
                        style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }}
                        aria-hidden="true"
                      />
                      <span style={{ fontWeight: 600, overflowWrap: 'anywhere' }}>
                        {highlightText(res.pageTitle, res.matchedTerms)}
                      </span>
                      <Chip kind="neutral" data-testid="search-attachment-format">
                        {attachmentFormatLabel(t, attachment)}
                      </Chip>
                      <span className="search-result__meta" data-testid="search-attachment-place">
                        {attachmentPlaceLabel(t, attachment)}
                      </span>
                      <span className="voice-meta search-result__meta">{res.folderName}</span>
                    </div>
                    {hasSnippet ? (
                      <div
                        className="voice-reading"
                        style={{ fontSize: 15, color: 'var(--brulion-fg-muted)' }}
                      >
                        {highlightText(res.snippet, res.matchedTerms)}
                      </div>
                    ) : null}
                    {res.extraMatches > 0 ? (
                      <div className="search-result__meta" data-testid="search-attachment-more">
                        {t('searchAttachmentMorePlaces', { count: res.extraMatches })}
                      </div>
                    ) : null}
                  </button>
                </div>
              );
            }
            const isExpanded = Boolean(expandedPages[res.pageId]);
            const isLoadingExtra = Boolean(loadingExtraPages[res.pageId]);
            const extraLines = extraLinesByPage[res.pageId] ?? [];
            const { ancestors, body } = splitSnippetBreadcrumb(res.snippet);
            return (
              <div
                key={res.id}
                className="search-result-card"
                data-testid={`search-result-${res.pageId}`}
                {...resultMenu.bind({
                  pageId: res.pageId,
                  title: res.pageTitle,
                  ...(res.line !== undefined ? { line: res.line } : {}),
                })}
              >
                <button
                  type="button"
                  className="search-result"
                  onClick={() =>
                    void openPage(res.pageId, res.line !== undefined ? { line: res.line } : undefined)
                  }
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    {res.kind === 'journal' ? (
                      <BookOpen size={15} style={{ color: 'var(--brulion-accent)' }} />
                    ) : res.kind === 'task' ? (
                      <CheckSquare size={15} style={{ color: 'var(--brulion-fg-muted)' }} />
                    ) : (
                      <FileText size={15} style={{ color: 'var(--brulion-fg-muted)' }} />
                    )}
                    <span style={{ fontWeight: 600 }}>{res.pageTitle}</span>
                    <span className="voice-meta search-result__meta">{res.folderName}</span>
                  </div>
                  {renderSnippetBreadcrumb(ancestors)}
                  <div
                    className="voice-reading"
                    style={{ fontSize: 15, color: 'var(--brulion-fg-muted)' }}
                  >
                    {/* A task's tokens drawn as the chips draw them, never the raw emoji. */}
                    {renderTaskTokens(body, language, (part) => highlightText(part, res.matchedTerms))}
                  </div>
                  {res.tags.length > 0 ? (
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 2 }}>
                      {res.tags.map((tag) => (
                        <Chip key={tag} kind="tag">
                          #{tag}
                        </Chip>
                      ))}
                    </div>
                  ) : null}
                </button>

                {res.extraMatches > 0 ? (
                  <>
                    <button
                      type="button"
                      className="search-more-toggle"
                      data-testid={`search-more-toggle-${res.pageId}`}
                      aria-expanded={isExpanded}
                      onClick={() => void handleToggleExtraMatches(res)}
                    >
                      {isExpanded ? <ChevronUp size={13} /> : <ChevronDown size={13} />}
                      <span>
                        {isExpanded
                          ? t('searchLessInNote')
                          : t('searchMoreInNote', { count: res.extraMatches })}
                      </span>
                    </button>

                    {isExpanded ? (
                      <div
                        className="search-extra-matches"
                        data-testid={`search-extra-matches-${res.pageId}`}
                      >
                        {isLoadingExtra ? (
                          <div className="settings-field-desc">{t('searchLoadingMore')}</div>
                        ) : (
                          extraLines.map((line) => (
                            <button
                              key={line.id}
                              type="button"
                              className="search-extra-match-row"
                              onClick={() => void openPage(res.pageId)}
                            >
                              {renderTaskTokens(line.text, language, (part) =>
                                highlightText(part, res.matchedTerms),
                              )}
                            </button>
                          ))
                        )}
                      </div>
                    ) : null}
                  </>
                ) : null}
              </div>
            );
          })}
        </div>
      )}

      <Menu
        open={resultMenu.menuState !== null}
        onClose={resultMenu.close}
        anchor={resultMenu.menuState ? { x: resultMenu.menuState.x, y: resultMenu.menuState.y } : null}
        returnFocusTo={resultMenu.menuState?.returnFocusTo ?? null}
        closeOnWindowChange
        aria-label={t('ctxSearchResultMenuAria', { title: resultMenu.menuState?.payload.title ?? '' })}
        entries={
          resultMenu.menuState
            ? pageOpenEntries(
                { id: resultMenu.menuState.payload.pageId, title: resultMenu.menuState.payload.title },
                resultMenu.menuState.payload.line !== undefined
                  ? { line: resultMenu.menuState.payload.line }
                  : {},
                pageActionDeps,
              )
            : []
        }
        itemTestIdPrefix="search-ctx-"
        testId="search-result-context-menu"
        qaName="search-result-context-menu"
      />
    </div>
  );
}
