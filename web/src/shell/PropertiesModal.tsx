import { Edit2, ListFilter, Trash2, X } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Badge, Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { rpcConflictOf, type PageDetail, type VaultPropertySummaryDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { mergeSourceDraft } from '@/views/PageView';
import {
  FrontmatterEditor,
  PropertiesFrontmatterToggle,
  TypedPropertyRow,
} from './TypedPropertyRow';

const PROPERTY_TYPES = ['text', 'number', 'checkbox', 'date', 'datetime', 'list', 'tags', 'aliases'] as const;

export interface PropertiesModalProps {
  open: boolean;
  onClose: () => void;
}

/**
 * Saves a note's whole text that was made from `base`, the text this window shows of it (new front
 * matter, a dictated line, a template); a note changed meanwhile keeps both changes. The base also
 * tells a note that is locked, whose text this window does not have, from an empty one; and the
 * note's notebook, one of the same name in another that was opened meanwhile (`other_vault`).
 */
export function useSaveMadeFrom(): (
  note: Pick<PageDetail, 'id' | 'vaultPath'>,
  next: string,
  base: string,
) => Promise<void> {
  const { t } = useI18n();
  const savePageContent = useAppStore((s) => s.savePageContent);
  const pushToast = useAppStore((s) => s.pushToast);
  return async ({ id: pageId, vaultPath }, next, base) => {
    try {
      await savePageContent(pageId, next, undefined, { baseContent: base, vaultPath });
    } catch (err) {
      const conflict = rpcConflictOf(err);
      if (!conflict) throw err;
      const merged = mergeSourceDraft(base, next, conflict.currentContent);
      // The note has all of it already: there is nothing to write and nothing to say.
      const lines = (text: string) => text.replaceAll('\r\n', '\n');
      if (lines(merged.text) === lines(conflict.currentContent)) return;
      await savePageContent(pageId, merged.text, undefined, {
        baseContent: conflict.currentContent,
        vaultPath,
      });
      pushToast({
        id: 'source-draft-merged',
        message: t(merged.keptBoth ? 'sourceDraftKeptBesideToast' : 'sourceDraftMergedToast'),
        tone: merged.keptBoth ? 'warning' : undefined,
        durationMs: merged.keptBoth ? 0 : undefined,
      });
    }
  };
}

export function PropertiesModal({ open, onClose }: PropertiesModalProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const openPage = useAppStore((s) => s.openPage);
  // A locked note shows nothing of its front matter, and the editors go with what is typed in them.
  const activePage = useAppStore((s) =>
    s.activePage?.encrypted && !s.activePage.unlocked ? null : s.activePage,
  );
  const tags = useAppStore((s) => s.tags);
  const tree = useAppStore((s) => s.tree);
  const setPageProperty = useAppStore((s) => s.setPageProperty);
  const deletePageProperty = useAppStore((s) => s.deletePageProperty);
  const saveMadeFrom = useSaveMadeFrom();
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);

  const [items, setItems] = useState<VaultPropertySummaryDto[]>([]);
  const [filter, setFilter] = useState('');
  const [renamingKey, setRenamingKey] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const renameInputRef = useRef<HTMLInputElement | null>(null);
  const [displayMode, setDisplayMode] = useState<'properties' | 'frontmatter'>('properties');

  useEffect(() => {
    if (renamingKey) renameInputRef.current?.focus();
  }, [renamingKey]);

  const refresh = useCallback(async () => {
    if (!client) return;
    try {
      const res = await client.call('properties.list', {});
      setItems(res.properties);
    } catch (err) {
      pushToast({
        id: `props-list-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  }, [client, pushToast]);

  useEffect(() => {
    if (open) void refresh();
  }, [open, refresh]);

  const handleSetType = async (key: string, valueType: string) => {
    if (!client) return;
    try {
      const res = await client.call('properties.manage', { action: 'setType', key, valueType });
      setItems(res.properties);
    } catch (err) {
      pushToast({
        id: `props-type-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleRename = async (key: string) => {
    if (!client || !renameDraft.trim() || renameDraft.trim() === key) {
      setRenamingKey(null);
      return;
    }
    try {
      const res = await client.call('properties.manage', {
        action: 'rename',
        key,
        newKey: renameDraft.trim(),
      });
      setItems(res.properties);
      setRenamingKey(null);
      await refreshCoreData();
    } catch (err) {
      pushToast({
        id: `props-rename-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleDelete = async (key: string) => {
    if (!client) return;
    try {
      const res = await client.call('properties.manage', { action: 'delete', key });
      setItems(res.properties);
      await refreshCoreData();
    } catch (err) {
      pushToast({
        id: `props-delete-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const visible = items.filter((it) =>
    filter.trim() ? it.key.toLowerCase().includes(filter.trim().toLowerCase()) : true,
  );
  const allVaultPages = tree?.folders.flatMap((f) => f.pages) ?? [];

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('propertiesViewTitle')}>
      <div className="applock-modal obsidian-modal-stack" data-testid="properties-modal">
        <div className="applock-modal__header">
          <div className="applock-modal__heading">
            <ListFilter size={18} aria-hidden="true" />
            <h2 className="applock-modal__title">{t('propertiesViewTitle')}</h2>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={onClose}
          />
        </div>

        {activePage ? (
          <div className="tp-header">
            <PropertiesFrontmatterToggle mode={displayMode} onChange={setDisplayMode} />
          </div>
        ) : null}

        {activePage && displayMode === 'frontmatter' ? (
          <FrontmatterEditor
            key={activePage.id}
            pageId={activePage.id}
            content={activePage.content}
            onApplyContent={async (nextContent, baseContent) => {
              await saveMadeFrom(activePage, nextContent, baseContent);
              await refresh();
            }}
          />
        ) : activePage && activePage.properties.length > 0 ? (
          <div className="tp-list">
            {activePage.properties.map((prop) => (
              <TypedPropertyRow
                key={`${activePage.id}:${prop.key}`}
                property={prop}
                pageId={activePage.id}
                vaultTags={tags}
                vaultPages={allVaultPages}
                onSave={(k, val, kind, baseValue) =>
                  setPageProperty(activePage.id, k, val, kind, { baseValue })
                }
                onDelete={(k) => deletePageProperty(activePage.id, k)}
              />
            ))}
          </div>
        ) : null}

        <input
          type="search"
          className="bases-input"
          placeholder={t('propertyKeyPlaceholder')}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        <div className="obsidian-modal-list">
          {visible.map((prop) => (
            <div key={prop.key} className="obsidian-modal-row">
              <div className="obsidian-modal-row__main">
                {renamingKey === prop.key ? (
                  <div className="obsidian-inline-row">
                    <input
                      ref={renameInputRef}
                      type="text"
                      className="bases-input"
                      value={renameDraft}
                      onChange={(e) => setRenameDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') void handleRename(prop.key);
                        if (e.key === 'Escape') {
                          e.preventDefault();
                          setRenamingKey(null);
                        }
                      }}
                    />
                    <Button variant="primary" size="sm" onClick={() => void handleRename(prop.key)}>
                      {t('save')}
                    </Button>
                  </div>
                ) : (
                  <span className="obsidian-modal-row__title">{prop.key}</span>
                )}
                <Badge>{prop.count}</Badge>
                {prop.pageIds[0] ? (
                  <button
                    type="button"
                    className="base-list__link voice-meta"
                    onClick={() => {
                      void openPage(prop.pageIds[0]!);
                      onClose();
                    }}
                  >
                    {prop.pageIds[0]}
                  </button>
                ) : null}
              </div>
              <div className="obsidian-modal-row__actions">
                <select
                  className="bases-select"
                  aria-label={`${t('propertiesTypeLabel')}: ${prop.key}`}
                  value={prop.valueType}
                  onChange={(e) => void handleSetType(prop.key, e.target.value)}
                >
                  {PROPERTY_TYPES.map((pt) => (
                    <option key={pt} value={pt}>
                      {pt}
                    </option>
                  ))}
                </select>
                <Button
                  variant="icon"
                  aria-label={t('propertiesRenameBtn')}
                  icon={<Edit2 size={13} />}
                  onClick={() => {
                    setRenamingKey(prop.key);
                    setRenameDraft(prop.key);
                  }}
                />
                <Button
                  variant="icon"
                  aria-label={t('delete')}
                  icon={<Trash2 size={13} />}
                  onClick={() => void handleDelete(prop.key)}
                />
              </div>
            </div>
          ))}
        </div>
      </div>
    </Modal>
  );
}
