import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  Copy,
  Flag,
  Folder,
  FolderGit2,
  FolderPlus,
  Gauge,
  GitBranch,
  GitFork,
  KeyRound,
  Layers,
  MessageSquare,
  Mic,
  PanelBottom,
  PanelLeft,
  PanelRight,
  Pencil,
  Plus,
  SquarePen,
  Terminal,
  Trash2,
  Wrench,
  X,
  Zap,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type CSSProperties,
  type FormEvent,
  type ReactNode,
} from 'react';
import {
  Badge,
  BrulionIcon,
  Button,
  Chip,
  Kbd,
  Menu,
  Modal,
  SegmentedControl,
  Spinner,
  type MenuItemEntry,
} from '@/components';
import { AgentsFilesPanel } from '@/shell/AgentsFilesPanel';
import { useItemContextMenu } from '@/shell/itemContextMenu';
import { fileMentionToken } from './m10a/code/fileMentions';
import { useI18n } from '@/i18n/useI18n';
import {
  acpDevicesManage,
  acpDiscoverAgents,
  acpDevicePublishStatus,
  acpRemoteOverview,
  acpSessionCancel,
  acpSessionRespondPermission,
  acpSessionResumeQueue,
  acpSessionSetOption,
  acpSessionStop,
  acpThreadSession,
  agentLimitsStatus,
  agentUsageSummary,
  DEFAULT_ACP_DEVICES_MANAGE,
  DEFAULT_AGENT_LIMITS_STATUS,
  DEFAULT_AGENT_USAGE_SUMMARY,
  isScriptedAcpHarnessActive,
  isTauriRuntime,
  scheduleRunNow,
  secretDropCreate,
  secretDropListOrDiscard,
  subscribeAcpEvents,
  type AcpActivityDto,
  type AcpAgentInfoDto,
  type AcpApprovalRequestDto,
  type AcpDevicesManageDto,
  type AcpEventDto,
  type AgentDrawingPreview,
  type AgentLimitsStatusDto,
  type AgentPlanStep,
  type AgentThread,
  type AgentUsageSummaryDto,
  DEFAULT_DEVICE_PUBLISH_STATUS,
  type DevicePublishLinkDto,
  type DevicePublishStatusDto,
  type RemoteHostStateDto,
  type RemoteThreadSummaryDto,
  type SecretDropInfoDto,
} from '@/rpc';
import { reportRemoteHosts, watchRemoteRuns } from '@/shell/agentActivity';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { InlineMarkdown, type ParsedFileLink } from '@/shell/InlineMarkdown';
import { resolveProjectFileLink } from '@/shell/markdownLinks';
import { enterSends } from '@/shell/composerEnter';
import { hasBlockingOverlay } from '@/shell/overlayStack';
import { useSaveMadeFrom } from '@/shell/PropertiesModal';
import {
  forgetPromptDraft,
  getOutgoingLine,
  getPromptDraft,
  isPromptInUse,
  isPromptOnItsWay,
  movePromptDraft,
  updatePromptDraft,
  watchFieldDrafts,
  type PromptPlace,
} from '@/shell/sessionDrafts';
import {
  sendPrompt,
  takeStartFieldAlong,
  usePromptDraft,
  type PromptToSend,
} from '@/shell/useTypedDrafts';
import {
  findReusableEmptyThread,
  isNotesAgentThread as isNotesThread,
  isScratchAgentThread as isScratchThread,
  newThreadStartKey,
  type NewThreadKind,
} from './agentsNewThread';
import { ExtensionKeyedSlot, ExtensionWrapSlot } from '@/shell/ExtensionSlotHost';
import { ExtensionSlot } from '@/shell/ShellContributionItems';
import { useFileMentions } from '@/views/m10a/code/useFileMentions';
import { useAppStore } from '@/store/appStore';
import { createAnswerOrder } from '@/utils/latestWins';
import {
  AgentsAcpOptionsBar,
  AgentsApprovalCard,
  AgentsDestinationSwitcher,
  AgentsModePicker,
  AgentsModelPicker,
  AgentsNotesAccessToggle,
  AgentsPlanChecklist,
  AgentsQueueBar,
  AgentsSidebarSearch,
  AgentsSidebarSection,
  AgentsUsageFooter,
  buildModelOptions,
  decisionForShortcut,
  isEditableTarget,
  threadHasVaultAccess,
  useApprovalKeyShortcuts,
  type AgentsScope,
  type ApprovalDecision,
  type ApprovalShortcutKey,
  type ModelOption,
  type RemoteAcpAgentEntry,
} from './agentsUnified';
import {
  AcpAgentsManagerModal,
  type AcpAgentsManagerSessionItem,
} from './AcpAgentsManagerModal';
import { AcpDelegateModal, type AcpDelegateSubmitPayload } from './AcpDelegateModal';
import { AgentMarkdown } from './AgentMarkdown';
import { AgentToolsetPicker, PluginTranscriptEvents } from './AgentToolsetPicker';
import {
  CodeRightPanel,
  CodeTerminalPanel,
  LegacyProjectsFallback,
  useCodeWorkspace,
  type CodeRightTabId,
} from './CodeView';
import { AcpDevicesPanel } from './AcpDevicesPanel';
import { AcpSharePanel } from './AcpSharePanel';
import {
  RemoteNewThreadComposer,
  RemoteThreadCanvas,
  type RemoteComposerFocusHandoff,
} from './RemoteThreadCanvas';
import { OwnMessagePictures } from './RemoteThreadPictures';
import { splitChatPictures } from './remotePictures';
import {
  blankThreadAcpSession,
  threadAcpSessionOf,
  withAcpEvent,
  type ThreadAcpSession,
} from './threadAcpSession';
import {
  ChatChanges,
  ChatDrawingPreview,
  ChatQuestionOptions,
  ChatThinking,
  ChatWorklog,
  ChatWorklogSummary,
  computeSimpleDiff,
  sanitizeSvgMarkup,
} from './ChatRichCards';
import {
  detectInvisibleCharsInMany,
  formatInvisibleCodeList,
  splitInvisibleChars,
} from './invisibleChars';
import { InlineConfirm } from './SettingsM7Primitives';
import '@/styles/views/AgentsView.css';

type AgentsPanelTab = 'chat' | 'usage' | 'security';

/** What the shell records as a thread's model when the thread was started with none. */
const NO_MODEL_PLACEHOLDER = 'local-shell';

/** The height the model popover takes when nothing is in its way. */
const MODEL_POPOVER_HEIGHT = 420;

/** Where the composer's popovers open, and how tall they may be there. */
interface ComposerPopoverPlacement {
  side: 'up' | 'down';
  space: number;
}

/**
 * The side of the composer's controls with room for a popover. The composer of a fresh thread
 * stands in the middle of the canvas, so a popover that always opens upwards runs under the header.
 */
function placeComposerPopover(controls: HTMLElement): ComposerPopoverPlacement {
  const canvas = controls.closest('.agents-unified-center') ?? document.documentElement;
  const bounds = canvas.getBoundingClientRect();
  const rect = controls.getBoundingClientRect();
  // 8 px between the controls and the popover, 8 px between it and the canvas's edge.
  const above = rect.top - bounds.top - 16;
  const below = bounds.bottom - rect.bottom - 16;
  const side = above >= MODEL_POPOVER_HEIGHT || above >= below ? 'up' : 'down';
  return { side, space: Math.max(160, Math.floor(side === 'up' ? above : below)) };
}

interface SidebarProject {
  id: string;
  name: string;
  branch: string;
  path: string;
  dirtyCount: number;
  worktreeCount: number | null;
}

interface SidebarDevice {
  id: string;
  name: string;
  icon: 'laptop' | 'smartphone' | 'monitor' | 'server' | 'globe';
  online: boolean;
  detail: string;
  /**
   * Set for a device that publishes its threads through a paired computer (a phone, the
   * browser): how its host reaches it, and the line that says so under its row.
   */
  published?: {
    connection: 'online' | 'asleep' | 'offline';
    note: string;
  };
}

/** "14:02" for a moment of today, "12 Dec, 14:02" for an older one; "" for no valid time. */
function formatLastSeen(iso: string | undefined, language: string): string {
  if (!iso) return '';
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return '';
  const today = at.toDateString() === new Date().toDateString();
  return today
    ? at.toLocaleTimeString(language, { hour: '2-digit', minute: '2-digit' })
    : at.toLocaleString(language, {
        day: 'numeric',
        month: 'short',
        hour: '2-digit',
        minute: '2-digit',
      });
}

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

const PREFERRED_ACP_AGENT_ORDER = ['antigravity', 'claude', 'codex', 'opencode', 'gemini'] as const;

interface ParsedAcpApprovalDetails {
  kind: 'structured' | 'raw-json' | 'plain';
  description?: string;
  command?: string;
  path?: string;
  argsText?: string;
  prettyJson?: string;
  raw: string;
}

function formatAcpArgList(value: unknown): string | undefined {
  if (typeof value === 'string' && value.trim()) return value.trim();
  if (Array.isArray(value)) {
    const parts = value
      .map((item) => (typeof item === 'string' ? item : JSON.stringify(item)))
      .filter((s) => s.length > 0);
    return parts.length > 0 ? parts.join(' ') : undefined;
  }
  if (value && typeof value === 'object') {
    const entries = Object.entries(value as Record<string, unknown>);
    if (entries.length === 0) return undefined;
    try {
      return JSON.stringify(value, null, 2);
    } catch {
      return undefined;
    }
  }
  return undefined;
}

function parseAcpApprovalDetails(details: string): ParsedAcpApprovalDetails {
  const trimmed = details.trim();
  if (!trimmed.startsWith('{')) {
    return { kind: 'plain', raw: details };
  }
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return { kind: 'plain', raw: details };
    }
    const obj = parsed as Record<string, unknown>;
    const prettyJson = JSON.stringify(obj, null, 2);
    const readStr = (...keys: string[]): string | undefined => {
      for (const key of keys) {
        const val = obj[key];
        if (typeof val === 'string' && val.trim().length > 0) {
          return val.trim();
        }
      }
      return undefined;
    };
    const description = readStr('description', 'reason', 'summary', 'message');
    let command: string | undefined;
    const rawCmd = obj.command ?? obj.cmd;
    if (typeof rawCmd === 'string' && rawCmd.trim()) {
      command = rawCmd.trim();
    } else if (Array.isArray(rawCmd)) {
      const joined = rawCmd.map((x) => String(x)).filter(Boolean).join(' ');
      if (joined) command = joined;
    }
    const path = readStr('path', 'filePath', 'file_path', 'targetPath', 'target_path', 'file');
    const argsText = formatAcpArgList(obj.args ?? obj.arguments ?? obj.params);
    if (description || command || path || argsText) {
      return {
        kind: 'structured',
        description,
        command,
        path,
        argsText,
        prettyJson,
        raw: details,
      };
    }
    return { kind: 'raw-json', prettyJson, raw: details };
  } catch {
    return { kind: 'plain', raw: details };
  }
}

interface ParsedToolDiff {
  path?: string;
  lines: Array<{ kind: 'add' | 'del' | 'ctx' | 'hunk'; sign: string; text: string }>;
}

function parseAcpToolDiff(tool: AcpActivityDto['tools'][number]): ParsedToolDiff | null {
  if (tool.diff && (tool.diff.oldText || tool.diff.newText)) {
    const diffLines = computeSimpleDiff(tool.diff.oldText, tool.diff.newText);
    if (diffLines.length > 0) {
      return {
        path: tool.diff.path || tool.paths?.[0],
        lines: diffLines,
      };
    }
  }
  const output = tool.output?.trim() ?? '';
  if (!output) return null;
  if (output.startsWith('{')) {
    try {
      const parsed: unknown = JSON.parse(output);
      if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
        const obj = parsed as Record<string, unknown>;
        const oldText =
          typeof obj.oldText === 'string'
            ? obj.oldText
            : typeof obj.old_text === 'string'
              ? obj.old_text
              : typeof obj.old_string === 'string'
                ? obj.old_string
                : null;
        const newText =
          typeof obj.newText === 'string'
            ? obj.newText
            : typeof obj.new_text === 'string'
              ? obj.new_text
              : typeof obj.new_string === 'string'
                ? obj.new_string
                : null;
        if (oldText !== null || newText !== null) {
          const diffLines = computeSimpleDiff(oldText ?? '', newText ?? '');
          if (diffLines.length > 0) {
            const path =
              typeof obj.path === 'string'
                ? obj.path
                : typeof obj.file_path === 'string'
                  ? obj.file_path
                  : tool.paths?.[0];
            return { path, lines: diffLines };
          }
        }
      }
    } catch {
      // Not JSON — fall through to unified diff check
    }
  }
  const rawLines = output.split('\n');
  const looksUnifiedDiff =
    rawLines.some((l) => l.startsWith('@@ ')) ||
    (rawLines.some((l) => l.startsWith('--- ')) && rawLines.some((l) => l.startsWith('+++ ')));
  if (looksUnifiedDiff) {
    const lines: ParsedToolDiff['lines'] = rawLines.slice(0, 80).map((line) => {
      if (line.startsWith('@@')) return { kind: 'hunk', sign: ' ', text: line };
      if (line.startsWith('+++') || line.startsWith('---')) {
        return { kind: 'hunk', sign: ' ', text: line };
      }
      if (line.startsWith('+')) return { kind: 'add', sign: '+', text: line.slice(1) };
      if (line.startsWith('-')) return { kind: 'del', sign: '−', text: line.slice(1) };
      return { kind: 'ctx', sign: ' ', text: line.startsWith(' ') ? line.slice(1) : line };
    });
    return { path: tool.paths?.[0], lines };
  }
  return null;
}

function isAcpToolCompleted(status: string): boolean {
  const normalized = status.trim().toLowerCase();
  return normalized === 'completed' || normalized === 'done' || normalized === 'success';
}

function isAcpToolFailed(status: string): boolean {
  const normalized = status.trim().toLowerCase();
  return normalized === 'failed' || normalized === 'error';
}

function pickPreferredInstalledAgent(agents: AcpAgentInfoDto[]): AcpAgentInfoDto | undefined {
  for (const id of PREFERRED_ACP_AGENT_ORDER) {
    const found = agents.find((a) => a.id === id && a.installed);
    if (found) return found;
  }
  return agents.find((a) => a.installed);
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

/** Renders user prompt text with inline markdown (backtick code, bold, links) while preserving newlines. */
function UserPromptText({
  text,
  canOpenFileLink,
  onOpenFileLink,
}: {
  text: string;
  canOpenFileLink?: (link: ParsedFileLink) => boolean;
  onOpenFileLink?: (link: ParsedFileLink) => void;
}) {
  const lines = text.split('\n');
  const handleOpenLink = (target: string) => {
    void useAppStore.getState().followLink(target);
  };
  const handleClickTag = (tag: string) => {
    void useAppStore.getState().navigate({ destination: 'tags', tag });
  };
  return (
    <div className="t3-user-bubble__text">
      {lines.map((line, idx) => (
        <div key={idx} className="t3-user-bubble__line">
          {line.length > 0 ? (
            <InlineMarkdown
              text={line}
              onOpenLink={handleOpenLink}
              onClickTag={handleClickTag}
              canOpenFileLink={canOpenFileLink}
              onOpenFileLink={onOpenFileLink}
            />
          ) : (
            '\u00A0'
          )}
        </div>
      ))}
    </div>
  );
}

/** Quiet Nocny 2 elapsed timer shown while an agent turn is working. */
function WorkingElapsedIndicator({ label }: { label: string }) {
  const { t } = useI18n();
  const [elapsedSec, setElapsedSec] = useState(0);
  useEffect(() => {
    setElapsedSec(0);
    const id = window.setInterval(() => {
      setElapsedSec((prev) => prev + 1);
    }, 1000);
    return () => window.clearInterval(id);
  }, []);
  return (
    <div className="agent-msg-working t3-working-row" data-testid="agent-working-indicator" role="status">
      <Spinner size={12} />
      <span className="t3-working-row__label">
        {elapsedSec > 0 ? t('agentsWorkingForSec', { seconds: elapsedSec }) : label}
      </span>
    </div>
  );
}

export interface AgentsViewProps {
  compact?: boolean;
  /** Wave 13B: `projects` opens the unified screen straight in Code / Project mode. */
  initialScope?: AgentsScope;
}

/**
 * Applies a live ACP session event to `session`, including external approval resolutions
 * (`toolApprovalResolved`) emitted when a paired phone or the CLI answers a pending approval.
 */
function applyAcpEvent(session: ThreadAcpSession, ev: AcpEventDto): ThreadAcpSession | null {
  if (ev.kind === 'toolApprovalResolved') {
    const next = ev.sessionInfo ? { ...session, sessionInfo: ev.sessionInfo } : session;
    const resolvedId = ev.approval?.requestId;
    const remaining = resolvedId
      ? next.pendingApprovals.filter((item) => item.requestId !== resolvedId)
      : [];
    const nextStatus =
      remaining.length > 0
        ? 'waiting_approval'
        : next.status === 'waiting_approval'
          ? ev.status || 'working'
          : next.status;
    return {
      ...next,
      pendingApprovals: remaining,
      status: nextStatus,
    };
  }
  return withAcpEvent(session, ev);
}

/**
 * The open thread: its start, a question with the composer under it in the middle, or its
 * conversation with the composer at the foot. They are one element with the composer in the same
 * place of it, so that the first message, which turns the one into the other, takes neither the
 * focus nor the text being typed from who writes the second.
 */
function ThreadCanvas({
  start,
  children,
}: {
  start?: 'agents-empty-canvas' | 'agents-draft-hero';
  children: ReactNode;
}) {
  const noThreads = start === 'agents-empty-canvas' ? 't3-draft-hero--no-threads' : '';
  return (
    <div
      className={
        start ? `agents-empty-canvas t3-draft-hero ${noThreads}`.trim() : 't3-thread-conversation'
      }
      data-testid={start}
    >
      <div className={start ? 't3-draft-hero__inner' : 't3-thread-conversation'}>{children}</div>
    </div>
  );
}

/** Each dialog has a task of its own: one may still be handed over when the next is opened. */
let delegateDialogs = 0;

/** The task that was being handed over goes into the composer of its thread, below what is there. */
function giveTaskBack(place: Extract<PromptPlace, { of: 'delegate' }> | null): void {
  if (!place) return;
  if (getPromptDraft(place).text.trim() === '') return forgetPromptDraft(place);
  const { vaultPath, threadId } = place;
  const { agentThreads } = useAppStore.getState();
  const title = agentThreads.find((th) => th.id === threadId)?.title;
  movePromptDraft(place, { of: 'thread', vaultPath, threadId }, title ?? getPromptDraft(place).name);
}

export function AgentsView({ compact = false, initialScope = 'notes' }: AgentsViewProps) {
  const { t, tp, language } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const threads = useAppStore((s) => s.agentThreads);
  const devices = useAppStore((s) => s.agentDevices);
  const activeThreadId = useAppStore((s) => s.activeThreadId);
  const activeProjectFilter = useAppStore((s) => s.activeProjectFilter);
  const acpSetupNotice = useAppStore((s) => s.acpSetupNotice);
  const clearAcpSetupNotice = useAppStore((s) => s.clearAcpSetupNotice);
  const scheduledRules = useAppStore((s) => s.scheduledRules);
  const scheduledDueCount = useAppStore((s) => s.scheduledDueCount);
  const webhookState = useAppStore((s) => s.webhookState);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const selectAgentThread = useAppStore((s) => s.selectAgentThread);
  const setActiveProjectFilter = useAppStore((s) => s.setActiveProjectFilter);
  const sendAgentMessage = useAppStore((s) => s.sendAgentMessage);
  const setThreadNotesAccess = useAppStore((s) => s.setThreadNotesAccess);
  const delegateAgentThread = useAppStore((s) => s.delegateAgentThread);
  const loadAutomations = useAppStore((s) => s.loadAutomations);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const pendingAgentPrompt = useAppStore((s) => s.pendingAgentPrompt);
  const setPendingAgentPrompt = useAppStore((s) => s.setPendingAgentPrompt);
  const legacyProjects = useAppStore((s) => s.projects);
  const activeAiStream = useAppStore((s) => s.activeAiStream);
  const cancelActiveAiStream = useAppStore((s) => s.cancelActiveAiStream);
  const forkAgentThread = useAppStore((s) => s.forkAgentThread);
  const renameAgentThread = useAppStore((s) => s.renameAgentThread);
  const deleteAgentThread = useAppStore((s) => s.deleteAgentThread);
  const recordAgentTurn = useAppStore((s) => s.recordAgentTurn);
  const applyAiProposedChange = useAppStore((s) => s.applyAiProposedChange);
  const rejectAiProposedChange = useAppStore((s) => s.rejectAiProposedChange);
  const answerAiQuestion = useAppStore((s) => s.answerAiQuestion);
  const openAiReportDialog = useAppStore((s) => s.openAiReportDialog);
  const openPage = useAppStore((s) => s.openPage);
  const tree = useAppStore((s) => s.tree);
  const activePage = useAppStore((s) => s.activePage);
  const saveMadeFrom = useSaveMadeFrom();
  const captureToToday = useAppStore((s) => s.captureToToday);
  const pendingPairOffer = useAppStore((s) => s.pendingPairOffer);
  const setPendingPairOffer = useAppStore((s) => s.setPendingPairOffer);
  const startDictation = useAppStore((s) => s.startDictation);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const toggleSidebar = useAppStore((s) => s.toggleSidebar);
  // No microphone permission on Android (docs/PRIVACY.md): the keyboard's own dictation stays.
  const canDictate = useAppStore((s) => s.platform !== 'android');

  const [renamingThreadId, setRenamingThreadId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const [confirmDeleteThreadId, setConfirmDeleteThreadId] = useState<string | null>(null);
  // The context menu of a local thread's row: the row's own Open, Rename and Delete buttons.
  const threadMenu = useItemContextMenu<string>();
  const [copiedMsgId, setCopiedMsgId] = useState<string | null>(null);

  const [activeTab, setActiveTab] = useState<AgentsPanelTab>('chat');
  const [quickRunningId, setQuickRunningId] = useState<string | null>(null);
  const [mobileThreadsOpen, setMobileThreadsOpen] = useState(false);
  // The control that opened the phone's threads sheet: the focus goes back to it on close, also in
  // WebKit, where a click does not focus a button.
  const mobileThreadsTriggerRef = useRef<HTMLElement | null>(null);
  const mobileThreadsSheetRef = useRef<HTMLDivElement>(null);
  // Bumped when a thread has just been created: the composer takes the focus (see the effect).
  const [composerFocusRequest, setComposerFocusRequest] = useState(0);
  // In-flight empty-thread creations keyed by (vault, kind, project) so rapid clicks coalesce.
  const pendingThreadStartsRef = useRef<Map<string, Promise<string | null>>>(new Map());
  const nativeTauri = isTauriRuntime();
  const acpAvailable = nativeTauri || isScriptedAcpHarnessActive();
  const composerControlsRef = useRef<HTMLDivElement>(null);
  const [popoverPlacement, setPopoverPlacement] = useState<ComposerPopoverPlacement | null>(null);

  const updatePopoverPlacement = useCallback(() => {
    if (composerControlsRef.current) {
      setPopoverPlacement(placeComposerPopover(composerControlsRef.current));
    }
  }, []);

  useEffect(() => {
    const onResize = () => {
      if (composerControlsRef.current?.querySelector('[aria-expanded="true"]')) {
        updatePopoverPlacement();
      }
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, [updatePopoverPlacement]);

  const mobileThreadsSheetOpen = Boolean(compact && mobileThreadsOpen);

  const openMobileThreads = useCallback((trigger?: HTMLElement | null) => {
    const active = document.activeElement;
    mobileThreadsTriggerRef.current =
      trigger ?? (active instanceof HTMLElement && active !== document.body ? active : null);
    setMobileThreadsOpen(true);
  }, []);

  useEffect(() => {
    if (!mobileThreadsSheetOpen) return;
    const sheet = mobileThreadsSheetRef.current;
    if (sheet && !sheet.contains(document.activeElement)) sheet.focus();
  }, [mobileThreadsSheetOpen]);

  // A thread has just been created: its composer takes the focus, unless a dialog or the threads
  // sheet has opened meanwhile (the focus is theirs then).
  useEffect(() => {
    if (composerFocusRequest === 0 || hasBlockingOverlay()) return;
    composerTextareaRef.current?.focus();
  }, [composerFocusRequest]);

  // An inline rename field: focused with its whole text selected, so typing replaces the title
  // (a stable callback: it runs when the field mounts, not on every keystroke's render).
  const focusAndSelectField = useCallback((el: HTMLInputElement | null) => {
    if (!el) return;
    el.focus();
    el.select();
  }, []);

  // ACP-first Coding & Notes Agents state
  const [acpAgents, setAcpAgents] = useState<AcpAgentInfoDto[]>([]);
  const [acpDiscoveredOnce, setAcpDiscoveredOnce] = useState(false);
  const [acpManagerOpen, setAcpManagerOpen] = useState(false);
  const [selectedAgentId, setSelectedAgentId] = useState('');
  const [discoveredActiveSession, setDiscoveredActiveSession] =
    useState<AcpAgentsManagerSessionItem | null>(null);
  const [acpResolvingPermId, setAcpResolvingPermId] = useState<string | null>(null);
  const [acpToolOpenOverrides, setAcpToolOpenOverrides] = useState<Record<string, boolean>>({});
  const [acpToolsDoneExpanded, setAcpToolsDoneExpanded] = useState(false);
  const [busyAcpOptionId, setBusyAcpOptionId] = useState<string | null>(null);
  const [threadAcpSession, renderThreadAcpSession] = useState<ThreadAcpSession | null>(null);
  /** The same, known at once: events come faster than renders. */
  const threadAcpSessionRef = useRef<ThreadAcpSession | null>(null);
  const setThreadAcpSession = useCallback(
    (update: (prev: ThreadAcpSession | null) => ThreadAcpSession | null) => {
      threadAcpSessionRef.current = update(threadAcpSessionRef.current);
      renderThreadAcpSession(threadAcpSessionRef.current);
    },
    [],
  );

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
  const [prefilledPairOffer, setPrefilledPairOffer] = useState<string | null>(null);
  const [devicesBusy, setDevicesBusy] = useState(false);
  const [devicesError, setDevicesError] = useState<string | null>(null);

  // Cross-device live remote threads & remote projects state
  const [remoteHosts, setRemoteHosts] = useState<RemoteHostStateDto[]>([]);
  const [remoteRefreshing, setRemoteRefreshing] = useState(false);
  // Whether this device publishes its own threads to the computers it is paired with (a phone).
  const [publishStatus, setPublishStatus] = useState<DevicePublishStatusDto>(
    DEFAULT_DEVICE_PUBLISH_STATUS,
  );
  const [activeRemoteThread, setActiveRemoteThread] = useState<{
    deviceId: string;
    path: string;
  } | null>(null);
  // What the open remote thread's canvas starts from: the thread's row as it was when opened.
  // The canvas keeps the thread current itself (its long poll); the row of every later look at
  // the devices is a new object, which would restart the canvas — its transcript cleared and
  // read again — every 8 s.
  const [openedRemoteSummary, setOpenedRemoteSummary] = useState<RemoteThreadSummaryDto | null>(
    null,
  );
  const [newRemoteDraft, setNewRemoteDraft] = useState<{
    deviceId: string;
    project?: string;
  } | null>(null);
  const [remoteThreadFocusHandoff, setRemoteThreadFocusHandoff] = useState<
    (RemoteComposerFocusHandoff & { deviceId: string; path: string }) | null
  >(null);
  const remoteFocusTokenRef = useRef(0);
  /** The start field shown now, for a start that answers when it may be another or none. */
  const newRemoteDraftRef = useRef(newRemoteDraft);
  newRemoteDraftRef.current = newRemoteDraft;

  // Variant A — Unified T3 Code + Normative Nocny 2 state
  const [scope, setScope] = useState<AgentsScope>(initialScope);
  const [rightDockTab, setRightDockTab] = useState<CodeRightTabId>('changes');
  const [diffOpen, setDiffOpen] = useState(!compact && initialScope === 'projects');
  const [terminalOpen, setTerminalOpen] = useState(false);
  const userToggledDiffRef = useRef(false);
  const autoOpenDiffAfterTurnRef = useRef(false);
  const skipNextDiffOpenRefreshRef = useRef(false);
  const [branchPopoverOpen, setBranchPopoverOpen] = useState(false);
  const [newBranchDraft, setNewBranchDraft] = useState('');
  const branchPopoverRef = useRef<HTMLDivElement>(null);
  const [selectedModel, setSelectedModel] = useState<{
    label: string;
    modelId: string;
    agentId?: string;
    deviceId?: string;
  } | null>(null);
  const [targetDeviceId, setTargetDeviceId] = useState<string | null>(null);
  const [legacyActiveProjectId, setLegacyActiveProjectId] = useState<string | null>(null);
  const [threadSearch, setThreadSearch] = useState('');
  const [sidebarTab, setSidebarTab] = useState<'threads' | 'files'>('threads');
  const [collapsedProjects, setCollapsedProjects] = useState<Record<string, boolean>>({});
  const [automationsOpen, setAutomationsOpen] = useState(false);
  const [composerModeOverride, setComposerModeOverride] = useState<'t3code' | 'notes' | null>(null);
  const [draftNotesAccess, setDraftNotesAccess] = useState(false);
  const [notesAccessBusy, setNotesAccessBusy] = useState(false);
  const [draftPresetId, setDraftPresetId] = useState<string | undefined>(undefined);
  const [draftSwitchedTools, setDraftSwitchedTools] = useState<Record<string, boolean>>({});
  const [envMode, setEnvMode] = useState<'local' | 'worktree' | 'scratch'>('local');
  const [baseBranch, setBaseBranch] = useState('');
  /** The open dialog that hands a task over, from the thread it was opened on, whatever is open now. */
  const [delegateModal, setDelegateModal] = useState<{
    vaultPath: string;
    parent: AgentThread;
    fromMessageId?: string;
    initialPrompt?: string;
  } | null>(null);
  /** Where the task of that dialog stands meanwhile: a quit asks about it as about a message. */
  const delegatePlaceRef = useRef<Extract<PromptPlace, { of: 'delegate' }> | null>(null);
  const isHandingOverRef = useRef(false);
  const openDelegate = (parent: AgentThread, task = '', fromMessageId?: string) => {
    delegateDialogs += 1;
    const place = { of: 'delegate', vaultPath, threadId: parent.id, dialog: delegateDialogs } as const;
    delegatePlaceRef.current = place;
    updatePromptDraft(place, () => ({ text: task, name: parent.title }));
    setDelegateModal({ vaultPath, parent, initialPrompt: task, fromMessageId });
  };
  const closeDelegate = () => {
    if (delegatePlaceRef.current) forgetPromptDraft(delegatePlaceRef.current);
    delegatePlaceRef.current = null;
    setDelegateModal(null);
  };
  // A dialog that goes with the view gives the task back to the composer of its thread.
  const isLeftRef = useRef(false);
  useEffect(() => {
    isLeftRef.current = false;
    return () => {
      isLeftRef.current = true;
      if (!isHandingOverRef.current) giveTaskBack(delegatePlaceRef.current);
    };
  }, []);
  const [headerRenaming, setHeaderRenaming] = useState(false);
  const [headerRenameDraft, setHeaderRenameDraft] = useState('');
  const [showScrollToBottom, setShowScrollToBottom] = useState(false);
  const transcriptScrollRef = useRef<HTMLDivElement>(null);
  const composerTextareaRef = useRef<HTMLTextAreaElement>(null);
  const codeWs = useCodeWorkspace();
  const {
    activeProjectId: codeActiveProjectId,
    refreshGitStatus: refreshCodeGitStatus,
  } = codeWs;
  const canOpenProjectFileLink = useCallback(
    (link: ParsedFileLink) =>
      nativeTauri &&
      resolveProjectFileLink(link, codeWs.projects, codeActiveProjectId) !== null,
    [nativeTauri, codeWs.projects, codeActiveProjectId],
  );

  const handleOpenProjectFileLink = useCallback(
    (link: ParsedFileLink) => {
      if (!nativeTauri) return;
      const resolved = resolveProjectFileLink(link, codeWs.projects, codeActiveProjectId);
      if (!resolved) return;
      if (resolved.projectId !== codeActiveProjectId) {
        codeWs.setActiveProjectId(resolved.projectId);
      }
      userToggledDiffRef.current = true;
      autoOpenDiffAfterTurnRef.current = false;
      setRightDockTab('files');
      setDiffOpen(true);
      void codeWs.handleOpenFile(resolved.relPath, resolved.line, resolved.projectId);
    },
    [nativeTauri, codeWs, codeActiveProjectId],
  );

  const toggleDiffDock = useCallback(() => {
    userToggledDiffRef.current = true;
    autoOpenDiffAfterTurnRef.current = false;
    setDiffOpen((prev) => !prev);
  }, []);

  const openDiffDock = useCallback((tab: CodeRightTabId = 'changes') => {
    userToggledDiffRef.current = true;
    autoOpenDiffAfterTurnRef.current = false;
    setRightDockTab(tab);
    setDiffOpen(true);
  }, []);

  const handleOpenAgentFile = useCallback(
    (path: string, line?: number) => {
      if (!path.trim()) return;
      userToggledDiffRef.current = true;
      autoOpenDiffAfterTurnRef.current = false;
      setRightDockTab('files');
      setDiffOpen(true);
      if (nativeTauri && codeWs.activeProject) {
        void codeWs.handleOpenFile(path, line);
      }
    },
    [nativeTauri, codeWs.activeProject, codeWs.handleOpenFile],
  );

  useAndroidBackHandler(renamingThreadId !== null, BACK_PRIORITY.POPOVER, () => {
    setRenamingThreadId(null);
  });
  useAndroidBackHandler(confirmDeleteThreadId !== null, BACK_PRIORITY.POPOVER, () => {
    setConfirmDeleteThreadId(null);
  });
  useAndroidBackHandler(headerRenaming, BACK_PRIORITY.POPOVER, () => {
    setHeaderRenaming(false);
  });
  useAndroidBackHandler(branchPopoverOpen, BACK_PRIORITY.POPOVER, () => {
    setBranchPopoverOpen(false);
  });
  useAndroidBackHandler(diffOpen && codeWs.addFormOpen, BACK_PRIORITY.POPOVER, () => {
    codeWs.setAddFormOpen(false);
  });
  useAndroidBackHandler(codeWs.pendingScript !== null, BACK_PRIORITY.POPOVER, () => {
    codeWs.setPendingScript(null);
  });
  useAndroidBackHandler(diffOpen, BACK_PRIORITY.MODAL - 5, () => {
    setDiffOpen(false);
  });
  useAndroidBackHandler(terminalOpen, BACK_PRIORITY.MODAL - 5, () => {
    setTerminalOpen(false);
  });
  useAndroidBackHandler(
    activeTab === 'chat' && automationsOpen,
    BACK_PRIORITY.MODAL - 5,
    () => {
      setAutomationsOpen(false);
    },
  );
  useAndroidBackHandler(
    activeTab === 'chat' && newRemoteDraft !== null,
    BACK_PRIORITY.EDITOR_MENU,
    () => {
      setNewRemoteDraft(null);
    },
  );
  useAndroidBackHandler(
    activeTab === 'chat' && activeRemoteThread !== null,
    BACK_PRIORITY.EDITOR_MENU,
    () => {
      setActiveRemoteThread(null);
    },
  );
  useAndroidBackHandler(activeTab !== 'chat', BACK_PRIORITY.BLOCK_ZOOM, () => {
    setActiveTab('chat');
  });

  useEffect(() => {
    if (!branchPopoverOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      const root = branchPopoverRef.current;
      if (root && event.target instanceof Node && !root.contains(event.target)) {
        setBranchPopoverOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setBranchPopoverOpen(false);
      }
    };
    document.addEventListener('mousedown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [branchPopoverOpen]);

  // DESIGN.md:702-704 — Auto-fold the Changes right dock on short windows (<640px) when Terminal opens.
  const prevTerminalOpenRef = useRef(terminalOpen);
  useEffect(() => {
    const wasOpen = prevTerminalOpenRef.current;
    prevTerminalOpenRef.current = terminalOpen;
    if (!wasOpen && terminalOpen && typeof window !== 'undefined' && window.innerHeight < 640) {
      setDiffOpen(false);
    }
  }, [terminalOpen]);

  useEffect(() => {
    if (!nativeTauri) return;
    void loadAutomations();
  }, [nativeTauri, loadAutomations]);

  const refreshAcpDiscovery = useCallback(async () => {
    if (!acpAvailable) return;
    try {
      const res = await acpDiscoverAgents();
      setAcpAgents(res.agents);
      const preferredInstalled = pickPreferredInstalledAgent(res.agents);
      if (preferredInstalled) {
        setSelectedAgentId((prev) =>
          res.agents.some((a) => a.id === prev && a.installed) ? prev : preferredInstalled.id,
        );
      } else if (res.agents.length > 0) {
        setSelectedAgentId((prev) =>
          res.agents.some((a) => a.id === prev) ? prev : res.agents[0]!.id,
        );
      }
      if (res.activeSession && res.activeSession.status !== 'stopped') {
        setDiscoveredActiveSession({
          sessionId: res.activeSession.sessionId,
          agentId: res.activeSession.agentId || preferredInstalled?.id || 'acp',
          agentName: res.activeSession.agentName || res.activeSession.agentId || 'ACP',
          workingDir: res.activeSession.workingDir || vaultPath || '.',
          status: res.activeSession.status,
        });
      } else {
        setDiscoveredActiveSession(null);
      }
    } finally {
      setAcpDiscoveredOnce(true);
    }
  }, [acpAvailable, vaultPath]);

  useEffect(() => {
    if (!acpAvailable) return;
    void refreshAcpDiscovery();
  }, [acpAvailable, refreshAcpDiscovery]);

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
    try {
      setPublishStatus(await acpDevicePublishStatus());
    } catch {
      // Keep the last status read.
    }
  }, [nativeTauri]);

  const refreshRemoteOverview = useCallback(async () => {
    if (!nativeTauri) return;
    setRemoteRefreshing(true);
    try {
      const res = await acpRemoteOverview(
        activeRemoteThread
          ? { watchDeviceId: activeRemoteThread.deviceId, watchPath: activeRemoteThread.path }
          : undefined,
      );
      setRemoteHosts(res.devices);
      reportRemoteHosts(res.devices);
    } catch {
      // keep previous remote host state on transient poll failure
    } finally {
      setRemoteRefreshing(false);
    }
  }, [nativeTauri, activeRemoteThread]);

  useEffect(() => {
    if (!nativeTauri) return;
    // Also with no computer paired here: a phone paired with this computer publishes its
    // threads through this app's own agent sharing, and they are listed the same way.
    void refreshRemoteOverview();
    const timer = window.setInterval(() => {
      void refreshRemoteOverview();
    }, 8000);
    return () => window.clearInterval(timer);
  }, [nativeTauri, devicesState.devices.length, refreshRemoteOverview]);

  // Android's AgentService stays up for the remote threads that run (AndroidPlatformBridge).
  useEffect(() => (nativeTauri ? watchRemoteRuns() : undefined), [nativeTauri]);

  useEffect(() => {
    if (!pendingPairOffer) return;
    setActiveTab('security');
    const prefill = pendingPairOffer.raw || pendingPairOffer.code || pendingPairOffer.host || '';
    if (prefill) {
      setPrefilledPairOffer(prefill);
    }
    setPendingPairOffer(null);
  }, [pendingPairOffer, setPendingPairOffer]);

  useEffect(() => {
    if (!nativeTauri) return;
    void refreshRemoteDevices();
  }, [nativeTauri, refreshRemoteDevices]);

  const activeSecretOwnerSessionId =
    threadAcpSession?.sessionId ?? discoveredActiveSession?.sessionId ?? null;
  useEffect(() => {
    if (!nativeTauri) return;
    if (activeTab === 'usage') {
      void refreshUsageAndLimits();
    } else if (activeTab === 'security') {
      if (activeSecretOwnerSessionId) {
        setSecretOwner(activeSecretOwnerSessionId);
      }
      void refreshSecretDrops();
      void refreshRemoteDevices();
    }
  }, [
    activeTab,
    nativeTauri,
    activeSecretOwnerSessionId,
    refreshUsageAndLimits,
    refreshSecretDrops,
    refreshRemoteDevices,
  ]);

  // How publishing this device's threads goes changes on its own (a computer reached again, a
  // pairing ended there): shown as it is while the devices are looked at.
  useEffect(() => {
    if (!nativeTauri || activeTab !== 'security') return;
    let active = true;
    const timer = window.setInterval(() => {
      acpDevicePublishStatus()
        .then((status) => {
          if (active) setPublishStatus(status);
        })
        .catch(() => {
          // Keep the last status read; the next tick tries again.
        });
    }, 5000);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [nativeTauri, activeTab]);

  // Wave 13B: compact usage / limits footer reads the real provider limit windows on mount.
  useEffect(() => {
    if (!nativeTauri) return;
    let active = true;
    void agentLimitsStatus()
      .then((limits) => {
        if (active) setLimitsStatus(limits);
      })
      .catch(() => {
        // footer stays in its idle state
      });
    return () => {
      active = false;
    };
  }, [nativeTauri]);

  // Jumping to Agents with a project filter (e.g. "Open in Agents") lands on the thread canvas.
  const lastProjectFilterRef = useRef(activeProjectFilter);
  useEffect(() => {
    if (lastProjectFilterRef.current === activeProjectFilter) return;
    lastProjectFilterRef.current = activeProjectFilter;
    if (activeProjectFilter) {
      setScope('projects');
    }
  }, [activeProjectFilter]);

  // Reload git status (and open diff) whenever the Changes right dock is opened or returned to.
  const prevDiffOpenRef = useRef(diffOpen);
  const prevRightDockTabRef = useRef(rightDockTab);
  useEffect(() => {
    const wasDiffOpen = prevDiffOpenRef.current;
    const wasTab = prevRightDockTabRef.current;
    prevDiffOpenRef.current = diffOpen;
    prevRightDockTabRef.current = rightDockTab;
    if (!nativeTauri || !codeActiveProjectId) return;
    const openedChangesPanel =
      diffOpen && rightDockTab === 'changes' && (!wasDiffOpen || wasTab !== 'changes');
    if (openedChangesPanel) {
      if (skipNextDiffOpenRefreshRef.current) {
        skipNextDiffOpenRefreshRef.current = false;
        return;
      }
      void refreshCodeGitStatus({ silent: false });
    }
  }, [nativeTauri, diffOpen, rightDockTab, codeActiveProjectId, refreshCodeGitStatus]);

  // Refresh git status when a built-in/store agent turn finishes on the active project,
  // and mark for DESIGN.md auto-open of the Changes right dock when files changed.
  const prevActiveAiStreamIdRef = useRef<string | null>(activeAiStream?.streamId ?? null);
  const prevThreadTurnMetaRef = useRef<
    Map<string, { state: AgentThread['state']; assistantCount: number }> | null
  >(null);
  useEffect(() => {
    const prevStreamId = prevActiveAiStreamIdRef.current;
    const nextStreamId = activeAiStream?.streamId ?? null;
    prevActiveAiStreamIdRef.current = nextStreamId;

    const nextMeta = new Map<string, { state: AgentThread['state']; assistantCount: number }>();
    for (const th of threads) {
      nextMeta.set(th.id, {
        state: th.state,
        assistantCount: th.messages.reduce(
          (count, msg) => (msg.role === 'assistant' ? count + 1 : count),
          0,
        ),
      });
    }

    const prevMeta = prevThreadTurnMetaRef.current;
    prevThreadTurnMetaRef.current = nextMeta;

    let turnEnded = Boolean(prevStreamId && !nextStreamId);
    if (!turnEnded && prevMeta) {
      for (const th of threads) {
        const prev = prevMeta.get(th.id);
        if (!prev) continue;
        const next = nextMeta.get(th.id)!;
        const settledFromActive =
          (prev.state === 'working' || prev.state === 'waiting') &&
          (next.state === 'idle' || next.state === 'failed');
        const projectReplyLanded =
          !isNotesThread(th) && next.assistantCount > prev.assistantCount;
        if (settledFromActive || projectReplyLanded) {
          turnEnded = true;
          break;
        }
      }
    }
    if (turnEnded) {
      if (!compact && !userToggledDiffRef.current) {
        autoOpenDiffAfterTurnRef.current = true;
      }
      if (nativeTauri && codeActiveProjectId) {
        void refreshCodeGitStatus({ silent: true });
      }
    }
  }, [
    compact,
    nativeTauri,
    codeActiveProjectId,
    activeAiStream?.streamId,
    threads,
    refreshCodeGitStatus,
  ]);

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

  const handleSaveDrawingToNote = async (drawing: AgentDrawingPreview): Promise<string | null> => {
    const safeSvg = sanitizeSvgMarkup(drawing.svg);
    if (!safeSvg) return null;
    const block = `\n\n\`\`\`svg\n${safeSvg}\n\`\`\`\n`;
    if (activePage) {
      await saveMadeFrom(activePage, `${activePage.content}${block}`, activePage.content);
      pushToast({
        id: `agents-drawing-saved-${Date.now()}`,
        message: t('aiChatDrawingSaved', { page: activePage.title }),
        tone: 'success',
      });
      return activePage.title;
    }
    await captureToToday(`\`\`\`svg\n${safeSvg}\n\`\`\``);
    const label = t('navJournal');
    pushToast({
      id: `agents-drawing-saved-${Date.now()}`,
      message: t('aiChatDrawingSaved', { page: label }),
      tone: 'success',
    });
    return label;
  };

  const filteredThreads = activeProjectFilter
    ? threads.filter((th) => th.project === activeProjectFilter)
    : threads;

  // With no thread chosen in this list the first one is shown, and stays while others come up. It does
  // not come over a start field that is written in or whose message is on its way: the shell lists
  // the new thread a moment before it says that it is that one's.
  const startPlace: PromptToSend['place'] = { of: 'start', vaultPath, project: activeProjectFilter ?? '' };
  const isStartInUse = useSyncExternalStore(watchFieldDrafts, () => isPromptInUse(startPlace));
  const shownThreadIdRef = useRef<string | null>(null);
  const threadOf = (id: string | null) => filteredThreads.find((th) => th.id === id);
  const activeThread =
    threadOf(activeThreadId) ??
    threadOf(shownThreadIdRef.current) ??
    (isStartInUse ? null : (filteredThreads[0] ?? null));
  shownThreadIdRef.current = activeThread?.id ?? null;

  // The composer's text is the open thread's own, and the start field's where there is none.
  const composerPlace: PromptToSend['place'] = activeThread
    ? { of: 'thread', vaultPath, threadId: activeThread.id }
    : startPlace;
  const { text: draft, setText } = usePromptDraft(composerPlace, activeThread?.title);
  const pendingStartingPrompt = useSyncExternalStore(watchFieldDrafts, () => {
    const line = getOutgoingLine(composerPlace);
    if (!line || line.isFirstTaken) return null;
    const text = line.messages[0]?.text.trim();
    return text || null;
  });
  // (A thread that is only shown, for want of a chosen one, is the open one once it is written to:
  // no other opens over it.)
  const shownThreadId = activeThread?.id ?? null;
  const setDraft = useCallback(
    (next: Parameters<typeof setText>[0]) => {
      if (shownThreadId !== null && useAppStore.getState().activeThreadId !== shownThreadId) {
        useAppStore.setState({ activeThreadId: shownThreadId });
      }
      setText(next);
    },
    [setText, shownThreadId],
  );

  // A question handed over by a note goes below what was being written.
  useEffect(() => {
    // (Read anew: the effect may run twice for one hand-over.)
    const prompt = useAppStore.getState().pendingAgentPrompt;
    if (!prompt) return;
    // It is shown where it goes: in the composer of this computer.
    setActiveTab('chat');
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    setDraft((now) => (now.trim() ? `${now}\n\n${prompt}` : prompt));
    setPendingAgentPrompt(null);
  }, [pendingAgentPrompt, setPendingAgentPrompt, setDraft]);

  useEffect(() => {
    const onInsert = (ev: Event) => {
      const detail = (ev as CustomEvent<{ text?: string; target?: string }>).detail;
      if (!detail?.text || detail.target !== 'chat') return;
      // (Into one field: the chat beside the view may show the same text.)
      if (useAppStore.getState().chatSidePaneOpen) return;
      setDraft((prev) => (prev ? `${prev} ${detail.text}` : detail.text ?? ''));
    };
    window.addEventListener('brulion:dictation-insert', onInsert);
    return () => window.removeEventListener('brulion:dictation-insert', onInsert);
  }, [setDraft]);

  const activeThreadIdForAcp = activeThread?.id ?? null;
  const activeThreadProjectForAcp = activeThread?.project;
  const activeThreadModeForAcp = activeThread?.mode;
  const activeThreadModelForAcp = activeThread?.model;
  const activeStreamAcpSessionId =
    activeThread && activeAiStream?.threadId === activeThread.id
      ? (activeAiStream.acpSessionId ?? null)
      : null;

  // What the open thread's agent says comes on two roads: as events, and as the answers of
  // `acp_thread_session`. The events are listened to once, for every thread, so that none falls
  // between two listeners, and no reading begins before the listener is there: together they miss
  // nothing. See `threadAcpSessionOf` for an answer that events have overtaken.
  const openAcpThreadRef = useRef(activeThreadIdForAcp);
  openAcpThreadRef.current = activeThreadIdForAcp;
  const acpListeningRef = useRef<Promise<void>>(Promise.resolve());
  const acpReadingsRef = useRef(new Set<AcpEventDto[]>());
  const acpReadingOrderRef = useRef(createAnswerOrder());

  const refreshLinkedThreadAcpSession = useCallback(
    async (
      threadId: string,
      opts?: { project?: string; mode?: string; model?: string; sync?: boolean },
    ) => {
      if (!acpAvailable || !threadId) return;
      await acpListeningRef.current;
      const ticket = acpReadingOrderRef.current.begin();
      const heard: AcpEventDto[] = [];
      acpReadingsRef.current.add(heard);
      let res: Awaited<ReturnType<typeof acpThreadSession>>;
      try {
        res = await acpThreadSession({
          threadId,
          ...(opts?.project ? { project: opts.project } : {}),
          ...(opts?.mode ? { mode: opts.mode } : {}),
          ...(opts?.model ? { model: opts.model } : {}),
          ...(typeof opts?.sync === 'boolean' ? { sync: opts.sync } : {}),
        });
      } catch {
        // Keep the last linked session read; the next read tries again.
        return;
      } finally {
        acpReadingsRef.current.delete(heard);
      }
      const baseSession = threadAcpSessionOf(threadId, res, [], opts?.model);
      const session = baseSession
        ? heard
            .filter((ev) => ev.sessionId === baseSession.sessionId)
            .reduce<ThreadAcpSession | null>(
              (acc, ev) => (acc ? applyAcpEvent(acc, ev) : null),
              baseSession,
            )
        : null;
      if (openAcpThreadRef.current === threadId && ticket.take()) {
        setThreadAcpSession((prev) => session ?? (prev?.threadId === threadId ? null : prev));
      }
      return session?.status ?? null;
    },
    [acpAvailable, setThreadAcpSession],
  );

  const hearAcpEvent = (ev: AcpEventDto) => {
    for (const heard of acpReadingsRef.current) heard.push(ev);
    const threadId = openAcpThreadRef.current;
    if (!threadId) return;
    const stream = useAppStore.getState().activeAiStream;
    const streamSessionId = stream?.threadId === threadId ? stream.acpSessionId : undefined;
    const shown = threadAcpSessionRef.current;
    const shownSessionId = shown?.threadId === threadId ? shown.sessionId : undefined;
    if (ev.sessionId !== (streamSessionId ?? shownSessionId)) return;
    setThreadAcpSession((prev) =>
      applyAcpEvent(
        prev && shownSessionId === ev.sessionId
          ? prev
          : blankThreadAcpSession(threadId, ev.sessionId, activeThreadModelForAcp || undefined),
        ev,
      ),
    );
    if (ev.kind === 'toolApprovalResolved' && ev.approval?.requestId) {
      setAcpResolvingPermId((cur) => (cur === ev.approval?.requestId ? null : cur));
    }
    if (ev.kind === 'done' && !compact && !userToggledDiffRef.current) {
      autoOpenDiffAfterTurnRef.current = true;
    }
    if (
      (ev.kind === 'done' && streamSessionId !== ev.sessionId) ||
      (ev.kind === 'status' && ev.status === 'ready')
    ) {
      void refreshLinkedThreadAcpSession(threadId, {
        project: activeThreadProjectForAcp,
        mode: activeThreadModeForAcp,
        model: activeThreadModelForAcp,
        sync: ev.kind === 'done',
      });
    }
  };
  const hearAcpEventRef = useRef(hearAcpEvent);
  hearAcpEventRef.current = hearAcpEvent;

  useEffect(() => {
    if (!acpAvailable) return;
    let active = true;
    let unsub: (() => void) | null = null;
    acpListeningRef.current = subscribeAcpEvents((ev) => {
      if (active) hearAcpEventRef.current(ev);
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
  }, [acpAvailable]);

  useEffect(() => {
    if (!acpAvailable || !activeThreadIdForAcp) {
      setThreadAcpSession(() => null);
      return;
    }
    void refreshLinkedThreadAcpSession(activeThreadIdForAcp, {
      project: activeThreadProjectForAcp,
      mode: activeThreadModeForAcp,
      model: activeThreadModelForAcp,
    });
  }, [
    acpAvailable,
    activeThreadIdForAcp,
    activeThreadProjectForAcp,
    activeThreadModeForAcp,
    activeThreadModelForAcp,
    activeStreamAcpSessionId,
    refreshLinkedThreadAcpSession,
    setThreadAcpSession,
  ]);

  const linkedThreadAcpSession =
    activeThread && threadAcpSession?.threadId === activeThread.id ? threadAcpSession : null;
  const linkedThreadAcpSessionId =
    activeStreamAcpSessionId ?? linkedThreadAcpSession?.sessionId ?? null;

  const isLinkedAcpBusy = Boolean(
    linkedThreadAcpSession &&
      (linkedThreadAcpSession.status === 'working' ||
        linkedThreadAcpSession.status === 'starting' ||
        linkedThreadAcpSession.status === 'waiting_approval'),
  );
  const isActiveThreadBusy = Boolean(
    activeThread &&
      (activeThread.state === 'working' ||
        activeAiStream?.threadId === activeThread.id ||
        isLinkedAcpBusy),
  );
  const isStartingPrompt = Boolean(pendingStartingPrompt && !isActiveThreadBusy);

  const handleCancelActiveThreadTurn = async () => {
    if (!activeThread) return;
    if (activeAiStream?.threadId === activeThread.id) {
      await cancelActiveAiStream();
      return;
    }
    if (linkedThreadAcpSessionId && isLinkedAcpBusy) {
      try {
        await acpSessionCancel(linkedThreadAcpSessionId);
      } catch {
        // ignore cancellation race
      }
    }
  };

  const handleRespondThreadAcpPermission = async (
    sessionId: string,
    requestId: string,
    approved: boolean,
    optionId?: string,
  ) => {
    if (!sessionId || acpResolvingPermId) return;
    setAcpResolvingPermId(requestId);
    try {
      const res = await acpSessionRespondPermission(sessionId, requestId, approved, optionId);
      if (res.ok) {
        setThreadAcpSession((prev) => {
          if (!prev || prev.sessionId !== sessionId) return prev;
          const remaining = prev.pendingApprovals.filter((item) => item.requestId !== requestId);
          return {
            ...prev,
            pendingApprovals: remaining,
            status: remaining.length > 0 ? 'waiting_approval' : 'working',
          };
        });
        if (activeThreadIdForAcp) {
          void refreshLinkedThreadAcpSession(activeThreadIdForAcp, {
            project: activeThreadProjectForAcp,
            mode: activeThreadModeForAcp,
            model: activeThreadModelForAcp,
          }).then((nextStatus) => {
            if (
              (nextStatus === 'ready' || nextStatus === 'error' || nextStatus === 'stopped') &&
              nativeTauri &&
              codeActiveProjectId
            ) {
              if (!compact && !userToggledDiffRef.current) {
                autoOpenDiffAfterTurnRef.current = true;
              }
              void refreshCodeGitStatus({ silent: true });
            }
          });
        }
      }
    } catch (err) {
      pushToast({
        id: `acp-thread-perm-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setAcpResolvingPermId(null);
    }
  };

  const hasInstalledAcpAgent = acpAgents.some((agent) => agent.installed);
  const matchedSelectedAgent =
    acpAgents.find((agent) => agent.id === selectedAgentId) ??
    pickPreferredInstalledAgent(acpAgents) ??
    acpAgents[0] ??
    null;
  const matchedThreadAgent = activeThread?.acpAgentId
    ? (acpAgents.find((agent) => agent.id === activeThread.acpAgentId) ?? null)
    : null;
  const matchedRecordedAcpAgent =
    activeThread && activeThread.model !== NO_MODEL_PLACEHOLDER
      ? (acpAgents.find(
          (agent) => agent.name.toLowerCase() === activeThread.model.trim().toLowerCase(),
        ) ?? null)
      : null;
  const effectiveAgentId =
    selectedModel?.agentId ??
    linkedThreadAcpSession?.agentId ??
    activeThread?.acpAgentId ??
    matchedRecordedAcpAgent?.id ??
    matchedSelectedAgent?.id ??
    undefined;
  const newThreadModel = selectedModel?.modelId || matchedSelectedAgent?.name || '';
  const newThreadAgentId = selectedModel?.agentId || matchedSelectedAgent?.id || undefined;
  /** Real ACP agent display/model label recorded on the thread. */
  const currentModel =
    (selectedModel?.modelId ||
      linkedThreadAcpSession?.agentName ||
      matchedThreadAgent?.name ||
      activeThread?.acpAgentId ||
      matchedRecordedAcpAgent?.name ||
      matchedSelectedAgent?.name ||
      '') ||
    undefined;
  /** Human-readable ACP agent label shown on the composer picker trigger button. */
  const currentModelDisplay =
    (selectedModel?.label ||
      linkedThreadAcpSession?.agentName ||
      matchedThreadAgent?.name ||
      activeThread?.acpAgentId ||
      matchedRecordedAcpAgent?.name ||
      matchedSelectedAgent?.name ||
      '') ||
    undefined;
  const activeComposerMode: 't3code' | 'notes' =
    composerModeOverride ??
    (activeThread
      ? isNotesThread(activeThread)
        ? 'notes'
        : 't3code'
      : scope === 'projects'
        ? 't3code'
        : 'notes');
  const effectiveNotesAccess: boolean =
    activeComposerMode === 'notes'
      ? true
      : activeThread
        ? typeof linkedThreadAcpSession?.notesAccess === 'boolean'
          ? linkedThreadAcpSession.notesAccess
          : typeof activeThread.notesAccess === 'boolean'
            ? activeThread.notesAccess
            : draftNotesAccess
        : draftNotesAccess;

  const activeThreadWorktreePath =
    activeThread?.worktreePath?.trim() || linkedThreadAcpSession?.worktreePath?.trim() || '';
  const lastSyncedWorktreeRef = useRef('');
  useEffect(() => {
    if (!nativeTauri || !activeThreadWorktreePath) {
      lastSyncedWorktreeRef.current = '';
      return;
    }
    if (codeWs.projectsLoading) return;
    if (codeWs.activeProject?.rootPath === activeThreadWorktreePath) {
      lastSyncedWorktreeRef.current = activeThreadWorktreePath;
      return;
    }
    if (lastSyncedWorktreeRef.current === activeThreadWorktreePath) return;
    lastSyncedWorktreeRef.current = activeThreadWorktreePath;
    void codeWs.activateWorktree(activeThreadWorktreePath, { silent: true });
  }, [
    nativeTauri,
    activeThreadWorktreePath,
    codeWs.projectsLoading,
    codeWs.activeProject?.rootPath,
    codeWs.activateWorktree,
  ]);

  useEffect(() => {
    const el = composerTextareaRef.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
  }, [draft]);

  useEffect(() => {
    setHeaderRenaming(false);
    setComposerModeOverride(null);
    setBaseBranch('');
    setBranchPopoverOpen(false);
    setAcpToolOpenOverrides({});
    setAcpToolsDoneExpanded(false);
    userToggledDiffRef.current = false;
    autoOpenDiffAfterTurnRef.current = false;
    if (activeThread) {
      setDraftNotesAccess(threadHasVaultAccess(activeThread));
      if (
        activeThread.envMode === 'local' ||
        activeThread.envMode === 'worktree' ||
        activeThread.envMode === 'scratch'
      ) {
        setEnvMode(activeThread.envMode);
      } else if (isScratchThread(activeThread)) {
        setEnvMode('scratch');
      } else if (activeThread.worktreePath) {
        setEnvMode('worktree');
      } else {
        setEnvMode('local');
      }
    } else {
      setDraftNotesAccess(false);
    }
  }, [activeThread?.id]);

  const handleTranscriptScroll = () => {
    const el = transcriptScrollRef.current;
    if (!el) return;
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    setShowScrollToBottom(distanceFromBottom > 120);
  };

  const scrollTranscriptToBottom = () => {
    const el = transcriptScrollRef.current;
    if (!el) return;
    el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
    setShowScrollToBottom(false);
  };

  const handleToggleNotesAccess = async (next: boolean) => {
    if (activeThread) {
      if (notesAccessBusy) return;
      setNotesAccessBusy(true);
      try {
        const res = await setThreadNotesAccess(activeThread.id, next);
        setDraftNotesAccess(next);
        setThreadAcpSession((prev) =>
          prev && prev.threadId === activeThread.id ? { ...prev, notesAccess: next } : prev,
        );
        pushToast({
          id: `agents-notes-access-${activeThread.id}-${Date.now()}`,
          message: t(next ? 'agentsNotesAccessEnabledToast' : 'agentsNotesAccessDisabledToast'),
          tone: 'success',
        });
        if (res?.ok && nativeTauri) {
          void refreshLinkedThreadAcpSession(activeThread.id, {
            project: activeThread.project,
            mode: activeThread.mode,
            model: activeThread.model,
          });
        }
      } catch (err) {
        pushToast({
          id: `agents-notes-access-err-${Date.now()}`,
          message: err instanceof Error ? err.message : String(err),
          tone: 'danger',
        });
      } finally {
        setNotesAccessBusy(false);
      }
    } else {
      setDraftNotesAccess(next);
    }
  };

  const handleInsertNoteReference = useCallback(
    (notePath: string) => {
      // Boundary 5 (docs/THREAT_MODEL.md): never insert vault references when notes access is off.
      if (!effectiveNotesAccess) return;
      const token = fileMentionToken(notePath, false);
      setDraft((prev) => {
        if (!prev.trim()) return `${token} `;
        return /\s$/.test(prev) ? `${prev}${token} ` : `${prev} ${token} `;
      });
      composerTextareaRef.current?.focus();
    },
    [effectiveNotesAccess, setDraft],
  );

  const handleSelectAcpOption = async (optionId: string, value: string) => {
    if (!linkedThreadAcpSession || busyAcpOptionId) return;
    const optMeta = linkedThreadAcpSession.sessionInfo?.options.find((o) => o.id === optionId);
    const choiceMeta = optMeta?.choices.find((c) => c.value === value);
    setBusyAcpOptionId(optionId);
    try {
      const res = await acpSessionSetOption(linkedThreadAcpSession.sessionId, optionId, value);
      if (res.ok) {
        setThreadAcpSession((prev) =>
          prev && prev.sessionId === linkedThreadAcpSession.sessionId
            ? {
                ...prev,
                sessionInfo:
                  res.sessionInfo ??
                  (prev.sessionInfo
                    ? {
                        ...prev.sessionInfo,
                        options: prev.sessionInfo.options.map((opt) =>
                          opt.id === optionId ? { ...opt, currentValue: value } : opt,
                        ),
                      }
                    : null),
              }
            : prev,
        );
        pushToast({
          id: `acp-opt-${optionId}-${Date.now()}`,
          message: t('agentsAcpOptionUpdatedToast', {
            name: optMeta?.name ?? optionId,
            value: choiceMeta?.name ?? value,
          }),
          tone: 'success',
        });
      }
    } catch (err) {
      pushToast({
        id: `acp-opt-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setBusyAcpOptionId(null);
    }
  };

  const handleResumeQueue = async () => {
    if (!linkedThreadAcpSession) return;
    try {
      const res = await acpSessionResumeQueue(linkedThreadAcpSession.sessionId);
      setThreadAcpSession((prev) =>
        prev && prev.sessionId === linkedThreadAcpSession.sessionId
          ? {
              ...prev,
              queuedPrompts: res.queuedPrompts,
              queueHeld: res.queueHeld,
              ...(res.status ? { status: res.status } : {}),
            }
          : prev,
      );
    } catch (err) {
      pushToast({
        id: `acp-queue-resume-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleDelegateSubmit = async (payload: AcpDelegateSubmitPayload) => {
    if (!delegateModal) return;
    // (The task stays in the dialog, which says so.)
    if (delegateModal.vaultPath !== vaultPath) throw new Error(t('notebookNotOpen'));
    isHandingOverRef.current = true;
    const handOver = delegateAgentThread({
      parentThreadId: delegateModal.parent.id,
      ...(delegateModal.fromMessageId ? { fromMessageId: delegateModal.fromMessageId } : {}),
      targetAgentId: payload.targetAgentId,
      prompt: payload.prompt,
      notesAccess: payload.notesAccess,
      envMode: payload.envMode,
      ...(payload.baseBranch ? { baseBranch: payload.baseBranch } : {}),
      ...(targetDeviceId ? { targetDeviceId } : {}),
    });
    let res: Awaited<typeof handOver>;
    try {
      res = await handOver;
    } catch (err) {
      if (!isLeftRef.current) throw err; // (The dialog says so, with the task still in it.)
      giveTaskBack(delegatePlaceRef.current);
      pushToast({
        id: `agents-send-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
      return;
    } finally {
      isHandingOverRef.current = false;
    }
    const targetName =
      res?.agentName ||
      acpAgents.find((a) => a.id === payload.targetAgentId)?.name ||
      payload.targetAgentId;
    pushToast({
      id: `agents-delegated-${Date.now()}`,
      message: t('agentsDelegatedToast', { agent: targetName }),
      tone: 'success',
    });
    setActiveTab('chat');
  };

  const handleStopManagerSession = async (sessionId: string) => {
    try {
      await acpSessionStop(sessionId);
      setDiscoveredActiveSession((prev) => (prev?.sessionId === sessionId ? null : prev));
      setThreadAcpSession((prev) => (prev?.sessionId === sessionId ? null : prev));
      setAcpToolOpenOverrides({});
      pushToast({
        id: `acp-stop-${Date.now()}`,
        message: t('acpSessionStoppedToast'),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({
        id: `acp-stop-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  // A thread with nothing said in it yet that the composer's choices make into another one.
  const willReplaceEmptyThread = Boolean(
    activeThread &&
      activeThread.messages.length === 0 &&
      (composerModeOverride !== null ||
        (activeComposerMode !== 'notes' && envMode === 'scratch')),
  );

  const submitComposerMessage = async (deliveryMode: 'send' | 'queue' | 'steer' = 'send') => {
    const trimmed = draft.trim();
    if (!trimmed) return;
    if (trimmed.startsWith('/delegate') && activeThread) {
      const task = trimmed.slice('/delegate'.length).trim();
      setDraft('');
      openDelegate(activeThread, task);
      return;
    }
    if (isActiveThreadBusy && !linkedThreadAcpSessionId) {
      return;
    }
    const effectiveDelivery: 'send' | 'queue' | 'steer' =
      isActiveThreadBusy && linkedThreadAcpSessionId
        ? deliveryMode === 'steer'
          ? 'steer'
          : 'queue'
        : deliveryMode;
    const submittedText = draft;
    const resolvedMode: AgentThread['mode'] = activeComposerMode === 'notes' ? 'notes' : 'build';
    const resolvedEnvMode: 'local' | 'worktree' | 'scratch' | 'notes' =
      activeComposerMode === 'notes' ? 'notes' : envMode;
    const finalMode = activeThread
      ? composerModeOverride
        ? resolvedMode
        : activeThread.mode
      : resolvedMode;
    const fallbackProject =
      finalMode === 'notes'
        ? (activeProjectFilter ?? t('agentsUnifiedSectionNotes'))
        : resolvedEnvMode === 'scratch'
          ? 'scratch'
          : (activeSidebarProject?.name ?? activeProjectFilter ?? t('agentsUnifiedSectionNotes'));
    const finalProject =
      activeThread && !willReplaceEmptyThread ? activeThread.project : fallbackProject;
    const finalNotesAccess = finalMode === 'notes' ? true : effectiveNotesAccess;
    const finalEnvMode: 'local' | 'worktree' | 'scratch' | 'notes' =
      finalMode === 'notes' ? 'notes' : resolvedEnvMode;
    const pendingDraftPresetId = !activeThread ? draftPresetId : undefined;
    const pendingDraftSwitchedTools =
      !activeThread && Object.keys(draftSwitchedTools).length > 0
        ? { ...draftSwitchedTools }
        : undefined;
    const deliver: PromptToSend['deliver'] = async (sent, isBehind) => {
      const delivery = isBehind && effectiveDelivery !== 'steer' ? 'queue' : effectiveDelivery;
      const origOnThread = sent.onThread;
      await sendAgentMessage({
        ...sent,
        onThread: (newThreadId, isTaken) => {
          origOnThread?.(newThreadId, isTaken);
          if (pendingDraftPresetId || pendingDraftSwitchedTools) {
            setDraftPresetId(undefined);
            setDraftSwitchedTools({});
            void recordAgentTurn({
              threadId: newThreadId,
              ...(pendingDraftPresetId ? { presetId: pendingDraftPresetId } : {}),
              ...(pendingDraftSwitchedTools ? { switchedTools: pendingDraftSwitchedTools } : {}),
            });
          }
        },
        threadId: activeThread?.id,
        message: submittedText,
        project: finalProject,
        ...(currentModel ? { model: currentModel } : {}),
        mode: finalMode,
        ...(effectiveAgentId ? { agentId: effectiveAgentId } : {}),
        notesAccess: finalNotesAccess,
        envMode: finalEnvMode,
        ...(finalMode !== 'notes' &&
        finalEnvMode === 'worktree' &&
        !activeThreadWorktreePath &&
        baseBranch
          ? { baseBranch }
          : {}),
        ...(targetDeviceId ? { targetDeviceId } : {}),
        ...(delivery !== 'send' ? { deliveryMode: delivery } : {}),
      });
      if (delivery === 'steer') {
        pushToast({
          id: `acp-steered-${Date.now()}`,
          message: t('agentsSteeredToast', { agent: currentModelDisplay || 'ACP' }),
          tone: 'success',
        });
      }
      if (
        activeThreadIdForAcp &&
        (delivery !== 'send' ||
          (linkedThreadAcpSessionId && !useAppStore.getState().activeAiStream))
      ) {
        void refreshLinkedThreadAcpSession(activeThreadIdForAcp, {
          project: activeThreadProjectForAcp,
          mode: activeThreadModeForAcp,
          model: activeThreadModelForAcp,
        });
      }
    };
    await sendPrompt({
      place: composerPlace,
      text: submittedText,
      name: activeThread?.title ?? '',
      project: finalProject,
      deliver,
    });
  };

  const handleSend = async (event: FormEvent) => {
    event.preventDefault();
    await submitComposerMessage(isActiveThreadBusy && linkedThreadAcpSessionId ? 'queue' : 'send');
  };

  /** A new thread with nothing said in it, which takes what stands in the start field. */
  const startThread = async (
    kind: NewThreadKind,
    params: Parameters<typeof sendAgentMessage>[0],
  ) => {
    const store = useAppStore.getState();
    const currentVaultPath = store.vaultPath;
    const currentProjectFilter = store.activeProjectFilter;
    const targetProject = params.project ?? '';
    const key = newThreadStartKey(currentVaultPath, kind, targetProject);
    const inFlight = pendingThreadStartsRef.current.get(key);
    if (inFlight) {
      const createdId = await inFlight;
      const latest = useAppStore.getState();
      if (
        createdId &&
        latest.vaultPath === currentVaultPath &&
        latest.activeThreadId !== createdId &&
        latest.agentThreads.some((th) => th.id === createdId)
      ) {
        selectAgentThread(createdId);
      }
      return;
    }

    const reusable = findReusableEmptyThread({
      threads: store.agentThreads,
      activeThreadId: store.activeThreadId ?? activeThread?.id ?? null,
      kind,
      project: targetProject,
      isThreadBusy: (threadId) => {
        if (store.activeAiStream?.threadId === threadId) return true;
        if (
          threadAcpSession?.threadId === threadId &&
          (threadAcpSession.status === 'working' ||
            threadAcpSession.status === 'starting' ||
            threadAcpSession.status === 'waiting_approval' ||
            threadAcpSession.pendingApprovals.length > 0)
        ) {
          return true;
        }
        return isPromptOnItsWay({ of: 'thread', vaultPath: currentVaultPath, threadId });
      },
      hasUnsentDraft: (threadId) => {
        const draft = getPromptDraft({ of: 'thread', vaultPath: currentVaultPath, threadId });
        return draft.text.trim().length > 0 || draft.pictures.length > 0;
      },
    });

    if (reusable) {
      if (store.activeThreadId !== reusable.id) {
        selectAgentThread(reusable.id);
      }
      if (!activeThread) {
        takeStartFieldAlong(currentVaultPath, targetProject, currentProjectFilter ?? '')(
          reusable.id,
        );
      }
      return;
    }

    let createdThreadId: string | null = null;
    const takeStart = takeStartFieldAlong(
      currentVaultPath,
      targetProject,
      currentProjectFilter ?? '',
    );
    const startPromise: Promise<string | null> = Promise.resolve(
      sendAgentMessage({
        ...params,
        onThread: (threadId) => {
          createdThreadId = threadId;
          takeStart(threadId);
        },
      }),
    )
      .then(() => createdThreadId)
      .finally(() => {
        if (pendingThreadStartsRef.current.get(key) === startPromise) {
          pendingThreadStartsRef.current.delete(key);
        }
      });
    pendingThreadStartsRef.current.set(key, startPromise);
    await startPromise;
  };

  const startNewThread = async () => {
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    setDraftNotesAccess(true);
    setComposerModeOverride('notes');
    const currentProjectFilter = useAppStore.getState().activeProjectFilter;
    await startThread('notes', {
      message: '',
      project: currentProjectFilter ?? t('agentsUnifiedSectionNotes'),
      ...(newThreadModel ? { model: newThreadModel } : {}),
      ...(newThreadAgentId ? { agentId: newThreadAgentId } : {}),
      mode: 'notes',
      notesAccess: true,
      envMode: 'notes',
    });
    setScope('notes');
    setActiveTab('chat');
    setComposerFocusRequest((n) => n + 1);
  };

  const startNewScratchThread = async () => {
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    setEnvMode('scratch');
    setDraftNotesAccess(false);
    setComposerModeOverride('t3code');
    await startThread('scratch', {
      message: '',
      project: 'scratch',
      ...(newThreadModel ? { model: newThreadModel } : {}),
      ...(newThreadAgentId ? { agentId: newThreadAgentId } : {}),
      mode: 'build',
      notesAccess: false,
      envMode: 'scratch',
    });
    setScope('projects');
    setActiveTab('chat');
    setComposerFocusRequest((n) => n + 1);
  };

  // Wave 12B secret drop handlers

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
        message: tp('acpSecretDiscardedToast', res.discardedCount),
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
        message: tp('acpSecretDiscardedToast', res.discardedCount),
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

  // ---- Wave 13B / T3 Code: unified sidebar, search filter, project folders and approval shortcuts ----
  const normalizedThreadSearch = threadSearch.trim().toLowerCase();
  const matchesThreadSearch = (th: AgentThread) => {
    if (!normalizedThreadSearch) return true;
    return (
      th.title.toLowerCase().includes(normalizedThreadSearch) ||
      th.project.toLowerCase().includes(normalizedThreadSearch) ||
      (th.branch ?? '').toLowerCase().includes(normalizedThreadSearch)
    );
  };
  const matchesRemoteChatSearch = (host: RemoteHostStateDto, chat: RemoteThreadSummaryDto) => {
    if (!normalizedThreadSearch) return true;
    return (
      chat.name.toLowerCase().includes(normalizedThreadSearch) ||
      (chat.project ?? '').toLowerCase().includes(normalizedThreadSearch) ||
      (chat.branch ?? '').toLowerCase().includes(normalizedThreadSearch) ||
      host.name.toLowerCase().includes(normalizedThreadSearch)
    );
  };
  const allNoteThreads = filteredThreads.filter((th) => isNotesThread(th));
  const allScratchThreads = filteredThreads.filter((th) => isScratchThread(th));
  const allProjectThreads = filteredThreads.filter(
    (th) => !isNotesThread(th) && !isScratchThread(th),
  );
  const noteThreads = allNoteThreads.filter(matchesThreadSearch);
  const scratchThreads = allScratchThreads.filter(matchesThreadSearch);
  const projectThreads = allProjectThreads.filter(matchesThreadSearch);

  const sidebarProjects: SidebarProject[] = nativeTauri
    ? codeWs.projects.map((project) => ({
        id: project.id,
        name: project.name,
        branch: project.currentBranch,
        path: project.rootPath,
        dirtyCount: project.dirtyCount,
        worktreeCount:
          project.id === codeWs.activeProjectId && codeWs.gitStatus.isGitRepo
            ? codeWs.gitStatus.worktrees.length
            : null,
      }))
    : legacyProjects.map((project) => ({
        id: project.id,
        name: project.name,
        branch: project.branch,
        path: project.path,
        dirtyCount: project.dirtyCount,
        worktreeCount: project.worktreeCount,
      }));
  const activeSidebarProjectId = nativeTauri
    ? codeWs.activeProjectId
    : (legacyActiveProjectId ?? sidebarProjects[0]?.id ?? '');
  const activeSidebarProject =
    sidebarProjects.find((project) => project.id === activeSidebarProjectId) ?? null;
  const worktrees = nativeTauri && codeWs.gitStatus.isGitRepo ? codeWs.gitStatus.worktrees : [];
  const currentWorktreePath = codeWs.activeProject?.rootPath ?? '';

  const tailscalePeers = devicesState.tailscale.peers ?? [];
  const remoteHostMap = new Map(remoteHosts.map((h) => [h.deviceId, h]));
  const storeDeviceIds = new Set(devices.map((d) => d.id));
  const sidebarDevices: SidebarDevice[] = [
    ...devices.map((dev) => {
      const rh = remoteHostMap.get(dev.id);
      const running = rh
        ? rh.chats.filter((c) => c.state === 'running' || c.state === 'queued').length
        : dev.runningCount;
      const waiting = rh
        ? rh.chats.filter((c) => c.state === 'asking').length
        : dev.waitingCount;
      return {
        id: dev.id,
        name: dev.name,
        icon: (dev.kind === 'phone' ? 'smartphone' : dev.kind === 'desktop' ? 'monitor' : 'laptop') as SidebarDevice['icon'],
        online: rh ? rh.online : dev.online,
        detail:
          running > 0 || waiting > 0
            ? t('agentsUnifiedDeviceActivity', { running, waiting })
            : '',
      };
    }),
    ...devicesState.devices
      .filter((dev) => !storeDeviceIds.has(dev.id))
      .map((dev) => {
        const rh = remoteHostMap.get(dev.id);
        const peer = tailscalePeers.find(
          (candidate) =>
            candidate.hostName === dev.host || candidate.dnsName.replace(/\.$/, '') === dev.host,
        );
        const running = rh
          ? rh.chats.filter((c) => c.state === 'running' || c.state === 'queued').length
          : 0;
        const waiting = rh
          ? rh.chats.filter((c) => c.state === 'asking').length
          : 0;
        return {
          id: dev.id,
          name: dev.name,
          icon: 'server' as SidebarDevice['icon'],
          online: rh ? rh.online : peer ? peer.online : false,
          detail:
            running > 0 || waiting > 0
              ? t('agentsUnifiedDeviceActivity', { running, waiting })
              : dev.host,
        };
      }),
    // Devices that publish their threads through a paired computer or through this one (a
    // phone, the browser): each listed with how its host reaches it.
    ...remoteHosts
      .filter((rh) => Boolean(rh.viaDeviceId) && !storeDeviceIds.has(rh.deviceId))
      .map((rh) => {
        const running = rh.chats.filter(
          (c) => c.state === 'running' || c.state === 'queued',
        ).length;
        const waiting = rh.chats.filter((c) => c.state === 'asking').length;
        const connection: 'online' | 'asleep' | 'offline' =
          rh.connection === 'online' || rh.connection === 'asleep' ? rh.connection : 'offline';
        const via =
          rh.viaDeviceId === 'self'
            ? t('agentsPublishedViaThis')
            : t('agentsPublishedVia', { host: rh.viaName || rh.host });
        const lastSeen = connection === 'online' ? '' : formatLastSeen(rh.lastSeen, language);
        const note = lastSeen ? `${via} · ${t('agentsPublishedLastSeen', { time: lastSeen })}` : via;
        return {
          id: rh.deviceId,
          name: rh.name,
          icon: (rh.kind === 'computer'
            ? 'laptop'
            : rh.kind === 'browser'
              ? 'globe'
              : 'smartphone') as SidebarDevice['icon'],
          online: connection === 'online',
          detail:
            running > 0 || waiting > 0
              ? t('agentsUnifiedDeviceActivity', { running, waiting })
              : note,
          published: { connection, note },
        };
      }),
  ];
  const deviceStatusLabel = (dev: SidebarDevice) =>
    dev.online
      ? t('agentsDeviceOnline')
      : dev.published?.connection === 'asleep'
        ? t('agentsDeviceAsleep')
        : t('agentsDeviceOffline');
  const publishLinks = new Map<string, DevicePublishLinkDto>(
    publishStatus.enabled ? publishStatus.links.map((link) => [link.deviceId, link]) : [],
  );
  const targetDevice = sidebarDevices.find((dev) => dev.id === targetDeviceId) ?? null;

  // The project whose files "@" offers in the composer: the folder the message will go to
  // (`submitComposerMessage`). None in the notes, in a scratch folder and on another device.
  const mentionProjectId = (() => {
    if (!nativeTauri || activeComposerMode === 'notes') return '';
    if (targetDeviceId || activeThread?.targetDeviceId) return '';
    if (!activeThread || willReplaceEmptyThread) {
      return envMode === 'scratch' ? '' : codeWs.activeProjectId;
    }
    if (isScratchThread(activeThread)) return '';
    const own = codeWs.projects.find((project) =>
      activeThreadWorktreePath
        ? project.rootPath === activeThreadWorktreePath
        : project.name === activeThread.project,
    );
    return own?.id ?? '';
  })();
  const fileMentions = useFileMentions({
    projectId: mentionProjectId,
    fieldRef: composerTextareaRef,
    draft,
    setDraft,
  });

  const remoteProjectsList = remoteHosts.flatMap((host) =>
    host.online
      ? host.projects.map((proj) => ({
          host,
          project: proj,
        }))
      : [],
  );

  const remoteAgents: RemoteAcpAgentEntry[] = remoteHosts.flatMap((host) =>
    host.online
      ? host.agents.map((agent) => ({
          id: `${host.deviceId}:${agent.id}`,
          agentId: agent.id,
          name: agent.name || agent.id,
          deviceId: host.deviceId,
          deviceName: host.name,
        }))
      : [],
  );

  const remoteActiveCount = remoteHosts.reduce(
    (sum, h) =>
      sum +
      h.chats.filter((c) => c.state === 'running' || c.state === 'queued' || c.state === 'asking')
        .length,
    0,
  );

  const activeRemoteHost = activeRemoteThread
    ? (remoteHostMap.get(activeRemoteThread.deviceId) ?? null)
    : null;
  const newRemoteHost = newRemoteDraft ? (remoteHostMap.get(newRemoteDraft.deviceId) ?? null) : null;

  const openRemoteThread = (deviceId: string, path: string) => {
    setOpenedRemoteSummary(
      remoteHostMap.get(deviceId)?.chats.find((c) => c.path === path) ?? null,
    );
    setActiveRemoteThread({ deviceId, path });
    setNewRemoteDraft(null);
    setActiveTab('chat');
    setMobileThreadsOpen(false);
  };

  // A published device takes a new thread only when it lets this device start one and its host
  // still reaches it; a computer's own app as before.
  const canStartOn = (host: RemoteHostStateDto) =>
    !host.viaDeviceId || (host.canStart !== false && host.connection !== 'offline');

  const openNewRemoteThread = (deviceId: string, project?: string) => {
    setNewRemoteDraft({ deviceId, ...(project ? { project } : {}) });
    setActiveRemoteThread(null);
    setActiveTab('chat');
    setMobileThreadsOpen(false);
  };

  const breadcrumbScope: AgentsScope = activeThread
    ? isNotesThread(activeThread)
      ? 'notes'
      : 'projects'
    : scope;
  const breadcrumbProject =
    breadcrumbScope === 'projects'
      ? activeThread && isScratchThread(activeThread)
        ? t('agentsEnvScratch')
        : (activeThread?.project ?? activeSidebarProject?.name ?? null)
      : null;
  const breadcrumbBranch =
    breadcrumbScope === 'projects'
      ? linkedThreadAcpSession?.branch ||
        activeThread?.branch ||
        (activeSidebarProject && activeSidebarProject.name === breadcrumbProject
          ? activeSidebarProject.branch
          : '')
      : '';

  const modelOptions = buildModelOptions({
    acpAgents,
    remoteAgents,
  });

  const threadChangedFiles = activeThread
    ? [...new Set(activeThread.messages.flatMap((msg) => msg.changedFiles ?? []))]
    : [];
  const nativeDiffReady = nativeTauri && codeWs.activeProject !== null;
  const changedCount = nativeDiffReady
    ? codeWs.totalDirty
    : (activeThread?.changedFilesCount ?? threadChangedFiles.length);

  // DESIGN.md:733-757 — Auto-open the right Changes dock after a turn ends when files changed,
  // unless the user manually toggled the panel for this thread or we are on compact phone width.
  useEffect(() => {
    if (!autoOpenDiffAfterTurnRef.current) return;
    if (compact || userToggledDiffRef.current) {
      autoOpenDiffAfterTurnRef.current = false;
      return;
    }
    if (changedCount > 0) {
      autoOpenDiffAfterTurnRef.current = false;
      if (!diffOpen) {
        skipNextDiffOpenRefreshRef.current = true;
        setRightDockTab('changes');
        setDiffOpen(true);
      }
    }
  }, [changedCount, compact, diffOpen]);

  const syncCodeProjectForThread = (thread: AgentThread) => {
    if (nativeTauri) {
      const wtPath = thread.worktreePath?.trim();
      if (wtPath) {
        if (codeWs.activeProject?.rootPath !== wtPath) {
          lastSyncedWorktreeRef.current = wtPath;
          void codeWs.activateWorktree(wtPath, { silent: true });
        }
        return;
      }
      const match = codeWs.projects.find((project) => project.name === thread.project);
      if (match && match.id !== codeWs.activeProjectId) codeWs.setActiveProjectId(match.id);
    } else {
      const match = legacyProjects.find((project) => project.name === thread.project);
      if (match) setLegacyActiveProjectId(match.id);
    }
  };

  const handleSelectThread = (thread: AgentThread) => {
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    selectAgentThread(thread.id);
    setActiveTab('chat');
    setSelectedModel(null);
    const nextScope: AgentsScope = isNotesThread(thread) ? 'notes' : 'projects';
    setScope(nextScope);
    if (nextScope === 'projects') syncCodeProjectForThread(thread);
  };

  const handleSelectThreadPath = (threadPath: string) => {
    const normalized = threadPath.replace(/\\/g, '/').replace(/\.md$/i, '');
    const stem = normalized.split('/').pop() ?? normalized;
    const matched = threads.find(
      (th) => th.id === threadPath || th.id === normalized || th.id === stem || th.title === stem,
    );
    if (matched) {
      handleSelectThread(matched);
    }
  };

  const handleSelectProject = (projectId: string) => {
    if (nativeTauri) {
      codeWs.setActiveProjectId(projectId);
    } else {
      setLegacyActiveProjectId(projectId);
    }
  };

  const handleOpenProject = (projectId: string) => {
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    handleSelectProject(projectId);
    setCollapsedProjects((prev) => ({ ...prev, [projectId]: false }));
    setScope('projects');
    setActiveTab('chat');
    const targetProject = sidebarProjects.find((project) => project.id === projectId);
    if (targetProject) {
      const latestProjectThread = allProjectThreads.find(
        (th) => th.project === targetProject.name,
      );
      if (latestProjectThread && latestProjectThread.id !== activeThread?.id) {
        selectAgentThread(latestProjectThread.id);
      }
    }
    if (!compact) {
      openDiffDock('changes');
    }
  };

  const startNewProjectThread = async (projectNameOverride?: string) => {
    const activeThreadProjectName =
      activeThread && !isNotesThread(activeThread) && !isScratchThread(activeThread)
        ? activeThread.project
        : undefined;
    const chosenProject =
      projectNameOverride ??
      activeThreadProjectName ??
      activeSidebarProject?.name ??
      activeProjectFilter ??
      null;
    // The desktop app with no project to continue in: a thread would land under a pseudo-project
    // "Notes" while Changes and Terminal say "Select a project…". Add the project first (the
    // sidebar's Add project flow); the thread follows from the project's own "+".
    if (chosenProject === null && nativeTauri) {
      await codeWs.handlePickFolder();
      return;
    }
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    const nextEnvMode = envMode === 'scratch' ? 'local' : envMode;
    setEnvMode(nextEnvMode);
    setDraftNotesAccess(false);
    setComposerModeOverride('t3code');
    await startThread('project', {
      message: '',
      project: chosenProject ?? t('agentsUnifiedSectionNotes'),
      ...(newThreadModel ? { model: newThreadModel } : {}),
      ...(newThreadAgentId ? { agentId: newThreadAgentId } : {}),
      mode: 'build',
      notesAccess: false,
      envMode: nextEnvMode,
    });
    setScope('projects');
    setActiveTab('chat');
    setComposerFocusRequest((n) => n + 1);
  };

  const handleModelOptionChange = (option: ModelOption) => {
    setSelectedModel({
      label: option.label,
      modelId: option.modelId,
      agentId: option.agentId,
      deviceId: option.deviceId,
    });
    if (option.agentId) {
      setSelectedAgentId(option.agentId);
    } else if (option.provider === 'acp') {
      const matched = acpAgents.find(
        (agent) => agent.name.toLowerCase() === option.label.toLowerCase(),
      );
      if (matched) {
        setSelectedAgentId(matched.id);
      }
    }
    if (option.deviceId) {
      setTargetDeviceId(option.deviceId);
    } else {
      setTargetDeviceId(null);
    }
    if (acpSetupNotice) {
      clearAcpSetupNotice();
    }
  };

  const toggleProjectFolder = (projectId: string) => {
    setCollapsedProjects((prev) => ({ ...prev, [projectId]: !prev[projectId] }));
  };

  const commitHeaderRename = () => {
    if (!activeThread) {
      setHeaderRenaming(false);
      return;
    }
    const next = headerRenameDraft.trim();
    setHeaderRenaming(false);
    if (next && next !== activeThread.title) {
      void renameAgentThread(activeThread.id, next);
    }
  };

  const openAgentsTab = (tab: AgentsPanelTab) => {
    setActiveTab(tab);
  };

  const pendingThreadApproval =
    activeTab === 'chat' && activeThread
      ? (activeThread.messages.find((msg) => msg.approval && !msg.approval.resolved)?.approval ?? null)
      : null;
  const pendingLinkedAcpApproval =
    activeTab === 'chat' && !acpResolvingPermId && linkedThreadAcpSession
      ? (linkedThreadAcpSession.pendingApprovals[0] ?? null)
      : null;

  const decideThreadApproval = (approvalId: string, decision: ApprovalDecision) => {
    if (!activeThread) return;
    void sendAgentMessage({
      threadId: activeThread.id,
      approvalDecision: { approvalId, decision },
    });
  };

  const decideAcpApprovalWith = (
    approval: AcpApprovalRequestDto,
    decision: ApprovalDecision,
    respond: (requestId: string, approved: boolean, optionId?: string) => Promise<void>,
  ) => {
    if (decision === 'reject') {
      void respond(approval.requestId, false);
      return;
    }
    if (decision === 'always') {
      const always = approval.options.find((opt) => /always/i.test(opt.kind) || /always/i.test(opt.id));
      if (always) {
        void respond(approval.requestId, true, always.id);
        return;
      }
    }
    void respond(approval.requestId, true);
  };

  const decideLinkedAcpApproval = (
    sessionId: string,
    approval: AcpApprovalRequestDto,
    decision: ApprovalDecision,
  ) => {
    decideAcpApprovalWith(approval, decision, (reqId, approved, optionId) =>
      handleRespondThreadAcpPermission(sessionId, reqId, approved, optionId),
    );
  };

  const pendingLinkedAcpHasAlways = Boolean(
    pendingLinkedAcpApproval?.options.some(
      (opt) => /always/i.test(opt.kind) || /always/i.test(opt.id),
    ),
  );

  useApprovalKeyShortcuts(
    pendingThreadApproval
      ? (key: ApprovalShortcutKey) => decideThreadApproval(pendingThreadApproval.id, decisionForShortcut(key))
      : pendingLinkedAcpApproval && linkedThreadAcpSession
        ? (key: ApprovalShortcutKey) => {
            if (!pendingLinkedAcpHasAlways && key === '3') return;
            const decision: ApprovalDecision = pendingLinkedAcpHasAlways
              ? decisionForShortcut(key)
              : key === '1'
                ? 'once'
                : 'reject';
            decideLinkedAcpApproval(
              linkedThreadAcpSession.sessionId,
              pendingLinkedAcpApproval,
              decision,
            );
          }
        : null,
  );

  const renderAcpApprovalCard = (
    approval: AcpApprovalRequestDto,
    onRespond: (requestId: string, approved: boolean, optionId?: string) => void,
    onDecide: (approvalItem: AcpApprovalRequestDto, decision: ApprovalDecision) => void,
  ) => {
    const parsedDetails = approval.details ? parseAcpApprovalDetails(approval.details) : null;
    const hasAlwaysOption = approval.options.some(
      (opt) => /always/i.test(opt.kind) || /always/i.test(opt.id),
    );
    const invisibleSummary = detectInvisibleCharsInMany([
      approval.title,
      approval.details,
      approval.plan,
      ...approval.diffs.flatMap((diff) => [diff.path, diff.oldText, diff.newText]),
    ]);
    const invisibleCodes = formatInvisibleCodeList(invisibleSummary);
    return (
      <div
        key={approval.requestId}
        className="agent-approval agents-unified-approval t3-approval-card"
        data-testid="acp-approval-card"
        data-has-invisible={invisibleSummary.total > 0 ? 'true' : undefined}
      >
        <div className="agents-unified-approval__title">
          <span className="t3-approval-card__badge" aria-hidden="true">
            <BrulionIcon name="shield-check" size={14} />
          </span>
          <span className="t3-approval-card__heading">
            {t('acpApprovalCardTitle')}: {renderApprovalTextWithInvisibleMarkers(approval.title)}
          </span>
          {approval.kind ? <Chip kind="neutral">{approval.kind}</Chip> : null}
        </div>
        {invisibleSummary.total > 0 ? (
          <div
            className={`invisible-char-banner invisible-char-banner--${invisibleSummary.hasBidi ? 'bidi' : 'zero-width'}`}
            role="alert"
            data-testid="acp-approval-invisible-warning"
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
        {parsedDetails ? (
          parsedDetails.kind === 'plain' ? (
            <code className="agent-approval__cmd">
              {renderApprovalTextWithInvisibleMarkers(parsedDetails.raw)}
            </code>
          ) : (
            <div className="acp-approval-details" data-testid="acp-approval-details">
              {parsedDetails.description ? (
                <p
                  className="acp-approval-details__desc"
                  data-testid="acp-approval-description"
                >
                  {renderApprovalTextWithInvisibleMarkers(parsedDetails.description)}
                </p>
              ) : null}
              {parsedDetails.path ? (
                <code
                  className="agent-approval__cmd"
                  data-testid="acp-approval-path"
                >
                  {renderApprovalTextWithInvisibleMarkers(parsedDetails.path)}
                </code>
              ) : null}
              {parsedDetails.command ? (
                <code
                  className="agent-approval__cmd"
                  data-testid="acp-approval-command"
                >
                  {renderApprovalTextWithInvisibleMarkers(parsedDetails.command)}
                </code>
              ) : null}
              {parsedDetails.argsText ? (
                <pre
                  className="acp-approval-details__args"
                  data-testid="acp-approval-args"
                >
                  {renderApprovalTextWithInvisibleMarkers(parsedDetails.argsText)}
                </pre>
              ) : null}
              {parsedDetails.prettyJson ? (
                <details
                  className="acp-approval-raw"
                  data-testid="acp-approval-raw-json"
                >
                  <summary className="acp-approval-raw__summary">
                    {t('acpApprovalRawJson')}
                  </summary>
                  <pre className="acp-approval-raw__pre">
                    {renderApprovalTextWithInvisibleMarkers(parsedDetails.prettyJson)}
                  </pre>
                </details>
              ) : null}
            </div>
          )
        ) : null}
        {approval.plan ? (
          <div className="acp-approval-plan" data-testid="acp-approval-plan">
            <AgentMarkdown
              text={approval.plan}
              onOpenFile={handleOpenAgentFile}
              canOpenFileLink={canOpenProjectFileLink}
              onOpenFileLink={handleOpenProjectFileLink}
            />
          </div>
        ) : null}
        {approval.diffs.length > 0 ? (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {approval.diffs.map((diff) => {
              const diffLines = computeSimpleDiff(diff.oldText, diff.newText);
              return (
                <div key={diff.path} data-testid="acp-approval-diff">
                  <code className="agent-approval__cmd">
                    {renderApprovalTextWithInvisibleMarkers(diff.path)}
                  </code>
                  {diffLines.length > 0 ? (
                    // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
                    <pre className="chat-diff" role="group" tabIndex={0}>
                      {diffLines.slice(0, 40).map((line, lIdx) => (
                        <div
                          key={`${diff.path}-l-${lIdx}`}
                          className="chat-diff__line"
                          data-kind={line.kind}
                          data-sign={line.sign}
                        >
                          <span>{renderApprovalTextWithInvisibleMarkers(line.text)}</span>
                        </div>
                      ))}
                    </pre>
                  ) : null}
                </div>
              );
            })}
          </div>
        ) : null}
        <div className="agent-approval__actions t3-approval-card__actions">
          <Button
            type="button"
            variant="primary"
            size="sm"
            className="agents-unified-approval__btn t3-approval-btn t3-approval-btn--primary"
            loading={acpResolvingPermId === approval.requestId}
            data-testid="acp-approval-approve-btn"
            onClick={() => onRespond(approval.requestId, true)}
          >
            {t('acpApprovalApproveBtn')} <Kbd>1</Kbd>
          </Button>
          {hasAlwaysOption ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              className="agents-unified-approval__btn t3-approval-btn t3-approval-btn--secondary"
              loading={acpResolvingPermId === approval.requestId}
              data-testid="acp-approval-always-btn"
              onClick={() => onDecide(approval, 'always')}
            >
              {t('agentsAlwaysAllow')} <Kbd>2</Kbd>
            </Button>
          ) : null}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="agents-unified-approval__btn t3-approval-btn t3-approval-btn--danger"
            loading={acpResolvingPermId === approval.requestId}
            data-testid="acp-approval-reject-btn"
            onClick={() => onRespond(approval.requestId, false)}
          >
            {t('acpApprovalRejectBtn')} <Kbd>{hasAlwaysOption ? '3' : '2'}</Kbd>
          </Button>
        </div>
        <div className="agents-unified-approval__hint voice-meta">
          {t(
            hasAlwaysOption
              ? 'agentsUnifiedApprovalKeysHint'
              : 'agentsUnifiedApprovalKeysTwoHint',
          )}
        </div>
      </div>
    );
  };

  const formatProjectLabel = (project: string) =>
    // 'Notatki' / 'Notizen' are legacy localized default project names stored on older note threads.
    project === 'notes' || project === 'Notatki' || project === 'Notizen'
      ? t('agentsUnifiedSectionNotes')
      : project.toLowerCase() === 'scratch'
        ? t('agentsEnvScratch')
        : project;

  // A device's row in the Devices list (`prefix`: the sidebar's or the phone sheet's test ids).
  // A computer is chosen with it as the place its agents run; a device that publishes through a
  // computer runs none of that computer's agents, so its row is not a choice: it is listed with
  // how it is reached, its threads under it.
  const renderDeviceRow = (dev: SidebarDevice, prefix: string, onSelect: () => void) => {
    const selected = dev.id === targetDeviceId;
    const content = (
      <>
        <BrulionIcon name={dev.icon} size={14} />
        <span className="agents-unified-device-row__name">{dev.name}</span>
        <span className="agents-unified-device-row__status">
          <span
            className={`status-dot ${dev.online ? '' : 'status-dot--offline'}`.trim()}
            aria-hidden="true"
          />
          <span>{deviceStatusLabel(dev)}</span>
        </span>
      </>
    );
    if (!dev.published) {
      return (
        <button
          type="button"
          className={`agents-unified-device-row ${selected ? 'agents-unified-device-row--active' : ''}`.trim()}
          data-testid={`${prefix}-device-${dev.id}`}
          aria-pressed={selected}
          title={dev.detail || undefined}
          onClick={onSelect}
        >
          {content}
        </button>
      );
    }
    return (
      <>
        <div
          className="agents-unified-device-row"
          style={{ cursor: 'default' }}
          data-testid={`${prefix}-device-${dev.id}`}
          title={dev.detail || undefined}
        >
          {content}
        </div>
        <p className="agents-unified-empty" data-testid={`${prefix}-published-via-${dev.id}`}>
          {dev.published.note}
        </p>
      </>
    );
  };

  const renderRemoteThreadRow = (
    host: RemoteHostStateDto,
    chat: RemoteThreadSummaryDto,
    idx: number,
  ) => {
    const active =
      activeRemoteThread?.deviceId === host.deviceId && activeRemoteThread?.path === chat.path;
    const isRunning = chat.state === 'running' || chat.state === 'queued';
    const isAsking = chat.state === 'asking';
    const isFailed = chat.state === 'failed';
    return (
      <button
        key={`${host.deviceId}:${chat.path}`}
        type="button"
        className={`agents-thread-row agents-remote-thread-row ${active ? 'agents-thread-row--active' : ''}`.trim()}
        data-testid={`agents-remote-thread-${host.deviceId}-${idx}`}
        aria-current={active ? 'true' : undefined}
        onClick={() => openRemoteThread(host.deviceId, chat.path)}
      >
        <div className="agents-unified-thread__top">
          <span className="agents-unified-thread__title">
            {isRunning ? (
              <Spinner size={11} />
            ) : (
              <BrulionIcon
                name={chat.project ? 'terminal' : 'sparkles'}
                size={12}
                className="agents-unified-thread__icon"
              />
            )}
            <span>{chat.name}</span>
          </span>
        </div>
        <div className="agents-unified-thread__meta">
          <span>{chat.project || t('agentsUnifiedSectionNotes')}</span>
          {chat.branch ? (
            <span className="agents-unified-thread__branch voice-meta">
              <BrulionIcon name="git-branch" size={11} />
              {chat.branch}
            </span>
          ) : null}
          {isAsking ? <Chip kind="agent">{t('agentsRemoteStateAsking')}</Chip> : null}
          {isFailed ? <Chip kind="overdue">{t('agentsRemoteStateFailed')}</Chip> : null}
        </div>
      </button>
    );
  };

  const renderThreadRow = (thread: AgentThread, isChild = false) => {
    const active = !activeRemoteThread && !newRemoteDraft && thread.id === activeThread?.id;
    const isRenaming = renamingThreadId === thread.id;
    const isConfirmingDelete = confirmDeleteThreadId === thread.id;
    const parentTitle = thread.parentThreadId
      ? threads.find((th) => th.id === thread.parentThreadId)?.title ||
        thread.branchLabel ||
        thread.parentThreadId
      : null;
    const showNotesMcpBadge = !isNotesThread(thread) && thread.notesAccess === true;
    const showWaitingChip = thread.state === 'waiting';
    const threadAgentBadge =
      (thread.acpAgentId &&
        (acpAgents.find((a) => a.id === thread.acpAgentId)?.name || thread.acpAgentId)) ||
      (thread.model && thread.model !== NO_MODEL_PLACEHOLDER ? thread.model : '');
    const showSubBadges = Boolean(
      showWaitingChip || parentTitle || showNotesMcpBadge || thread.branch || threadAgentBadge,
    );

    if (isConfirmingDelete) {
      return (
        <div
          key={thread.id}
          className={`agents-thread-row t3-thread-row ${isChild ? 't3-thread-row--child' : ''}`.trim()}
          data-testid={`agents-thread-row-${thread.id}`}
        >
          <InlineConfirm
            prompt={t('aiChatThreadDeleteConfirm', { name: thread.title })}
            confirmLabel={t('delete')}
            testId="thread-delete-confirm"
            onConfirm={() => {
              setConfirmDeleteThreadId(null);
              void deleteAgentThread(thread.id);
            }}
            onCancel={() => setConfirmDeleteThreadId(null)}
          />
        </div>
      );
    }

    const menuProps = isRenaming ? {} : threadMenu.bind(thread.id);

    return (
      <div
        key={thread.id}
        role="button"
        tabIndex={0}
        {...menuProps}
        className={`agents-thread-row t3-thread-row ${active ? 'agents-thread-row--active' : ''} ${isChild ? 't3-thread-row--child' : ''}`.trim()}
        data-testid={`agents-thread-row-${thread.id}`}
        data-state={thread.state}
        aria-current={active ? 'true' : undefined}
        title={
          parentTitle
            ? `${thread.title} · ${t('aiChatForkedFrom', { parent: parentTitle })}`
            : thread.title
        }
        onClick={() => {
          if (isRenaming) return;
          handleSelectThread(thread);
          setMobileThreadsOpen(false);
        }}
        onKeyDown={(e) => {
          if (isRenaming) return;
          menuProps.onKeyDown?.(e);
          if (e.defaultPrevented) return;
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            handleSelectThread(thread);
            setMobileThreadsOpen(false);
          } else if (e.key === 'F2') {
            e.preventDefault();
            setRenamingThreadId(thread.id);
            setRenameDraft(thread.title);
          } else if (e.key === 'Delete') {
            e.preventDefault();
            setConfirmDeleteThreadId(thread.id);
          }
        }}
      >
        <div className="agents-unified-thread__top t3-thread-row__line">
          {isRenaming ? (
            <input
              type="text"
              className="b-field chat-thread-rename"
              aria-label={t('aiChatThreadRenameAria')}
              data-testid="thread-rename-input"
              value={renameDraft}
              ref={focusAndSelectField}
              onClick={(e) => e.stopPropagation()}
              onChange={(e) => setRenameDraft(e.target.value)}
              onBlur={() => {
                const next = renameDraft.trim();
                setRenamingThreadId(null);
                if (next && next !== thread.title) {
                  void renameAgentThread(thread.id, next);
                }
              }}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === 'Enter') {
                  const next = renameDraft.trim();
                  setRenamingThreadId(null);
                  if (next && next !== thread.title) {
                    void renameAgentThread(thread.id, next);
                  }
                } else if (e.key === 'Escape') {
                  setRenamingThreadId(null);
                }
              }}
            />
          ) : (
            <span
              className="agents-unified-thread__title t3-thread-row__title"
              data-unread={thread.unread || active ? 'true' : 'false'}
            >
              <span className="t3-thread-row__lead" aria-hidden="true">
                {thread.state === 'working' ? (
                  <Spinner size={11} />
                ) : thread.state === 'waiting' ? (
                  <span
                    className="t3-status-dot t3-status-dot--agent"
                    title={t('agentsNeedsApproval')}
                  />
                ) : thread.state === 'failed' ? (
                  <span className="t3-status-dot t3-status-dot--danger" />
                ) : thread.unread && !active ? (
                  <span className="t3-status-dot t3-status-dot--unread" />
                ) : isChild ? (
                  <GitFork size={11} className="t3-thread-row__icon" />
                ) : parentTitle ? (
                  <GitBranch size={12} className="t3-thread-row__icon" />
                ) : (
                  <span className="t3-status-dot t3-status-dot--idle" />
                )}
              </span>
              <span className="t3-thread-row__label">{thread.title}</span>
            </span>
          )}
          <div className="t3-thread-row__trailing">
            <span className="voice-meta agents-unified-thread__ago t3-thread-row__ago">
              {thread.updatedAgo}
            </span>
            <div role="presentation" className="chat-thread-actions t3-thread-row__actions" onClick={(e) => e.stopPropagation()}>
              <button
                type="button"
                className="asm-icon-btn"
                aria-label={t('aiChatThreadRename')}
                data-testid="thread-rename"
                onClick={() => {
                  setRenamingThreadId(thread.id);
                  setRenameDraft(thread.title);
                }}
              >
                <Pencil size={12} />
              </button>
              <button
                type="button"
                className="asm-icon-btn"
                aria-label={t('aiChatThreadDelete')}
                data-testid="thread-delete"
                onClick={() => setConfirmDeleteThreadId(thread.id)}
              >
                <Trash2 size={12} />
              </button>
            </div>
          </div>
        </div>
        {showSubBadges ? (
          <div className="t3-thread-row__sub t3-thread-row__badges">
            {showWaitingChip ? (
              <span
                className="t3-thread-status-chip"
                data-testid={`thread-status-chip-${thread.id}`}
              >
                {t('agentsNeedsApproval')}
              </span>
            ) : null}
            {showNotesMcpBadge ? (
              <span
                className="t3-thread-notes-badge"
                data-testid={`thread-notes-badge-${thread.id}`}
              >
                {t('agentsNotesAccessBadge')}
              </span>
            ) : null}
            {thread.branch ? (
              <span
                className="t3-thread-branch-badge voice-meta"
                title={thread.branch}
              >
                <GitBranch size={10} aria-hidden="true" />
                <span className="t3-thread-branch-badge__text">{thread.branch}</span>
              </span>
            ) : null}
            {threadAgentBadge ? (
              <span className="t3-thread-agent-badge voice-meta">{threadAgentBadge}</span>
            ) : null}
            {parentTitle && !isChild ? (
              <span className="chat-fork-chip" data-testid="thread-fork-chip">
                <GitBranch size={10} aria-hidden="true" />
                <span>{t('aiChatForkedFrom', { parent: parentTitle })}</span>
              </span>
            ) : null}
          </div>
        ) : null}
        <span className="agents-unified-thread__meta sp-sr">
          {formatProjectLabel(thread.project)}
          {thread.branch ? ` · ${thread.branch}` : ''}
          {showNotesMcpBadge ? ` · ${t('agentsNotesAccessBadge')}` : ''}
          {thread.state === 'waiting' ? ` · ${t('agentsNeedsApproval')}` : ''}
        </span>
      </div>
    );
  };

  const renderThreadTree = (list: AgentThread[]) => {
    const byId = new Set(list.map((th) => th.id));
    const childrenByParent = new Map<string, AgentThread[]>();
    for (const th of list) {
      if (th.parentThreadId && byId.has(th.parentThreadId)) {
        const arr = childrenByParent.get(th.parentThreadId);
        if (arr) {
          arr.push(th);
        } else {
          childrenByParent.set(th.parentThreadId, [th]);
        }
      }
    }
    const roots = list.filter((th) => !th.parentThreadId || !byId.has(th.parentThreadId));
    const visited = new Set<string>();
    const nodes: ReturnType<typeof renderThreadRow>[] = [];
    const visit = (th: AgentThread, isChild: boolean) => {
      if (visited.has(th.id)) return;
      visited.add(th.id);
      nodes.push(renderThreadRow(th, isChild));
      const kids = childrenByParent.get(th.id);
      if (kids) {
        for (const kid of kids) {
          visit(kid, true);
        }
      }
    };
    for (const root of roots) {
      visit(root, false);
    }
    for (const th of list) {
      if (!visited.has(th.id)) {
        visit(th, false);
      }
    }
    return nodes;
  };

  const sidebarProjectNames = new Set(sidebarProjects.map((project) => project.name));
  const orphanProjectThreads = projectThreads.filter(
    (th) => !sidebarProjectNames.has(th.project),
  );
  const totalSearchMatches =
    noteThreads.length +
    projectThreads.length +
    scratchThreads.length +
    remoteHosts.reduce(
      (sum, host) =>
        sum + host.chats.filter((chat) => matchesRemoteChatSearch(host, chat)).length,
      0,
    );

  const orderedVisibleThreads: AgentThread[] = [
    ...sidebarProjects.flatMap((project) =>
      projectThreads.filter((th) => th.project === project.name),
    ),
    ...orphanProjectThreads,
    ...scratchThreads,
    ...noteThreads,
  ];

  const renderProjectFolders = (mobilePrefix = false) => {
    const projectMatchesSearch = (project: SidebarProject, children: AgentThread[]) => {
      if (!normalizedThreadSearch) return true;
      return (
        project.name.toLowerCase().includes(normalizedThreadSearch) ||
        project.branch.toLowerCase().includes(normalizedThreadSearch) ||
        children.length > 0
      );
    };
    return (
      <>
        {sidebarProjects.map((project) => {
          const folderThreads = projectThreads.filter((th) => th.project === project.name);
          if (!projectMatchesSearch(project, folderThreads)) return null;
          const collapsed = Boolean(collapsedProjects[project.id]) && !normalizedThreadSearch;
          const activeProjectSelected =
            breadcrumbScope === 'projects' && project.id === activeSidebarProjectId;
          const folderDotState = folderThreads.some((th) => th.state === 'failed')
            ? 'danger'
            : folderThreads.some((th) => th.state === 'waiting')
              ? 'agent'
              : folderThreads.some((th) => th.state === 'working')
                ? 'working'
                : null;
          return (
            <div
              key={project.id}
              className="t3-project-folder"
              data-testid={
                mobilePrefix
                  ? `agents-mobile-project-folder-${project.id}`
                  : `agents-project-folder-${project.id}`
              }
              data-collapsed={collapsed ? 'true' : 'false'}
            >
              <div
                className={`t3-project-folder__head ${activeProjectSelected ? 't3-project-folder__head--active' : ''}`.trim()}
              >
                <button
                  type="button"
                  className="t3-project-folder__chevron-btn"
                  aria-expanded={!collapsed}
                  aria-label={t('agentsProjectFolderToggle', { project: project.name })}
                  data-testid={
                    mobilePrefix
                      ? `agents-mobile-project-folder-toggle-${project.id}`
                      : `agents-project-folder-toggle-${project.id}`
                  }
                  onClick={() => toggleProjectFolder(project.id)}
                >
                  <ChevronDown
                    size={12}
                    className={`t3-project-folder__chevron ${collapsed ? 't3-project-folder__chevron--collapsed' : ''}`.trim()}
                    aria-hidden="true"
                  />
                </button>
                <button
                  type="button"
                  className={`agents-unified-project-row t3-project-folder__btn ${activeProjectSelected ? 'agents-unified-project-row--active' : ''}`.trim()}
                  data-testid={
                    mobilePrefix
                      ? `agents-mobile-project-${project.id}`
                      : `agents-unified-project-${project.id}`
                  }
                  title={project.path}
                  onClick={() => {
                    handleOpenProject(project.id);
                    setMobileThreadsOpen(false);
                  }}
                >
                  <Folder size={14} className="t3-project-folder__icon" aria-hidden="true" />
                  <span className="agents-unified-project-row__name">{project.name}</span>
                  {folderDotState ? (
                    <span
                      className={`t3-status-dot t3-status-dot--${folderDotState}`}
                      aria-hidden="true"
                    />
                  ) : null}
                  {collapsed && folderThreads.length > 0 ? (
                    <span className="t3-project-folder__count voice-meta">{folderThreads.length}</span>
                  ) : project.dirtyCount > 0 ? (
                    <span className="agents-unified-project-row__dirty voice-meta">
                      {project.dirtyCount}
                    </span>
                  ) : null}
                </button>
                <button
                  type="button"
                  className="t3-project-folder__add"
                  aria-label={t('agentsNewThreadInProject', { project: project.name })}
                  title={t('agentsNewThreadInProject', { project: project.name })}
                  data-testid={
                    mobilePrefix
                      ? `agents-mobile-project-new-${project.id}`
                      : `agents-project-new-thread-${project.id}`
                  }
                  onClick={(e) => {
                    e.stopPropagation();
                    handleSelectProject(project.id);
                    setMobileThreadsOpen(false);
                    void startNewProjectThread(project.name);
                  }}
                >
                  <Plus size={13} aria-hidden="true" />
                </button>
              </div>
              {!collapsed && folderThreads.length > 0 ? (
                <div className="t3-project-folder__threads">
                  {renderThreadTree(folderThreads)}
                </div>
              ) : null}
            </div>
          );
        })}
      </>
    );
  };

  const renderFloatingComposer = () => {
    const showStreamingStop = Boolean(
      activeThread &&
        (activeAiStream?.threadId === activeThread.id ||
          isLinkedAcpBusy ||
          activeThread.state === 'working'),
    );
    const canQueueOrSteer = Boolean(showStreamingStop && linkedThreadAcpSessionId);
    const activeBranchLabel =
      linkedThreadAcpSession?.branch ||
      (activeThread?.worktreePath ? activeThread.branch : '') ||
      activeSidebarProject?.branch ||
      breadcrumbBranch ||
      (activeSidebarProject ? 'HEAD' : '');
    const isT3CodeComposer = activeComposerMode === 't3code';
    const showEnvToggle = isT3CodeComposer;
    const availableBaseBranches = (codeWs.gitStatus.branches ?? []).map((b) => b.name);
    const canSwitchBranch = Boolean(
      nativeTauri && codeWs.activeProject && codeWs.gitStatus.isGitRepo,
    );
    const cycleEnvMode = () => {
      if (sidebarProjects.length === 0) {
        setEnvMode('scratch');
        return;
      }
      setEnvMode((prev) =>
        prev === 'local' ? 'worktree' : prev === 'worktree' ? 'scratch' : 'local',
      );
    };

    return (
      <div key="composer" className="t3-composer-shell">
        {isStartingPrompt && pendingStartingPrompt ? (
          <div
            className="t3-composer-starting"
            role="status"
            aria-live="polite"
            data-testid="agents-composer-starting"
          >
            <span className="t3-composer-starting__status">
              <Spinner size={12} />
              <span>
                {targetDevice
                  ? t('agentsRemoteStarting', { device: targetDevice.name })
                  : t('acpSessionStatusStarting')}
              </span>
            </span>
            <span className="t3-composer-starting__prompt">{pendingStartingPrompt}</span>
          </div>
        ) : null}
        {linkedThreadAcpSession &&
        (linkedThreadAcpSession.queuedPrompts.length > 0 || linkedThreadAcpSession.queueHeld) ? (
          <AgentsQueueBar
            queuedPrompts={linkedThreadAcpSession.queuedPrompts}
            queueHeld={linkedThreadAcpSession.queueHeld}
            onResumeQueue={() => void handleResumeQueue()}
          />
        ) : null}
        <form
          className="agents-composer-wrap t3-composer-form"
          onSubmit={(e) => void handleSend(e)}
        >
          <div className="agents-composer t3-composer" data-testid="agents-floating-composer">
            <textarea
              ref={composerTextareaRef}
              rows={1}
              className="agents-composer__input t3-composer__input"
              data-testid="chat-composer-input"
              placeholder={t('agentsComposerPlaceholder')}
              aria-label={t('agentsComposerPlaceholder')}
              {...fileMentions.fieldProps}
              value={draft}
              onChange={(e) => {
                setDraft(e.target.value);
                fileMentions.track(e.target);
              }}
              onSelect={(e) => fileMentions.track(e.currentTarget)}
              onBlur={(e) => fileMentions.handleBlur(e.currentTarget)}
              onKeyDown={(e) => {
                // A key that confirms or cancels an IME candidate is neither a send nor a stop.
                if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                if (fileMentions.handleKeyDown(e)) return;
                if (e.key === 'Escape' && showStreamingStop) {
                  e.preventDefault();
                  void handleCancelActiveThreadTurn();
                  return;
                }
                if (enterSends(e)) {
                  e.preventDefault();
                  if (isActiveThreadBusy && linkedThreadAcpSessionId) {
                    void submitComposerMessage(e.metaKey || e.ctrlKey ? 'steer' : 'queue');
                  } else if (!isActiveThreadBusy) {
                    void submitComposerMessage('send');
                  }
                }
              }}
            />
            {fileMentions.list}
            <div className="agents-composer__foot t3-composer__foot">
              <div
                ref={composerControlsRef}
                className="agents-composer__chips t3-composer__controls"
                data-popover-side={popoverPlacement?.side ?? 'up'}
                style={
                  popoverPlacement
                    ? ({ '--agents-popover-space': `${popoverPlacement.space}px` } as CSSProperties)
                    : undefined
                }
                onClickCapture={updatePopoverPlacement}
              >
                <AgentsModelPicker
                  options={modelOptions}
                  value={currentModelDisplay ?? t('agentsChooseAcpAgent')}
                  placement="up"
                  hasInstalledAcpAgent={hasInstalledAcpAgent || remoteAgents.length > 0}
                  onManageAcpAgents={() => setAcpManagerOpen(true)}
                  onOpenDevices={nativeTauri ? () => openAgentsTab('security') : undefined}
                  onChange={handleModelOptionChange}
                />
                <AgentsModePicker
                  value={activeComposerMode}
                  onChange={(nextMode) => {
                    setComposerModeOverride(nextMode);
                    if (nextMode === 'notes') {
                      setDraftNotesAccess(true);
                    }
                  }}
                />
                {isT3CodeComposer ? (
                  <AgentsNotesAccessToggle
                    enabled={effectiveNotesAccess}
                    busy={notesAccessBusy}
                    onToggle={(next) => void handleToggleNotesAccess(next)}
                  />
                ) : null}
                <AgentToolsetPicker
                  threadId={activeThread?.id}
                  projectId={activeThread?.project ?? activeSidebarProject?.name ?? activeProjectFilter ?? undefined}
                  presetId={activeThread ? activeThread.presetId : draftPresetId}
                  switchedTools={activeThread ? activeThread.switchedTools : draftSwitchedTools}
                  notesAccess={activeComposerMode === 'notes' ? true : effectiveNotesAccess}
                  onSelectPreset={async (nextPresetId) => {
                    if (activeThread) {
                      await recordAgentTurn({
                        threadId: activeThread.id,
                        presetId: nextPresetId ?? '',
                      });
                    } else {
                      setDraftPresetId(nextPresetId);
                    }
                  }}
                  onToggleToolset={async (toolsetKey, nextEnabled) => {
                    if (activeThread) {
                      const rpcClient = useAppStore.getState().client;
                      if (rpcClient) {
                        const refreshed = await rpcClient.call('agents.list', {});
                        useAppStore.setState({
                          agentThreads: refreshed.threads,
                          agentDevices: refreshed.devices,
                        });
                      }
                    } else {
                      setDraftSwitchedTools((prev) => {
                        const next = { ...prev };
                        if (typeof nextEnabled === 'boolean') {
                          next[toolsetKey] = nextEnabled;
                        } else {
                          delete next[toolsetKey];
                        }
                        return next;
                      });
                    }
                  }}
                />
                {linkedThreadAcpSession?.sessionInfo?.options?.length ? (
                  <AgentsAcpOptionsBar
                    sessionInfo={linkedThreadAcpSession.sessionInfo}
                    busyOptionId={busyAcpOptionId}
                    onSelectOption={(optionId, val) => void handleSelectAcpOption(optionId, val)}
                  />
                ) : null}
                {targetDevice ? (
                  <button
                    type="button"
                    className="t3-composer-control t3-composer-control--device"
                    data-testid="agents-target-device-chip"
                    onClick={() => setTargetDeviceId(null)}
                    title={targetDevice.name}
                  >
                    <BrulionIcon name={targetDevice.icon} size={12} />
                    <span>{t('agentsUnifiedRunOnDevice', { device: targetDevice.name })}</span>
                    <X size={11} aria-hidden="true" />
                  </button>
                ) : null}
                <ExtensionSlot slot="agents.composer.controls" />
              </div>
              <div className="t3-composer__primary">
                {canDictate ? (
                  <button
                    type="button"
                    className="t3-composer-icon-btn"
                    aria-label={t('dictationStart')}
                    title={t('dictationStart')}
                    data-testid="agents-dictate-btn"
                    onClick={() => startDictation('chat')}
                  >
                    <Mic size={15} aria-hidden="true" />
                  </button>
                ) : null}
                {canQueueOrSteer ? (
                  <div className="t3-composer-queue-actions">
                    <button
                      type="button"
                      className="t3-composer-action-pill"
                      disabled={!draft.trim()}
                      data-testid="chat-queue-btn"
                      onClick={() => void submitComposerMessage('queue')}
                    >
                      <Layers size={12} aria-hidden="true" />
                      <span>{t('agentsQueueBtn')}</span>
                    </button>
                    <button
                      type="button"
                      className="t3-composer-action-pill t3-composer-action-pill--steer"
                      disabled={!draft.trim()}
                      data-testid="chat-steer-btn"
                      onClick={() => void submitComposerMessage('steer')}
                    >
                      <Zap size={12} aria-hidden="true" />
                      <span>{t('agentsSteerBtn')}</span>
                    </button>
                    <button
                      type="button"
                      className="t3-composer-circle-btn t3-composer-circle-btn--stop chat-stop-btn"
                      aria-label={t('aiChatStop')}
                      title={t('agentsStopShortcutTooltip')}
                      data-testid="chat-stop"
                      onClick={() => void handleCancelActiveThreadTurn()}
                    >
                      <span className="t3-stop-square" aria-hidden="true" />
                    </button>
                  </div>
                ) : showStreamingStop ? (
                  <button
                    type="button"
                    className="t3-composer-circle-btn t3-composer-circle-btn--stop chat-stop-btn"
                    aria-label={t('aiChatStop')}
                    title={t('agentsStopShortcutTooltip')}
                    data-testid="chat-stop"
                    onClick={() => void handleCancelActiveThreadTurn()}
                  >
                    <span className="t3-stop-square" aria-hidden="true" />
                  </button>
                ) : (
                  <button
                    type="submit"
                    className="t3-composer-circle-btn t3-composer-circle-btn--send"
                    disabled={!draft.trim() || isActiveThreadBusy}
                    aria-label={t('agentsSend')}
                    title={t('agentsSend')}
                    data-testid="chat-send"
                  >
                    {isStartingPrompt && !draft.trim() ? (
                      <Spinner size={14} />
                    ) : (
                      <ArrowUp size={16} strokeWidth={2.2} aria-hidden="true" />
                    )}
                  </button>
                )}
              </div>
            </div>
          </div>

          <ExtensionWrapSlot
            slot="agents.composer.below"
            params={{
              mode: activeComposerMode,
              projectId: mentionProjectId,
            }}
          >
            <ExtensionSlot slot="agents.composer.below" />
          </ExtensionWrapSlot>

          <div
            className="t3-branch-toolbar"
            data-testid="agents-branch-toolbar"
            aria-label={t('agentsBranchToolbarAria')}
          >
            <div className="t3-branch-toolbar__left">
              {showEnvToggle ? (
                <button
                  type="button"
                  className="t3-context-pill"
                  data-testid="agents-env-mode-toggle"
                  data-env-mode={envMode}
                  aria-label={t('agentsEnvModeAria')}
                  onClick={cycleEnvMode}
                >
                  {envMode === 'worktree' ? (
                    <FolderGit2 size={12} aria-hidden="true" />
                  ) : envMode === 'scratch' ? (
                    <Terminal size={12} aria-hidden="true" />
                  ) : (
                    <Folder size={12} aria-hidden="true" />
                  )}
                  <span>
                    {envMode === 'worktree'
                      ? t('agentsEnvWorktreeAuto')
                      : envMode === 'scratch'
                        ? t('agentsEnvScratch')
                        : t('agentsEnvLocalCheckout')}
                  </span>
                </button>
              ) : null}

              {isT3CodeComposer && envMode === 'scratch' ? null : sidebarProjects.length > 0 ? (
                <label className="t3-context-select-wrap">
                  <Folder size={12} className="t3-context-select-wrap__icon" aria-hidden="true" />
                  <select
                    className="t3-context-select"
                    aria-label={t('agentsUnifiedProjectSelectAria')}
                    data-testid="agents-project-select"
                    value={activeSidebarProject?.id ?? ''}
                    onChange={(e) => handleSelectProject(e.target.value)}
                  >
                    {sidebarProjects.map((project) => (
                      <option key={project.id} value={project.id}>
                        {project.name}
                      </option>
                    ))}
                  </select>
                </label>
              ) : (
                <span className="t3-context-label">
                  <BrulionIcon name="book-open" size={12} />
                  <span>
                    {formatProjectLabel(activeThread?.project ?? t('agentsUnifiedSectionNotes'))}
                  </span>
                </span>
              )}

              {isT3CodeComposer &&
              envMode === 'worktree' &&
              !activeThreadWorktreePath &&
              availableBaseBranches.length > 0 ? (
                <label className="t3-context-select-wrap">
                  <GitBranch size={12} className="t3-context-select-wrap__icon" aria-hidden="true" />
                  <select
                    className="t3-context-select"
                    aria-label={t('agentsBaseBranchLabel')}
                    data-testid="agents-base-branch-select"
                    value={baseBranch}
                    onChange={(e) => setBaseBranch(e.target.value)}
                  >
                    <option value="">{t('agentsBaseBranchDefault')}</option>
                    {availableBaseBranches.map((branch) => (
                      <option key={branch} value={branch}>
                        {branch}
                      </option>
                    ))}
                  </select>
                </label>
              ) : null}

              {worktrees.length > 1 && envMode !== 'scratch' ? (
                <label className="t3-context-select-wrap">
                  <FolderGit2 size={12} className="t3-context-select-wrap__icon" aria-hidden="true" />
                  <select
                    className="t3-context-select"
                    aria-label={t('agentsUnifiedWorktreeSelectAria')}
                    data-testid="agents-worktree-select"
                    value={currentWorktreePath}
                    onChange={(e) => void codeWs.activateWorktree(e.target.value)}
                  >
                    {worktrees.some((wt) => wt.path === currentWorktreePath) ? null : (
                      <option value={currentWorktreePath}>{currentWorktreePath}</option>
                    )}
                    {worktrees.map((wt) => (
                      <option key={wt.path} value={wt.path}>
                        {wt.branch || (wt.detached ? t('agentsWorktreeDetached') : wt.path)}
                      </option>
                    ))}
                  </select>
                </label>
              ) : null}
            </div>

            <div className="t3-branch-toolbar__right">
              {activeBranchLabel && envMode !== 'scratch' ? (
                canSwitchBranch ? (
                  <div className="t3-branch-popover-anchor" ref={branchPopoverRef}>
                    <button
                      type="button"
                      className="t3-context-branch t3-context-branch--interactive"
                      data-testid="agents-project-branch"
                      aria-haspopup="menu"
                      aria-expanded={branchPopoverOpen}
                      aria-label={t('agentsBranchSwitcherAria')}
                      title={activeBranchLabel}
                      onClick={() => setBranchPopoverOpen((prev) => !prev)}
                    >
                      <GitBranch size={12} aria-hidden="true" />
                      <span>{activeBranchLabel}</span>
                      <ChevronDown size={11} aria-hidden="true" />
                    </button>
                    {branchPopoverOpen ? (
                      <div
                        className="t3-branch-popover"
                        role="menu"
                        aria-label={t('agentsBranchSwitcherAria')}
                        data-testid="agents-branch-popover"
                      >
                        <div className="t3-branch-popover__list">
                          {(codeWs.gitStatus.branches ?? []).map((b) => (
                            <button
                              key={b.name}
                              type="button"
                              role="menuitemradio"
                              aria-checked={b.current}
                              className={`t3-branch-popover__item ${b.current ? 't3-branch-popover__item--active' : ''}`.trim()}
                              data-testid={`agents-branch-option-${b.name}`}
                              onClick={() => {
                                setBranchPopoverOpen(false);
                                if (!b.current) {
                                  void codeWs.handleSwitchBranch(b.name, false);
                                }
                              }}
                            >
                              <GitBranch size={12} aria-hidden="true" />
                              <span className="t3-branch-popover__name">{b.name}</span>
                              {b.current ? <Check size={12} aria-hidden="true" /> : null}
                            </button>
                          ))}
                        </div>
                        <div className="t3-branch-popover__create">
                          <input
                            type="text"
                            className="b-field t3-branch-popover__input"
                            data-testid="agents-branch-create-input"
                            placeholder={t('codeModeCreateBranchPlaceholder')}
                            value={newBranchDraft}
                            onChange={(e) => setNewBranchDraft(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === 'Enter') {
                                e.preventDefault();
                                const trimmed = newBranchDraft.trim();
                                if (trimmed) {
                                  setNewBranchDraft('');
                                  setBranchPopoverOpen(false);
                                  void codeWs.handleSwitchBranch(trimmed, true);
                                }
                              }
                            }}
                          />
                          <Button
                            type="button"
                            variant="secondary"
                            size="sm"
                            data-testid="agents-branch-create-btn"
                            disabled={!newBranchDraft.trim()}
                            onClick={() => {
                              const trimmed = newBranchDraft.trim();
                              if (!trimmed) return;
                              setNewBranchDraft('');
                              setBranchPopoverOpen(false);
                              void codeWs.handleSwitchBranch(trimmed, true);
                            }}
                          >
                            {t('codeModeCreateBranchBtn')}
                          </Button>
                        </div>
                      </div>
                    ) : null}
                  </div>
                ) : (
                  <span className="t3-context-branch" data-testid="agents-project-branch">
                    <GitBranch size={12} aria-hidden="true" />
                    <span>{activeBranchLabel}</span>
                  </span>
                )
              ) : null}
            </div>
          </div>
        </form>
      </div>
    );
  };

  const renderDraftHero = (isEmptyNoThreads: boolean) => {
    const showProjectHero = sidebarProjects.length > 0 && (scope === 'projects' || activeComposerMode !== 'notes');
    const starterPrompts = showProjectHero
      ? [
          t('agentsHeroStarterExplain'),
          t('agentsHeroStarterReview'),
          t('agentsHeroStarterTests'),
        ]
      : [
          t('agentsHeroStarterNotes'),
          t('agentsHeroStarterReview'),
        ];

    return (
      <ThreadCanvas start={isEmptyNoThreads ? 'agents-empty-canvas' : 'agents-draft-hero'}>
        <div key="start" className="agents-empty-canvas__card t3-draft-hero__head">
          <div className="agents-empty-canvas__icon" aria-hidden="true">
            <BrulionIcon name="sparkles" size={24} />
          </div>
          {showProjectHero ? (
            <h2 className="agents-empty-canvas__title t3-draft-hero__title">
              <span>{t('agentsHeroBuildIn')}</span>{' '}
              <span className="t3-hero-project-inline">
                <select
                  className="t3-hero-project-select"
                  aria-label={t('agentsHeroChooseProject')}
                  data-testid="agents-hero-project-select"
                  value={activeSidebarProject?.id ?? ''}
                  onChange={(e) => {
                    handleSelectProject(e.target.value);
                    setScope('projects');
                  }}
                >
                  {sidebarProjects.map((project) => (
                    <option key={project.id} value={project.id}>
                      {project.name}
                    </option>
                  ))}
                </select>
              </span>
              <span>?</span>
            </h2>
          ) : (
            <h2 className="agents-empty-canvas__title t3-draft-hero__title">
              {isEmptyNoThreads ? t('agentsEmptyCanvasTitle') : t('agentsHeroWorkOn')}
            </h2>
          )}
          <div className="t3-draft-hero__starters" data-testid="agents-draft-starters">
            {starterPrompts.map((prompt) => (
              <button
                key={prompt}
                type="button"
                className="t3-starter-chip"
                onClick={() => {
                  setDraft((now) => (now.trim() ? `${now}\n\n${prompt}` : prompt));
                  composerTextareaRef.current?.focus();
                }}
              >
                {prompt}
              </button>
            ))}
          </div>
          {isEmptyNoThreads ? (
            <div className="agents-empty-canvas__actions t3-draft-hero__quick-actions">
              <Button
                type="button"
                variant="ghost"
                size="sm"
                icon={<BrulionIcon name="plus" size={14} />}
                data-testid="agents-empty-new-thread-btn"
                onClick={() => void startNewThread()}
              >
                {t('agentsUnifiedNewNoteThread')}
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                icon={<BrulionIcon name="code" size={14} />}
                data-testid="agents-empty-new-project-thread-btn"
                onClick={() => void startNewProjectThread()}
              >
                {t('agentsUnifiedNewProjectThread')}
              </Button>
            </div>
          ) : null}
        </div>
        {renderFloatingComposer()}
      </ThreadCanvas>
    );
  };

  const [setupStripDismissed, setSetupStripDismissed] = useState(false);

  const automationsActiveCount =
    scheduledRules.length + (webhookState.listenerRunning ? 1 : 0) + webhookState.hooks.length;
  const showAutomationsStrip =
    nativeTauri && !compact && activeTab === 'chat' && (automationsOpen || automationsActiveCount > 0);
  const showsRemoteCanvas =
    activeTab === 'chat' &&
    Boolean((activeRemoteHost && activeRemoteThread) || (newRemoteHost && newRemoteDraft));
  const showAcpSetupStrip =
    nativeTauri &&
    (Boolean(acpSetupNotice) ||
      (!setupStripDismissed &&
        acpDiscoveredOnce &&
        !hasInstalledAcpAgent &&
        sidebarDevices.length === 0));
  const activeParentThread = activeThread?.parentThreadId
    ? (threads.find((th) => th.id === activeThread.parentThreadId) ?? null)
    : null;
  const activeManagerSessions: AcpAgentsManagerSessionItem[] = (() => {
    const map = new Map<string, AcpAgentsManagerSessionItem>();
    if (discoveredActiveSession && discoveredActiveSession.status !== 'stopped') {
      map.set(discoveredActiveSession.sessionId, discoveredActiveSession);
    }
    if (linkedThreadAcpSession && linkedThreadAcpSession.status !== 'stopped') {
      map.set(linkedThreadAcpSession.sessionId, {
        sessionId: linkedThreadAcpSession.sessionId,
        agentId: linkedThreadAcpSession.agentId || effectiveAgentId || 'acp',
        agentName: linkedThreadAcpSession.agentName || 'ACP',
        workingDir:
          linkedThreadAcpSession.worktreePath ||
          linkedThreadAcpSession.workingDir ||
          activeSidebarProject?.path ||
          vaultPath ||
          '.',
        status: linkedThreadAcpSession.status,
        notesAccess: linkedThreadAcpSession.notesAccess,
      });
    }
    return [...map.values()];
  })();
  const activeTabLabel =
    activeTab === 'usage'
      ? t('agentsTabUsageLimits')
      : activeTab === 'security'
        ? t('agentsTabSecretDevices')
        : t('agentsTabChat');
  const activeThreadIsEmptyDraft = Boolean(
    activeThread &&
      activeThread.messages.length === 0 &&
      activeAiStream?.threadId !== activeThread.id &&
      !isLinkedAcpBusy &&
      activeThread.state !== 'working' &&
      !(linkedThreadAcpSession && linkedThreadAcpSession.pendingApprovals.length > 0),
  );

  // Code Mode keyboard shortcuts (docs/CODE.md:271-284)
  const shortcutsRef = useRef({
    toggleDiffDock,
    startNewThread,
    startNewProjectThread,
    startNewScratchThread,
    handleSelectThread,
    handleCancelActiveThreadTurn,
    orderedVisibleThreads,
    activeThread,
    breadcrumbScope,
    activeTab,
    showsRemoteCanvas,
    isActiveThreadBusy,
    blocked: false,
  });
  shortcutsRef.current = {
    toggleDiffDock,
    startNewThread,
    startNewProjectThread,
    startNewScratchThread,
    handleSelectThread,
    handleCancelActiveThreadTurn,
    orderedVisibleThreads,
    activeThread,
    breadcrumbScope,
    activeTab,
    showsRemoteCanvas,
    isActiveThreadBusy,
    blocked:
      acpManagerOpen ||
      delegateModal !== null ||
      mobileThreadsOpen ||
      branchPopoverOpen ||
      headerRenaming ||
      renamingThreadId !== null ||
      confirmDeleteThreadId !== null,
  };

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || hasBlockingOverlay()) return;
      const cur = shortcutsRef.current;
      if (cur.blocked) return;
      const mod = event.metaKey || event.ctrlKey;
      const lower = event.key.toLowerCase();

      if (mod && !event.shiftKey && !event.altKey && lower === 'd') {
        event.preventDefault();
        cur.toggleDiffDock();
        return;
      }
      if (mod && event.shiftKey && !event.altKey && lower === 'o') {
        event.preventDefault();
        if (cur.activeThread && isScratchThread(cur.activeThread)) {
          void cur.startNewScratchThread();
        } else if (cur.breadcrumbScope === 'projects') {
          void cur.startNewProjectThread();
        } else {
          void cur.startNewThread();
        }
        return;
      }
      if (
        mod &&
        event.shiftKey &&
        !event.altKey &&
        (event.key === '[' || event.key === '{' || event.code === 'BracketLeft')
      ) {
        if (cur.orderedVisibleThreads.length < 2) return;
        event.preventDefault();
        const idx = cur.activeThread
          ? cur.orderedVisibleThreads.findIndex((th) => th.id === cur.activeThread!.id)
          : 0;
        const prevIdx =
          idx <= 0 ? cur.orderedVisibleThreads.length - 1 : idx - 1;
        const target = cur.orderedVisibleThreads[prevIdx];
        if (target) cur.handleSelectThread(target);
        return;
      }
      if (
        mod &&
        event.shiftKey &&
        !event.altKey &&
        (event.key === ']' || event.key === '}' || event.code === 'BracketRight')
      ) {
        if (cur.orderedVisibleThreads.length < 2) return;
        event.preventDefault();
        const idx = cur.activeThread
          ? cur.orderedVisibleThreads.findIndex((th) => th.id === cur.activeThread!.id)
          : -1;
        const nextIdx = (idx + 1) % cur.orderedVisibleThreads.length;
        const target = cur.orderedVisibleThreads[nextIdx];
        if (target) cur.handleSelectThread(target);
        return;
      }
      if (
        !mod &&
        !event.altKey &&
        !event.shiftKey &&
        event.key === 'F2' &&
        !isEditableTarget(event.target) &&
        cur.activeThread &&
        cur.activeTab === 'chat' &&
        !cur.showsRemoteCanvas
      ) {
        event.preventDefault();
        setHeaderRenameDraft(cur.activeThread.title);
        setHeaderRenaming(true);
        return;
      }
      if (
        !mod &&
        !event.altKey &&
        !event.shiftKey &&
        event.key === 'Escape' &&
        !isEditableTarget(event.target) &&
        cur.activeTab === 'chat' &&
        !cur.showsRemoteCanvas &&
        cur.isActiveThreadBusy
      ) {
        event.preventDefault();
        void cur.handleCancelActiveThreadTurn();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);


  const menuThread = threadMenu.menuState
    ? (threads.find((th) => th.id === threadMenu.menuState?.payload) ?? null)
    : null;
  const closeThreadMenu = threadMenu.close;
  const menuThreadId = threadMenu.menuState?.payload ?? null;
  useEffect(() => {
    if (menuThreadId !== null && !threads.some((th) => th.id === menuThreadId)) {
      closeThreadMenu();
    }
  }, [menuThreadId, threads, closeThreadMenu]);
  const threadMenuEntries: MenuItemEntry[] = menuThread
    ? [
        {
          id: 'open',
          label: t('ctxOpen'),
          icon: <BrulionIcon name="message-square" size={15} />,
          run: () => {
            handleSelectThread(menuThread);
            setMobileThreadsOpen(false);
          },
        },
        {
          id: 'rename',
          label: t('aiChatThreadRename'),
          icon: <Pencil size={15} />,
          run: () => {
            setRenamingThreadId(menuThread.id);
            setRenameDraft(menuThread.title);
          },
        },
        {
          // The row's own delete button: it asks "Delete …?" in the row before anything goes.
          id: 'delete',
          label: t('aiChatThreadDelete'),
          icon: <Trash2 size={15} />,
          danger: true,
          run: () => setConfirmDeleteThreadId(menuThread.id),
        },
      ]
    : [];

  return (
    <div
      className={`agents-layout agents-unified ${compact ? 'agents-layout--mobile' : ''} ${!compact && !sidebarOpen ? 'agents-unified--sidebar-folded' : ''}`.trim()}
      data-testid="agents-view"
      data-agents-unified="true"
      data-scope={breadcrumbScope}
      data-main-view="thread"
      data-sidebar-folded={!compact && !sidebarOpen ? 'true' : undefined}
    >
      {!compact && sidebarOpen ? (
        <aside
          className="agents-sidebar agents-unified-sidebar"
          aria-label={t('navAgents')}
          data-testid="agents-unified-sidebar"
        >
          <div className="agents-unified-sidebar__header t3-sidebar-header">
            <AgentsDestinationSwitcher />
            <div className="t3-sidebar-header__actions">
              <button
                type="button"
                className="t3-sidebar-new-btn"
                data-testid="agents-fold-sidebar-btn"
                aria-label={t('agentsFoldSidebar')}
                title={t('agentsFoldSidebar')}
                onClick={toggleSidebar}
              >
                <PanelLeft size={14} aria-hidden="true" />
              </button>
              <button
                type="button"
                className="t3-sidebar-new-btn"
                data-testid="agents-sidebar-acp-manager-btn"
                aria-label={t('agentsManageAcpAgents')}
                title={t('agentsManageAcpAgents')}
                onClick={() => setAcpManagerOpen(true)}
              >
                <Wrench size={14} aria-hidden="true" />
              </button>
              <button
                type="button"
                className="t3-sidebar-new-btn"
                data-testid="agents-sidebar-new-thread-btn"
                aria-label={t('agentsNewThreadBtn')}
                title={t('agentsNewThreadBtn')}
                onClick={() => {
                  if (activeThread && isScratchThread(activeThread)) {
                    void startNewScratchThread();
                  } else if (
                    breadcrumbScope === 'projects' ||
                    (sidebarProjects.length > 0 && !activeThread)
                  ) {
                    void startNewProjectThread();
                  } else {
                    void startNewThread();
                  }
                }}
              >
                <SquarePen size={15} aria-hidden="true" />
              </button>
            </div>
          </div>

          <div className="agents-unified-sidebar__tabs">
            <SegmentedControl<'threads' | 'files'>
              options={[
                { value: 'threads', label: t('agentsSidebarTabThreads') },
                { value: 'files', label: t('agentsSidebarTabFiles') },
              ]}
              value={sidebarTab}
              onChange={setSidebarTab}
              ariaLabel={t('agentsSidebarTabsAria')}
              block
              testIdPrefix="agents-sidebar-tab"
              data-testid="agents-sidebar-tabs"
            />
          </div>

          {sidebarTab === 'threads' ? (
            <>
              <div className="t3-sidebar-search-wrap">
                <AgentsSidebarSearch value={threadSearch} onChange={setThreadSearch} />
              </div>

          {activeProjectFilter ? (
            <div className="agents-project-filter" data-testid="agents-project-filter">
              <Chip kind="accent">{t('agentsFilterProject', { project: activeProjectFilter })}</Chip>
              <Button
                variant="ghost"
                size="sm"
                icon={<BrulionIcon name="x" size={12} />}
                onClick={() => setActiveProjectFilter(null)}
              >
                {t('agentsClearFilter')}
              </Button>
            </div>
          ) : null}

          <div className="agents-unified-sidebar__scroll">
            <AgentsSidebarSection
              id="projects"
              title={t('agentsUnifiedSectionProjects')}
              icon="code"
              count={projectThreads.length + scratchThreads.length + remoteProjectsList.length}
              action={
                nativeTauri ? (
                  <button
                    type="button"
                    className="agents-unified-icon-btn"
                    data-testid="agents-add-project-btn"
                    aria-label={t('agentsAddProjectBtn')}
                    title={t('agentsAddProjectBtn')}
                    onClick={() => void codeWs.handlePickFolder()}
                  >
                    <FolderPlus size={14} aria-hidden="true" />
                  </button>
                ) : (
                  <button
                    type="button"
                    className={`agents-unified-icon-btn ${diffOpen ? 'agents-unified-icon-btn--active' : ''}`.trim()}
                    data-testid="agents-open-code-btn"
                    aria-label={t('agentsUnifiedToggleDiffAria')}
                    aria-pressed={diffOpen}
                    title={t('agentsUnifiedToggleDiff')}
                    onClick={toggleDiffDock}
                  >
                    <PanelRight size={14} aria-hidden="true" />
                  </button>
                )
              }
            >
              {renderProjectFolders(false)}

              {!normalizedThreadSearch &&
              sidebarProjects.length === 0 &&
              allProjectThreads.length === 0 &&
              allScratchThreads.length === 0 &&
              remoteProjectsList.length === 0 ? (
                <p className="agents-unified-empty" data-testid="agents-projects-empty">
                  {t('agentsUnifiedProjectsEmpty')}
                </p>
              ) : null}

              {remoteProjectsList
                .filter(
                  ({ host, project }) =>
                    !normalizedThreadSearch ||
                    project.name.toLowerCase().includes(normalizedThreadSearch) ||
                    host.name.toLowerCase().includes(normalizedThreadSearch),
                )
                .map(({ host, project }) => (
                  <button
                    key={`remote-proj-${host.deviceId}-${project.id}`}
                    type="button"
                    className="agents-unified-project-row agents-remote-project-row"
                    data-testid={`agents-remote-project-${host.deviceId}-${project.id}`}
                    title={project.path || host.name}
                    onClick={() => openNewRemoteThread(host.deviceId, project.id)}
                  >
                    <BrulionIcon name="folder" size={14} />
                    <span className="agents-unified-project-row__name">{project.name}</span>
                    <span className="agents-remote-project-row__host voice-meta">
                      {t('agentsRemoteProjectTag', { device: host.name })}
                    </span>
                  </button>
                ))}

              {renderThreadTree(orphanProjectThreads)}

              <button
                type="button"
                className="agents-unified-new-row"
                data-testid="agents-new-project-thread-btn"
                onClick={() => void startNewProjectThread()}
              >
                <BrulionIcon name="plus" size={13} />
                <span>{t('agentsUnifiedNewProjectThread')}</span>
              </button>

              <div className="t3-scratch-group" data-testid="agents-scratch-section">
                {scratchThreads.length > 0 ? (
                  <>
                    <div className="t3-scratch-group__head voice-meta">
                      <Terminal size={11} aria-hidden="true" />
                      <span>{t('agentsEnvScratch')}</span>
                    </div>
                    {renderThreadTree(scratchThreads)}
                  </>
                ) : null}
                <button
                  type="button"
                  className="agents-unified-new-row"
                  data-testid="agents-new-scratch-thread-btn"
                  onClick={() => void startNewScratchThread()}
                >
                  <Terminal size={12} aria-hidden="true" />
                  <span>{t('agentsNewScratchThreadBtn')}</span>
                </button>
              </div>
            </AgentsSidebarSection>

            <AgentsSidebarSection
              id="devices"
              title={t('agentsUnifiedSectionDevices')}
              icon="server"
              count={sidebarDevices.filter((dev) => dev.online).length}
              action={
                <div style={{ display: 'flex', alignItems: 'center', gap: 2 }}>
                  {nativeTauri && (devicesState.devices.length > 0 || remoteHosts.length > 0) ? (
                    <button
                      type="button"
                      className="agents-unified-icon-btn"
                      data-testid="agents-refresh-devices-btn"
                      aria-label={t('agentsRemoteRefresh')}
                      title={t('agentsRemoteRefresh')}
                      disabled={remoteRefreshing}
                      onClick={() => void refreshRemoteOverview()}
                    >
                      <BrulionIcon name="refresh-cw" size={13} />
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="agents-unified-icon-btn"
                    data-testid="agents-manage-devices-btn"
                    aria-label={t('agentsUnifiedManageDevices')}
                    title={t('agentsUnifiedManageDevices')}
                    onClick={() => openAgentsTab('security')}
                  >
                    <BrulionIcon name="sliders-horizontal" size={14} />
                  </button>
                </div>
              }
            >
              {devicesState.devices.length > 0 && devicesState.tailscale.running ? (
                <div className="agents-unified-tailscale voice-meta" data-testid="agents-devices-tailscale">
                  <BrulionIcon name="shield-check" size={12} />
                  <span>
                    {t('acpTailscaleRunningBadge')}
                    {devicesState.tailscale.tailnet ? ` · ${devicesState.tailscale.tailnet}` : ''}
                  </span>
                </div>
              ) : null}
              {sidebarDevices.length === 0 ? (
                <p className="agents-unified-empty">{t('agentsUnifiedDevicesEmpty')}</p>
              ) : (
                sidebarDevices.map((dev) => {
                  const remoteHost = remoteHostMap.get(dev.id) ?? null;
                  const filteredRemoteChats = remoteHost
                    ? remoteHost.chats
                        .map((chat, idx) => ({ chat, idx }))
                        .filter(({ chat }) => matchesRemoteChatSearch(remoteHost, chat))
                    : [];
                  const showOnlineGroup = Boolean(remoteHost && remoteHost.online);
                  const showOfflineCachedGroup = Boolean(
                    remoteHost && !remoteHost.online && filteredRemoteChats.length > 0,
                  );
                  const offlineLastSeen =
                    remoteHost && !remoteHost.online
                      ? formatLastSeen(remoteHost.lastSeen, language)
                      : '';
                  return (
                    <div key={dev.id} className="agents-device-group">
                      {renderDeviceRow(dev, 'agents', () =>
                        setTargetDeviceId((prev) => (prev === dev.id ? null : dev.id)),
                      )}
                      {showOnlineGroup && remoteHost ? (
                        <div
                          className="agents-remote-device-threads"
                          data-testid={`agents-remote-threads-${dev.id}`}
                        >
                          {!remoteHost.appAvailable ? (
                            <p
                              className="agents-unified-empty"
                              data-testid={`agents-remote-app-closed-${dev.id}`}
                            >
                              {t('agentsRemoteAppClosed', { device: remoteHost.name })}
                            </p>
                          ) : (
                            <>
                              {filteredRemoteChats.length === 0 ? (
                                !normalizedThreadSearch ? (
                                  <p className="agents-unified-empty">
                                    {t('agentsRemoteNoThreads', { device: remoteHost.name })}
                                  </p>
                                ) : null
                              ) : (
                                filteredRemoteChats.map(({ chat, idx }) =>
                                  renderRemoteThreadRow(remoteHost, chat, idx),
                                )
                              )}
                              {canStartOn(remoteHost) ? (
                                <button
                                  type="button"
                                  className="agents-unified-new-row"
                                  data-testid={`agents-remote-new-${dev.id}`}
                                  onClick={() => openNewRemoteThread(dev.id)}
                                >
                                  <BrulionIcon name="plus" size={12} />
                                  <span>{t('agentsRemoteNewThread', { device: remoteHost.name })}</span>
                                </button>
                              ) : null}
                            </>
                          )}
                        </div>
                      ) : showOfflineCachedGroup && remoteHost ? (
                        <div
                          className="agents-remote-device-threads agents-remote-device-threads--offline"
                          data-testid={`agents-remote-threads-${dev.id}`}
                          data-offline="true"
                        >
                          <div
                            className="agents-remote-offline-badge voice-meta"
                            data-testid={`agents-remote-offline-badge-${dev.id}`}
                          >
                            <span>{t('agentsRemoteOfflineCached')}</span>
                            {offlineLastSeen ? (
                              <span> · {t('agentsPublishedLastSeen', { time: offlineLastSeen })}</span>
                            ) : null}
                          </div>
                          {filteredRemoteChats.map(({ chat, idx }) =>
                            renderRemoteThreadRow(remoteHost, chat, idx),
                          )}
                        </div>
                      ) : null}
                    </div>
                  );
                })
              )}
            </AgentsSidebarSection>

            <AgentsSidebarSection
              id="notes"
              title={t('agentsUnifiedSectionNotes')}
              icon="book-open"
              count={noteThreads.length}
            >
              {noteThreads.length === 0 ? (
                !normalizedThreadSearch ? (
                  <p className="agents-unified-empty">{t('agentsUnifiedNotesEmpty')}</p>
                ) : null
              ) : (
                renderThreadTree(noteThreads)
              )}
              <button
                type="button"
                className="agents-unified-new-row"
                data-testid="agents-new-note-thread-btn"
                onClick={() => void startNewThread()}
              >
                <BrulionIcon name="plus" size={13} />
                <span>{t('agentsUnifiedNewNoteThread')}</span>
              </button>
            </AgentsSidebarSection>

            {normalizedThreadSearch && totalSearchMatches === 0 ? (
              <p className="agents-unified-empty t3-search-empty" data-testid="agents-sidebar-search-empty">
                {t('agentsSearchThreadsEmpty')}
              </p>
            ) : null}
          </div>
            </>
          ) : (
            <AgentsFilesPanel
              folders={tree?.folders ?? []}
              activePageId={activePage?.id ?? null}
              notesAccess={effectiveNotesAccess}
              notesAccessBusy={notesAccessBusy}
              onInsertReference={handleInsertNoteReference}
              onOpenPage={(pid) => void openPage(pid)}
              onEnableNotesAccess={
                activeComposerMode === 'notes' ? undefined : () => void handleToggleNotesAccess(true)
              }
            />
          )}

          <AgentsUsageFooter
            limits={limitsStatus}
            usage={usageSummary}
            onOpenDetails={() => openAgentsTab('usage')}
            activeTab={activeTab}
            onSelectTab={openAgentsTab}
            onManageAcpAgents={() => setAcpManagerOpen(true)}
            acpRunning={activeManagerSessions.length > 0}
            automationsOpen={automationsOpen}
            automationsActiveCount={automationsActiveCount}
            onToggleAutomations={
              nativeTauri
                ? () => {
                    if (activeTab !== 'chat') openAgentsTab('chat');
                    setAutomationsOpen((prev) => !prev);
                  }
                : undefined
            }
          />
        </aside>
      ) : null}

      <div
        className="agents-main agents-unified-main"
        data-main-view="thread"
        data-terminal-open={terminalOpen ? 'true' : undefined}
      >
        {showAcpSetupStrip ? (
          <div className="agents-acp-setup-strip" data-testid="agents-acp-setup-strip" role="status">
            <span className="agents-acp-setup-strip__text">
              {acpSetupNotice || t('agentsAcpNoInstalledHint')}
            </span>
            <div className="agents-acp-setup-strip__actions">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                icon={<Wrench size={13} aria-hidden="true" />}
                data-testid="agents-open-acp-manager-btn"
                onClick={() => setAcpManagerOpen(true)}
              >
                {t('agentsManageAcpAgents')}
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                icon={<BrulionIcon name="laptop" size={14} />}
                data-testid="agents-connect-computer-btn"
                onClick={() => openAgentsTab('security')}
              >
                {t('acpConnectComputerBtn')}
              </Button>
              <button
                type="button"
                className="agents-unified-icon-btn agents-acp-setup-strip__dismiss"
                data-testid="agents-acp-setup-dismiss-btn"
                aria-label={t('close')}
                onClick={() => {
                  if (acpSetupNotice) clearAcpSetupNotice();
                  setSetupStripDismissed(true);
                }}
              >
                <X size={13} aria-hidden="true" />
              </button>
            </div>
          </div>
        ) : null}

        {compact ? (
          showsRemoteCanvas ? null : (
            <header className="agents-mobile-bar t3-mobile-bar" data-testid="agents-mobile-bar">
              <button
                type="button"
                className="agents-mobile-bar__thread-btn t3-mobile-bar__thread-btn"
                data-testid="agents-mobile-threads-btn"
                aria-label={t('agentsMobileThreadsTitle')}
                onClick={(e) => openMobileThreads(e.currentTarget)}
              >
                <BrulionIcon name="panel-left" size={16} />
                <span className="agents-mobile-bar__thread-title">
                  {activeTab !== 'chat'
                    ? activeTabLabel
                    : (activeThread?.title ?? t('agentsMobileThreadsBtn'))}
                </span>
                {remoteActiveCount > 0 ? <Badge kind="agent">{remoteActiveCount}</Badge> : null}
                <BrulionIcon name="chevron-down" size={13} className="agents-mobile-bar__chev" />
              </button>

              <div className="t3-mobile-bar__right">
                {activeTab === 'chat' ? (
                  <>
                    <button
                      type="button"
                      className={`t3-panel-btn t3-panel-btn--icon ${diffOpen ? 't3-panel-btn--active' : ''}`.trim()}
                      data-testid="agents-mobile-diff-btn"
                      aria-pressed={diffOpen}
                      aria-label={t('agentsUnifiedToggleDiffAria')}
                      title={
                        changedCount > 0
                          ? tp('agentsUnifiedDiffTooltipCount', changedCount)
                          : t('agentsUnifiedToggleDiff')
                      }
                      onClick={toggleDiffDock}
                    >
                      <PanelRight size={15} aria-hidden="true" />
                      {changedCount > 0 ? (
                        <span className="t3-panel-btn__count">{changedCount}</span>
                      ) : null}
                    </button>
                    <button
                      type="button"
                      className={`t3-panel-btn t3-panel-btn--icon ${terminalOpen ? 't3-panel-btn--active' : ''}`.trim()}
                      data-testid="agents-mobile-terminal-btn"
                      aria-pressed={terminalOpen}
                      aria-label={t('agentsUnifiedToggleTerminalAria')}
                      title={t('agentsUnifiedToggleTerminal')}
                      onClick={() => setTerminalOpen((prev) => !prev)}
                    >
                      <PanelBottom size={15} aria-hidden="true" />
                    </button>
                  </>
                ) : null}
                <button
                  type="button"
                  className="t3-panel-btn t3-panel-btn--icon agents-mobile-bar__new-btn"
                  data-testid="agents-mobile-new-thread-btn"
                  aria-label={
                    breadcrumbScope === 'projects'
                      ? t('agentsUnifiedNewProjectThread')
                      : t('agentsUnifiedNewNoteThread')
                  }
                  title={
                    breadcrumbScope === 'projects'
                      ? t('agentsUnifiedNewProjectThread')
                      : t('agentsUnifiedNewNoteThread')
                  }
                  onClick={() => {
                    if (activeTab !== 'chat') setActiveTab('chat');
                    if (activeThread && isScratchThread(activeThread)) {
                      void startNewScratchThread();
                    } else if (breadcrumbScope === 'projects') {
                      void startNewProjectThread();
                    } else {
                      void startNewThread();
                    }
                  }}
                >
                  <SquarePen size={15} aria-hidden="true" />
                </button>
              </div>
            </header>
          )
        ) : showsRemoteCanvas ? null : (
        <header className="agents-unified-head t3-chat-header" data-testid="agents-unified-head">
          <nav
            className="agents-unified-crumbs t3-chat-header__crumbs"
            aria-label={t('agentsUnifiedBreadcrumbAria')}
            data-testid="agents-breadcrumb"
          >
            {!sidebarOpen ? (
              <button
                type="button"
                className="t3-panel-btn t3-panel-btn--icon t3-header-unfold-btn"
                data-testid="agents-unfold-sidebar-btn"
                aria-label={t('agentsUnfoldSidebar')}
                title={t('agentsUnfoldSidebar')}
                onClick={toggleSidebar}
              >
                <PanelLeft size={15} aria-hidden="true" />
              </button>
            ) : null}
            <span className="agents-unified-crumbs__scope">
              {breadcrumbScope === 'projects'
                ? t('agentsUnifiedSectionProjects')
                : t('agentsUnifiedSectionNotes')}
            </span>
            {breadcrumbProject ? (
              <>
                <span className="agents-unified-crumbs__sep" aria-hidden="true">/</span>
                <span className="agents-unified-crumbs__project">
                  <Folder size={13} aria-hidden="true" />
                  <span>{breadcrumbProject}</span>
                </span>
              </>
            ) : null}
            <span className="agents-unified-crumbs__sep" aria-hidden="true">/</span>
            {headerRenaming && activeThread ? (
              <input
                type="text"
                className="t3-header-rename-input"
                data-testid="agents-header-rename-input"
                aria-label={t('agentsHeaderRenameAria')}
                value={headerRenameDraft}
                ref={focusAndSelectField}
                onChange={(e) => setHeaderRenameDraft(e.target.value)}
                onBlur={commitHeaderRename}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    commitHeaderRename();
                  } else if (e.key === 'Escape') {
                    e.preventDefault();
                    setHeaderRenaming(false);
                  }
                }}
              />
            ) : (
              // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a double-click renames the thread, as the rename item of the thread menu does
              <strong
                className="agents-unified-crumbs__title"
                title={activeThread ? activeThread.title : undefined}
                onDoubleClick={() => {
                  if (!activeThread) return;
                  setHeaderRenameDraft(activeThread.title);
                  setHeaderRenaming(true);
                }}
              >
                {activeThread?.title ?? t('agentsUnifiedNoThread')}
              </strong>
            )}
            {breadcrumbBranch ? (
              <span className="agents-unified-branch-badge" data-testid="agents-branch-pill">
                <GitBranch size={12} aria-hidden="true" />
                <span>{breadcrumbBranch}</span>
              </span>
            ) : null}
            {activeParentThread ? (
              <button
                type="button"
                className="t3-parent-thread-pill"
                data-testid="agents-parent-thread-link"
                onClick={() => handleSelectThread(activeParentThread)}
              >
                <GitFork size={11} aria-hidden="true" />
                <span>
                  {t('agentsDelegatedFromBadge')}: {activeParentThread.title}
                </span>
              </button>
            ) : null}
            {activeThread && !isNotesThread(activeThread) && activeTab === 'chat' ? (
              <AgentsNotesAccessToggle
                enabled={effectiveNotesAccess}
                busy={notesAccessBusy}
                compact
                testId="agents-header-notes-access-toggle"
                onToggle={(next) => void handleToggleNotesAccess(next)}
              />
            ) : null}
            {activeTab !== 'chat' ? (
              <button
                type="button"
                className="t3-header-tab-pill"
                data-testid="agents-header-back-to-chat"
                onClick={() => openAgentsTab('chat')}
              >
                <span>{activeTabLabel}</span>
                <X size={11} aria-hidden="true" />
              </button>
            ) : null}
          </nav>

          <div className="agents-unified-head__actions t3-panel-controls">
            {activeThread && activeTab === 'chat' ? (
              <button
                type="button"
                className="t3-panel-btn t3-panel-btn--delegate"
                data-testid="agents-delegate-btn"
                aria-label={t('agentsDelegateTitle')}
                title={t('agentsDelegateTitle')}
                onClick={() => openDelegate(activeThread)}
              >
                <GitFork size={14} aria-hidden="true" />
                <span>{t('agentsDelegateBtn')}</span>
              </button>
            ) : null}
            <button
              type="button"
              className={`t3-panel-btn ${diffOpen ? 't3-panel-btn--active' : ''}`.trim()}
              data-testid="agents-toggle-diff"
              aria-pressed={diffOpen}
              aria-label={t('agentsUnifiedToggleDiffAria')}
              title={
                changedCount > 0
                  ? tp('agentsUnifiedDiffTooltipCount', changedCount)
                  : t('agentsUnifiedToggleDiff')
              }
              onClick={toggleDiffDock}
            >
              <PanelRight size={15} aria-hidden="true" />
              <span className="t3-panel-btn__label">{t('agentsUnifiedToggleDiff')}</span>
              {changedCount > 0 ? (
                <span className="t3-panel-btn__count" data-testid="agents-diff-count">
                  {changedCount}
                </span>
              ) : null}
            </button>
            <button
              type="button"
              className={`t3-panel-btn ${terminalOpen ? 't3-panel-btn--active' : ''}`.trim()}
              data-testid="agents-toggle-terminal"
              aria-pressed={terminalOpen}
              aria-label={t('agentsUnifiedToggleTerminalAria')}
              title={t('agentsUnifiedToggleTerminal')}
              onClick={() => setTerminalOpen((prev) => !prev)}
            >
              <PanelBottom size={15} aria-hidden="true" />
              <span className="t3-panel-btn__label">{t('agentsUnifiedToggleTerminal')}</span>
            </button>
          </div>
        </header>
        )}

        <div className={`agents-unified-body ${diffOpen ? 'agents-unified-body--with-diff' : ''}`.trim()}>
          <div className="agents-unified-center">
        {showAutomationsStrip ? (
          <div className="agents-automations-strip" data-testid="agents-automations-strip">
            <div className="agents-automations-strip__stats">
              <Chip
                kind={scheduledDueCount > 0 ? 'reminder' : 'neutral'}
                icon={<BrulionIcon name="clock" size={12} />}
              >
                <span className="voice-meta">
                  {t('agentsAutomationsSchedulesCount', { count: scheduledRules.length })}
                </span>
              </Chip>
              <Chip
                kind={webhookState.listenerRunning ? 'done' : 'neutral'}
                icon={<BrulionIcon name="zap" size={12} />}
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
                  icon={<BrulionIcon name="play" size={12} />}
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
                icon={<BrulionIcon name="settings" size={12} />}
                data-testid="agents-manage-automations-btn"
                onClick={() => void openSettingsSection('automation')}
              >
                {t('agentsAutomationsManageBtn')}
              </Button>
              {automationsOpen ? (
                <button
                  type="button"
                  className="agents-unified-icon-btn"
                  aria-label={t('close')}
                  onClick={() => setAutomationsOpen(false)}
                >
                  <X size={13} aria-hidden="true" />
                </button>
              ) : null}
            </div>
          </div>
        ) : null}

        {activeTab === 'chat' && newRemoteHost && newRemoteDraft ? (
          <RemoteNewThreadComposer
            host={newRemoteHost}
            initialProject={newRemoteDraft.project}
            onOpenMobileThreads={compact ? () => openMobileThreads() : undefined}
            onCancel={() => setNewRemoteDraft(null)}
            onFocusHandoff={(deviceId, path, focus) => {
              const shown = newRemoteDraftRef.current;
              if (shown?.deviceId !== deviceId || shown.project !== newRemoteDraft.project) return;
              remoteFocusTokenRef.current += 1;
              setRemoteThreadFocusHandoff({
                deviceId,
                path,
                token: remoteFocusTokenRef.current,
                selectionStart: focus.selectionStart,
                selectionEnd: focus.selectionEnd,
              });
            }}
            onStarted={(deviceId, path) => {
              void refreshRemoteOverview();
              // (Another thread opened meanwhile stays: it may be written to.)
              const shown = newRemoteDraftRef.current;
              if (shown?.deviceId !== deviceId || shown.project !== newRemoteDraft.project) return;
              setNewRemoteDraft(null);
              setOpenedRemoteSummary(null);
              setActiveRemoteThread({ deviceId, path });
            }}
            onNotify={(message, tone) =>
              pushToast({
                id: `remote-start-${Date.now()}`,
                message,
                tone,
              })
            }
          />
        ) : activeTab === 'chat' && activeRemoteHost && activeRemoteThread ? (
          <RemoteThreadCanvas
            host={activeRemoteHost}
            path={activeRemoteThread.path}
            initialSummary={openedRemoteSummary}
            initialFocus={
              remoteThreadFocusHandoff &&
              remoteThreadFocusHandoff.deviceId === activeRemoteHost.deviceId &&
              remoteThreadFocusHandoff.path === activeRemoteThread.path
                ? remoteThreadFocusHandoff
                : null
            }
            compact={compact}
            onOpenMobileThreads={compact ? () => openMobileThreads() : undefined}
            onBack={() => setActiveRemoteThread(null)}
            onRefreshOverview={() => void refreshRemoteOverview()}
            onNotify={(message, tone) =>
              pushToast({
                id: `remote-thread-${Date.now()}`,
                message,
                tone,
              })
            }
          />
        ) : activeTab === 'chat' && activeThread && activeThreadIsEmptyDraft ? (
          renderDraftHero(false)
        ) : activeTab === 'chat' && activeThread ? (
          <ThreadCanvas>
            <div key="transcript" className="agents-transcript-wrap">
              <div
                ref={transcriptScrollRef}
                className="agents-transcript-scroll"
                onScroll={handleTranscriptScroll}
              >
                {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not */}
                <div
                  className="agents-transcript"
                  role="log"
                  aria-live="polite"
                  aria-relevant="additions"
                  onKeyDown={(e) => {
                    if (
                      e.key === 'Escape' &&
                      (activeAiStream?.threadId === activeThread.id ||
                        isLinkedAcpBusy ||
                        activeThread.state === 'working')
                    ) {
                      e.preventDefault();
                      void handleCancelActiveThreadTurn();
                    }
                  }}
                >
                  {activeThread.messages.map((msg, msgIdx) => {
                    const isLast =
                      msgIdx === activeThread.messages.length - 1 &&
                      activeAiStream?.threadId !== activeThread.id;
                    const precedingPrompt =
                      msgIdx > 0 && activeThread.messages[msgIdx - 1]?.role === 'user'
                        ? activeThread.messages[msgIdx - 1]!.text
                        : undefined;
                    const forkedChild = threads.find(
                      (th) =>
                        th.parentThreadId === activeThread.id && th.forkFromMessageId === msg.id,
                    );
                    // (Pictures another device sent with the message: shown, not named.)
                    const own = msg.role === 'user' ? splitChatPictures(msg.text) : null;
                    const userCopyText = own ? own.text : msg.text;
                    return msg.role === 'user' ? (
                      <div key={msg.id} className="t3-user-row">
                        <div className="agent-msg-user">
                          {own && own.pictures.length > 0 ? (
                            <OwnMessagePictures pictures={own.pictures} />
                          ) : null}
                          <UserPromptText
                            text={userCopyText}
                            canOpenFileLink={canOpenProjectFileLink}
                            onOpenFileLink={handleOpenProjectFileLink}
                          />
                        </div>
                        <div className="t3-user-row__meta">
                          {msg.timestamp ? (
                            <span className="t3-msg-timestamp">{msg.timestamp}</span>
                          ) : null}
                          <button
                            type="button"
                            className="asm-icon-btn"
                            aria-label={t('agentsCopyUserMessage')}
                            title={t('agentsCopyUserMessage')}
                            data-testid="chat-user-msg-copy"
                            onClick={() => {
                              void navigator.clipboard?.writeText(userCopyText).catch(() => {});
                              setCopiedMsgId(msg.id);
                              window.setTimeout(
                                () => setCopiedMsgId((cur) => (cur === msg.id ? null : cur)),
                                2000,
                              );
                            }}
                          >
                            {copiedMsgId === msg.id ? <Check size={13} /> : <Copy size={13} />}
                          </button>
                        </div>
                      </div>
                    ) : (
                      <article
                        key={msg.id}
                        className="agent-msg-assistant chat-msg"
                        data-testid={`chat-msg-${msg.id}`}
                        data-streaming="false"
                        data-last={isLast ? 'true' : 'false'}
                      >
                        <ChatWorklogSummary workLog={msg.workLog} />
                        <PluginTranscriptEvents events={msg.pluginEvents} />

                        <ChatThinking thinking={msg.thinking} streaming={false} />

                        {(() => {
                          const approval = msg.approval;
                          const anchorStepId =
                            approval && msg.plan
                              ? msg.plan.find((step) => step.status === 'waiting')?.id
                              : undefined;
                          const approvalCard = approval ? (
                            <AgentsApprovalCard
                              approval={approval}
                              onDecision={(decision) => decideThreadApproval(approval.id, decision)}
                            />
                          ) : null;
                          return (
                            <>
                              {msg.plan && msg.plan.length > 0 ? (
                                <AgentsPlanChecklist
                                  steps={msg.plan}
                                  renderAfterStep={(step) =>
                                    step.id === anchorStepId ? (
                                      <div className="agents-unified-approval-anchor">
                                        {approvalCard}
                                      </div>
                                    ) : null
                                  }
                                />
                              ) : null}
                              <div className="chat-msg__body">
                                <AgentMarkdown
                                  text={msg.text}
                                  testId="chat-msg-markdown"
                                  onOpenFile={handleOpenAgentFile}
                                  canOpenFileLink={canOpenProjectFileLink}
                                  onOpenFileLink={handleOpenProjectFileLink}
                                />
                              </div>
                              {anchorStepId ? null : approvalCard}
                            </>
                          );
                        })()}

                        {msg.proposedChanges && msg.proposedChanges.length > 0 ? (
                          <ChatChanges
                            changes={msg.proposedChanges}
                            onOpenPage={(pid) => void openPage(pid)}
                            onApply={(c, o) => applyAiProposedChange(activeThread.id, msg.id, c, o)}
                            onReject={(cid) => rejectAiProposedChange(activeThread.id, msg.id, cid)}
                            onApplyAll={async () => {
                              for (const c of msg.proposedChanges ?? []) {
                                if (c.status !== 'applied' && c.status !== 'rejected') {
                                  await applyAiProposedChange(activeThread.id, msg.id, c);
                                }
                              }
                            }}
                            onDismissAll={async () => {
                              for (const c of msg.proposedChanges ?? []) {
                                if (c.status !== 'applied' && c.status !== 'rejected') {
                                  await rejectAiProposedChange(activeThread.id, msg.id, c.id);
                                }
                              }
                            }}
                          />
                        ) : null}

                        {msg.question ? (
                          <ChatQuestionOptions
                            question={msg.question}
                            isLatest={isLast}
                            onAnswer={(ans) => void answerAiQuestion(activeThread.id, msg.id, ans)}
                          />
                        ) : null}

                        {msg.drawings?.map((d) => (
                          <ChatDrawingPreview
                            key={d.id}
                            drawing={d}
                            onSaveToNote={handleSaveDrawingToNote}
                          />
                        ))}

                        {forkedChild ? (
                          <button
                            type="button"
                            className="chat-fork-chip chat-fork-mark"
                            data-testid="chat-fork-mark"
                            onClick={() => handleSelectThread(forkedChild)}
                          >
                            <GitBranch size={11} aria-hidden="true" />
                            <span>{t('aiChatForkMark', { thread: forkedChild.title })}</span>
                          </button>
                        ) : null}

                        <div
                          className="chat-msg__actions"
                          role="toolbar"
                          aria-label={t('aiChatMessageActions')}
                        >
                          <button
                            type="button"
                            className="asm-icon-btn"
                            aria-label={t('aiChatCopy')}
                            title={t('aiChatCopy')}
                            data-testid="chat-msg-copy"
                            onClick={() => {
                              void navigator.clipboard?.writeText(msg.text).catch(() => {});
                              setCopiedMsgId(msg.id);
                              window.setTimeout(
                                () => setCopiedMsgId((cur) => (cur === msg.id ? null : cur)),
                                2000,
                              );
                            }}
                          >
                            {copiedMsgId === msg.id ? <Check size={14} /> : <Copy size={14} />}
                          </button>
                          <button
                            type="button"
                            className="asm-icon-btn"
                            aria-label={t('aiChatForkHere')}
                            title={t('aiChatForkHere')}
                            data-testid="chat-msg-fork"
                            onClick={() => void forkAgentThread(activeThread.id, msg.id)}
                          >
                            <GitBranch size={14} />
                          </button>
                          <button
                            type="button"
                            className="asm-icon-btn"
                            aria-label={t('agentsDelegateBtn')}
                            title={t('agentsDelegateTitle')}
                            data-testid={`msg-delegate-${msg.id}`}
                            onClick={() => openDelegate(activeThread, '', msg.id)}
                          >
                            <GitFork size={14} />
                          </button>
                          <button
                            type="button"
                            className="asm-icon-btn"
                            aria-label={t('aiChatReport')}
                            title={t('aiChatReport')}
                            data-testid="chat-msg-report"
                            onClick={() =>
                              openAiReportDialog({
                                responseText: msg.text,
                                promptText: precedingPrompt,
                                modelName: activeThread.model,
                                placeCode: 'chat',
                              })
                            }
                          >
                            <Flag size={14} />
                          </button>
                          {msg.timestamp ? (
                            <span className="t3-msg-timestamp">{msg.timestamp}</span>
                          ) : null}
                        </div>
                      </article>
                    );
                  })}

                  {(() => {
                    const isActiveStream = Boolean(
                      activeAiStream && activeAiStream.threadId === activeThread.id,
                    );
                    const hasLiveAcp = Boolean(
                      linkedThreadAcpSession &&
                        (isLinkedAcpBusy ||
                          linkedThreadAcpSession.pendingApprovals.length > 0 ||
                          (isActiveStream &&
                            ((linkedThreadAcpSession.activity?.plan?.length ?? 0) > 0 ||
                              (linkedThreadAcpSession.activity?.tools?.length ?? 0) > 0))),
                    );

                    if (!isActiveStream && !hasLiveAcp) {
                      return activeThread.state === 'working' ? (
                        <WorkingElapsedIndicator label={t('agentsAiWorkingLabel')} />
                      ) : null;
                    }

                    const rawPlan = linkedThreadAcpSession?.activity?.plan ?? [];
                    const mappedPlan: AgentPlanStep[] = rawPlan.map((entry, idx) => ({
                      id: `thread-acp-plan-${idx}`,
                      label: entry.content,
                      status:
                        entry.status === 'completed' || entry.status === 'done'
                          ? 'done'
                          : entry.status === 'waiting' || entry.status === 'waiting_approval'
                            ? 'waiting'
                            : entry.status === 'in_progress' || entry.status === 'active'
                              ? 'active'
                              : entry.status === 'failed' || entry.status === 'error'
                                ? 'failed'
                                : 'pending',
                    }));
                    const hasPendingApprovals = Boolean(
                      linkedThreadAcpSession && linkedThreadAcpSession.pendingApprovals.length > 0,
                    );
                    let livePlanSteps = mappedPlan;
                    if (
                      hasPendingApprovals &&
                      livePlanSteps.length > 0 &&
                      !livePlanSteps.some((step) => step.status === 'waiting')
                    ) {
                      const targetIdx = livePlanSteps.findIndex((step) => step.status === 'active');
                      const fallbackIdx =
                        targetIdx >= 0
                          ? targetIdx
                          : livePlanSteps.findIndex((step) => step.status !== 'done');
                      if (fallbackIdx >= 0) {
                        livePlanSteps = livePlanSteps.map((step, idx) =>
                          idx === fallbackIdx ? { ...step, status: 'waiting' } : step,
                        );
                      }
                    }
                    const liveAnchorStepId = hasPendingApprovals
                      ? livePlanSteps.find((step) => step.status === 'waiting')?.id
                      : undefined;
                    const liveApprovalNodes =
                      hasPendingApprovals && linkedThreadAcpSession
                        ? linkedThreadAcpSession.pendingApprovals.map((approval) =>
                            renderAcpApprovalCard(
                              approval,
                              (reqId, approved, optionId) =>
                                void handleRespondThreadAcpPermission(
                                  linkedThreadAcpSession.sessionId,
                                  reqId,
                                  approved,
                                  optionId,
                                ),
                              (approvalItem, decision) =>
                                decideLinkedAcpApproval(
                                  linkedThreadAcpSession.sessionId,
                                  approvalItem,
                                  decision,
                                ),
                            ),
                          )
                        : null;
                    const liveTools = linkedThreadAcpSession?.activity?.tools ?? [];
                    const indexedTools = liveTools.map((tool, idx) => ({ tool, idx }));
                    const completedTools = indexedTools.filter(({ tool }) =>
                      isAcpToolCompleted(tool.status || ''),
                    );
                    const activeTools = indexedTools.filter(
                      ({ tool }) => !isAcpToolCompleted(tool.status || ''),
                    );

                    const renderLiveToolRow = (
                      tool: AcpActivityDto['tools'][number],
                      idx: number,
                    ) => {
                      const toolKey = tool.id ?? `${tool.title}-${idx}`;
                      const completed = isAcpToolCompleted(tool.status || '');
                      const failed = isAcpToolFailed(tool.status || '');
                      const isOpen = acpToolOpenOverrides[toolKey] ?? !completed;
                      const parsedDiff = parseAcpToolDiff(tool);
                      const rawOutputLines = tool.output ? tool.output.split('\n') : [];
                      const outputTail =
                        rawOutputLines.length > 6 && !acpToolOpenOverrides[`${toolKey}:full`]
                          ? rawOutputLines.slice(-6).join('\n')
                          : tool.output ?? '';
                      const hasBody = Boolean(
                        parsedDiff || tool.output || (tool.paths && tool.paths.length > 0),
                      );
                      const defaultCard = (
                        <details
                          className={`acp-tool-call ${completed ? 'acp-tool-call--done' : failed ? 'acp-tool-call--failed' : 'acp-tool-call--running'}`}
                          data-testid={`acp-tool-call-${idx}`}
                          data-status={tool.status || tool.kind || t('agentsToolCallKindFallback')}
                          open={isOpen}
                        >
                          <summary
                            className="acp-tool-call__summary"
                            data-testid={`acp-tool-call-summary-${idx}`}
                            onClick={(e) => {
                              e.preventDefault();
                              setAcpToolOpenOverrides((prev) => ({
                                ...prev,
                                [toolKey]: !isOpen,
                              }));
                            }}
                          >
                            <BrulionIcon
                              name={isOpen ? 'chevron-down' : 'chevron-right'}
                              size={13}
                              className="acp-tool-call__chevron"
                              aria-hidden="true"
                            />
                            <Chip kind={completed ? 'done' : failed ? 'overdue' : 'agent'}>
                              {tool.status || tool.kind || t('agentsToolCallKindFallback')}
                            </Chip>
                            <span className="acp-tool-call__title">{tool.title}</span>
                            {tool.paths && tool.paths.length > 0 && !isOpen ? (
                              <code className="acp-tool-call__path-hint">{tool.paths[0]}</code>
                            ) : null}
                          </summary>
                          {hasBody ? (
                            <div className="acp-tool-call__body">
                              {tool.paths && tool.paths.length > 0 && !parsedDiff?.path ? (
                                <div className="acp-tool-call__paths">
                                  {tool.paths.map((p) => (
                                    <button
                                      key={p}
                                      type="button"
                                      className="acp-tool-call__path-link"
                                      onClick={() => handleOpenAgentFile(p)}
                                    >
                                      {p}
                                    </button>
                                  ))}
                                </div>
                              ) : null}
                              {parsedDiff ? (
                                <div
                                  className="acp-tool-call__diff"
                                  data-testid={`acp-tool-diff-${idx}`}
                                >
                                  {parsedDiff.path ? (
                                    <button
                                      type="button"
                                      className="acp-tool-call__path-link"
                                      onClick={() => handleOpenAgentFile(parsedDiff.path!)}
                                    >
                                      {parsedDiff.path}
                                    </button>
                                  ) : null}
                                  {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself */}
                                  <pre className="chat-diff" role="group" tabIndex={0}>
                                    {parsedDiff.lines.slice(0, 60).map((line, lIdx) => (
                                      <div
                                        key={`${toolKey}-d-${lIdx}`}
                                        className="chat-diff__line"
                                        data-kind={line.kind}
                                        data-sign={line.sign}
                                      >
                                        <span>{line.text}</span>
                                      </div>
                                    ))}
                                  </pre>
                                </div>
                              ) : tool.output ? (
                                <div className="acp-tool-call__output-wrap">
                                  <pre className="chat-diff acp-tool-call__output">
                                    {outputTail}
                                  </pre>
                                  {rawOutputLines.length > 6 ? (
                                    <button
                                      type="button"
                                      className="acp-tool-call__expand-btn voice-meta"
                                      onClick={() =>
                                        setAcpToolOpenOverrides((prev) => ({
                                          ...prev,
                                          [`${toolKey}:full`]: !prev[`${toolKey}:full`],
                                        }))
                                      }
                                    >
                                      {acpToolOpenOverrides[`${toolKey}:full`]
                                        ? t('close')
                                        : `+${rawOutputLines.length - 6}`}
                                    </button>
                                  ) : null}
                                </div>
                              ) : null}
                            </div>
                          ) : null}
                        </details>
                      );
                      return (
                        <ExtensionKeyedSlot
                          key={toolKey}
                          slot="agents.toolCard"
                          entryKey={(tool.kind || tool.title || '').trim().toLowerCase()}
                          params={{
                            tool: tool.title,
                            kind: tool.kind ?? '',
                            title: tool.title,
                            status: tool.status ?? '',
                            output: tool.output ?? '',
                            paths: tool.paths ?? [],
                          }}
                          fallback={defaultCard}
                        />
                      );
                    };

                    const livePlanAndTools = (
                      <>
                        {livePlanSteps.length > 0 ? (
                          <AgentsPlanChecklist
                            steps={livePlanSteps}
                            renderAfterStep={(step) =>
                              step.id === liveAnchorStepId && liveApprovalNodes ? (
                                <div
                                  className="agents-unified-approval-anchor"
                                  data-testid="agents-acp-approval-anchor"
                                >
                                  {liveApprovalNodes}
                                </div>
                              ) : null
                            }
                          />
                        ) : null}
                        {liveTools.length > 0 ? (
                          <div
                            className="acp-tool-calls agents-live-tools"
                            data-testid="agents-live-acp-tools"
                          >
                            {completedTools.length > 0 ? (
                              <div className="agents-live-tools__completed">
                                <button
                                  type="button"
                                  className="agents-live-tools__summary-btn"
                                  data-testid="agents-live-acp-tools-done-summary"
                                  aria-expanded={acpToolsDoneExpanded}
                                  onClick={() => setAcpToolsDoneExpanded((prev) => !prev)}
                                >
                                  <BrulionIcon
                                    name={acpToolsDoneExpanded ? 'chevron-down' : 'chevron-right'}
                                    size={13}
                                    aria-hidden="true"
                                  />
                                  <span>
                                    {tp('agentsToolsWorklogSummary', completedTools.length)}
                                  </span>
                                </button>
                                {acpToolsDoneExpanded ? (
                                  <div className="agents-live-tools__completed-list">
                                    {completedTools.map(({ tool, idx }) =>
                                      renderLiveToolRow(tool, idx),
                                    )}
                                  </div>
                                ) : null}
                              </div>
                            ) : null}
                            {activeTools.map(({ tool, idx }) => renderLiveToolRow(tool, idx))}
                          </div>
                        ) : null}
                      </>
                    );

                    if (isActiveStream && activeAiStream) {
                      const streamText =
                        activeAiStream.text || linkedThreadAcpSession?.streamingText || '';
                      const streamThinking =
                        activeAiStream.thinking || linkedThreadAcpSession?.streamingThoughts || '';
                      return (
                        <article
                          className="agent-msg-assistant chat-msg"
                          data-testid={`chat-msg-${activeAiStream.messageId}`}
                          data-streaming="true"
                          aria-busy="true"
                        >
                          <span className="sp-sr" role="status">
                            {t('aiChatStreamingAria')}
                          </span>
                          <ChatWorklog
                            steps={activeAiStream.toolSteps}
                            streaming={true}
                            startedAtMs={activeAiStream.startedAtMs}
                          />
                          <ChatThinking thinking={streamThinking} streaming={true} />
                          {livePlanAndTools}
                          <div className="chat-msg__body">
                            {streamText ? (
                              <AgentMarkdown
                                text={streamText}
                                streaming
                                onOpenFile={handleOpenAgentFile}
                                canOpenFileLink={canOpenProjectFileLink}
                                onOpenFileLink={handleOpenProjectFileLink}
                              />
                            ) : null}
                            <span
                              className="chat-caret"
                              data-testid="chat-caret"
                              aria-hidden="true"
                            />
                          </div>
                          {activeAiStream.proposedChanges.length > 0 ? (
                            <ChatChanges
                              changes={activeAiStream.proposedChanges}
                              streaming={true}
                              onOpenPage={(pid) => void openPage(pid)}
                              onApply={(c, o) =>
                                applyAiProposedChange(
                                  activeThread.id,
                                  activeAiStream.messageId,
                                  c,
                                  o,
                                )
                              }
                              onReject={(cid) =>
                                rejectAiProposedChange(
                                  activeThread.id,
                                  activeAiStream.messageId,
                                  cid,
                                )
                              }
                            />
                          ) : null}
                          {!liveAnchorStepId ? liveApprovalNodes : null}
                        </article>
                      );
                    }

                    return (
                      <article
                        className="agent-msg-assistant chat-msg agents-live-progress"
                        data-testid="chat-msg-acp-live"
                        data-streaming={isLinkedAcpBusy ? 'true' : 'false'}
                        aria-busy={isLinkedAcpBusy}
                      >
                        <span className="sp-sr" role="status">
                          {t('aiChatStreamingAria')}
                        </span>
                        <ChatThinking
                          thinking={linkedThreadAcpSession?.streamingThoughts ?? ''}
                          streaming={isLinkedAcpBusy}
                        />
                        {livePlanAndTools}
                        {linkedThreadAcpSession?.streamingText ? (
                          <div className="chat-msg__body">
                            <AgentMarkdown
                              text={linkedThreadAcpSession.streamingText}
                              streaming={isLinkedAcpBusy}
                              onOpenFile={handleOpenAgentFile}
                              canOpenFileLink={canOpenProjectFileLink}
                              onOpenFileLink={handleOpenProjectFileLink}
                            />
                            {isLinkedAcpBusy ? (
                              <span
                                className="chat-caret"
                                data-testid="chat-caret"
                                aria-hidden="true"
                              />
                            ) : null}
                          </div>
                        ) : isLinkedAcpBusy ? (
                          <WorkingElapsedIndicator label={t('agentsAiWorkingLabel')} />
                        ) : null}
                        {!liveAnchorStepId ? liveApprovalNodes : null}
                      </article>
                    );
                  })()}
                </div>
              </div>

              {showScrollToBottom ? (
                <button
                  type="button"
                  className="t3-scroll-bottom-btn"
                  data-testid="agents-scroll-bottom-btn"
                  aria-label={t('agentsScrollToBottom')}
                  title={t('agentsScrollToBottom')}
                  onClick={scrollTranscriptToBottom}
                >
                  <ArrowDown size={15} aria-hidden="true" />
                </button>
              ) : null}
            </div>

            {renderFloatingComposer()}
          </ThreadCanvas>
        ) : activeTab === 'chat' ? (
          renderDraftHero(true)
        ) : null}

        {activeTab === 'usage' ? (
          <div className="acp-panel-scroll agents-acp-panel" data-testid="acp-usage-limits-panel">
            {!nativeTauri ? (
              <div className="acp-notice">{t('acpDesktopOnlyNotice')}</div>
            ) : null}

            <section className="acp-card" data-testid="acp-usage-section">
              <div className="acp-card__head">
                <div>
                  <h2 className="acp-card__title">
                    <BrulionIcon name="gauge" size={16} />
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
                    icon={<BrulionIcon name="refresh-cw" size={13} />}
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
                    <BrulionIcon name="clock" size={16} />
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
          <div className="acp-panel-scroll agents-acp-panel" data-testid="acp-secret-devices-panel">
            {!nativeTauri ? (
              <div className="acp-notice">{t('acpDesktopOnlyNotice')}</div>
            ) : null}

            {platform === 'android' ? (
              <AcpDevicesPanel
                devicesState={devicesState}
                devicesBusy={devicesBusy}
                devicesError={devicesError}
                publishLinks={publishLinks}
                prefilledOffer={prefilledPairOffer}
                onConsumePrefilledOffer={() => setPrefilledPairOffer(null)}
                onRefresh={refreshRemoteDevices}
                onStateChange={setDevicesState}
                onPaired={() => void refreshRemoteOverview()}
              />
            ) : null}

            <section className="acp-card" data-testid="acp-secret-drop-card">
              <div className="acp-card__head">
                <div>
                  <h2 className="acp-card__title">
                    <BrulionIcon name="key-round" size={16} />
                    <span>{t('acpSecretDropTitle')}</span>
                  </h2>
                  <p className="acp-card__subtitle">{t('acpSecretDropSubtitle')}</p>
                </div>
                {secretDrops.length > 0 ? (
                  <Button
                    type="button"
                    variant="danger"
                    size="sm"
                    icon={<BrulionIcon name="trash-2" size={13} />}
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
                    icon={<BrulionIcon name="key-round" size={14} />}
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
                            icon={<BrulionIcon name="trash-2" size={13} />}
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
                            icon={<BrulionIcon name="copy" size={12} />}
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

            <AcpSharePanel />

            {platform !== 'android' ? (
              <AcpDevicesPanel
                devicesState={devicesState}
                devicesBusy={devicesBusy}
                devicesError={devicesError}
                publishLinks={publishLinks}
                prefilledOffer={prefilledPairOffer}
                onConsumePrefilledOffer={() => setPrefilledPairOffer(null)}
                onRefresh={refreshRemoteDevices}
                onStateChange={setDevicesState}
                onPaired={() => void refreshRemoteOverview()}
              />
            ) : null}
          </div>
        ) : null}
          </div>

          {diffOpen ? (
            <aside
              className="agents-unified-diff"
              data-testid="agents-diff-panel"
              aria-label={t('agentsUnifiedDiffPanelTitle')}
            >
              <div className="agents-unified-dock__head">
                <span className="agents-unified-dock__title">
                  <BrulionIcon name="file-diff" size={14} />
                  <span>{t('agentsUnifiedDiffPanelTitle')}</span>
                  {nativeDiffReady && codeWs.activeProject ? (
                    <span className="voice-meta agents-unified-dock__sub">{codeWs.activeProject.name}</span>
                  ) : null}
                </span>
                <button
                  type="button"
                  className="agents-unified-icon-btn"
                  aria-label={t('agentsUnifiedDiffClose')}
                  data-testid="agents-diff-close"
                  onClick={toggleDiffDock}
                >
                  <BrulionIcon name="x" size={14} />
                </button>
              </div>
              <div className="agents-unified-dock__body">
                {nativeTauri ? (
                  <CodeRightPanel
                    ws={codeWs}
                    activeTab={rightDockTab}
                    onTabChange={setRightDockTab}
                    onOpenTerminal={() => setTerminalOpen(true)}
                    onSelectThreadPath={handleSelectThreadPath}
                  />
                ) : (
                  <>
                    {threadChangedFiles.length > 0 ? (
                      <ul className="agents-unified-diff__files" data-testid="agents-diff-files">
                        {threadChangedFiles.map((file) => (
                          <li key={file} className="agents-unified-diff__file" data-testid="agents-diff-file">
                            <BrulionIcon name="file-diff" size={13} />
                            <span>{file}</span>
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="agents-unified-empty voice-meta">{t('agentsUnifiedDiffEmpty')}</p>
                    )}
                    {legacyProjects.length > 0 ? (
                      <LegacyProjectsFallback />
                    ) : (
                      <p className="agents-unified-dock__hint voice-meta">
                        {t('agentsUnifiedDesktopOnlyHint')}
                      </p>
                    )}
                  </>
                )}
              </div>
            </aside>
          ) : null}
        </div>

        {terminalOpen ? (
          <section
            className="agents-unified-terminal"
            data-testid="agents-terminal-dock"
            aria-label={t('agentsUnifiedTerminalDockTitle')}
          >
            <div className="agents-unified-dock__head">
              <span className="agents-unified-dock__title">
                <BrulionIcon name="terminal" size={14} />
                <span>{t('agentsUnifiedTerminalDockTitle')}</span>
                {nativeDiffReady && codeWs.activeProject ? (
                  <span className="voice-meta agents-unified-dock__sub">{codeWs.activeProject.rootPath}</span>
                ) : null}
              </span>
              <button
                type="button"
                className="agents-unified-icon-btn"
                aria-label={t('agentsUnifiedTerminalClose')}
                data-testid="agents-terminal-close"
                onClick={() => setTerminalOpen(false)}
              >
                <BrulionIcon name="x" size={14} />
              </button>
            </div>
            <div className="agents-unified-dock__body">
              {nativeDiffReady ? (
                <CodeTerminalPanel ws={codeWs} onOpenFile={handleOpenAgentFile} />
              ) : (
                <p className="agents-unified-dock__hint voice-meta">
                  {nativeTauri ? t('agentsUnifiedDiffNoProject') : t('agentsUnifiedDesktopOnlyHint')}
                </p>
              )}
            </div>
          </section>
        ) : null}
      </div>

      <Modal
        open={mobileThreadsSheetOpen}
        onClose={() => setMobileThreadsOpen(false)}
        bare
        backdropClassName="agents-mobile-threads-scrim"
        className="agents-mobile-threads-sheet"
        ariaLabel={t('agentsMobileThreadsTitle')}
        testId="agents-mobile-threads-sheet"
        dialogRef={mobileThreadsSheetRef}
        returnFocusTo={mobileThreadsTriggerRef.current}
        initialFocus="none"
      >
            <div className="mobile-sheet-handle" aria-hidden="true" />
            <div className="agents-mobile-threads-sheet__head">
              <span className="agents-mobile-threads-sheet__title">
                {t('agentsMobileThreadsTitle')}
              </span>
              <Button
                variant="icon"
                data-testid="agents-mobile-threads-close"
                aria-label={t('close')}
                onClick={() => setMobileThreadsOpen(false)}
                icon={<BrulionIcon name="x" size={18} />}
              />
            </div>

            <div className="t3-mobile-sheet-search">
              <AgentsSidebarSearch
                value={threadSearch}
                onChange={setThreadSearch}
                testId="agents-mobile-search"
              />
            </div>

            <div className="agents-mobile-threads-sheet__scroll">
              <div className="agents-mobile-threads-sheet__section">
                <div className="agents-mobile-threads-sheet__label">
                  <span>{t('agentsUnifiedSectionProjects')}</span>
                  <span className="voice-meta">
                    {projectThreads.length + remoteProjectsList.length}
                  </span>
                </div>
                <div className="agents-mobile-threads-sheet__card">
                  {renderProjectFolders(true)}
                  {remoteProjectsList
                    .filter(
                      ({ host, project }) =>
                        !normalizedThreadSearch ||
                        project.name.toLowerCase().includes(normalizedThreadSearch) ||
                        host.name.toLowerCase().includes(normalizedThreadSearch),
                    )
                    .map(({ host, project }) => (
                      <button
                        key={`mobile-remote-proj-${host.deviceId}-${project.id}`}
                        type="button"
                        className="agents-unified-project-row agents-remote-project-row"
                        data-testid={`agents-mobile-remote-project-${host.deviceId}-${project.id}`}
                        onClick={() => openNewRemoteThread(host.deviceId, project.id)}
                      >
                        <BrulionIcon name="folder" size={14} />
                        <span className="agents-unified-project-row__name">{project.name}</span>
                        <span className="agents-remote-project-row__host voice-meta">
                          {t('agentsRemoteProjectTag', { device: host.name })}
                        </span>
                      </button>
                    ))}
                  {renderThreadTree(orphanProjectThreads)}
                  {scratchThreads.length > 0 ? renderThreadTree(scratchThreads) : null}
                  <button
                    type="button"
                    className="agents-unified-new-row"
                    data-testid="agents-mobile-new-project-thread-btn"
                    onClick={() => {
                      setMobileThreadsOpen(false);
                      void startNewProjectThread();
                    }}
                  >
                    <BrulionIcon name="plus" size={14} />
                    <span>{t('agentsUnifiedNewProjectThread')}</span>
                  </button>
                  <button
                    type="button"
                    className="agents-unified-new-row"
                    data-testid="agents-mobile-new-scratch-thread-btn"
                    onClick={() => {
                      setMobileThreadsOpen(false);
                      void startNewScratchThread();
                    }}
                  >
                    <Terminal size={13} aria-hidden="true" />
                    <span>{t('agentsNewScratchThreadBtn')}</span>
                  </button>
                </div>
              </div>

              <div
                className="agents-mobile-threads-sheet__section"
                data-testid="agents-mobile-devices-section"
              >
                <div className="agents-mobile-threads-sheet__label">
                  <span>{t('agentsUnifiedSectionDevices')}</span>
                  <div className="agents-mobile-threads-sheet__label-actions">
                    <span className="voice-meta">
                      {sidebarDevices.filter((d) => d.online).length}
                    </span>
                    <button
                      type="button"
                      className="agents-mobile-threads-sheet__manage-btn"
                      data-testid="agents-mobile-manage-devices-btn"
                      aria-label={t('agentsUnifiedManageDevices')}
                      onClick={() => {
                        setMobileThreadsOpen(false);
                        openAgentsTab('security');
                      }}
                    >
                      <BrulionIcon name="sliders-horizontal" size={14} />
                    </button>
                  </div>
                </div>
                <div className="agents-mobile-threads-sheet__card">
                  {sidebarDevices.length === 0 ? (
                    <p className="agents-unified-empty voice-meta">{t('agentsUnifiedDevicesEmpty')}</p>
                  ) : (
                    sidebarDevices.map((dev) => {
                      const remoteHost = remoteHostMap.get(dev.id) ?? null;
                      const filteredRemoteChats = remoteHost
                        ? remoteHost.chats
                            .map((chat, idx) => ({ chat, idx }))
                            .filter(({ chat }) => matchesRemoteChatSearch(remoteHost, chat))
                        : [];
                      const showOnlineGroup = Boolean(remoteHost && remoteHost.online);
                      const showOfflineCachedGroup = Boolean(
                        remoteHost && !remoteHost.online && filteredRemoteChats.length > 0,
                      );
                      const offlineLastSeen =
                        remoteHost && !remoteHost.online
                          ? formatLastSeen(remoteHost.lastSeen, language)
                          : '';
                      return (
                        <div key={dev.id} className="agents-device-group">
                          {renderDeviceRow(dev, 'agents-mobile', () => {
                            setTargetDeviceId((prev) => (prev === dev.id ? null : dev.id));
                            if (!remoteHost?.online && filteredRemoteChats.length === 0) {
                              setMobileThreadsOpen(false);
                            }
                          })}
                          {showOnlineGroup && remoteHost ? (
                            <div
                              className="agents-remote-device-threads"
                              data-testid={`agents-mobile-remote-threads-${dev.id}`}
                            >
                              {!remoteHost.appAvailable ? (
                                <p className="agents-unified-empty">
                                  {t('agentsRemoteAppClosed', { device: remoteHost.name })}
                                </p>
                              ) : (
                                <>
                                  {filteredRemoteChats.map(({ chat, idx }) =>
                                    renderRemoteThreadRow(remoteHost, chat, idx),
                                  )}
                                  {canStartOn(remoteHost) ? (
                                    <button
                                      type="button"
                                      className="agents-unified-new-row"
                                      data-testid={`agents-mobile-remote-new-${dev.id}`}
                                      onClick={() => openNewRemoteThread(dev.id)}
                                    >
                                      <BrulionIcon name="plus" size={13} />
                                      <span>
                                        {t('agentsRemoteNewThread', { device: remoteHost.name })}
                                      </span>
                                    </button>
                                  ) : null}
                                </>
                              )}
                            </div>
                          ) : showOfflineCachedGroup && remoteHost ? (
                            <div
                              className="agents-remote-device-threads agents-remote-device-threads--offline"
                              data-testid={`agents-mobile-remote-threads-${dev.id}`}
                              data-offline="true"
                            >
                              <div className="agents-remote-offline-badge voice-meta">
                                <span>{t('agentsRemoteOfflineCached')}</span>
                                {offlineLastSeen ? (
                                  <span>
                                    {' '}
                                    · {t('agentsPublishedLastSeen', { time: offlineLastSeen })}
                                  </span>
                                ) : null}
                              </div>
                              {filteredRemoteChats.map(({ chat, idx }) =>
                                renderRemoteThreadRow(remoteHost, chat, idx),
                              )}
                            </div>
                          ) : null}
                        </div>
                      );
                    })
                  )}
                  <button
                    type="button"
                    className="agents-unified-new-row"
                    data-testid="agents-mobile-connect-computer-btn"
                    onClick={() => {
                      setMobileThreadsOpen(false);
                      openAgentsTab('security');
                    }}
                  >
                    <BrulionIcon name="laptop" size={14} />
                    <span>{t('acpConnectComputerBtn')}</span>
                  </button>
                </div>
              </div>

              <div className="agents-mobile-threads-sheet__section">
                <div className="agents-mobile-threads-sheet__label">
                  <span>{t('agentsUnifiedSectionNotes')}</span>
                  <span className="voice-meta">{noteThreads.length}</span>
                </div>
                <div className="agents-mobile-threads-sheet__card">
                  {noteThreads.length === 0 ? (
                    <p className="agents-unified-empty voice-meta">{t('agentsUnifiedNotesEmpty')}</p>
                  ) : (
                    renderThreadTree(noteThreads)
                  )}
                  <button
                    type="button"
                    className="agents-unified-new-row"
                    onClick={() => {
                      setMobileThreadsOpen(false);
                      void startNewThread();
                    }}
                  >
                    <BrulionIcon name="plus" size={14} />
                    <span>{t('agentsUnifiedNewNoteThread')}</span>
                  </button>
                </div>
              </div>

              <div className="agents-mobile-threads-sheet__section">
                <div
                  className="t3-mobile-utility-tabs"
                  role="tablist"
                  aria-label={t('agentsTabsAria')}
                  data-testid="agents-mobile-utility-tabs"
                >
                  {(
                    [
                      { id: 'chat' as const, label: t('agentsTabChat'), Icon: MessageSquare },
                      { id: 'usage' as const, label: t('agentsTabUsageLimits'), Icon: Gauge },
                      { id: 'security' as const, label: t('agentsTabSecretDevices'), Icon: KeyRound },
                    ] as const
                  ).map(({ id, label, Icon }) => (
                    <button
                      key={id}
                      type="button"
                      role="tab"
                      aria-selected={activeTab === id}
                      data-testid={`agents-mobile-tab-${id}`}
                      className={`t3-mobile-utility-tab ${activeTab === id ? 't3-mobile-utility-tab--active' : ''}`.trim()}
                      onClick={() => {
                        openAgentsTab(id);
                        setMobileThreadsOpen(false);
                      }}
                    >
                      <Icon size={14} aria-hidden="true" />
                      <span>{label}</span>
                    </button>
                  ))}
                </div>
              </div>

              {nativeTauri ? (
                <div className="agents-mobile-threads-sheet__foot">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    icon={<Wrench size={13} aria-hidden="true" />}
                    data-testid="agents-mobile-manage-acp-btn"
                    onClick={() => {
                      setMobileThreadsOpen(false);
                      setAcpManagerOpen(true);
                    }}
                  >
                    {t('agentsManageAcpAgents')}
                  </Button>
                </div>
              ) : null}
            </div>
      </Modal>

      <AcpAgentsManagerModal
        open={acpManagerOpen}
        onClose={() => setAcpManagerOpen(false)}
        agents={acpAgents}
        activeSessions={activeManagerSessions}
        selectedAgentId={effectiveAgentId ?? selectedAgentId}
        onSelectAgent={(agentId) => {
          const matched = acpAgents.find((a) => a.id === agentId);
          setSelectedAgentId(agentId);
          setTargetDeviceId(null);
          if (matched) {
            setSelectedModel({
              label: matched.name,
              modelId: matched.name,
              agentId: matched.id,
            });
          } else {
            setSelectedModel({
              label: agentId,
              modelId: agentId,
              agentId,
            });
          }
          if (acpSetupNotice) {
            clearAcpSetupNotice();
          }
        }}
        onAgentsChanged={(nextAgents) => {
          setAcpAgents(nextAgents);
          const preferred = pickPreferredInstalledAgent(nextAgents);
          if (preferred) {
            setSelectedAgentId((prev) =>
              nextAgents.some((a) => a.id === prev && a.installed) ? prev : preferred.id,
            );
            if (acpSetupNotice) {
              clearAcpSetupNotice();
            }
          }
        }}
        onStopSession={(sid) => void handleStopManagerSession(sid)}
        onOpenDevices={nativeTauri ? () => openAgentsTab('security') : undefined}
        nativeTauri={nativeTauri}
      />

      {delegateModal ? (
        <AcpDelegateModal
          open
          onClose={closeDelegate}
          onPrompt={(text) => {
            const { title: name } = delegateModal.parent;
            if (delegatePlaceRef.current) {
              updatePromptDraft(delegatePlaceRef.current, () => ({ text, name }));
            }
          }}
          parentThread={delegateModal.parent}
          fromMessageId={delegateModal.fromMessageId}
          initialPrompt={delegateModal.initialPrompt}
          agents={acpAgents}
          defaultAgentId={undefined}
          branches={(codeWs.gitStatus.branches ?? []).map((b) => b.name)}
          isCodeProject={!isNotesThread(delegateModal.parent) && !isScratchThread(delegateModal.parent)}
          onSubmit={handleDelegateSubmit}
        />
      ) : null}

      <Menu
        open={menuThread !== null}
        onClose={threadMenu.close}
        anchor={threadMenu.menuState ? { x: threadMenu.menuState.x, y: threadMenu.menuState.y } : null}
        returnFocusTo={threadMenu.menuState?.returnFocusTo ?? null}
        closeOnWindowChange
        aria-label={t('ctxThreadMenuAria', { title: menuThread?.title ?? '' })}
        entries={threadMenuEntries}
        itemTestIdPrefix="agents-thread-ctx-"
        testId="agents-thread-context-menu"
        qaName="agents-thread-context-menu"
      />
    </div>
  );
}
