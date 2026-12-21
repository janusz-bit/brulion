import { Check } from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { Badge, Button, Kbd } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ConflictHunkDto } from '@/rpc';

export type HunkChoiceKind = 'local' | 'remote' | 'both' | 'edit';

export interface HunkSelection {
  kind: HunkChoiceKind;
  editedText?: string;
}

export type HunkSelections = Record<number, HunkSelection>;

export function resolveHunkLines(hunk: ConflictHunkDto, sel?: HunkSelection): string[] | null {
  if (hunk.kind === 'ok') {
    return hunk.lines ?? [];
  }
  if (!sel) return null;
  const local = hunk.local ?? [];
  const remote = hunk.remote ?? [];
  switch (sel.kind) {
    case 'local':
      return local;
    case 'remote':
      return remote;
    case 'both':
      return [...local, ...remote];
    case 'edit': {
      const text = sel.editedText ?? '';
      return text.length === 0 ? [] : text.split('\n');
    }
  }
}

export function assembleMergedContent(
  hunks: ConflictHunkDto[],
  selections: HunkSelections,
): string | null {
  const out: string[] = [];
  let conflictIdx = 0;
  for (const hunk of hunks) {
    if (hunk.kind === 'ok') {
      out.push(...(hunk.lines ?? []));
    } else {
      const lines = resolveHunkLines(hunk, selections[conflictIdx]);
      if (lines === null) return null;
      out.push(...lines);
      conflictIdx += 1;
    }
  }
  return out.join('\n');
}

export interface BMergeViewProps {
  hunks: ConflictHunkDto[];
  localUpdatedAt: string;
  remoteUpdatedAt: string;
  selections: HunkSelections;
  onChangeSelections: (updater: (prev: HunkSelections) => HunkSelections) => void;
  focusConflictIndex?: number | null;
  onSaveShortcut?: () => void;
}

export function BMergeView({
  hunks,
  localUpdatedAt,
  remoteUpdatedAt,
  selections,
  onChangeSelections,
  focusConflictIndex,
  onSaveShortcut,
}: BMergeViewProps) {
  const { t, tp } = useI18n();
  const [showPreview, setShowPreview] = useState(false);
  const [expandedContexts, setExpandedContexts] = useState<Record<number, boolean>>({});
  const [editingHunk, setEditingHunk] = useState<number | null>(null);
  const [editDraft, setEditDraft] = useState('');
  const [activeConflictIdx, setActiveConflictIdx] = useState(0);

  const hunkRefs = useRef<Record<number, HTMLDivElement | null>>({});
  const editorRefs = useRef<Record<number, HTMLTextAreaElement | null>>({});

  const indexed = useMemo(() => {
    let lineCursor = 1;
    let conflictCounter = 0;
    let contextCounter = 0;
    return hunks.map((hunk, rawIdx) => {
      if (hunk.kind === 'ok') {
        const lines = hunk.lines ?? [];
        const startLine = lineCursor;
        lineCursor += lines.length;
        const ctxIdx = contextCounter;
        contextCounter += 1;
        return { rawIdx, hunk, startLine, endLine: startLine + Math.max(0, lines.length - 1), ctxIdx, conflictIdx: -1 };
      }
      const cIdx = conflictCounter;
      conflictCounter += 1;
      const span = Math.max(
        (hunk.local ?? []).length,
        (hunk.remote ?? []).length,
        (hunk.base ?? []).length,
        1,
      );
      const startLine = lineCursor;
      lineCursor += span;
      return { rawIdx, hunk, startLine, endLine: startLine + span - 1, ctxIdx: -1, conflictIdx: cIdx };
    });
  }, [hunks]);

  const conflictEntries = useMemo(
    () => indexed.filter((item) => item.conflictIdx >= 0),
    [indexed],
  );
  const totalConflicts = conflictEntries.length;
  const resolvedCount = useMemo(
    () => conflictEntries.filter((c) => Boolean(selections[c.conflictIdx])).length,
    [conflictEntries, selections],
  );
  const progressPct = totalConflicts > 0 ? Math.round((resolvedCount / totalConflicts) * 100) : 100;

  const focusHunk = useCallback((idx: number) => {
    setActiveConflictIdx(idx);
    const el = hunkRefs.current[idx];
    if (el) {
      el.focus();
      if (typeof el.scrollIntoView === 'function') {
        el.scrollIntoView({ block: 'nearest' });
      }
    }
  }, []);

  useEffect(() => {
    if (typeof focusConflictIndex === 'number' && focusConflictIndex >= 0) {
      focusHunk(focusConflictIndex);
    }
  }, [focusConflictIndex, focusHunk]);

  const pickChoice = useCallback(
    (cIdx: number, kind: Exclude<HunkChoiceKind, 'edit'>) => {
      setEditingHunk((prev) => (prev === cIdx ? null : prev));
      onChangeSelections((prev) => ({
        ...prev,
        [cIdx]: { kind },
      }));
    },
    [onChangeSelections],
  );

  const openEditor = useCallback(
    (cIdx: number, hunk: ConflictHunkDto) => {
      const existing = selections[cIdx];
      let initial: string;
      if (existing?.kind === 'edit') {
        initial = existing.editedText ?? '';
      } else if (existing) {
        initial = (resolveHunkLines(hunk, existing) ?? []).join('\n');
      } else {
        initial = [...(hunk.local ?? []), ...(hunk.remote ?? [])].join('\n');
      }
      setEditDraft(initial);
      setEditingHunk(cIdx);
      setActiveConflictIdx(cIdx);
      window.requestAnimationFrame(() => {
        editorRefs.current[cIdx]?.focus();
      });
    },
    [selections],
  );

  const applyEdit = useCallback(
    (cIdx: number) => {
      onChangeSelections((prev) => ({
        ...prev,
        [cIdx]: { kind: 'edit', editedText: editDraft },
      }));
      setEditingHunk(null);
      window.requestAnimationFrame(() => {
        hunkRefs.current[cIdx]?.focus();
      });
    },
    [editDraft, onChangeSelections],
  );

  const applyAllUnresolved = useCallback(
    (kind: 'local' | 'remote') => {
      onChangeSelections((prev) => {
        const next = { ...prev };
        for (const item of conflictEntries) {
          if (!next[item.conflictIdx]) {
            next[item.conflictIdx] = { kind };
          }
        }
        return next;
      });
    },
    [conflictEntries, onChangeSelections],
  );

  const handleContainerKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const target = event.target instanceof HTMLElement ? event.target : null;
    const isInput = Boolean(
      target && (target.tagName === 'TEXTAREA' || target.tagName === 'INPUT'),
    );
    const mod = event.ctrlKey || event.metaKey;

    if (mod && event.key.toLowerCase() === 's') {
      event.preventDefault();
      onSaveShortcut?.();
      return;
    }

    if (isInput || totalConflicts === 0) return;

    const lower = event.key.toLowerCase();
    if (lower === 'j' || (event.altKey && event.key === 'ArrowDown')) {
      event.preventDefault();
      focusHunk((activeConflictIdx + 1) % totalConflicts);
      return;
    }
    if (lower === 'k' || (event.altKey && event.key === 'ArrowUp')) {
      event.preventDefault();
      focusHunk((activeConflictIdx - 1 + totalConflicts) % totalConflicts);
      return;
    }
    if (lower === 'n') {
      event.preventDefault();
      const dir = event.shiftKey ? -1 : 1;
      for (let step = 1; step <= totalConflicts; step += 1) {
        const candidate = (activeConflictIdx + dir * step + totalConflicts) % totalConflicts;
        if (!selections[candidate]) {
          focusHunk(candidate);
          return;
        }
      }
      return;
    }
    const activeEntry = conflictEntries[activeConflictIdx];
    if (!activeEntry) return;
    if (event.key === '1') {
      event.preventDefault();
      pickChoice(activeEntry.conflictIdx, 'local');
    } else if (event.key === '2') {
      event.preventDefault();
      pickChoice(activeEntry.conflictIdx, 'remote');
    } else if (event.key === '3') {
      event.preventDefault();
      pickChoice(activeEntry.conflictIdx, 'both');
    } else if (lower === 'e') {
      event.preventDefault();
      openEditor(activeEntry.conflictIdx, activeEntry.hunk);
    }
  };

  const selectionLabel = (sel?: HunkSelection) => {
    if (!sel) return t('conflictsMergeHunkUnresolved');
    switch (sel.kind) {
      case 'local':
        return t('conflictsMergePickLocal');
      case 'remote':
        return t('conflictsMergePickRemote');
      case 'both':
        return t('conflictsMergePickBoth');
      case 'edit':
        return t('conflictsMergePickedEdited');
    }
  };

  return (
    <div
      role="presentation"
      className={`b-merge ${showPreview ? 'b-merge--with-preview' : ''}`.trim()}
      data-testid="conflict-merge-view"
      onKeyDown={handleContainerKeyDown}
    >
      <div className="b-merge__main">
        <div className="b-merge__toolbar">
          <span
            className="voice-meta"
            aria-live="polite"
            data-testid="conflict-merge-progress"
          >
            {tp('conflictsMergeProgress', totalConflicts, { done: resolvedCount })}
          </span>
          <div
            className="b-merge__progress"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={totalConflicts}
            aria-valuenow={resolvedCount}
          >
            <div
              className={`b-merge__progress-fill ${resolvedCount === totalConflicts ? 'b-merge__progress-fill--done' : ''}`.trim()}
              style={{ width: `${progressPct}%` }}
            />
          </div>
          <Button
            variant="ghost"
            size="sm"
            data-testid="conflict-merge-all-local-btn"
            onClick={() => applyAllUnresolved('local')}
          >
            {t('conflictsMergeAllLocal')}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            data-testid="conflict-merge-all-remote-btn"
            onClick={() => applyAllUnresolved('remote')}
          >
            {t('conflictsMergeAllRemote')}
          </Button>
          <label className="inspector-graph-check">
            <input
              type="checkbox"
              className="b-switch"
              data-testid="conflict-merge-preview-toggle"
              checked={showPreview}
              onChange={(e) => setShowPreview(e.target.checked)}
            />
            <span>{t('conflictsMergePreviewToggle')}</span>
          </label>
        </div>

        {indexed.map((item) => {
          if (item.hunk.kind === 'ok') {
            const lines = item.hunk.lines ?? [];
            if (lines.length === 0) return null;
            const autoOpen = lines.length <= 3;
            const expanded = expandedContexts[item.ctxIdx] ?? autoOpen;
            return (
              <div key={`ctx-${item.rawIdx}`}>
                <button
                  type="button"
                  className="b-merge__context"
                  aria-expanded={expanded}
                  data-testid={`conflict-merge-context-${item.ctxIdx}`}
                  onClick={() =>
                    setExpandedContexts((prev) => ({
                      ...prev,
                      [item.ctxIdx]: !expanded,
                    }))
                  }
                >
                  <span>⋯ {tp('conflictsMergeContext', lines.length)}</span>
                  <span>
                    {expanded
                      ? t('conflictsMergeContextCollapse')
                      : t('conflictsMergeContextExpand')}
                  </span>
                </button>
                {expanded ? (
                  <div className="b-merge__context-lines">
                    {lines.map((line, lIdx) => (
                      <div key={lIdx} className="b-merge__line">
                        <span aria-hidden="true"> </span>
                        <span className="b-merge__lineno">{item.startLine + lIdx}</span>
                        <span>{line}</span>
                      </div>
                    ))}
                  </div>
                ) : null}
              </div>
            );
          }

          const cIdx = item.conflictIdx;
          const sel = selections[cIdx];
          const isResolved = Boolean(sel);
          const isEditing = editingHunk === cIdx;
          const baseLines = item.hunk.base ?? [];
          const localLines = item.hunk.local ?? [];
          const remoteLines = item.hunk.remote ?? [];
          const localSet = new Set(localLines);
          const remoteSet = new Set(remoteLines);
          const removedFromLocal = baseLines.filter((l) => !localSet.has(l));
          const removedFromRemote = baseLines.filter((l) => !remoteSet.has(l));

          const statusText = selectionLabel(sel);
          const localDimmed = isResolved && sel?.kind === 'remote';
          const remoteDimmed = isResolved && sel?.kind === 'local';

          return (
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- the handler only keeps the click from reaching the editor line or card under it; it is not an action
            <div
              key={`hunk-${item.rawIdx}`}
              ref={(el) => {
                hunkRefs.current[cIdx] = el;
              }}
              role="group"
              // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
              tabIndex={0}
              aria-label={t('conflictsMergeHunkAria', {
                n: cIdx + 1,
                total: totalConflicts,
                state: statusText,
              })}
              className={`b-merge__hunk ${isResolved ? 'b-merge__hunk--resolved' : ''}`.trim()}
              data-testid={`conflict-hunk-${cIdx}`}
              onFocus={() => setActiveConflictIdx(cIdx)}
            >
              <div className="b-merge__hunk-head">
                <span className="voice-meta">
                  {t('conflictsMergeHunkTitle', {
                    n: cIdx + 1,
                    total: totalConflicts,
                    from: item.startLine,
                    to: item.endLine,
                  })}
                </span>
                <Badge
                  kind={isResolved ? 'success' : 'info'}
                  data-testid={`conflict-hunk-status-${cIdx}`}
                >
                  {isResolved ? <Check size={11} aria-hidden="true" /> : null}
                  <span>{statusText}</span>
                </Badge>
              </div>

              {baseLines.length > 0 ? (
                <details className="b-merge__side b-merge__side--base">
                  <summary className="b-merge__side-label">
                    {t('conflictsMergeSideBase')}
                  </summary>
                  {baseLines.map((line, lIdx) => (
                    <div key={lIdx} className="b-merge__line">
                      <span aria-hidden="true"> </span>
                      <span className="b-merge__lineno">{item.startLine + lIdx}</span>
                      <span>{line}</span>
                    </div>
                  ))}
                </details>
              ) : null}

              <div
                className={`b-merge__side b-merge__side--local ${localDimmed ? 'b-merge__side--dimmed' : ''}`.trim()}
              >
                <div className="b-merge__side-label">
                  {sel?.kind === 'local' || sel?.kind === 'both' ? (
                    <Check size={12} aria-hidden="true" />
                  ) : null}
                  <span>{t('conflictsMergeSideLocal')}</span>
                  <span className="voice-meta">· {localUpdatedAt}</span>
                </div>
                {localLines.length === 0 ? (
                  <div className="b-merge__side-empty">{t('conflictsMergeSideEmpty')}</div>
                ) : (
                  localLines.map((line, lIdx) => (
                    <div key={lIdx} className="b-merge__line">
                      <span className="b-merge__marker--add" aria-hidden="true">
                        +
                      </span>
                      <span className="b-merge__lineno">{item.startLine + lIdx}</span>
                      <span>{line}</span>
                    </div>
                  ))
                )}
                {removedFromLocal.map((line, lIdx) => (
                  <div key={`del-l-${lIdx}`} className="b-merge__line b-merge__line--del">
                    <span className="b-merge__marker--del" aria-hidden="true">
                      −
                    </span>
                    <span className="b-merge__lineno">·</span>
                    <span>{line}</span>
                  </div>
                ))}
              </div>

              <div
                className={`b-merge__side b-merge__side--remote ${remoteDimmed ? 'b-merge__side--dimmed' : ''}`.trim()}
              >
                <div className="b-merge__side-label">
                  {sel?.kind === 'remote' || sel?.kind === 'both' ? (
                    <Check size={12} aria-hidden="true" />
                  ) : null}
                  <span>{t('conflictsMergeSideRemote')}</span>
                  <span className="voice-meta">· {remoteUpdatedAt}</span>
                </div>
                {remoteLines.length === 0 ? (
                  <div className="b-merge__side-empty">{t('conflictsMergeSideEmpty')}</div>
                ) : (
                  remoteLines.map((line, lIdx) => (
                    <div key={lIdx} className="b-merge__line">
                      <span className="b-merge__marker--remote" aria-hidden="true">
                        ~
                      </span>
                      <span className="b-merge__lineno">{item.startLine + lIdx}</span>
                      <span>{line}</span>
                    </div>
                  ))
                )}
                {removedFromRemote.map((line, lIdx) => (
                  <div key={`del-r-${lIdx}`} className="b-merge__line b-merge__line--del">
                    <span className="b-merge__marker--del" aria-hidden="true">
                      −
                    </span>
                    <span className="b-merge__lineno">·</span>
                    <span>{line}</span>
                  </div>
                ))}
              </div>

              <div
                className="b-merge__actions"
                role="radiogroup"
                aria-label={t('conflictsMergeHunkChoose')}
              >
                <button
                  type="button"
                  role="radio"
                  aria-checked={sel?.kind === 'local'}
                  className="b-merge__choice"
                  data-testid={`conflict-hunk-${cIdx}-local`}
                  onClick={() => pickChoice(cIdx, 'local')}
                >
                  <span>{t('conflictsMergePickLocal')}</span>
                  <Kbd>1</Kbd>
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={sel?.kind === 'remote'}
                  className="b-merge__choice"
                  data-testid={`conflict-hunk-${cIdx}-remote`}
                  onClick={() => pickChoice(cIdx, 'remote')}
                >
                  <span>{t('conflictsMergePickRemote')}</span>
                  <Kbd>2</Kbd>
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={sel?.kind === 'both'}
                  title={t('conflictsMergeBothHint')}
                  className="b-merge__choice"
                  data-testid={`conflict-hunk-${cIdx}-both`}
                  onClick={() => pickChoice(cIdx, 'both')}
                >
                  <span>{t('conflictsMergePickBoth')}</span>
                  <Kbd>3</Kbd>
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={sel?.kind === 'edit' || isEditing}
                  className="b-merge__choice"
                  data-testid={`conflict-hunk-${cIdx}-edit`}
                  onClick={() => openEditor(cIdx, item.hunk)}
                >
                  <span>{t('conflictsMergePickEdit')}</span>
                  <Kbd>E</Kbd>
                </button>
              </div>

              {isEditing ? (
                <div className="b-merge__editor-wrap">
                  <textarea
                    ref={(el) => {
                      editorRefs.current[cIdx] = el;
                    }}
                    className="b-merge__editor"
                    data-testid={`conflict-hunk-${cIdx}-editor`}
                    aria-label={t('conflictsMergeEditAria', { n: cIdx + 1 })}
                    spellCheck={false}
                    rows={Math.min(16, Math.max(4, editDraft.split('\n').length + 1))}
                    value={editDraft}
                    onChange={(e) => setEditDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                        e.preventDefault();
                        e.stopPropagation();
                        applyEdit(cIdx);
                      } else if (e.key === 'Escape') {
                        e.preventDefault();
                        e.stopPropagation();
                        setEditingHunk(null);
                        hunkRefs.current[cIdx]?.focus();
                      }
                    }}
                  />
                  <div className="b-merge__editor-bar">
                    <Button
                      variant="secondary"
                      size="sm"
                      data-testid={`conflict-hunk-${cIdx}-edit-apply`}
                      onClick={() => applyEdit(cIdx)}
                    >
                      {t('conflictsMergeEditApply')}
                    </Button>
                    <Button
                      variant="ghost"
                      size="sm"
                      data-testid={`conflict-hunk-${cIdx}-edit-cancel`}
                      onClick={() => setEditingHunk(null)}
                    >
                      {t('conflictsMergeEditCancel')}
                    </Button>
                    <span className="settings-field-desc">
                      {t('conflictsMergeEditEmptyHint')}
                    </span>
                  </div>
                </div>
              ) : null}
            </div>
          );
        })}
      </div>

      {showPreview ? (
        <aside
          className="b-merge__preview"
          aria-label={t('conflictsMergePreviewTitle')}
          data-testid="conflict-merge-preview"
        >
          <div className="b-merge__preview-title">{t('conflictsMergePreviewTitle')}</div>
          {indexed.map((item) => {
            if (item.hunk.kind === 'ok') {
              return (item.hunk.lines ?? []).map((line, lIdx) => (
                <div key={`p-${item.rawIdx}-${lIdx}`} className="b-merge__preview-line">
                  {line || ' '}
                </div>
              ));
            }
            const lines = resolveHunkLines(item.hunk, selections[item.conflictIdx]);
            if (lines === null) {
              return (
                <button
                  key={`p-pending-${item.rawIdx}`}
                  type="button"
                  className="b-merge__preview-pending"
                  onClick={() => focusHunk(item.conflictIdx)}
                >
                  {t('conflictsMergePreviewPending', { n: item.conflictIdx + 1 })}
                </button>
              );
            }
            return lines.map((line, lIdx) => (
              <div
                key={`p-res-${item.rawIdx}-${lIdx}`}
                className="b-merge__preview-line b-merge__preview-line--merged"
              >
                {line || ' '}
              </div>
            ));
          })}
        </aside>
      ) : null}
    </div>
  );
}
