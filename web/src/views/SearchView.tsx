import { BookOpen, CheckSquare, FileText, Replace, Search, Sparkles } from 'lucide-react';
import type { ReactNode } from 'react';
import { Badge, Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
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

export function SearchView() {
  const { t } = useI18n();
  const query = useAppStore((s) => s.searchQuery);
  const semantic = useAppStore((s) => s.searchSemantic);
  const results = useAppStore((s) => s.searchResults);
  const runSearch = useAppStore((s) => s.runSearch);
  const openPage = useAppStore((s) => s.openPage);
  const setGlobalReplaceOpen = useAppStore((s) => s.setGlobalReplaceOpen);

  return (
    <div className="view-container" data-testid="search-view">
      <div className="view-header">
        <h1 className="view-title">{t('navSearch')}</h1>
        {query.trim().length > 0 ? (
          <Badge>{t('searchResultsCount', { count: results.length })}</Badge>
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
            onChange={(e) => void runSearch(e.target.value, semantic)}
          />
        </div>
        <Chip
          kind={semantic ? 'accent' : 'neutral'}
          active={semantic}
          icon={<Sparkles size={13} />}
          onClick={() => void runSearch(query, !semantic)}
        >
          {t('searchSemantic')}
        </Chip>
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

      {query.trim().length === 0 ? (
        <EmptyState message={t('searchEmptyPrompt')} />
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
