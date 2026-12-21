import { ArrowDown, ArrowUp, Check, CircleAlert, X } from 'lucide-react';
import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from 'react';
import { Badge, Button, Chip, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';

export type SaveStatusState = 'idle' | 'saving' | 'saved' | 'error';

/**
 * The saves that share a Settings section's status line while they overlap. The line says "saving"
 * until the last of them settles and then "error" if any failed, so an earlier save's answer can
 * neither show "saved" over a newer save nor hide that a save failed.
 */
interface SaveBurst<TPatch extends object> {
  inFlight: number;
  sent: number;
  failed: boolean;
  /** Patches that failed, with the order they were sent in: what "Try again" sends. */
  failedPatches: { order: number; patch: TPatch }[];
  /** Other saves that failed, with the order they were started in: what "Try again" runs. */
  failedActions: { order: number; action: () => Promise<unknown> }[];
}

/**
 * Shared save-status state machine for Settings sections:
 * - tracks mounted lifetime (StrictMode-safe) so post-unmount answers neither call setState nor
 *   schedule an auto-hide timer;
 * - clears any pending "saved" timer on new saves and on unmount;
 * - keeps "saving" until the last overlapping save settles, then shows "error" if any failed;
 * - merges failed patches from the burst in send order when retrying;
 * - runs the burst's other failed saves (`runAction`) again in the order they were started in, so
 *   one "Try again" covers every save of the section that failed.
 */
export function useSaveStatus<TPatch extends object = Record<string, unknown>>(
  hideDelayMs = 2000,
) {
  const [status, setStatus] = useState<SaveStatusState>('idle');
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const mountedRef = useRef(true);
  const savesRef = useRef<SaveBurst<TPatch>>({
    inFlight: 0,
    sent: 0,
    failed: false,
    failedPatches: [],
    failedActions: [],
  });

  const clearSavedTimer = useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  useEffect(() => {
    mountedRef.current = true; // StrictMode runs the cleanup once before the real mount
    return () => {
      mountedRef.current = false;
      clearSavedTimer();
    };
  }, [clearSavedTimer]);

  const isMounted = useCallback(() => mountedRef.current, []);

  /** Starts a save on the status line; returns its place among the saves of this burst. */
  const beginSave = useCallback(() => {
    const saves = savesRef.current;
    if (saves.inFlight === 0) {
      saves.sent = 0;
      saves.failed = false;
      saves.failedPatches = [];
      saves.failedActions = [];
    }
    saves.inFlight += 1;
    clearSavedTimer();
    if (mountedRef.current) setStatus('saving');
    saves.sent += 1;
    return saves.sent;
  }, [clearSavedTimer]);

  /**
   * Ends a save. The status line changes only when the last save in flight has settled, and only
   * while the section is mounted: a save answered after unmount must not leave a timer behind.
   */
  const endSave = useCallback(
    (ok: boolean) => {
      const saves = savesRef.current;
      saves.inFlight = Math.max(0, saves.inFlight - 1);
      if (!ok) saves.failed = true;
      if (!mountedRef.current || saves.inFlight > 0) return;
      clearSavedTimer();
      if (saves.failed) {
        setStatus('error');
        return;
      }
      setStatus('saved');
      timerRef.current = setTimeout(() => {
        timerRef.current = null;
        if (mountedRef.current) setStatus('idle');
      }, hideDelayMs);
    },
    [clearSavedTimer, hideDelayMs],
  );

  /** Runs a patch save on the status line, recording failed patches in send order for retry. */
  const runPatch = useCallback(
    async (patch: TPatch, persist: (patch: TPatch) => Promise<unknown>) => {
      const order = beginSave();
      let ok = true;
      try {
        await persist(patch);
      } catch {
        ok = false;
        savesRef.current.failedPatches.push({ order, patch });
      }
      endSave(ok);
    },
    [beginSave, endSave],
  );

  /**
   * Runs a save that is not a patch (another method, a request worked out when it is sent) on the
   * status line. `action` rejects when the save failed; it is then kept, and "Try again" calls it
   * again, so it must send the save anew each time it is called.
   */
  const runAction = useCallback(
    async (action: () => Promise<unknown>) => {
      const order = beginSave();
      let ok = true;
      try {
        await action();
      } catch {
        ok = false;
        savesRef.current.failedActions.push({ order, action });
      }
      endSave(ok);
    },
    [beginSave, endSave],
  );

  /**
   * Retries what failed in the last burst as one new burst: the failed patches merged in send
   * order (a later one wins), then the failed actions in the order they were started in. A retry
   * that fails is kept for the next "Try again"; one that goes through is not sent again.
   */
  const retryFailed = useCallback(
    (persist: (patch: TPatch) => Promise<unknown>) => {
      // Copied first: the first save started below begins a new burst and empties both lists.
      const patches = [...savesRef.current.failedPatches].sort((a, b) => a.order - b.order);
      const actions = [...savesRef.current.failedActions].sort((a, b) => a.order - b.order);
      if (patches.length > 0) {
        const merged = Object.assign({}, ...patches.map((f) => f.patch)) as TPatch;
        void runPatch(merged, persist);
      }
      for (const { action } of actions) void runAction(action);
    },
    [runAction, runPatch],
  );

  return {
    status,
    isMounted,
    beginSave,
    endSave,
    runPatch,
    runAction,
    retryFailed,
  };
}

export function SettingsCard({
  title,
  description,
  headerRight,
  testId,
  dataCard,
  children,
}: {
  title: string;
  description?: string;
  headerRight?: ReactNode;
  testId?: string;
  dataCard?: string;
  children: ReactNode;
}) {
  const titleId = useId();
  return (
    <section
      className="sp-card"
      aria-labelledby={titleId}
      data-testid={testId}
      data-card={dataCard}
    >
      <header className="sp-card__head">
        <div className="sp-card__head-row">
          <h2 id={titleId} className="sp-card__title">
            {title}
          </h2>
          {headerRight}
        </div>
        {description ? <p className="settings-field-desc">{description}</p> : null}
      </header>
      {children}
    </section>
  );
}

export function SettingsSwitchRow({
  title,
  description,
  checked,
  onChange,
  disabled = false,
  testId,
  rowTestId,
  highlighted = false,
}: {
  title: string;
  description?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  testId?: string;
  rowTestId?: string;
  highlighted?: boolean;
}) {
  const titleId = useId();
  const descId = useId();
  return (
    <div
      className={`sheet-row sp-row ${highlighted ? 'settings-row--search-match' : ''}`.trim()}
      data-testid={rowTestId}
    >
      <div>
        <div id={titleId} className="settings-field-title">
          {title}
        </div>
        {description ? (
          <div id={descId} className="settings-field-desc">
            {description}
          </div>
        ) : null}
      </div>
      <div className="sp-row__control">
        <button
          type="button"
          role="switch"
          aria-checked={checked}
          aria-label={title}
          aria-labelledby={titleId}
          aria-describedby={description ? descId : undefined}
          disabled={disabled}
          data-testid={testId}
          className={`b-switch ${checked ? 'b-switch--on' : ''}`.trim()}
          onClick={() => {
            if (!disabled) onChange(!checked);
          }}
        >
          <span className="b-switch__track" aria-hidden="true">
            <span className="b-switch__thumb" />
          </span>
        </button>
      </div>
    </div>
  );
}

export function SettingsSaveStatus({
  status,
  onRetry,
  testId,
}: {
  status: SaveStatusState;
  onRetry?: () => void;
  testId?: string;
}) {
  const { t } = useI18n();
  if (status === 'idle') {
    return (
      <span
        className="sp-save-status"
        role="status"
        aria-live="polite"
        data-testid={testId}
      />
    );
  }
  return (
    <span
      className={`sp-save-status ${
        status === 'saved'
          ? 'sp-save-status--saved'
          : status === 'error'
            ? 'sp-save-status--error'
            : ''
      }`.trim()}
      role="status"
      aria-live="polite"
      data-testid={testId}
    >
      {status === 'saving' ? (
        <>
          <Spinner size={12} />
          <span>{t('settingsSaving')}</span>
        </>
      ) : null}
      {status === 'saved' ? (
        <>
          <Check size={13} aria-hidden="true" />
          <span>{t('settingsSaved')}</span>
        </>
      ) : null}
      {status === 'error' ? (
        <>
          <CircleAlert size={13} aria-hidden="true" />
          <span>{t('settingsSaveFailed')}</span>
          {onRetry ? (
            <Button type="button" variant="ghost" size="sm" onClick={onRetry}>
              {t('commonRetry')}
            </Button>
          ) : null}
        </>
      ) : null}
    </span>
  );
}

export function InlineConfirm({
  prompt,
  confirmLabel,
  cancelLabel,
  onConfirm,
  onCancel,
  testId,
  confirmTestId,
  cancelTestId,
  busy = false,
}: {
  prompt: string;
  confirmLabel: string;
  cancelLabel?: string;
  onConfirm: () => void;
  onCancel: () => void;
  testId?: string;
  confirmTestId?: string;
  cancelTestId?: string;
  busy?: boolean;
}) {
  const { t } = useI18n();
  const cancelRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    cancelRef.current?.focus();
  }, []);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onCancel();
    }
  };

  return (
    <div
      role="presentation"
      className="sp-confirm"
      data-testid={testId}
      onKeyDown={handleKeyDown}
    >
      <span>{prompt}</span>
      <Button
        type="button"
        variant="danger"
        size="sm"
        disabled={busy}
        data-testid={confirmTestId}
        onClick={onConfirm}
      >
        {confirmLabel}
      </Button>
      <Button
        ref={cancelRef}
        type="button"
        variant="ghost"
        size="sm"
        data-testid={cancelTestId}
        onClick={onCancel}
      >
        {cancelLabel ?? t('cancel')}
      </Button>
    </div>
  );
}

export function TokenField({
  items,
  onAdd,
  onRemove,
  placeholder,
  emptyText,
  inputTestId,
  addTestId,
  itemTestIdPrefix,
  removeTestIdPrefix,
  emptyTestId,
  mono = false,
  disabled = false,
  validate,
}: {
  items: string[];
  onAdd: (value: string) => void;
  onRemove: (value: string) => void;
  placeholder: string;
  emptyText?: string;
  inputTestId?: string;
  addTestId?: string;
  itemTestIdPrefix?: string;
  removeTestIdPrefix?: string;
  emptyTestId?: string;
  mono?: boolean;
  disabled?: boolean;
  validate?: (raw: string) => string | null;
}) {
  const { t } = useI18n();
  const [draft, setDraft] = useState('');
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const removeBtnRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());
  const errId = useId();

  const tryAdd = () => {
    if (disabled) return;
    const trimmed = draft.trim();
    if (!trimmed) return;
    if (validate) {
      const msg = validate(trimmed);
      if (msg) {
        setError(msg);
        return;
      }
    }
    const lower = trimmed.toLocaleLowerCase();
    if (items.some((existing) => existing.toLocaleLowerCase() === lower)) {
      setError(t('settingsTokenDuplicate', { name: trimmed }));
      return;
    }
    setError(null);
    onAdd(trimmed);
    setDraft('');
  };

  const handleRemove = (item: string, idx: number) => {
    if (disabled) return;
    const nextItem = items[idx + 1] ?? items[idx - 1];
    onRemove(item);
    requestAnimationFrame(() => {
      if (nextItem) {
        removeBtnRefs.current.get(nextItem)?.focus();
      } else {
        inputRef.current?.focus();
      }
    });
  };

  return (
    <div className="sp-tokens">
      {items.length === 0 ? (
        emptyText ? (
          <p className="sp-hint" data-testid={emptyTestId}>
            {emptyText}
          </p>
        ) : null
      ) : (
        // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- role=list on a ul without list markers keeps the list semantics in WebKit and VoiceOver, which drop them otherwise
        <ul className="sp-tokens__list" role="list">
          {items.map((item, idx) => (
            <li key={item}>
              <span
                className={`b-chip b-chip--neutral ${mono ? 'sp-field--mono' : ''}`.trim()}
                data-testid={itemTestIdPrefix ? `${itemTestIdPrefix}-${item}` : undefined}
              >
                <span>{item}</span>
                <button
                  ref={(el) => {
                    if (el) removeBtnRefs.current.set(item, el);
                    else removeBtnRefs.current.delete(item);
                  }}
                  type="button"
                  disabled={disabled}
                  className="sp-tokens__remove"
                  aria-label={t('settingsTokenRemove', { name: item })}
                  data-testid={removeTestIdPrefix ? `${removeTestIdPrefix}-${item}` : undefined}
                  onClick={() => handleRemove(item, idx)}
                >
                  <X size={12} aria-hidden="true" />
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}

      <div className="sp-tokens__add">
        <input
          ref={inputRef}
          type="text"
          className={`b-field ${mono ? 'sp-field--mono' : ''}`.trim()}
          placeholder={placeholder}
          aria-label={placeholder}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? errId : undefined}
          disabled={disabled}
          value={draft}
          data-testid={inputTestId}
          onChange={(e) => {
            setDraft(e.target.value);
            if (error) setError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              tryAdd();
            } else if (e.key === 'Backspace' && draft.length === 0 && items.length > 0) {
              const last = items[items.length - 1];
              if (last) removeBtnRefs.current.get(last)?.focus();
            }
          }}
        />
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={disabled || draft.trim().length === 0}
          data-testid={addTestId}
          onClick={tryAdd}
        >
          {t('add')}
        </Button>
      </div>
      {error ? (
        <div id={errId} className="sp-inline-error" role="alert">
          <CircleAlert size={13} aria-hidden="true" />
          <span>{error}</span>
        </div>
      ) : null}
    </div>
  );
}

export interface ReorderItemEntry {
  id: string;
  label: string;
  icon?: ReactNode;
  visible: boolean;
  locked?: boolean;
  disableToggle?: boolean;
  disableMove?: boolean;
  disableMoveUp?: boolean;
  disableMoveDown?: boolean;
}

export function ReorderList({
  items,
  ariaLabel,
  testIdPrefix,
  onMove,
  onToggle,
}: {
  items: ReorderItemEntry[];
  ariaLabel: string;
  testIdPrefix: string;
  onMove?: (id: string, direction: 'up' | 'down') => void;
  onToggle?: (id: string, visible: boolean) => void;
}) {
  const { t } = useI18n();
  const [announcement, setAnnouncement] = useState('');
  const upRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());
  const downRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());

  const handleMove = (index: number, direction: 'up' | 'down') => {
    if (!onMove) return;
    const item = items[index];
    if (!item || item.disableMove) return;
    if (direction === 'up' && item.disableMoveUp) return;
    if (direction === 'down' && item.disableMoveDown) return;
    const targetIdx = direction === 'up' ? index - 1 : index + 1;
    if (targetIdx < 0 || targetIdx >= items.length) return;
    onMove(item.id, direction);
    setAnnouncement(
      t('settingsMovedAnnounce', {
        name: item.label,
        pos: targetIdx + 1,
        total: items.length,
      }),
    );
    requestAnimationFrame(() => {
      const movedToStart = direction === 'up' && targetIdx === 0;
      const movedToEnd = direction === 'down' && targetIdx === items.length - 1;
      if (movedToStart) {
        downRefs.current.get(item.id)?.focus();
      } else if (movedToEnd) {
        upRefs.current.get(item.id)?.focus();
      } else if (direction === 'up') {
        upRefs.current.get(item.id)?.focus();
      } else {
        downRefs.current.get(item.id)?.focus();
      }
    });
  };

  return (
    <>
      <ol className="sp-reorder" aria-label={ariaLabel}>
        {items.map((item, idx) => {
          const isFirst = idx === 0;
          const isLast = idx === items.length - 1;
          const upDisabled = !onMove || isFirst || Boolean(item.disableMove || item.disableMoveUp);
          const downDisabled = !onMove || isLast || Boolean(item.disableMove || item.disableMoveDown);
          return (
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- the row reorders on Alt+Arrow and through its own buttons; the handler sees the keys of those buttons
            <li
              key={item.id}
              className={`sp-reorder__item ${!item.visible ? 'sp-reorder__item--off' : ''}`.trim()}
              data-testid={`${testIdPrefix}-${item.id}`}
              onKeyDown={(e) => {
                if (e.altKey && e.key === 'ArrowUp' && !upDisabled) {
                  e.preventDefault();
                  handleMove(idx, 'up');
                } else if (e.altKey && e.key === 'ArrowDown' && !downDisabled) {
                  e.preventDefault();
                  handleMove(idx, 'down');
                }
              }}
            >
              <span className="sp-reorder__icon" aria-hidden="true">
                {item.icon}
              </span>
              <span className="sp-reorder__label">
                <span>{item.label}</span>
                {item.locked ? <Chip kind="neutral">{t('settingsAlwaysShown')}</Chip> : null}
              </span>
              {onMove ? (
                <div className="sp-reorder__moves">
                  <Button
                    ref={(el) => {
                      if (el) upRefs.current.set(item.id, el);
                      else upRefs.current.delete(item.id);
                    }}
                    type="button"
                    variant="icon"
                    size="sm"
                    disabled={upDisabled}
                    icon={<ArrowUp size={14} />}
                    aria-label={t('settingsMoveUp', { name: item.label })}
                    data-testid={`${testIdPrefix}-${item.id}-up`}
                    onClick={() => handleMove(idx, 'up')}
                  />
                  <Button
                    ref={(el) => {
                      if (el) downRefs.current.set(item.id, el);
                      else downRefs.current.delete(item.id);
                    }}
                    type="button"
                    variant="icon"
                    size="sm"
                    disabled={downDisabled}
                    icon={<ArrowDown size={14} />}
                    aria-label={t('settingsMoveDown', { name: item.label })}
                    data-testid={`${testIdPrefix}-${item.id}-down`}
                    onClick={() => handleMove(idx, 'down')}
                  />
                </div>
              ) : (
                <span aria-hidden="true" />
              )}
              {onToggle && !item.locked ? (
                <button
                  type="button"
                  role="switch"
                  aria-checked={item.visible}
                  aria-label={t('settingsShowItem', { name: item.label })}
                  disabled={item.disableToggle}
                  data-testid={`${testIdPrefix}-${item.id}-toggle`}
                  className={`b-switch ${item.visible ? 'b-switch--on' : ''}`.trim()}
                  onClick={() => {
                    if (!item.disableToggle) onToggle(item.id, !item.visible);
                  }}
                >
                  <span className="b-switch__track" aria-hidden="true">
                    <span className="b-switch__thumb" />
                  </span>
                </button>
              ) : (
                <span aria-hidden="true" />
              )}
            </li>
          );
        })}
      </ol>
      <div className="sp-sr" aria-live="polite" aria-atomic="true">
        {announcement}
      </div>
    </>
  );
}

export type ModelDownloadState =
  | 'missing'
  | 'downloading'
  | 'paused'
  | 'verifying'
  | 'ready'
  | 'failed';

export function ModelDownloadBlock({
  modelName,
  sizeMb,
  state,
  progressPct,
  speedLabel,
  verified = false,
  errorMessage,
  testIdPrefix,
  onDownload,
  onPause,
  onResume,
  onCancel,
  onDelete,
}: {
  modelName: string;
  sizeMb: number;
  state: ModelDownloadState;
  progressPct: number;
  speedLabel?: string | null;
  verified?: boolean;
  errorMessage?: string | null;
  testIdPrefix: string;
  onDownload: () => void;
  onPause?: () => void;
  onResume?: () => void;
  onCancel: () => void;
  onDelete: () => void;
}) {
  const { t } = useI18n();
  const [confirmDelete, setConfirmDelete] = useState(false);
  const clampedPct = Math.max(0, Math.min(100, Math.round(progressPct)));
  const doneMb = Math.round((sizeMb * clampedPct) / 100);

  const badgeKind =
    state === 'ready' || state === 'verifying'
      ? 'success'
      : state === 'downloading'
        ? 'info'
        : state === 'failed'
          ? 'danger'
          : 'neutral';

  const badgeLabel =
    state === 'ready'
      ? t('mediaSetStatusReady')
      : state === 'downloading'
        ? t('mediaSetStatusDownloading')
        : state === 'paused'
          ? t('mediaSetStatusPaused')
          : state === 'verifying'
            ? t('mediaSetStatusVerifying')
            : state === 'failed'
              ? t('mediaSetStatusFailed')
              : t('mediaSetStatusMissing');

  const progressMeta = speedLabel
    ? t('mediaSetProgressSpeed', {
        done: `${doneMb} MB`,
        total: `${sizeMb} MB`,
        speed: speedLabel,
      })
    : t('mediaSetProgress', { done: `${doneMb} MB`, total: `${sizeMb} MB` });

  return (
    <div className="sp-model-block" data-state={state}>
      <div className="sp-model-block__top">
        <div className="sp-model-name">
          <Badge kind={badgeKind} data-testid={`${testIdPrefix}-status`}>
            {badgeLabel}
          </Badge>
          {state === 'ready' && verified ? (
            <span className="sp-model-block__verified" data-testid={`${testIdPrefix}-verified`}>
              <Check size={13} aria-hidden="true" />
              <span>{t('mediaSetVerified')}</span>
            </span>
          ) : null}
        </div>

        <div className="sp-row__control">
          {state === 'missing' || state === 'failed' ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              data-testid={`${testIdPrefix}-download`}
              onClick={onDownload}
            >
              {t('mediaSetDownload')}
            </Button>
          ) : null}

          {state === 'downloading' ? (
            <>
              {onPause ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid={`${testIdPrefix}-pause`}
                  onClick={onPause}
                >
                  {t('mediaSetPause')}
                </Button>
              ) : null}
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid={`${testIdPrefix}-cancel`}
                onClick={onCancel}
              >
                {t('mediaSetDownloadCancel')}
              </Button>
            </>
          ) : null}

          {state === 'paused' ? (
            <>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid={`${testIdPrefix}-resume`}
                onClick={onResume ?? onDownload}
              >
                {t('mediaSetResume')}
              </Button>
              {!confirmDelete ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid={`${testIdPrefix}-delete`}
                  onClick={() => setConfirmDelete(true)}
                >
                  {t('mediaSetDeleteModel')}
                </Button>
              ) : null}
            </>
          ) : null}

          {state === 'ready' && !confirmDelete ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid={`${testIdPrefix}-delete`}
              onClick={() => setConfirmDelete(true)}
            >
              {t('mediaSetDeleteModel')}
            </Button>
          ) : null}

          {(state === 'ready' || state === 'paused') && confirmDelete ? (
            <InlineConfirm
              prompt={t('mediaSetDeleteConfirm', { name: modelName })}
              confirmLabel={t('delete')}
              testId={`${testIdPrefix}-delete-confirm`}
              onConfirm={() => {
                setConfirmDelete(false);
                onDelete();
              }}
              onCancel={() => setConfirmDelete(false)}
            />
          ) : null}
        </div>
      </div>

      {state === 'downloading' || state === 'paused' || state === 'verifying' ? (
        <>
          <div
            className="sp-progress"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={clampedPct}
            aria-valuetext={state === 'verifying' ? t('mediaSetStatusVerifying') : progressMeta}
            aria-label={t('mediaSetProgressAria', { name: modelName })}
            data-testid={`${testIdPrefix}-progress`}
          >
            <div className="sp-progress__bar" style={{ width: `${clampedPct}%` }} />
          </div>
          <span className="sp-progress__meta">
            {state === 'verifying' ? t('mediaSetStatusVerifying') : progressMeta}
          </span>
        </>
      ) : null}

      {state === 'failed' && errorMessage ? (
        <div className="sp-inline-error" role="alert" data-testid={`${testIdPrefix}-error`}>
          <CircleAlert size={13} aria-hidden="true" />
          <span>{t('mediaSetDownloadFailed', { error: errorMessage })}</span>
          <Button type="button" variant="ghost" size="sm" onClick={onDownload}>
            {t('commonRetry')}
          </Button>
        </div>
      ) : null}
    </div>
  );
}
