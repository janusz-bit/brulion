import { Check, Copy, X } from 'lucide-react';
import { useMemo, useState, type FormEvent } from 'react';
import { Button, Chip, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { SavedTaskQuery, TasksListParams } from '@/rpc';

export interface TasksQueryDialogProps {
  open: boolean;
  queryText: string;
  existingQueries: SavedTaskQuery[];
  onClose: () => void;
  onSaveQuery: (name: string) => Promise<void>;
  onApplyExample: (patch: Partial<TasksListParams>) => void;
}

function tokenizeQuery(query: string): Array<{ raw: string; key: string; value: string }> {
  const matches = query.match(/"[^"]*"|\S+/g) ?? [];
  return matches.map((raw) => {
    const idx = raw.indexOf(':');
    if (idx > 0) {
      const key = raw.slice(0, idx);
      const val = raw.slice(idx + 1).replace(/^"|"$/g, '');
      return { raw, key, value: val };
    }
    return { raw, key: '', value: raw.replace(/^"|"$/g, '') };
  });
}

export function TasksQueryDialog({
  open,
  queryText,
  existingQueries,
  onClose,
  onSaveQuery,
  onApplyExample,
}: TasksQueryDialogProps) {
  const { t, language } = useI18n();
  const [copied, setCopied] = useState(false);
  const [saveName, setSaveName] = useState('');
  const [saveError, setSaveError] = useState('');
  const [saving, setSaving] = useState(false);

  const codeBlock = `\`\`\`query\n${queryText || 'type:tasks status:open'}\n\`\`\``;
  const tokens = useMemo(() => tokenizeQuery(queryText || 'type:tasks status:open'), [queryText]);

  const explainToken = (key: string, value: string): string => {
    const isPl = language === 'pl';
    const isDe = language === 'de';
    switch (key) {
      case 'type':
        return isPl
          ? 'tylko zadania (bez zwykłych bloków i stron)'
          : isDe
            ? 'nur Aufgaben (keine normalen Blöcke oder Seiten)'
            : 'only tasks (not plain blocks or pages)';
      case 'status':
        if (value === 'open')
          return isPl ? 'otwarte zadania' : isDe ? 'offene Aufgaben' : 'open tasks';
        if (value === 'todo') return t('tasksStatusTodo');
        if (value === 'doing') return t('tasksStatusDoing');
        if (value === 'deferred' || value === 'waiting') return t('tasksStatusWaiting');
        if (value === 'done') return t('tasksStatusDone');
        if (value === 'cancelled') return t('tasksStatusCancelled');
        return `status: ${value}`;
      case 'due':
        if (value === 'overdue') return t('tasksFilterOverdue');
        if (value === 'today') return t('tasksFilterToday');
        return `${t('tasksSortDue')}: ${value}`;
      case 'has':
        return value === 'reminder' ? t('tasksFilterReminder') : `${key}:${value}`;
      case 'priority':
        if (value === 'high') return `${t('tasksFilterPriority')}: ${t('tasksPriorityHigh')}`;
        if (value === 'medium') return `${t('tasksFilterPriority')}: ${t('tasksPriorityMedium')}`;
        if (value === 'low') return `${t('tasksFilterPriority')}: ${t('tasksPriorityLow')}`;
        return `${t('tasksFilterPriority')}: ${value}`;
      case 'tag':
        return `#${value}`;
      case 'page':
        return `${t('tasksFilterPage')}: "${value}"`;
      case 'group': {
        const groupLabel =
          value === 'page'
            ? t('tasksGroupPage')
            : value === 'priority'
              ? t('tasksGroupPriority')
              : value === 'tag'
                ? t('tasksGroupTag')
                : value === 'date'
                  ? t('tasksGroupDate')
                  : value;
        return `${t('tasksFilterGroupBy')}: ${groupLabel}`;
      }
      case 'sort': {
        const sortLabel =
          value === 'priority'
            ? t('tasksSortPriority')
            : value === 'page'
              ? t('tasksSortPage')
              : value === 'status'
                ? t('tasksSortStatus')
                : value === 'due'
                  ? t('tasksSortDue')
                  : value;
        return `${t('tasksFilterSortBy')}: ${sortLabel}`;
      }
      default:
        return isPl
          ? `zawierające „${value}”`
          : isDe
            ? `enthält „${value}”`
            : `matching "${value}"`;
    }
  };

  const examples: Array<{ label: string; patch: Partial<TasksListParams> }> = [
    { label: 'due:today priority:high', patch: { filter: 'today', priorities: ['high'] } },
    { label: 'due:overdue', patch: { filter: 'overdue', priorities: [], statuses: [] } },
    { label: 'status:doing', patch: { filter: 'all', statuses: ['doing'] } },
    { label: 'group:page sort:priority', patch: { groupBy: 'page', sortBy: 'priority' } },
  ];

  const handleCopy = async () => {
    try {
      await navigator.clipboard?.writeText(codeBlock);
    } catch {
      // Ignore clipboard failures in headless/JSDOM
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1500);
  };

  const handleSave = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = saveName.trim();
    if (!trimmed) {
      setSaveError(t('tasksQuerySaveNameRequired'));
      return;
    }
    if (existingQueries.some((q) => q.name.trim().toLowerCase() === trimmed.toLowerCase())) {
      setSaveError(t('tasksQuerySaveNameTaken'));
      return;
    }
    setSaveError('');
    setSaving(true);
    try {
      await onSaveQuery(trimmed);
      setSaveName('');
    } catch (err) {
      setSaveError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('tasksQueryTitle')} className="b-modal--tasks-query">
      <div className="tasks-dialog" data-testid="tasks-query-dialog">
        <div className="suite-modal__header">
          <h2 className="suite-modal__title">{t('tasksQueryTitle')}</h2>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={onClose}
          />
        </div>

        <div className="suite-modal__body">
          <div className="tasks-query__code-wrap">
            <pre className="tasks-query__code voice-meta" data-testid="tasks-query-code">
              {codeBlock}
            </pre>
            <Button
              variant="ghost"
              size="sm"
              className="tasks-query__copy"
              data-testid="tasks-query-copy-btn"
              icon={copied ? <Check size={14} /> : <Copy size={14} />}
              onClick={() => void handleCopy()}
            >
              <span aria-live="polite">{copied ? t('commonCopied') : t('tasksQueryCopy')}</span>
            </Button>
          </div>

          <div className="suite-form__row">
            <h3 className="suite-section-title">{t('tasksQueryExplainTitle')}</h3>
            {tokens.length <= 2 && queryText.trim() === 'type:tasks status:open' ? (
              <p className="suite-form__hint" data-testid="tasks-query-explain">
                {t('tasksQueryExplainAll')}
              </p>
            ) : (
              <dl className="tasks-query__explain" data-testid="tasks-query-explain">
                {tokens.map((tok, idx) => (
                  <div key={`${tok.raw}-${idx}`} style={{ display: 'contents' }}>
                    <dt className="tasks-query__token voice-meta">{tok.raw}</dt>
                    <dd className="tasks-query__meaning">{explainToken(tok.key, tok.value)}</dd>
                  </div>
                ))}
              </dl>
            )}
          </div>

          <form className="suite-form__row" onSubmit={(e) => void handleSave(e)}>
            <label className="suite-form__label" htmlFor="tasks-query-save-name">
              {t('tasksQuerySaveLabel')}
            </label>
            <div className="tasks-query__save">
              <input
                id="tasks-query-save-name"
                type="text"
                className="b-field"
                data-testid="tasks-query-save-input"
                value={saveName}
                onChange={(e) => {
                  setSaveName(e.target.value);
                  if (saveError) setSaveError('');
                }}
                placeholder={t('tasksQuerySaveLabel')}
              />
              <Button
                type="submit"
                variant="secondary"
                size="sm"
                loading={saving}
                data-testid="tasks-query-save-btn"
              >
                {t('commonSave')}
              </Button>
            </div>
            {saveError ? (
              <span className="suite-form__error" role="alert">
                {saveError}
              </span>
            ) : null}
          </form>

          <div className="suite-form__row">
            <span className="suite-form__label">{t('tasksQueryExamplesTitle')}</span>
            <div className="tasks-query__examples">
              {examples.map((ex, idx) => (
                <Chip
                  key={ex.label}
                  kind="neutral"
                  className="voice-meta"
                  data-testid={`tasks-query-example-${idx}`}
                  onClick={() => onApplyExample(ex.patch)}
                >
                  {ex.label}
                </Chip>
              ))}
            </div>
          </div>
        </div>

        <div className="suite-modal__footer">
          <Button variant="ghost" size="sm" data-testid="tasks-query-close" onClick={onClose}>
            {t('close')}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
