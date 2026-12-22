import {
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  Edit2,
  FileText,
  Hash,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { Badge, Button, EmptyState, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, type TagBlockPreviewDto, type TagEntry, type TagsRenameResult } from '@/rpc';
import { markdownToPreviewText } from '@/shell/plainText';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';

const TAG_BLOCKS_PAGE_SIZE = 60;

interface TagTreeNode {
  fullPath: string;
  segment: string;
  depth: number;
  ownEntry?: TagEntry;
  totalCount: number;
  pageIds: Set<string>;
  children: TagTreeNode[];
}

export function buildTagTree(tags: TagEntry[]): TagTreeNode[] {
  const byPath = new Map<string, TagTreeNode>();
  const roots: TagTreeNode[] = [];

  for (const entry of tags) {
    const parts = entry.name.split('/').filter(Boolean);
    let prefix = '';
    let parent: TagTreeNode | null = null;
    parts.forEach((seg, depth) => {
      prefix = prefix ? `${prefix}/${seg}` : seg;
      let node = byPath.get(prefix);
      if (!node) {
        node = {
          fullPath: prefix,
          segment: seg,
          depth,
          totalCount: 0,
          pageIds: new Set<string>(),
          children: [],
        };
        byPath.set(prefix, node);
        if (parent) {
          parent.children.push(node);
        } else {
          roots.push(node);
        }
      }
      if (depth === parts.length - 1) {
        node.ownEntry = entry;
      }
      for (const pid of entry.pageIds ?? []) {
        node.pageIds.add(pid);
      }
      parent = node;
    });
  }

  const finalize = (nodes: TagTreeNode[]) => {
    nodes.sort((a, b) => a.segment.localeCompare(b.segment, undefined, { sensitivity: 'base' }));
    for (const node of nodes) {
      finalize(node.children);
      // Occurrence counts roll up, so a parent is never smaller than its children.
      const childrenCount = node.children.reduce((sum, c) => sum + c.totalCount, 0);
      const occurrences = (node.ownEntry?.count ?? 0) + childrenCount;
      node.totalCount = occurrences > 0 ? occurrences : node.pageIds.size;
    }
  };
  finalize(roots);
  return roots;
}

function pathTestId(path: string): string {
  return path.replaceAll('/', '__');
}

const TAG_CHAR = '[\\p{L}\\p{N}_/-]';

/**
 * Finds `#tag` or a descendant (`#tag/child`) in `text`, on tag boundaries: `#rust` does not
 * match inside `#rustacean`. Offsets are UTF-16 indices into `text`.
 */
export function findTagMatch(text: string, tag: string): { start: number; end: number } | null {
  const clean = tag.replace(/^#/, '');
  if (!clean) return null;
  const escaped = clean.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const re = new RegExp(`(?<!${TAG_CHAR})#${escaped}(?:/${TAG_CHAR}*)?(?!${TAG_CHAR})`, 'iu');
  const m = re.exec(text);
  if (!m) return null;
  let end = m.index + m[0].length;
  while (end > m.index + 1 && text[end - 1] === '/') end -= 1;
  return { start: m.index, end };
}

export interface TagSnippet {
  text: string;
  /** Range of the matched tag inside `text`, or null when the tag is not in the block. */
  match: { start: number; end: number } | null;
}

const SNIPPET_TAG_VISIBLE_WITHIN = 56;
const SNIPPET_LEAD_CHARS = 28;

/**
 * Cuts a long block down to an excerpt around the matched tag, so the tag stays inside the
 * two-line preview. Cuts fall on whitespace where there is any; cut ends get an ellipsis.
 */
export function formatTagSnippet(text: string, tag: string, maxLen = 140): TagSnippet {
  const flat = text.replace(/\s+/g, ' ').trim();
  const match = findTagMatch(flat, tag);
  if (!match) {
    return { text: flat, match: null };
  }
  if (match.end <= SNIPPET_TAG_VISIBLE_WITHIN) {
    return { text: flat, match };
  }

  let start = Math.max(0, match.start - SNIPPET_LEAD_CHARS);
  if (start > 0) {
    const space = flat.indexOf(' ', start);
    start = space >= 0 && space < match.start ? space + 1 : match.start;
  }
  let end = Math.min(flat.length, Math.max(start + maxLen, match.end));
  if (end < flat.length) {
    const space = flat.lastIndexOf(' ', end);
    end = space >= match.end ? space : match.end;
  }

  const prefix = start > 0 ? '… ' : '';
  const suffix = end < flat.length ? ' …' : '';
  return {
    text: `${prefix}${flat.slice(start, end)}${suffix}`,
    match: { start: match.start - start + prefix.length, end: match.end - start + prefix.length },
  };
}

function highlightTagInText(text: string, tag: string): ReactNode {
  const snippet = formatTagSnippet(markdownToPreviewText(text), tag);
  if (!snippet.match) return snippet.text;
  const { start, end } = snippet.match;
  return (
    <>
      {snippet.text.slice(0, start)}
      <mark className="tg-snippet__tag">{snippet.text.slice(start, end)}</mark>
      {snippet.text.slice(end)}
    </>
  );
}

export function TagsView() {
  const { t, tp } = useI18n();
  const tags = useAppStore((s) => s.tags);
  const activeTag = useAppStore((s) => s.activeTag);
  const setActiveTag = useAppStore((s) => s.setActiveTag);
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);
  const renameTag = useAppStore((s) => s.renameTag);
  const loadTagBlocks = useAppStore((s) => s.loadTagBlocks);
  const pushToast = useAppStore((s) => s.pushToast);

  const [selectedTag, setSelectedTag] = useState<string | null>(activeTag ?? tags[0]?.name ?? null);
  const [expandedPaths, setExpandedPaths] = useState<Set<string>>(() => new Set());
  const initializedRef = useRef(false);
  const [inlineRenamePath, setInlineRenamePath] = useState<string | null>(null);
  const [inlineRenameDraft, setInlineRenameDraft] = useState('');
  const [renameDialogTag, setRenameDialogTag] = useState<string | null>(null);
  const [renameNewName, setRenameNewName] = useState('');
  const [renameNested, setRenameNested] = useState(true);
  const [renamingBusy, setRenamingBusy] = useState(false);
  const [tagBlocks, setTagBlocks] = useState<TagBlockPreviewDto[]>([]);
  const [tagBlocksTotal, setTagBlocksTotal] = useState(0);
  const [tagBlocksError, setTagBlocksError] = useState<string | null>(null);
  const [loadingInitialBlocks, setLoadingInitialBlocks] = useState(false);
  const [loadingMoreBlocks, setLoadingMoreBlocks] = useState(false);
  const blocksGuard = useLatestWins();
  const loadedTagRef = useRef<string | null>(null);
  const desiredCountRef = useRef(0);
  const [expandedSnippetsByPage, setExpandedSnippetsByPage] = useState<Record<string, boolean>>({});

  const tagTree = useMemo(() => buildTagTree(tags), [tags]);

  const allParentPaths = useMemo(() => {
    const out: string[] = [];
    const walk = (nodes: TagTreeNode[]) => {
      for (const n of nodes) {
        if (n.children.length > 0) {
          out.push(n.fullPath);
          walk(n.children);
        }
      }
    };
    walk(tagTree);
    return out;
  }, [tagTree]);

  useEffect(() => {
    if (!initializedRef.current && allParentPaths.length > 0) {
      initializedRef.current = true;
      setExpandedPaths(new Set(allParentPaths));
    }
  }, [allParentPaths]);

  const selectTag = (tagPath: string) => {
    setSelectedTag(tagPath);
    setActiveTag(tagPath);
  };

  useEffect(() => {
    if (activeTag) {
      setSelectedTag(activeTag);
    }
  }, [activeTag]);

  useEffect(() => {
    if (!selectedTag && !activeTag && tags[0]) {
      setSelectedTag(tags[0].name);
    }
  }, [activeTag, selectedTag, tags]);

  useEffect(() => {
    if (!selectedTag) {
      blocksGuard.invalidate();
      loadedTagRef.current = null;
      desiredCountRef.current = 0;
      setTagBlocks([]);
      setTagBlocksTotal(0);
      setTagBlocksError(null);
      setLoadingInitialBlocks(false);
      setLoadingMoreBlocks(false);
      return;
    }
    const isSameTag = loadedTagRef.current === selectedTag;
    loadedTagRef.current = selectedTag;
    desiredCountRef.current = isSameTag
      ? Math.max(TAG_BLOCKS_PAGE_SIZE, desiredCountRef.current)
      : TAG_BLOCKS_PAGE_SIZE;
    const ticket = blocksGuard.begin();
    if (!isSameTag) {
      setTagBlocks([]);
      setTagBlocksTotal(0);
    }
    setTagBlocksError(null);
    setLoadingInitialBlocks(!isSameTag);
    setLoadingMoreBlocks(false);
    void (async () => {
      try {
        const collected: TagBlockPreviewDto[] = [];
        const seen = new Set<string>();
        let total = 0;
        let offset = 0;
        // Read anew for each page: "Show more" can ask for more while this one is under way.
        while (offset < desiredCountRef.current) {
          const pageLimit = Math.min(TAG_BLOCKS_PAGE_SIZE, desiredCountRef.current - offset);
          const res = await loadTagBlocks(selectedTag, pageLimit, offset);
          if (!ticket.isCurrent()) return;
          total = Math.max(res.total, total);
          for (const item of res.items) {
            const key = `${item.pageId}\0${item.blockId}\0${item.line}`;
            if (!seen.has(key)) {
              seen.add(key);
              collected.push(item);
            }
          }
          offset += res.items.length;
          if (res.items.length < pageLimit || offset >= total) break;
        }
        if (!ticket.isCurrent()) return;
        desiredCountRef.current = collected.length;
        setTagBlocks(collected);
        setTagBlocksTotal(Math.max(total, collected.length));
      } catch (err) {
        if (!ticket.isCurrent()) return;
        setTagBlocksError(normalizeRpcError(err).message);
      } finally {
        if (ticket.isCurrent()) {
          setLoadingInitialBlocks(false);
        }
      }
    })();
  }, [selectedTag, loadTagBlocks, tags, blocksGuard]);

  const handleLoadMoreBlocks = async () => {
    if (!selectedTag || loadingInitialBlocks || loadingMoreBlocks || tagBlocks.length >= tagBlocksTotal) {
      return;
    }
    const ticket = blocksGuard.watch();
    const prevShown = tagBlocks.length;
    desiredCountRef.current = Math.max(desiredCountRef.current, prevShown + TAG_BLOCKS_PAGE_SIZE);
    setTagBlocksError(null);
    setLoadingMoreBlocks(true);
    try {
      const res = await loadTagBlocks(selectedTag, TAG_BLOCKS_PAGE_SIZE, prevShown);
      if (!ticket.isCurrent()) return;
      setTagBlocks((prev) => {
        const seen = new Set(prev.map((b) => `${b.pageId}\0${b.blockId}\0${b.line}`));
        const next = [...prev];
        for (const item of res.items) {
          const key = `${item.pageId}\0${item.blockId}\0${item.line}`;
          if (!seen.has(key)) {
            seen.add(key);
            next.push(item);
          }
        }
        desiredCountRef.current = next.length;
        return next;
      });
      setTagBlocksTotal((prev) => Math.max(res.total, prev));
    } catch (err) {
      if (!ticket.isCurrent()) return;
      // What is shown now, not at the click: a refresh may have read more meanwhile.
      setTagBlocks((shown) => {
        desiredCountRef.current = shown.length;
        return shown;
      });
      setTagBlocksError(normalizeRpcError(err).message);
    } finally {
      if (ticket.isCurrent()) setLoadingMoreBlocks(false);
    }
  };

  const allPages = tree?.folders.flatMap((f) => f.pages) ?? [];
  const matchingEntries = useMemo(() => {
    if (!selectedTag) return [];
    const lower = selectedTag.toLowerCase();
    return tags.filter(
      (entry) =>
        entry.name.toLowerCase() === lower ||
        entry.name.toLowerCase().startsWith(`${lower}/`),
    );
  }, [selectedTag, tags]);

  const matchingPageIds = useMemo(() => {
    const set = new Set<string>();
    for (const entry of matchingEntries) {
      for (const pid of entry.pageIds) set.add(pid);
    }
    return set;
  }, [matchingEntries]);

  const matchingPages = useMemo(
    () => allPages.filter((page) => matchingPageIds.has(page.id)),
    [allPages, matchingPageIds],
  );

  const snippetsByPage = useMemo(() => {
    const map = new Map<string, TagBlockPreviewDto[]>();
    for (const blk of tagBlocks) {
      const list = map.get(blk.pageId) ?? [];
      list.push(blk);
      map.set(blk.pageId, list);
    }
    return map;
  }, [tagBlocks]);

  const openRenameDialog = (tagPath: string, prefill?: string) => {
    setRenameDialogTag(tagPath);
    setRenameNewName(prefill ?? tagPath);
    setRenameNested(true);
    setInlineRenamePath(null);
  };

  const cleanRenameTarget = renameNewName.trim().replace(/^#/, '');
  const renameInvalid =
    cleanRenameTarget.length === 0 ||
    !/^[\p{L}\p{N}_/-]+$/u.test(cleanRenameTarget) ||
    cleanRenameTarget === renameDialogTag;
  const renameTargetExists = Boolean(
    renameDialogTag &&
      cleanRenameTarget &&
      cleanRenameTarget !== renameDialogTag &&
      tags.some((tg) => tg.name.toLowerCase() === cleanRenameTarget.toLowerCase()),
  );

  const affectedForDialog = useMemo(() => {
    if (!renameDialogTag) return { notes: 0, occurrences: 0, pages: [] as string[] };
    const lower = renameDialogTag.toLowerCase();
    const matched = tags.filter((e) =>
      renameNested
        ? e.name.toLowerCase() === lower || e.name.toLowerCase().startsWith(`${lower}/`)
        : e.name.toLowerCase() === lower,
    );
    const pageSet = new Set<string>();
    let occ = 0;
    for (const m of matched) {
      occ += m.count;
      for (const pid of m.pageIds) pageSet.add(pid);
    }
    return { notes: pageSet.size, occurrences: occ, pages: Array.from(pageSet).slice(0, 5) };
  }, [renameDialogTag, renameNested, tags]);

  const handleConfirmRename = async () => {
    if (!renameDialogTag || renameInvalid || renamingBusy) return;
    setRenamingBusy(true);
    try {
      const renameTagWithNested = renameTag as (
        oldTag: string,
        newTag: string,
        nested?: boolean,
      ) => Promise<TagsRenameResult | null>;
      const res = await renameTagWithNested(renameDialogTag, cleanRenameTarget, renameNested);
      if (res) {
        selectTag(cleanRenameTarget);
        pushToast({
          id: `tags-renamed-${Date.now()}`,
          message: tp('tagsRenameDone', res.updatedPages),
          tone: 'success',
        });
      }
      setRenameDialogTag(null);
    } catch (err) {
      pushToast({
        id: `tags-rename-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setRenamingBusy(false);
    }
  };

  const toggleExpand = (path: string) => {
    setExpandedPaths((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const renderTreeNodes = (nodes: TagTreeNode[]): ReactNode =>
    nodes.map((node) => {
      const hasChildren = node.children.length > 0;
      const expanded = expandedPaths.has(node.fullPath);
      const selected = selectedTag === node.fullPath;
      const tid = pathTestId(node.fullPath);
      const isEditingInline = inlineRenamePath === node.fullPath;
      return (
        <li
          key={node.fullPath}
          className="tg-node"
          role="treeitem"
          aria-expanded={hasChildren ? expanded : undefined}
          aria-level={node.depth + 1}
          aria-selected={selected}
          data-testid={`tags-node-${tid}`}
        >
          {/* oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- the row of a treeitem: the treeitem above owns the role, this element is its single tab stop and click area (WAI-ARIA APG tree) */}
          <div
            className="tg-node__row"
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
            tabIndex={selected ? 0 : -1}
            style={{ ['--tg-depth' as string]: node.depth }}
            onClick={() => selectTag(node.fullPath)}
            onKeyDown={(e) => {
              if (e.key === 'ArrowRight' && hasChildren && !expanded) {
                e.preventDefault();
                toggleExpand(node.fullPath);
              } else if (e.key === 'ArrowLeft' && hasChildren && expanded) {
                e.preventDefault();
                toggleExpand(node.fullPath);
              } else if (e.key === 'Enter') {
                e.preventDefault();
                selectTag(node.fullPath);
              } else if (e.key === 'F2') {
                e.preventDefault();
                setInlineRenamePath(node.fullPath);
                setInlineRenameDraft(node.fullPath);
              }
            }}
          >
            {hasChildren ? (
              <button
                type="button"
                className="tg-node__fold"
                data-testid={`tags-node-fold-${tid}`}
                aria-label={expanded ? t('richInlineCollapse') : t('richInlineExpand')}
                onClick={(e) => {
                  e.stopPropagation();
                  toggleExpand(node.fullPath);
                }}
              >
                {expanded ? (
                  <ChevronDown size={13} aria-hidden="true" />
                ) : (
                  <ChevronRight size={13} aria-hidden="true" />
                )}
              </button>
            ) : (
              <span className="tg-node__fold-spacer" aria-hidden="true" />
            )}

            <Hash size={13} style={{ color: 'var(--brulion-tag-fg)', flexShrink: 0 }} aria-hidden="true" />

            {isEditingInline ? (
              <input
                type="text"
                className="b-field tg-node__edit"
                // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                autoFocus
                data-testid="tags-rename-inline-input"
                value={inlineRenameDraft}
                onClick={(e) => e.stopPropagation()}
                onChange={(e) => setInlineRenameDraft(e.target.value)}
                onKeyDown={(e) => {
                  e.stopPropagation();
                  if (e.key === 'Enter') {
                    openRenameDialog(node.fullPath, inlineRenameDraft);
                  } else if (e.key === 'Escape') {
                    setInlineRenamePath(null);
                  }
                }}
              />
            ) : (
              <span className="tg-node__label" title={node.fullPath}>
                {node.segment}
              </span>
            )}

            <span
              className="tg-node__count rbv-quiet-pill"
              data-testid={`tags-node-count-${tid}`}
              aria-label={tp('tagsTreeCountAria', node.totalCount)}
            >
              {node.totalCount}
            </span>

            <button
              type="button"
              className="rbv-icon-btn tg-node__rename"
              data-testid={selected ? 'tags-rename-btn' : `tags-rename-btn-${tid}`}
              aria-label={t('tagsRenameBtn')}
              title={t('tagsRenameBtn')}
              onClick={(e) => {
                e.stopPropagation();
                openRenameDialog(node.fullPath);
              }}
            >
              <Edit2 size={13} aria-hidden="true" />
            </button>
          </div>

          {hasChildren && expanded ? (
            <ul role="group">{renderTreeNodes(node.children)}</ul>
          ) : null}
        </li>
      );
    });

  return (
    <div className="view-container" data-testid="tags-view">
      <div className="view-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <h1 className="view-title">{t('navTags')}</h1>
          <Badge>{tags.length}</Badge>
        </div>
        {selectedTag ? (
          <Button
            type="button"
            variant="secondary"
            size="sm"
            icon={<Edit2 size={13} />}
            onClick={() => openRenameDialog(selectedTag)}
          >
            {t('tagsRenameBtn')}
          </Button>
        ) : null}
      </div>

      {tags.length === 0 ? (
        <EmptyState message={t('tagsEmpty')} />
      ) : (
        <div className="tags-layout" data-testid="tags-layout">
          <div className="sheet-list tags-layout__list" data-testid="tags-list">
            {allParentPaths.length > 0 ? (
              <div className="tg-tree-tools">
                {/* Two icon buttons in one row, as the page tree's: the words did not fit the
                    list's column side by side and stood one under the other. */}
                <button
                  type="button"
                  className="b-btn b-btn--icon b-btn--sm"
                  data-testid="tags-expand-all"
                  aria-label={t('tagsTreeExpandAll')}
                  title={t('tagsTreeExpandAll')}
                  onClick={() => setExpandedPaths(new Set(allParentPaths))}
                >
                  <ChevronsUpDown size={16} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className="b-btn b-btn--icon b-btn--sm"
                  data-testid="tags-collapse-all"
                  aria-label={t('tagsTreeCollapseAll')}
                  title={t('tagsTreeCollapseAll')}
                  onClick={() => setExpandedPaths(new Set())}
                >
                  <ChevronsDownUp size={16} aria-hidden="true" />
                </button>
              </div>
            ) : null}
            <ul
              className="tg-tree"
              role="tree"
              aria-label={t('tagsTreeAria')}
              data-testid="tags-tree"
            >
              {renderTreeNodes(tagTree)}
            </ul>
          </div>

          <div className="tags-layout__pages" data-testid="tags-pages">
            {selectedTag ? (
              <>
                <h2 className="tags-layout__pages-heading">
                  {t('tagsPagesHeader', { tag: selectedTag })}
                </h2>
                <div className="sheet-list">
                  {matchingPages.map((page) => {
                    const pageSnippets = snippetsByPage.get(page.id) ?? [];
                    const showAll = Boolean(expandedSnippetsByPage[page.id]);
                    const visibleSnippets = showAll ? pageSnippets : pageSnippets.slice(0, 3);
                    const moreCount = pageSnippets.length - visibleSnippets.length;
                    return (
                      <div
                        key={page.id}
                        className="tg-page"
                        data-testid={`tags-page-${page.id}`}
                      >
                        <button
                          type="button"
                          className="sheet-row sheet-row--interactive"
                          onClick={() => void openPage(page.id)}
                        >
                          <span className="tags-layout__page-label">
                            <FileText
                              size={15}
                              style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }}
                            />
                            <span className="tags-layout__page-title">{page.title}</span>
                          </span>
                          <span className="voice-meta tags-layout__page-time">
                            {page.updatedAt}
                          </span>
                        </button>
                        {visibleSnippets.map((snip, idx) => (
                          <button
                            key={`${snip.blockId}-${idx}`}
                            type="button"
                            className="tg-snippet"
                            data-testid={`tags-snippet-${page.id}-${idx}`}
                            title={t('tagsSnippetOpen')}
                            onClick={() => void openPage(page.id)}
                          >
                            {highlightTagInText(snip.text, selectedTag)}
                          </button>
                        ))}
                        {moreCount > 0 ? (
                          <button
                            type="button"
                            className="rbv-quiet-pill"
                            style={{ marginTop: 4 }}
                            data-testid={`tags-snippets-more-${page.id}`}
                            onClick={() =>
                              setExpandedSnippetsByPage((prev) => ({ ...prev, [page.id]: true }))
                            }
                          >
                            {tp('tagsSnippetsMore', moreCount)}
                          </button>
                        ) : null}
                      </div>
                    );
                  })}
                </div>
                {tagBlocksError ? (
                  <div
                    className="attachments-tool-feedback attachments-tool-feedback--error"
                    role="alert"
                    data-testid="tags-blocks-error"
                  >
                    {tagBlocksError}
                  </div>
                ) : null}
                {!loadingInitialBlocks && tagBlocksTotal > tagBlocks.length ? (
                  <div className="tg-blocks-more" data-testid="tags-blocks-footer">
                    <span className="voice-meta" data-testid="tags-blocks-count">
                      {tp('tagsBlocksShown', tagBlocksTotal, { shown: tagBlocks.length })}
                    </span>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={loadingInitialBlocks || loadingMoreBlocks}
                      loading={loadingMoreBlocks}
                      data-testid="tags-blocks-load-more"
                      onClick={() => void handleLoadMoreBlocks()}
                    >
                      {t('tagsBlocksShowMore')}
                    </Button>
                  </div>
                ) : null}
              </>
            ) : null}
          </div>
        </div>
      )}

      <Modal
        open={renameDialogTag !== null}
        onClose={() => {
          if (!renamingBusy) setRenameDialogTag(null);
        }}
        ariaLabel={t('tagsRenameTitle')}
      >
        <form
          className="tg-rename"
          aria-busy={renamingBusy}
          data-testid="tags-rename-dialog"
          onSubmit={(e) => {
            e.preventDefault();
            void handleConfirmRename();
          }}
        >
          <h2 className="view-title" style={{ margin: 0, fontSize: 'var(--brulion-text-title)' }}>
            {t('tagsRenameTitle')}
          </h2>

          <div className="voice-meta">
            {t('tagsRenameCurrent')}: <strong>#{renameDialogTag}</strong>
          </div>

          <label style={{ display: 'grid', gap: 4 }}>
            <span className="voice-meta">{t('tagsRenameNew')}</span>
            <input
              type="text"
              className="b-field"
              style={{ fontFamily: 'var(--brulion-font-mono)' }}
              // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
              autoFocus
              data-testid="tags-rename-input"
              placeholder={t('tagsRenamePlaceholder')}
              value={renameNewName}
              onChange={(e) => setRenameNewName(e.target.value)}
            />
          </label>

          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
            <input
              type="checkbox"
              data-testid="tags-rename-nested-check"
              checked={renameNested}
              onChange={(e) => setRenameNested(e.target.checked)}
            />
            <span>{t('tagsRenameNested')}</span>
          </label>

          <div className="tg-rename__impact" data-testid="tags-rename-impact">
            {t('tagsRenameImpact', {
              notes: tp('countNotes', affectedForDialog.notes),
              occurrences: tp('tagsRenameOccurrences', affectedForDialog.occurrences),
            })}
          </div>

          {affectedForDialog.pages.length > 0 ? (
            <ul className="tg-rename__pages voice-meta" data-testid="tags-rename-pages">
              {affectedForDialog.pages.map((pid) => (
                <li key={pid}>{pid}</li>
              ))}
            </ul>
          ) : null}

          {renameTargetExists ? (
            <div
              className="tg-rename__warning"
              role="alert"
              data-testid="tags-rename-merge-warning"
            >
              {t('tagsRenameMergeWarning')}
            </div>
          ) : null}

          {cleanRenameTarget.length > 0 && !/^[\p{L}\p{N}_/-]+$/u.test(cleanRenameTarget) ? (
            <div className="tp-row__error" role="alert">
              {t('tagsRenameInvalid')}
            </div>
          ) : null}

          <div className="tg-rename__foot">
            <Button
              type="button"
              variant="ghost"
              disabled={renamingBusy}
              data-testid="tags-rename-cancel"
              onClick={() => setRenameDialogTag(null)}
            >
              {t('tagsRenameCancel')}
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={renameInvalid || renamingBusy}
              data-testid="tags-rename-confirm"
            >
              {renamingBusy ? t('tagsRenameWorking') : t('tagsRenameConfirm')}
            </Button>
          </div>
        </form>
      </Modal>
    </div>
  );
}
