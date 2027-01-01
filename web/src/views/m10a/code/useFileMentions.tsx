import { File, Folder } from 'lucide-react';
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from 'react';
import { Popover } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  codeFilesList,
  diagLogEvent,
  extVmRenderView,
  isTauriRuntime,
  type CodeFileEntryDto,
} from '@/rpc';
import { DECORATOR_RENDER_TIMEOUT_MS } from '@/shell/ExtensionSlotHost';
import { pointerMoved } from '@/shell/pointerMoved';
import { ContributionIcon } from '@/shell/ShellContributionItems';
import {
  getOverlayDecorators,
  resolveKeyedSlotEntries,
  type SlotDecoratorEntry,
} from '@/shell/slotResolver';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { fileMentionAt, insertFileMention, type FileMentionAt } from './fileMentions';

/** How many files and folders the list offers. */
const MENTION_LIMIT = 8;

export interface PluginMentionRow {
  kind: 'plugin';
  extension: string;
  generation: number;
  id: string;
  label: string;
  insert: string;
  detail: string;
  icon?: string;
}

export type MentionRow =
  | { kind: 'file'; file: CodeFileEntryDto }
  | PluginMentionRow;

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function asNonEmptyString(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function matchesProviderEntryKey(entryKey: string | undefined, query: string): boolean {
  const key = (entryKey ?? '*').trim().toLowerCase();
  if (!key || key === '*') return true;
  const q = query.trim().toLowerCase();
  if (q === '') return true;
  return q.startsWith(key) || key.startsWith(q);
}

function filterPluginMentions(rows: PluginMentionRow[], query: string): PluginMentionRow[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return rows;
  return rows.filter(
    (row) =>
      row.label.toLowerCase().includes(needle) ||
      row.insert.toLowerCase().includes(needle) ||
      row.detail.toLowerCase().includes(needle),
  );
}

function extractStaticPluginMentions(provider: SlotDecoratorEntry): PluginMentionRow[] | null {
  const params = asRecord(provider.params);
  if (!params || !Array.isArray(params.items)) return null;
  const rows: PluginMentionRow[] = [];
  for (let i = 0; i < params.items.length; i += 1) {
    const raw = params.items[i];
    if (typeof raw === 'string') {
      const text = raw.trim();
      if (!text) continue;
      const [label = text, insert = label, detail = provider.extensionTitle] = text.split('|');
      rows.push({
        kind: 'plugin',
        extension: provider.extension,
        generation: provider.generation ?? 0,
        id: `${provider.id}-${i}`,
        label: label.trim(),
        insert: insert.trim() || label.trim(),
        detail: detail.trim(),
      });
      continue;
    }
    const rec = asRecord(raw);
    if (!rec) continue;
    const label = asNonEmptyString(rec.label) || asNonEmptyString(rec.title);
    if (!label) continue;
    const insert = asNonEmptyString(rec.insert) || asNonEmptyString(rec.value) || label;
    const detail =
      asNonEmptyString(rec.detail) ||
      asNonEmptyString(rec.description) ||
      provider.extensionTitle;
    const icon = asNonEmptyString(rec.icon) || undefined;
    rows.push({
      kind: 'plugin',
      extension: provider.extension,
      generation: provider.generation ?? 0,
      id: `${provider.id}-${i}`,
      label,
      insert,
      detail,
      icon,
    });
  }
  return rows;
}

function extractMentionsFromViewNode(
  node: unknown,
  provider: SlotDecoratorEntry,
  out: PluginMentionRow[],
): void {
  const rec = asRecord(node);
  if (!rec) return;
  const type = asNonEmptyString(rec.type) || asNonEmptyString(rec.kind);
  if (type === 'list' && Array.isArray(rec.items)) {
    for (const raw of rec.items) {
      const text = typeof raw === 'string' ? raw.trim() : '';
      if (!text) continue;
      const [label = text, insert = label, detail = provider.extensionTitle] = text.split('|');
      out.push({
        kind: 'plugin',
        extension: provider.extension,
        generation: provider.generation ?? 0,
        id: `${provider.id}-${out.length}`,
        label: label.trim(),
        insert: insert.trim() || label.trim(),
        detail: detail.trim(),
      });
    }
    return;
  }
  if (type === 'button') {
    const label = asNonEmptyString(rec.label);
    if (label) {
      const payload = asRecord(rec.payload);
      const insert =
        asNonEmptyString(payload?.insert) || asNonEmptyString(payload?.value) || label;
      const detail = asNonEmptyString(payload?.detail) || asNonEmptyString(rec.hint) || provider.extensionTitle;
      out.push({
        kind: 'plugin',
        extension: provider.extension,
        generation: provider.generation ?? 0,
        id: `${provider.id}-${out.length}`,
        label,
        insert,
        detail,
        icon: asNonEmptyString(rec.icon) || undefined,
      });
    }
    return;
  }
  if (type === 'link') {
    const page = asNonEmptyString(rec.page);
    const label = asNonEmptyString(rec.label) || page;
    if (label) {
      out.push({
        kind: 'plugin',
        extension: provider.extension,
        generation: provider.generation ?? 0,
        id: `${provider.id}-${out.length}`,
        label,
        insert: page || label,
        detail: provider.extensionTitle,
      });
    }
    return;
  }
  if (Array.isArray(rec.children)) {
    for (const child of rec.children) {
      extractMentionsFromViewNode(child, provider, out);
    }
  }
}

function withMentionTimeout<T>(promise: Promise<T>, timeoutMs: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('Mention provider timed out')), timeoutMs);
    promise.then(
      (val) => {
        clearTimeout(timer);
        resolve(val);
      },
      (err) => {
        clearTimeout(timer);
        reject(err);
      },
    );
  });
}

function insertPluginMention(
  draft: string,
  start: number,
  end: number,
  insertValue: string,
): { text: string; caret: number } {
  const token = insertValue.startsWith('@') ? insertValue : `@${insertValue}`;
  const before = draft.slice(0, start);
  const after = draft.slice(end);
  const suffix = after.startsWith(' ') ? '' : ' ';
  const inserted = `${token}${suffix}`;
  return {
    text: `${before}${inserted}${after}`,
    caret: before.length + inserted.length,
  };
}

export interface FileMentions {
  /** The list, to be drawn beside the field. */
  list: ReactNode;
  /** The caret or the text changed in the field (`onChange`, `onSelect`). */
  track: (field: HTMLTextAreaElement) => void;
  /** A key pressed in the field; true when the list, open or on its way, took it. */
  handleKeyDown: (event: KeyboardEvent<HTMLTextAreaElement>) => boolean;
  /** The focus left the field (`onBlur`): a list still on its way does not open. */
  handleBlur: (field: HTMLTextAreaElement) => void;
  fieldProps: {
    'aria-autocomplete'?: 'list';
    'aria-haspopup'?: 'listbox';
    'aria-controls'?: string;
    'aria-activedescendant'?: string;
  };
}

/**
 * "@" in an agent's message offers the files and folders of the thread's project
 * (docs/CODE-FILES.md "@-mentions") as well as active `agents.mentionProvider` plugin entries
 * (available in both Notes and Code modes whenever Restricted Mode is off).
 * The field keeps the focus; the arrows move in the list, Enter and Tab write the mention,
 * Escape closes the list until another "@" is begun.
 */
export function useFileMentions({
  projectId,
  fieldRef,
  draft,
  setDraft,
}: {
  projectId: string;
  fieldRef: RefObject<HTMLTextAreaElement | null>;
  draft: string;
  setDraft: (draft: string) => void;
}): FileMentions {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const language = useAppStore((s) => s.language);
  const dark = useAppStore((s) => s.dark);
  const overlay = useAppStore((s) => s.extensionOverlay);
  const extensions = useAppStore((s) => s.extensions);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const pushToast = useAppStore((s) => s.pushToast);

  const mentionProviders = useMemo(
    () =>
      locked
        ? []
        : resolveKeyedSlotEntries(getOverlayDecorators(overlay), 'agents.mentionProvider', {
            extensions,
            overlay,
            restrictedMode,
          }),
    [extensions, locked, overlay, restrictedMode],
  );
  const hasPluginProviders = mentionProviders.length > 0;
  const canMention = Boolean(projectId) || hasPluginProviders;

  const listId = useId();
  const [at, setAt] = useState<FileMentionAt | null>(null);
  const [found, setFound] = useState<{
    projectId: string;
    query: string;
    rows: MentionRow[];
  } | null>(null);
  const [selected, setSelected] = useState(0);
  const dismissedAtRef = useRef<number | null>(null);
  const caretRef = useRef<number | null>(null);
  const searches = useLatestWins();

  // A draft written by someone else (sent, dictated into, put back) no longer holds the mention.
  const live = canMention && at && draft.startsWith(`@${at.query}`, at.start) ? at : null;
  const query = live ? live.query : null;
  // The rows of an earlier query are none of this one: Enter must not write what it did not find.
  const answer = live && found?.projectId === projectId && found.query === query ? found : null;
  const rows = answer?.rows ?? [];
  const open = rows.length > 0;

  useEffect(() => {
    if (query === null) {
      searches.invalidate();
      setFound(null);
      return;
    }
    const ticket = searches.begin();
    const matchingProviders = mentionProviders.filter((p) =>
      matchesProviderEntryKey(p.entryKey, query),
    );

    const filePromise: Promise<MentionRow[]> = projectId
      ? codeFilesList(projectId, { query, limit: MENTION_LIMIT, folders: true })
          .then((res) => res.files.map((file): MentionRow => ({ kind: 'file', file })))
          .catch((err: unknown) => {
            if (ticket.isCurrent()) {
              pushToast({
                id: 'agents-file-mentions-err',
                message: err instanceof Error ? err.message : String(err),
                tone: 'danger',
              });
            }
            return [];
          })
      : Promise.resolve([]);

    const pluginPromise: Promise<MentionRow[]> =
      matchingProviders.length > 0
        ? Promise.all(
            matchingProviders.map(async (provider): Promise<PluginMentionRow[]> => {
              const staticItems = extractStaticPluginMentions(provider);
              if (staticItems !== null) {
                return filterPluginMentions(staticItems, query);
              }
              if (!provider.view) return [];
              const params: Record<string, unknown> = {
                ...asRecord(provider.params),
                slot: 'agents.mentionProvider',
                entryKey: provider.entryKey ?? '*',
                query,
                projectId,
              };
              try {
                let root: unknown = null;
                if (isTauriRuntime()) {
                  const res = await withMentionTimeout(
                    extVmRenderView({
                      extensionId: provider.extension,
                      viewId: provider.view,
                      locale: language,
                      theme: dark ? 'dark' : 'light',
                      params,
                    }),
                    DECORATOR_RENDER_TIMEOUT_MS,
                  );
                  if (res.error) throw new Error(res.error);
                  root = res.root;
                } else if (client) {
                  const res = await withMentionTimeout(
                    client.call('extensions.sandboxRenderView', {
                      extensionId: provider.extension,
                      viewId: provider.view,
                      payload: params,
                    }),
                    DECORATOR_RENDER_TIMEOUT_MS,
                  );
                  if (res.error || res.ok === false) {
                    throw new Error(res.error || 'Mention provider failed');
                  }
                  root = res.root;
                }
                const extracted: PluginMentionRow[] = [];
                extractMentionsFromViewNode(root, provider, extracted);
                return filterPluginMentions(extracted, query);
              } catch (err) {
                void diagLogEvent(
                  'plugin-slot',
                  'warning',
                  `Mention provider failed plugin=${provider.extension}: ${err instanceof Error ? err.message : String(err)}`,
                );
                return [];
              }
            }),
          ).then((groups) => groups.flat().slice(0, MENTION_LIMIT))
        : Promise.resolve([]);

    void Promise.all([filePromise, pluginPromise]).then(([fileRows, pluginRows]) => {
      if (!ticket.isCurrent()) return;
      setFound({ projectId, query, rows: [...fileRows, ...pluginRows] });
      setSelected(0);
    });
  }, [client, dark, language, mentionProviders, projectId, pushToast, query, searches]);

  useLayoutEffect(() => {
    // The "@" whose list was closed is gone (the message was sent): the next one is another.
    if (dismissedAtRef.current !== null && draft[dismissedAtRef.current] !== '@') {
      dismissedAtRef.current = null;
    }
    // The caret goes after the path once the field holds it.
    const caret = caretRef.current;
    if (caret === null) return;
    caretRef.current = null;
    fieldRef.current?.setSelectionRange(caret, caret);
  }, [draft, fieldRef]);

  const track = (field: HTMLTextAreaElement) => {
    const next =
      field.selectionStart === field.selectionEnd
        ? fileMentionAt(field.value, field.selectionStart)
        : null;
    if (next && next.start === dismissedAtRef.current) return;
    dismissedAtRef.current = null;
    setAt((prev) =>
      prev && next && prev.start === next.start && prev.query === next.query ? prev : next,
    );
  };

  const dismiss = () => {
    dismissedAtRef.current = live?.start ?? null;
    setAt(null);
  };

  const pick = (row: MentionRow | undefined) => {
    if (!live || !row) return;
    const end = live.start + 1 + live.query.length;
    const next =
      row.kind === 'file'
        ? insertFileMention(draft, end, row.file.path, row.file.isFolder)
        : insertPluginMention(draft, live.start, end, row.insert);
    setAt(null);
    if (!next) return;
    caretRef.current = next.caret;
    setDraft(next.text);
    fieldRef.current?.focus();
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return false;
    // Escape closes a list that is still on its way too, instead of stopping the agent's turn.
    if (!open && !(event.key === 'Escape' && live && !answer)) return false;
    switch (event.key) {
      case 'ArrowDown':
        setSelected((i) => (i + 1) % rows.length);
        break;
      case 'ArrowUp':
        setSelected((i) => (i + rows.length - 1) % rows.length);
        break;
      case 'Enter':
      case 'Tab':
        pick(rows[selected]);
        break;
      case 'Escape':
        dismiss();
        break;
      default:
        return false;
    }
    event.preventDefault();
    event.stopPropagation();
    return true;
  };

  const handleBlur = (field: HTMLTextAreaElement) => {
    // (The window losing the focus leaves it on the field.)
    if (live && !answer && field.ownerDocument.activeElement !== field) dismiss();
  };

  const list = (
    <Popover
      open={open}
      onClose={dismiss}
      anchor={{ ref: fieldRef }}
      triggerRef={fieldRef}
      placement="top-start"
      role="listbox"
      id={listId}
      aria-label={t('agentsFileMentionsAria')}
      phone="popover"
      initialFocus="none"
      closeOnScroll={false}
      look="m10a"
      popoverClassName="m10a-popover--flush agents-file-mentions"
      testId="agents-file-mentions"
    >
      {rows.map((row, idx) => {
        const isPlugin = row.kind === 'plugin';
        const rowKey = isPlugin ? `plugin:${row.extension}:${row.id}` : row.file.path;
        const rowTestId = isPlugin
          ? `agents-mention-plugin-${row.extension}-${idx}`
          : `agents-file-mention-${idx}`;
        const label = isPlugin
          ? row.label
          : row.file.isFolder
            ? `${row.file.name}/`
            : row.file.name;
        const detail = isPlugin
          ? row.detail
          : row.file.path.slice(0, Math.max(0, row.file.path.length - row.file.name.length - 1));
        return (
          // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/interactive-supports-focus -- the message field keeps the focus and names the option (`aria-activedescendant`); its keys choose
          <div
            key={rowKey}
            id={`${listId}-${idx}`}
            role="option"
            aria-selected={idx === selected}
            className="cide-picker__row"
            data-slot={isPlugin ? 'agents.mentionProvider' : undefined}
            data-plugin={isPlugin ? row.extension : undefined}
            data-plugin-gen={isPlugin ? String(row.generation) : undefined}
            data-testid={rowTestId}
            onMouseMove={() => {
              if (pointerMoved()) setSelected(idx);
            }}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => pick(row)}
          >
            {isPlugin ? (
              <ContributionIcon name={row.icon} size={14} />
            ) : row.file.isFolder ? (
              <Folder size={14} aria-hidden="true" />
            ) : (
              <File size={14} aria-hidden="true" />
            )}
            <span className="cide-picker__name">{label}</span>
            {detail ? <span className="cide-picker__dir">{detail}</span> : null}
          </div>
        );
      })}
    </Popover>
  );

  return {
    list,
    track,
    handleKeyDown,
    handleBlur,
    fieldProps: canMention
      ? {
          'aria-autocomplete': 'list',
          'aria-haspopup': 'listbox',
          'aria-controls': open ? listId : undefined,
          'aria-activedescendant': open ? `${listId}-${selected}` : undefined,
        }
      : {},
  };
}
