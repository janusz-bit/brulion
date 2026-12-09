import {
  BookOpen,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  FileText,
  RefreshCw,
  Replace,
  Search,
  Sparkles,
  X,
} from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { Badge, Button, Chip, EmptyState, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  DEFAULT_SEMANTIC_STATUS,
  isTauriRuntime,
  semanticReindex,
  semanticSearch,
  semanticStatus,
  type SearchResult,
  type SemanticHitDto,
  type SemanticStatusDto,
} from '@/rpc';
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

function highlightText(snippet: string, terms: string[]): ReactNode {
  const cleanTerms = terms.filter((t) => t.trim().length > 0);
  if (cleanTerms.length === 0) return snippet;
  const escaped = cleanTerms.map((term) => term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const regex = new RegExp(`(${escaped.join('|')})`, 'gi');
  const segments = snippet.split(regex);
  return segments.map((seg, i) =>
    i % 2 === 1 ? (
      <mark key={i} className="search-mark">
        {seg}
      </mark>
    ) : (
      seg
    ),
  );
}

function toPercent(value: number): number {
  const clamped = Math.max(0, Math.min(1, Number.isFinite(value) ? value : 0));
  return Math.round(clamped * 100);
}

interface ExtraMatchLine {
  id: string;
  text: string;
}

export function SearchView() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const query = useAppStore((s) => s.searchQuery);
  const semantic = useAppStore((s) => s.searchSemantic);
  const results = useAppStore((s) => s.searchResults);
  const searchExplain = useAppStore((s) => s.searchExplain);
  const tree = useAppStore((s) => s.tree);
  const tags = useAppStore((s) => s.tags);
  const runSearch = useAppStore((s) => s.runSearch);
  const openPage = useAppStore((s) => s.openPage);
  const setGlobalReplaceOpen = useAppStore((s) => s.setGlobalReplaceOpen);
  const { usesPill: compact } = useViewport();

  const isNative = isTauriRuntime();
  const mode: 'fulltext' | 'hybrid' = semantic ? 'hybrid' : 'fulltext';

  const [semStatus, setSemStatus] = useState<SemanticStatusDto>(DEFAULT_SEMANTIC_STATUS);
  const [reindexing, setReindexing] = useState(false);
  const [reindexMessage, setReindexMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const [hybridHits, setHybridHits] = useState<SemanticHitDto[]>([]);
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

  useEffect(() => {
    setExpandedPages({});
    setLoadingExtraPages({});
    setExtraLinesByPage({});
  }, [query]);

  useEffect(() => {
    if (!isNative) return;
    let cancelled = false;
    void semanticStatus().then((status) => {
      if (!cancelled) {
        setSemStatus(status);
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
    void semanticSearch(trimmed, 20).then((res) => {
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
    });
    return () => {
      cancelled = true;
    };
  }, [isNative, mode, query]);

  const handleModeChange = (nextMode: 'fulltext' | 'hybrid') => {
    const nextSemantic = nextMode === 'hybrid';
    void runSearch(query, nextSemantic, { caseSensitive, regex: regexMode, sort: sortOrder });
  };

  const handleQueryChange = (nextQuery: string) => {
    void runSearch(nextQuery, semantic, { caseSensitive, regex: regexMode, sort: sortOrder });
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
      void runSearch(query, semantic, { caseSensitive: nextCase, regex: nextRegex, sort: nextSort });
    }
  };

  const appendOperator = (op: string) => {
    const prefix = query.trim().length > 0 ? `${query.trimEnd()} ` : '';
    handleQueryChange(`${prefix}${op}`);
  };

  const handleReindex = async () => {
    if (!isNative || reindexing) return;
    setReindexing(true);
    setReindexMessage(null);
    const res = await semanticReindex();
    setReindexing(false);
    if (res.ok) {
      setReindexMessage({
        ok: true,
        text: t('searchSemanticReindexedDone', {
          notes: res.indexedNotes,
          chunks: res.indexedChunks,
          ms: res.elapsedMs,
        }),
      });
      const updatedStatus = await semanticStatus();
      setSemStatus(updatedStatus);
      if (mode === 'hybrid' && query.trim().length > 0) {
        const refreshed = await semanticSearch(query.trim(), 20);
        if (!refreshed.error) {
          setHybridHits(refreshed.hits);
        }
      }
    } else {
      setReindexMessage({
        ok: false,
        text: res.error ?? t('attachmentsNativeOnlyNotice'),
      });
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

    setLoadingExtraPages((prev) => ({ ...prev, [res.pageId]: true }));
    try {
      const page = await client.call('page.read', { pageId: res.pageId });
      const terms = normalizeSearchMatch(query.trim()).split(/\s+/).filter(Boolean);
      const matchingBlocks = page.blocks.filter((block) => {
        if (!block.text.trim()) return false;
        const hay = normalizeSearchMatch(
          `${block.text} ${(block.tags ?? []).join(' ')}`,
        );
        return terms.every((term) => hay.includes(term));
      });
      // Exclude the first snippet already rendered above (if it matches one of the blocks)
      let skippedPrimary = false;
      const extras: ExtraMatchLine[] = [];
      for (const block of matchingBlocks) {
        if (!skippedPrimary && block.text === res.snippet) {
          skippedPrimary = true;
          continue;
        }
        extras.push({ id: block.id, text: block.text });
      }
      // Fallback: if the title matched all blocks, show remaining non-empty blocks
      const finalLines =
        extras.length > 0
          ? extras
          : page.blocks
              .filter((b) => b.text.trim().length > 0 && b.text !== res.snippet)
              .slice(0, Math.max(1, res.extraMatches))
              .map((b) => ({ id: b.id, text: b.text }));
      setExtraLinesByPage((prev) => ({ ...prev, [res.pageId]: finalLines }));
    } catch {
      setExtraLinesByPage((prev) => ({ ...prev, [res.pageId]: [] }));
    } finally {
      setLoadingExtraPages((prev) => ({ ...prev, [res.pageId]: false }));
    }
  };

  const showNativeHybrid = isNative && mode === 'hybrid';
  const notesCount = showNativeHybrid ? hybridHits.length : results.length;
  const matchesCount = showNativeHybrid
    ? hybridHits.length
    : results.reduce((sum, res) => sum + 1 + Math.max(0, res.extraMatches), 0);
  const queryTerms = query
    .trim()
    .split(/\s+/)
    .filter((term) => term.length > 0);

  return (
    <div className="view-container" data-testid="search-view">
      <div className="view-header">
        <h1 className="view-title">{t('navSearch')}</h1>
        {query.trim().length > 0 ? (
          <span data-testid="search-results-count">
            <Badge>{t('searchNotesMatchesCount', { notes: notesCount, matches: matchesCount })}</Badge>
          </span>
        ) : null}
      </div>

      <div className="search-bar">
        <div className="search-bar__field">
          <Search size={16} className="search-bar__icon" aria-hidden="true" />
          <input
            type="search"
            className="b-field b-field--capsule search-bar__input"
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
            aria-label="Sort search results"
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
        <div className="search-obsidian-bar__chips">
          {['path:', 'file:', 'tag:#', 'line:()', 'task-todo:', 'task-done:', '[status:]', 'OR'].map((op) => (
            <button
              key={op}
              type="button"
              className="search-op-chip"
              onClick={() => appendOperator(op)}
            >
              {op}
            </button>
          ))}
        </div>
      </div>

      {showExplain && searchExplain ? (
        <div className="base-card__notice" data-testid="search-explain-banner">
          {searchExplain}
        </div>
      ) : null}

      {isNative && (mode === 'hybrid' || !compact || semStatus.indexedChunks > 0) ? (
        <div className="search-semantic-strip" data-testid="search-semantic-strip">
          <div className="search-semantic-strip__meta">
            <span data-testid="search-semantic-status-badge">
              <Badge kind={semStatus.indexedChunks > 0 ? 'accent' : 'neutral'}>
                {semStatus.indexedChunks > 0
                  ? t('searchSemanticChunksBadge', {
                      chunks: semStatus.indexedChunks,
                      notes: semStatus.indexedNotes,
                    })
                  : t('searchSemanticEmptyIndex')}
              </Badge>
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
          data-testid="search-semantic-error"
        >
          {hybridError}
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
            {hybridHits.map((hit) => (
              <button
                key={hit.pageId}
                type="button"
                className="search-result"
                data-testid={`semantic-hit-${hit.pageId}`}
                onClick={() => void openPage(hit.pageId)}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                  <Sparkles size={15} style={{ color: 'var(--brulion-accent)' }} />
                  <span style={{ fontWeight: 600 }}>{hit.title}</span>
                  <span className="voice-meta search-result__meta">{hit.path}</span>
                </div>
                <div className="voice-reading" style={{ fontSize: 15, color: 'var(--brulion-fg-muted)' }}>
                  {highlightText(hit.snippet, queryTerms)}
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
            ))}
          </div>
        )
      ) : results.length === 0 ? (
        <EmptyState message={t('searchNoResults', { query })} />
      ) : (
        <div className="sheet-list">
          {results.map((res) => {
            const isExpanded = Boolean(expandedPages[res.pageId]);
            const isLoadingExtra = Boolean(loadingExtraPages[res.pageId]);
            const extraLines = extraLinesByPage[res.pageId] ?? [];
            return (
              <div
                key={res.id}
                className="search-result-card"
                data-testid={`search-result-${res.pageId}`}
              >
                <button
                  type="button"
                  className="search-result"
                  onClick={() => void openPage(res.pageId)}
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
                  <div
                    className="voice-reading"
                    style={{ fontSize: 15, color: 'var(--brulion-fg-muted)' }}
                  >
                    {highlightText(res.snippet, res.matchedTerms)}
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
                              {highlightText(line.text, res.matchedTerms)}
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
    </div>
  );
}
