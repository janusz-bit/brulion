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
        <div className="tags-layout" data-testid="tags-layout">
          <div className="sheet-list tags-layout__list" data-testid="tags-list">
            {tags.map((entry) => {
              const selected = entry.name === selectedTag;
              return (
                <button
                  key={entry.name}
                  type="button"
                  className={`sheet-row sheet-row--interactive tags-layout__tag-btn ${selected ? 'sheet-row--active' : ''}`.trim()}
                  style={{ paddingLeft: entry.parent ? 28 : 12 }}
                  onClick={() => setSelectedTag(entry.name)}
                >
                  <span className="tags-layout__tag-label">
                    <Hash size={15} style={{ color: 'var(--brulion-tag-fg)', flexShrink: 0 }} />
                    <span>{entry.name}</span>
                  </span>
                  <Badge>{entry.count}</Badge>
                </button>
              );
            })}
          </div>

          <div className="tags-layout__pages" data-testid="tags-pages">
            {currentTag ? (
              <>
                <h2 className="tags-layout__pages-heading">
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
                      <span className="tags-layout__page-label">
                        <FileText size={15} style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }} />
                        <span className="tags-layout__page-title">{page.title}</span>
                      </span>
                      <span className="voice-meta tags-layout__page-time">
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
