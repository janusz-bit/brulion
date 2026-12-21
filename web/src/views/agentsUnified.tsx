/*
 * Wave 13B — Unified Agents + Code Mode (T3 Code layout) building blocks.
 *
 * Small, presentational pieces used by `AgentsView`: the `Agents ▾` destination switcher that
 * replaces the folded desktop rail, collapsible sidebar sections, the searchable provider-grouped
 * model chooser, the live plan checklist, the inline approval card with `1 / 2 / 3` key caps and
 * the compact usage / limits footer.
 */
import {
  BookOpen,
  Bot,
  ChevronDown,
  Code2,
  Database,
  Gauge,
  KeyRound,
  Layers,
  Search,
  Sparkles,
  Wrench,
  X,
  Zap,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  Badge,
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
  AcpConfigChoiceDto,
  AcpConfigOptionDto,
  AcpSessionInfoDto,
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
import type { ModelProviderGroup } from './aiModels';
import {
  detectInvisibleCharsInMany,
  formatInvisibleCodeList,
  splitInvisibleChars,
} from './invisibleChars';

export type { ModelProviderGroup };

export type AgentsScope = 'notes' | 'projects';
export type ApprovalDecision = 'once' | 'always' | 'reject';
export type ApprovalShortcutKey = '1' | '2' | '3';

/** Threads that have Brulion Notes MCP / vault access enabled. */
export function threadHasVaultAccess(thread: AgentThread): boolean {
  if (typeof thread.notesAccess === 'boolean') return thread.notesAccess;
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
  defaultOpen?: boolean;
  action?: ReactNode;
  children: ReactNode;
}

export function AgentsSidebarSection({
  id,
  title,
  icon,
  count,
  defaultOpen = true,
  action,
  children,
}: AgentsSidebarSectionProps) {
  const { t } = useI18n();
  const [open, setOpen] = useState(defaultOpen);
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
          <BrulionIcon name="chevron-down" size={11} className="agents-unified-section__chevron" />
          <BrulionIcon name={icon} size={13} />
          <span className="agents-unified-section__title">{title}</span>
          {typeof count === 'number' && !open ? (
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
/* T3 Code live sidebar thread search                                                          */
/* ------------------------------------------------------------------------------------------ */

export interface AgentsSidebarSearchProps {
  value: string;
  onChange: (value: string) => void;
  testId?: string;
}

export function AgentsSidebarSearch({
  value,
  onChange,
  testId = 'agents-sidebar-search',
}: AgentsSidebarSearchProps) {
  const { t } = useI18n();
  const inputRef = useRef<HTMLInputElement>(null);

  return (
    <div className="t3-sidebar-search" data-searching={value.trim().length > 0 ? 'true' : 'false'}>
      <Search size={14} className="t3-sidebar-search__icon" aria-hidden="true" />
      <input
        ref={inputRef}
        type="search"
        className="t3-sidebar-search__input"
        data-testid={testId}
        aria-label={t('agentsSearchThreadsAria')}
        placeholder={t('agentsSearchThreadsPlaceholder')}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Escape' && value) {
            e.preventDefault();
            onChange('');
          }
        }}
      />
      {value.length > 0 ? (
        <button
          type="button"
          className="t3-sidebar-search__clear"
          data-testid={`${testId}-clear`}
          aria-label={t('agentsSearchThreadsClear')}
          onClick={() => {
            onChange('');
            inputRef.current?.focus();
          }}
        >
          <X size={12} aria-hidden="true" />
        </button>
      ) : null}
    </div>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Searchable ACP-first agent chooser                                                          */
/* ------------------------------------------------------------------------------------------ */

export interface ModelOption {
  id: string;
  /** Real agent/model identifier sent to backend (e.g. `claude`, `codex`, or live ACP model ID). */
  modelId: string;
  label: string;
  provider: ModelProviderGroup;
  reasoning: boolean;
  /** Stable ACP agent identifier when backed by a local or remote ACP agent. */
  agentId?: string;
  /** Whether the local ACP agent binary/adapter is detected as installed. */
  installed?: boolean;
  /** Command preview (e.g. `claude-agent-acp` or `opencode acp`). */
  command?: string;
  /** Optional discovery note (e.g. npx adapter fallback hint). */
  note?: string;
  /** Live ACP session config option ID when representing a session model choice. */
  optionId?: string;
  /** Paired remote computer ID when this agent runs remotely. */
  deviceId?: string;
  /** Paired remote computer display name. */
  deviceName?: string;
}

export interface RemoteAcpAgentEntry {
  id: string;
  agentId: string;
  name: string;
  deviceId: string;
  deviceName: string;
}

export const MODEL_PROVIDER_ORDER: ModelProviderGroup[] = [
  'acp',
  'anthropic',
  'openai',
  'google',
  'ollama',
  'local',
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

export interface BuildModelOptionsInput {
  /** @deprecated Ignored in ACP-first mode; kept optional for transitional callers. */
  aiConfig?: AiConfigDto | null;
  /** @deprecated Ignored in ACP-first mode; kept optional for transitional callers. */
  threadModels?: string[];
  /** @deprecated Ignored in ACP-first mode; kept optional for transitional callers. */
  usageModels?: AgentUsageModelDto[];
  acpAgents: AcpAgentInfoDto[];
  remoteAgents?: RemoteAcpAgentEntry[];
}

function readAgentNote(agent: AcpAgentInfoDto): string | undefined {
  const trimmed = agent.note?.trim();
  return trimmed ? trimmed : undefined;
}

/**
 * Builds ACP-first agent options exclusively from live discovered local ACP agents (installed
 * first) and optional paired remote computer ACP agents. Direct API-key models are excluded.
 */
export function buildModelOptions({
  acpAgents,
  remoteAgents = [],
}: BuildModelOptionsInput): ModelOption[] {
  const byId = new Map<string, ModelOption>();

  const sortedLocal = [...acpAgents].sort((a, b) => {
    if (a.installed === b.installed) return 0;
    return a.installed ? -1 : 1;
  });

  for (const agent of sortedLocal) {
    const label = agent.name.trim() || agent.id.trim();
    if (!label) continue;
    const key = `acp:${agent.id.trim().toLowerCase()}`;
    if (byId.has(key)) continue;
    const command = [agent.command, ...(agent.args ?? [])]
      .map((part) => part.trim())
      .filter(Boolean)
      .join(' ');
    const note = readAgentNote(agent);
    byId.set(key, {
      id: key,
      modelId: label,
      label,
      provider: 'acp',
      reasoning: false,
      agentId: agent.id,
      installed: Boolean(agent.installed),
      ...(command ? { command } : {}),
      ...(note ? { note } : {}),
    });
  }

  for (const remote of remoteAgents) {
    const label = remote.name.trim() || remote.agentId.trim();
    if (!label) continue;
    const key = `acp-remote:${remote.deviceId.trim().toLowerCase()}:${remote.agentId.trim().toLowerCase()}`;
    if (byId.has(key)) continue;
    byId.set(key, {
      id: key,
      modelId: label,
      label,
      provider: 'acp',
      reasoning: false,
      agentId: remote.agentId,
      installed: true,
      deviceId: remote.deviceId,
      deviceName: remote.deviceName,
    });
  }

  return [...byId.values()];
}

export interface AgentsModelPickerProps {
  options: ModelOption[];
  value: string;
  onChange: (option: ModelOption) => void;
  /** Opens upward when housed inside the bottom floating composer (T3 Code default). */
  placement?: 'up' | 'down';
  /** When false, shows the ACP setup hint with Manage ACP agents / Connect computer actions. */
  hasInstalledAcpAgent?: boolean;
  /** Opens the ACP Agents Manager modal. */
  onManageAcpAgents?: () => void;
  /** Opens the paired devices / connect computer panel. */
  onOpenDevices?: () => void;
  /** @deprecated Ignored in ACP-first mode; kept optional for transitional callers. */
  aiConfigured?: boolean;
  /** @deprecated Ignored in ACP-first mode; kept optional for transitional callers. */
  onOpenAiSettings?: () => void;
}

export function AgentsModelPicker({
  options,
  value,
  onChange,
  placement = 'up',
  hasInstalledAcpAgent,
  onManageAcpAgents,
  onOpenDevices,
}: AgentsModelPickerProps) {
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

  const openPicker = () => {
    const isTouchSheet =
      readCurrentViewport().usesPill ||
      document.documentElement.dataset.androidNative === 'true';
    if (isTouchSheet && document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
    setOpen(true);
  };

  const installedPresent =
    typeof hasInstalledAcpAgent === 'boolean'
      ? hasInstalledAcpAgent
      : options.some((option) => option.installed === true);

  const normalizedQuery = query.trim().toLowerCase();
  const filtered = options.filter((option) => {
    if (!normalizedQuery) return true;
    const providerLabel = t(PROVIDER_LABEL_KEYS[option.provider]).toLowerCase();
    return (
      option.label.toLowerCase().includes(normalizedQuery) ||
      option.modelId.toLowerCase().includes(normalizedQuery) ||
      (option.agentId?.toLowerCase().includes(normalizedQuery) ?? false) ||
      (option.command?.toLowerCase().includes(normalizedQuery) ?? false) ||
      (option.deviceName?.toLowerCase().includes(normalizedQuery) ?? false) ||
      (option.note?.toLowerCase().includes(normalizedQuery) ?? false) ||
      providerLabel.includes(normalizedQuery) ||
      option.provider.includes(normalizedQuery)
    );
  });
  const groups = MODEL_PROVIDER_ORDER.map((provider) => ({
    provider,
    items: filtered.filter((option) => option.provider === provider),
  })).filter((group) => group.items.length > 0);
  const valueNeedle = value.trim().toLowerCase();
  const activeOption =
    options.find(
      (option) =>
        option.label === value ||
        option.modelId.toLowerCase() === valueNeedle ||
        (option.agentId !== undefined && option.agentId.toLowerCase() === valueNeedle),
    ) ?? null;

  const select = (option: ModelOption) => {
    onChange(option);
    close();
  };

  const selectCustomQuery = () => {
    const customId = query.trim();
    if (!customId) return;
    select({
      id: `acp-custom:${customId.toLowerCase()}`,
      modelId: customId,
      label: customId,
      provider: 'acp',
      reasoning: false,
      agentId: customId,
    });
  };

  const isTouchSheet =
    readCurrentViewport().usesPill ||
    document.documentElement.dataset.androidNative === 'true';

  return (
    <div
      className={`agents-unified-model agents-unified-model--${placement}`}
      ref={rootRef}
    >
      <button
        type="button"
        className="t3-composer-control agents-unified-model__trigger"
        data-testid="agents-model-picker-btn"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={t('agentsUnifiedModelPickerAria', { model: value })}
        onClick={() => (open ? close() : openPicker())}
      >
        <BrulionIcon name="terminal" size={13} />
        <span className="agents-unified-model__value">{value}</span>
        {activeOption?.deviceName ? (
          <Badge kind="info">{activeOption.deviceName}</Badge>
        ) : null}
        <ChevronDown size={12} className="t3-composer-control__chev" aria-hidden="true" />
      </button>
      {open ? (
        <div
          className="agents-unified-model__scrim"
          role="presentation"
          onClick={(event) => {
            if (event.target === event.currentTarget) {
              close();
            }
          }}
        >
          <div className="agents-unified-model__popover" data-testid="agents-model-picker">
            <div className="mobile-sheet-handle" aria-hidden="true" />
            <div className="agents-unified-model__sheet-head">
              <span className="agents-unified-model__sheet-title">
                {t('agentsChooseAcpAgent')}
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
            {!installedPresent ? (
              <div
                className="agents-unified-model__unconfigured"
                data-testid="agents-model-unconfigured-hint"
              >
                <span className="agents-unified-model__unconfigured-text">
                  {t('agentsAcpNoInstalledHint')}
                </span>
                {onManageAcpAgents || onOpenDevices ? (
                  <div className="agents-unified-model__unconfigured-actions">
                    {onManageAcpAgents ? (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-testid="agents-model-manage-acp-btn"
                        onClick={() => {
                          close();
                          onManageAcpAgents();
                        }}
                      >
                        {t('agentsManageAcpAgents')}
                      </Button>
                    ) : null}
                    {onOpenDevices ? (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-testid="agents-model-connect-computer-btn"
                        onClick={() => {
                          close();
                          onOpenDevices();
                        }}
                      >
                        {t('acpConnectComputerBtn')}
                      </Button>
                    ) : null}
                  </div>
                ) : null}
              </div>
            ) : null}
            <div className="agents-unified-model__search">
              <BrulionIcon name="search" size={14} />
              <input
                type="text"
                className="agents-unified-model__search-input"
                data-testid="agents-model-search"
                aria-label={t('agentsUnifiedModelSearchAria')}
                placeholder={t('agentsUnifiedModelSearchPlaceholder')}
                value={query}
                // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                autoFocus={!isTouchSheet}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    const first = groups[0]?.items[0];
                    if (first) {
                      select(first);
                    } else if (query.trim()) {
                      selectCustomQuery();
                    }
                  }
                }}
              />
            </div>
            <div className="agents-unified-model__list" role="listbox" aria-label={t('agentsChooseAcpAgent')}>
              {groups.length === 0 ? (
                <div className="agents-unified-model__empty" data-testid="agents-model-empty">
                  <span>{t('agentsUnifiedModelNoMatches')}</span>
                  {query.trim() ? (
                    <button
                      type="button"
                      className="agents-unified-model__custom-btn"
                      data-testid="agents-model-use-custom"
                      onClick={selectCustomQuery}
                    >
                      <BrulionIcon name="plus" size={13} />
                      <span>{t('agentsUnifiedModelUseCustom', { model: query.trim() })}</span>
                    </button>
                  ) : null}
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
                        const active =
                          option.label === value ||
                          option.modelId.toLowerCase() === valueNeedle ||
                          (option.agentId !== undefined &&
                            option.agentId.toLowerCase() === valueNeedle);
                        const isInstalled = option.installed !== false;
                        return (
                          <button
                            key={option.id}
                            type="button"
                            role="option"
                            aria-selected={active}
                            className={`agents-unified-model__option ${active ? 'agents-unified-model__option--active' : ''}`.trim()}
                            data-testid="agents-model-option"
                            data-model={option.label}
                            data-model-id={option.modelId}
                            data-agent-id={option.agentId}
                            data-installed={isInstalled ? 'true' : 'false'}
                            onClick={() => select(option)}
                          >
                            <span className="agents-unified-model__option-text">
                              <span className="agents-unified-model__option-label">
                                {option.label}
                              </span>
                              {option.command ? (
                                <span className="agents-unified-model__option-id">
                                  {option.command}
                                </span>
                              ) : null}
                              {option.note ? (
                                <span className="agents-unified-model__option-id">
                                  {option.note}
                                </span>
                              ) : null}
                            </span>
                            {option.deviceName ? (
                              <Badge kind="info">{option.deviceName}</Badge>
                            ) : (
                              <Badge kind={isInstalled ? 'success' : 'neutral'}>
                                {isInstalled
                                  ? t('agentsAcpInstalledBadge')
                                  : t('agentsAcpMissingBadge')}
                              </Badge>
                            )}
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
            <div className="agents-unified-model__footer">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="agents-unified-model__manage-btn"
                data-testid="agents-model-footer-manage-acp"
                disabled={!onManageAcpAgents}
                icon={<Wrench size={13} aria-hidden="true" />}
                onClick={() => {
                  close();
                  onManageAcpAgents?.();
                }}
              >
                {t('agentsManageAcpAgents')}
              </Button>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Mode selector (T3Code / Notes) inside floating composer footer                              */
/* ------------------------------------------------------------------------------------------ */

/**
 * Primary thread mode selector values.
 *
 * Legacy `'build' | 'ask' | 'auto'` values remain accepted temporarily so transitional callers
 * keep compiling; `AgentsModePicker` normalizes them to `'t3code'`.
 */
export type ComposerModeValue = 't3code' | 'notes' | 'build' | 'ask' | 'auto';

export interface AgentsModePickerProps {
  value: ComposerModeValue;
  onChange: (next: 't3code' | 'notes') => void;
}

export function AgentsModePicker({ value, onChange }: AgentsModePickerProps) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const close = useMemo(() => () => setOpen(false), []);
  useDismissablePopover(open, rootRef, close);

  const normalizedValue: 't3code' | 'notes' = value === 'notes' ? 'notes' : 't3code';
  const items: Array<{
    id: 't3code' | 'notes';
    label: string;
    hint: string;
    Icon: typeof Code2;
  }> = [
    {
      id: 't3code',
      label: t('agentsModeT3Code'),
      hint: t('agentsModeT3CodeHint'),
      Icon: Code2,
    },
    {
      id: 'notes',
      label: t('agentsModeNotes'),
      hint: t('agentsModeNotesHint'),
      Icon: Sparkles,
    },
  ];
  const current = items.find((item) => item.id === normalizedValue) ?? items[0]!;
  const CurrentIcon = current.Icon;

  return (
    <div className="t3-mode-picker" ref={rootRef}>
      <button
        type="button"
        className="t3-composer-control"
        data-testid="agents-mode-picker-btn"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={`${t('agentsModePickerAria')}: ${current.label}`}
        title={current.hint}
        onClick={() => setOpen((prev) => !prev)}
      >
        <CurrentIcon size={13} aria-hidden="true" />
        <span>{current.label}</span>
        <ChevronDown size={12} className="t3-composer-control__chev" aria-hidden="true" />
      </button>
      {open ? (
        <div
          className="t3-composer-popover"
          role="menu"
          aria-label={t('agentsModePickerAria')}
          data-testid="agents-mode-picker"
        >
          {items.map((item) => {
            const Icon = item.Icon;
            const active = item.id === normalizedValue;
            return (
              <button
                key={item.id}
                type="button"
                role="menuitemradio"
                aria-checked={active}
                className={`t3-composer-popover__item ${active ? 't3-composer-popover__item--active' : ''}`.trim()}
                data-testid={`agents-mode-opt-${item.id}`}
                title={item.hint}
                onClick={() => {
                  onChange(item.id);
                  close();
                }}
              >
                <Icon size={14} aria-hidden="true" />
                <span className="t3-composer-popover__label">
                  <span>{item.label}</span>
                  <span className="t3-composer-popover__hint voice-meta">{item.hint}</span>
                </span>
                {active ? <BrulionIcon name="check" size={13} /> : null}
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Notes MCP access pill toggle (inside T3Code threads & delegate modal)                       */
/* ------------------------------------------------------------------------------------------ */

export interface AgentsNotesAccessToggleProps {
  enabled: boolean;
  disabled?: boolean;
  busy?: boolean;
  compact?: boolean;
  /** Optional `data-testid` override to avoid duplicate testids when mounted alongside composer/header/modal. */
  testId?: string;
  onToggle: (next: boolean) => void;
}

export function AgentsNotesAccessToggle({
  enabled,
  disabled = false,
  busy = false,
  compact = false,
  testId = 'agents-notes-access-toggle',
  onToggle,
}: AgentsNotesAccessToggleProps) {
  const { t } = useI18n();
  const classes = [
    't3-composer-control',
    't3-notes-access-toggle',
    enabled ? 't3-notes-access-toggle--on' : '',
    compact ? 't3-notes-access-toggle--compact' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <button
      type="button"
      className={classes}
      data-testid={testId}
      aria-pressed={enabled}
      aria-busy={busy || undefined}
      aria-label={t('agentsNotesAccessToggle')}
      title={t('agentsModeNotesHint')}
      disabled={disabled || busy}
      onClick={() => onToggle(!enabled)}
    >
      {busy ? (
        <Spinner size={12} />
      ) : enabled ? (
        <Sparkles size={13} aria-hidden="true" />
      ) : (
        <BookOpen size={13} aria-hidden="true" />
      )}
      <span>{enabled ? t('agentsNotesAccessOn') : t('agentsNotesAccessOff')}</span>
    </button>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Live ACP session config options bar (models, modes, effort, boolean flags)                  */
/* ------------------------------------------------------------------------------------------ */

export interface AgentsAcpOptionsBarProps {
  sessionInfo: AcpSessionInfoDto | null | undefined;
  disabled?: boolean;
  busyOptionId?: string | null;
  onSelectOption: (optionId: string, value: string) => void;
}

function optionValueToString(value: unknown): string {
  if (typeof value === 'string') return value;
  if (typeof value === 'number' || typeof value === 'boolean') return String(value);
  return '';
}

function optionValueToBoolean(value: unknown): boolean {
  if (typeof value === 'boolean') return value;
  if (typeof value === 'string') return value.toLowerCase() === 'true';
  return Boolean(value);
}

interface GroupedChoices {
  group: string | null;
  items: AcpConfigChoiceDto[];
}

function groupAcpChoices(choices: AcpConfigChoiceDto[]): GroupedChoices[] {
  const hasGroups = choices.some((c) => typeof c.group === 'string' && c.group.trim().length > 0);
  if (!hasGroups) {
    return [{ group: null, items: choices }];
  }
  const byGroup = new Map<string, AcpConfigChoiceDto[]>();
  for (const choice of choices) {
    const key = choice.group?.trim() || '';
    const existing = byGroup.get(key);
    if (existing) {
      existing.push(choice);
    } else {
      byGroup.set(key, [choice]);
    }
  }
  return [...byGroup.entries()].map(([group, items]) => ({
    group: group.length > 0 ? group : null,
    items,
  }));
}

function AcpOptionSelectChip({
  option,
  disabled,
  busy,
  onSelect,
}: {
  option: AcpConfigOptionDto;
  disabled: boolean;
  busy: boolean;
  onSelect: (value: string) => void;
}) {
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

  const currentStr = optionValueToString(option.currentValue);
  const activeChoice = option.choices.find((choice) => choice.value === currentStr) ?? null;
  const activeLabel = activeChoice?.name || currentStr || '—';
  const showSearch = option.choices.length > 8;
  const normalizedQuery = query.trim().toLowerCase();
  const filtered = normalizedQuery
    ? option.choices.filter(
        (choice) =>
          choice.name.toLowerCase().includes(normalizedQuery) ||
          choice.value.toLowerCase().includes(normalizedQuery) ||
          (choice.description?.toLowerCase().includes(normalizedQuery) ?? false) ||
          (choice.group?.toLowerCase().includes(normalizedQuery) ?? false),
      )
    : option.choices;
  const grouped = groupAcpChoices(filtered);

  return (
    <div className="t3-acp-opt" ref={rootRef}>
      <button
        type="button"
        className="t3-composer-control t3-acp-opt__trigger"
        data-testid={`agents-acp-opt-${option.id}`}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`${option.name}: ${activeLabel}`}
        title={option.description || option.name}
        disabled={disabled || busy}
        onClick={() => (open ? close() : setOpen(true))}
      >
        <span className="t3-acp-opt__name voice-meta">{option.name}</span>
        <span className="t3-acp-opt__value">{activeLabel}</span>
        {busy ? (
          <Spinner size={11} />
        ) : (
          <ChevronDown size={12} className="t3-composer-control__chev" aria-hidden="true" />
        )}
      </button>
      {open ? (
        <div
          className="t3-composer-popover t3-acp-opt__popover"
          role="listbox"
          aria-label={option.name}
          data-testid={`agents-acp-opt-menu-${option.id}`}
        >
          {showSearch ? (
            <div className="agents-unified-model__search t3-acp-opt__search">
              <BrulionIcon name="search" size={13} />
              <input
                type="text"
                className="agents-unified-model__search-input"
                data-testid={`agents-acp-opt-search-${option.id}`}
                aria-label={t('agentsUnifiedModelSearchAria')}
                placeholder={t('agentsUnifiedModelSearchPlaceholder')}
                value={query}
                // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                autoFocus
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    const first = filtered[0];
                    if (first) {
                      onSelect(first.value);
                      close();
                    }
                  }
                }}
              />
            </div>
          ) : null}
          {grouped.length === 0 || filtered.length === 0 ? (
            <div className="agents-unified-model__empty">
              <span>{t('agentsUnifiedModelNoMatches')}</span>
            </div>
          ) : (
            grouped.map((section, idx) => (
              <div key={section.group ?? `group-${idx}`} className="t3-acp-opt__group">
                {section.group ? (
                  <div className="agents-unified-model__group-title t3-acp-opt__group-title">
                    {section.group}
                  </div>
                ) : null}
                {section.items.map((choice) => {
                  const active = choice.value === currentStr;
                  return (
                    <button
                      key={choice.value}
                      type="button"
                      role="option"
                      aria-selected={active}
                      className={`t3-composer-popover__item ${active ? 't3-composer-popover__item--active' : ''}`.trim()}
                      data-testid={`agents-acp-opt-${option.id}-choice-${choice.value}`}
                      title={choice.description}
                      onClick={() => {
                        onSelect(choice.value);
                        close();
                      }}
                    >
                      <span className="t3-composer-popover__label">
                        <span>{choice.name}</span>
                        {choice.description ? (
                          <span className="t3-composer-popover__hint voice-meta">
                            {choice.description}
                          </span>
                        ) : null}
                      </span>
                      {active ? <BrulionIcon name="check" size={13} /> : null}
                    </button>
                  );
                })}
              </div>
            ))
          )}
        </div>
      ) : null}
    </div>
  );
}

export function AgentsAcpOptionsBar({
  sessionInfo,
  disabled = false,
  busyOptionId = null,
  onSelectOption,
}: AgentsAcpOptionsBarProps) {
  const { t } = useI18n();
  const options = sessionInfo?.options ?? [];
  if (options.length === 0) return null;

  return (
    <div
      className="t3-acp-options-bar"
      data-testid="agents-acp-options-bar"
      role="group"
      aria-label={t('agentsAcpOptionsAria')}
    >
      {options.map((opt) => {
        const isBusy = busyOptionId === opt.id;
        if (opt.boolean) {
          const enabled = optionValueToBoolean(opt.currentValue);
          return (
            <button
              key={opt.id}
              type="button"
              className={`t3-composer-control t3-acp-opt-toggle ${enabled ? 't3-acp-opt-toggle--on' : ''}`.trim()}
              data-testid={`agents-acp-opt-${opt.id}`}
              aria-pressed={enabled}
              aria-busy={isBusy || undefined}
              title={opt.description || opt.name}
              disabled={disabled || isBusy}
              onClick={() => onSelectOption(opt.id, enabled ? 'false' : 'true')}
            >
              {isBusy ? <Spinner size={11} /> : null}
              <span>{opt.name}</span>
            </button>
          );
        }
        if (opt.choices.length === 0) return null;
        return (
          <AcpOptionSelectChip
            key={opt.id}
            option={opt}
            disabled={disabled}
            busy={isBusy}
            onSelect={(val) => onSelectOption(opt.id, val)}
          />
        );
      })}
    </div>
  );
}

/* ------------------------------------------------------------------------------------------ */
/* Queued follow-up messages strip                                                             */
/* ------------------------------------------------------------------------------------------ */

export interface AgentsQueueBarProps {
  queuedPrompts: string[];
  queueHeld?: boolean;
  onResumeQueue?: () => void;
}

export function AgentsQueueBar({
  queuedPrompts,
  queueHeld = false,
  onResumeQueue,
}: AgentsQueueBarProps) {
  const { t } = useI18n();
  if (queuedPrompts.length === 0 && !queueHeld) return null;

  const previewLimit = 2;
  const previews = queuedPrompts.slice(0, previewLimit);
  const remaining = Math.max(0, queuedPrompts.length - previews.length);

  return (
    <div
      className="t3-queue-bar"
      data-testid="agents-queue-bar"
      role="status"
      aria-live="polite"
    >
      <div className="t3-queue-bar__summary">
        <Layers size={13} aria-hidden="true" />
        <span className="t3-queue-bar__count">
          {t('agentsQueueCount', { count: queuedPrompts.length })}
        </span>
        {queueHeld ? (
          <Badge kind="agent" data-testid="agents-queue-held-badge">
            {t('agentsQueueHeldBadge')}
          </Badge>
        ) : null}
        {previews.length > 0 ? (
          <span className="t3-queue-bar__previews voice-meta">
            {previews.join(' · ')}
            {remaining > 0 ? ` (+${remaining})` : ''}
          </span>
        ) : null}
      </div>
      {queueHeld && onResumeQueue ? (
        <Button
          type="button"
          variant="secondary"
          size="sm"
          data-testid="agents-queue-resume-btn"
          onClick={onResumeQueue}
        >
          {t('agentsQueueResumeBtn')}
        </Button>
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
                <span className="t3-plan-status t3-plan-status--waiting">
                  <span className="t3-status-dot t3-status-dot--agent" aria-hidden="true" />
                  <span>{t('agentsWaitingChip')}</span>
                </span>
              ) : step.status === 'active' ? (
                <span className="t3-plan-status t3-plan-status--active">
                  {t('agentsUnifiedPlanInProgress')}
                </span>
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

function renderApprovalTextWithInvisibleMarkers(text: string): ReactNode {
  const segments = splitInvisibleChars(text);
  if (segments.length === 0) return null;
  if (segments.length === 1 && segments[0]!.kind === 'text') return text;
  return segments.map((seg, idx) =>
    seg.kind === 'text' ? (
      <span key={`t-${idx}`}>{seg.text}</span>
    ) : (
      <span
        key={`inv-${seg.match.index}-${idx}`}
        className={`invisible-char-token invisible-char-token--${seg.match.category}`}
        title={`${seg.match.code} ${seg.match.name}`}
        data-testid="invisible-char-token"
        data-code={seg.match.code}
      >
        {seg.match.code}
      </span>
    ),
  );
}

export function AgentsApprovalCard({ approval, onDecision }: AgentsApprovalCardProps) {
  const { t } = useI18n();
  const invisibleSummary = useMemo(
    () => detectInvisibleCharsInMany([approval.summary, approval.reason, approval.command]),
    [approval.summary, approval.reason, approval.command],
  );
  const invisibleCodes = useMemo(
    () => formatInvisibleCodeList(invisibleSummary),
    [invisibleSummary],
  );

  return (
    <div
      className="agent-approval agents-unified-approval t3-approval-card"
      data-testid="agent-approval-card"
      data-resolved={approval.resolved ?? 'pending'}
      data-has-invisible={invisibleSummary.total > 0 ? 'true' : undefined}
    >
      <div className="agents-unified-approval__title">
        <span className="t3-approval-card__badge" aria-hidden="true">
          <BrulionIcon name="shield-check" size={14} />
        </span>
        <span className="t3-approval-card__heading">
          {renderApprovalTextWithInvisibleMarkers(approval.summary)}
        </span>
      </div>
      {approval.reason ? (
        <div className="agents-unified-approval__reason">
          {renderApprovalTextWithInvisibleMarkers(approval.reason)}
        </div>
      ) : null}
      {invisibleSummary.total > 0 ? (
        <div
          className={`invisible-char-banner invisible-char-banner--${invisibleSummary.hasBidi ? 'bidi' : 'zero-width'}`}
          role="alert"
          data-testid="agent-approval-invisible-warning"
          data-severity={invisibleSummary.hasBidi ? 'bidi' : 'zero-width'}
        >
          <BrulionIcon name="circle-alert" size={14} aria-hidden="true" />
          <span>
            {t(
              invisibleSummary.hasBidi
                ? 'agentsApprovalInvisibleBidiWarning'
                : 'agentsApprovalInvisibleZeroWidthWarning',
              { count: invisibleSummary.total, codes: invisibleCodes },
            )}
          </span>
        </div>
      ) : null}
      <code className="agent-approval__cmd">
        $ {renderApprovalTextWithInvisibleMarkers(approval.command)}
      </code>

      {approval.resolved ? (
        <div className="t3-approval-card__resolved">
          <Chip kind={approval.resolved === 'reject' ? 'overdue' : 'done'}>
            {approval.resolved === 'reject' ? t('agentsRejectedLabel') : t('agentsApprovedLabel')}
          </Chip>
        </div>
      ) : (
        <div className="agent-approval__actions t3-approval-card__actions">
          <Button
            variant="primary"
            size="sm"
            className="agents-unified-approval__btn t3-approval-btn t3-approval-btn--primary"
            data-testid="agent-approval-once"
            onClick={() => onDecision('once')}
          >
            {t('agentsAllowOnce')} <Kbd>1</Kbd>
          </Button>
          <Button
            variant="secondary"
            size="sm"
            className="agents-unified-approval__btn t3-approval-btn t3-approval-btn--secondary"
            data-testid="agent-approval-always"
            onClick={() => onDecision('always')}
          >
            {t('agentsAlwaysAllow')} <Kbd>2</Kbd>
          </Button>
          <Button
            variant="ghost"
            size="sm"
            className="agents-unified-approval__btn t3-approval-btn t3-approval-btn--danger"
            data-testid="agent-approval-reject"
            onClick={() => onDecision('reject')}
          >
            {t('agentsReject')} <Kbd>3</Kbd>
          </Button>
        </div>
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

export type AgentsUtilityTabId = 'chat' | 'usage' | 'security';

export interface AgentsUsageFooterProps {
  limits: AgentLimitsStatusDto;
  usage: AgentUsageSummaryDto;
  onOpenDetails: () => void;
  activeTab?: AgentsUtilityTabId;
  onSelectTab?: (tab: AgentsUtilityTabId) => void;
  onManageAcpAgents?: () => void;
  acpRunning?: boolean;
  automationsOpen?: boolean;
  automationsActiveCount?: number;
  onToggleAutomations?: () => void;
}

export function AgentsUsageFooter({
  limits,
  usage,
  onOpenDetails,
  activeTab = 'chat',
  onSelectTab,
  onManageAcpAgents,
  acpRunning = false,
  automationsOpen = false,
  automationsActiveCount = 0,
  onToggleAutomations,
}: AgentsUsageFooterProps) {
  const { t, tp } = useI18n();
  const summary = summarizeLimitWindows(limits);
  const idle = !summary.fiveHour && !summary.sevenDay;
  const rows: Array<{ id: '5h' | '7d'; label: string; win: AgentLimitWindowDto | null }> = [
    { id: '5h', label: t('agentsUnifiedUsage5h'), win: summary.fiveHour },
    { id: '7d', label: t('agentsUnifiedUsage7d'), win: summary.sevenDay },
  ];

  const idleNote =
    usage.totalTokens > 0
      ? t('agentsUnifiedUsageTokens', {
          tokens: tp('countTokens', usage.totalTokens, {
            count: formatCompactTokens(usage.totalTokens),
          }),
          days: tp('countDays', usage.days),
        })
      : t('agentsUnifiedUsageIdle');

  const toggleTab = (tab: 'security' | 'usage') => {
    if (!onSelectTab) return;
    onSelectTab(activeTab === tab ? 'chat' : tab);
  };

  return (
    <footer
      className="agents-unified-usage t3-sidebar-footer"
      data-testid="agents-usage-footer"
      data-idle={idle ? 'true' : 'false'}
    >
      <button
        type="button"
        className="t3-usage-strip"
        aria-label={t('agentsUnifiedUsageOpenAria')}
        title={idle ? `${t('agentsUnifiedUsageTitle')} — ${idleNote}` : t('agentsUnifiedUsageTitle')}
        onClick={onOpenDetails}
      >
        <span className="t3-usage-strip__title">
          <Gauge size={12} aria-hidden="true" />
          <span>{t('agentsUnifiedUsageTitle')}</span>
        </span>
        <span className="t3-usage-strip__metrics">
          {rows.map((row) => {
            const pct = row.win ? Math.max(0, Math.min(100, Math.round(row.win.usedPercent))) : 0;
            const level =
              row.win?.level === 'danger'
                ? 'danger'
                : row.win?.level === 'warning'
                  ? 'warning'
                  : 'normal';
            return (
              <span
                key={row.id}
                className={`t3-usage-pill t3-usage-pill--${level}`}
                data-testid={`agents-usage-${row.id}`}
                title={
                  row.win?.resetsAt ? t('acpLimitsResetsAt', { time: row.win.resetsAt }) : undefined
                }
              >
                <span className="t3-usage-pill__label">{row.label}</span>
                {row.win ? (
                  <span
                    className="t3-usage-pill__bar"
                    role="progressbar"
                    aria-label={row.label}
                    aria-valuenow={pct}
                    aria-valuemin={0}
                    aria-valuemax={100}
                  >
                    <span
                      className={`t3-usage-pill__fill agents-unified-usage__fill--${level}`}
                      style={{ width: `${pct}%` }}
                    />
                  </span>
                ) : null}
                <span className="t3-usage-pill__val">{row.win ? `${pct}%` : '—'}</span>
              </span>
            );
          })}
        </span>
        {idle ? <span className="sp-sr">{idleNote}</span> : null}
      </button>

      {onSelectTab || onManageAcpAgents ? (
        <div
          className="t3-sidebar-utility-bar"
          data-testid="agents-utility-footer"
          role="toolbar"
          aria-label={t('agentsTabsAria')}
        >
          <div className="t3-sidebar-utility-tabs">
            {onManageAcpAgents ? (
              <button
                type="button"
                className="t3-sidebar-utility-btn"
                data-testid="agents-footer-agents-btn"
                title={t('agentsManageAcpAgents')}
                onClick={onManageAcpAgents}
              >
                <Bot size={12} aria-hidden="true" />
                <span className="t3-sidebar-utility-btn__label">{t('agentsFooterAgents')}</span>
                {acpRunning ? <span className="t3-utility-dot" aria-hidden="true" /> : null}
              </button>
            ) : null}
            {onSelectTab ? (
              <>
                <button
                  type="button"
                  aria-pressed={activeTab === 'security'}
                  title={t('agentsTabSecretDevices')}
                  data-testid="agents-utility-tab-security"
                  className={`t3-sidebar-utility-btn ${activeTab === 'security' ? 't3-sidebar-utility-btn--active' : ''}`.trim()}
                  onClick={() => toggleTab('security')}
                >
                  <KeyRound size={12} aria-hidden="true" />
                  <span className="t3-sidebar-utility-btn__label">{t('agentsFooterDevices')}</span>
                </button>
                <button
                  type="button"
                  aria-pressed={activeTab === 'usage'}
                  title={t('agentsTabUsageLimits')}
                  data-testid="agents-utility-tab-usage"
                  className={`t3-sidebar-utility-btn ${activeTab === 'usage' ? 't3-sidebar-utility-btn--active' : ''}`.trim()}
                  onClick={() => toggleTab('usage')}
                >
                  <Gauge size={12} aria-hidden="true" />
                  <span className="t3-sidebar-utility-btn__label">{t('agentsFooterUsage')}</span>
                </button>
              </>
            ) : null}
          </div>
          {onToggleAutomations ? (
            <button
              type="button"
              className={`t3-sidebar-utility-btn t3-sidebar-utility-btn--icon ${automationsOpen ? 't3-sidebar-utility-btn--active' : ''}`.trim()}
              data-testid="agents-toggle-automations"
              aria-pressed={automationsOpen}
              aria-label={t('agentsUtilityAutomations')}
              title={t('agentsUtilityAutomations')}
              onClick={onToggleAutomations}
            >
              <Zap size={12} aria-hidden="true" />
              {automationsActiveCount > 0 ? (
                <span className="t3-utility-dot" aria-hidden="true" />
              ) : null}
            </button>
          ) : null}
        </div>
      ) : null}
    </footer>
  );
}
