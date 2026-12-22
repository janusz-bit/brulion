import { File, Folder } from 'lucide-react';
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from 'react';
import { Popover } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { codeFilesList, type CodeFileEntryDto } from '@/rpc';
import { pointerMoved } from '@/shell/pointerMoved';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { fileMentionAt, insertFileMention, type FileMentionAt } from './fileMentions';

/** How many files and folders the list offers. */
const MENTION_LIMIT = 8;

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
 * (docs/CODE-FILES.md "@-mentions"). `projectId` "" (notes, a scratch folder, another device):
 * nothing is offered. The field keeps the focus; the arrows move in the list, Enter and Tab write
 * the path, Escape closes the list until another "@" is begun.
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
  const pushToast = useAppStore((s) => s.pushToast);
  const listId = useId();
  const [at, setAt] = useState<FileMentionAt | null>(null);
  const [found, setFound] = useState<{
    projectId: string;
    query: string;
    rows: CodeFileEntryDto[];
  } | null>(null);
  const [selected, setSelected] = useState(0);
  const dismissedAtRef = useRef<number | null>(null);
  const caretRef = useRef<number | null>(null);
  const searches = useLatestWins();

  // A draft written by someone else (sent, dictated into, put back) no longer holds the mention.
  const live = projectId && at && draft.startsWith(`@${at.query}`, at.start) ? at : null;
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
    codeFilesList(projectId, { query, limit: MENTION_LIMIT, folders: true })
      .then((res) => {
        if (!ticket.isCurrent()) return;
        setFound({ projectId, query, rows: res.files });
        setSelected(0);
      })
      .catch((err: unknown) => {
        if (!ticket.isCurrent()) return;
        setFound({ projectId, query, rows: [] });
        pushToast({
          id: 'agents-file-mentions-err',
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      });
  }, [projectId, query, searches, pushToast]);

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

  const pick = (row: CodeFileEntryDto | undefined) => {
    if (!live || !row) return;
    const next = insertFileMention(
      draft,
      live.start + 1 + live.query.length,
      row.path,
      row.isFolder,
    );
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
        const folder = row.path.slice(0, Math.max(0, row.path.length - row.name.length - 1));
        return (
          // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/interactive-supports-focus -- the message field keeps the focus and names the option (`aria-activedescendant`); its keys choose
          <div
            key={row.path}
            id={`${listId}-${idx}`}
            role="option"
            aria-selected={idx === selected}
            className="cide-picker__row"
            data-testid={`agents-file-mention-${idx}`}
            onMouseMove={() => {
              if (pointerMoved()) setSelected(idx);
            }}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => pick(row)}
          >
            {row.isFolder ? (
              <Folder size={14} aria-hidden="true" />
            ) : (
              <File size={14} aria-hidden="true" />
            )}
            <span className="cide-picker__name">{row.isFolder ? `${row.name}/` : row.name}</span>
            {folder ? <span className="cide-picker__dir">{folder}</span> : null}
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
    fieldProps: projectId
      ? {
          'aria-autocomplete': 'list',
          'aria-haspopup': 'listbox',
          'aria-controls': open ? listId : undefined,
          'aria-activedescendant': open ? `${listId}-${selected}` : undefined,
        }
      : {},
  };
}
