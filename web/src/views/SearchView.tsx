import {
  BookOpen,
  CheckSquare,
  FileText,
  RefreshCw,
  Replace,
  Search,
  Sparkles,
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
  type SemanticHitDto,
  type SemanticStatusDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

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

export function SearchView() {
  const { t } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const query = useAppStore((s) => s.searchQuery);
  const semantic = useAppStore((s) => s.searchSemantic);
  const results = useAppStore((s) => s.searchResults);
  const runSearch = useAppStore((s) => s.runSearch);
  const openPage = useAppStore((s) => s.openPage);
  const setGlobalReplaceOpen = useAppStore((s) => s.setGlobalReplaceOpen);

  const isNative = isTauriRuntime();
  const mode: 'fulltext' | 'hybrid' = semantic ? 'hybrid' : 'fulltext';

  const [semStatus, setSemStatus] = useState<SemanticStatusDto>(DEFAULT_SEMANTIC_STATUS);
  const [reindexing, setReindexing] = useState(false);
  const [reindexMessage, setReindexMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const [hybridHits, setHybridHits] = useState<SemanticHitDto[]>([]);
  const [hybridLoading, setHybridLoading] = useState(false);
  const [hybridError, setHybridError] = useState<string | null>(null);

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
    void runSearch(query, nextSemantic);
  };

  const handleQueryChange = (nextQuery: string) => {
    void runSearch(nextQuery, semantic);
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

  const showNativeHybrid = isNative && mode === 'hybrid';
  const displayedCount = showNativeHybrid ? hybridHits.length : results.length;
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
            <Badge>{t('searchResultsCount', { count: displayedCount })}</Badge>
          </span>
        ) : null}
      </div>

      <div className="search-bar">
        <div style={{ position: 'relative', flex: 1, minWidth: 220 }}>
          <Search
            size={15}
            style={{
              position: 'absolute',
              left: 12,
              top: '50%',
              transform: 'translateY(-50%)',
              color: 'var(--brulion-fg-muted)',
            }}
          />
          <input
            type="search"
            className="b-field b-field--capsule"
            style={{ paddingLeft: 34 }}
            placeholder={t('searchPlaceholder')}
            aria-label={t('searchPlaceholder')}
            value={query}
            onChange={(e) => handleQueryChange(e.target.value)}
          />
        </div>
        <div data-testid="search-mode-toggle">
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
          data-testid="search-open-replace-btn"
          icon={<Replace size={14} />}
          onClick={() => setGlobalReplaceOpen(true)}
        >
          {t('replaceOpenFromSearch')}
        </Button>
      </div>

      {isNative ? (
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
        <EmptyState message={t('searchEmptyPrompt')} />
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
                  <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}>
                    {hit.path}
                  </span>
                </div>
                <div className="voice-reading" style={{ fontSize: 15, color: 'var(--brulion-fg-muted)' }}>
                  {highlightText(hit.snippet, queryTerms)}
                </div>
                <div className="search-semantic-scores">
                  <Badge kind="accent">
                    {t('searchSemanticScoreLabel', { score: toPercent(hit.score) })}
                  </Badge>
                  <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-muted)' }}>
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
          {results.map((res) => (
            <button
              key={res.id}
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
                <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}>
                  {res.folderName}
                </span>
              </div>
              <div className="voice-reading" style={{ fontSize: 15, color: 'var(--brulion-fg-muted)' }}>
                {highlightText(res.snippet, res.matchedTerms)}
              </div>
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 2 }}>
                {res.tags.map((tag) => (
                  <Chip key={tag} kind="tag">
                    #{tag}
                  </Chip>
                ))}
                {res.extraMatches > 0 ? (
                  <span style={{ fontSize: 12, color: 'var(--brulion-accent-text)' }}>
                    {t('searchMoreInNote', { count: res.extraMatches })}
                  </span>
                ) : null}
              </div>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
