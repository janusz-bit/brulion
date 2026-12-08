import { useState } from 'react';
import { Badge, BrulionIcon, Button, Kbd, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { TreeFolder, TreePageRef } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export function PageTree() {
  const { t } = useI18n();
  const vaultName = useAppStore((s) => s.vaultName);
  const tree = useAppStore((s) => s.tree);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const activePageId = useAppStore((s) => s.activePageId);
  const agentThreads = useAppStore((s) => s.agentThreads);
  const createPage = useAppStore((s) => s.createPage);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);
  const setVaultSwitcherOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const setTemplatePickerOpen = useAppStore((s) => s.setTemplatePickerOpen);

  const [collapsedFolders, setCollapsedFolders] = useState<Record<string, boolean>>({
    'folder-journals': true,
  });

  const toggleFolder = (folderId: string) => {
    setCollapsedFolders((prev) => ({ ...prev, [folderId]: !prev[folderId] }));
  };

  const localizeFolder = (folder: TreeFolder) => {
    if (folder.systemKind === 'journals') return t('folderJournals');
    if (folder.systemKind === 'templates') return t('folderTemplates');
    return folder.name;
  };

  const renderPageRow = (page: TreePageRef) => {
    const active = activeDestination === 'page' && activePageId === page.id;
    return (
      <button
        key={page.id}
        type="button"
        className={`shell-tree__row ${active ? 'shell-tree__row--active' : ''}`.trim()}
        onClick={() => void openPage(page.id)}
      >
        {page.encrypted ? (
          <BrulionIcon
            name="lock"
            size={14}
            strokeWidth={1.85}
            style={{ flexShrink: 0, color: 'var(--brulion-accent)' }}
            aria-label={t('encTreeEncryptedAria')}
          />
        ) : (
          <BrulionIcon name="file-text" size={15} strokeWidth={1.85} style={{ flexShrink: 0 }} />
        )}
        <span className="shell-tree__row-title">{page.title}</span>
        {page.overdueTasks > 0 ? (
          <Badge kind="danger">{page.overdueTasks}</Badge>
        ) : page.openTasks > 0 ? (
          <Badge kind="neutral">{page.openTasks}</Badge>
        ) : null}
      </button>
    );
  };

  const liveAgents = agentThreads.filter((th) => th.state === 'waiting' || th.state === 'working');

  return (
    <aside className="shell-tree" aria-label={t('pages')} data-testid="page-tree">
      <div className="shell-tree__head">
        <button
          type="button"
          className="shell-tree__vault shell-tree__vault-btn"
          data-testid="pagetree-vault-btn"
          aria-label={t('vaultSwitcherOpenAria')}
          title={t('vaultSwitcherOpenAria')}
          onClick={() => setVaultSwitcherOpen(true)}
        >
          <span className="shell-tree__vault-name">{vaultName}</span>
          <BrulionIcon name="chevrons-up-down" size={14} className="shell-tree__vault-chevron" />
        </button>
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 2 }}>
          <Button
            variant="icon"
            data-testid="pagetree-new-from-template-btn"
            aria-label={t('lifecycleTemplatesNewFromButton')}
            title={t('lifecycleTemplatesNewFromButton')}
            onClick={() => setTemplatePickerOpen(true)}
            icon={<BrulionIcon name="pencil" size={15} strokeWidth={1.85} />}
          />
          <Button
            variant="icon"
            aria-label={t('newPage')}
            title={`${t('newPage')} (Ctrl+N)`}
            onClick={() => void createPage()}
            icon={<BrulionIcon name="plus" size={16} strokeWidth={2} />}
          />
        </div>
      </div>

      <div className="shell-tree__search">
        <button
          type="button"
          className="shell-tree__search-btn"
          onClick={() => setSwitcherOpen(true)}
        >
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
            <BrulionIcon name="search" size={14} />
            <span>{t('quickOpen')}</span>
          </span>
          <Kbd>Ctrl+O</Kbd>
        </button>
      </div>

      <div className="shell-tree__scroll">
        {tree && tree.favorites.length > 0 ? (
          <div className="shell-tree__section">
            <div className="shell-tree__section-title">{t('favorites')}</div>
            {tree.favorites.map((page) => {
              const active = activeDestination === 'page' && activePageId === page.id;
              return (
                <button
                  key={`fav-${page.id}`}
                  type="button"
                  className={`shell-tree__row ${active ? 'shell-tree__row--active' : ''}`.trim()}
                  onClick={() => void openPage(page.id)}
                >
                  <BrulionIcon name="star" size={14} strokeWidth={1.85} style={{ flexShrink: 0 }} />
                  <span className="shell-tree__row-title">{page.title}</span>
                  {page.encrypted ? (
                    <BrulionIcon
                      name="lock"
                      size={12}
                      strokeWidth={1.85}
                      style={{ flexShrink: 0, color: 'var(--brulion-accent)' }}
                      aria-label={t('encTreeEncryptedAria')}
                    />
                  ) : null}
                </button>
              );
            })}
          </div>
        ) : null}

        {tree && tree.recent.length > 0 ? (
          <div className="shell-tree__section">
            <div className="shell-tree__section-title">{t('recent')}</div>
            {tree.recent.slice(0, 3).map(renderPageRow)}
          </div>
        ) : null}

        {tree ? (
          <div className="shell-tree__section">
            <div className="shell-tree__section-title">{t('pages')}</div>
            {tree.folders.map((folder) => {
              const isCollapsed = Boolean(collapsedFolders[folder.id]);
              return (
                <div key={folder.id}>
                  <button
                    type="button"
                    className="shell-tree__folder-head"
                    aria-expanded={!isCollapsed}
                    onClick={() => toggleFolder(folder.id)}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                      {isCollapsed ? (
                        <BrulionIcon name="chevron-right-bold" size={13} />
                      ) : (
                        <BrulionIcon name="chevron-down" size={14} />
                      )}
                      {isCollapsed ? (
                        <BrulionIcon name="folder" size={14} strokeWidth={1.85} />
                      ) : (
                        <BrulionIcon name="folder-open" size={14} strokeWidth={1.85} />
                      )}
                      <span>{localizeFolder(folder)}</span>
                    </span>
                    <span className="voice-meta">{folder.pageCount}</span>
                  </button>
                  {!isCollapsed ? (
                    <div style={{ paddingLeft: 10 }}>{folder.pages.map(renderPageRow)}</div>
                  ) : null}
                </div>
              );
            })}
          </div>
        ) : null}
      </div>

      {liveAgents.length > 0 ? (
        <div className="shell-tree__agents">
          <div className="shell-tree__section-title">{t('agentsSection')}</div>
          {liveAgents.map((thread) => (
            <button
              key={thread.id}
              type="button"
              className="shell-tree__agent-row"
              onClick={() => void navigate({ destination: 'agents', threadId: thread.id })}
            >
              <span style={{ color: 'var(--brulion-agent)', display: 'inline-flex' }}>
                {thread.state === 'working' ? (
                  <Spinner size={13} />
                ) : (
                  <BrulionIcon name="sparkles" size={15} />
                )}
              </span>
              <span className="shell-tree__row-title" style={{ fontSize: 13 }}>
                {thread.title}
              </span>
              {thread.state === 'waiting' ? (
                <Badge kind="agent">{t('agentsWaitingChip')}</Badge>
              ) : null}
            </button>
          ))}
        </div>
      ) : null}
    </aside>
  );
}
