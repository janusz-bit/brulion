import {
  Calendar,
  Check,
  CheckSquare,
  Clock,
  Hash,
  Link2,
  List,
  Tag,
  Type,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { PageProperty, TagEntry, TreePageRef } from '@/rpc';

export type TypedPropKind =
  | 'text'
  | 'number'
  | 'checkbox'
  | 'date'
  | 'datetime'
  | 'tags'
  | 'list'
  | 'links'
  | 'aliases';

export const TYPED_PROP_KINDS: readonly TypedPropKind[] = [
  'text',
  'number',
  'checkbox',
  'date',
  'datetime',
  'tags',
  'list',
  'links',
  'aliases',
] as const;

export function normalizePropKind(raw?: string, key?: string): TypedPropKind {
  const lower = (raw ?? '').trim().toLowerCase();
  if (
    lower === 'text' ||
    lower === 'number' ||
    lower === 'checkbox' ||
    lower === 'date' ||
    lower === 'datetime' ||
    lower === 'tags' ||
    lower === 'list' ||
    lower === 'links' ||
    lower === 'aliases'
  ) {
    return lower;
  }
  const k = (key ?? '').trim().toLowerCase();
  if (k === 'tags' || k === 'tag') return 'tags';
  if (k === 'aliases' || k === 'alias') return 'aliases';
  if (k === 'date' || k === 'due' || k === 'created' || k === 'updated') return 'date';
  return 'text';
}

function parseChipItems(raw: string): string[] {
  const trimmed = raw.trim();
  if (!trimmed) return [];
  const inner =
    trimmed.startsWith('[') && trimmed.endsWith(']') ? trimmed.slice(1, -1) : trimmed;
  return inner
    .split(',')
    .map((part) => part.trim().replace(/^["']|["']$/g, ''))
    .filter(Boolean);
}

function serializeChipItems(items: string[]): string {
  return items.join(', ');
}

function renderKindIcon(kind: TypedPropKind) {
  switch (kind) {
    case 'number':
      return <Hash size={13} aria-hidden="true" />;
    case 'checkbox':
      return <CheckSquare size={13} aria-hidden="true" />;
    case 'date':
      return <Calendar size={13} aria-hidden="true" />;
    case 'datetime':
      return <Clock size={13} aria-hidden="true" />;
    case 'tags':
      return <Tag size={13} aria-hidden="true" />;
    case 'links':
      return <Link2 size={13} aria-hidden="true" />;
    case 'list':
    case 'aliases':
      return <List size={13} aria-hidden="true" />;
    default:
      return <Type size={13} aria-hidden="true" />;
  }
}

export interface TypedPropertyRowProps {
  property: PageProperty;
  readOnly?: boolean;
  vaultTags?: TagEntry[];
  vaultPages?: TreePageRef[];
  onSave: (key: string, value: string, valueType: TypedPropKind) => void | Promise<void>;
  onRenameKey?: (oldKey: string, newKey: string, value: string, valueType: TypedPropKind) => void | Promise<void>;
  onDelete: (key: string) => void | Promise<void>;
  onOpenLink?: (title: string) => void;
}

export function TypedPropertyRow({
  property,
  readOnly = false,
  vaultTags = [],
  vaultPages = [],
  onSave,
  onRenameKey,
  onDelete,
  onOpenLink,
}: TypedPropertyRowProps) {
  const { t } = useI18n();
  const kind = normalizePropKind(property.valueType, property.key);
  const [draft, setDraft] = useState(property.value);
  const [error, setError] = useState<string | null>(null);
  const [typeMenuOpen, setTypeMenuOpen] = useState(false);
  const [editingScalar, setEditingScalar] = useState(false);
  const [renamingKey, setRenamingKey] = useState(false);
  const [keyDraft, setKeyDraft] = useState(property.key);

  // Chip list state for tags / list / links / aliases
  const [chipInput, setChipInput] = useState('');
  const [suggestOpen, setSuggestOpen] = useState(false);
  const [suggestIdx, setSuggestIdx] = useState(0);
  const [focusedChipIdx, setFocusedChipIdx] = useState<number | null>(null);
  const rowRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setDraft(property.value);
    setKeyDraft(property.key);
    setError(null);
  }, [property.key, property.value, property.valueType]);

  useEffect(() => {
    if (!typeMenuOpen && !suggestOpen) return;
    const onDocDown = (ev: MouseEvent) => {
      if (rowRef.current && !rowRef.current.contains(ev.target as Node)) {
        setTypeMenuOpen(false);
        setSuggestOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocDown);
    return () => document.removeEventListener('mousedown', onDocDown);
  }, [typeMenuOpen, suggestOpen]);

  const kindLabel = (k: TypedPropKind): string => {
    switch (k) {
      case 'number':
        return t('typedPropTypeNumber');
      case 'checkbox':
        return t('typedPropTypeCheckbox');
      case 'date':
        return t('typedPropTypeDate');
      case 'datetime':
        return t('typedPropTypeDatetime');
      case 'tags':
        return t('typedPropTypeTags');
      case 'list':
        return t('typedPropTypeList');
      case 'links':
        return t('typedPropTypeLinks');
      case 'aliases':
        return t('typedPropTypeAliases');
      default:
        return t('typedPropTypeText');
    }
  };

  const chipItems = useMemo(() => parseChipItems(draft), [draft]);

  const suggestions = useMemo(() => {
    if (kind !== 'tags' && kind !== 'links') return [];
    const q = chipInput.trim().toLowerCase();
    const existing = new Set(chipItems.map((c) => c.toLowerCase()));
    const pool =
      kind === 'tags'
        ? vaultTags.map((tg) => tg.name)
        : vaultPages.map((pg) => pg.title);
    const filtered = pool
      .filter((item) => !existing.has(item.toLowerCase()))
      .filter((item) => (!q ? true : item.toLowerCase().includes(q)))
      .slice(0, 8);
    if (q && !filtered.some((f) => f.toLowerCase() === q)) {
      return [...filtered, `__create__:${chipInput.trim()}`];
    }
    return filtered;
  }, [kind, chipInput, chipItems, vaultTags, vaultPages]);

  const commitScalar = (nextVal: string) => {
    if (readOnly) return;
    if (kind === 'number') {
      const cleaned = nextVal.trim().replace(',', '.');
      if (cleaned !== '' && !Number.isFinite(Number(cleaned))) {
        setError(t('typedPropInvalidNumber'));
        return;
      }
      setError(null);
      setEditingScalar(false);
      if (cleaned !== property.value) {
        void onSave(property.key, cleaned, kind);
      }
      return;
    }
    if (kind === 'date' && nextVal.trim() !== '' && !/^\d{4}-\d{2}-\d{2}$/.test(nextVal.trim())) {
      setError(t('typedPropInvalidDate'));
      return;
    }
    setError(null);
    setEditingScalar(false);
    if (nextVal !== property.value) {
      void onSave(property.key, nextVal, kind);
    }
  };

  const addChip = (rawItem: string) => {
    const clean = rawItem.replace(/^__create__:/, '').trim();
    if (!clean) return;
    const formatted = kind === 'links' && !clean.startsWith('[[') ? `[[${clean}]]` : clean;
    if (chipItems.some((c) => c.toLowerCase() === formatted.toLowerCase())) {
      setChipInput('');
      setSuggestOpen(false);
      return;
    }
    const next = [...chipItems, formatted];
    const serialized = serializeChipItems(next);
    setDraft(serialized);
    setChipInput('');
    setSuggestOpen(false);
    setFocusedChipIdx(null);
    void onSave(property.key, serialized, kind);
  };

  const removeChip = (idx: number) => {
    const next = chipItems.filter((_, i) => i !== idx);
    const serialized = serializeChipItems(next);
    setDraft(serialized);
    setFocusedChipIdx(null);
    void onSave(property.key, serialized, kind);
  };

  const commitRenameKey = () => {
    setRenamingKey(false);
    const trimmed = keyDraft.trim();
    if (!trimmed || trimmed === property.key) {
      setKeyDraft(property.key);
      return;
    }
    if (onRenameKey) {
      void onRenameKey(property.key, trimmed, draft, kind);
    }
  };

  const isChipKind =
    kind === 'tags' || kind === 'list' || kind === 'links' || kind === 'aliases';

  const handleChipInputKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    // An IME composition owns its keys: Enter or a comma confirms the composed text and Escape
    // cancels it (Chromium: `isComposing`; WebKit fires the confirming key with `keyCode` 229).
    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
    if (suggestOpen && suggestions.length > 0) {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setSuggestIdx((i) => (i + 1) % suggestions.length);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        setSuggestIdx((i) => (i - 1 + suggestions.length) % suggestions.length);
        return;
      }
      if (e.key === 'Enter') {
        e.preventDefault();
        const chosen = suggestions[suggestIdx];
        if (chosen) addChip(chosen);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        setSuggestOpen(false);
        return;
      }
    }

    if (e.key === 'Enter' || e.key === ',') {
      if (chipInput.trim()) {
        e.preventDefault();
        addChip(chipInput);
      }
      return;
    }
    if (e.key === 'Backspace' && chipInput === '' && chipItems.length > 0) {
      e.preventDefault();
      if (focusedChipIdx === chipItems.length - 1) {
        removeChip(chipItems.length - 1);
      } else {
        setFocusedChipIdx(chipItems.length - 1);
      }
      return;
    }
    if (e.key === 'Delete' && focusedChipIdx !== null) {
      e.preventDefault();
      removeChip(focusedChipIdx);
      return;
    }
    if (e.key === 'ArrowLeft' && chipInput === '' && chipItems.length > 0) {
      e.preventDefault();
      setFocusedChipIdx((cur) =>
        cur === null ? chipItems.length - 1 : Math.max(0, cur - 1),
      );
      return;
    }
    if (e.key === 'ArrowRight' && focusedChipIdx !== null) {
      e.preventDefault();
      setFocusedChipIdx((cur) =>
        cur === null || cur >= chipItems.length - 1 ? null : cur + 1,
      );
      return;
    }
    if (e.key === 'Escape') {
      e.preventDefault();
      e.currentTarget.blur();
    }
  };

  const pageTitleSet = useMemo(
    () => new Set(vaultPages.map((p) => p.title.toLowerCase())),
    [vaultPages],
  );

  const suggestListId = `tp-suggest-list-${property.key}`;

  return (
    <div
      ref={rowRef}
      className="tp-row"
      role="group"
      aria-label={property.key}
      data-type={kind}
      data-testid={`typed-prop-row-${property.key}`}
    >
      <div className="tp-row__key-cell">
        <button
          type="button"
          className="tp-row__type"
          data-testid={`typed-prop-type-${property.key}`}
          aria-haspopup="menu"
          aria-expanded={typeMenuOpen}
          aria-label={t('typedPropChangeType', { key: property.key })}
          title={kindLabel(kind)}
          disabled={readOnly}
          onClick={() => setTypeMenuOpen((v) => !v)}
        >
          {renderKindIcon(kind)}
        </button>

        {renamingKey && !readOnly ? (
          <input
            type="text"
            className="tp-input"
            aria-label={t('typedPropRenameAria', { key: property.key })}
            value={keyDraft}
            // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
            autoFocus
            onChange={(e) => setKeyDraft(e.target.value)}
            onBlur={commitRenameKey}
            onKeyDown={(e) => {
              // Enter or Escape inside an IME composition belongs to the composition.
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === 'Enter') commitRenameKey();
              if (e.key === 'Escape') {
                e.preventDefault();
                setKeyDraft(property.key);
                setRenamingKey(false);
              }
            }}
          />
        ) : (
          // oxlint-disable-next-line jsx-a11y/no-static-element-interactions -- a double-click renames the key, F2 is the keyboard path
          <span
            className="tp-row__key"
            data-testid={`typed-prop-key-${property.key}`}
            tabIndex={readOnly ? undefined : 0}
            title={property.key}
            onDoubleClick={() => {
              if (!readOnly && onRenameKey) setRenamingKey(true);
            }}
            onKeyDown={(e) => {
              if (e.key === 'F2' && !readOnly && onRenameKey) {
                e.preventDefault();
                setRenamingKey(true);
              }
            }}
          >
            {property.key}
          </span>
        )}

        {typeMenuOpen ? (
          <div
            className="rbv-popover eo-popover tp-type-menu"
            role="menu"
            data-testid="typed-prop-type-menu"
          >
            {TYPED_PROP_KINDS.map((option) => (
              <button
                key={option}
                type="button"
                role="menuitemradio"
                aria-checked={option === kind}
                className="eo-menu__item"
                data-testid={`typed-prop-type-option-${option}`}
                onClick={() => {
                  setTypeMenuOpen(false);
                  void onSave(property.key, draft, option);
                }}
              >
                {renderKindIcon(option)}
                <span>{kindLabel(option)}</span>
                {option === kind ? (
                  <span className="eo-menu__check">
                    <Check size={12} aria-hidden="true" />
                  </span>
                ) : null}
              </button>
            ))}
          </div>
        ) : null}
      </div>

      <div className="tp-row__value-cell">
        <div className="tp-row__value">
          {kind === 'checkbox' ? (
            <button
              type="button"
              role="switch"
              aria-checked={draft.toLowerCase() === 'true'}
              aria-label={property.key}
              className={`b-switch${draft.toLowerCase() === 'true' ? ' b-switch--on' : ''}`}
              data-testid={`typed-prop-switch-${property.key}`}
              disabled={readOnly}
              onClick={() => {
                const next = draft.toLowerCase() === 'true' ? 'false' : 'true';
                setDraft(next);
                void onSave(property.key, next, 'checkbox');
              }}
            >
              <span className="b-switch__track" aria-hidden="true">
                <span className="b-switch__thumb" />
              </span>
            </button>
          ) : isChipKind ? (
            <div className="tp-chips" data-testid={`typed-prop-chips-${property.key}`}>
              {chipItems.map((item, idx) => {
                const cleanLink = item.replace(/^\[\[|\]\]$/g, '').split('|')[0] ?? item;
                const linkExists = pageTitleSet.has(cleanLink.toLowerCase());
                const chipClass = [
                  'b-chip',
                  'tp-chip',
                  kind === 'tags' ? 'b-chip--tag' : '',
                  kind === 'links'
                    ? linkExists
                      ? 'tp-chip--link'
                      : 'tp-chip--link-missing'
                    : '',
                  focusedChipIdx === idx ? 'b-chip--active' : '',
                ]
                  .filter(Boolean)
                  .join(' ');
                return (
                  <span
                    role="presentation"
                    key={`${item}-${idx}`}
                    className={chipClass}
                    data-testid={`typed-prop-chip-${property.key}-${idx}`}
                    onClick={(e) => {
                      if (kind === 'links' && (e.ctrlKey || e.metaKey)) {
                        onOpenLink?.(cleanLink);
                      }
                    }}
                  >
                    <span>{item}</span>
                    {!readOnly ? (
                      <button
                        type="button"
                        className="tp-chip__x"
                        data-testid={`typed-prop-chip-remove-${property.key}-${idx}`}
                        aria-label={t('typedPropChipRemove', { value: item })}
                        onClick={(e) => {
                          e.stopPropagation();
                          removeChip(idx);
                        }}
                      >
                        <X size={11} aria-hidden="true" />
                      </button>
                    ) : null}
                  </span>
                );
              })}

              {!readOnly ? (
                <input
                  type="text"
                  role="combobox"
                  aria-expanded={suggestOpen && suggestions.length > 0}
                  aria-controls={suggestListId}
                  aria-activedescendant={
                    suggestOpen && suggestions[suggestIdx]
                      ? `${suggestListId}-opt-${suggestIdx}`
                      : undefined
                  }
                  aria-label={
                    kind === 'tags'
                      ? t('typedPropChipAddTag')
                      : kind === 'links'
                        ? t('typedPropChipAddLink')
                        : t('typedPropChipAdd')
                  }
                  placeholder={
                    kind === 'tags'
                      ? t('typedPropChipAddTag')
                      : kind === 'links'
                        ? t('typedPropChipAddLink')
                        : t('typedPropChipAdd')
                  }
                  className="tp-chips__input"
                  data-testid={`typed-prop-chip-input-${property.key}`}
                  value={chipInput}
                  onFocus={() => {
                    if (kind === 'tags' || kind === 'links') {
                      setSuggestOpen(true);
                      setSuggestIdx(0);
                    }
                  }}
                  onChange={(e) => {
                    setChipInput(e.target.value);
                    setFocusedChipIdx(null);
                    if (kind === 'tags' || kind === 'links') {
                      setSuggestOpen(true);
                      setSuggestIdx(0);
                    }
                  }}
                  onKeyDown={handleChipInputKeyDown}
                />
              ) : null}

              {suggestOpen && suggestions.length > 0 ? (
                <div
                  id={suggestListId}
                  className="rbv-popover eo-popover tp-suggest"
                  role="listbox"
                  aria-label={t('typedPropSuggestAria')}
                  data-testid="typed-prop-suggest"
                >
                  {suggestions.map((sug, idx) => {
                    const isCreate = sug.startsWith('__create__:');
                    const displayVal = isCreate ? sug.slice('__create__:'.length) : sug;
                    return (
                      <button
                        key={`${sug}-${idx}`}
                        id={`${suggestListId}-opt-${idx}`}
                        type="button"
                        role="option"
                        aria-selected={idx === suggestIdx}
                        className={`eo-menu__item${idx === suggestIdx ? ' eo-menu__item--active' : ''}`}
                        data-testid={`typed-prop-suggest-${idx}`}
                        onMouseDown={(e) => e.preventDefault()}
                        onClick={() => addChip(sug)}
                      >
                        <span>
                          {isCreate
                            ? t('typedPropSuggestCreate', { value: displayVal })
                            : displayVal}
                        </span>
                        {isCreate ? (
                          <span className="eo-menu__hint">Enter</span>
                        ) : null}
                      </button>
                    );
                  })}
                </div>
              ) : null}
            </div>
          ) : editingScalar && !readOnly ? (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                commitScalar(draft);
              }}
            >
              <input
                type={
                  kind === 'date'
                    ? 'date'
                    : kind === 'datetime'
                      ? 'datetime-local'
                      : 'text'
                }
                inputMode={kind === 'number' ? 'decimal' : undefined}
                className={`tp-input${kind === 'number' ? ' tp-input--number' : ''}`}
                data-testid={`typed-prop-input-${property.key}`}
                aria-label={t('propertyValuePlaceholder')}
                aria-invalid={error ? 'true' : 'false'}
                // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                autoFocus
                value={draft}
                onChange={(e) => {
                  setDraft(e.target.value);
                  if (error) setError(null);
                }}
                onBlur={() => commitScalar(draft)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    setDraft(property.value);
                    setError(null);
                    setEditingScalar(false);
                  }
                }}
              />
            </form>
          ) : (
            <button
              type="button"
              className={`tp-input${kind === 'number' ? ' tp-input--number' : ''}`}
              style={{ textAlign: 'left', cursor: readOnly ? 'default' : 'text' }}
              data-testid={`typed-prop-input-${property.key}`}
              aria-label={t('propertyEditAria', { key: property.key })}
              disabled={readOnly}
              onClick={() => {
                if (!readOnly) setEditingScalar(true);
              }}
            >
              {draft || <span className="voice-meta">—</span>}
            </button>
          )}

          {error ? (
            <div
              className="tp-row__error"
              role="alert"
              data-testid={`typed-prop-error-${property.key}`}
            >
              {error}
            </div>
          ) : null}
        </div>

        {!readOnly ? (
          <button
            type="button"
            className="rbv-icon-btn tp-row__remove"
            data-testid={`typed-prop-remove-${property.key}`}
            aria-label={t('propertyDeleteAria', { key: property.key })}
            onClick={() => void onDelete(property.key)}
          >
            <X size={13} aria-hidden="true" />
          </button>
        ) : null}
      </div>
    </div>
  );
}

export function extractFrontmatterYaml(content: string): string {
  const normalized = content.replaceAll('\r\n', '\n');
  if (!normalized.startsWith('---\n')) return '';
  const endIdx = normalized.indexOf('\n---', 4);
  if (endIdx < 0) return '';
  return normalized.slice(4, endIdx);
}

export function replaceFrontmatterYaml(content: string, yaml: string): string {
  const normalized = content.replaceAll('\r\n', '\n');
  const trimmedYaml = yaml.trim();
  if (normalized.startsWith('---\n')) {
    const endIdx = normalized.indexOf('\n---', 4);
    if (endIdx >= 0) {
      let after = normalized.slice(endIdx + 4);
      if (after.startsWith('\n')) after = after.slice(1);
      if (!trimmedYaml) return after.replace(/^\n+/, '');
      return `---\n${trimmedYaml}\n---\n${after}`;
    }
  }
  if (!trimmedYaml) return content;
  return `---\n${trimmedYaml}\n---\n\n${normalized}`;
}

export function validateSimpleYaml(
  yaml: string,
): { valid: boolean; line?: number; message?: string } {
  const lines = yaml.replaceAll('\r\n', '\n').split('\n');
  const quotedKeyRe = /^(['"])(?:\\.|(?!\1).)+\1\s*:/;
  const plainKeyRe = /^[\p{L}\p{N}_./-][\p{L}\p{N}\s_./-]*\s*:/u;
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i]!;
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    if (/^\s+-\s+/.test(line) || /^-\s+/.test(trimmed)) continue;
    if (!quotedKeyRe.test(trimmed) && !plainKeyRe.test(trimmed)) {
      return { valid: false, line: i + 1, message: 'Expected key: value' };
    }
  }
  return { valid: true };
}

export interface PropertiesFrontmatterToggleProps {
  mode: 'properties' | 'frontmatter';
  onChange: (next: 'properties' | 'frontmatter') => void;
}

export function PropertiesFrontmatterToggle({
  mode,
  onChange,
}: PropertiesFrontmatterToggleProps) {
  const { t } = useI18n();
  return (
    <div
      className="b-segmented"
      role="group"
      aria-label={t('propertiesFrontmatterToggleAria')}
      data-testid="properties-frontmatter-toggle"
    >
      <button
        type="button"
        aria-pressed={mode === 'properties'}
        className={`b-segmented__item${mode === 'properties' ? ' b-segmented__item--active' : ''}`}
        data-testid="properties-view-tab-properties"
        onClick={() => onChange('properties')}
      >
        {t('propertiesViewTabProperties')}
      </button>
      <button
        type="button"
        aria-pressed={mode === 'frontmatter'}
        className={`b-segmented__item${mode === 'frontmatter' ? ' b-segmented__item--active' : ''}`}
        data-testid="properties-view-tab-frontmatter"
        onClick={() => onChange('frontmatter')}
      >
        {t('propertiesViewTabFrontmatter')}
      </button>
    </div>
  );
}

export interface FrontmatterEditorProps {
  content: string;
  readOnly?: boolean;
  onApplyContent: (nextContent: string) => void | Promise<void>;
}

export function FrontmatterEditor({
  content,
  readOnly = false,
  onApplyContent,
}: FrontmatterEditorProps) {
  const { t } = useI18n();
  const initialYaml = useMemo(() => extractFrontmatterYaml(content), [content]);
  const [yamlDraft, setYamlDraft] = useState(initialYaml);
  const [status, setStatus] = useState<{ error: boolean; text: string } | null>(null);

  useEffect(() => {
    setYamlDraft(initialYaml);
    setStatus(null);
  }, [initialYaml]);

  const handleApply = async () => {
    const check = validateSimpleYaml(yamlDraft);
    if (!check.valid) {
      setStatus({
        error: true,
        text: t('propertiesFrontmatterInvalid', {
          line: check.line ?? 1,
          message: check.message ?? 'Syntax error',
        }),
      });
      return;
    }
    const nextContent = replaceFrontmatterYaml(content, yamlDraft);
    await onApplyContent(nextContent);
    setStatus({ error: false, text: t('propertiesFrontmatterValid') });
  };

  return (
    <div>
      <textarea
        className="tp-yaml"
        data-testid="properties-frontmatter-editor"
        aria-label={t('propertiesFrontmatterEditorAria')}
        placeholder={t('propertiesFrontmatterEmpty')}
        spellCheck={false}
        readOnly={readOnly}
        value={yamlDraft}
        onChange={(e) => {
          setYamlDraft(e.target.value);
          if (status) setStatus(null);
        }}
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !readOnly) {
            e.preventDefault();
            void handleApply();
          }
        }}
      />
      {!readOnly ? (
        <div className="tp-yaml__bar">
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="properties-frontmatter-apply"
            onClick={() => void handleApply()}
          >
            {t('propertiesFrontmatterApply')}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="properties-frontmatter-revert"
            onClick={() => {
              setYamlDraft(initialYaml);
              setStatus(null);
            }}
          >
            {t('propertiesFrontmatterRevert')}
          </Button>
          {status ? (
            <span
              className="tp-yaml__status"
              data-error={status.error ? 'true' : 'false'}
              role={status.error ? 'alert' : 'status'}
              data-testid="properties-frontmatter-status"
            >
              {status.text}
            </span>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
