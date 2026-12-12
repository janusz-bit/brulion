/*
 * Wave 13B — Unified Agents + Code Mode (T3 Code layout) building blocks.
 *
 * Small, presentational pieces used by `AgentsView`: the `Agents ▾` destination switcher that
 * replaces the folded desktop rail, collapsible sidebar sections, the searchable provider-grouped
 * model chooser, the live plan checklist, the inline approval card with `1 / 2 / 3` key caps and
 * the compact usage / limits footer.
 */
import { Database } from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  BRULION_ICONS,
  BrulionIcon,
  Button,
  Chip,
  Kbd,
  Spinner,
  type BrulionIconName,
} from '@/components';
import { getAgentsSwitcherDestinations, getPluginDestinations } from '@/shell/destinations';
import { useI18n } from '@/i18n/useI18n';
import type { TranslationKey } from '@/i18n';
import type {
  AcpAgentInfoDto,
  AgentApproval,
  AgentLimitWindowDto,
  AgentLimitsStatusDto,
  AgentPlanStep,
  AgentThread,
  AgentUsageModelDto,
  AgentUsageSummaryDto,
  AiConfigDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { readCurrentViewport } from '@/shell/useViewport';

export type AgentsScope = 'notes' | 'projects';
export type ApprovalDecision = 'once' | 'always' | 'reject';
export type ApprovalShortcutKey = '1' | '2' | '3';

/** Threads that work against the notebook / vault (as opposed to a git project / worktree). */
export function threadHasVaultAccess(thread: AgentThread): boolean {
  const explicit = (thread as AgentThread & { hasVaultAccess?: boolean }).hasVaultAccess;
  if (typeof explicit === 'boolean') return explicit;
  return thread.mode === 'notes';
}

/** Maps a `1 / 2 / 3` key cap to the matching approval decision. */
export function decisionForShortcut(key: ApprovalShortcutKey): ApprovalDecision {
  return key === '1' ? 'once' : key === '2' ? 'always' : 'reject';
}

/** True when keyboard focus sits in a text field, so global shortcuts must stay silent. */
export function isEditableTarget(target: EventTarget | null): boolean {
  if (!target || typeof (target as HTMLElement).tagName !== 'string') return false;
  const el = target as HTMLElement;
  const tag = el.tagName.toLowerCase();
  if (tag === 'input' || tag === 'textarea' || tag === 'select') return true;
  return el.isContentEditable || el.getAttribute('contenteditable') === 'true';
}

/**
 * Wires the `1` (allow once), `2` (allow for session) and `3` (deny) approval shortcuts on
 * `window` while a request is pending and focus is not inside an input / textarea.
 */
export function useApprovalKeyShortcuts(handler: ((key: ApprovalShortcutKey) => void) | null) {
  const handlerRef = useRef(handler);
  handlerRef.current = handler;
  const enabled = handler !== null;

  useEffect(() => {
    if (!enabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
      if (event.key !== '1' && event.key !== '2' && event.key !== '3') return;
      if (isEditableTarget(event.target)) return;
      const current = handlerRef.current;
      if (!current) return;
      event.preventDefault();
      current(event.key);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [enabled]);
}

/** Closes a popover on outside pointer-down or Escape. */
function useDismissablePopover(
  open: boolean,
  rootRef: React.RefObject<HTMLElement | null>,
  close: () => void,
) {
  useAndroidBackHandler(open, BACK_PRIORITY.POPOVER, close);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: MouseEvent) => {
      const root = rootRef.current;
      if (root && event.target instanceof Node && !root.contains(event.target)) close();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        close();
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [open, rootRef, close]);
}

/* ------------------------------------------------------------------------------------------ */
/* Agents ▾ destination switcher                                                               */
/* ------------------------------------------------------------------------------------------ */

export function AgentsDestinationSwitcher() {
  const { t } = useI18n();
  const navigate = useAppStore((s) => s.navigate);
  const extensions = useAppStore((s) => s.extensions);
  const extensionOverlay = useAppStore((s) => s.extensionOverlay);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const platform = useAppStore((s) => s.platform);
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const close = useMemo(() => () => setOpen(false), []);
  useDismissablePopover(open, rootRef, close);

  const destinations = getAgentsSwitcherDestinations({ extensions, platform });
  const pluginDestinations = getPluginDestinations({
    overlay: extensionOverlay,
    extensions,
    restrictedMode,
  });

  return (
    <div className="agents-unified-switcher" ref={rootRef}>
      <button
        type="button"
        className="agents-unified-switcher__btn"
        data-testid="agents-destination-switcher"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={t('agentsUnifiedSwitcherAria')}
        onClick={() => setOpen((prev) => !prev)}
      >
        <BrulionIcon name="sparkles" size={15} />
        <span className="agents-unified-switcher__label">{t('navAgents')}</span>
        <BrulionIcon name="chevron-down" size={13} className="agents-unified-switcher__chevron" />
      </button>
      {open ? (
        <div
          className="agents-unified-switcher__menu"
          role="menu"
          aria-label={t('agentsUnifiedSwitcherMenuAria')}
          data-testid="agents-destination-menu"
        >
          <div className="agents-unified-switcher__menu-title">{t('agentsUnifiedSwitcherMenuTitle')}</div>
          <div className="agents-unified-switcher__card">
            {destinations.map((item) => {
              const iconNode =
                item.icon === 'database' ? (
                  <Database size={16} strokeWidth={1.85} aria-hidden="true" />
                ) : (
                  <BrulionIcon
                    name={item.icon in BRULION_ICONS ? (item.icon as BrulionIconName) : 'puzzle'}
                    size={16}
                  />
                );
              return (
                <button
                  key={item.id}
                  type="button"
                  role="menuitem"
                  className="agents-unified-switcher__item"
                  data-testid={`agents-destination-${item.id}`}
                  onClick={() => {
                    setOpen(false);
                    void navigate({ destination: item.id });
                  }}
                >
                  {iconNode}
                  <span className="agents-unified-switcher__item-label">{t(item.labelKey)}</span>
                  <BrulionIcon
                    name="chevron-right"
                    size={14}
                    className="agents-unified-switcher__item-chevron"
                  />
                </button>
              );
            })}
            {pluginDestinations.map((dest) => (
              <button
                key={`ext:${dest.extension}:${dest.viewId}`}
                type="button"
                role="menuitem"
                className="agents-unified-switcher__item"
                data-testid={`agents-destination-ext-${dest.extension}`}
                onClick={() => {
                  setOpen(false);
                  void navigate({
                    destination: 'extension',
                    extensionId: dest.extension,
                    viewId: dest.viewId,
                  });
                }}
              >
                <BrulionIcon
                  name={dest.icon in BRULION_ICONS ? (dest.icon as BrulionIconName) : 'puzzle'}
                  size={16}
                />
                <span className="agents-unified-switcher__item-label">{dest.label}</span>
                <BrulionIcon
                  name="chevron-right"
                  size={14}
                  className="agents-unified-switcher__item-chevron"
                />
              </button>
            ))}
          </div>
        </div>
      ) : null}
    </div>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Collapsible sidebar section                                                                 */
/* ------------------------------------------------------------------------------------------ */

export interface AgentsSidebarSectionProps {
  id: 'notes' | 'projects' | 'devices';
  title: string;
  icon: BrulionIconName;
  count?: number;
  action?: ReactNode;
  children: ReactNode;
}

export function AgentsSidebarSection({ id, title, icon, count, action, children }: AgentsSidebarSectionProps) {
  const { t } = useI18n();
  const [open, setOpen] = useState(true);
  const bodyId = `agents-section-body-${id}`;
  return (
    <section
      className={`agents-unified-section ${open ? 'agents-unified-section--open' : ''}`.trim()}
      data-testid={`agents-section-${id}`}
      data-open={open ? 'true' : 'false'}
    >
      <div className="agents-unified-section__head">
        <button
          type="button"
          className="agents-unified-section__toggle"
          aria-expanded={open}
          aria-controls={bodyId}
          aria-label={t(open ? 'agentsUnifiedSectionCollapse' : 'agentsUnifiedSectionExpand', { section: title })}
          data-testid={`agents-section-toggle-${id}`}
          onClick={() => setOpen((prev) => !prev)}
        >
          <BrulionIcon name="chevron-down" size={12} className="agents-unified-section__chevron" />
          <BrulionIcon name={icon} size={14} />
          <span className="agents-unified-section__title">{title}</span>
          {typeof count === 'number' ? (
            <span className="agents-unified-section__count voice-meta">{count}</span>
          ) : null}
        </button>
        {action}
      </div>
      {open ? (
        <div className="agents-unified-section__body" id={bodyId}>
          {children}
        </div>
      ) : null}
    </section>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Searchable provider-grouped model chooser                                                   */
/* ------------------------------------------------------------------------------------------ */

export type ModelProviderGroup = 'anthropic' | 'openai' | 'google' | 'ollama' | 'local' | 'acp';

export interface ModelOption {
  id: string;
  label: string;
  provider: ModelProviderGroup;
  reasoning: boolean;
}

export const MODEL_PROVIDER_ORDER: ModelProviderGroup[] = [
  'anthropic',
  'openai',
  'google',
  'ollama',
  'local',
  'acp',
];

const PROVIDER_LABEL_KEYS: Record<ModelProviderGroup, TranslationKey> = {
  anthropic: 'agentsUnifiedProviderAnthropic',
  openai: 'agentsUnifiedProviderOpenai',
  google: 'agentsUnifiedProviderGoogle',
  ollama: 'agentsUnifiedProviderOllama',
  local: 'agentsUnifiedProviderLocal',
  acp: 'agentsUnifiedProviderAcp',
};

/** Infers a provider group from a model name and an optional provider hint. */
export function classifyModelProvider(name: string, hint = ''): ModelProviderGroup {
  const value = `${hint} ${name}`.toLowerCase();
  if (/\bacp\b/.test(hint.toLowerCase())) return 'acp';
  if (/anthropic|claude|sonnet|opus|haiku/.test(value)) return 'anthropic';
  if (/openai|gpt|codex|\bo[1-9]\b|\bo[1-9]-/.test(value)) return 'openai';
  if (/google|gemini|gemma|vertex/.test(value)) return 'google';
  if (/ollama|llama|qwen|mistral|mixtral|deepseek|phi-?\d|codellama|starcoder/.test(value)) {
    return 'ollama';
  }
  return 'local';
}

/** True when the model supports an explicit reasoning / thinking effort. */
export function modelSupportsReasoning(name: string): boolean {
  return /opus|sonnet|claude[- ]?(3[.-]7|4|5)|\bo[1-9]\b|\bo[1-9]-|gpt-5|codex|gemini.*(pro|2\.5|3)|thinking|reason|\br1\b|qwq/i.test(
    name,
  );
}

const MODEL_CATALOG: Array<{ label: string; provider: ModelProviderGroup }> = [
  { label: 'Claude Opus', provider: 'anthropic' },
  { label: 'Claude Sonnet', provider: 'anthropic' },
  { label: 'Claude Haiku', provider: 'anthropic' },
  { label: 'GPT-5', provider: 'openai' },
  { label: 'GPT-5 mini', provider: 'openai' },
  { label: 'o3', provider: 'openai' },
  { label: 'Gemini Pro', provider: 'google' },
  { label: 'Gemini Flash', provider: 'google' },
  { label: 'llama3.1', provider: 'ollama' },
  { label: 'qwen2.5-coder', provider: 'ollama' },
];

export interface BuildModelOptionsInput {
  aiConfig: AiConfigDto | null;
  threadModels: string[];
  usageModels: AgentUsageModelDto[];
  acpAgents: AcpAgentInfoDto[];
}

/**
 * Merges the live model sources (configured AI provider, thread models, models seen in local
 * usage logs and discovered ACP agents) on top of a small curated catalog, de-duplicated by name.
 */
export function buildModelOptions({
  aiConfig,
  threadModels,
  usageModels,
  acpAgents,
}: BuildModelOptionsInput): ModelOption[] {
  const byKey = new Map<string, ModelOption>();
  const add = (label: string, provider: ModelProviderGroup) => {
    const trimmed = label.trim();
    if (!trimmed) return;
    const key = `${provider}:${trimmed.toLowerCase()}`;
    if (byKey.has(key)) return;
    byKey.set(key, {
      id: key,
      label: trimmed,
      provider,
      reasoning: provider !== 'acp' && modelSupportsReasoning(trimmed),
    });
  };

  if (aiConfig && aiConfig.provider !== 'none') {
    const configured = aiConfig.effectiveModel || aiConfig.model;
    if (configured) {
      const local = /localhost|127\.0\.0\.1|0\.0\.0\.0/.test(aiConfig.baseUrl);
      add(configured, local ? 'local' : classifyModelProvider(configured, aiConfig.provider));
    }
  }
  for (const model of threadModels) add(model, classifyModelProvider(model));
  for (const usage of usageModels) add(usage.model, classifyModelProvider(usage.model, usage.provider));
  for (const entry of MODEL_CATALOG) add(entry.label, entry.provider);
  for (const agent of acpAgents) add(agent.name, 'acp');

  return [...byKey.values()].sort(
    (a, b) => MODEL_PROVIDER_ORDER.indexOf(a.provider) - MODEL_PROVIDER_ORDER.indexOf(b.provider),
  );
}

export interface AgentsModelPickerProps {
  options: ModelOption[];
  value: string;
  onChange: (option: ModelOption) => void;
}

export function AgentsModelPicker({ options, value, onChange }: AgentsModelPickerProps) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const rootRef = useRef<HTMLDivElement>(null);
  const close = useMemo(
    () => () => {
      setOpen(false);
      setQuery('');
    },
    [],
  );
  useDismissablePopover(open, rootRef, close);

  const normalizedQuery = query.trim().toLowerCase();
  const filtered = options.filter((option) => {
    if (!normalizedQuery) return true;
    const providerLabel = t(PROVIDER_LABEL_KEYS[option.provider]).toLowerCase();
    return (
      option.label.toLowerCase().includes(normalizedQuery) ||
      providerLabel.includes(normalizedQuery) ||
      option.provider.includes(normalizedQuery)
    );
  });
  const groups = MODEL_PROVIDER_ORDER.map((provider) => ({
    provider,
    items: filtered.filter((option) => option.provider === provider),
  })).filter((group) => group.items.length > 0);
  const activeOption = options.find((option) => option.label === value) ?? null;

  const select = (option: ModelOption) => {
    onChange(option);
    close();
  };

  return (
    <div className="agents-unified-model" ref={rootRef}>
      <button
        type="button"
        className="agents-unified-chip-btn agents-unified-model__trigger"
        data-testid="agents-model-picker-btn"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={t('agentsUnifiedModelPickerAria', { model: value })}
        onClick={() => (open ? close() : setOpen(true))}
      >
        <BrulionIcon name="cpu" size={13} />
        <span className="agents-unified-model__value">{value}</span>
        {activeOption?.reasoning ? (
          <span className="agents-unified-effort-badge">{t('agentsUnifiedModelThinkingBadge')}</span>
        ) : null}
        <BrulionIcon name="chevron-down" size={12} />
      </button>
      {open ? (
        <div
          className="agents-unified-model__scrim"
          role="presentation"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) {
              close();
            }
          }}
        >
          <div className="agents-unified-model__popover" data-testid="agents-model-picker">
            <div className="mobile-sheet-handle" aria-hidden="true" />
            <div className="agents-unified-model__sheet-head">
              <span className="agents-unified-model__sheet-title">
                {t('agentsModelSheetTitle')}
              </span>
              <button
                type="button"
                className="mobile-sheet-close-btn"
                data-testid="agents-model-picker-close"
                aria-label={t('close')}
                onClick={close}
              >
                <BrulionIcon name="x" size={18} />
              </button>
            </div>
            <div className="agents-unified-model__search">
              <BrulionIcon name="search" size={14} />
              <input
                type="text"
                className="agents-unified-model__search-input"
                data-testid="agents-model-search"
                aria-label={t('agentsUnifiedModelSearchAria')}
                placeholder={t('agentsUnifiedModelSearchPlaceholder')}
                value={query}
                autoFocus={!readCurrentViewport().usesPill}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    const first = groups[0]?.items[0];
                    if (first) select(first);
                  }
                }}
              />
            </div>
            <div className="agents-unified-model__list" role="listbox" aria-label={t('agentsUnifiedModelListAria')}>
              {groups.length === 0 ? (
                <div className="agents-unified-model__empty" data-testid="agents-model-empty">
                  {t('agentsUnifiedModelNoMatches')}
                </div>
              ) : (
                groups.map((group) => (
                  <div
                    key={group.provider}
                    className="agents-unified-model__group"
                    data-testid={`agents-model-group-${group.provider}`}
                  >
                    <div className="agents-unified-model__group-title">
                      {t(PROVIDER_LABEL_KEYS[group.provider])}
                    </div>
                    <div className="agents-unified-model__group-card">
                      {group.items.map((option) => {
                        const active = option.label === value;
                        return (
                          <button
                            key={option.id}
                            type="button"
                            role="option"
                            aria-selected={active}
                            className={`agents-unified-model__option ${active ? 'agents-unified-model__option--active' : ''}`.trim()}
                            data-testid="agents-model-option"
                            data-model={option.label}
                            onClick={() => select(option)}
                          >
                            <span className="agents-unified-model__option-label">{option.label}</span>
                            {option.reasoning ? (
                              <span className="agents-unified-effort-badge" data-testid="agents-model-effort-badge">
                                {t('agentsUnifiedModelThinkingBadge')}
                              </span>
                            ) : null}
                            <span className="agents-unified-model__check" aria-hidden="true">
                              {active ? <BrulionIcon name="check" size={14} /> : null}
                            </span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Live plan checklist + progress bar                                                          */
/* ------------------------------------------------------------------------------------------ */

function PlanStepIcon({ status }: { status: AgentPlanStep['status'] }) {
  switch (status) {
    case 'done':
      return <BrulionIcon name="circle-check" size={15} className="agents-unified-plan__icon--done" />;
    case 'active':
      return <Spinner size={13} />;
    case 'waiting':
      return <BrulionIcon name="hourglass" size={15} className="agents-unified-plan__icon--waiting" />;
    case 'failed':
      return <BrulionIcon name="circle-x" size={15} className="agents-unified-plan__icon--failed" />;
    default:
      return <BrulionIcon name="circle" size={15} className="agents-unified-plan__icon--pending" />;
  }
}

export interface AgentsPlanChecklistProps {
  steps: AgentPlanStep[];
  renderAfterStep?: (step: AgentPlanStep) => ReactNode;
}

export function AgentsPlanChecklist({ steps, renderAfterStep }: AgentsPlanChecklistProps) {
  const { t } = useI18n();
  const done = steps.filter((step) => step.status === 'done').length;
  const total = steps.length;
  const percent = total > 0 ? Math.round((done / total) * 100) : 0;

  return (
    <div className="agent-progress agents-unified-plan" data-testid="agents-plan-checklist">
      <div className="agents-unified-plan__head">
        <span className="agents-unified-plan__title">{t('agentsPlanHeader', { done, total })}</span>
        <span className="agents-unified-plan__percent voice-meta">{percent}%</span>
      </div>
      <div
        className="agents-unified-plan__track"
        role="progressbar"
        aria-label={t('agentsUnifiedPlanProgressAria')}
        aria-valuenow={percent}
        aria-valuemin={0}
        aria-valuemax={100}
      >
        <div className="agents-unified-plan__fill" style={{ width: `${percent}%` }} />
      </div>
      <ol className="agents-unified-plan__list">
        {steps.map((step, index) => (
          <li
            key={step.id}
            className={`agents-unified-plan__step agents-unified-plan__step--${step.status}`}
            data-testid={`agents-plan-step-${step.id}`}
            data-status={step.status}
          >
            <div className="agents-unified-plan__row">
              <span className="agents-unified-plan__num voice-meta">{index + 1}</span>
              <span className="agents-unified-plan__status">
                <PlanStepIcon status={step.status} />
              </span>
              <span className="agents-unified-plan__label">{step.label}</span>
              {step.status === 'waiting' ? (
                <Chip kind="agent">{t('agentsWaitingChip')}</Chip>
              ) : step.status === 'active' ? (
                <Chip kind="neutral">{t('agentsUnifiedPlanInProgress')}</Chip>
              ) : null}
            </div>
            {renderAfterStep ? renderAfterStep(step) : null}
          </li>
        ))}
      </ol>
    </div>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Inline approval card with 1 / 2 / 3 key caps                                                */
/* ------------------------------------------------------------------------------------------ */

export interface AgentsApprovalCardProps {
  approval: AgentApproval;
  onDecision: (decision: ApprovalDecision) => void;
}

export function AgentsApprovalCard({ approval, onDecision }: AgentsApprovalCardProps) {
  const { t } = useI18n();
  return (
    <div
      className="agent-approval agents-unified-approval"
      data-testid="agent-approval-card"
      data-resolved={approval.resolved ?? 'pending'}
    >
      <div className="agents-unified-approval__title">
        <BrulionIcon name="shield-check" size={16} />
        <span>{approval.summary}</span>
      </div>
      <div className="agents-unified-approval__reason">{approval.reason}</div>
      <code className="agent-approval__cmd">$ {approval.command}</code>

      {approval.resolved ? (
        <Chip kind={approval.resolved === 'reject' ? 'overdue' : 'done'}>
          {approval.resolved === 'reject' ? t('agentsRejectedLabel') : t('agentsApprovedLabel')}
        </Chip>
      ) : (
        <>
          <div className="agent-approval__actions">
            <Button
              variant="primary"
              className="agents-unified-approval__btn"
              data-testid="agent-approval-once"
              onClick={() => onDecision('once')}
            >
              {t('agentsAllowOnce')} <Kbd>1</Kbd>
            </Button>
            <Button
              variant="secondary"
              className="agents-unified-approval__btn"
              data-testid="agent-approval-always"
              onClick={() => onDecision('always')}
            >
              {t('agentsAlwaysAllow')} <Kbd>2</Kbd>
            </Button>
            <Button
              variant="danger"
              className="agents-unified-approval__btn"
              data-testid="agent-approval-reject"
              onClick={() => onDecision('reject')}
            >
              {t('agentsReject')} <Kbd>3</Kbd>
            </Button>
          </div>
          <div className="agents-unified-approval__hint voice-meta">{t('agentsUnifiedApprovalKeysHint')}</div>
        </>
      )}
    </div>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Compact usage / limits footer                                                               */
/* ------------------------------------------------------------------------------------------ */

export interface LimitWindowSummary {
  fiveHour: AgentLimitWindowDto | null;
  sevenDay: AgentLimitWindowDto | null;
  provider: string | null;
}

const FIVE_HOUR_PATTERN = /5\s*-?\s*h|five|session|hour/i;
const SEVEN_DAY_PATTERN = /7\s*-?\s*d|seven|week/i;

/** Picks the most-used 5-hour and 7-day windows across all signed-in provider accounts. */
export function summarizeLimitWindows(limits: AgentLimitsStatusDto): LimitWindowSummary {
  let fiveHour: AgentLimitWindowDto | null = null;
  let sevenDay: AgentLimitWindowDto | null = null;
  let provider: string | null = null;
  for (const account of limits.accounts) {
    for (const win of account.windows) {
      const haystack = `${win.id} ${win.label} ${win.kind}`;
      if (SEVEN_DAY_PATTERN.test(haystack)) {
        if (!sevenDay || win.usedPercent > sevenDay.usedPercent) sevenDay = win;
      } else if (FIVE_HOUR_PATTERN.test(haystack)) {
        if (!fiveHour || win.usedPercent > fiveHour.usedPercent) {
          fiveHour = win;
          provider = account.accountLabel || account.provider;
        }
      }
    }
    if (!provider && account.windows.length > 0) provider = account.accountLabel || account.provider;
  }
  return { fiveHour, sevenDay, provider };
}

function formatCompactTokens(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(Math.round(n));
}

export interface AgentsUsageFooterProps {
  limits: AgentLimitsStatusDto;
  usage: AgentUsageSummaryDto;
  onOpenDetails: () => void;
}

export function AgentsUsageFooter({ limits, usage, onOpenDetails }: AgentsUsageFooterProps) {
  const { t } = useI18n();
  const summary = summarizeLimitWindows(limits);
  const idle = !summary.fiveHour && !summary.sevenDay;
  const rows: Array<{ id: '5h' | '7d'; label: string; win: AgentLimitWindowDto | null }> = [
    { id: '5h', label: t('agentsUnifiedUsage5h'), win: summary.fiveHour },
    { id: '7d', label: t('agentsUnifiedUsage7d'), win: summary.sevenDay },
  ];

  return (
    <footer className="agents-unified-usage" data-testid="agents-usage-footer" data-idle={idle ? 'true' : 'false'}>
      <button
        type="button"
        className="agents-unified-usage__head"
        aria-label={t('agentsUnifiedUsageOpenAria')}
        onClick={onOpenDetails}
      >
        <BrulionIcon name="gauge" size={13} />
        <span className="agents-unified-usage__title">{t('agentsUnifiedUsageTitle')}</span>
        {summary.provider ? (
          <span className="agents-unified-usage__provider voice-meta">{summary.provider}</span>
        ) : null}
      </button>
      {rows.map((row) => {
        const pct = row.win ? Math.max(0, Math.min(100, Math.round(row.win.usedPercent))) : 0;
        const level = row.win?.level === 'danger' ? 'danger' : row.win?.level === 'warning' ? 'warning' : 'normal';
        return (
          <div
            key={row.id}
            className="agents-unified-usage__row"
            data-testid={`agents-usage-${row.id}`}
            title={row.win?.resetsAt ? t('acpLimitsResetsAt', { time: row.win.resetsAt }) : undefined}
          >
            <span className="agents-unified-usage__label voice-meta">{row.label}</span>
            <div
              className="agents-unified-usage__track"
              role="progressbar"
              aria-label={row.label}
              aria-valuenow={pct}
              aria-valuemin={0}
              aria-valuemax={100}
            >
              <div
                className={`agents-unified-usage__fill agents-unified-usage__fill--${level}`}
                style={{ width: `${pct}%` }}
              />
            </div>
            <span className="agents-unified-usage__value voice-meta">{row.win ? `${pct}%` : '—'}</span>
          </div>
        );
      })}
      {idle ? (
        <div
          className={`agents-unified-usage__idle ${usage.totalTokens > 0 ? 'voice-meta' : ''}`.trim()}
        >
          {usage.totalTokens > 0
            ? t('agentsUnifiedUsageTokens', {
                tokens: formatCompactTokens(usage.totalTokens),
                days: usage.days,
              })
            : t('agentsUnifiedUsageIdle')}
        </div>
      ) : null}
    </footer>
  );
}
