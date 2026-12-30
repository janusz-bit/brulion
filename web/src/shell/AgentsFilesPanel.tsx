import { useMemo, useRef, useState } from 'react';
import { BrulionIcon, Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { TreeFolder, TreePageRef } from '@/rpc';
import {
  buildFolderTree,
  filterFolderTree,
  isFolderNodeExpanded,
  toggleFolderExpanded,
  type FolderExpansionDefaults,
  type FolderTreeNode,
} from './folderTree';

export interface AgentsFilesPanelProps {
  folders: readonly TreeFolder[];
  activePageId?: string | null;
  /** Boundary 5: only when `true` may clicking a note insert an `@path` reference into the composer. */
  notesAccess: boolean;
  notesAccessBusy?: boolean;
  onInsertReference: (notePath: string) => void;
  onOpenPage: (pageId: string) => void;
  onEnableNotesAccess?: () => void;
}

const AGENTS_FILES_EXPANSION_DEFAULTS: FolderExpansionDefaults = {
  defaultExpandSystemPages: true,
  defaultExpandTopLevelUserFolders: true,
  defaultExpandTemplates: false,
};

export function noteVaultPath(page: Pick<TreePageRef, 'id' | 'encrypted'>): string {
  const id = page.id.trim();
  if (id.endsWith('.md') || id.endsWith('.mdenc')) return id;
  return page.encrypted ? `${id}.mdenc` : `${id}.md`;
}

export function AgentsFilesPanel({
  folders,
  activePageId = null,
  notesAccess,
  notesAccessBusy = false,
  onInsertReference,
  onOpenPage,
  onEnableNotesAccess,
}: AgentsFilesPanelProps) {
  const { t, language } = useI18n();
  const [filterQuery, setFilterQuery] = useState('');
  const [folderExpanded, setFolderExpanded] = useState<Record<string, boolean>>({});
  const filterInputRef = useRef<HTMLInputElement | null>(null);

  const localizeFolder = useMemo(
    () => (folder: TreeFolder) => {
      if (folder.systemKind === 'journals') return t('folderJournals');
      if (folder.systemKind === 'templates') return t('folderTemplates');
      if (folder.systemKind === 'pages') return t('treeTabFiles');
      return folder.name;
    },
    [t],
  );

  const folderTree = useMemo(
    () =>
      buildFolderTree(folders, {
        localizeFolder,
        sortMode: 'name-asc',
        sortLocale: language,
      }),
    [folders, localizeFolder, language],
  );

  const filtered = useMemo(
    () => filterFolderTree(folderTree, filterQuery),
    [folderTree, filterQuery],
  );

  const hasAnyNotes = useMemo(
    () => folderTree.some((node) => node.totalPageCount > 0),
    [folderTree],
  );

  const renderPageRow = (note: TreePageRef) => {
    const isActive = activePageId !== null && note.id === activePageId;
    const vaultPath = noteVaultPath(note);

    return (
      <div
        key={note.id}
        className={`agents-files__page-row${isActive ? ' agents-files__page-row--active' : ''}`}
        data-testid={`agents-files-note-${note.id}`}
      >
        <Button
          variant="ghost"
          size="sm"
          className="agents-files__page-main"
          data-testid={`agents-files-note-btn-${note.id}`}
          data-mode={notesAccess ? 'insert' : 'open'}
          icon={<BrulionIcon name={note.encrypted ? 'lock' : 'file-text'} size={13} />}
          onClick={() => {
            if (notesAccess) {
              onInsertReference(vaultPath);
            } else {
              onOpenPage(note.id);
            }
          }}
        >
          <span className="agents-files__row-label">{note.title}</span>
        </Button>
        <Button
          variant="icon"
          size="sm"
          className="agents-files__page-action"
          data-testid={`agents-files-note-action-${note.id}`}
          disabled={!notesAccess}
          aria-label={
            notesAccess
              ? t('agentsFilesInsertRefAria', { title: note.title })
              : t('agentsFilesInsertDisabledAria')
          }
          onClick={() => {
            if (!notesAccess) return;
            onInsertReference(vaultPath);
          }}
          icon={<BrulionIcon name="at-sign" size={12} />}
        />
        {notesAccess ? (
          <Button
            variant="icon"
            size="sm"
            className="agents-files__page-action"
            data-testid={`agents-files-note-open-${note.id}`}
            aria-label={t('agentsFilesOpenNoteAria', { title: note.title })}
            onClick={() => onOpenPage(note.id)}
            icon={<BrulionIcon name="external-link" size={12} />}
          />
        ) : null}
      </div>
    );
  };

  const renderFolderNode = (node: FolderTreeNode) => {
    const isFiltering = filterQuery.trim().length > 0;
    const isExpanded = isFiltering
      ? filtered.expandedIds.has(node.id)
      : isFolderNodeExpanded(
          node,
          folderExpanded,
          new Set<string>(),
          AGENTS_FILES_EXPANSION_DEFAULTS,
        );
    const hasContent = node.children.length > 0 || node.pages.length > 0;

    return (
      <div key={node.id} className="agents-files__folder-node">
        <Button
          variant="ghost"
          size="sm"
          className="agents-files__folder-row"
          aria-expanded={isExpanded}
          aria-label={
            isExpanded
              ? t('agentsFilesCollapseFolderAria', { folder: node.leafName })
              : t('agentsFilesExpandFolderAria', { folder: node.leafName })
          }
          data-testid={`agents-files-folder-${node.id}`}
          onClick={() =>
            setFolderExpanded((prev) => toggleFolderExpanded(prev, node.id, isExpanded))
          }
        >
          <BrulionIcon
            name={isExpanded ? 'chevron-down' : 'chevron-right'}
            size={12}
            className="agents-files__chevron"
          />
          <BrulionIcon name={isExpanded ? 'folder-open' : 'folder'} size={13} />
          <span className="agents-files__row-label">{node.leafName}</span>
          <span className="agents-files__folder-count voice-meta">{node.totalPageCount}</span>
        </Button>
        {isExpanded && hasContent ? (
          <div className="agents-files__folder-children" role="group" aria-label={node.leafName}>
            {node.children.map((child) => renderFolderNode(child))}
            {node.pages.map(renderPageRow)}
          </div>
        ) : null}
      </div>
    );
  };

  return (
    <div
      className="agents-files-panel"
      role="tabpanel"
      aria-label={t('agentsSidebarTabFiles')}
      data-testid="agents-files-panel"
    >
      {!notesAccess ? (
        <div
          className="agents-files__access-banner"
          data-testid="agents-files-notes-access-banner"
        >
          <p className="agents-files__access-text">{t('agentsFilesNotesAccessOff')}</p>
          {onEnableNotesAccess ? (
            <Button
              variant="secondary"
              size="sm"
              loading={notesAccessBusy}
              data-testid="agents-files-enable-access-btn"
              onClick={onEnableNotesAccess}
            >
              {t('agentsFilesEnableAccessBtn')}
            </Button>
          ) : null}
        </div>
      ) : null}

      <div className="agents-files__filter">
        <BrulionIcon name="search" size={13} className="agents-files__filter-icon" />
        <input
          ref={filterInputRef}
          type="text"
          className="agents-files__filter-input"
          data-testid="agents-files-filter-input"
          aria-label={t('treeFilterAria')}
          placeholder={t('treeFilterPlaceholder')}
          value={filterQuery}
          onChange={(e) => setFilterQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (e.key === 'Escape' && filterQuery.length > 0) {
              e.preventDefault();
              e.stopPropagation();
              setFilterQuery('');
            }
          }}
        />
        {filterQuery.length > 0 ? (
          <Button
            variant="icon"
            size="sm"
            className="agents-files__filter-clear"
            data-testid="agents-files-filter-clear-btn"
            aria-label={t('treeFilterClear')}
            onClick={() => {
              setFilterQuery('');
              filterInputRef.current?.focus();
            }}
            icon={<BrulionIcon name="x" size={12} />}
          />
        ) : null}
      </div>

      <div className="agents-files__scroll">
        {!hasAnyNotes ? (
          <p className="agents-files__empty voice-meta" data-testid="agents-files-empty">
            {t('agentsFilesEmpty')}
          </p>
        ) : filtered.nodes.length === 0 ? (
          <p className="agents-files__empty voice-meta" data-testid="agents-files-filter-empty">
            {t('treeFilterEmpty')}
          </p>
        ) : (
          filtered.nodes.map((node) => renderFolderNode(node))
        )}
      </div>
    </div>
  );
}
