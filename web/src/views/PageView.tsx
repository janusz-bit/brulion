import { ArrowLeft, Check, Plus, Trash2 } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Button, Chip, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { MarginTick } from '@/rpc';
import { BlockItem } from '@/shell/BlockItem';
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
  const savePageContent = useAppStore((s) => s.savePageContent);
  const deletePage = useAppStore((s) => s.deletePage);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const openPage = useAppStore((s) => s.openPage);
  const navigate = useAppStore((s) => s.navigate);

  const [titleDraft, setTitleDraft] = useState(page?.title ?? '');
  const [sourceDraft, setSourceDraft] = useState(page?.content ?? '');
  const [newBlockText, setNewBlockText] = useState('');
  const [editorView, setEditorView] = useState<'outline' | 'source'>('outline');
  const [savedFlag, setSavedFlag] = useState(false);

  useEffect(() => {
    setTitleDraft(page?.title ?? '');
    setSourceDraft(page?.content ?? '');
    setSavedFlag(false);
  }, [page?.id, page?.title, page?.content]);

  if (!page) {
    return null;
  }

  const commitTitle = () => {
    const trimmed = titleDraft.trim();
    if (trimmed && trimmed !== page.title) {
      void renamePage(page.id, trimmed);
    }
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

        <div className="page-meta-row">
          <div className="page-props">
            {page.properties.map((prop) => (
              <Chip key={prop.key} kind="neutral">
                {prop.key}: {prop.value}
              </Chip>
            ))}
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

          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <SegmentedControl
              ariaLabel="Editor mode"
              value={editorView}
              onChange={setEditorView}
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
          <div className="block-list">
            {page.blocks.map((block) => (
              <BlockItem
                key={block.id}
                block={block}
                onToggleTask={(blockId) =>
                  void runEditorCommand(page.id, { type: 'toggleBlockTask', blockId })
                }
                onToggleFold={(blockId) =>
                  void runEditorCommand(page.id, { type: 'toggleBlockFold', blockId })
                }
                onOpenLink={openLinkedTitle}
                onClickTag={(tag) => void navigate({ destination: 'tags', tag })}
                onClickTick={handleTickClick}
              />
            ))}
          </div>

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
