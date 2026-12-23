import { Check, Lock, Plus, Search, X } from 'lucide-react';
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { Button, Chip, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { renderTaskStateGlyph, type TaskStateValue } from './TaskStatusMenu';
import { pointerMoved } from './pointerMoved';

export interface DependencyCandidateTask {
  blockId: string;
  taskId: string;
  title: string;
  pageTitle: string;
  status: TaskStateValue;
  dependsOn: string[];
  blocked?: boolean;
}

export interface TaskDependencyDialogProps {
  open: boolean;
  subjectTitle: string;
  subjectBlockId: string;
  subjectTaskId?: string;
  currentBlockerIds: string[];
  candidates: DependencyCandidateTask[];
  onAddBlocker: (candidate: DependencyCandidateTask) => void;
  onRemoveBlocker: (dependencyId: string) => void;
  onClose: () => void;
}

function wouldCreateCycle(
  subjectTaskId: string | undefined,
  candidateId: string,
  candidates: DependencyCandidateTask[],
): boolean {
  if (!subjectTaskId) return false;
  if (candidateId === subjectTaskId) return true;
  const byId = new Map<string, string[]>();
  for (const c of candidates) {
    if (c.taskId) byId.set(c.taskId, c.dependsOn);
  }
  const visited = new Set<string>();
  const stack = [candidateId];
  while (stack.length > 0) {
    const cur = stack.pop()!;
    if (cur === subjectTaskId) return true;
    if (visited.has(cur)) continue;
    visited.add(cur);
    for (const dep of byId.get(cur) ?? []) {
      stack.push(dep);
    }
  }
  return false;
}

export function TaskDependencyDialog({
  open,
  subjectTitle,
  subjectBlockId,
  subjectTaskId,
  currentBlockerIds,
  candidates,
  onAddBlocker,
  onRemoveBlocker,
  onClose,
}: TaskDependencyDialogProps) {
  const { t } = useI18n();
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  // Before the dialog can take a key, or what was typed since it appeared would be lost.
  useLayoutEffect(() => {
    if (!open) return;
    setQuery('');
    setActiveIndex(0);
    inputRef.current?.focus();
  }, [open, subjectBlockId]);

  const currentBlockers = useMemo(() => {
    return currentBlockerIds.map((depId) => {
      const found = candidates.find((c) => c.taskId === depId);
      return (
        found ?? {
          blockId: depId,
          taskId: depId,
          title: depId,
          pageTitle: '',
          status: 'todo' as TaskStateValue,
          dependsOn: [],
        }
      );
    });
  }, [currentBlockerIds, candidates]);

  const filteredCandidates = useMemo(() => {
    const q = query.trim().toLowerCase();
    return candidates.filter((c) => {
      if (!q) return true;
      return (
        c.title.toLowerCase().includes(q) ||
        c.taskId.toLowerCase().includes(q) ||
        c.pageTitle.toLowerCase().includes(q)
      );
    });
  }, [candidates, query]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  if (!open) return null;

  const isDisabledCandidate = (c: DependencyCandidateTask): boolean => {
    if (c.blockId === subjectBlockId) return true;
    if (c.taskId && wouldCreateCycle(subjectTaskId, c.taskId, candidates)) return true;
    return false;
  };

  const toggleCandidate = (c: DependencyCandidateTask) => {
    if (isDisabledCandidate(c)) return;
    if (c.taskId && currentBlockerIds.includes(c.taskId)) {
      onRemoveBlocker(c.taskId);
    } else {
      onAddBlocker(c);
    }
  };

  const handleSearchKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown' && filteredCandidates.length > 0) {
      event.preventDefault();
      setActiveIndex((prev) => (prev + 1) % filteredCandidates.length);
      return;
    }
    if (event.key === 'ArrowUp' && filteredCandidates.length > 0) {
      event.preventDefault();
      setActiveIndex((prev) => (prev - 1 + filteredCandidates.length) % filteredCandidates.length);
      return;
    }
    if (event.key === 'Enter' && filteredCandidates[activeIndex]) {
      event.preventDefault();
      toggleCandidate(filteredCandidates[activeIndex]!);
      return;
    }
    if (event.key === 'Backspace' && query.length === 0 && currentBlockerIds.length > 0) {
      event.preventDefault();
      const last = currentBlockerIds[currentBlockerIds.length - 1];
      if (last) onRemoveBlocker(last);
    }
  };

  const activeCandidate = filteredCandidates[activeIndex];
  const activeOptionId = activeCandidate ? `task-deps-opt-${activeCandidate.blockId}` : undefined;

  const renderStatusChip = (item: DependencyCandidateTask) => {
    if (item.status === 'done' || item.status === 'cancelled') {
      return <Chip kind="done">{t('taskDepsChipDone')}</Chip>;
    }
    if (item.blocked) {
      return (
        <span className="task-blocked-chip">
          <Lock size={11} aria-hidden="true" />
          {t('taskDepsChipBlocked')}
        </span>
      );
    }
    return <Chip kind="neutral">{t('taskDepsChipOpen')}</Chip>;
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('taskDepsTitle')}
      className="b-modal--task-deps"
    >
      <div className="task-deps" data-testid="task-deps-dialog">
        <div className="modal-header">
          <h2 className="modal-title">{t('taskDepsTitle')}</h2>
          <Button variant="ghost" size="sm" aria-label={t('close')} onClick={onClose}>
            <X size={16} />
          </Button>
        </div>

        <div className="task-deps__body">
          <div className="task-deps__subject">
            <span className="task-deps__subject-title">{subjectTitle}</span>
            {/* The subject gets no id from this dialog (a blocker without one does): its own is shown
                when the task has one, and nothing is promised when it has not. */}
            {subjectTaskId ? (
              <span className="task-deps__id" data-testid="task-deps-subject-id">
                {subjectTaskId}
              </span>
            ) : null}
          </div>

          <div className="task-deps__section-head">
            <span>{t('taskDepsBlockedBy')}</span>
            <span className="task-status-menu__count">{currentBlockers.length}</span>
          </div>

          {currentBlockers.length > 0 ? (
            <ul className="task-deps__list" data-testid="task-deps-current">
              {currentBlockers.map((blocker) => (
                <li key={blocker.taskId} className="task-deps__row">
                  {renderTaskStateGlyph(blocker.status)}
                  <span className="task-deps__row-title">{blocker.title}</span>
                  <span className="task-deps__id">{blocker.taskId}</span>
                  {blocker.pageTitle ? (
                    <span className="task-deps__row-page">{blocker.pageTitle}</span>
                  ) : null}
                  {renderStatusChip(blocker)}
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label={t('taskDepsRemoveAria', { title: blocker.title })}
                    data-testid={`task-deps-remove-${blocker.taskId}`}
                    onClick={() => onRemoveBlocker(blocker.taskId)}
                  >
                    <X size={14} />
                  </Button>
                </li>
              ))}
            </ul>
          ) : (
            <div className="task-deps__empty" data-testid="task-deps-current">
              {t('taskDepsNone')}
            </div>
          )}

          <div className="task-deps__search-wrap">
            <Search size={14} className="task-deps__search-icon" aria-hidden="true" />
            <input
              ref={inputRef}
              type="text"
              role="combobox"
              aria-expanded={filteredCandidates.length > 0}
              aria-controls="task-deps-results"
              aria-activedescendant={activeOptionId}
              className="b-field task-deps__search"
              value={query}
              placeholder={t('taskDepsSearchPlaceholder')}
              data-testid="task-deps-search"
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={handleSearchKeyDown}
            />
          </div>

          <div id="task-deps-results" role="listbox" className="task-deps__results">
            {filteredCandidates.length === 0 ? (
              <div className="task-deps__empty">{t('taskDepsNoResults')}</div>
            ) : (
              filteredCandidates.map((candidate, idx) => {
                const disabled = isDisabledCandidate(candidate);
                const selected = Boolean(
                  candidate.taskId && currentBlockerIds.includes(candidate.taskId),
                );
                const keyId = candidate.taskId || candidate.blockId;
                return (
                    <button
                      key={candidate.blockId}
                      id={`task-deps-opt-${candidate.blockId}`}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      aria-disabled={disabled || undefined}
                      data-testid={`task-deps-option-${keyId}`}
                      className={`task-deps__row task-deps__row--option${idx === activeIndex ? ' task-deps__row--active' : ''}`}
                      onMouseMove={() => {
                        if (pointerMoved()) setActiveIndex(idx);
                      }}
                      onClick={() => toggleCandidate(candidate)}
                    >
                      {renderTaskStateGlyph(candidate.status)}
                      <span className="task-deps__row-title">{candidate.title}</span>
                      {candidate.taskId ? (
                        <span className="task-deps__id">{candidate.taskId}</span>
                      ) : null}
                      {candidate.pageTitle ? (
                        <span className="task-deps__row-page">{candidate.pageTitle}</span>
                      ) : null}
                      {disabled ? (
                        <span className="eo-menu__hint eo-menu__hint--faint">
                          {t('taskDepsCycle')}
                        </span>
                      ) : (
                        <>
                          {renderStatusChip(candidate)}
                          <span className={selected ? 'eo-menu__check' : 'eo-menu__icon'} aria-hidden="true">
                            {selected ? <Check size={14} /> : <Plus size={14} />}
                          </span>
                        </>
                      )}
                    </button>
                );
              })
            )}
          </div>
        </div>

        <div className="task-deps__footer">
          <span className="task-deps__hint">{t('taskDepsHint')}</span>
          <Button variant="primary" size="sm" data-testid="task-deps-done" onClick={onClose}>
            {t('taskDepsDone')}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
