import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from 'react';
import { createPortal } from 'react-dom';
import { Plus, Square, Terminal, Trash2, X } from 'lucide-react';
import { Badge, Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { acpAgentsManage, type AcpAgentInfoDto } from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useOverlay } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';

const BUILTIN_ACP_AGENT_IDS = new Set([
  'antigravity',
  'claude',
  'codex',
  'gemini',
  'opencode',
]);

export interface AcpAgentsManagerSessionItem {
  sessionId: string;
  agentId: string;
  agentName: string;
  workingDir: string;
  status: string;
  notesAccess?: boolean;
}

export interface AcpAgentsManagerModalProps {
  open: boolean;
  onClose: () => void;
  agents: AcpAgentInfoDto[];
  activeSessions?: AcpAgentsManagerSessionItem[];
  selectedAgentId: string;
  onSelectAgent: (agentId: string) => void;
  onAgentsChanged: (agents: AcpAgentInfoDto[]) => void;
  onStopSession?: (sessionId: string) => void;
  onOpenDevices?: () => void;
  nativeTauri: boolean;
}

function readAgentNote(agent: AcpAgentInfoDto): string | undefined {
  const note = (agent as AcpAgentInfoDto & { note?: unknown }).note;
  return typeof note === 'string' && note.trim().length > 0 ? note.trim() : undefined;
}

function formatAgentCommand(agent: AcpAgentInfoDto): string {
  return [agent.command, ...(agent.args ?? [])]
    .map((part) => part.trim())
    .filter(Boolean)
    .join(' ');
}

function sessionStatusBadgeKind(status: string): 'success' | 'warning' | 'danger' | 'neutral' {
  const normalized = status.toLowerCase();
  if (normalized === 'running' || normalized === 'busy' || normalized === 'ready') return 'success';
  if (normalized === 'starting' || normalized === 'waiting' || normalized === 'paused') {
    return 'warning';
  }
  if (normalized === 'error' || normalized === 'failed') return 'danger';
  return 'neutral';
}

export function AcpAgentsManagerModal({
  open,
  onClose,
  agents,
  activeSessions = [],
  selectedAgentId,
  onSelectAgent,
  onAgentsChanged,
  onStopSession,
  onOpenDevices,
  nativeTauri,
}: AcpAgentsManagerModalProps) {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const titleId = useId();
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  const [customId, setCustomId] = useState('');
  const [customName, setCustomName] = useState('');
  const [customCommand, setCustomCommand] = useState('');
  const [addBusy, setAddBusy] = useState(false);
  const [removingId, setRemovingId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleClose = useCallback(() => {
    onCloseRef.current();
  }, []);

  useAndroidBackHandler(open, BACK_PRIORITY.MODAL, handleClose);
  useOverlay(open, {
    blocking: true,
    onEscape: handleClose,
  });

  useEffect(() => {
    if (!open) {
      setError(null);
      return;
    }
    const dialog = dialogRef.current;
    const prev = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (dialog && (!prev || !dialog.contains(prev))) {
      dialog.focus();
    }
    return () => {
      if (prev && prev.isConnected) {
        prev.focus();
      }
    };
  }, [open]);

  if (!open) return null;

  const hasInstalled = agents.some((agent) => agent.installed);
  const sortedAgents = [...agents].sort((a, b) => {
    if (a.installed === b.installed) return 0;
    return a.installed ? -1 : 1;
  });

  const handleAdd = async (event: FormEvent) => {
    event.preventDefault();
    const id = customId.trim();
    const name = customName.trim();
    const command = customCommand.trim();
    if (!id || !command || addBusy) return;
    setError(null);
    setAddBusy(true);
    try {
      const res = await acpAgentsManage({
        action: 'add',
        id,
        ...(name ? { name } : {}),
        command,
      });
      onAgentsChanged(res.agents);
      setCustomId('');
      setCustomName('');
      setCustomCommand('');
      pushToast({
        id: `acp-agent-added-${id}-${Date.now()}`,
        message: t('agentsAcpAgentAddedToast', { name: name || id }),
        tone: 'success',
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setAddBusy(false);
    }
  };

  const handleRemove = async (agent: AcpAgentInfoDto) => {
    if (removingId) return;
    setError(null);
    setRemovingId(agent.id);
    try {
      const res = await acpAgentsManage({
        action: 'remove',
        id: agent.id,
      });
      onAgentsChanged(res.agents);
      pushToast({
        id: `acp-agent-removed-${agent.id}-${Date.now()}`,
        message: t('agentsAcpAgentRemovedToast', { name: agent.name }),
        tone: 'neutral',
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setRemovingId(null);
    }
  };

  const node = (
    <div
      className="b-modal-backdrop acp-manager-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          handleClose();
        }
      }}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        className="b-modal acp-manager-modal"
        data-testid="acp-agents-manager-modal"
      >
        <header className="b-modal__header acp-manager-modal__header">
          <div className="acp-manager-modal__heading">
            <h2 id={titleId} className="b-modal__title acp-manager-modal__title">
              {t('agentsAcpManagerTitle')}
            </h2>
            <p className="acp-manager-modal__subtitle voice-meta">
              {t('agentsAcpManagerSubtitle')}
            </p>
          </div>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="acp-manager-modal__close"
            data-testid="acp-manager-close-btn"
            aria-label={t('close')}
            icon={<X size={16} aria-hidden="true" />}
            onClick={handleClose}
          />
        </header>

        <div className="b-modal__body acp-manager-modal__body">
          {error ? (
            <div className="acp-manager-modal__error" role="alert" data-testid="acp-manager-error">
              {error}
            </div>
          ) : null}

          {!hasInstalled ? (
            <div className="acp-manager-modal__empty-hint" data-testid="acp-manager-no-installed">
              <p className="voice-meta">{t('agentsAcpNoInstalledHint')}</p>
              {onOpenDevices ? (
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid="acp-manager-connect-computer-btn"
                  onClick={() => {
                    handleClose();
                    onOpenDevices();
                  }}
                >
                  {t('acpConnectComputerBtn')}
                </Button>
              ) : null}
            </div>
          ) : null}

          <section className="acp-manager-section" aria-label={t('agentsAcpManagerTitle')}>
            <ul className="acp-manager-list" data-testid="acp-manager-agents-list">
              {sortedAgents.map((agent) => {
                const isCustom = !BUILTIN_ACP_AGENT_IDS.has(agent.id);
                const isSelected = selectedAgentId === agent.id;
                const cmd = formatAgentCommand(agent);
                const note = readAgentNote(agent);
                return (
                  <li
                    key={agent.id}
                    className={`acp-manager-agent ${isSelected ? 'acp-manager-agent--selected' : ''}`.trim()}
                    data-testid={`acp-manager-agent-${agent.id}`}
                    data-installed={agent.installed ? 'true' : 'false'}
                  >
                    <div className="acp-manager-agent__info">
                      <div className="acp-manager-agent__title-row">
                        <Terminal size={14} aria-hidden="true" />
                        <span className="acp-manager-agent__name">{agent.name}</span>
                        <Badge kind={agent.installed ? 'success' : 'neutral'}>
                          {agent.installed
                            ? t('agentsAcpInstalledBadge')
                            : t('agentsAcpMissingBadge')}
                        </Badge>
                        {isCustom ? <Badge kind="info">Custom</Badge> : null}
                      </div>
                      {cmd ? (
                        <code className="acp-manager-agent__cmd voice-mono">{cmd}</code>
                      ) : null}
                      {agent.resolvedPath && agent.resolvedPath !== agent.command ? (
                        <span className="acp-manager-agent__path voice-meta">
                          {agent.resolvedPath}
                        </span>
                      ) : null}
                      {note ? <span className="acp-manager-agent__note voice-meta">{note}</span> : null}
                    </div>
                    <div className="acp-manager-agent__actions">
                      <Button
                        type="button"
                        variant={isSelected ? 'primary' : 'secondary'}
                        size="sm"
                        data-testid={`acp-manager-select-${agent.id}`}
                        aria-pressed={isSelected}
                        onClick={() => onSelectAgent(agent.id)}
                      >
                        {isSelected ? t('agentsAcpInstalledBadge') : t('agentsChooseAcpAgent')}
                      </Button>
                      {isCustom ? (
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          loading={removingId === agent.id}
                          disabled={!nativeTauri || removingId !== null}
                          data-testid={`acp-manager-remove-${agent.id}`}
                          aria-label={`${t('agentsAcpAgentRemoveBtn')} ${agent.name}`}
                          icon={<Trash2 size={13} aria-hidden="true" />}
                          onClick={() => void handleRemove(agent)}
                        >
                          {t('agentsAcpAgentRemoveBtn')}
                        </Button>
                      ) : null}
                    </div>
                  </li>
                );
              })}
            </ul>
          </section>

          <section className="acp-manager-section" aria-label={t('agentsAcpAddCustomTitle')}>
            <h3 className="acp-manager-section__title">{t('agentsAcpAddCustomTitle')}</h3>
            <form
              className="acp-manager-add-form"
              data-testid="acp-manager-add-form"
              onSubmit={(event) => void handleAdd(event)}
            >
              <label className="acp-manager-field">
                <span className="acp-manager-field__label">{t('agentsAcpAgentIdLabel')}</span>
                <input
                  type="text"
                  className="b-field acp-manager-field__input"
                  data-testid="acp-custom-id-input"
                  placeholder={t('agentsAcpAgentIdPlaceholder')}
                  value={customId}
                  onChange={(e) => setCustomId(e.target.value)}
                  disabled={!nativeTauri || addBusy}
                  required
                />
              </label>
              <label className="acp-manager-field">
                <span className="acp-manager-field__label">{t('agentsAcpAgentNameLabel')}</span>
                <input
                  type="text"
                  className="b-field acp-manager-field__input"
                  data-testid="acp-custom-name-input"
                  placeholder={t('agentsAcpAgentNamePlaceholder')}
                  value={customName}
                  onChange={(e) => setCustomName(e.target.value)}
                  disabled={!nativeTauri || addBusy}
                />
              </label>
              <label className="acp-manager-field acp-manager-field--wide">
                <span className="acp-manager-field__label">{t('agentsAcpAgentCommandLabel')}</span>
                <input
                  type="text"
                  className="b-field acp-manager-field__input voice-mono"
                  data-testid="acp-custom-command-input"
                  placeholder={t('agentsAcpAgentCommandPlaceholder')}
                  value={customCommand}
                  onChange={(e) => setCustomCommand(e.target.value)}
                  disabled={!nativeTauri || addBusy}
                  required
                />
              </label>
              <div className="acp-manager-add-form__actions">
                <Button
                  type="submit"
                  variant="primary"
                  size="sm"
                  loading={addBusy}
                  disabled={!nativeTauri || !customId.trim() || !customCommand.trim() || addBusy}
                  data-testid="acp-custom-add-btn"
                  icon={<Plus size={14} aria-hidden="true" />}
                >
                  {t('agentsAcpAgentAddBtn')}
                </Button>
              </div>
            </form>
          </section>

          <section className="acp-manager-section" aria-label={t('agentsAcpLiveSessionsTitle')}>
            <h3 className="acp-manager-section__title">{t('agentsAcpLiveSessionsTitle')}</h3>
            {activeSessions.length === 0 ? (
              <p className="acp-manager-sessions-empty voice-meta" data-testid="acp-manager-no-sessions">
                {t('agentsAcpNoLiveSessions')}
              </p>
            ) : (
              <ul className="acp-manager-sessions-list" data-testid="acp-manager-sessions-list">
                {activeSessions.map((session) => (
                  <li
                    key={session.sessionId}
                    className="acp-manager-session"
                    data-testid={`acp-manager-session-${session.sessionId}`}
                  >
                    <div className="acp-manager-session__info">
                      <div className="acp-manager-session__title-row">
                        <span className="acp-manager-session__agent">{session.agentName}</span>
                        <Badge kind={sessionStatusBadgeKind(session.status)}>
                          {session.status}
                        </Badge>
                        {session.notesAccess ? (
                          <Badge kind="accent">{t('agentsNotesAccessBadge')}</Badge>
                        ) : null}
                      </div>
                      <span className="acp-manager-session__dir voice-mono voice-meta">
                        {session.workingDir}
                      </span>
                    </div>
                    {onStopSession ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        data-testid={`acp-manager-stop-${session.sessionId}`}
                        icon={<Square size={12} aria-hidden="true" />}
                        onClick={() => onStopSession(session.sessionId)}
                      >
                        {t('acpStopSessionBtn')}
                      </Button>
                    ) : null}
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      </div>
    </div>
  );

  if (typeof document !== 'undefined' && document.body) {
    return createPortal(node, document.body);
  }
  return node;
}
