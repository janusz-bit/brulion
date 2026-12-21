import {
  ArrowRight,
  Bell,
  Check,
  CheckSquare,
  CircleAlert,
  Copy,
  Eye,
  EyeOff,
  FileEdit,
  FilePlus2,
  Info,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  RotateCw,
  Tag,
  Trash2,
  TriangleAlert,
  Zap,
} from 'lucide-react';
import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Badge, Button, Chip, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  automationRulesDelete,
  automationRulesList,
  automationRulesSave,
  automationRulesTestFire,
  automationUriBuild,
  automationUriExecute,
  automationUriKeyAction,
  automationUriPreview,
  automationUriSetPolicy,
  automationUriStatus,
  hookServerClearLog,
  hookServerConfigure,
  hookServerRestart,
  hookServerRotateToken,
  hookServerStatus,
  isWasmRuntime,
  subscribeAutomationRuleFired,
  subscribeHookServerStatus,
  type AutomationUriPreviewDto,
  type AutomationUriStatusDto,
  type HookServerStatusDto,
  type VaultAutomationRuleDto,
  type VaultAutomationRuleInput,
  type VaultRuleActionKind,
  type VaultRuleTriggerKind,
} from '@/rpc';
import { copySecret } from '@/shell/copySecret';
import { useAppStore } from '@/store/appStore';
import {
  InlineConfirm,
  SettingsCard,
  SettingsSaveStatus,
  SettingsSwitchRow,
  type SaveStatusState,
} from './SettingsM7Primitives';

export type ServerState = 'off' | 'starting' | 'running' | 'restarting' | 'error';

export function StatusPill({
  state,
  label,
  meta,
  title,
  testId,
}: {
  state: ServerState;
  label: string;
  meta?: string;
  title?: string;
  testId?: string;
}) {
  return (
    <span
      className="m9b-status"
      data-state={state}
      role="status"
      aria-live="off"
      title={title}
      data-testid={testId}
    >
      <span className="m9b-status__dot" aria-hidden="true" />
      <span>{label}</span>
      {meta ? <span className="m9b-status__meta">· {meta}</span> : null}
    </span>
  );
}

export function SecretPill({
  value,
  masked = true,
  revealable = true,
  copyDisabled = false,
  copyLabel,
  ariaLabel,
  hiddenLabel,
  showLabel,
  hideLabel,
  inactive = false,
  onCopy,
  testId,
}: {
  value: string | null;
  masked?: boolean;
  revealable?: boolean;
  copyDisabled?: boolean;
  copyLabel: string;
  ariaLabel: string;
  hiddenLabel?: string;
  showLabel?: string;
  hideLabel?: string;
  inactive?: boolean;
  onCopy: () => void;
  testId: string;
}) {
  const { t } = useI18n();
  const [revealed, setRevealed] = useState(false);
  const [copied, setCopied] = useState(false);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (!revealed) return;
    const timer = window.setTimeout(() => setRevealed(false), 30_000);
    return () => window.clearTimeout(timer);
  }, [revealed]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
        copyTimerRef.current = null;
      }
    };
  }, []);

  const handleCopy = () => {
    if (copyDisabled) return;
    onCopy();
    setCopied(true);
    if (copyTimerRef.current !== null) {
      clearTimeout(copyTimerRef.current);
    }
    copyTimerRef.current = setTimeout(() => {
      copyTimerRef.current = null;
      setCopied(false);
    }, 1500);
  };

  const isMasked = masked && !revealed;
  const display = !value
    ? '—'
    : isMasked
      ? '••••••••••••'
      : value;

  return (
    <div className="m9b-secret-row">
      <div
        className="m9b-secret"
        data-masked={isMasked ? 'true' : 'false'}
        data-inactive={inactive ? 'true' : 'false'}
        aria-label={isMasked && hiddenLabel ? hiddenLabel : ariaLabel}
        data-testid={testId}
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
        tabIndex={0}
      >
        {display}
      </div>
      {masked && revealable && value ? (
        <Button
          variant="icon"
          size="sm"
          aria-pressed={revealed}
          aria-label={revealed ? (hideLabel ?? t('settingsIoHideSecret')) : (showLabel ?? t('settingsIoShowSecret'))}
          onClick={() => setRevealed((prev) => !prev)}
          data-testid={`${testId}-reveal`}
        >
          {revealed ? <EyeOff size={14} /> : <Eye size={14} />}
        </Button>
      ) : null}
      <Button
        variant="ghost"
        size="sm"
        disabled={!value || inactive || copyDisabled}
        onClick={handleCopy}
        data-testid={`${testId}-copy`}
      >
        {copied ? <Check size={13} /> : <Copy size={13} />}
        <span>{copied ? t('commonCopied') : copyLabel}</span>
      </Button>
    </div>
  );
}

export function LogDrawer({
  title,
  lines,
  defaultOpen = false,
  onClear,
  clearLabel,
  emptyLabel,
  countLabel,
  logAriaLabel,
  testId,
}: {
  title: string;
  lines: string[];
  defaultOpen?: boolean;
  onClear: () => void;
  clearLabel: string;
  emptyLabel: string;
  countLabel: string;
  logAriaLabel: string;
  testId: string;
}) {
  const preRef = useRef<HTMLPreElement | null>(null);

  useEffect(() => {
    const el = preRef.current;
    if (!el) return;
    const nearBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
    if (nearBottom) {
      el.scrollTop = el.scrollHeight;
    }
  }, [lines]);

  return (
    <details className="sp-details" open={defaultOpen} data-testid={testId}>
      <summary className="sp-details__summary">
        <span>{title}</span>
        <span className="sp-details__summary-meta">{countLabel}</span>
      </summary>
      <div className="sp-details__body">
        <pre
          ref={preRef}
          className="m9b-log"
          role="log"
          aria-live="off"
          aria-label={logAriaLabel}
          // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
          tabIndex={0}
          data-testid={`${testId}-body`}
        >
          {lines.length === 0 ? (
            <span className="m9b-log__empty">{emptyLabel}</span>
          ) : (
            lines.map((line, idx) => {
              const isErr = /fail|error|err|refused|unauthorized/i.test(line);
              return (
                <span
                  key={`${idx}-${line.slice(0, 24)}`}
                  className={`m9b-log__line ${isErr ? 'm9b-log__line--err' : ''}`.trim()}
                >
                  {line}
                </span>
              );
            })
          )}
        </pre>
        <div className="m9b-actions m9b-actions--end">
          <Button
            variant="ghost"
            size="sm"
            disabled={lines.length === 0}
            onClick={onClear}
            data-testid={`${testId}-clear`}
          >
            {clearLabel}
          </Button>
        </div>
      </div>
    </details>
  );
}

export function ScheduleLoopPill({
  active,
  lastCheckedAt,
  intervalSeconds = 30,
}: {
  active: boolean;
  lastCheckedAt?: string;
  intervalSeconds?: number;
}) {
  const { t } = useI18n();
  const state: ServerState = active ? 'running' : 'off';
  const label = active
    ? t('scheduleLoopRunning', { seconds: intervalSeconds })
    : t('scheduleLoopOff');
  const meta = active
    ? lastCheckedAt
      ? t('scheduleLoopChecked', { ago: lastCheckedAt })
      : t('scheduleLoopNotYet')
    : undefined;

  return (
    <StatusPill
      state={state}
      label={label}
      meta={meta}
      title={t('scheduleLoopAria', {
        seconds: intervalSeconds,
        ago: lastCheckedAt || t('scheduleLoopNotYet'),
      })}
      testId="schedule-loop-pill"
    />
  );
}

// ---------------------------------------------------------------------------
// 1. Reactive Vault Rules Card
// ---------------------------------------------------------------------------

interface RuleDraft {
  name: string;
  enabled: boolean;
  trigger: VaultRuleTriggerKind;
  filterFolder: string;
  filterTag: string;
  filterContains: string;
  action: VaultRuleActionKind;
  actionTarget: string;
  actionPayload: string;
  cooldownSeconds: string;
}

const EMPTY_RULE_DRAFT: RuleDraft = {
  name: '',
  enabled: true,
  trigger: 'task_completed',
  filterFolder: '',
  filterTag: '',
  filterContains: '',
  action: 'append_daily',
  actionTarget: '',
  actionPayload: '- {{page}}: {{task}}',
  cooldownSeconds: '10',
};

function triggerIcon(trigger: VaultRuleTriggerKind) {
  switch (trigger) {
    case 'note_created':
      return <FilePlus2 size={12} />;
    case 'note_edited':
      return <FileEdit size={12} />;
    case 'tag_added':
      return <Tag size={12} />;
    case 'task_completed':
      return <CheckSquare size={12} />;
    case 'app_start':
      return <Zap size={12} />;
  }
}

function VaultRulesCard({
  nativeTauri,
  onMetaLoaded,
}: {
  nativeTauri: boolean;
  onMetaLoaded?: (meta: { active: boolean; lastCheckedAt: string }) => void;
}) {
  const { t, tp } = useI18n();
  const extensions = useAppStore((s) => s.extensions);
  const pushToast = useAppStore((s) => s.pushToast);
  const canUseRules = nativeTauri || isWasmRuntime();

  const [rules, setRules] = useState<VaultAutomationRuleDto[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [draft, setDraft] = useState<RuleDraft>(EMPTY_RULE_DRAFT);
  const [saveStatus, setSaveStatus] = useState<SaveStatusState>('idle');
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testResults, setTestResults] = useState<
    Record<string, { ok: boolean; message: string }>
  >({});

  const nameInputRef = useRef<HTMLInputElement | null>(null);
  const mountedRef = useRef(true);
  const testResultTimersRef = useRef<Map<string, ReturnType<typeof setTimeout>>>(new Map());
  const nameFieldId = useId();
  const triggerFieldId = useId();
  const actionFieldId = useId();

  const extensionCommands = useMemo(() => {
    const out: Array<{ id: string; label: string }> = [];
    for (const ext of extensions) {
      for (const cmd of ext.commands) {
        out.push({ id: `${ext.id}/${cmd.id}`, label: `${ext.name}: ${cmd.title}` });
      }
    }
    return out;
  }, [extensions]);

  const loadRules = useCallback(async () => {
    if (!canUseRules) {
      setRules([]);
      setLoadError(null);
      onMetaLoaded?.({ active: false, lastCheckedAt: '' });
      return;
    }
    try {
      setLoadError(null);
      const res = await automationRulesList();
      setRules(res.rules);
      onMetaLoaded?.({
        active: res.backgroundLoopActive,
        lastCheckedAt: res.lastScheduleCheckAt,
      });
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : t('vaultRuleLoadFailed'));
      setRules([]);
    }
  }, [canUseRules, onMetaLoaded, t]);

  useEffect(() => {
    void loadRules();
    if (!canUseRules) return;
    return subscribeAutomationRuleFired(() => {
      void loadRules();
    });
  }, [loadRules, canUseRules]);

  useEffect(() => {
    mountedRef.current = true;
    const timers = testResultTimersRef.current;
    return () => {
      mountedRef.current = false;
      for (const timer of timers.values()) {
        clearTimeout(timer);
      }
      timers.clear();
    };
  }, []);

  useEffect(() => {
    if (!formOpen) return;
    const timer = setTimeout(() => nameInputRef.current?.focus(), 20);
    return () => clearTimeout(timer);
  }, [formOpen]);

  const triggerLabel = (tr: VaultRuleTriggerKind) => {
    switch (tr) {
      case 'note_created':
        return t('vaultRuleTriggerNoteCreated');
      case 'note_edited':
        return t('vaultRuleTriggerNoteEdited');
      case 'tag_added':
        return t('vaultRuleTriggerTagAdded');
      case 'task_completed':
        return t('vaultRuleTriggerTaskCompleted');
      case 'app_start':
        return t('vaultRuleTriggerAppStart');
    }
  };

  const actionLabel = (act: VaultRuleActionKind) => {
    switch (act) {
      case 'append_daily':
        return t('vaultRuleActionAppendDaily');
      case 'append_to_page':
        return t('vaultRuleActionAppendPage');
      case 'add_tag':
        return t('vaultRuleActionAddTag');
      case 'create_task':
        return t('vaultRuleActionCreateTask');
      case 'run_ai_prompt':
        return t('vaultRuleActionAiPrompt');
      case 'run_extension_command':
        return t('vaultRuleActionRunExtension');
      case 'notify':
        return t('vaultRuleActionNotify');
    }
  };

  const openNewForm = (preset?: Partial<RuleDraft>) => {
    setEditingId(null);
    setDraft({ ...EMPTY_RULE_DRAFT, ...preset });
    setSaveStatus('idle');
    setFormOpen(true);
  };

  const openEditForm = (rule: VaultAutomationRuleDto) => {
    setEditingId(rule.id);
    setDraft({
      name: rule.name,
      enabled: rule.enabled,
      trigger: rule.trigger,
      filterFolder: rule.filterFolder,
      filterTag: rule.filterTag,
      filterContains: rule.filterContains,
      action: rule.action,
      actionTarget: rule.actionTarget,
      actionPayload: rule.actionPayload,
      cooldownSeconds: String(rule.cooldownSeconds),
    });
    setSaveStatus('idle');
    setFormOpen(true);
  };

  const cooldownNum = Number.parseInt(draft.cooldownSeconds, 10);
  const cooldownInvalid = Number.isNaN(cooldownNum) || cooldownNum < 0 || cooldownNum > 86400;
  const needsTarget =
    draft.action === 'append_to_page' ||
    draft.action === 'add_tag' ||
    draft.action === 'run_extension_command';
  const targetEmpty = needsTarget && draft.actionTarget.trim().length === 0;
  const canSave = draft.name.trim().length > 0 && !cooldownInvalid && !targetEmpty;

  const handleSave = async () => {
    if (!canSave || !canUseRules) return;
    setSaveStatus('saving');
    try {
      const input: VaultAutomationRuleInput = {
        id: editingId,
        name: draft.name.trim(),
        enabled: draft.enabled,
        trigger: draft.trigger,
        filterFolder: draft.filterFolder.trim(),
        filterTag: draft.filterTag.trim(),
        filterContains: draft.filterContains.trim(),
        action: draft.action,
        actionTarget: draft.actionTarget.trim(),
        actionPayload: draft.actionPayload.trim(),
        cooldownSeconds: Math.max(1, cooldownNum),
      };
      await automationRulesSave(input);
      setSaveStatus('saved');
      pushToast({ id: `m9b-rule-saved-${Date.now()}`, message: t('vaultRuleSaved'), tone: 'success' });
      setFormOpen(false);
      setEditingId(null);
      await loadRules();
    } catch (err) {
      setSaveStatus('error');
      pushToast({
        id: `m9b-rule-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleToggleRule = async (rule: VaultAutomationRuleDto) => {
    if (!canUseRules) return;
    try {
      await automationRulesSave({
        id: rule.id,
        name: rule.name,
        enabled: !rule.enabled,
        trigger: rule.trigger,
        filterFolder: rule.filterFolder,
        filterTag: rule.filterTag,
        filterContains: rule.filterContains,
        action: rule.action,
        actionTarget: rule.actionTarget,
        actionPayload: rule.actionPayload,
        cooldownSeconds: rule.cooldownSeconds,
      });
      await loadRules();
    } catch (err) {
      pushToast({
        id: `m9b-rule-toggle-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleDeleteRule = async (id: string) => {
    if (!canUseRules) return;
    try {
      await automationRulesDelete(id);
      setConfirmDeleteId(null);
      await loadRules();
    } catch (err) {
      pushToast({
        id: `m9b-rule-del-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleTestFire = async (id: string) => {
    if (!canUseRules) return;
    setTestingId(id);
    const prevTimer = testResultTimersRef.current.get(id);
    if (prevTimer !== undefined) {
      clearTimeout(prevTimer);
      testResultTimersRef.current.delete(id);
    }
    try {
      const res = await automationRulesTestFire(id);
      if (!mountedRef.current) return;
      setTestResults((prev) => ({
        ...prev,
        [id]: { ok: res.ok, message: res.summary },
      }));
      await loadRules();
      if (!mountedRef.current) return;
      const existing = testResultTimersRef.current.get(id);
      if (existing !== undefined) clearTimeout(existing);
      const timer = setTimeout(() => {
        testResultTimersRef.current.delete(id);
        if (!mountedRef.current) return;
        setTestResults((prev) => {
          const next = { ...prev };
          delete next[id];
          return next;
        });
      }, 6000);
      testResultTimersRef.current.set(id, timer);
    } catch (err) {
      if (!mountedRef.current) return;
      setTestResults((prev) => ({
        ...prev,
        [id]: { ok: false, message: err instanceof Error ? err.message : String(err) },
      }));
    } finally {
      if (mountedRef.current) setTestingId(null);
    }
  };

  const targetFieldLabel = () => {
    switch (draft.action) {
      case 'append_to_page':
        return t('vaultRuleTargetPage');
      case 'add_tag':
        return t('vaultRuleTargetTag');
      case 'create_task':
        return t('vaultRuleTargetTask');
      case 'run_ai_prompt':
        return t('vaultRuleTargetPrompt');
      case 'run_extension_command':
        return t('vaultRuleTargetCommand');
      case 'notify':
        return t('vaultRuleTargetNotify');
      default:
        return t('vaultRuleTargetLine');
    }
  };

  return (
    <SettingsCard
      title={t('vaultRuleCardTitle')}
      description={t('vaultRuleCardDesc')}
      testId="vault-rules-card"
      dataCard="vault-rules"
      headerRight={
        canUseRules ? (
          <Button
            variant="secondary"
            size="sm"
            onClick={() => openNewForm()}
            data-testid="vault-rules-new-btn"
          >
            <Plus size={14} />
            <span>{t('vaultRuleNew')}</span>
          </Button>
        ) : undefined
      }
    >
      {!canUseRules ? (
        <p className="sp-hint">{t('commonUnavailableInBuild')}</p>
      ) : loadError ? (
        <div className="sp-inline-error">
          <span>{loadError}</span>
          <Button variant="ghost" size="sm" onClick={() => void loadRules()}>
            {t('commonRetry')}
          </Button>
        </div>
      ) : rules === null ? (
        <div>
          <div className="m9b-skel" />
          <div className="m9b-skel" />
        </div>
      ) : (
        <div className="m9b-rules" data-testid="vault-rules-list">
          {formOpen ? (
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
            <form
              className="m9b-form"
              data-testid="vault-rule-form"
              onSubmit={(e) => {
                e.preventDefault();
                void handleSave();
              }}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  setFormOpen(false);
                }
              }}
            >
              <div className="m9b-grid">
                <div className="m9b-field m9b-grid__full">
                  <label className="m9b-field__label" htmlFor={nameFieldId}>
                    {t('vaultRuleFieldName')}
                  </label>
                  <input
                    ref={nameInputRef}
                    id={nameFieldId}
                    className="b-field"
                    type="text"
                    value={draft.name}
                    placeholder={t('vaultRuleFieldNamePlaceholder')}
                    onChange={(e) => setDraft((d) => ({ ...d, name: e.target.value }))}
                    data-testid="vault-rule-name"
                  />
                </div>

                <div className="m9b-field">
                  <label className="m9b-field__label" htmlFor={triggerFieldId}>
                    {t('vaultRuleFieldTrigger')}
                  </label>
                  <select
                    id={triggerFieldId}
                    className="b-field"
                    value={draft.trigger}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        trigger: e.target.value as VaultRuleTriggerKind,
                      }))
                    }
                    data-testid="vault-rule-trigger"
                  >
                    <option value="note_created">{t('vaultRuleTriggerNoteCreated')}</option>
                    <option value="note_edited">{t('vaultRuleTriggerNoteEdited')}</option>
                    <option value="tag_added">{t('vaultRuleTriggerTagAdded')}</option>
                    <option value="task_completed">{t('vaultRuleTriggerTaskCompleted')}</option>
                    <option value="app_start">{t('vaultRuleTriggerAppStart')}</option>
                  </select>
                </div>

                <div className="m9b-field">
                  <label className="m9b-field__label" htmlFor={actionFieldId}>
                    {t('vaultRuleFieldAction')}
                  </label>
                  <select
                    id={actionFieldId}
                    className="b-field"
                    value={draft.action}
                    onChange={(e) =>
                      setDraft((d) => ({
                        ...d,
                        action: e.target.value as VaultRuleActionKind,
                      }))
                    }
                    data-testid="vault-rule-action"
                  >
                    <option value="append_daily">{t('vaultRuleActionAppendDaily')}</option>
                    <option value="append_to_page">{t('vaultRuleActionAppendPage')}</option>
                    <option value="add_tag">{t('vaultRuleActionAddTag')}</option>
                    <option value="create_task">{t('vaultRuleActionCreateTask')}</option>
                    <option value="run_ai_prompt">{t('vaultRuleActionAiPrompt')}</option>
                    <option value="run_extension_command">
                      {t('vaultRuleActionRunExtension')}
                    </option>
                    <option value="notify">{t('vaultRuleActionNotify')}</option>
                  </select>
                </div>
              </div>

              {draft.trigger !== 'app_start' ? (
                <fieldset className="m9b-form__group">
                  <legend className="m9b-form__legend">{t('vaultRuleFieldOnlyIf')}</legend>
                  <div className="m9b-form__grid3">
                    <div className="m9b-field">
                      <label className="m9b-field__label">{t('vaultRuleFieldFolder')}</label>
                      <input
                        className="b-field"
                        type="text"
                        value={draft.filterFolder}
                        placeholder={t('vaultRuleFieldFolderPlaceholder')}
                        onChange={(e) =>
                          setDraft((d) => ({ ...d, filterFolder: e.target.value }))
                        }
                        data-testid="vault-rule-filter-folder"
                      />
                    </div>
                    <div className="m9b-field">
                      <label className="m9b-field__label">
                        {draft.trigger === 'tag_added'
                          ? t('vaultRuleFieldTagAdded')
                          : t('vaultRuleFieldTag')}
                      </label>
                      <input
                        className="b-field"
                        type="text"
                        value={draft.filterTag}
                        placeholder={t('vaultRuleFieldTagPlaceholder')}
                        onChange={(e) => setDraft((d) => ({ ...d, filterTag: e.target.value }))}
                        data-testid="vault-rule-filter-tag"
                      />
                    </div>
                    <div className="m9b-field">
                      <label className="m9b-field__label">{t('vaultRuleFieldText')}</label>
                      <input
                        className="b-field"
                        type="text"
                        value={draft.filterContains}
                        placeholder={t('vaultRuleFieldTextPlaceholder')}
                        onChange={(e) =>
                          setDraft((d) => ({ ...d, filterContains: e.target.value }))
                        }
                        data-testid="vault-rule-filter-text"
                      />
                    </div>
                  </div>
                </fieldset>
              ) : null}

              <div className="m9b-grid">
                <div className="m9b-field m9b-grid__full">
                  <label className="m9b-field__label">{targetFieldLabel()}</label>
                  {draft.action === 'run_ai_prompt' ? (
                    <textarea
                      className="b-field"
                      rows={3}
                      value={draft.actionPayload}
                      onChange={(e) =>
                        setDraft((d) => ({ ...d, actionPayload: e.target.value }))
                      }
                      data-testid="vault-rule-target"
                    />
                  ) : draft.action === 'run_extension_command' ? (
                    <select
                      className="b-field"
                      value={draft.actionTarget}
                      onChange={(e) =>
                        setDraft((d) => ({ ...d, actionTarget: e.target.value }))
                      }
                      aria-invalid={targetEmpty || undefined}
                      data-testid="vault-rule-target"
                    >
                      <option value="">—</option>
                      {extensionCommands.map((cmd) => (
                        <option key={cmd.id} value={cmd.id}>
                          {cmd.label}
                        </option>
                      ))}
                    </select>
                  ) : (
                    <input
                      className="b-field"
                      type="text"
                      value={
                        draft.action === 'append_to_page' || draft.action === 'add_tag'
                          ? draft.actionTarget
                          : draft.actionPayload
                      }
                      onChange={(e) => {
                        const val = e.target.value;
                        if (draft.action === 'append_to_page' || draft.action === 'add_tag') {
                          setDraft((d) => ({ ...d, actionTarget: val }));
                        } else {
                          setDraft((d) => ({ ...d, actionPayload: val }));
                        }
                      }}
                      aria-invalid={targetEmpty || undefined}
                      data-testid="vault-rule-target"
                    />
                  )}
                  <span className="sp-hint">{t('vaultRuleTargetHint')}</span>
                </div>

                <div className="m9b-field">
                  <label className="m9b-field__label">{t('vaultRuleFieldCooldown')}</label>
                  <div className="m9b-field__suffix">
                    <input
                      className="b-field sp-field--short"
                      type="number"
                      min={0}
                      max={86400}
                      value={draft.cooldownSeconds}
                      onChange={(e) =>
                        setDraft((d) => ({ ...d, cooldownSeconds: e.target.value }))
                      }
                      aria-invalid={cooldownInvalid}
                      data-testid="vault-rule-cooldown"
                    />
                    <span className="m9b-field__unit">{t('vaultRuleCooldownUnit')}</span>
                  </div>
                  {cooldownInvalid ? (
                    <span className="sp-inline-error">{t('vaultRuleErrCooldown')}</span>
                  ) : (
                    <span className="sp-hint">{t('vaultRuleCooldownHint')}</span>
                  )}
                </div>
              </div>

              <div className="m9b-actions">
                <SettingsSaveStatus status={saveStatus} />
                <span className="m9b-actions__spacer" />
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    setFormOpen(false);
                    setEditingId(null);
                  }}
                  data-testid="vault-rule-cancel"
                >
                  {t('commonCancel')}
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  type="submit"
                  disabled={!canSave || saveStatus === 'saving'}
                  data-testid="vault-rule-save"
                >
                  {t('commonSave')}
                </Button>
              </div>
            </form>
          ) : null}

          {rules.length === 0 && !formOpen ? (
            <div data-testid="vault-rules-empty">
              <p className="sp-hint">{t('vaultRuleEmpty')}</p>
              <div className="m9b-templates">
                <button
                  type="button"
                  className="m9b-template-row"
                  data-testid="vault-rule-template-log-tasks"
                  onClick={() =>
                    openNewForm({
                      name: t('vaultRuleTplLogTasksTitle'),
                      trigger: 'task_completed',
                      action: 'append_daily',
                      actionPayload: '- ✓ {{task}} ({{page}})',
                    })
                  }
                >
                  <CheckSquare size={18} />
                  <span className="m9b-template-row__text">
                    <span className="m9b-template-row__title">
                      {t('vaultRuleTplLogTasksTitle')}
                    </span>
                    <span className="m9b-template-row__desc">
                      {t('vaultRuleTplLogTasksDesc')}
                    </span>
                  </span>
                  <Plus size={16} />
                </button>
                <button
                  type="button"
                  className="m9b-template-row"
                  data-testid="vault-rule-template-tag-inbox"
                  onClick={() =>
                    openNewForm({
                      name: t('vaultRuleTplTagInboxTitle'),
                      trigger: 'note_created',
                      filterFolder: 'Inbox',
                      action: 'add_tag',
                      actionTarget: 'inbox',
                    })
                  }
                >
                  <Tag size={18} />
                  <span className="m9b-template-row__text">
                    <span className="m9b-template-row__title">
                      {t('vaultRuleTplTagInboxTitle')}
                    </span>
                    <span className="m9b-template-row__desc">
                      {t('vaultRuleTplTagInboxDesc')}
                    </span>
                  </span>
                  <Plus size={16} />
                </button>
                <button
                  type="button"
                  className="m9b-template-row"
                  data-testid="vault-rule-template-start-notify"
                  onClick={() =>
                    openNewForm({
                      name: t('vaultRuleTplStartNotifyTitle'),
                      trigger: 'app_start',
                      action: 'notify',
                      actionPayload: 'Review today’s plan ({{date}})',
                    })
                  }
                >
                  <Bell size={18} />
                  <span className="m9b-template-row__text">
                    <span className="m9b-template-row__title">
                      {t('vaultRuleTplStartNotifyTitle')}
                    </span>
                    <span className="m9b-template-row__desc">
                      {t('vaultRuleTplStartNotifyDesc')}
                    </span>
                  </span>
                  <Plus size={16} />
                </button>
              </div>
            </div>
          ) : null}

          {rules.map((rule) => {
            const isAgentAction =
              rule.action === 'run_ai_prompt' || rule.action === 'run_extension_command';
            const testRes = testResults[rule.id];
            return (
              <div
                key={rule.id}
                className="m9b-rule"
                data-enabled={rule.enabled ? 'true' : 'false'}
                data-testid={`vault-rule-row-${rule.id}`}
              >
                <button
                  type="button"
                  role="switch"
                  aria-checked={rule.enabled}
                  aria-label={t('vaultRuleToggleAria', { name: rule.name })}
                  className={`b-switch${rule.enabled ? ' b-switch--on' : ''}`}
                  data-checked={rule.enabled ? 'true' : 'false'}
                  onClick={() => void handleToggleRule(rule)}
                  data-testid={`vault-rule-toggle-${rule.id}`}
                >
                  <span className="b-switch__track" aria-hidden="true">
                    <span className="b-switch__thumb" />
                  </span>
                </button>

                <div className="m9b-rule__main">
                  <div className="m9b-rule__line">
                    <span className="m9b-rule__title">{rule.name}</span>
                    <span className="m9b-rule__flow">
                      <Chip kind="neutral">
                        {triggerIcon(rule.trigger)}
                        <span>{triggerLabel(rule.trigger)}</span>
                      </Chip>
                      <ArrowRight size={12} aria-hidden="true" />
                      <Badge kind={isAgentAction ? 'agent' : 'neutral'}>
                        {actionLabel(rule.action)}
                      </Badge>
                    </span>
                  </div>
                  <div className="m9b-rule__meta">
                    {rule.filterFolder ? (
                      <>
                        {t('vaultRuleFilterFolder', { value: rule.filterFolder })} ·{' '}
                      </>
                    ) : null}
                    {rule.filterTag ? (
                      <>
                        {t('vaultRuleFilterTag', { value: `#${rule.filterTag}` })} ·{' '}
                      </>
                    ) : null}
                    {rule.filterContains ? (
                      <>
                        {t('vaultRuleFilterText', { value: rule.filterContains })} ·{' '}
                      </>
                    ) : null}
                    {tp('vaultRuleRuns', rule.runCount)} ·{' '}
                    {rule.lastStatus === 'error' ? (
                      <span className="m9b-rule__meta-fail" title={rule.lastError}>
                        <CircleAlert size={12} />
                        <span>{t('vaultRuleLastFailed')}</span>
                      </span>
                    ) : rule.lastTriggeredAt ? (
                      t('vaultRuleFired', { ago: rule.lastTriggeredAt })
                    ) : (
                      t('vaultRuleNeverFired')
                    )}
                  </div>
                </div>

                <div className="m9b-rule__actions">
                  {confirmDeleteId === rule.id ? (
                    <InlineConfirm
                      prompt={t('vaultRuleDeleteConfirm', { name: rule.name })}
                      confirmLabel={t('commonDelete')}
                      onConfirm={() => void handleDeleteRule(rule.id)}
                      onCancel={() => setConfirmDeleteId(null)}
                      testId={`vault-rule-delete-confirm-${rule.id}`}
                    />
                  ) : (
                    <>
                      <Button
                        variant="icon"
                        size="sm"
                        title={t('vaultRuleTestFire')}
                        aria-label={t('vaultRuleTestFire')}
                        disabled={testingId === rule.id}
                        onClick={() => void handleTestFire(rule.id)}
                        data-testid={`vault-rule-test-${rule.id}`}
                      >
                        {testingId === rule.id ? <Spinner size={14} /> : <Play size={14} />}
                      </Button>
                      <Button
                        variant="icon"
                        size="sm"
                        title={t('vaultRuleEdit')}
                        aria-label={t('vaultRuleEdit')}
                        onClick={() => openEditForm(rule)}
                        data-testid={`vault-rule-edit-${rule.id}`}
                      >
                        <Pencil size={14} />
                      </Button>
                      <Button
                        variant="icon"
                        size="sm"
                        title={t('vaultRuleDelete')}
                        aria-label={t('vaultRuleDelete')}
                        onClick={() => setConfirmDeleteId(rule.id)}
                        data-testid={`vault-rule-delete-${rule.id}`}
                      >
                        <Trash2 size={14} />
                      </Button>
                    </>
                  )}
                </div>

                {testRes ? (
                  <div
                    className={testRes.ok ? 'm9b-rule__result' : 'sp-inline-error'}
                    role="status"
                    data-testid={`vault-rule-result-${rule.id}`}
                  >
                    {testRes.ok ? <Check size={13} /> : <CircleAlert size={13} />}
                    <span>
                      {testRes.ok
                        ? t('vaultRuleTestOk', { message: testRes.message })
                        : t('vaultRuleTestFailed', { message: testRes.message })}
                    </span>
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      )}
    </SettingsCard>
  );
}

// ---------------------------------------------------------------------------
// 2. `brulion://` URI Automation & Device Key Card
// ---------------------------------------------------------------------------

type UriBuilderAction = 'capture' | 'task' | 'append' | 'open' | 'new';

function UriAutomationCard({ nativeTauri }: { nativeTauri: boolean }) {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);

  const [status, setStatus] = useState<AutomationUriStatusDto>({
    policy: 'ask',
    hasKey: false,
    key: '',
    vaultPath: '',
  });
  const [confirmKeyAction, setConfirmKeyAction] = useState<'renew' | 'remove' | null>(null);
  const [action, setAction] = useState<UriBuilderAction>('capture');
  const [page, setPage] = useState('');
  const [heading, setHeading] = useState('');
  const [text, setText] = useState('');
  const [remind, setRemind] = useState('');
  const [includeKey, setIncludeKey] = useState(false);
  const [builtUri, setBuiltUri] = useState('brulion://capture');
  const [redactedUri, setRedactedUri] = useState('brulion://capture');
  const [plan, setPlan] = useState<AutomationUriPreviewDto | null>(null);
  const [planBusy, setPlanBusy] = useState(false);

  const loadUriStatus = useCallback(async () => {
    if (!nativeTauri) return;
    try {
      const s = await automationUriStatus();
      setStatus(s);
    } catch {
      // Keep default state in mock/unmocked environments
    }
  }, [nativeTauri]);

  useEffect(() => {
    void loadUriStatus();
  }, [loadUriStatus]);

  useEffect(() => {
    let active = true;
    void automationUriBuild({
      action,
      page: action === 'append' || action === 'open' ? page : '',
      title: action === 'new' ? page : '',
      heading: action === 'append' || action === 'open' ? heading : '',
      text: action !== 'open' ? text : '',
      remind: action === 'task' ? remind : '',
      includeKey: includeKey && status.hasKey && action !== 'open',
    }).then((res) => {
      if (!active) return;
      setBuiltUri(res.uri);
      setRedactedUri(res.redactedUri);
      setPlan(null);
    });
    return () => {
      active = false;
    };
  }, [action, page, heading, text, remind, includeKey, status.hasKey]);

  const missingFields = useMemo(() => {
    const out: string[] = [];
    if ((action === 'capture' || action === 'task') && !text.trim()) {
      out.push(t('uriLinkFieldText'));
    }
    if ((action === 'append' || action === 'open') && !page.trim()) {
      out.push(t('uriLinkFieldPage'));
    }
    if (action === 'append' && !text.trim()) {
      out.push(t('uriLinkFieldText'));
    }
    if (action === 'new' && !page.trim()) {
      out.push(t('uriLinkFieldTitle'));
    }
    return out;
  }, [action, page, text, t]);

  const handlePolicyChange = async (next: 'ask' | 'key' | 'off') => {
    if (!nativeTauri) return;
    const updated = await automationUriSetPolicy(next);
    setStatus(updated);
  };

  const handleKeyAction = async (act: 'create' | 'renew' | 'remove') => {
    if (!nativeTauri) return;
    try {
      const updated = await automationUriKeyAction(act);
      setStatus(updated);
      setConfirmKeyAction(null);
      if (act === 'remove') setIncludeKey(false);
    } catch (err) {
      pushToast({
        id: `m9b-uri-key-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleCopy = (val: string, secret = false) => {
    if (secret) {
      void copySecret(val).catch(() => {});
    } else if (navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(val);
    }
    pushToast({ id: `m9b-copy-${Date.now()}`, message: t('commonCopied'), tone: 'success' });
  };

  const handleTryIt = async () => {
    if (!nativeTauri || missingFields.length > 0) return;
    setPlanBusy(true);
    try {
      if (action === 'open') {
        const res = await automationUriExecute(builtUri, true);
        pushToast({
          id: `m9b-uri-open-${Date.now()}`,
          message: res.ok ? t('uriLinkDone') : res.message,
          tone: res.ok ? 'success' : 'warning',
        });
      } else {
        const preview = await automationUriPreview(builtUri);
        setPlan(preview);
      }
    } catch (err) {
      pushToast({
        id: `m9b-uri-plan-err-${Date.now()}`,
        message: t('uriLinkPlanFailed', {
          message: err instanceof Error ? err.message : String(err),
        }),
        tone: 'danger',
      });
    } finally {
      setPlanBusy(false);
    }
  };

  const handleConfirmPlan = async () => {
    if (!nativeTauri) return;
    setPlanBusy(true);
    try {
      const res = await automationUriExecute(builtUri, true);
      setPlan(null);
      pushToast({
        id: `m9b-uri-run-${Date.now()}`,
        message: res.ok ? `${t('uriLinkDone')}: ${res.path || res.action}` : res.message,
        tone: res.ok ? 'success' : 'warning',
      });
    } finally {
      setPlanBusy(false);
    }
  };

  const policyHelp =
    status.policy === 'ask'
      ? t('uriLinkPolicyAskHelp')
      : status.policy === 'key'
        ? t('uriLinkPolicyOpenOnlyHelp')
        : t('uriLinkPolicyOffHelp');

  return (
    <SettingsCard
      title={t('uriLinkCardTitle')}
      description={t('uriLinkCardDesc')}
      testId="uri-link-card"
      dataCard="uri-links"
    >
      <div className="m9b-uri-card">
        <div className="sp-subgroup">
          <div className="sp-row">
            <div>
              <div className="settings-field-title">{t('uriLinkPolicyLabel')}</div>
              <div
                className="settings-field-desc"
                aria-live="polite"
                data-testid="uri-link-policy-help"
              >
                {policyHelp}
              </div>
            </div>
            <SegmentedControl
              value={status.policy}
              onChange={(v) => void handlePolicyChange(v as 'ask' | 'key' | 'off')}
              ariaLabel={t('uriLinkPolicyLabel')}
              testIdPrefix="uri-link-policy"
              options={[
                { value: 'ask', label: t('uriLinkPolicyAsk') },
                { value: 'key', label: t('uriLinkPolicyOpenOnly') },
                { value: 'off', label: t('uriLinkPolicyOff') },
              ]}
            />
          </div>
          {status.policy === 'off' ? <p className="sp-hint">{t('uriLinkOffNote')}</p> : null}
        </div>

        <fieldset
          className="m9b-form__group"
          disabled={status.policy === 'off' || !nativeTauri}
          style={status.policy === 'off' ? { opacity: 0.55 } : undefined}
        >
          <div className="sp-subgroup">
            <div className="sp-row">
              <div>
                <div className="settings-field-title">{t('uriLinkKeyTitle')}</div>
                <div className="settings-field-desc">
                  {status.hasKey ? t('uriLinkKeyWithDesc') : t('uriLinkKeyDesc')}
                </div>
              </div>
              {!status.hasKey ? (
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => void handleKeyAction('create')}
                  data-testid="uri-link-key-create"
                >
                  {t('uriLinkKeyCreate')}
                </Button>
              ) : null}
            </div>

            {status.hasKey ? (
              <div className="m9b-server">
                <SecretPill
                  value={status.key}
                  masked
                  revealable
                  copyLabel={t('uriLinkKeyCopy')}
                  ariaLabel={t('uriLinkKeyTitle')}
                  hiddenLabel={t('uriLinkKeyHidden')}
                  showLabel={t('uriLinkKeyShow')}
                  hideLabel={t('uriLinkKeyHide')}
                  onCopy={() => handleCopy(status.key, true)}
                  testId="uri-link-key"
                />
                <div className="m9b-actions">
                  {confirmKeyAction === 'renew' ? (
                    <InlineConfirm
                      prompt={t('uriLinkKeyNewConfirm')}
                      confirmLabel={t('uriLinkKeyNew')}
                      onConfirm={() => void handleKeyAction('renew')}
                      onCancel={() => setConfirmKeyAction(null)}
                    />
                  ) : confirmKeyAction === 'remove' ? (
                    <InlineConfirm
                      prompt={t('uriLinkKeyRemoveConfirm')}
                      confirmLabel={t('uriLinkKeyRemove')}
                      onConfirm={() => void handleKeyAction('remove')}
                      onCancel={() => setConfirmKeyAction(null)}
                    />
                  ) : (
                    <>
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => setConfirmKeyAction('renew')}
                        data-testid="uri-link-key-renew"
                      >
                        <RefreshCw size={13} />
                        <span>{t('uriLinkKeyNew')}</span>
                      </Button>
                      <Button
                        variant="danger"
                        size="sm"
                        onClick={() => setConfirmKeyAction('remove')}
                        data-testid="uri-link-key-remove"
                      >
                        {t('uriLinkKeyRemove')}
                      </Button>
                    </>
                  )}
                </div>
              </div>
            ) : null}
          </div>

          <div className="sp-subgroup" data-testid="uri-link-builder">
            <div className="settings-field-title">{t('uriLinkBuilderTitle')}</div>
            <div className="m9b-scroll-x">
              <SegmentedControl
                value={action}
                onChange={(v) => setAction(v as UriBuilderAction)}
                ariaLabel={t('uriLinkBuilderAria')}
                testIdPrefix="uri-link-action"
                options={[
                  { value: 'capture', label: t('uriLinkActionQuickNote') },
                  { value: 'task', label: t('uriLinkActionTask') },
                  { value: 'append', label: t('uriLinkActionAddToPage') },
                  { value: 'open', label: t('uriLinkActionOpen') },
                  { value: 'new', label: t('uriLinkActionNewPage') },
                ]}
              />
            </div>

            <div className="m9b-grid">
              {action === 'append' || action === 'open' || action === 'new' ? (
                <div className="m9b-field">
                  <label className="m9b-field__label">
                    {action === 'new' ? t('uriLinkFieldTitle') : t('uriLinkFieldPage')}
                  </label>
                  <input
                    className="b-field"
                    type="text"
                    value={page}
                    onChange={(e) => setPage(e.target.value)}
                    data-testid="uri-link-field-page"
                  />
                </div>
              ) : null}

              {action === 'append' || action === 'open' ? (
                <div className="m9b-field">
                  <label className="m9b-field__label">
                    {t('uriLinkFieldHeading')} ({t('uriLinkFieldHeadingHint')})
                  </label>
                  <input
                    className="b-field"
                    type="text"
                    value={heading}
                    onChange={(e) => setHeading(e.target.value)}
                    data-testid="uri-link-field-heading"
                  />
                </div>
              ) : null}

              {action !== 'open' ? (
                <div className="m9b-field m9b-grid__full">
                  <label className="m9b-field__label">{t('uriLinkFieldText')}</label>
                  <input
                    className="b-field"
                    type="text"
                    value={text}
                    onChange={(e) => setText(e.target.value)}
                    data-testid="uri-link-field-text"
                  />
                </div>
              ) : null}

              {action === 'task' ? (
                <div className="m9b-field">
                  <label className="m9b-field__label">{t('uriLinkFieldRemind')}</label>
                  <input
                    className="b-field"
                    type="text"
                    value={remind}
                    placeholder={t('uriLinkFieldRemindPlaceholder')}
                    onChange={(e) => setRemind(e.target.value)}
                    data-testid="uri-link-field-remind"
                  />
                </div>
              ) : null}
            </div>

            {action !== 'open' ? (
              <SettingsSwitchRow
                title={t('uriLinkIncludeKey')}
                description={status.hasKey ? t('uriLinkIncludeKeyDesc') : t('uriLinkIncludeKeyNone')}
                checked={includeKey && status.hasKey}
                disabled={!status.hasKey}
                onChange={setIncludeKey}
                testId="uri-link-include-key"
              />
            ) : null}

            <div
              className="m9b-uri"
              role="textbox"
              aria-readonly="true"
              aria-label={t('uriLinkPreviewAria')}
              data-testid="uri-link-preview"
              tabIndex={0}
            >
              {redactedUri}
            </div>

            {missingFields.length > 0 ? (
              <p className="sp-hint">
                {t('uriLinkMissing', { fields: missingFields.join(', ') })}
              </p>
            ) : null}

            <div className="m9b-actions">
              <Button
                variant="secondary"
                size="sm"
                disabled={missingFields.length > 0}
                // With the key in it the link is as secret as the key.
                onClick={() => handleCopy(builtUri, builtUri !== redactedUri)}
                data-testid="uri-link-copy"
              >
                <Copy size={13} />
                <span>{t('uriLinkCopy')}</span>
              </Button>
              <Button
                variant="ghost"
                size="sm"
                disabled={missingFields.length > 0 || planBusy || !nativeTauri}
                onClick={() => void handleTryIt()}
                data-testid="uri-link-try"
              >
                {planBusy ? <Spinner size={13} /> : <Play size={13} />}
                <span>{t('uriLinkTry')}</span>
              </Button>
            </div>

            {plan ? (
              <div className="m9b-plan" data-testid="uri-link-plan">
                <Info size={16} />
                <div className="m9b-plan__text">
                  {plan.ok ? (
                    <>
                      <div>
                        <strong>{plan.action}</strong> → <code>{plan.targetPath || t('planTargetFallback')}</code>
                      </div>
                      {plan.previewText ? (
                        <div className="m9b-plan__quote">{plan.previewText}</div>
                      ) : null}
                    </>
                  ) : (
                    <span className="sp-inline-error">
                      {t('uriLinkPlanFailed', { message: plan.error })}
                    </span>
                  )}
                </div>
                <div className="m9b-actions">
                  {plan.ok ? (
                    <Button
                      variant="secondary"
                      size="sm"
                      disabled={planBusy}
                      onClick={() => void handleConfirmPlan()}
                      data-testid="uri-link-plan-confirm"
                    >
                      {t('uriLinkPlanConfirm')}
                    </Button>
                  ) : null}
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => setPlan(null)}
                    data-testid="uri-link-plan-cancel"
                  >
                    {t('commonCancel')}
                  </Button>
                </div>
              </div>
            ) : null}
          </div>
        </fieldset>
      </div>
    </SettingsCard>
  );
}

// ---------------------------------------------------------------------------
// 3. Chat Hooks Server Card
// ---------------------------------------------------------------------------

function ChatHooksCard({ nativeTauri }: { nativeTauri: boolean }) {
  const { t, tp } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);

  const [status, setStatus] = useState<HookServerStatusDto | null>(null);
  const [portDraft, setPortDraft] = useState('8791');
  const [publicUrlDraft, setPublicUrlDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const [confirmRotate, setConfirmRotate] = useState(false);
  const [freshToken, setFreshToken] = useState<string | null>(null);

  const loadStatus = useCallback(async () => {
    if (!nativeTauri) return;
    try {
      const s = await hookServerStatus();
      setStatus(s);
      setPortDraft(String(s.port));
      setPublicUrlDraft(s.publicUrl);
    } catch {
      // Keep previous status when unavailable
    }
  }, [nativeTauri]);

  useEffect(() => {
    void loadStatus();
    if (!nativeTauri) return;
    return subscribeHookServerStatus((s) => {
      setStatus(s);
    });
  }, [loadStatus, nativeTauri]);

  const portNum = Number.parseInt(portDraft, 10);
  const portInvalid = Number.isNaN(portNum) || portNum < 1024 || portNum > 65535;

  const stateLabel = (st: HookServerStatusDto['state']) => {
    switch (st) {
      case 'running':
        return t('chatHooksStateRunning');
      case 'starting':
        return t('chatHooksStateStarting');
      case 'error':
        return t('chatHooksStateError');
      default:
        return t('chatHooksStateOff');
    }
  };

  const handleToggle = async () => {
    if (!nativeTauri || busy) return;
    setBusy(true);
    try {
      const next = await hookServerConfigure({
        enabled: !(status?.enabled ?? false),
        port: portInvalid ? 8791 : portNum,
        publicUrl: publicUrlDraft.trim(),
      });
      setStatus(next);
    } catch (err) {
      pushToast({
        id: `m9b-hook-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setBusy(false);
    }
  };

  const handleScopeChange = async (address: 'local' | 'tailnet') => {
    if (!nativeTauri) return;
    try {
      const next = await hookServerConfigure({ address });
      setStatus(next);
    } catch (err) {
      pushToast({
        id: `m9b-hook-scope-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleApplyConfig = async () => {
    if (!nativeTauri || portInvalid) return;
    try {
      const next = await hookServerConfigure({
        port: portNum,
        publicUrl: publicUrlDraft.trim(),
      });
      setStatus(next);
    } catch (err) {
      pushToast({
        id: `m9b-hook-cfg-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleRestart = async () => {
    if (!nativeTauri || busy) return;
    setBusy(true);
    try {
      const next = await hookServerRestart();
      setStatus(next);
    } catch (err) {
      pushToast({
        id: `m9b-hook-restart-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setBusy(false);
    }
  };

  const handleRotateToken = async () => {
    if (!nativeTauri) return;
    try {
      const next = await hookServerRotateToken();
      setStatus(next);
      if (next.revealedToken) setFreshToken(next.revealedToken);
      setConfirmRotate(false);
    } catch (err) {
      pushToast({
        id: `m9b-hook-rot-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleClearLog = async () => {
    if (!nativeTauri) return;
    try {
      const next = await hookServerClearLog();
      setStatus(next);
    } catch (err) {
      pushToast({
        id: `m9b-hook-log-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const currentState = status?.state ?? 'off';
  const enabled = Boolean(status?.enabled);
  const restartNeeded =
    enabled &&
    (portDraft !== String(status?.port ?? 8791) || publicUrlDraft.trim() !== (status?.publicUrl ?? ''));

  return (
    <SettingsCard
      title={t('chatHooksCardTitle')}
      description={t('chatHooksCardDesc')}
      testId="chat-hooks-card"
      dataCard="chat-hooks"
      headerRight={
        <div className="m9b-head-controls">
          <StatusPill
            state={currentState}
            label={stateLabel(currentState)}
            testId="chat-hooks-status"
          />
          {nativeTauri ? (
            <button
              type="button"
              role="switch"
              aria-checked={enabled}
              aria-busy={busy}
              aria-label={t('chatHooksToggleAria')}
              className={`b-switch${enabled ? ' b-switch--on' : ''}`}
              data-checked={enabled ? 'true' : 'false'}
              onClick={() => void handleToggle()}
              data-testid="chat-hooks-toggle"
            >
              <span className="b-switch__track" aria-hidden="true">
                <span className="b-switch__thumb" />
              </span>
            </button>
          ) : null}
        </div>
      }
    >
      {!nativeTauri ? (
        <p className="sp-hint">{t('commonUnavailableInBuild')}</p>
      ) : (
        <div className="m9b-server">
          {status?.error ? (
            <div className="sp-inline-error" data-testid="chat-hooks-error">
              <CircleAlert size={14} />
              <span>{status.error}</span>
              <Button variant="ghost" size="sm" onClick={() => void handleRestart()}>
                {t('commonRetry')}
              </Button>
            </div>
          ) : null}

          <div className="sp-row">
            <span className="settings-field-title">{t('chatHooksScopeLabel')}</span>
            <SegmentedControl
              value={status?.address ?? 'local'}
              onChange={(v) => void handleScopeChange(v as 'local' | 'tailnet')}
              ariaLabel={t('chatHooksScopeLabel')}
              testIdPrefix="chat-hooks-scope"
              options={[
                { value: 'local', label: t('chatHooksScopeLocal') },
                { value: 'tailnet', label: t('chatHooksScopeTailnet') },
              ]}
            />
          </div>

          {status?.address === 'tailnet' ? (
            <div
              className="m9b-inline-status"
              data-tone={status.tailnetName ? 'ok' : 'warn'}
              data-testid="chat-hooks-tailnet-status"
            >
              {status.tailnetName ? (
                <>
                  <Check size={14} />
                  <span>
                    {t('chatHooksTailnetOk', { host: status.tailnetName })}
                  </span>
                </>
              ) : (
                <>
                  <TriangleAlert size={14} />
                  <span>{t('chatHooksTailnetMissing')}</span>
                </>
              )}
            </div>
          ) : null}

          <div className="m9b-grid">
            <div className="m9b-field">
              <label className="m9b-field__label">{t('chatHooksPort')}</label>
              <input
                className="b-field sp-field--short sp-field--mono"
                type="text"
                inputMode="numeric"
                value={portDraft}
                onChange={(e) => setPortDraft(e.target.value)}
                onBlur={() => void handleApplyConfig()}
                aria-invalid={portInvalid}
                data-testid="chat-hooks-port"
              />
              {portInvalid ? (
                <span className="sp-inline-error">{t('chatHooksPortError')}</span>
              ) : null}
            </div>

            <div className="m9b-field">
              <label className="m9b-field__label">{t('chatHooksPublicUrl')}</label>
              <input
                className="b-field sp-field--mono"
                type="url"
                value={publicUrlDraft}
                placeholder="https://…"
                onChange={(e) => setPublicUrlDraft(e.target.value)}
                onBlur={() => void handleApplyConfig()}
                data-testid="chat-hooks-public-url"
              />
              <span className="sp-hint">{t('chatHooksPublicUrlHint')}</span>
            </div>
          </div>

          <div className="m9b-field">
            <span className="m9b-field__label">{t('chatHooksBaseUrl')}</span>
            <SecretPill
              value={status?.baseUrl ?? 'http://127.0.0.1:8791'}
              masked={false}
              inactive={!enabled}
              copyLabel={t('uriLinkKeyCopy')}
              ariaLabel={t('chatHooksBaseUrl')}
              onCopy={() => {
                if (status?.baseUrl && navigator.clipboard?.writeText) {
                  void navigator.clipboard.writeText(status.baseUrl);
                }
                pushToast({ id: `m9b-hook-url-${Date.now()}`, message: t('commonCopied'), tone: 'success' });
              }}
              testId="chat-hooks-base-url"
            />
            {!enabled ? <span className="sp-hint">{t('chatHooksBaseUrlOff')}</span> : null}
          </div>

          <div className="m9b-field">
            <span className="m9b-field__label m9b-field__label--mono">
              {status?.tokenEnvVar ?? 'BRULION_APP_HOOK_TOKEN'}
            </span>
            <SecretPill
              value={freshToken ?? status?.maskedToken ?? ''}
              masked
              revealable={Boolean(freshToken)}
              copyDisabled={!freshToken}
              copyLabel={t('uriLinkKeyCopy')}
              ariaLabel={status?.tokenEnvVar ?? 'BRULION_APP_HOOK_TOKEN'}
              hiddenLabel={t('chatHooksTokenHidden')}
              showLabel={t('chatHooksTokenShow')}
              hideLabel={t('chatHooksTokenHide')}
              onCopy={() => {
                if (!freshToken) return;
                void copySecret(freshToken).catch(() => {});
                pushToast({ id: `m9b-hook-tok-${Date.now()}`, message: t('commonCopied'), tone: 'success' });
              }}
              testId="chat-hooks-token"
            />
          </div>

          <div className="m9b-actions">
            {confirmRotate ? (
              <InlineConfirm
                prompt={t('chatHooksTokenRotateConfirm')}
                confirmLabel={t('chatHooksTokenRotate')}
                onConfirm={() => void handleRotateToken()}
                onCancel={() => setConfirmRotate(false)}
              />
            ) : (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setConfirmRotate(true)}
                data-testid="chat-hooks-token-rotate"
              >
                <RefreshCw size={13} />
                <span>{t('chatHooksTokenRotate')}</span>
              </Button>
            )}
            <span className="m9b-actions__spacer" />
            {restartNeeded ? (
              <span className="sp-hint">{t('chatHooksRestartNeeded')}</span>
            ) : null}
            <Button
              variant="secondary"
              size="sm"
              disabled={!enabled || busy}
              onClick={() => void handleRestart()}
              data-testid="chat-hooks-restart"
            >
              <RotateCw size={13} />
              <span>{t('chatHooksRestart')}</span>
            </Button>
          </div>

          <LogDrawer
            title={t('chatHooksLogTitle')}
            lines={status?.log ?? []}
            defaultOpen={currentState === 'error'}
            onClear={() => void handleClearLog()}
            clearLabel={t('chatHooksLogClear')}
            emptyLabel={t('chatHooksLogEmpty')}
            countLabel={tp('chatHooksLogCount', status?.log.length ?? 0)}
            logAriaLabel={t('chatHooksLogAria')}
            testId="chat-hooks-log"
          />
        </div>
      )}
    </SettingsCard>
  );
}

// ---------------------------------------------------------------------------
// Exported Composite Section for Settings → Automation
// ---------------------------------------------------------------------------

export function SettingsAutomationM9b({
  nativeTauri,
  onScheduleLoopMeta,
}: {
  nativeTauri: boolean;
  onScheduleLoopMeta?: (meta: { active: boolean; lastCheckedAt: string }) => void;
}) {
  return (
    <div className="sp-stack" data-testid="settings-automation-m9b">
      <VaultRulesCard nativeTauri={nativeTauri} onMetaLoaded={onScheduleLoopMeta} />
      <UriAutomationCard nativeTauri={nativeTauri} />
      <ChatHooksCard nativeTauri={nativeTauri} />
    </div>
  );
}
