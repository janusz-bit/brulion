import {
  Activity,
  Bot,
  CheckCircle2,
  Circle,
  Clock,
  Copy,
  FolderOpen,
  GitBranch,
  KeyRound,
  Laptop,
  Network,
  Play,
  Plus,
  RefreshCw,
  Send,
  Settings,
  ShieldAlert,
  ShieldCheck,
  Smartphone,
  Sparkles,
  Square,
  Terminal,
  Trash2,
  Webhook,
  X,
  XCircle,
} from 'lucide-react';
import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { Badge, Button, Chip, Kbd, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  acpDevicesManage,
  acpDiscoverAgents,
  acpSessionPoll,
  acpSessionRespondPermission,
  acpSessionSend,
  acpSessionStart,
  acpSessionStop,
  agentLimitsStatus,
  agentUsageSummary,
  DEFAULT_ACP_DEVICES_MANAGE,
  DEFAULT_AGENT_LIMITS_STATUS,
  DEFAULT_AGENT_USAGE_SUMMARY,
  isTauriRuntime,
  pickVaultDirectory,
  scheduleRunNow,
  secretDropCreate,
  secretDropListOrDiscard,
  subscribeAcpEvents,
  type AcpAgentInfoDto,
  type AcpApprovalRequestDto,
  type AcpCapabilitiesDto,
  type AcpDevicesManageDto,
  type AcpEventDto,
  type AcpMessageDto,
  type AgentLimitsStatusDto,
  type AgentUsageSummaryDto,
  type SecretDropInfoDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

type AgentsPanelTab = 'chat' | 'acp' | 'usage' | 'security';

function formatTokenCount(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(Math.round(n));
}

function formatUsdCost(usd: number): string {
  if (!Number.isFinite(usd) || usd <= 0) return '$0.00';
  if (usd < 0.01) return `$${usd.toFixed(4)}`;
  return `$${usd.toFixed(2)}`;
}

function formatCountdown(expiresAtMs: number, nowMs: number): string {
  const remainingSec = Math.max(0, Math.ceil((expiresAtMs - nowMs) / 1000));
  const mins = Math.floor(remainingSec / 60);
  const secs = remainingSec % 60;
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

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
  const vaultPath = useAppStore((s) => s.vaultPath);
  const selectAgentThread = useAppStore((s) => s.selectAgentThread);
  const setActiveProjectFilter = useAppStore((s) => s.setActiveProjectFilter);
  const sendAgentMessage = useAppStore((s) => s.sendAgentMessage);
  const loadAiConfig = useAppStore((s) => s.loadAiConfig);
  const loadAutomations = useAppStore((s) => s.loadAutomations);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const pendingAgentPrompt = useAppStore((s) => s.pendingAgentPrompt);
  const setPendingAgentPrompt = useAppStore((s) => s.setPendingAgentPrompt);

  const [activeTab, setActiveTab] = useState<AgentsPanelTab>('chat');
  const [draft, setDraft] = useState('');
  const [quickRunningId, setQuickRunningId] = useState<string | null>(null);
  const nativeTauri = isTauriRuntime();

  // Wave 12B: ACP Coding Agents state
  const [acpAgents, setAcpAgents] = useState<AcpAgentInfoDto[]>([]);
  const [acpDiscovering, setAcpDiscovering] = useState(false);
  const [selectedAgentId, setSelectedAgentId] = useState('claude');
  const [acpWorkingDir, setAcpWorkingDir] = useState('');
  const [acpCustomCommand, setAcpCustomCommand] = useState('');
  const [acpSessionId, setAcpSessionId] = useState<string | null>(null);
  const [acpSessionAgentName, setAcpSessionAgentName] = useState('');
  const [acpSessionStatus, setAcpSessionStatus] = useState<string>('stopped');
  const [acpCapabilities, setAcpCapabilities] = useState<AcpCapabilitiesDto | null>(null);
  const [acpMessages, setAcpMessages] = useState<AcpMessageDto[]>([]);
  const [acpApprovals, setAcpApprovals] = useState<AcpApprovalRequestDto[]>([]);
  const [acpSessionError, setAcpSessionError] = useState<string | null>(null);
  const [acpStarting, setAcpStarting] = useState(false);
  const [acpPromptDraft, setAcpPromptDraft] = useState('');
  const [acpSending, setAcpSending] = useState(false);
  const [acpResolvingPermId, setAcpResolvingPermId] = useState<string | null>(null);

  // Wave 12B: Usage & Subscription Limits state
  const [usageDays, setUsageDays] = useState<number>(30);
  const [usageSummary, setUsageSummary] = useState<AgentUsageSummaryDto>(
    DEFAULT_AGENT_USAGE_SUMMARY,
  );
  const [limitsStatus, setLimitsStatus] = useState<AgentLimitsStatusDto>(
    DEFAULT_AGENT_LIMITS_STATUS,
  );
  const [usageLoading, setUsageLoading] = useState(false);

  // Wave 12B: Secret Drop & Remote ACP Devices / Tailscale state
  const [secretOwner, setSecretOwner] = useState('acp-session');
  const [secretLabel, setSecretLabel] = useState('');
  const [secretValue, setSecretValue] = useState('');
  const [secretTtlSeconds, setSecretTtlSeconds] = useState<number>(300);
  const [secretDrops, setSecretDrops] = useState<SecretDropInfoDto[]>([]);
  const [secretBusy, setSecretBusy] = useState(false);
  const [secretNowMs, setSecretNowMs] = useState(() => Date.now());

  const [devicesState, setDevicesState] = useState<AcpDevicesManageDto>(
    DEFAULT_ACP_DEVICES_MANAGE,
  );
  const [offerInput, setOfferInput] = useState('');
  const [deviceNameInput, setDeviceNameInput] = useState('');
  const [devicesBusy, setDevicesBusy] = useState(false);
  const [devicesError, setDevicesError] = useState<string | null>(null);

  useEffect(() => {
    if (!pendingAgentPrompt) return;
    setActiveTab('chat');
    setDraft(pendingAgentPrompt);
    setPendingAgentPrompt(null);
  }, [pendingAgentPrompt, setPendingAgentPrompt]);

  useEffect(() => {
    if (!nativeTauri) return;
    void loadAiConfig();
    void loadAutomations();
  }, [nativeTauri, loadAiConfig, loadAutomations]);

  useEffect(() => {
    if (vaultPath && !acpWorkingDir) {
      setAcpWorkingDir(vaultPath);
    }
  }, [vaultPath, acpWorkingDir]);

  const syncAcpSession = useCallback(async (sessionId: string) => {
    try {
      const polled = await acpSessionPoll(sessionId);
      setAcpSessionStatus(polled.status);
      setAcpSessionAgentName(polled.agentName || polled.agentId);
      setAcpCapabilities(polled.capabilities);
      setAcpMessages(polled.messages);
      setAcpApprovals(polled.pendingApprovals);
      setAcpSessionError(polled.error ?? null);
    } catch {
      // session may have been stopped
    }
  }, []);

  const refreshAcpDiscovery = useCallback(async () => {
    if (!nativeTauri) return;
    setAcpDiscovering(true);
    try {
      const res = await acpDiscoverAgents();
      setAcpAgents(res.agents);
      const firstInstalled = res.agents.find((a) => a.installed);
      if (firstInstalled) {
        setSelectedAgentId((prev) =>
          res.agents.some((a) => a.id === prev) ? prev : firstInstalled.id,
        );
      }
      if (res.activeSession && res.activeSession.status !== 'stopped') {
        setAcpSessionId(res.activeSession.sessionId);
        setAcpSessionAgentName(res.activeSession.agentName);
        setAcpSessionStatus(res.activeSession.status);
        setAcpWorkingDir(res.activeSession.workingDir);
        await syncAcpSession(res.activeSession.sessionId);
      }
    } finally {
      setAcpDiscovering(false);
    }
  }, [nativeTauri, syncAcpSession]);

  const refreshUsageAndLimits = useCallback(
    async (daysOverride?: number) => {
      if (!nativeTauri) return;
      const targetDays = daysOverride ?? usageDays;
      setUsageLoading(true);
      try {
        const [usage, limits] = await Promise.all([
          agentUsageSummary(targetDays),
          agentLimitsStatus(),
        ]);
        setUsageSummary(usage);
        setLimitsStatus(limits);
      } finally {
        setUsageLoading(false);
      }
    },
    [nativeTauri, usageDays],
  );

  const refreshSecretDrops = useCallback(async () => {
    if (!nativeTauri) return;
    try {
      const res = await secretDropListOrDiscard('list');
      setSecretDrops(res.drops);
    } catch {
      // ignore transient errors
    }
  }, [nativeTauri]);

  const refreshRemoteDevices = useCallback(async () => {
    if (!nativeTauri) return;
    setDevicesBusy(true);
    setDevicesError(null);
    try {
      const res = await acpDevicesManage({ action: 'status' });
      setDevicesState(res);
    } catch (err) {
      setDevicesError(err instanceof Error ? err.message : String(err));
    } finally {
      setDevicesBusy(false);
    }
  }, [nativeTauri]);

  useEffect(() => {
    if (!pendingAgentPrompt) return;
    setActiveTab('chat');
    setDraft(pendingAgentPrompt);
    setPendingAgentPrompt(null);
  }, [pendingAgentPrompt, setPendingAgentPrompt]);

  useEffect(() => {
    if (!nativeTauri) return;
    if (activeTab === 'acp') {
      void refreshAcpDiscovery();
    } else if (activeTab === 'usage') {
      void refreshUsageAndLimits();
    } else if (activeTab === 'security') {
      if (acpSessionId) {
        setSecretOwner(acpSessionId);
      }
      void refreshSecretDrops();
      void refreshRemoteDevices();
    }
  }, [
    activeTab,
    nativeTauri,
    acpSessionId,
    refreshAcpDiscovery,
    refreshUsageAndLimits,
    refreshSecretDrops,
    refreshRemoteDevices,
  ]);

  // Live ACP event subscription for active session
  useEffect(() => {
    if (!nativeTauri || !acpSessionId) return;
    let active = true;
    let unsub: (() => void) | null = null;
    void subscribeAcpEvents((ev: AcpEventDto) => {
      if (!active || ev.sessionId !== acpSessionId) return;
      if (ev.status) {
        setAcpSessionStatus(ev.status);
      }
      if (ev.kind === 'error' && ev.error) {
        setAcpSessionError(ev.error);
      }
      if (ev.kind === 'toolApproval' && ev.approval) {
        const approval = ev.approval;
        setAcpApprovals((prev) =>
          prev.some((p) => p.requestId === approval.requestId) ? prev : [...prev, approval],
        );
      }
      if (ev.kind === 'delta' && typeof ev.text === 'string') {
        const turnKey = ev.turnId ?? 'live';
        const fullText = ev.text;
        const thoughts = ev.thoughts;
        setAcpMessages((prev) => {
          const idx = prev.findIndex(
            (m) => m.role === 'assistant' && m.turnId === turnKey && m.status === 'streaming',
          );
          if (idx >= 0) {
            return prev.map((m, i) =>
              i === idx ? { ...m, text: fullText, ...(thoughts ? { thoughts } : {}) } : m,
            );
          }
          return [
            ...prev,
            {
              id: `live_${turnKey}`,
              role: 'assistant',
              text: fullText,
              ...(thoughts ? { thoughts } : {}),
              status: 'streaming',
              turnId: turnKey,
              timestampMs: ev.timestampMs,
            },
          ];
        });
      }
      if (ev.kind === 'done' || ev.kind === 'status' || ev.kind === 'error') {
        void syncAcpSession(acpSessionId);
      }
    }).then((fn) => {
      if (active) {
        unsub = fn;
      } else {
        fn();
      }
    });
    return () => {
      active = false;
      unsub?.();
    };
  }, [nativeTauri, acpSessionId, syncAcpSession]);

  // Live 1s countdown ticker for active ephemeral Secret Drops
  useEffect(() => {
    if (activeTab !== 'security' || secretDrops.length === 0) return;
    setSecretNowMs(Date.now());
    const timer = window.setInterval(() => {
      const now = Date.now();
      setSecretNowMs(now);
      if (secretDrops.some((d) => d.expiresAtMs <= now)) {
        void refreshSecretDrops();
      }
    }, 1000);
    return () => window.clearInterval(timer);
  }, [activeTab, secretDrops, refreshSecretDrops]);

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

  // Wave 12B handlers
  const handlePickAcpDir = async () => {
    const picked = await pickVaultDirectory({
      defaultPath: acpWorkingDir || vaultPath || undefined,
      title: t('acpWorkingDirLabel'),
    });
    if (picked) {
      setAcpWorkingDir(picked);
    }
  };

  const handleStartAcpSession = async () => {
    if (!nativeTauri || acpStarting) return;
    setAcpStarting(true);
    setAcpSessionError(null);
    try {
      const started = await acpSessionStart({
        agentId: selectedAgentId,
        workingDir: acpWorkingDir || vaultPath || '.',
        ...(acpCustomCommand.trim() ? { customCommand: acpCustomCommand.trim() } : {}),
      });
      setAcpSessionId(started.sessionId);
      setAcpSessionAgentName(started.capabilities.agentName || started.agentId);
      setAcpSessionStatus(started.status);
      setAcpCapabilities(started.capabilities);
      setAcpMessages([]);
      setAcpApprovals([]);
      setSecretOwner(started.sessionId);
      pushToast({
        id: `acp-start-${Date.now()}`,
        message: t('acpSessionStartedToast', {
          agent: started.capabilities.agentName || started.agentId,
        }),
        tone: 'success',
      });
      await syncAcpSession(started.sessionId);
    } catch (err) {
      setAcpSessionError(err instanceof Error ? err.message : String(err));
    } finally {
      setAcpStarting(false);
    }
  };

  const handleStopAcpSession = async () => {
    if (!acpSessionId) return;
    try {
      await acpSessionStop(acpSessionId);
      setAcpSessionStatus('stopped');
      setAcpApprovals([]);
      setAcpSessionId(null);
      pushToast({
        id: `acp-stop-${Date.now()}`,
        message: t('acpSessionStoppedToast'),
        tone: 'neutral',
      });
    } catch (err) {
      setAcpSessionError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSendAcpPrompt = async (event: FormEvent) => {
    event.preventDefault();
    if (!acpSessionId || !acpPromptDraft.trim() || acpSending) return;
    const text = acpPromptDraft.trim();
    setAcpSending(true);
    setAcpSessionError(null);
    try {
      const res = await acpSessionSend(acpSessionId, text);
      setAcpPromptDraft('');
      if (res.ok) {
        setAcpSessionStatus('working');
        await syncAcpSession(acpSessionId);
      }
    } catch (err) {
      setAcpSessionError(err instanceof Error ? err.message : String(err));
    } finally {
      setAcpSending(false);
    }
  };

  const handleRespondAcpPermission = async (
    requestId: string,
    approved: boolean,
    optionId?: string,
  ) => {
    if (!acpSessionId || acpResolvingPermId) return;
    setAcpResolvingPermId(requestId);
    try {
      const res = await acpSessionRespondPermission(acpSessionId, requestId, approved, optionId);
      if (res.ok) {
        setAcpApprovals((prev) => prev.filter((item) => item.requestId !== requestId));
        await syncAcpSession(acpSessionId);
      }
    } catch (err) {
      setAcpSessionError(err instanceof Error ? err.message : String(err));
    } finally {
      setAcpResolvingPermId(null);
    }
  };

  const handleCreateSecretDrop = async (event: FormEvent) => {
    event.preventDefault();
    if (!nativeTauri || secretBusy || !secretValue.trim()) return;
    setSecretBusy(true);
    try {
      const created = await secretDropCreate({
        owner: secretOwner.trim() || 'acp-session',
        label: secretLabel.trim() || 'Secret',
        secretValue: secretValue,
        lifetimeSeconds: secretTtlSeconds,
      });
      // Immediately clear plaintext secret from React state after writing owner-only file.
      setSecretValue('');
      setSecretLabel('');
      setSecretDrops((prev) => [...prev, created]);
      setSecretNowMs(Date.now());
      pushToast({
        id: `secret-created-${Date.now()}`,
        message: t('acpSecretCreatedToast'),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `secret-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setSecretBusy(false);
    }
  };

  const handleDiscardSecretOwner = async (owner: string) => {
    if (!nativeTauri || secretBusy) return;
    setSecretBusy(true);
    try {
      const res = await secretDropListOrDiscard('discard', owner);
      setSecretDrops(res.drops);
      pushToast({
        id: `secret-discard-${Date.now()}`,
        message: t('acpSecretDiscardedToast', { count: res.discardedCount }),
        tone: 'neutral',
      });
    } finally {
      setSecretBusy(false);
    }
  };

  const handleDiscardAllSecrets = async () => {
    if (!nativeTauri || secretBusy) return;
    setSecretBusy(true);
    try {
      const res = await secretDropListOrDiscard('discardAll');
      setSecretDrops(res.drops);
      pushToast({
        id: `secret-discard-all-${Date.now()}`,
        message: t('acpSecretDiscardedToast', { count: res.discardedCount }),
        tone: 'neutral',
      });
    } finally {
      setSecretBusy(false);
    }
  };

  const handleCopySecretPath = async (filePath: string) => {
    try {
      await navigator.clipboard?.writeText(filePath);
      pushToast({
        id: `secret-copy-${Date.now()}`,
        message: t('acpSecretCopiedToast'),
        tone: 'success',
      });
    } catch {
      // clipboard API unavailable in headless env
    }
  };

  const handleInspectOffer = async () => {
    if (!nativeTauri || devicesBusy || !offerInput.trim()) return;
    setDevicesBusy(true);
    setDevicesError(null);
    try {
      const res = await acpDevicesManage({
        action: 'inspectOffer',
        offerOrUrl: offerInput.trim(),
        ...(deviceNameInput.trim() ? { name: deviceNameInput.trim() } : {}),
      });
      setDevicesState(res);
      if (!res.ok && res.message) {
        setDevicesError(res.message);
      }
    } catch (err) {
      setDevicesError(err instanceof Error ? err.message : String(err));
    } finally {
      setDevicesBusy(false);
    }
  };

  const handlePairDevice = async (overrideOffer?: string, overrideName?: string) => {
    const rawOffer = (overrideOffer ?? offerInput).trim();
    if (!nativeTauri || devicesBusy || !rawOffer) return;
    setDevicesBusy(true);
    setDevicesError(null);
    try {
      const res = await acpDevicesManage({
        action: 'pair',
        offerOrUrl: rawOffer,
        ...((overrideName ?? deviceNameInput).trim()
          ? { name: (overrideName ?? deviceNameInput).trim() }
          : {}),
      });
      setDevicesState(res);
      if (res.ok) {
        if (!overrideOffer) {
          setOfferInput('');
          setDeviceNameInput('');
        }
        pushToast({
          id: `acp-pair-${Date.now()}`,
          message: res.message || t('acpDevicePairedToast'),
          tone: 'success',
        });
      }
    } catch (err) {
      setDevicesError(err instanceof Error ? err.message : String(err));
    } finally {
      setDevicesBusy(false);
    }
  };

  const handleRemoveDevice = async (deviceId: string) => {
    if (!nativeTauri || devicesBusy) return;
    setDevicesBusy(true);
    setDevicesError(null);
    try {
      const res = await acpDevicesManage({
        action: 'remove',
        deviceId,
      });
      setDevicesState(res);
      pushToast({
        id: `acp-remove-${Date.now()}`,
        message: res.message || t('acpDeviceRemovedToast'),
        tone: 'neutral',
      });
    } catch (err) {
      setDevicesError(err instanceof Error ? err.message : String(err));
    } finally {
      setDevicesBusy(false);
    }
  };

  const acpStatusLabel = (() => {
    switch (acpSessionStatus) {
      case 'ready':
        return t('acpSessionStatusReady');
      case 'starting':
        return t('acpSessionStatusStarting');
      case 'working':
        return t('acpSessionStatusWorking');
      case 'waiting_approval':
        return t('acpSessionStatusWaitingApproval');
      case 'error':
        return t('acpSessionStatusError');
      default:
        return t('acpSessionStatusStopped');
    }
  })();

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
                  onClick={() => {
                    selectAgentThread(thread.id);
                    setActiveTab('chat');
                  }}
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
        <div className="agents-tabs-bar" data-testid="agents-tabs-bar">
          <SegmentedControl<AgentsPanelTab>
            ariaLabel={t('agentsTabsAria')}
            value={activeTab}
            onChange={setActiveTab}
            options={[
              { value: 'chat', label: t('agentsTabChat'), icon: <Bot size={13} /> },
              { value: 'acp', label: t('agentsTabAcp'), icon: <Terminal size={13} /> },
              { value: 'usage', label: t('agentsTabUsageLimits'), icon: <Activity size={13} /> },
              { value: 'security', label: t('agentsTabSecretDevices'), icon: <KeyRound size={13} /> },
            ]}
          />
          {acpSessionId && acpSessionStatus !== 'stopped' ? (
            <Chip kind="agent" icon={<Terminal size={12} />}>
              <span className="voice-meta">
                {acpSessionAgentName || selectedAgentId} · {acpStatusLabel}
              </span>
            </Chip>
          ) : null}
        </div>

        {activeTab === 'chat' && activeThread ? (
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

        {activeTab === 'acp' ? (
          <div className="acp-panel-scroll" data-testid="acp-agents-panel">
            {!nativeTauri ? (
              <div className="acp-notice" data-testid="acp-desktop-only-notice">
                {t('acpDesktopOnlyNotice')}
              </div>
            ) : null}

            <section className="acp-card">
              <div className="acp-card__head">
                <div>
                  <h2 className="acp-card__title">
                    <Terminal size={16} />
                    <span>{t('acpLocalAgentsTitle')}</span>
                  </h2>
                  <p className="acp-card__subtitle">{t('acpLocalAgentsSubtitle')}</p>
                </div>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<RefreshCw size={13} />}
                  loading={acpDiscovering}
                  disabled={!nativeTauri}
                  data-testid="acp-refresh-discovery-btn"
                  onClick={() => void refreshAcpDiscovery()}
                >
                  {t('acpRefreshDiscoveryBtn')}
                </Button>
              </div>

              <div className="acp-agents-grid" data-testid="acp-discovered-agents-list">
                {acpAgents.map((agent) => {
                  const selected = agent.id === selectedAgentId;
                  return (
                    <button
                      key={agent.id}
                      type="button"
                      className={`acp-agent-tile ${selected ? 'acp-agent-tile--selected' : ''}`.trim()}
                      data-testid={`acp-agent-tile-${agent.id}`}
                      onClick={() => setSelectedAgentId(agent.id)}
                    >
                      <div className="acp-agent-tile__top">
                        <strong>{agent.name}</strong>
                        <Chip kind={agent.installed ? 'done' : 'neutral'}>
                          {agent.installed
                            ? t('acpAgentInstalledBadge')
                            : t('acpAgentMissingBadge')}
                        </Chip>
                      </div>
                      <span className="acp-agent-tile__path">
                        {agent.resolvedPath ?? agent.command}
                      </span>
                    </button>
                  );
                })}
              </div>

              <div className="acp-form-row">
                <label className="acp-field">
                  <span className="acp-field__label">{t('acpWorkingDirLabel')}</span>
                  <input
                    type="text"
                    className="acp-input acp-input--mono"
                    data-testid="acp-working-dir-input"
                    placeholder={t('acpWorkingDirPlaceholder')}
                    value={acpWorkingDir}
                    onChange={(e) => setAcpWorkingDir(e.target.value)}
                  />
                </label>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<FolderOpen size={14} />}
                  disabled={!nativeTauri}
                  onClick={() => void handlePickAcpDir()}
                >
                  {t('acpBrowseDirBtn')}
                </Button>
              </div>

              <div className="acp-form-row">
                <label className="acp-field">
                  <span className="acp-field__label">{t('acpCustomCommandLabel')}</span>
                  <input
                    type="text"
                    className="acp-input acp-input--mono"
                    data-testid="acp-custom-command-input"
                    placeholder={t('acpCustomCommandPlaceholder')}
                    value={acpCustomCommand}
                    onChange={(e) => setAcpCustomCommand(e.target.value)}
                  />
                </label>
                {!acpSessionId ? (
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    icon={<Play size={14} />}
                    loading={acpStarting}
                    disabled={!nativeTauri}
                    data-testid="acp-start-session-btn"
                    onClick={() => void handleStartAcpSession()}
                  >
                    {t('acpStartSessionBtn')}
                  </Button>
                ) : (
                  <div style={{ display: 'flex', gap: 8 }}>
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<RefreshCw size={13} />}
                      data-testid="acp-poll-session-btn"
                      onClick={() => void syncAcpSession(acpSessionId)}
                    >
                      {t('acpPollSessionBtn')}
                    </Button>
                    <Button
                      type="button"
                      variant="danger"
                      size="sm"
                      icon={<Square size={13} />}
                      data-testid="acp-stop-session-btn"
                      onClick={() => void handleStopAcpSession()}
                    >
                      {t('acpStopSessionBtn')}
                    </Button>
                  </div>
                )}
              </div>

              {acpSessionError ? (
                <div className="acp-error-banner" role="alert" data-testid="acp-session-error">
                  {acpSessionError}
                </div>
              ) : null}
            </section>

            <section className="acp-card">
              {acpSessionId ? (
                <>
                  <div className="acp-session-bar" data-testid="acp-active-session-bar">
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <Chip
                        kind={
                          acpSessionStatus === 'waiting_approval'
                            ? 'reminder'
                            : acpSessionStatus === 'error'
                              ? 'overdue'
                              : acpSessionStatus === 'ready'
                                ? 'done'
                                : 'agent'
                        }
                      >
                        {acpStatusLabel}
                      </Chip>
                      <strong>{acpSessionAgentName || selectedAgentId}</strong>
                      <span className="voice-meta" style={{ color: 'var(--brulion-fg-muted)' }}>
                        {acpWorkingDir}
                      </span>
                    </div>
                    {acpCapabilities ? (
                      <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                        <Chip kind="neutral">ACP v{acpCapabilities.protocolVersion}</Chip>
                        {acpCapabilities.agentVersion ? (
                          <Chip kind="neutral">{acpCapabilities.agentVersion}</Chip>
                        ) : null}
                      </div>
                    ) : null}
                  </div>

                  {acpApprovals.map((approval) => (
                    <div
                      key={approval.requestId}
                      className="agent-approval"
                      data-testid="acp-approval-card"
                    >
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 600 }}>
                        <ShieldAlert size={16} style={{ color: 'var(--brulion-accent)' }} />
                        <span>{t('acpApprovalCardTitle')}: {approval.title}</span>
                        {approval.kind ? <Chip kind="neutral">{approval.kind}</Chip> : null}
                      </div>
                      {approval.details ? (
                        <code className="agent-approval__cmd">{approval.details}</code>
                      ) : null}
                      {approval.diffs.length > 0 ? (
                        <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                          {approval.diffs.map((diff) => (
                            <code key={diff.path} className="agent-approval__cmd">
                              {diff.path}
                            </code>
                          ))}
                        </div>
                      ) : null}
                      <div className="agent-approval__actions">
                        <Button
                          type="button"
                          variant="primary"
                          size="sm"
                          loading={acpResolvingPermId === approval.requestId}
                          data-testid="acp-approval-approve-btn"
                          onClick={() => void handleRespondAcpPermission(approval.requestId, true)}
                        >
                          {t('acpApprovalApproveBtn')}
                        </Button>
                        <Button
                          type="button"
                          variant="danger"
                          size="sm"
                          loading={acpResolvingPermId === approval.requestId}
                          data-testid="acp-approval-reject-btn"
                          onClick={() => void handleRespondAcpPermission(approval.requestId, false)}
                        >
                          {t('acpApprovalRejectBtn')}
                        </Button>
                      </div>
                    </div>
                  ))}

                  <div className="acp-session-transcript" data-testid="acp-session-transcript">
                    {acpMessages.length === 0 ? (
                      <div style={{ color: 'var(--brulion-fg-muted)', fontSize: 13 }}>
                        {t('acpPromptPlaceholder')}
                      </div>
                    ) : (
                      acpMessages.map((msg) => (
                        <div
                          key={msg.id}
                          className={msg.role === 'user' ? 'agent-msg-user' : 'agent-msg-assistant'}
                        >
                          {msg.thoughts ? <div className="acp-thoughts">{msg.thoughts}</div> : null}
                          <div className="acp-msg-body">{msg.text}</div>
                        </div>
                      ))
                    )}
                  </div>

                  <form className="agents-composer" onSubmit={(e) => void handleSendAcpPrompt(e)}>
                    <textarea
                      className="agents-composer__input"
                      data-testid="acp-prompt-input"
                      placeholder={t('acpPromptPlaceholder')}
                      aria-label={t('acpPromptPlaceholder')}
                      value={acpPromptDraft}
                      onChange={(e) => setAcpPromptDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' && !e.shiftKey) {
                          e.preventDefault();
                          void handleSendAcpPrompt(e);
                        }
                      }}
                    />
                    <div className="agents-composer__foot">
                      <span className="voice-meta" style={{ color: 'var(--brulion-fg-faint)' }}>
                        {acpSessionId}
                      </span>
                      <Button
                        type="submit"
                        variant="primary"
                        size="sm"
                        icon={<Send size={14} />}
                        loading={acpSending}
                        disabled={!acpPromptDraft.trim() || acpSending}
                        data-testid="acp-send-prompt-btn"
                      >
                        {t('acpSendPromptBtn')}
                      </Button>
                    </div>
                  </form>
                </>
              ) : (
                <div style={{ color: 'var(--brulion-fg-muted)', fontSize: 13 }}>
                  {t('acpNoActiveSessionHint')}
                </div>
              )}
            </section>
          </div>
        ) : null}

        {activeTab === 'usage' ? (
          <div className="acp-panel-scroll" data-testid="acp-usage-limits-panel">
            {!nativeTauri ? (
              <div className="acp-notice">{t('acpDesktopOnlyNotice')}</div>
            ) : null}

            <section className="acp-card" data-testid="acp-usage-section">
              <div className="acp-card__head">
                <div>
                  <h2 className="acp-card__title">
                    <Activity size={16} />
                    <span>{t('acpUsageSectionTitle')}</span>
                  </h2>
                  <p className="acp-card__subtitle">
                    {t('acpUsageSectionSubtitle', {
                      date: usageSummary.pricesAsOf || '2026-11-24',
                    })}
                  </p>
                </div>
                <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
                  {[7, 30, 90].map((d) => (
                    <Chip
                      key={d}
                      kind={usageDays === d ? 'accent' : 'neutral'}
                      active={usageDays === d}
                      onClick={() => {
                        setUsageDays(d);
                        void refreshUsageAndLimits(d);
                      }}
                    >
                      {d === 7
                        ? t('acpUsageDays7')
                        : d === 30
                          ? t('acpUsageDays30')
                          : t('acpUsageDays90')}
                    </Chip>
                  ))}
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    icon={<RefreshCw size={13} />}
                    loading={usageLoading}
                    disabled={!nativeTauri}
                    data-testid="acp-usage-refresh-btn"
                    onClick={() => void refreshUsageAndLimits()}
                  >
                    {t('acpUsageRefreshBtn')}
                  </Button>
                </div>
              </div>

              <div className="acp-stats-grid" data-testid="acp-usage-stats-grid">
                <div className="acp-stat-box">
                  <span className="acp-stat-box__label">{t('acpUsageTotalTokensLabel')}</span>
                  <span className="acp-stat-box__value" data-testid="acp-usage-total-tokens">
                    {formatTokenCount(usageSummary.totalTokens)}
                  </span>
                  <span className="acp-stat-box__sub">
                    {usageSummary.totalTokens.toLocaleString()}
                  </span>
                </div>
                <div className="acp-stat-box">
                  <span className="acp-stat-box__label">{t('acpUsageInputOutputLabel')}</span>
                  <span className="acp-stat-box__value">
                    {formatTokenCount(usageSummary.inputTokens)} /{' '}
                    {formatTokenCount(usageSummary.outputTokens)}
                  </span>
                  <span className="acp-stat-box__sub">
                    {t('acpUsageCachedTokensLabel')}: {formatTokenCount(usageSummary.cachedTokens)}
                  </span>
                </div>
                <div className="acp-stat-box">
                  <span className="acp-stat-box__label">{t('acpUsageRequestsLabel')}</span>
                  <span className="acp-stat-box__value">{usageSummary.requests}</span>
                </div>
                <div className="acp-stat-box">
                  <span className="acp-stat-box__label">{t('acpUsageEstimatedCostLabel')}</span>
                  <span className="acp-stat-box__value" data-testid="acp-usage-cost-usd">
                    {formatUsdCost(usageSummary.estimatedCostUsd)}
                  </span>
                </div>
              </div>

              {usageSummary.models.length > 0 ? (
                <div>
                  <div className="acp-field__label" style={{ marginBottom: 6 }}>
                    {t('acpUsageModelsTitle')}
                  </div>
                  <table className="acp-table" data-testid="acp-usage-models-table">
                    <thead>
                      <tr>
                        <th>{t('acpUsageModelCol')}</th>
                        <th className="acp-num">{t('acpUsageTokensCol')}</th>
                        <th className="acp-num">{t('acpUsageRequestsCol')}</th>
                        <th className="acp-num">{t('acpUsageCostCol')}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {usageSummary.models.map((m) => (
                        <tr key={`${m.provider}:${m.model}`}>
                          <td>
                            <span style={{ fontWeight: 500 }}>{m.model}</span>{' '}
                            <Chip kind="neutral">{m.provider}</Chip>
                          </td>
                          <td className="acp-num">{formatTokenCount(m.totalTokens)}</td>
                          <td className="acp-num">{m.requests}</td>
                          <td className="acp-num">{formatUsdCost(m.estimatedCostUsd)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : (
                <div style={{ color: 'var(--brulion-fg-muted)', fontSize: 13 }}>
                  {t('acpUsageNoData')}
                </div>
              )}
            </section>

            <section className="acp-card" data-testid="acp-limits-section">
              <div className="acp-card__head">
                <div>
                  <h2 className="acp-card__title">
                    <Clock size={16} />
                    <span>{t('acpLimitsSectionTitle')}</span>
                  </h2>
                  <p className="acp-card__subtitle">{t('acpLimitsSectionSubtitle')}</p>
                </div>
              </div>

              {limitsStatus.accounts.length === 0 ? (
                <div style={{ color: 'var(--brulion-fg-muted)', fontSize: 13 }}>
                  {t('acpLimitsNoWindows')}
                </div>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                  {limitsStatus.accounts.map((acc) => (
                    <div
                      key={acc.provider}
                      className="acp-limit-account"
                      data-testid={`acp-limit-account-${acc.provider}`}
                    >
                      <div className="acp-drop-item__top">
                        <strong>{acc.accountLabel}</strong>
                        <Chip kind={acc.signedIn ? 'done' : 'neutral'}>
                          {acc.signedIn
                            ? t('acpLimitsSignedInBadge')
                            : t('acpLimitsSignedOutBadge')}
                        </Chip>
                      </div>
                      {acc.windows.length === 0 ? (
                        <div style={{ color: 'var(--brulion-fg-muted)', fontSize: 12 }}>
                          {t('acpLimitsNoWindows')}
                        </div>
                      ) : (
                        acc.windows.map((win) => {
                          const clamped = Math.max(0, Math.min(100, win.usedPercent));
                          const fillClass =
                            win.level === 'danger'
                              ? 'acp-progress-fill acp-progress-fill--danger'
                              : win.level === 'warning'
                                ? 'acp-progress-fill acp-progress-fill--warning'
                                : 'acp-progress-fill';
                          return (
                            <div key={win.id} className="acp-limit-window">
                              <div className="acp-limit-window__meta">
                                <span>{win.label}</span>
                                <span className="voice-meta">
                                  {clamped.toFixed(0)}%
                                  {win.resetsAt
                                    ? ` · ${t('acpLimitsResetsAt', { time: win.resetsAt })}`
                                    : ''}
                                </span>
                              </div>
                              <div
                                className="acp-progress-track"
                                role="progressbar"
                                aria-label={win.label}
                                aria-valuenow={Math.round(clamped)}
                                aria-valuemin={0}
                                aria-valuemax={100}
                              >
                                <div className={fillClass} style={{ width: `${clamped}%` }} />
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  ))}
                </div>
              )}
            </section>
          </div>
        ) : null}

        {activeTab === 'security' ? (
          <div className="acp-panel-scroll" data-testid="acp-secret-devices-panel">
            {!nativeTauri ? (
              <div className="acp-notice">{t('acpDesktopOnlyNotice')}</div>
            ) : null}

            <section className="acp-card" data-testid="acp-secret-drop-card">
              <div className="acp-card__head">
                <div>
                  <h2 className="acp-card__title">
                    <KeyRound size={16} />
                    <span>{t('acpSecretDropTitle')}</span>
                  </h2>
                  <p className="acp-card__subtitle">{t('acpSecretDropSubtitle')}</p>
                </div>
                {secretDrops.length > 0 ? (
                  <Button
                    type="button"
                    variant="danger"
                    size="sm"
                    icon={<Trash2 size={13} />}
                    disabled={secretBusy}
                    data-testid="acp-secret-discard-all-btn"
                    onClick={() => void handleDiscardAllSecrets()}
                  >
                    {t('acpSecretDiscardAllBtn')}
                  </Button>
                ) : null}
              </div>

              <form onSubmit={(e) => void handleCreateSecretDrop(e)} style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div className="acp-form-row">
                  <label className="acp-field">
                    <span className="acp-field__label">{t('acpSecretOwnerLabel')}</span>
                    <input
                      type="text"
                      className="acp-input acp-input--mono"
                      data-testid="acp-secret-owner-input"
                      value={secretOwner}
                      onChange={(e) => setSecretOwner(e.target.value)}
                    />
                  </label>
                  <label className="acp-field">
                    <span className="acp-field__label">{t('acpSecretLabelField')}</span>
                    <input
                      type="text"
                      className="acp-input"
                      data-testid="acp-secret-label-input"
                      placeholder={t('acpSecretLabelPlaceholder')}
                      value={secretLabel}
                      onChange={(e) => setSecretLabel(e.target.value)}
                    />
                  </label>
                </div>

                <div className="acp-form-row">
                  <label className="acp-field">
                    <span className="acp-field__label">{t('acpSecretValueLabel')}</span>
                    <input
                      type="password"
                      autoComplete="off"
                      className="acp-input acp-input--mono"
                      data-testid="acp-secret-value-input"
                      placeholder={t('acpSecretValuePlaceholder')}
                      value={secretValue}
                      onChange={(e) => setSecretValue(e.target.value)}
                    />
                  </label>
                  <div className="acp-field" style={{ flex: '0 0 auto', minWidth: 160 }}>
                    <span className="acp-field__label">{t('acpSecretTtlLabel')}</span>
                    <div style={{ display: 'flex', gap: 6 }}>
                      {(
                        [
                          { sec: 60, label: t('acpSecretTtl1m') },
                          { sec: 300, label: t('acpSecretTtl5m') },
                          { sec: 900, label: t('acpSecretTtl15m') },
                        ] as const
                      ).map((opt) => (
                        <Chip
                          key={opt.sec}
                          kind={secretTtlSeconds === opt.sec ? 'accent' : 'neutral'}
                          active={secretTtlSeconds === opt.sec}
                          onClick={() => setSecretTtlSeconds(opt.sec)}
                        >
                          {opt.label}
                        </Chip>
                      ))}
                    </div>
                  </div>
                  <Button
                    type="submit"
                    variant="primary"
                    size="sm"
                    icon={<KeyRound size={14} />}
                    loading={secretBusy}
                    disabled={!nativeTauri || !secretValue.trim()}
                    data-testid="acp-secret-create-btn"
                  >
                    {t('acpSecretCreateBtn')}
                  </Button>
                </div>
              </form>

              {secretDrops.length === 0 ? (
                <div style={{ color: 'var(--brulion-fg-muted)', fontSize: 13 }}>
                  {t('acpSecretEmpty')}
                </div>
              ) : (
                <div className="acp-drop-list" data-testid="acp-secret-drop-list">
                  {secretDrops.map((drop) => {
                    const expired = drop.expiresAtMs <= secretNowMs;
                    return (
                      <div
                        key={drop.id}
                        className="acp-drop-item"
                        data-testid="acp-secret-drop-item"
                      >
                        <div className="acp-drop-item__top">
                          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                            <strong>{drop.label}</strong>
                            <Chip kind="neutral">{drop.owner}</Chip>
                            <Chip kind="neutral">{drop.maskedPreview}</Chip>
                            <Chip kind={expired ? 'overdue' : 'reminder'}>
                              {expired
                                ? t('acpSecretExpiredLabel')
                                : t('acpSecretExpiresIn', {
                                    time: formatCountdown(drop.expiresAtMs, secretNowMs),
                                  })}
                            </Chip>
                          </div>
                          <Button
                            type="button"
                            variant="danger"
                            size="sm"
                            icon={<Trash2 size={13} />}
                            disabled={secretBusy}
                            data-testid="acp-secret-discard-btn"
                            onClick={() => void handleDiscardSecretOwner(drop.owner)}
                          >
                            {t('acpSecretDiscardNowBtn')}
                          </Button>
                        </div>
                        <div className="acp-drop-path">
                          <code>{drop.filePath}</code>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            icon={<Copy size={12} />}
                            onClick={() => void handleCopySecretPath(drop.filePath)}
                          >
                            {t('acpSecretCopyPathBtn')}
                          </Button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>

            <section className="acp-card" data-testid="acp-devices-card">
              <div className="acp-card__head">
                <div>
                  <h2 className="acp-card__title">
                    <Network size={16} />
                    <span>{t('acpDevicesSectionTitle')}</span>
                  </h2>
                  <p className="acp-card__subtitle">{t('acpDevicesSectionSubtitle')}</p>
                </div>
                <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                  <span data-testid="acp-tailscale-badge">
                    <Chip
                      kind={devicesState.tailscale.running ? 'done' : 'neutral'}
                      icon={<ShieldCheck size={12} />}
                    >
                      {devicesState.tailscale.running
                        ? `${t('acpTailscaleRunningBadge')}${devicesState.tailscale.tailnet ? ` · ${devicesState.tailscale.tailnet}` : ''}`
                        : t('acpTailscaleOfflineBadge')}
                    </Chip>
                  </span>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    icon={<RefreshCw size={13} />}
                    loading={devicesBusy}
                    disabled={!nativeTauri}
                    onClick={() => void refreshRemoteDevices()}
                  >
                    {t('acpUsageRefreshBtn')}
                  </Button>
                </div>
              </div>

              {devicesState.tailscale.running && devicesState.tailscale.dnsName ? (
                <div className="acp-notice">
                  <strong>{devicesState.tailscale.dnsName}</strong>
                  {devicesState.tailscale.ipv4 ? ` (${devicesState.tailscale.ipv4})` : ''}
                  {devicesState.tailscale.login ? ` · ${devicesState.tailscale.login}` : ''}
                </div>
              ) : null}

              <div className="acp-form-row">
                <label className="acp-field" style={{ flex: 2 }}>
                  <span className="acp-field__label">{t('acpOfferInputLabel')}</span>
                  <input
                    type="text"
                    className="acp-input acp-input--mono"
                    data-testid="acp-offer-input"
                    placeholder={t('acpOfferInputPlaceholder')}
                    value={offerInput}
                    onChange={(e) => setOfferInput(e.target.value)}
                  />
                </label>
                <label className="acp-field">
                  <span className="acp-field__label">{t('acpDeviceNameLabel')}</span>
                  <input
                    type="text"
                    className="acp-input"
                    data-testid="acp-device-name-input"
                    placeholder={t('acpDeviceNamePlaceholder')}
                    value={deviceNameInput}
                    onChange={(e) => setDeviceNameInput(e.target.value)}
                  />
                </label>
              </div>

              <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={!nativeTauri || devicesBusy || !offerInput.trim()}
                  data-testid="acp-inspect-offer-btn"
                  onClick={() => void handleInspectOffer()}
                >
                  {t('acpInspectOfferBtn')}
                </Button>
                <Button
                  type="button"
                  variant="primary"
                  size="sm"
                  loading={devicesBusy}
                  disabled={!nativeTauri || !offerInput.trim()}
                  data-testid="acp-pair-device-btn"
                  onClick={() => void handlePairDevice()}
                >
                  {t('acpPairDeviceBtn')}
                </Button>
              </div>

              {devicesError ? (
                <div className="acp-error-banner" role="alert">
                  {devicesError}
                </div>
              ) : null}

              {devicesState.inspectedOffer ? (
                <div className="acp-offer-preview" data-testid="acp-offer-preview">
                  <div className="acp-drop-item__top">
                    <strong>
                      {devicesState.inspectedOffer.displayName || devicesState.inspectedOffer.host}
                    </strong>
                    <Chip
                      kind={
                        devicesState.inspectedOffer.trusted ||
                        devicesState.inspectedOffer.isTailnetHost
                          ? 'done'
                          : 'reminder'
                      }
                    >
                      {devicesState.inspectedOffer.trusted ||
                      devicesState.inspectedOffer.isTailnetHost
                        ? t('acpTrustBadgeTrusted')
                        : t('acpTrustBadgeUntrusted')}
                    </Chip>
                  </div>
                  <div className="voice-meta">{devicesState.inspectedOffer.url}</div>
                  {devicesState.inspectedOffer.trustReason ? (
                    <div style={{ color: 'var(--brulion-fg-muted)' }}>
                      {devicesState.inspectedOffer.trustReason}
                    </div>
                  ) : null}
                </div>
              ) : null}

              {devicesState.notebookOffers.length > 0 ? (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                  <div className="acp-field__label">{t('acpNotebookOffersTitle')}</div>
                  {devicesState.notebookOffers.map((offer) => (
                    <div key={offer.url} className="acp-device-item">
                      <div className="acp-device-item__top">
                        <div>
                          <strong>{offer.host}</strong>{' '}
                          <span className="voice-meta" style={{ color: 'var(--brulion-fg-muted)' }}>
                            {offer.url}
                          </span>
                        </div>
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          onClick={() => void handlePairDevice(offer.url, offer.host)}
                        >
                          {t('acpPairDeviceBtn')}
                        </Button>
                      </div>
                    </div>
                  ))}
                </div>
              ) : null}

              {devicesState.devices.length === 0 ? (
                <div style={{ color: 'var(--brulion-fg-muted)', fontSize: 13 }}>
                  {t('acpDevicesEmpty')}
                </div>
              ) : (
                <div className="acp-device-list" data-testid="acp-paired-devices-list">
                  {devicesState.devices.map((dev) => (
                    <div
                      key={dev.id}
                      className="acp-device-item"
                      data-testid="acp-paired-device-item"
                    >
                      <div className="acp-device-item__top">
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                          <Laptop size={15} />
                          <strong>{dev.name}</strong>
                          <Chip kind={dev.tailnetTrusted ? 'done' : 'neutral'}>
                            {dev.tailnetTrusted
                              ? t('acpTrustBadgeTrusted')
                              : t('acpTrustBadgeUntrusted')}
                          </Chip>
                          {dev.hasToken ? (
                            <Chip kind="accent">{t('acpDeviceHasTokenBadge')}</Chip>
                          ) : null}
                        </div>
                        <Button
                          type="button"
                          variant="danger"
                          size="sm"
                          icon={<Trash2 size={13} />}
                          disabled={devicesBusy}
                          data-testid="acp-remove-device-btn"
                          onClick={() => void handleRemoveDevice(dev.id)}
                        >
                          {t('acpRemoveDeviceBtn')}
                        </Button>
                      </div>
                      <div className="voice-meta" style={{ color: 'var(--brulion-fg-muted)' }}>
                        {dev.url}
                        {dev.agents.length > 0 ? ` · ${dev.agents.join(', ')}` : ''}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </section>
          </div>
        ) : null}
      </div>
    </div>
  );
}
