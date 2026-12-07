import { FilePlus2, FileText, Plus, Star } from 'lucide-react';
import { useState } from 'react';
import { Badge, Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { TreeFolder } from '@/rpc';
import { useAppStore } from '@/store/appStore';

type AllPagesFilter = 'all' | 'favorites' | 'withTasks';

export function AllPagesView() {
  const { t } = useI18n();
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);
  const createPage = useAppStore((s) => s.createPage);
  const setTemplatePickerOpen = useAppStore((s) => s.setTemplatePickerOpen);

  const [filter, setFilter] = useState<AllPagesFilter>('all');

  const localizeFolder = (folder: TreeFolder) => {
    if (folder.systemKind === 'journals') return t('folderJournals');
    if (folder.systemKind === 'templates') return t('folderTemplates');
    return folder.name;
  };

  const allPages =
    tree?.folders.flatMap((folder) =>
      folder.pages.map((page) => ({ ...page, localizedFolder: localizeFolder(folder) })),
    ) ?? [];

  const filtered = allPages.filter((page) => {
    if (filter === 'favorites') return Boolean(page.favorite);
    if (filter === 'withTasks') return page.openTasks > 0;
    return true;
  });

  return (
    <div className="view-container" data-testid="all-pages-view">
      <div className="view-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <h1 className="view-title">{t('navAllPages')}</h1>
          <Badge>{filtered.length}</Badge>
        </div>
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
          <Button
            variant="secondary"
            data-testid="allpages-new-from-template-btn"
            icon={<FilePlus2 size={15} />}
            onClick={() => setTemplatePickerOpen(true)}
          >
            {t('lifecycleTemplatesNewFromButton')}
          </Button>
          <Button variant="primary" icon={<Plus size={15} />} onClick={() => void createPage()}>
            {t('newPage')}
          </Button>
        </div>
      </div>

      <div className="filter-row">
        <Chip active={filter === 'all'} onClick={() => setFilter('all')}>
          {t('allPagesFilterAll')}
        </Chip>
        <Chip active={filter === 'favorites'} onClick={() => setFilter('favorites')}>
          {t('allPagesFilterFavorites')}
        </Chip>
        <Chip active={filter === 'withTasks'} onClick={() => setFilter('withTasks')}>
          {t('allPagesFilterWithTasks')}
        </Chip>
      </div>

      {filtered.length === 0 ? (
        <EmptyState message={t('allPagesEmpty')} />
      ) : (
        <div className="sheet-list">
          {filtered.map((page) => (
            <button
              key={page.id}
              type="button"
              className="sheet-row sheet-row--interactive"
              onClick={() => void openPage(page.id)}
            >
              <span style={{ display: 'inline-flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
                {page.favorite ? (
                  <Star size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                ) : (
                  <FileText size={16} style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }} />
                )}
                <span style={{ fontWeight: 500 }}>{page.title}</span>
                <span style={{ fontSize: 12, color: 'var(--brulion-fg-faint)' }}>
                  {page.localizedFolder}
                </span>
              </span>
              <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                {page.overdueTasks > 0 ? (
                  <Badge kind="danger">{page.overdueTasks}</Badge>
                ) : page.openTasks > 0 ? (
                  <Badge>{page.openTasks}</Badge>
                ) : null}
                <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}>
                  {page.updatedAt}
                </span>
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
