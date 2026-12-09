import { Edit2, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { Badge, Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { VaultPropertySummaryDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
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

export function PropertiesModal({ open, onClose }: PropertiesModalProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const openPage = useAppStore((s) => s.openPage);
  const activePage = useAppStore((s) => s.activePage);
  const tags = useAppStore((s) => s.tags);
  const tree = useAppStore((s) => s.tree);
  const setPageProperty = useAppStore((s) => s.setPageProperty);
  const deletePageProperty = useAppStore((s) => s.deletePageProperty);
  const savePageContent = useAppStore((s) => s.savePageContent);

  const [items, setItems] = useState<VaultPropertySummaryDto[]>([]);
  const [filter, setFilter] = useState('');
  const [renamingKey, setRenamingKey] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const [displayMode, setDisplayMode] = useState<'properties' | 'frontmatter'>('properties');

  const refresh = useCallback(async () => {
    if (!client) return;
    const res = await client.call('properties.list', {});
    setItems(res.properties);
  }, [client]);

  useEffect(() => {
    if (open) void refresh();
  }, [open, refresh]);

  const handleSetType = async (key: string, valueType: string) => {
    if (!client) return;
    const res = await client.call('properties.manage', { action: 'setType', key, valueType });
    setItems(res.properties);
  };

  const handleRename = async (key: string) => {
    if (!client || !renameDraft.trim() || renameDraft.trim() === key) {
      setRenamingKey(null);
      return;
    }
    const res = await client.call('properties.manage', {
      action: 'rename',
      key,
      newKey: renameDraft.trim(),
    });
    setItems(res.properties);
    setRenamingKey(null);
  };

  const handleDelete = async (key: string) => {
    if (!client) return;
    const res = await client.call('properties.manage', { action: 'delete', key });
    setItems(res.properties);
  };

  const visible = items.filter((it) =>
    filter.trim() ? it.key.toLowerCase().includes(filter.trim().toLowerCase()) : true,
  );
  const allVaultPages = tree?.folders.flatMap((f) => f.pages) ?? [];

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('propertiesViewTitle')}>
      <div className="obsidian-modal-stack" data-testid="properties-modal">
        {activePage ? (
          <div className="tp-header">
            <PropertiesFrontmatterToggle mode={displayMode} onChange={setDisplayMode} />
          </div>
        ) : null}

        {activePage && displayMode === 'frontmatter' ? (
          <FrontmatterEditor
            content={activePage.content}
            onApplyContent={async (nextContent) => {
              await savePageContent(activePage.id, nextContent, activePage.title);
              await refresh();
            }}
          />
        ) : activePage && activePage.properties.length > 0 ? (
          <div className="tp-list">
            {activePage.properties.map((prop) => (
              <TypedPropertyRow
                key={prop.key}
                property={prop}
                vaultTags={tags}
                vaultPages={allVaultPages}
                onSave={(k, val, kind) =>
                  setPageProperty(activePage.id, k, val, kind === 'text' ? undefined : kind)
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
                      type="text"
                      className="bases-input"
                      autoFocus
                      value={renameDraft}
                      onChange={(e) => setRenameDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') void handleRename(prop.key);
                        if (e.key === 'Escape') setRenamingKey(null);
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
