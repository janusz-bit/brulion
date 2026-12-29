import {
  Calendar,
  CheckSquare,
  Clock,
  Hash,
  Link2,
  List,
  Tag,
  Type,
  X,
} from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';
import { Button, Menu } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { normalizeRpcError, type PageProperty, type TagEntry, type TreePageRef } from '@/rpc';
import { noteIsSecret, useAppStore } from '@/store/appStore';
import { draftSave } from './draftFlush';
import { useSayNotSaved, useTypedField, type Typed } from './typedField';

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
  /** The note the property is of. */
  pageId: string;
  readOnly?: boolean;
  vaultTags?: TagEntry[];
  vaultPages?: TreePageRef[];
  /** `baseValue`: the value `value` was made from. Rejects when nothing was written. */
  onSave: (
    key: string,
    value: string,
    valueType: TypedPropKind,
    baseValue: string,
  ) => void | Promise<void>;
  /**
   * Rejects when the property does not carry the new name alone; with code `exists` when another
   * one has that name. `oldValue`: what the property holds under the old name.
   */
  onRenameKey?: (
    oldKey: string,
    newKey: string,
    value: string,
    valueType: TypedPropKind,
    oldValue: string,
  ) => void | Promise<void>;
  onDelete: (key: string) => void | Promise<void>;
  onOpenLink?: (title: string) => void;
}

export function TypedPropertyRow({
  property,
  pageId,
  readOnly = false,
  vaultTags = [],
  vaultPages = [],
  onSave,
  onRenameKey,
  onDelete,
  onOpenLink,
}: TypedPropertyRowProps) {
  const { t } = useI18n();
  const noteKind = normalizePropKind(property.valueType, property.key);
  // The type a value is typed as, while its field stays open over a save (`saveOpenFields`): the
  // note may read the text so far as another one ("2026-12-25" of "2026-12-25 rano" is a date).
  const [heldKind, setHeldKind] = useState<TypedPropKind | null>(null);
  const kind = heldKind ?? noteKind;
  // A value handed over to be saved is shown until the note's own follows (`over`: the one it
  // replaces), so that the next change is made from it.
  const [sent, setSent] = useState<{ value: string; over: string } | null>(null);
  const value = sent?.over === property.value ? sent.value : property.value;
  const [error, setError] = useState<string | null>(null);
  const [typeMenuOpen, setTypeMenuOpen] = useState(false);
  const [editingScalar, setEditingScalar] = useState(false);
  const [renamingKey, setRenamingKey] = useState(false);

  // Chip list state for tags / list / links / aliases
  const [chipInput, setChipInput] = useState('');
  const [suggestOpen, setSuggestOpen] = useState(false);
  const [suggestIdx, setSuggestIdx] = useState(0);
  const [focusedChipIdx, setFocusedChipIdx] = useState<number | null>(null);
  const rowRef = useRef<HTMLDivElement>(null);
  const typeBtnRef = useRef<HTMLButtonElement>(null);

  const pushToast = useAppStore((s) => s.pushToast);
  const sayNotSaved = useSayNotSaved();
  const write = async (next: string, base: string, nextKind: TypedPropKind) => {
    const mine = { value: next, over: property.value };
    setSent(mine);
    try {
      await onSave(property.key, next, nextKind, base);
    } finally {
      setSent((cur) => (cur === mine ? null : cur));
    }
  };
  const save = async (
    next: string,
    base: string,
    nextKind: TypedPropKind = kind,
    secret = noteIsSecret(useAppStore.getState(), pageId),
  ) => {
    try {
      await write(next, base, nextKind);
    } catch (err) {
      sayNotSaved(err, { field: property.key, text: next, pageId, secret });
    }
  };

  /** A typed value as it is written, or why it cannot be. */
  const readScalar = (text: string, as: TypedPropKind): { value: string; problem?: string } => {
    if (as === 'number') {
      const cleaned = text.trim().replace(',', '.');
      return cleaned !== '' && !Number.isFinite(Number(cleaned))
        ? { value: text, problem: t('typedPropInvalidNumber') }
        : { value: cleaned };
    }
    return as === 'date' && text.trim() !== '' && !/^\d{4}-\d{2}-\d{2}$/.test(text.trim())
      ? { value: text, problem: t('typedPropInvalidDate') }
      : { value: text };
  };
  type ScalarBase = { value: string; kind: TypedPropKind };
  /** The value a text was typed over, as the note writes it: `1.50` is `1.5`, `Nowe ` is `Nowe`. */
  const readsAs = ({ value: typedOver, kind: typedAs }: ScalarBase): string => {
    const now = property.value;
    const isSame =
      now.trim() === typedOver.trim() ||
      (typedAs === 'number' && !!now && !!typedOver && Number(now) === Number(typedOver));
    return isSame ? now : typedOver;
  };
  /** `as`: the type chosen for the property from its menu, with what is typed. */
  const saveScalar = async ({ text, base, secret }: Typed<ScalarBase>, as?: TypedPropKind) => {
    if (as) {
      await save(text, readsAs(base), as, secret);
      return;
    }
    const next = readScalar(text, base.kind);
    if (next.problem) {
      sayNotSaved(new Error(next.problem), { field: property.key, text, pageId, secret });
    } else if (next.value !== base.value) {
      await save(next.value, readsAs(base), base.kind, secret);
    }
  };
  const {
    typed: typedValue,
    type: typeValue,
    leave: leaveValue,
    take: takeValue,
  } = useTypedField({
    pageId,
    // A property of another type has another field.
    shown: `value:${kind}`,
    handOver: saveScalar,
    keep: ({ text, base }) => {
      const next = readScalar(text, base.kind);
      if (next.problem || next.value === base.value) return null;
      setHeldKind(base.kind);
      return {
        base: { value: next.value, kind: base.kind },
        saving: write(next.value, readsAs(base), base.kind),
      };
    },
    isInNote: ({ text, base }) => readScalar(text, base.kind).value === base.value,
  });
  const draft = typedValue?.text ?? value;
  if (heldKind && !typedValue) setHeldKind(null);

  type KeyBase = { key: string; value: string; kind: TypedPropKind };
  // The name the property has once the rename on its way is answered, for the next one.
  const renamingRef = useRef<Promise<string> | null>(null);
  const shownRef = useRef<KeyBase>({ key: property.key, value, kind });
  // What the note made of the value under the name this row gave it last: some names have a type of
  // their own ("alias" of "alias ulicy" makes a list of a text with a comma).
  const renamedRef = useRef<{ key: string; made?: KeyBase } | null>(null);
  useLayoutEffect(() => {
    shownRef.current = { key: property.key, value, kind };
    const renamed = renamedRef.current;
    if (renamed?.key === property.key) renamed.made ??= shownRef.current;
  });
  /** Gives the property the name `to`, with the value it had when the typing of the name began. */
  const rename = async (base: KeyBase, to: string) => {
    if (!onRenameKey) return;
    const before = renamingRef.current;
    const renamed = (async () => {
      const now = before ? await before : base.key;
      if (now === to) return to;
      const shown = shownRef.current;
      const last = renamedRef.current;
      // (Another value by now is someone else's.)
      const isOurs = last?.made?.value === shown.value && last.made.kind === shown.kind;
      const { value: carried, kind: carriedKind } = isOurs ? base : shown;
      renamedRef.current = { key: to };
      try {
        await onRenameKey(now, to, carried, carriedKind, shown.value);
      } catch (err) {
        renamedRef.current = last;
        throw err;
      }
      return to;
    })();
    const mine = renamed.catch(() => before ?? base.key);
    renamingRef.current = mine;
    try {
      await renamed;
    } finally {
      if (renamingRef.current === mine) renamingRef.current = null;
    }
  };
  // Typed over the property's name, as this field last wrote it.
  const saveKey = async ({ text, base, secret }: Typed<KeyBase>) => {
    const newKey = text.trim();
    if (!newKey || newKey === base.key) return;
    try {
      await rename(base, newKey);
    } catch (err) {
      if (normalizeRpcError(err).code === 'exists') {
        pushToast({
          id: `property-name-taken-${base.key}`,
          message: t('propertyNameTakenToast', { key: base.key }),
          tone: 'warning',
        });
        return;
      }
      sayNotSaved(err, { field: base.key, text: newKey, pageId, secret });
    }
  };
  const {
    typed: typedKey,
    type: typeKey,
    leave: leaveKey,
    take: takeKey,
  } = useTypedField({
    pageId,
    shown: 'key',
    handOver: saveKey,
    keep: ({ text, base }) => {
      const newKey = text.trim();
      if (!onRenameKey || !newKey || newKey === base.key) return null;
      return { base: { ...base, key: newKey }, saving: rename(base, newKey) };
    },
    isInNote: ({ text, base }) => !text.trim() || text.trim() === base.key,
  });

  useEffect(() => {
    if (!suggestOpen) return;
    const onDocDown = (ev: MouseEvent) => {
      if (rowRef.current && !rowRef.current.contains(ev.target as Node)) {
        setSuggestOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocDown);
    return () => document.removeEventListener('mousedown', onDocDown);
  }, [suggestOpen]);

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

  const chipItems = useMemo(() => parseChipItems(value), [value]);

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

  const commitScalar = () => {
    if (readOnly) return;
    const problem = typedValue ? readScalar(typedValue.text, kind).problem : undefined;
    if (problem) {
      setError(problem);
      return;
    }
    setError(null);
    setEditingScalar(false);
    void leaveValue();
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
    setChipInput('');
    setSuggestOpen(false);
    setFocusedChipIdx(null);
    void save(serializeChipItems(next), value);
  };

  const removeChip = (idx: number) => {
    const next = chipItems.filter((_, i) => i !== idx);
    setFocusedChipIdx(null);
    void save(serializeChipItems(next), value);
  };

  const commitRenameKey = () => {
    setRenamingKey(false);
    void leaveKey();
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
          ref={typeBtnRef}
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
            value={typedKey?.text ?? property.key}
            // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
            autoFocus
            onChange={(e) => typeKey(e.target.value, { key: property.key, value, kind })}
            onBlur={commitRenameKey}
            onKeyDown={(e) => {
              // Enter or Escape inside an IME composition belongs to the composition.
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === 'Enter') commitRenameKey();
              if (e.key === 'Escape') {
                e.preventDefault();
                takeKey();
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

        <Menu
          open={typeMenuOpen && !readOnly}
          onClose={() => setTypeMenuOpen(false)}
          anchor={{ ref: typeBtnRef }}
          triggerRef={typeBtnRef}
          returnFocusTo={typeBtnRef.current}
          placement="bottom-start"
          phone="sheet"
          look="editor"
          aria-label={t('typedPropChangeType', { key: property.key })}
          testId="typed-prop-type-menu"
          qaName="typed-property-type-menu"
          itemTestIdPrefix="typed-prop-type-option-"
          estimatedSize={{ width: 220, height: 320 }}
          entries={TYPED_PROP_KINDS.map((option) => ({
            id: option,
            kind: 'radio' as const,
            label: kindLabel(option),
            checked: option === kind,
            icon: renderKindIcon(option),
            run: () => {
              if (typedValue) void leaveValue(option);
              else void save(value, value, option);
            },
          }))}
        />
      </div>

      <div className="tp-row__value-cell">
        <div className="tp-row__value">
          {kind === 'checkbox' ? (
            <button
              type="button"
              role="switch"
              aria-checked={value.toLowerCase() === 'true'}
              aria-label={property.key}
              className={`b-switch${value.toLowerCase() === 'true' ? ' b-switch--on' : ''}`}
              data-testid={`typed-prop-switch-${property.key}`}
              disabled={readOnly}
              onClick={() => {
                void save(value.toLowerCase() === 'true' ? 'false' : 'true', value);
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
                commitScalar();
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
                  typeValue(e.target.value, { value, kind });
                  if (error) setError(null);
                }}
                onBlur={() => commitScalar()}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    takeValue();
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

/** One save of the front matter as YAML. */
interface YamlSave {
  over: string;
  /** The note's text the YAML was typed over, and that text with the YAML in it. */
  base: string;
  next: string;
  isWritten: Promise<boolean>;
  isAnswered: boolean;
}

export interface FrontmatterEditorProps {
  /** The note the text is of. */
  pageId: string;
  content: string;
  readOnly?: boolean;
  /**
   * `baseContent`: the note's text `nextContent` was made from. Also called when the editor is gone
   * already, or another note open.
   */
  onApplyContent: (nextContent: string, baseContent: string) => void | Promise<void>;
}

export function FrontmatterEditor({
  pageId,
  content,
  readOnly = false,
  onApplyContent,
}: FrontmatterEditorProps) {
  const { t } = useI18n();
  const [status, setStatus] = useState<{ error: boolean; text: string } | null>(null);
  useEffect(() => {
    setStatus(null);
  }, [content]);

  const problemOf = (yaml: string): string | null => {
    const check = validateSimpleYaml(yaml);
    return check.valid
      ? null
      : t('propertiesFrontmatterInvalid', {
          line: check.line ?? 1,
          message: check.message ?? 'Syntax error',
        });
  };

  // A save on its way: the note counts as written (`next`) until its answer, so what is typed
  // meanwhile is made from that. `over` is the note shown when it was sent.
  const [sending, setSending] = useState<YamlSave | null>(null);
  const lastSaveRef = useRef<YamlSave | null>(null);
  const live = sending?.over === content ? sending.next : content;
  const initialYaml = useMemo(() => extractFrontmatterYaml(live), [live]);

  /** Writes `yaml`, typed over `madeFrom`, after the save on its way. Rejects when it failed. */
  const save = async (yaml: string, madeFrom: string): Promise<void> => {
    const before = lastSaveRef.current;
    const mine: YamlSave = {
      over: content,
      base: madeFrom,
      next: replaceFrontmatterYaml(madeFrom, yaml),
      isWritten: Promise.resolve(true),
      isAnswered: false,
    };
    // Typed over the text on its way; or typed on from it, when it was saved while it stayed in the
    // editor (`keep`): until the answer that one still says what it was typed over.
    const isMadeFromIt =
      madeFrom === before?.next || (madeFrom === before?.base && !before.isAnswered);
    const write = async () => {
      // (One that did not reach the note was made from what is there still.)
      if (before && isMadeFromIt) mine.base = (await before.isWritten) ? before.next : before.base;
      await onApplyContent(replaceFrontmatterYaml(mine.base, yaml), mine.base);
    };
    const writing = write();
    const answered = (isWritten: boolean) => {
      mine.isAnswered = true;
      return isWritten;
    };
    mine.isWritten = writing.then(
      () => answered(true),
      () => answered(false),
    );
    lastSaveRef.current = mine;
    setSending(mine);
    try {
      await writing;
    } finally {
      setSending((cur) => (cur === mine ? null : cur));
    }
  };

  // What is typed stays with the note it was typed over: another program's change neither takes it
  // away nor is written over by it.
  const sayNotSaved = useSayNotSaved();
  const isInNote = (yaml: string, note: string) =>
    yaml === extractFrontmatterYaml(note) || replaceFrontmatterYaml(note, yaml) === note;
  const { typed, type, take } = useTypedField<string>({
    pageId,
    shown: 'yaml',
    handOver: async ({ text, base, secret }) => {
      if (isInNote(text, base)) return;
      try {
        const problem = problemOf(text);
        if (problem) throw new Error(problem);
        await save(text, base);
      } catch (err) {
        sayNotSaved(err, { field: t('propertiesViewTabFrontmatter'), text, pageId, secret });
      }
    },
    // An unfinished YAML is not saved: it stays in the editor.
    keep: ({ text, base }) =>
      isInNote(text, base) || problemOf(text)
        ? null
        : { base: replaceFrontmatterYaml(base, text), saving: save(text, base) },
    isInNote: ({ text, base }) => isInNote(text, base),
  });
  const yamlDraft = typed?.text ?? initialYaml;
  // For the answer of a save: what is typed by then, and whether the editor is still there.
  const typedNowRef = useRef(typed);
  typedNowRef.current = typed;
  const isOpenRef = useRef(true);
  useEffect(() => {
    isOpenRef.current = true;
    return () => {
      isOpenRef.current = false;
    };
  }, []);

  const handleApply = () => {
    const problem = problemOf(yamlDraft);
    if (problem) {
      setStatus({ error: true, text: problem });
      return;
    }
    // Taken before the answer: what is typed until then is newer, and an editor that goes away
    // meanwhile does not hand the same text over again. (`typed`: the notebook is away.)
    const { text, base, secret } = take() ??
      typed ?? {
        text: yamlDraft,
        base: live,
        secret: noteIsSecret(useAppStore.getState(), pageId),
      };
    const saving = save(text, base);
    const mine = lastSaveRef.current;
    const applying = (async () => {
      try {
        await saving;
      } catch (err) {
        if (lastSaveRef.current !== mine) return; // A newer text, with this one in it, is on its way.
        if (!isOpenRef.current) {
          sayNotSaved(err, { field: t('propertiesViewTabFrontmatter'), text, pageId, secret });
          return;
        }
        const newer = take();
        if (!newer) type(text, mine?.base ?? base);
        else type(newer.text, newer.base === mine?.next ? mine.base : newer.base);
        setStatus({
          error: true,
          text: t('pageSourceSaveFailed', { error: normalizeRpcError(err).message }),
        });
        return;
      }
      if (!typedNowRef.current) {
        setStatus({ error: false, text: t('propertiesFrontmatterValid') });
      }
    })();
    draftSave(applying);
    return applying;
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
          type(e.target.value, live);
          if (status) setStatus(null);
        }}
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !readOnly) {
            e.preventDefault();
            void handleApply();
          }
          // Escape drops what is typed, as in the other fields; the next one is the dialog's. One
          // inside an IME composition is the composition's alone.
          if (e.key !== 'Escape') return;
          if (e.nativeEvent.isComposing || e.keyCode === 229) {
            e.stopPropagation();
          } else if (typed) {
            e.preventDefault();
            e.stopPropagation();
            take();
            setStatus(null);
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
              take();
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
