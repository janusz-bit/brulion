import { FilePlus2, FileText, X } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Button, EmptyState, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { useSaveMadeFrom } from './PropertiesModal';

function splitFrontmatter(markdown: string): { frontmatter: string | null; body: string } {
  const normalized = markdown.replaceAll('\r\n', '\n');
  const match = normalized.match(/^---\n([\s\S]*?)\n---(?:\n|$)/);
  if (!match) {
    return { frontmatter: null, body: normalized };
  }
  return {
    frontmatter: match[1] ?? '',
    body: normalized.slice(match[0].length),
  };
}

function parseTopLevelYamlBlocks(yaml: string): Array<{ key: string | null; raw: string }> {
  const blocks: Array<{ key: string | null; raw: string }> = [];
  const lines = yaml.split('\n');
  for (const line of lines) {
    const isTopLevel = line.length > 0 && !/^\s/.test(line);
    if (isTopLevel) {
      const m = line.match(/^([^:#]+?)\s*:/);
      blocks.push({
        key: m ? m[1]!.trim().replace(/^['"]|['"]$/g, '').toLowerCase() : null,
        raw: line,
      });
    } else if (blocks.length > 0) {
      blocks[blocks.length - 1]!.raw += `\n${line}`;
    } else if (line.trim()) {
      blocks.push({ key: null, raw: line });
    }
  }
  return blocks;
}

export function mergeTemplateIntoContent(existingContent: string, expandedTemplate: string): string {
  const existingTrimmed = existingContent.trim();
  if (!existingTrimmed) {
    return expandedTemplate;
  }
  const existing = splitFrontmatter(existingContent);
  const template = splitFrontmatter(expandedTemplate);

  let mergedFrontmatter = existing.frontmatter;
  if (template.frontmatter !== null) {
    if (existing.frontmatter !== null) {
      const existingBlocks = parseTopLevelYamlBlocks(existing.frontmatter);
      const existingKeys = new Set(
        existingBlocks.map((b) => b.key).filter((k): k is string => Boolean(k)),
      );
      const additions = parseTopLevelYamlBlocks(template.frontmatter).filter(
        (b) => !b.key || !existingKeys.has(b.key),
      );
      mergedFrontmatter =
        additions.length > 0
          ? `${existing.frontmatter.trimEnd()}\n${additions.map((b) => b.raw).join('\n')}`
          : existing.frontmatter;
    } else {
      mergedFrontmatter = template.frontmatter;
    }
  }

  const existingBody = existing.body.trimEnd();
  const templateBody = template.body.replace(/^\n+/, '');
  const combinedBody =
    existingBody && templateBody
      ? `${existingBody}\n\n${templateBody}`
      : existingBody || templateBody;

  if (mergedFrontmatter !== null) {
    const cleanFm = mergedFrontmatter.trim();
    if (!cleanFm) return combinedBody;
    return combinedBody ? `---\n${cleanFm}\n---\n\n${combinedBody}` : `---\n${cleanFm}\n---`;
  }
  return combinedBody;
}

export function TemplatePickerModal() {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const open = useAppStore((s) => s.templatePickerOpen);
  const templates = useAppStore((s) => s.templates);
  // Nothing is added to a locked note: its text is not here to put the template to.
  const activePage = useAppStore((s) =>
    s.activePage?.encrypted && !s.activePage.unlocked ? null : s.activePage,
  );
  const setOpen = useAppStore((s) => s.setTemplatePickerOpen);
  const loadTemplates = useAppStore((s) => s.loadTemplates);
  const createPageFromTemplate = useAppStore((s) => s.createPageFromTemplate);
  const saveMadeFrom = useSaveMadeFrom();
  const pushToast = useAppStore((s) => s.pushToast);

  const [selectedPath, setSelectedPath] = useState<string>('');
  const [title, setTitle] = useState('');
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    if (!open) return;
    setTitle('');
    void loadTemplates().catch((err) => {
      pushToast({
        id: `tpl-load-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    });
  }, [open, loadTemplates, pushToast]);

  useEffect(() => {
    if (templates.length > 0 && !templates.some((tpl) => tpl.path === selectedPath)) {
      setSelectedPath(templates[0]!.path);
    }
  }, [templates, selectedPath]);

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = title.trim();
    if (!selectedPath || !trimmed) return;
    setSubmitting(true);
    try {
      await createPageFromTemplate(selectedPath, trimmed);
      setTitle('');
    } catch (err) {
      pushToast({
        id: `tpl-create-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleInsertIntoCurrent = async () => {
    if (!client || !selectedPath || !activePage) return;
    setSubmitting(true);
    try {
      const res = await client.call('templates.insert', {
        templatePath: selectedPath,
        pageId: activePage.id,
        title: title.trim() || activePage.title,
      });
      const nextContent = mergeTemplateIntoContent(activePage.content, res.expanded);
      await saveMadeFrom(activePage.id, nextContent, activePage.content);
      setOpen(false);
    } catch (err) {
      pushToast({ id: `tpl-err-${Date.now()}`, message: String(err), tone: 'danger' });
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('lifecycleTemplatesPickerTitle')}
      className="lifecycle-modal"
    >
      <div className="lifecycle-modal__header" data-testid="template-picker-modal">
        <div className="lifecycle-modal__heading">
          <FilePlus2 size={18} aria-hidden="true" />
          <h2>{t('lifecycleTemplatesPickerTitle')}</h2>
        </div>
        <Button
          variant="icon"
          aria-label={t('close')}
          onClick={() => setOpen(false)}
          icon={<X size={16} />}
        />
      </div>

      <div className="lifecycle-modal__body">
        {templates.length === 0 ? (
          <EmptyState message={t('lifecycleTemplatesEmpty')} />
        ) : (
          <form className="template-picker-form" onSubmit={(e) => void handleSubmit(e)}>
            <div className="template-picker-list" role="listbox" aria-label={t('folderTemplates')}>
              {templates.map((tpl) => {
                const active = tpl.path === selectedPath;
                return (
                  <button
                    key={tpl.path}
                    type="button"
                    role="option"
                    aria-selected={active}
                    className={`template-card ${active ? 'template-card--active' : ''}`.trim()}
                    data-testid={`template-option-${tpl.name}`}
                    onClick={() => setSelectedPath(tpl.path)}
                  >
                    <span className="template-card__head">
                      <FileText size={15} aria-hidden="true" />
                      <strong>{tpl.name}</strong>
                    </span>
                    {tpl.preview ? (
                      <span className="template-card__preview">{tpl.preview}</span>
                    ) : null}
                  </button>
                );
              })}
            </div>

            <div className="template-picker-input">
              <label htmlFor="template-page-title" className="template-picker-label">
                {t('lifecycleTemplatesTitleLabel')}
              </label>
              <input
                id="template-page-title"
                type="text"
                className="b-field"
                data-testid="template-title-input"
                placeholder={t('lifecycleTemplatesTitlePlaceholder')}
                value={title}
                onChange={(e) => setTitle(e.target.value)}
              />
            </div>

            <div className="template-picker-footer">
              <Button type="button" variant="ghost" onClick={() => setOpen(false)}>
                {t('close')}
              </Button>
              {activePage ? (
                <Button
                  type="button"
                  variant="secondary"
                  disabled={submitting || !selectedPath}
                  data-testid="template-insert-current-btn"
                  onClick={() => void handleInsertIntoCurrent()}
                >
                  {t('add')}
                </Button>
              ) : null}
              <Button
                type="submit"
                variant="primary"
                disabled={submitting || !selectedPath || !title.trim()}
                data-testid="template-create-submit-btn"
              >
                {t('lifecycleTemplatesCreateButton')}
              </Button>
            </div>
          </form>
        )}
      </div>
    </Modal>
  );
}
