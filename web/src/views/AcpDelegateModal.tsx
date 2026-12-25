import { useEffect, useId, useMemo, useRef, useState, type FormEvent } from 'react';
import { createPortal } from 'react-dom';
import { GitBranch, GitFork, Terminal, X } from 'lucide-react';
import { Badge, Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { AcpAgentInfoDto, AgentThread } from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useOverlay } from '@/shell/overlayStack';
import { DiscardConfirm, useDiscardConfirm } from '@/shell/useDiscardConfirm';
import { AgentsNotesAccessToggle, threadHasVaultAccess } from './agentsUnified';

export interface AcpDelegateSubmitPayload {
  targetAgentId: string;
  prompt: string;
  notesAccess: boolean;
  envMode: 'same' | 'worktree';
  baseBranch?: string;
}

export interface AcpDelegateModalProps {
  open: boolean;
  onClose: () => void;
  parentThread: AgentThread;
  fromMessageId?: string;
  initialPrompt?: string;
  agents: AcpAgentInfoDto[];
  defaultAgentId?: string;
  branches?: string[];
  isCodeProject: boolean;
  onSubmit: (payload: AcpDelegateSubmitPayload) => Promise<void>;
  /** Hears each change of the task. */
  onPrompt?: (prompt: string) => void;
}

function pickDefaultTargetAgentId(
  agents: AcpAgentInfoDto[],
  parentAgentId: string | undefined,
  defaultAgentId: string | undefined,
): string {
  if (defaultAgentId && agents.some((a) => a.id === defaultAgentId)) {
    return defaultAgentId;
  }
  const differentInstalled = agents.find((a) => a.installed && a.id !== parentAgentId);
  if (differentInstalled) return differentInstalled.id;
  const firstInstalled = agents.find((a) => a.installed);
  if (firstInstalled) return firstInstalled.id;
  const differentAny = agents.find((a) => a.id !== parentAgentId);
  if (differentAny) return differentAny.id;
  return agents[0]?.id ?? '';
}

export function AcpDelegateModal({
  open,
  onClose,
  parentThread,
  fromMessageId,
  initialPrompt = '',
  agents,
  defaultAgentId,
  branches = [],
  isCodeProject,
  onSubmit,
  onPrompt,
}: AcpDelegateModalProps) {
  const { t } = useI18n();
  const titleId = useId();
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  const selectableAgents = useMemo(() => {
    const installed = agents.filter((a) => a.installed);
    return installed.length > 0 ? installed : agents;
  }, [agents]);

  const [targetAgentId, setTargetAgentId] = useState(() =>
    pickDefaultTargetAgentId(selectableAgents, parentThread.acpAgentId, defaultAgentId),
  );
  const [prompt, setPrompt] = useState(initialPrompt);
  const [notesAccess, setNotesAccess] = useState(() => threadHasVaultAccess(parentThread));
  const [envMode, setEnvMode] = useState<'same' | 'worktree'>('same');
  const [baseBranch, setBaseBranch] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const wasOpenRef = useRef(false);
  const initializedParentIdRef = useRef<string | null>(null);
  const initInputsRef = useRef({
    parentThread,
    initialPrompt,
    defaultAgentId,
    selectableAgents,
  });
  initInputsRef.current = {
    parentThread,
    initialPrompt,
    defaultAgentId,
    selectableAgents,
  };

  useEffect(() => {
    if (!open) {
      wasOpenRef.current = false;
      initializedParentIdRef.current = null;
      return;
    }
    const justOpened = !wasOpenRef.current;
    const parentChanged = initializedParentIdRef.current !== parentThread.id;
    if (!justOpened && !parentChanged) return;
    wasOpenRef.current = true;
    initializedParentIdRef.current = parentThread.id;
    const {
      parentThread: currentParent,
      initialPrompt: currentInitialPrompt,
      defaultAgentId: currentDefaultAgentId,
      selectableAgents: currentSelectableAgents,
    } = initInputsRef.current;
    setTargetAgentId(
      pickDefaultTargetAgentId(
        currentSelectableAgents,
        currentParent.acpAgentId,
        currentDefaultAgentId,
      ),
    );
    setPrompt(currentInitialPrompt);
    setNotesAccess(threadHasVaultAccess(currentParent));
    setEnvMode('same');
    setBaseBranch('');
    setError(null);
    setSubmitting(false);
  }, [open, parentThread.id]);

  // If agents finish discovering after the modal opens (or the chosen agent is removed),
  // reconcile targetAgentId without touching the user's prompt or other options.
  useEffect(() => {
    if (!open) return;
    setTargetAgentId((prev) => {
      if (prev && selectableAgents.some((a) => a.id === prev)) {
        return prev;
      }
      return pickDefaultTargetAgentId(
        selectableAgents,
        initInputsRef.current.parentThread.acpAgentId,
        initInputsRef.current.defaultAgentId,
      );
    });
  }, [open, selectableAgents]);

  // (Also a task that came with `/delegate`: the composer it was typed in is empty by now.)
  const discard = useDiscardConfirm({
    dirty: prompt.trim() !== '',
    open,
    busy: submitting,
    scopeRef: dialogRef,
    fallbackFocusRef: textareaRef,
    onDiscard: onClose,
  });
  const handleEscape = () => {
    if (!discard.handleEscape()) onClose();
  };

  useAndroidBackHandler(open, BACK_PRIORITY.MODAL, handleEscape);
  useOverlay(open, {
    blocking: true,
    onEscape: handleEscape,
  });

  useEffect(() => {
    if (!open) return;
    const prev = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (textareaRef.current) {
      textareaRef.current.focus();
    } else if (dialogRef.current) {
      dialogRef.current.focus();
    }
    return () => {
      if (prev && prev.isConnected) {
        prev.focus();
      }
    };
  }, [open]);

  if (!open) return null;

  const submitTask = async () => {
    const trimmedPrompt = prompt.trim();
    if (!targetAgentId || !trimmedPrompt || submitting) return;
    setError(null);
    discard.reset();
    setSubmitting(true);
    try {
      await onSubmit({
        targetAgentId,
        prompt: trimmedPrompt,
        notesAccess,
        envMode: isCodeProject ? envMode : 'same',
        ...(isCodeProject && envMode === 'worktree' && baseBranch ? { baseBranch } : {}),
      });
      onCloseRef.current();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleFormSubmit = (event: FormEvent) => {
    event.preventDefault();
    void submitTask();
  };

  const node = (
    <div
      className="b-modal-backdrop acp-delegate-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          // (The press would take the focus from the answer to the question.)
          event.preventDefault();
          handleEscape();
        }
      }}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        className="b-modal acp-delegate-modal"
        data-testid="acp-delegate-modal"
      >
        <header className="b-modal__header acp-delegate-modal__header">
          <div className="acp-delegate-modal__heading">
            <h2 id={titleId} className="b-modal__title acp-delegate-modal__title">
              <GitFork size={16} aria-hidden="true" />
              <span>{t('agentsDelegateTitle')}</span>
            </h2>
            <p className="acp-delegate-modal__subtitle voice-meta">
              {t('agentsDelegatedFromBadge')}: {parentThread.title}
              {fromMessageId ? ` (#${fromMessageId.slice(0, 8)})` : ''}
            </p>
          </div>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="acp-delegate-close-btn"
            aria-label={t('close')}
            disabled={submitting}
            icon={<X size={16} aria-hidden="true" />}
            onClick={discard.requestClose}
          />
        </header>

        <form className="b-modal__body acp-delegate-modal__body" onSubmit={handleFormSubmit}>
          {error ? (
            <div className="acp-delegate-modal__error" role="alert" data-testid="acp-delegate-error">
              {error}
            </div>
          ) : null}

          <fieldset className="acp-delegate-field">
            <legend className="acp-delegate-field__label">{t('agentsDelegateAgentLabel')}</legend>
            {selectableAgents.length === 0 ? (
              <p className="voice-meta">{t('agentsAcpNoInstalledHint')}</p>
            ) : (
              <div className="acp-delegate-agents" role="group" aria-label={t('agentsDelegateAgentLabel')}>
                {selectableAgents.map((agent) => {
                  const selected = agent.id === targetAgentId;
                  return (
                    <button
                      key={agent.id}
                      type="button"
                      className={`acp-delegate-agent-pill ${selected ? 'acp-delegate-agent-pill--selected' : ''}`.trim()}
                      data-testid={`acp-delegate-agent-${agent.id}`}
                      aria-pressed={selected}
                      disabled={submitting}
                      onClick={() => setTargetAgentId(agent.id)}
                    >
                      <Terminal size={13} aria-hidden="true" />
                      <span>{agent.name}</span>
                      <Badge kind={agent.installed ? 'success' : 'neutral'}>
                        {agent.installed
                          ? t('agentsAcpInstalledBadge')
                          : t('agentsAcpMissingBadge')}
                      </Badge>
                    </button>
                  );
                })}
              </div>
            )}
          </fieldset>

          <label className="acp-delegate-field">
            <span className="acp-delegate-field__label">{t('agentsDelegatePromptLabel')}</span>
            <textarea
              ref={textareaRef}
              className="b-field acp-delegate-textarea"
              data-testid="acp-delegate-prompt-input"
              placeholder={t('agentsDelegatePromptPlaceholder')}
              value={prompt}
              rows={4}
              disabled={submitting}
              required
              onChange={(e) => {
                setPrompt(e.target.value);
                onPrompt?.(e.target.value);
              }}
              onKeyDown={(e) => {
                if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
                  e.preventDefault();
                  void submitTask();
                }
              }}
            />
          </label>

          <div className="acp-delegate-options">
            {isCodeProject ? (
              <div
                className="acp-delegate-env"
                role="group"
                aria-label={t('agentsEnvModeAria')}
              >
                <button
                  type="button"
                  className={`t3-composer-control ${envMode === 'same' ? 't3-composer-control--active' : ''}`.trim()}
                  data-testid="acp-delegate-env-same"
                  aria-pressed={envMode === 'same'}
                  disabled={submitting}
                  onClick={() => setEnvMode('same')}
                >
                  <span>{t('agentsDelegateEnvSame')}</span>
                </button>
                <button
                  type="button"
                  className={`t3-composer-control ${envMode === 'worktree' ? 't3-composer-control--active' : ''}`.trim()}
                  data-testid="acp-delegate-env-worktree"
                  aria-pressed={envMode === 'worktree'}
                  disabled={submitting}
                  onClick={() => setEnvMode('worktree')}
                >
                  <GitBranch size={13} aria-hidden="true" />
                  <span>{t('agentsDelegateEnvNewWorktree')}</span>
                </button>
              </div>
            ) : null}

            {isCodeProject && envMode === 'worktree' && branches.length > 0 ? (
              <label className="acp-delegate-branch">
                <span className="acp-delegate-field__label">{t('agentsBaseBranchLabel')}</span>
                <select
                  className="b-field acp-delegate-branch__select"
                  data-testid="acp-delegate-branch-select"
                  value={baseBranch}
                  disabled={submitting}
                  onChange={(e) => setBaseBranch(e.target.value)}
                >
                  <option value="">{t('agentsBaseBranchDefault')}</option>
                  {branches.map((branch) => (
                    <option key={branch} value={branch}>
                      {branch}
                    </option>
                  ))}
                </select>
              </label>
            ) : null}

            <AgentsNotesAccessToggle
              enabled={notesAccess}
              disabled={submitting}
              testId="acp-delegate-notes-access-toggle"
              onToggle={setNotesAccess}
            />
          </div>

          <footer className="b-modal__footer acp-delegate-modal__footer">
            {discard.confirming ? (
              <DiscardConfirm
                discard={discard}
                testId="acp-delegate-discard"
                confirmTestId="acp-delegate-discard-confirm"
                keepTestId="acp-delegate-discard-keep"
              />
            ) : (
              <>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="acp-delegate-cancel"
                  disabled={submitting}
                  onClick={discard.requestClose}
                >
                  {t('cancel')}
                </Button>
                <Button
                  type="submit"
                  variant="primary"
                  size="sm"
                  loading={submitting}
                  disabled={!targetAgentId || !prompt.trim() || submitting}
                  data-testid="acp-delegate-submit-btn"
                  icon={<GitFork size={13} aria-hidden="true" />}
                >
                  {t('agentsDelegateStartBtn')}
                </Button>
              </>
            )}
          </footer>
        </form>
      </div>
    </div>
  );

  if (typeof document !== 'undefined' && document.body) {
    return createPortal(node, document.body);
  }
  return node;
}
