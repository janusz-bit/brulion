import { ArrowLeft, Check, Plus, Redo2, Star, Trash2, Undo2, X } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { MarginTick } from '@/rpc';
import { BlockOutliner } from '@/shell/BlockOutliner';
import { foldText } from '@/shell/fuzzy';
import { useAppStore } from '@/store/appStore';

export interface PageViewProps {
  compact?: boolean;
  focusMode?: boolean;
}

export function PageView({ compact = false, focusMode = false }: PageViewProps) {
  const { t } = useI18n();
  const page = useAppStore((s) => s.activePage);
  const tree = useAppStore((s) => s.tree);
  const navigationOrigin = useAppStore((s) => s.navigationOrigin);
  const renamePage = useAppStore((s) => s.renamePage);
  const togglePageFavorite = useAppStore((s) => s.togglePageFavorite);
  const setPageProperty = useAppStore((s) => s.setPageProperty);
  const deletePageProperty = useAppStore((s) => s.deletePageProperty);
  const savePageContent = useAppStore((s) => s.savePageContent);
  const deletePage = useAppStore((s) => s.deletePage);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);

  const [titleDraft, setTitleDraft] = useState(page?.title ?? '');
  const [sourceDraft, setSourceDraft] = useState(page?.content ?? '');
  const [newBlockText, setNewBlockText] = useState('');
  const [editorView, setEditorView] = useState<'outline' | 'source'>(
    page?.mode === 'document' ? 'source' : 'outline',
  );
  const [savedFlag, setSavedFlag] = useState(false);

  // Inline property editor state
  const [addingProp, setAddingProp] = useState(false);
  const [editingPropKey, setEditingPropKey] = useState<string | null>(null);
  const [propKeyDraft, setPropKeyDraft] = useState('');
  const [propValueDraft, setPropValueDraft] = useState('');

  useEffect(() => {
    setTitleDraft(page?.title ?? '');
    setSourceDraft(page?.content ?? '');
    setSavedFlag(false);
  }, [page?.id, page?.title, page?.content]);

  useEffect(() => {
    setEditorView('outline');
    setAddingProp(false);
    setEditingPropKey(null);
    setPropKeyDraft('');
    setPropValueDraft('');
  }, [page?.id]);

  if (!page) {
    return null;
  }

  const commitTitle = () => {
    const trimmed = titleDraft.trim();
    if (trimmed && trimmed !== page.title) {
      void renamePage(page.id, trimmed);
    }
  };

  const handleModeChange = (next: 'outline' | 'source') => {
    setEditorView(next);
    void runEditorCommand(page.id, {
      type: 'setMode',
      mode: next === 'outline' ? 'outline' : 'document',
    });
  };

  const handleSaveSource = async () => {
    await savePageContent(page.id, sourceDraft, titleDraft);
    setSavedFlag(true);
  };

  const handleAddBlock = async (event: FormEvent) => {
    event.preventDefault();
    if (!newBlockText.trim()) return;
    await runEditorCommand(page.id, { type: 'appendBlock', text: newBlockText });
    setNewBlockText('');
  };

  const handleSaveProperty = async (event: FormEvent) => {
    event.preventDefault();
    const key = (editingPropKey ?? propKeyDraft).trim();
    const value = propValueDraft.trim();
    if (!key) return;
    await setPageProperty(page.id, key, value);
    setAddingProp(false);
    setEditingPropKey(null);
    setPropKeyDraft('');
    setPropValueDraft('');
  };

  const startEditProperty = (key: string, value: string) => {
    setAddingProp(false);
    setEditingPropKey(key);
    setPropKeyDraft(key);
    setPropValueDraft(value);
  };

  const openLinkedTitle = (title: string) => {
    const allPages = tree?.folders.flatMap((f) => f.pages) ?? [];
    const target = allPages.find((p) => foldText(p.title) === foldText(title));
    if (target) {
      void openPage(target.id, {
        title: page.title,
        target: { destination: 'page', pageId: page.id },
      });
    }
  };

  const handleTickClick = (tick: MarginTick) => {
    if (tick.kind === 'overdue') void navigate({ destination: 'tasks' });
    else if (tick.kind === 'reminder') void navigate({ destination: 'calendar' });
    else if (tick.kind === 'agent') void navigate({ destination: 'agents', threadId: tick.targetId });
  };

  const canvasClass = [
    'note-canvas',
    compact ? 'note-canvas--mobile' : '',
    focusMode ? 'note-canvas--focus' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <article className={canvasClass} data-testid="page-view">
      <div className="page-header">
        {navigationOrigin ? (
          <div style={{ marginBottom: 8 }}>
            <Button
              variant="ghost"
              size="sm"
              icon={<ArrowLeft size={14} />}
              onClick={() => void navigate(navigationOrigin.target)}
            >
              {t('fromOrigin', { title: navigationOrigin.title })}
            </Button>
          </div>
        ) : null}

        <div className="page-title-row">
          <input
            type="text"
            className="page-title-input"
            aria-label={t('pageTitleAria')}
            value={titleDraft}
            onChange={(e) => setTitleDraft(e.target.value)}
            onBlur={commitTitle}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.currentTarget.blur();
              }
            }}
          />
          <Button
            variant="icon"
            aria-pressed={page.favorite}
            aria-label={page.favorite ? t('unfavoritePage') : t('favoritePage')}
            title={page.favorite ? t('unfavoritePage') : t('favoritePage')}
            onClick={() => void togglePageFavorite(page.id)}
            icon={<Star size={18} fill={page.favorite ? 'currentColor' : 'none'} />}
          />
        </div>

        <div className="page-meta-row">
          <div className="page-props" data-testid="page-properties">
            {page.properties.map((prop) =>
              editingPropKey === prop.key ? (
                <form
                  key={prop.key}
                  className="prop-inline-form"
                  onSubmit={(e) => void handleSaveProperty(e)}
                >
                  <span className="prop-inline-form__key">{prop.key}:</span>
                  <input
                    type="text"
                    className="prop-inline-input"
                    aria-label={t('propertyValuePlaceholder')}
                    value={propValueDraft}
                    autoFocus
                    onChange={(e) => setPropValueDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Escape') {
                        setEditingPropKey(null);
                      }
                    }}
                  />
                  <Button type="submit" variant="secondary" size="sm">
                    {t('propertySave')}
                  </Button>
                </form>
              ) : (
                <span key={prop.key} className="prop-pill">
                  <button
                    type="button"
                    className="prop-pill__edit"
                    aria-label={t('propertyEditAria', { key: prop.key })}
                    onClick={() => startEditProperty(prop.key, prop.value)}
                  >
                    <span className="prop-pill__key">{prop.key}:</span>{' '}
                    <span>{prop.value}</span>
                  </button>
                  <button
                    type="button"
                    className="prop-pill__del"
                    aria-label={t('propertyDeleteAria', { key: prop.key })}
                    onClick={() => void deletePageProperty(page.id, prop.key)}
                  >
                    <X size={12} />
                  </button>
                </span>
              ),
            )}

            {addingProp ? (
              <form
                className="prop-inline-form"
                data-testid="property-add-form"
                onSubmit={(e) => void handleSaveProperty(e)}
              >
                <input
                  type="text"
                  className="prop-inline-input"
                  placeholder={t('propertyKeyPlaceholder')}
                  aria-label={t('propertyKeyPlaceholder')}
                  value={propKeyDraft}
                  autoFocus
                  onChange={(e) => setPropKeyDraft(e.target.value)}
                />
                <input
                  type="text"
                  className="prop-inline-input"
                  placeholder={t('propertyValuePlaceholder')}
                  aria-label={t('propertyValuePlaceholder')}
                  value={propValueDraft}
                  onChange={(e) => setPropValueDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Escape') {
                      setAddingProp(false);
                    }
                  }}
                />
                <Button type="submit" variant="secondary" size="sm">
                  {t('propertySave')}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={t('close')}
                  onClick={() => setAddingProp(false)}
                  icon={<X size={13} />}
                />
              </form>
            ) : (
              <Button
                variant="ghost"
                size="sm"
                icon={<Plus size={13} />}
                onClick={() => {
                  setEditingPropKey(null);
                  setPropKeyDraft('');
                  setPropValueDraft('');
                  setAddingProp(true);
                }}
              >
                {t('propertyAdd')}
              </Button>
            )}

            {page.tags.map((tag) => (
              <Chip
                key={tag}
                kind="tag"
                onClick={() => void navigate({ destination: 'tags', tag })}
              >
                #{tag}
              </Chip>
            ))}
          </div>

          <div className="page-toolbar">
            {editorView === 'outline' ? (
              <div className="page-toolbar__history">
                <Button
                  variant="icon"
                  aria-label={t('editorUndo')}
                  title={`${t('editorUndo')} (Ctrl+Z)`}
                  onClick={() => void runEditorCommand(page.id, { type: 'undo' })}
                  icon={<Undo2 size={15} />}
                />
                <Button
                  variant="icon"
                  aria-label={t('editorRedo')}
                  title={`${t('editorRedo')} (Ctrl+Shift+Z)`}
                  onClick={() => void runEditorCommand(page.id, { type: 'redo' })}
                  icon={<Redo2 size={15} />}
                />
              </div>
            ) : null}

            <SegmentedControl
              ariaLabel="Editor mode"
              value={editorView}
              onChange={handleModeChange}
              options={[
                { value: 'outline', label: t('modeOutline') },
                { value: 'source', label: t('modeSource') },
              ]}
            />
            <Button
              variant="danger"
              size="sm"
              icon={<Trash2 size={14} />}
              onClick={() => void deletePage(page.id)}
            >
              {t('deletePage')}
            </Button>
          </div>
        </div>
      </div>

      {editorView === 'outline' ? (
        <>
          <BlockOutliner
            pageId={page.id}
            pageTitle={page.title}
            blocks={page.blocks}
            onOpenLink={openLinkedTitle}
            onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
            onClickTick={handleTickClick}
          />

          <form className="quick-capture" onSubmit={(e) => void handleAddBlock(e)}>
            <input
              type="text"
              className="b-field"
              placeholder={t('addBlockPlaceholder')}
              aria-label={t('addBlockPlaceholder')}
              value={newBlockText}
              onChange={(e) => setNewBlockText(e.target.value)}
            />
            <Button type="submit" variant="primary" icon={<Plus size={15} />}>
              {t('quickCaptureButton')}
            </Button>
          </form>
        </>
      ) : (
        <div
          style={{
            paddingLeft: compact || focusMode ? 0 : 72,
            display: 'flex',
            flexDirection: 'column',
            gap: 10,
          }}
        >
          <textarea
            className="page-source-editor"
            aria-label={t('pageSourceAria')}
            value={sourceDraft}
            onChange={(e) => {
              setSourceDraft(e.target.value);
              setSavedFlag(false);
            }}
          />
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <Button variant="primary" onClick={() => void handleSaveSource()}>
              {t('saveSource')}
            </Button>
            {savedFlag ? (
              <span
                style={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 5,
                  color: 'var(--brulion-done)',
                  fontSize: 13,
                }}
              >
                <Check size={14} />
                {t('savedLabel')}
              </span>
            ) : null}
          </div>
        </div>
      )}
    </article>
  );
}
