import { FileText, Hash } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Badge, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export function TagsView() {
  const { t } = useI18n();
  const tags = useAppStore((s) => s.tags);
  const activeTag = useAppStore((s) => s.activeTag);
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);

  const [selectedTag, setSelectedTag] = useState<string | null>(activeTag ?? tags[0]?.name ?? null);

  useEffect(() => {
    if (activeTag) {
      setSelectedTag(activeTag);
    } else if (!selectedTag && tags[0]) {
      setSelectedTag(tags[0].name);
    }
  }, [activeTag, selectedTag, tags]);

  const currentTag = tags.find((entry) => entry.name === selectedTag) ?? null;
  const allPages = tree?.folders.flatMap((f) => f.pages) ?? [];
  const matchingPages = currentTag
    ? allPages.filter((page) => currentTag.pageIds.includes(page.id))
    : [];

  return (
    <div className="view-container" data-testid="tags-view">
      <div className="view-header">
        <h1 className="view-title">{t('navTags')}</h1>
        <Badge>{tags.length}</Badge>
      </div>

      {tags.length === 0 ? (
        <EmptyState message={t('tagsEmpty')} />
      ) : (
        <div style={{ display: 'grid', gridTemplateColumns: 'minmax(180px, 260px) 1fr', gap: 24 }}>
          <div className="sheet-list">
            {tags.map((entry) => {
              const selected = entry.name === selectedTag;
              return (
                <button
                  key={entry.name}
                  type="button"
                  className={`sheet-row sheet-row--interactive ${selected ? 'sheet-row--active' : ''}`.trim()}
                  style={{ paddingLeft: entry.parent ? 28 : 12 }}
                  onClick={() => setSelectedTag(entry.name)}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    <Hash size={15} style={{ color: 'var(--brulion-tag-fg)' }} />
                    <span>{entry.name}</span>
                  </span>
                  <Badge>{entry.count}</Badge>
                </button>
              );
            })}
          </div>

          <div>
            {currentTag ? (
              <>
                <h2 style={{ margin: '0 0 12px', fontSize: 16, fontWeight: 600 }}>
                  {t('tagsPagesHeader', { tag: currentTag.name })}
                </h2>
                <div className="sheet-list">
                  {matchingPages.map((page) => (
                    <button
                      key={page.id}
                      type="button"
                      className="sheet-row sheet-row--interactive"
                      onClick={() => void openPage(page.id)}
                    >
                      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                        <FileText size={15} style={{ color: 'var(--brulion-fg-muted)' }} />
                        <span>{page.title}</span>
                      </span>
                      <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}>
                        {page.updatedAt}
                      </span>
                    </button>
                  ))}
                </div>
              </>
            ) : null}
          </div>
        </div>
      )}
    </div>
  );
}
