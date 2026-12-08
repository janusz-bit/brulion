import {
  Bot,
  CheckCircle2,
  Circle,
  Clock,
  GitBranch,
  Laptop,
  Play,
  Plus,
  Send,
  Settings,
  ShieldAlert,
  Smartphone,
  Sparkles,
  Webhook,
  X,
  XCircle,
} from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Badge, Button, Chip, Kbd, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, scheduleRunNow } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export function AgentsView({ compact = false }: { compact?: boolean }) {
  const { t } = useI18n();
  const threads = useAppStore((s) => s.agentThreads);
  const devices = useAppStore((s) => s.agentDevices);
  const activeThreadId = useAppStore((s) => s.activeThreadId);
  const activeProjectFilter = useAppStore((s) => s.activeProjectFilter);
  const aiConfig = useAppStore((s) => s.aiConfig);
  const scheduledRules = useAppStore((s) => s.scheduledRules);
  const scheduledDueCount = useAppStore((s) => s.scheduledDueCount);
  const webhookState = useAppStore((s) => s.webhookState);
  const selectAgentThread = useAppStore((s) => s.selectAgentThread);
  const setActiveProjectFilter = useAppStore((s) => s.setActiveProjectFilter);
  const sendAgentMessage = useAppStore((s) => s.sendAgentMessage);
  const loadAiConfig = useAppStore((s) => s.loadAiConfig);
  const loadAutomations = useAppStore((s) => s.loadAutomations);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);

  const [draft, setDraft] = useState('');
  const [quickRunningId, setQuickRunningId] = useState<string | null>(null);
  const nativeTauri = isTauriRuntime();

  useEffect(() => {
    if (!nativeTauri) return;
    void loadAiConfig();
    void loadAutomations();
  }, [nativeTauri, loadAiConfig, loadAutomations]);

  const quickRunRule =
    scheduledRules.find((r) => r.enabled && r.isDue) ??
    scheduledRules.find((r) => r.enabled) ??
    null;

  const handleQuickRunSchedule = async () => {
    if (!quickRunRule || quickRunningId) return;
    setQuickRunningId(quickRunRule.id);
    try {
      const res = await scheduleRunNow(quickRunRule.id);
      await loadAutomations();
      if (res.ok) {
        await refreshCoreData();
      }
      pushToast({
        id: `agents-sched-run-${Date.now()}`,
        message: res.message,
        tone: res.ok ? 'success' : 'danger',
      });
    } finally {
      setQuickRunningId(null);
    }
  };

  const aiProviderBadgeLabel = (() => {
    if (aiConfig.provider === 'none') return null;
    const providerName =
      aiConfig.provider === 'anthropic'
        ? t('settingsAiProviderAnthropicShort')
        : t('settingsAiProviderOpenaiShort');
    const modelLabel = aiConfig.effectiveModel || aiConfig.model;
    return modelLabel ? `${providerName} · ${modelLabel}` : providerName;
  })();

  const filteredThreads = activeProjectFilter
    ? threads.filter((th) => th.project === activeProjectFilter)
    : threads;

  const activeThread =
    filteredThreads.find((th) => th.id === activeThreadId) ?? filteredThreads[0] ?? null;

  const handleSend = async (event: FormEvent) => {
    event.preventDefault();
    if (!draft.trim()) return;
    await sendAgentMessage({
      threadId: activeThread?.id,
      message: draft,
      project: activeThread?.project ?? activeProjectFilter ?? 'Notatki',
      model: activeThread?.model ?? 'Claude Sonnet',
      mode: activeThread?.mode ?? 'notes',
    });
    setDraft('');
  };

  const startNewThread = async () => {
    await sendAgentMessage({
      message: '',
      project: activeProjectFilter ?? 'Notatki',
      model: 'Claude Sonnet',
      mode: 'notes',
    });
  };

  return (
    <div
      className={`agents-layout ${compact ? 'agents-layout--mobile' : ''}`.trim()}
      data-testid="agents-view"
    >
      {!compact ? (
        <aside className="agents-sidebar" aria-label={t('navAgents')}>
          <Button variant="secondary" icon={<Plus size={15} />} onClick={() => void startNewThread()}>
            {t('agentsNewThread')}
          </Button>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <div className="shell-tree__section-title">{t('navAgents')}</div>
            {activeProjectFilter ? (
              <div className="agents-project-filter" data-testid="agents-project-filter">
                <Chip kind="accent">
                  {t('agentsFilterProject', { project: activeProjectFilter })}
                </Chip>
                <Button
                  variant="ghost"
                  size="sm"
                  icon={<X size={12} />}
                  onClick={() => setActiveProjectFilter(null)}
                >
                  {t('agentsClearFilter')}
                </Button>
              </div>
            ) : null}
            {filteredThreads.map((thread) => {
              const active = thread.id === activeThread?.id;
              return (
                <button
                  key={thread.id}
                  type="button"
                  className={`agents-thread-row ${active ? 'agents-thread-row--active' : ''}`.trim()}
                  onClick={() => selectAgentThread(thread.id)}
                >
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                    <span
                      style={{
                        display: 'inline-flex',
                        alignItems: 'center',
                        gap: 6,
                        fontWeight: thread.unread || active ? 600 : 500,
                        fontSize: 13,
                      }}
                    >
                      {thread.state === 'working' ? (
                        <Spinner size={12} />
                      ) : (
                        <Bot size={14} style={{ color: 'var(--brulion-agent)', flexShrink: 0 }} />
                      )}
                      <span>{thread.title}</span>
                    </span>
                    <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}>
                      {thread.updatedAgo}
                    </span>
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12 }}>
                    <span style={{ color: 'var(--brulion-fg-muted)' }}>{thread.project}</span>
                    {thread.state === 'waiting' ? (
                      <Chip kind="agent">{t('agentsNeedsApproval')}</Chip>
                    ) : null}
                  </div>
                </button>
              );
            })}
          </div>

          {devices.length > 0 ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
              <div className="shell-tree__section-title">{t('agentsDevicesGroup')}</div>
              {devices.map((dev) => (
                <div
                  key={dev.id}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    padding: '6px 8px',
                    fontSize: 13,
                    color: 'var(--brulion-fg-muted)',
                  }}
                >
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                    {dev.kind === 'phone' ? <Smartphone size={14} /> : <Laptop size={14} />}
                    <span>{dev.name}</span>
                  </span>
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 12 }}>
                    <span
                      className={`status-dot ${dev.online ? '' : 'status-dot--offline'}`.trim()}
                      aria-hidden="true"
                    />
                    <span>{dev.online ? t('agentsDeviceOnline') : t('agentsDeviceOffline')}</span>
                  </span>
                </div>
              ))}
            </div>
          ) : null}
        </aside>
      ) : null}

      <div className="agents-main">
        {activeThread ? (
          <>
            <div className="agents-thread-head">
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                <span style={{ color: 'var(--brulion-fg-muted)', fontSize: 13 }}>
                  {activeThread.project} /
                </span>
                <strong style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {activeThread.title}
                </strong>
              </div>
              <div className="agents-thread-head__meta">
                {nativeTauri ? (
                  aiProviderBadgeLabel ? (
                    <button
                      type="button"
                      className="agents-ai-badge-btn"
                      data-testid="agents-ai-provider-badge"
                      onClick={() => void openSettingsSection('ai')}
                    >
                      <Chip kind="agent" icon={<Sparkles size={12} />}>
                        <span className="voice-meta">{aiProviderBadgeLabel}</span>
                      </Chip>
                    </button>
                  ) : (
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<Settings size={13} />}
                      data-testid="agents-configure-ai-btn"
                      onClick={() => void openSettingsSection('ai')}
                    >
                      {t('agentsConfigureAiBtn')}
                    </Button>
                  )
                ) : null}
                {activeThread.branch ? (
                  <Chip kind="neutral" icon={<GitBranch size={12} />}>
                    <span className="voice-meta">{activeThread.branch}</span>
                  </Chip>
                ) : null}
                {activeThread.changedFilesCount > 0 ? (
                  <Badge>{activeThread.changedFilesCount}</Badge>
                ) : null}
              </div>
            </div>

            {nativeTauri ? (
              <div className="agents-automations-strip" data-testid="agents-automations-strip">
                <div className="agents-automations-strip__stats">
                  <Chip
                    kind={scheduledDueCount > 0 ? 'reminder' : 'neutral'}
                    icon={<Clock size={12} />}
                  >
                    <span className="voice-meta">
                      {t('agentsAutomationsSchedulesCount', { count: scheduledRules.length })}
                    </span>
                  </Chip>
                  <Chip
                    kind={webhookState.listenerRunning ? 'done' : 'neutral'}
                    icon={<Webhook size={12} />}
                  >
                    <span className="voice-meta">
                      {webhookState.listenerRunning
                        ? t('agentsAutomationsListenerOn', { port: webhookState.listenPort })
                        : t('agentsAutomationsWebhooksCount', {
                            count: webhookState.hooks.length,
                          })}
                    </span>
                  </Chip>
                </div>
                <div className="agents-automations-strip__actions">
                  {quickRunRule ? (
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<Play size={12} />}
                      loading={quickRunningId === quickRunRule.id}
                      data-testid="agents-quick-run-schedule-btn"
                      onClick={() => void handleQuickRunSchedule()}
                    >
                      {t('agentsAutomationsQuickRunBtn', { name: quickRunRule.name })}
                    </Button>
                  ) : null}
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    icon={<Settings size={12} />}
                    data-testid="agents-manage-automations-btn"
                    onClick={() => void openSettingsSection('ai')}
                  >
                    {t('agentsAutomationsManageBtn')}
                  </Button>
                </div>
              </div>
            ) : null}

            <div className="agents-transcript">
              {activeThread.messages.map((msg) =>
                msg.role === 'user' ? (
                  <div key={msg.id} className="agent-msg-user">
                    {msg.text}
                  </div>
                ) : (
                  <div key={msg.id} className="agent-msg-assistant">
                    {msg.workLog ? (
                      <div style={{ fontSize: 13, color: 'var(--brulion-fg-muted)' }}>
                        {msg.workLog}
                      </div>
                    ) : null}

                    {msg.plan && msg.plan.length > 0 ? (
                      <div className="agent-progress">
                        <div style={{ fontSize: 13, fontWeight: 600, color: 'var(--brulion-fg-muted)' }}>
                          {t('agentsPlanHeader', {
                            done: msg.plan.filter((s) => s.status === 'done').length,
                            total: msg.plan.length,
                          })}
                        </div>
                        {msg.plan.map((step) => (
                          <div
                            key={step.id}
                            style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 8 }}
                          >
                            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 8, fontSize: 14 }}>
                              {step.status === 'done' ? (
                                <CheckCircle2 size={15} style={{ color: 'var(--brulion-done)' }} />
                              ) : step.status === 'waiting' ? (
                                <Clock size={15} style={{ color: 'var(--brulion-fg-muted)' }} />
                              ) : step.status === 'failed' ? (
                                <XCircle size={15} style={{ color: 'var(--brulion-danger)' }} />
                              ) : (
                                <Circle size={15} style={{ color: 'var(--brulion-fg-faint)' }} />
                              )}
                              <span>{step.label}</span>
                            </span>
                            {step.status === 'waiting' ? (
                              <Chip kind="agent">{t('agentsWaitingChip')}</Chip>
                            ) : null}
                          </div>
                        ))}
                      </div>
                    ) : null}

                    <div>{msg.text}</div>

                    {msg.approval ? (
                      <div className="agent-approval" data-testid="agent-approval-card">
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 600 }}>
                          <ShieldAlert size={16} style={{ color: 'var(--brulion-accent)' }} />
                          <span>{msg.approval.summary}</span>
                        </div>
                        <div style={{ fontSize: 13, color: 'var(--brulion-fg-muted)' }}>
                          {msg.approval.reason}
                        </div>
                        <code className="agent-approval__cmd">$ {msg.approval.command}</code>

                        {msg.approval.resolved ? (
                          <Chip kind={msg.approval.resolved === 'reject' ? 'overdue' : 'done'}>
                            {msg.approval.resolved === 'reject'
                              ? t('agentsRejectedLabel')
                              : t('agentsApprovedLabel')}
                          </Chip>
                        ) : (
                          <div className="agent-approval__actions">
                            <Button
                              variant="primary"
                              onClick={() =>
                                void sendAgentMessage({
                                  threadId: activeThread.id,
                                  approvalDecision: {
                                    approvalId: msg.approval!.id,
                                    decision: 'once',
                                  },
                                })
                              }
                            >
                              {t('agentsAllowOnce')} <Kbd>1</Kbd>
                            </Button>
                            <Button
                              variant="secondary"
                              onClick={() =>
                                void sendAgentMessage({
                                  threadId: activeThread.id,
                                  approvalDecision: {
                                    approvalId: msg.approval!.id,
                                    decision: 'always',
                                  },
                                })
                              }
                            >
                              {t('agentsAlwaysAllow')} <Kbd>2</Kbd>
                            </Button>
                            <Button
                              variant="danger"
                              onClick={() =>
                                void sendAgentMessage({
                                  threadId: activeThread.id,
                                  approvalDecision: {
                                    approvalId: msg.approval!.id,
                                    decision: 'reject',
                                  },
                                })
                              }
                            >
                              {t('agentsReject')} <Kbd>3</Kbd>
                            </Button>
                          </div>
                        )}
                      </div>
                    ) : null}
                  </div>
                ),
              )}
              {activeThread.state === 'working' ? (
                <div className="agent-msg-working" data-testid="agent-working-indicator" role="status">
                  <Spinner size={14} />
                  <span>{t('agentsAiWorkingLabel')}</span>
                </div>
              ) : null}
            </div>

            <form className="agents-composer-wrap" onSubmit={(e) => void handleSend(e)}>
              <div className="agents-composer">
                <textarea
                  className="agents-composer__input"
                  placeholder={t('agentsComposerPlaceholder')}
                  aria-label={t('agentsComposerPlaceholder')}
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && !e.shiftKey) {
                      e.preventDefault();
                      void handleSend(e);
                    }
                  }}
                />
                <div className="agents-composer__foot">
                  <div className="agents-composer__chips">
                    <Chip kind="agent" icon={<Sparkles size={12} />}>
                      {nativeTauri && aiConfig.provider !== 'none'
                        ? aiConfig.effectiveModel || aiConfig.model || activeThread.model
                        : activeThread.model}
                    </Chip>
                    <Chip kind="neutral">{activeThread.mode}</Chip>
                    <Chip kind="neutral">{activeThread.project}</Chip>
                  </div>
                  <Button
                    type="submit"
                    variant={draft.trim() ? 'primary' : 'secondary'}
                    size="sm"
                    disabled={!draft.trim() || activeThread.state === 'working'}
                    loading={activeThread.state === 'working'}
                    icon={<Send size={14} />}
                  >
                    {t('agentsSend')}
                  </Button>
                </div>
              </div>
            </form>
          </>
        ) : null}
      </div>
    </div>
  );
}
