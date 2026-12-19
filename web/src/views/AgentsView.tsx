import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  Code2,
  Copy,
  Flag,
  Folder,
  FolderGit2,
  Gauge,
  GitBranch,
  GitFork,
  KeyRound,
  Layers,
  MessageSquare,
  Mic,
  PanelBottom,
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
import { useCallback, useEffect, useRef, useState, type CSSProperties, type FormEvent } from 'react';
import { Badge, BrulionIcon, Button, Chip, Kbd, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  acpDevicesManage,
  acpDiscoverAgents,
  acpDevicePublishStatus,
  acpRemoteOverview,
  acpSessionCancel,
  acpSessionPoll,
  acpSessionRespondPermission,
  acpSessionResumeQueue,
  acpSessionSend,
  acpSessionSetOption,
  acpSessionStart,
  acpSessionStop,
  acpThreadSession,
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
  type AcpActivityDto,
  type AcpAgentInfoDto,
  type AcpApprovalRequestDto,
  type AcpCapabilitiesDto,
  type AcpDevicesManageDto,
  type AcpEventDto,
  type AcpMessageDto,
  type AcpSessionInfoDto,
  type AgentDrawingPreview,
  type AgentLimitsStatusDto,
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
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { CodeBlockView } from '@/shell/OfmBlocks';
import { useAppStore } from '@/store/appStore';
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
import {
  CodeChangesPanel,
  CodeTerminalPanel,
  CodeWorkspaceBody,
  LegacyProjectsFallback,
  useCodeWorkspace,
} from './CodeView';
import { AcpDevicesPanel } from './AcpDevicesPanel';
import { AcpSharePanel, AcpTargetPicker } from './AcpSharePanel';
import { RemoteNewThreadComposer, RemoteThreadCanvas } from './RemoteThreadCanvas';
import { OwnMessagePictures } from './RemoteThreadPictures';
import { splitChatPictures } from './remotePictures';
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
import { InlineConfirm } from './SettingsM7Primitives';
import '@/styles/views/AgentsView.css';

type AgentsPanelTab = 'chat' | 'acp' | 'usage' | 'security';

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

/** Main canvas of the unified Agents screen: a thread conversation or the full Code workspace. */
type AgentsMainView = 'thread' | 'code';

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

function AcpMarkdownBody({
  text,
  testId = 'acp-msg-markdown',
}: {
  text: string;
  testId?: string;
}) {
  const parts: Array<{ kind: 'text' | 'code'; content: string; lang?: string }> = [];
  const fenceRe = /```([^\n`]*)\n([\s\S]*?)```/g;
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = fenceRe.exec(text)) !== null) {
    if (m.index > last) {
      parts.push({ kind: 'text', content: text.slice(last, m.index) });
    }
    parts.push({ kind: 'code', lang: (m[1] ?? '').trim() || 'text', content: m[2] ?? '' });
    last = fenceRe.lastIndex;
  }
  if (last < text.length) {
    parts.push({ kind: 'text', content: text.slice(last) });
  }
  if (parts.length === 0) return <div className="acp-msg-body">{text}</div>;

  type TextBlock =
    | { kind: 'blank' }
    | { kind: 'heading'; level: number; text: string }
    | { kind: 'ul'; items: string[] }
    | { kind: 'ol'; items: string[] }
    | { kind: 'line'; text: string };

  const parseBlocks = (content: string): TextBlock[] => {
    const out: TextBlock[] = [];
    for (const rawLine of content.split('\n')) {
      const trimmed = rawLine.trim();
      if (!trimmed) {
        if (out.length > 0 && out[out.length - 1]!.kind !== 'blank') {
          out.push({ kind: 'blank' });
        }
        continue;
      }
      const headingMatch = /^(#{1,4})\s+(.+)$/.exec(trimmed);
      if (headingMatch) {
        out.push({ kind: 'heading', level: headingMatch[1]!.length, text: headingMatch[2]! });
        continue;
      }
      const ulMatch = /^[-*+]\s+(.+)$/.exec(trimmed);
      if (ulMatch) {
        const prev = out[out.length - 1];
        if (prev && prev.kind === 'ul') {
          prev.items.push(ulMatch[1]!);
        } else {
          out.push({ kind: 'ul', items: [ulMatch[1]!] });
        }
        continue;
      }
      const olMatch = /^\d+[.)]\s+(.+)$/.exec(trimmed);
      if (olMatch) {
        const prev = out[out.length - 1];
        if (prev && prev.kind === 'ol') {
          prev.items.push(olMatch[1]!);
        } else {
          out.push({ kind: 'ol', items: [olMatch[1]!] });
        }
        continue;
      }
      out.push({ kind: 'line', text: rawLine });
    }
    return out;
  };

  return (
    <div className="acp-msg-body t3-prose" data-testid={testId}>
      {parts.map((part, pIdx) => {
        if (part.kind === 'code') {
          return (
            <CodeBlockView
              key={`code-${pIdx}`}
              language={part.lang || 'text'}
              code={part.content.replace(/\n$/, '')}
            />
          );
        }
        const blocks = parseBlocks(part.content);
        return (
          <div key={`txt-${pIdx}`} className="acp-msg-md-lines">
            {blocks.map((block, bIdx) => {
              if (block.kind === 'blank') {
                return <div key={bIdx} className="t3-prose__gap" />;
              }
              if (block.kind === 'heading') {
                return (
                  <div
                    key={bIdx}
                    className={`t3-prose__heading t3-prose__heading--h${Math.min(4, block.level)}`}
                  >
                    <InlineMarkdown text={block.text} />
                  </div>
                );
              }
              if (block.kind === 'ul') {
                return (
                  <ul key={bIdx} className="t3-prose__list t3-prose__list--ul">
                    {block.items.map((item, iIdx) => (
                      <li key={iIdx}>
                        <InlineMarkdown text={item} />
                      </li>
                    ))}
                  </ul>
                );
              }
              if (block.kind === 'ol') {
                return (
                  <ol key={bIdx} className="t3-prose__list t3-prose__list--ol">
                    {block.items.map((item, iIdx) => (
                      <li key={iIdx}>
                        <InlineMarkdown text={item} />
                      </li>
                    ))}
                  </ol>
                );
              }
              return (
                <div key={bIdx} className="t3-prose__line">
                  <InlineMarkdown text={block.text} />
                </div>
              );
            })}
          </div>
        );
      })}
    </div>
  );
}

/** Renders user prompt text with inline markdown (backtick code, bold, links) while preserving newlines. */
function UserPromptText({ text }: { text: string }) {
  const lines = text.split('\n');
  return (
    <div className="t3-user-bubble__text">
      {lines.map((line, idx) => (
        <div key={idx} className="t3-user-bubble__line">
          {line.length > 0 ? <InlineMarkdown text={line} /> : '\u00A0'}
        </div>
      ))}
    </div>
  );
}

/** Quiet T3 Code elapsed timer shown while an agent turn is working. */
function WorkingElapsedIndicator({ label }: { label: string }) {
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
      <span className="t3-working-row__dot" aria-hidden="true" />
      <span className="t3-working-row__label">{label}</span>
      {elapsedSec > 0 ? (
        <span className="t3-working-row__timer">{elapsedSec}s</span>
      ) : null}
    </div>
  );
}

export interface AgentsViewProps {
  compact?: boolean;
  /** Wave 13B: `projects` opens the unified screen straight in Code / Project mode. */
  initialScope?: AgentsScope;
}

function isScratchThread(thread: AgentThread): boolean {
  return (
    thread.mode !== 'notes' &&
    (thread.envMode === 'scratch' || thread.project.trim().toLowerCase() === 'scratch')
  );
}

function isNotesThread(thread: AgentThread): boolean {
  return thread.mode === 'notes';
}

export function AgentsView({ compact = false, initialScope = 'notes' }: AgentsViewProps) {
  const { t, language } = useI18n();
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
  const applyAiProposedChange = useAppStore((s) => s.applyAiProposedChange);
  const rejectAiProposedChange = useAppStore((s) => s.rejectAiProposedChange);
  const answerAiQuestion = useAppStore((s) => s.answerAiQuestion);
  const openAiReportDialog = useAppStore((s) => s.openAiReportDialog);
  const openPage = useAppStore((s) => s.openPage);
  const activePage = useAppStore((s) => s.activePage);
  const savePageContent = useAppStore((s) => s.savePageContent);
  const captureToToday = useAppStore((s) => s.captureToToday);
  const pendingPairOffer = useAppStore((s) => s.pendingPairOffer);
  const setPendingPairOffer = useAppStore((s) => s.setPendingPairOffer);
  const startDictation = useAppStore((s) => s.startDictation);
  // No microphone permission on Android (docs/PRIVACY.md): the keyboard's own dictation stays.
  const canDictate = useAppStore((s) => s.platform !== 'android');

  const [renamingThreadId, setRenamingThreadId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const [confirmDeleteThreadId, setConfirmDeleteThreadId] = useState<string | null>(null);
  const [copiedMsgId, setCopiedMsgId] = useState<string | null>(null);

  const [activeTab, setActiveTab] = useState<AgentsPanelTab>('chat');
  const [draft, setDraft] = useState('');
  const [quickRunningId, setQuickRunningId] = useState<string | null>(null);
  const [mobileThreadsOpen, setMobileThreadsOpen] = useState(false);
  const nativeTauri = isTauriRuntime();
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

  useAndroidBackHandler(Boolean(compact && mobileThreadsOpen), BACK_PRIORITY.MODAL, () => {
    setMobileThreadsOpen(false);
  });

  useEffect(() => {
    if (!compact || !mobileThreadsOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setMobileThreadsOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [compact, mobileThreadsOpen]);

  // ACP-first Coding & Notes Agents state
  const [acpAgents, setAcpAgents] = useState<AcpAgentInfoDto[]>([]);
  const [acpDiscovering, setAcpDiscovering] = useState(false);
  const [acpDiscoveredOnce, setAcpDiscoveredOnce] = useState(false);
  const [acpManagerOpen, setAcpManagerOpen] = useState(false);
  const [selectedAgentId, setSelectedAgentId] = useState('');
  const [acpWorkingDir, setAcpWorkingDir] = useState('');
  const acpWorkingDirInitRef = useRef<string | null>(null);
  const [acpCustomCommand, setAcpCustomCommand] = useState('');
  const [acpManualNotesAccess, setAcpManualNotesAccess] = useState(false);
  const [acpSessionId, setAcpSessionId] = useState<string | null>(null);
  const [acpSessionAgentName, setAcpSessionAgentName] = useState('');
  const [acpSessionStatus, setAcpSessionStatus] = useState<string>('stopped');
  const [acpSessionNotesAccess, setAcpSessionNotesAccess] = useState(false);
  const [acpCapabilities, setAcpCapabilities] = useState<AcpCapabilitiesDto | null>(null);
  const [acpMessages, setAcpMessages] = useState<AcpMessageDto[]>([]);
  const [acpApprovals, setAcpApprovals] = useState<AcpApprovalRequestDto[]>([]);
  const [acpActivity, setAcpActivity] = useState<AcpActivityDto | null>(null);
  const [acpSessionError, setAcpSessionError] = useState<string | null>(null);
  const [acpStarting, setAcpStarting] = useState(false);
  const [acpPromptDraft, setAcpPromptDraft] = useState('');
  const [acpSending, setAcpSending] = useState(false);
  const [acpResolvingPermId, setAcpResolvingPermId] = useState<string | null>(null);
  const [acpSetupExpanded, setAcpSetupExpanded] = useState(false);
  const [acpToolOpenOverrides, setAcpToolOpenOverrides] = useState<Record<string, boolean>>({});
  const [busyAcpOptionId, setBusyAcpOptionId] = useState<string | null>(null);
  const [threadAcpSession, setThreadAcpSession] = useState<{
    threadId: string;
    sessionId: string;
    agentId?: string;
    agentName: string;
    status: string;
    notesAccess?: boolean;
    workingDir?: string;
    worktreePath?: string;
    branch?: string;
    acpSessionId?: string;
    streamingText: string;
    streamingThoughts: string;
    pendingApprovals: AcpApprovalRequestDto[];
    sessionInfo: AcpSessionInfoDto | null;
    queuedPrompts: string[];
    queueHeld: boolean;
    activity: AcpActivityDto | null;
    error: string | null;
  } | null>(null);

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

  // Wave 13B / T3 Code + ACP-first state
  const [scope, setScope] = useState<AgentsScope>(initialScope);
  const [mainView, setMainView] = useState<AgentsMainView>(
    initialScope === 'projects' ? 'code' : 'thread',
  );
  const [diffOpen, setDiffOpen] = useState(false);
  const [terminalOpen, setTerminalOpen] = useState(false);
  const [selectedModel, setSelectedModel] = useState<{
    label: string;
    modelId: string;
    agentId?: string;
    deviceId?: string;
  } | null>(null);
  const [targetDeviceId, setTargetDeviceId] = useState<string | null>(null);
  const [legacyActiveProjectId, setLegacyActiveProjectId] = useState<string | null>(null);
  const [threadSearch, setThreadSearch] = useState('');
  const [collapsedProjects, setCollapsedProjects] = useState<Record<string, boolean>>({});
  const [automationsOpen, setAutomationsOpen] = useState(false);
  const [composerModeOverride, setComposerModeOverride] = useState<'t3code' | 'notes' | null>(null);
  const [draftNotesAccess, setDraftNotesAccess] = useState(false);
  const [notesAccessBusy, setNotesAccessBusy] = useState(false);
  const [envMode, setEnvMode] = useState<'local' | 'worktree' | 'scratch'>('local');
  const [baseBranch, setBaseBranch] = useState('');
  const [delegateModal, setDelegateModal] = useState<{
    open: boolean;
    fromMessageId?: string;
    initialPrompt?: string;
  }>({ open: false });
  const [headerRenaming, setHeaderRenaming] = useState(false);
  const [headerRenameDraft, setHeaderRenameDraft] = useState('');
  const [showScrollToBottom, setShowScrollToBottom] = useState(false);
  const transcriptScrollRef = useRef<HTMLDivElement>(null);
  const composerTextareaRef = useRef<HTMLTextAreaElement>(null);
  const codeWs = useCodeWorkspace();
  const {
    activeProjectId: codeActiveProjectId,
    activeTab: codeActiveTab,
    refreshGitStatus: refreshCodeGitStatus,
  } = codeWs;
  const acpTurnEndedByEventRef = useRef(false);

  useAndroidBackHandler(renamingThreadId !== null, BACK_PRIORITY.POPOVER, () => {
    setRenamingThreadId(null);
  });
  useAndroidBackHandler(confirmDeleteThreadId !== null, BACK_PRIORITY.POPOVER, () => {
    setConfirmDeleteThreadId(null);
  });
  useAndroidBackHandler(headerRenaming, BACK_PRIORITY.POPOVER, () => {
    setHeaderRenaming(false);
  });
  useAndroidBackHandler(
    mainView === 'thread' && activeTab === 'acp' && Boolean(acpSessionId) && acpSetupExpanded,
    BACK_PRIORITY.POPOVER,
    () => {
      setAcpSetupExpanded(false);
    },
  );
  useAndroidBackHandler(mainView === 'code' && codeWs.addFormOpen, BACK_PRIORITY.POPOVER, () => {
    codeWs.setAddFormOpen(false);
  });
  useAndroidBackHandler(
    mainView === 'code' && codeWs.pendingScript !== null,
    BACK_PRIORITY.POPOVER,
    () => {
      codeWs.setPendingScript(null);
    },
  );
  useAndroidBackHandler(mainView === 'thread' && diffOpen, BACK_PRIORITY.MODAL - 5, () => {
    setDiffOpen(false);
  });
  useAndroidBackHandler(mainView === 'thread' && terminalOpen, BACK_PRIORITY.MODAL - 5, () => {
    setTerminalOpen(false);
  });
  useAndroidBackHandler(
    mainView === 'thread' && activeTab === 'chat' && automationsOpen,
    BACK_PRIORITY.MODAL - 5,
    () => {
      setAutomationsOpen(false);
    },
  );
  useAndroidBackHandler(
    mainView === 'thread' && activeTab === 'chat' && newRemoteDraft !== null,
    BACK_PRIORITY.EDITOR_MENU,
    () => {
      setNewRemoteDraft(null);
    },
  );
  useAndroidBackHandler(
    mainView === 'thread' && activeTab === 'chat' && activeRemoteThread !== null,
    BACK_PRIORITY.EDITOR_MENU,
    () => {
      setActiveRemoteThread(null);
    },
  );
  useAndroidBackHandler(
    mainView === 'thread' && activeTab !== 'chat',
    BACK_PRIORITY.BLOCK_ZOOM,
    () => {
      setActiveTab('chat');
    },
  );
  useAndroidBackHandler(
    initialScope !== 'projects' && mainView === 'code',
    BACK_PRIORITY.BLOCK_ZOOM,
    () => {
      setScope('notes');
      setMainView('thread');
    },
  );

  useEffect(() => {
    if (!pendingAgentPrompt) return;
    setMainView('thread');
    setActiveTab('chat');
    setDraft(pendingAgentPrompt);
    setPendingAgentPrompt(null);
  }, [pendingAgentPrompt, setPendingAgentPrompt]);

  useEffect(() => {
    if (!nativeTauri) return;
    void loadAutomations();
  }, [nativeTauri, loadAutomations]);

  useEffect(() => {
    if (vaultPath && acpWorkingDirInitRef.current !== vaultPath) {
      acpWorkingDirInitRef.current = vaultPath;
      setAcpWorkingDir(vaultPath);
    }
  }, [vaultPath]);

  const syncAcpSession = useCallback(async (sessionId: string) => {
    try {
      const polled = await acpSessionPoll(sessionId);
      setAcpSessionStatus(polled.status);
      setAcpSessionAgentName(polled.agentName || polled.agentId);
      setAcpSessionNotesAccess(Boolean(polled.notesAccess));
      setAcpCapabilities(polled.capabilities);
      setAcpMessages(polled.messages);
      setAcpApprovals(polled.pendingApprovals);
      if (polled.activity) {
        setAcpActivity(polled.activity);
      }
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
        setAcpSessionId(res.activeSession.sessionId);
        setAcpSessionAgentName(res.activeSession.agentName);
        setAcpSessionStatus(res.activeSession.status);
        setAcpWorkingDir(res.activeSession.workingDir);
        await syncAcpSession(res.activeSession.sessionId);
      }
    } finally {
      setAcpDiscovering(false);
      setAcpDiscoveredOnce(true);
    }
  }, [nativeTauri, syncAcpSession]);

  useEffect(() => {
    if (!nativeTauri) return;
    void refreshAcpDiscovery();
  }, [nativeTauri, refreshAcpDiscovery]);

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
    const onInsert = (ev: Event) => {
      const detail = (ev as CustomEvent<{ text?: string; target?: string }>).detail;
      if (!detail?.text || detail.target !== 'chat') return;
      setDraft((prev) => (prev ? `${prev} ${detail.text}` : detail.text ?? ''));
    };
    window.addEventListener('brulion:dictation-insert', onInsert);
    return () => window.removeEventListener('brulion:dictation-insert', onInsert);
  }, []);

  useEffect(() => {
    if (!pendingPairOffer) return;
    setMainView('thread');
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

  useEffect(() => {
    if (!nativeTauri) return;
    if (activeTab === 'acp') {
      void refreshAcpDiscovery();
      void refreshRemoteDevices();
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
      setMainView('thread');
      setScope('projects');
    }
  }, [activeProjectFilter]);

  // Live ACP event subscription for active session
  useEffect(() => {
    if (!nativeTauri || !acpSessionId) return;
    let active = true;
    let unsub: (() => void) | null = null;
    void subscribeAcpEvents((ev: AcpEventDto) => {
      if (!active || ev.sessionId !== acpSessionId) return;
      if (ev.status) {
        if (ev.status === 'working' || ev.status === 'waiting_approval') {
          acpTurnEndedByEventRef.current = false;
        }
        setAcpSessionStatus(ev.status);
      }
      if (
        ev.kind === 'done' ||
        ev.kind === 'error' ||
        (ev.kind === 'status' && (ev.status === 'ready' || ev.status === 'stopped'))
      ) {
        acpTurnEndedByEventRef.current = true;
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
      if (ev.kind === 'activity' && ev.activity) {
        setAcpActivity(ev.activity);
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

  // Defensive fallback poll while an ACP turn is actively working or waiting approval.
  useEffect(() => {
    if (
      !nativeTauri ||
      !acpSessionId ||
      (acpSessionStatus !== 'working' &&
        acpSessionStatus !== 'starting' &&
        acpSessionStatus !== 'waiting_approval')
    ) {
      return;
    }
    const timer = window.setInterval(() => {
      void syncAcpSession(acpSessionId);
    }, 1200);
    return () => window.clearInterval(timer);
  }, [nativeTauri, acpSessionId, acpSessionStatus, syncAcpSession]);

  // Reload git status (and open diff) whenever the Changes panel is opened or returned to.
  const prevDiffOpenRef = useRef(diffOpen);
  const prevMainViewRef = useRef(mainView);
  useEffect(() => {
    const wasDiffOpen = prevDiffOpenRef.current;
    const wasMainView = prevMainViewRef.current;
    prevDiffOpenRef.current = diffOpen;
    prevMainViewRef.current = mainView;
    if (!nativeTauri || !codeActiveProjectId) return;
    const openedChangesPanel =
      mainView === 'thread' && diffOpen && (!wasDiffOpen || wasMainView !== 'thread');
    const openedCodeChangesTab =
      mainView === 'code' && wasMainView !== 'code' && codeActiveTab === 'changes';
    if (openedChangesPanel || openedCodeChangesTab) {
      void refreshCodeGitStatus({ silent: false });
    }
  }, [
    nativeTauri,
    diffOpen,
    mainView,
    codeActiveProjectId,
    codeActiveTab,
    refreshCodeGitStatus,
  ]);

  // Fallback git-status refresh when an ACP session settles via polling without an ACP event.
  const prevAcpSessionStatusRef = useRef(acpSessionStatus);
  useEffect(() => {
    const prev = prevAcpSessionStatusRef.current;
    prevAcpSessionStatusRef.current = acpSessionStatus;
    if (!nativeTauri || !codeActiveProjectId) return;
    const wasActive = prev === 'working' || prev === 'waiting_approval';
    const isSettled =
      acpSessionStatus === 'ready' ||
      acpSessionStatus === 'error' ||
      acpSessionStatus === 'stopped';
    if (wasActive && isSettled) {
      if (acpTurnEndedByEventRef.current) {
        acpTurnEndedByEventRef.current = false;
        return;
      }
      void refreshCodeGitStatus({ silent: true });
    } else if (acpSessionStatus === 'working' || acpSessionStatus === 'waiting_approval') {
      acpTurnEndedByEventRef.current = false;
    }
  }, [nativeTauri, codeActiveProjectId, acpSessionStatus, refreshCodeGitStatus]);

  // Refresh git status when a built-in/store agent turn finishes on the active project.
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

    if (!nativeTauri || !codeActiveProjectId) return;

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
      void refreshCodeGitStatus({ silent: true });
    }
  }, [nativeTauri, codeActiveProjectId, activeAiStream?.streamId, threads, refreshCodeGitStatus]);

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
      await savePageContent(activePage.id, `${activePage.content}${block}`, activePage.title);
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

  const activeThread =
    filteredThreads.find((th) => th.id === activeThreadId) ?? filteredThreads[0] ?? null;

  const activeThreadIdForAcp = activeThread?.id ?? null;
  const activeThreadProjectForAcp = activeThread?.project;
  const activeThreadModeForAcp = activeThread?.mode;
  const activeThreadModelForAcp = activeThread?.model;
  const activeStreamAcpSessionId =
    activeThread && activeAiStream?.threadId === activeThread.id
      ? (activeAiStream.acpSessionId ?? null)
      : null;

  const refreshLinkedThreadAcpSession = useCallback(
    async (
      threadId: string,
      opts?: { project?: string; mode?: string; model?: string; sync?: boolean },
    ) => {
      if (!nativeTauri || !threadId) return;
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
      }
      if (res.linked && res.sessionId) {
        const sid = res.sessionId;
        setThreadAcpSession({
          threadId,
          sessionId: sid,
          agentId: res.agentId,
          agentName: res.agentName || opts?.model || res.agentId || 'ACP',
          status: res.status || 'ready',
          notesAccess: res.notesAccess,
          workingDir: res.workingDir,
          worktreePath: res.worktreePath,
          branch: res.branch,
          acpSessionId: res.acpSessionId,
          streamingText: res.streamingText || '',
          streamingThoughts: res.streamingThoughts || '',
          pendingApprovals: res.pendingApprovals,
          sessionInfo: res.sessionInfo ?? null,
          queuedPrompts: res.queuedPrompts ?? [],
          queueHeld: Boolean(res.queueHeld),
          activity: res.activity ?? null,
          error: res.error ?? null,
        });
      } else {
        setThreadAcpSession((prev) => (prev?.threadId === threadId ? null : prev));
      }
    },
    [nativeTauri],
  );

  useEffect(() => {
    if (!nativeTauri || !activeThreadIdForAcp) {
      setThreadAcpSession(null);
      return;
    }
    let cancelled = false;
    void acpThreadSession({
      threadId: activeThreadIdForAcp,
      ...(activeThreadProjectForAcp ? { project: activeThreadProjectForAcp } : {}),
      ...(activeThreadModeForAcp ? { mode: activeThreadModeForAcp } : {}),
      ...(activeThreadModelForAcp ? { model: activeThreadModelForAcp } : {}),
    }).then((res) => {
      if (cancelled) return;
      if (res.linked && res.sessionId) {
        setThreadAcpSession({
          threadId: activeThreadIdForAcp,
          sessionId: res.sessionId,
          agentId: res.agentId,
          agentName: res.agentName || activeThreadModelForAcp || res.agentId || 'ACP',
          status: res.status || 'ready',
          notesAccess: res.notesAccess,
          workingDir: res.workingDir,
          worktreePath: res.worktreePath,
          branch: res.branch,
          acpSessionId: res.acpSessionId,
          streamingText: res.streamingText || '',
          streamingThoughts: res.streamingThoughts || '',
          pendingApprovals: res.pendingApprovals,
          sessionInfo: res.sessionInfo ?? null,
          queuedPrompts: res.queuedPrompts ?? [],
          queueHeld: Boolean(res.queueHeld),
          activity: res.activity ?? null,
          error: res.error ?? null,
        });
      } else {
        setThreadAcpSession((prev) => (prev?.threadId === activeThreadIdForAcp ? null : prev));
      }
    }).catch(() => {
      // Keep the last linked session read; the next read tries again.
    });
    return () => {
      cancelled = true;
    };
  }, [
    nativeTauri,
    activeThreadIdForAcp,
    activeThreadProjectForAcp,
    activeThreadModeForAcp,
    activeThreadModelForAcp,
    activeStreamAcpSessionId,
  ]);

  const linkedThreadAcpSession =
    activeThread && threadAcpSession?.threadId === activeThread.id ? threadAcpSession : null;
  const linkedThreadAcpSessionId =
    activeStreamAcpSessionId ?? linkedThreadAcpSession?.sessionId ?? null;

  useEffect(() => {
    if (!nativeTauri || !activeThreadIdForAcp || !linkedThreadAcpSessionId) return;
    let active = true;
    let unsub: (() => void) | null = null;
    void subscribeAcpEvents((ev: AcpEventDto) => {
      if (!active || ev.sessionId !== linkedThreadAcpSessionId) return;
      setThreadAcpSession((prev) => {
        const base =
          prev && prev.threadId === activeThreadIdForAcp && prev.sessionId === linkedThreadAcpSessionId
            ? prev
            : {
                threadId: activeThreadIdForAcp,
                sessionId: linkedThreadAcpSessionId,
                agentId: undefined,
                agentName: activeThreadModelForAcp || 'ACP',
                status: 'ready',
                notesAccess: undefined,
                workingDir: undefined,
                worktreePath: undefined,
                branch: undefined,
                acpSessionId: undefined,
                streamingText: '',
                streamingThoughts: '',
                pendingApprovals: [],
                sessionInfo: null,
                queuedPrompts: [],
                queueHeld: false,
                activity: null,
                error: null,
              };
        const mergedSessionInfo = ev.sessionInfo ?? base.sessionInfo;
        if (ev.kind === 'sessionInfo' && ev.sessionInfo) {
          return {
            ...base,
            sessionInfo: ev.sessionInfo,
          };
        }
        if (ev.kind === 'delta') {
          return {
            ...base,
            status: 'working',
            sessionInfo: mergedSessionInfo,
            streamingText: typeof ev.text === 'string' ? ev.text : base.streamingText + (ev.delta ?? ''),
            streamingThoughts:
              typeof ev.thoughts === 'string' ? ev.thoughts : base.streamingThoughts,
          };
        }
        if (ev.kind === 'activity' && ev.activity) {
          return {
            ...base,
            status: base.pendingApprovals.length > 0 ? 'waiting_approval' : 'working',
            sessionInfo: mergedSessionInfo,
            activity: ev.activity,
          };
        }
        if (ev.kind === 'toolApproval' && ev.approval) {
          const approval = ev.approval;
          return {
            ...base,
            status: 'waiting_approval',
            sessionInfo: mergedSessionInfo,
            pendingApprovals: base.pendingApprovals.some((p) => p.requestId === approval.requestId)
              ? base.pendingApprovals
              : [...base.pendingApprovals, approval],
          };
        }
        if (ev.kind === 'done') {
          return {
            ...base,
            status: 'ready',
            sessionInfo: mergedSessionInfo,
            streamingText: '',
            streamingThoughts: '',
            pendingApprovals: [],
            activity: null,
            error: null,
          };
        }
        if (ev.kind === 'error') {
          return {
            ...base,
            status: 'error',
            sessionInfo: mergedSessionInfo,
            pendingApprovals: [],
            error: ev.error ?? base.error,
          };
        }
        if (ev.kind === 'status' && ev.status) {
          if (ev.status === 'stopped') {
            return null;
          }
          return {
            ...base,
            status: ev.status,
            sessionInfo: mergedSessionInfo,
            ...(ev.status === 'ready'
              ? { streamingText: '', streamingThoughts: '', pendingApprovals: [] }
              : {}),
          };
        }
        return ev.sessionInfo ? { ...base, sessionInfo: ev.sessionInfo } : base;
      });
      if (
        (ev.kind === 'done' && activeStreamAcpSessionId !== linkedThreadAcpSessionId) ||
        (ev.kind === 'status' && ev.status === 'ready')
      ) {
        void refreshLinkedThreadAcpSession(activeThreadIdForAcp, {
          project: activeThreadProjectForAcp,
          mode: activeThreadModeForAcp,
          model: activeThreadModelForAcp,
          sync: ev.kind === 'done',
        });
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
  }, [
    nativeTauri,
    activeThreadIdForAcp,
    activeThreadProjectForAcp,
    activeThreadModeForAcp,
    activeThreadModelForAcp,
    linkedThreadAcpSessionId,
    activeStreamAcpSessionId,
    refreshLinkedThreadAcpSession,
  ]);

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
    if (!activeThread) return;
    const res = await delegateAgentThread({
      parentThreadId: activeThread.id,
      ...(delegateModal.fromMessageId ? { fromMessageId: delegateModal.fromMessageId } : {}),
      targetAgentId: payload.targetAgentId,
      prompt: payload.prompt,
      notesAccess: payload.notesAccess,
      envMode: payload.envMode,
      ...(payload.baseBranch ? { baseBranch: payload.baseBranch } : {}),
      ...(targetDeviceId ? { targetDeviceId } : {}),
    });
    const targetName =
      res?.agentName ||
      acpAgents.find((a) => a.id === payload.targetAgentId)?.name ||
      payload.targetAgentId;
    pushToast({
      id: `agents-delegated-${Date.now()}`,
      message: t('agentsDelegatedToast', { agent: targetName }),
      tone: 'success',
    });
    if (res?.threadId) {
      selectAgentThread(res.threadId);
      setActiveTab('chat');
      setMainView('thread');
    }
  };

  const handleStopManagerSession = async (sessionId: string) => {
    try {
      await acpSessionStop(sessionId);
      if (acpSessionId === sessionId) {
        setAcpSessionStatus('stopped');
        setAcpApprovals([]);
        setAcpToolOpenOverrides({});
        setAcpSessionId(null);
      }
      setThreadAcpSession((prev) => (prev?.sessionId === sessionId ? null : prev));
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

  const submitComposerMessage = async (deliveryMode: 'send' | 'queue' | 'steer' = 'send') => {
    const trimmed = draft.trim();
    if (!trimmed) return;
    if (trimmed.startsWith('/delegate') && activeThread) {
      const task = trimmed.slice('/delegate'.length).trim();
      setDraft('');
      setDelegateModal({ open: true, initialPrompt: task });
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
    setDraft('');
    const resolvedMode: AgentThread['mode'] = activeComposerMode === 'notes' ? 'notes' : 'build';
    const resolvedEnvMode: 'local' | 'worktree' | 'scratch' | 'notes' =
      activeComposerMode === 'notes' ? 'notes' : envMode;
    const finalMode = activeThread
      ? composerModeOverride
        ? resolvedMode
        : activeThread.mode
      : resolvedMode;
    const isEmptyDraftReplacement = Boolean(
      activeThread &&
        activeThread.messages.length === 0 &&
        (composerModeOverride !== null || resolvedEnvMode === 'scratch'),
    );
    const fallbackProject =
      finalMode === 'notes'
        ? (activeProjectFilter ?? t('agentsUnifiedSectionNotes'))
        : resolvedEnvMode === 'scratch'
          ? 'scratch'
          : (activeSidebarProject?.name ?? activeProjectFilter ?? t('agentsUnifiedSectionNotes'));
    const finalProject =
      activeThread && !isEmptyDraftReplacement ? activeThread.project : fallbackProject;
    const finalNotesAccess = finalMode === 'notes' ? true : effectiveNotesAccess;
    const finalEnvMode: 'local' | 'worktree' | 'scratch' | 'notes' =
      finalMode === 'notes' ? 'notes' : resolvedEnvMode;
    try {
      await sendAgentMessage({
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
        ...(effectiveDelivery !== 'send' ? { deliveryMode: effectiveDelivery } : {}),
      });
      if (effectiveDelivery === 'steer') {
        pushToast({
          id: `acp-steered-${Date.now()}`,
          message: t('agentsSteeredToast', { agent: currentModelDisplay || 'ACP' }),
          tone: 'success',
        });
      }
      if (effectiveDelivery !== 'send' && activeThreadIdForAcp) {
        void refreshLinkedThreadAcpSession(activeThreadIdForAcp, {
          project: activeThreadProjectForAcp,
          mode: activeThreadModeForAcp,
          model: activeThreadModelForAcp,
        });
      }
    } catch (err) {
      setDraft((cur) => (cur ? cur : submittedText));
      pushToast({
        id: `agents-send-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleSend = async (event: FormEvent) => {
    event.preventDefault();
    await submitComposerMessage(isActiveThreadBusy && linkedThreadAcpSessionId ? 'queue' : 'send');
  };

  const startNewThread = async () => {
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    setDraftNotesAccess(true);
    setComposerModeOverride('notes');
    await sendAgentMessage({
      message: '',
      project: activeProjectFilter ?? t('agentsUnifiedSectionNotes'),
      ...(newThreadModel ? { model: newThreadModel } : {}),
      ...(newThreadAgentId ? { agentId: newThreadAgentId } : {}),
      mode: 'notes',
      notesAccess: true,
      envMode: 'notes',
    });
    setScope('notes');
    setMainView('thread');
    setActiveTab('chat');
  };

  const startNewScratchThread = async () => {
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    setEnvMode('scratch');
    setDraftNotesAccess(false);
    setComposerModeOverride('t3code');
    await sendAgentMessage({
      message: '',
      project: 'scratch',
      ...(newThreadModel ? { model: newThreadModel } : {}),
      ...(newThreadAgentId ? { agentId: newThreadAgentId } : {}),
      mode: 'build',
      notesAccess: false,
      envMode: 'scratch',
    });
    setScope('projects');
    setMainView('thread');
    setActiveTab('chat');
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
        agentId: selectedAgentId || 'claude',
        workingDir: acpWorkingDir || vaultPath || '.',
        notesAccess: acpManualNotesAccess,
        ...(acpCustomCommand.trim() ? { customCommand: acpCustomCommand.trim() } : {}),
        ...(targetDeviceId ? { targetDeviceId } : {}),
      });
      setAcpSessionId(started.sessionId);
      setAcpSessionAgentName(started.capabilities.agentName || started.agentId);
      setAcpSessionStatus(started.status);
      setAcpSessionNotesAccess(Boolean(started.notesAccess ?? acpManualNotesAccess));
      setAcpCapabilities(started.capabilities);
      setAcpMessages([]);
      setAcpApprovals([]);
      setAcpToolOpenOverrides({});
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
      setAcpToolOpenOverrides({});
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
    // Cleared before the send: what the user types while it is in flight is theirs to keep.
    setAcpPromptDraft('');
    setAcpSending(true);
    setAcpSessionError(null);
    // A failed prompt comes back only into an empty composer, never over newer text.
    const giveBack = () => setAcpPromptDraft((current) => (current.trim() ? current : text));
    try {
      const res = await acpSessionSend(acpSessionId, text);
      if (res.ok) {
        setAcpSessionStatus('working');
        await syncAcpSession(acpSessionId);
      } else {
        giveBack();
      }
    } catch (err) {
      giveBack();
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
  const activeRemoteSummary =
    activeRemoteThread && activeRemoteHost
      ? (activeRemoteHost.chats.find((c) => c.path === activeRemoteThread.path) ?? null)
      : null;
  const newRemoteHost = newRemoteDraft ? (remoteHostMap.get(newRemoteDraft.deviceId) ?? null) : null;

  const openRemoteThread = (deviceId: string, path: string) => {
    setOpenedRemoteSummary(
      remoteHostMap.get(deviceId)?.chats.find((c) => c.path === path) ?? null,
    );
    setActiveRemoteThread({ deviceId, path });
    setNewRemoteDraft(null);
    setMainView('thread');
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
    setMainView('thread');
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
    setMainView('thread');
    setSelectedModel(null);
    const nextScope: AgentsScope = isNotesThread(thread) ? 'notes' : 'projects';
    setScope(nextScope);
    if (nextScope === 'projects') syncCodeProjectForThread(thread);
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
    setScope('projects');
    setMainView('code');
  };

  const handleOpenCodeWorkspace = () => {
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    setScope('projects');
    setMainView('code');
  };

  const startNewProjectThread = async (projectNameOverride?: string) => {
    setActiveRemoteThread(null);
    setNewRemoteDraft(null);
    const chosenProject =
      projectNameOverride ?? activeSidebarProject?.name ?? activeProjectFilter ?? t('agentsUnifiedSectionNotes');
    const nextEnvMode = envMode === 'scratch' ? 'local' : envMode;
    setEnvMode(nextEnvMode);
    setDraftNotesAccess(false);
    setComposerModeOverride('t3code');
    await sendAgentMessage({
      message: '',
      project: chosenProject,
      ...(newThreadModel ? { model: newThreadModel } : {}),
      ...(newThreadAgentId ? { agentId: newThreadAgentId } : {}),
      mode: 'build',
      notesAccess: false,
      envMode: nextEnvMode,
    });
    setScope('projects');
    setMainView('thread');
    setActiveTab('chat');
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
    setMainView('thread');
    setActiveTab(tab);
  };

  const pendingThreadApproval =
    mainView === 'thread' && activeTab === 'chat' && activeThread
      ? (activeThread.messages.find((msg) => msg.approval && !msg.approval.resolved)?.approval ?? null)
      : null;
  const pendingLinkedAcpApproval =
    mainView === 'thread' &&
    activeTab === 'chat' &&
    !acpResolvingPermId &&
    linkedThreadAcpSession
      ? (linkedThreadAcpSession.pendingApprovals[0] ?? null)
      : null;
  const pendingAcpApproval =
    mainView === 'thread' && activeTab === 'acp' && !acpResolvingPermId ? (acpApprovals[0] ?? null) : null;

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

  const decideAcpApproval = (approval: AcpApprovalRequestDto, decision: ApprovalDecision) => {
    decideAcpApprovalWith(approval, decision, handleRespondAcpPermission);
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

  useApprovalKeyShortcuts(
    pendingThreadApproval
      ? (key: ApprovalShortcutKey) => decideThreadApproval(pendingThreadApproval.id, decisionForShortcut(key))
      : pendingLinkedAcpApproval && linkedThreadAcpSession
        ? (key: ApprovalShortcutKey) =>
            decideLinkedAcpApproval(
              linkedThreadAcpSession.sessionId,
              pendingLinkedAcpApproval,
              decisionForShortcut(key),
            )
        : pendingAcpApproval
          ? (key: ApprovalShortcutKey) => decideAcpApproval(pendingAcpApproval, decisionForShortcut(key))
          : null,
  );

  const renderAcpApprovalCard = (
    approval: AcpApprovalRequestDto,
    onRespond: (requestId: string, approved: boolean, optionId?: string) => void,
    onDecide: (approvalItem: AcpApprovalRequestDto, decision: ApprovalDecision) => void,
  ) => {
    const parsedDetails = approval.details ? parseAcpApprovalDetails(approval.details) : null;
    return (
      <div
        key={approval.requestId}
        className="agent-approval"
        data-testid="acp-approval-card"
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontWeight: 600 }}>
          <BrulionIcon name="shield-check" size={16} style={{ color: 'var(--brulion-accent)' }} />
          <span>{t('acpApprovalCardTitle')}: {approval.title}</span>
          {approval.kind ? <Chip kind="neutral">{approval.kind}</Chip> : null}
        </div>
        {parsedDetails ? (
          parsedDetails.kind === 'plain' ? (
            <code className="agent-approval__cmd">{parsedDetails.raw}</code>
          ) : (
            <div className="acp-approval-details" data-testid="acp-approval-details">
              {parsedDetails.description ? (
                <p
                  className="acp-approval-details__desc"
                  data-testid="acp-approval-description"
                >
                  {parsedDetails.description}
                </p>
              ) : null}
              {parsedDetails.path ? (
                <code
                  className="agent-approval__cmd"
                  data-testid="acp-approval-path"
                >
                  {parsedDetails.path}
                </code>
              ) : null}
              {parsedDetails.command ? (
                <code
                  className="agent-approval__cmd"
                  data-testid="acp-approval-command"
                >
                  {parsedDetails.command}
                </code>
              ) : null}
              {parsedDetails.argsText ? (
                <pre
                  className="acp-approval-details__args"
                  data-testid="acp-approval-args"
                >
                  {parsedDetails.argsText}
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
                    {parsedDetails.prettyJson}
                  </pre>
                </details>
              ) : null}
            </div>
          )
        ) : null}
        {approval.plan ? (
          <div className="acp-approval-plan" data-testid="acp-approval-plan">
            <AcpMarkdownBody text={approval.plan} />
          </div>
        ) : null}
        {approval.diffs.length > 0 ? (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            {approval.diffs.map((diff) => {
              const diffLines = computeSimpleDiff(diff.oldText, diff.newText);
              return (
                <div key={diff.path} data-testid="acp-approval-diff">
                  <code className="agent-approval__cmd">{diff.path}</code>
                  {diffLines.length > 0 ? (
                    <pre className="chat-diff" role="group" tabIndex={0}>
                      {diffLines.slice(0, 40).map((line, lIdx) => (
                        <div
                          key={`${diff.path}-l-${lIdx}`}
                          className="chat-diff__line"
                          data-kind={line.kind}
                          data-sign={line.sign}
                        >
                          <span>{line.text}</span>
                        </div>
                      ))}
                    </pre>
                  ) : null}
                </div>
              );
            })}
          </div>
        ) : null}
        <div className="agent-approval__actions">
          <Button
            type="button"
            variant="primary"
            size="sm"
            loading={acpResolvingPermId === approval.requestId}
            data-testid="acp-approval-approve-btn"
            onClick={() => onRespond(approval.requestId, true)}
          >
            {t('acpApprovalApproveBtn')} <Kbd>1</Kbd>
          </Button>
          {approval.options.some((opt) => /always/i.test(opt.kind) || /always/i.test(opt.id)) ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              loading={acpResolvingPermId === approval.requestId}
              data-testid="acp-approval-always-btn"
              onClick={() => onDecide(approval, 'always')}
            >
              {t('agentsAlwaysAllow')} <Kbd>2</Kbd>
            </Button>
          ) : null}
          <Button
            type="button"
            variant="danger"
            size="sm"
            loading={acpResolvingPermId === approval.requestId}
            data-testid="acp-approval-reject-btn"
            onClick={() => onRespond(approval.requestId, false)}
          >
            {t('acpApprovalRejectBtn')} <Kbd>3</Kbd>
          </Button>
        </div>
        <div className="agents-unified-approval__hint voice-meta">
          {t('agentsUnifiedApprovalKeysHint')}
        </div>
      </div>
    );
  };

  const formatProjectLabel = (project: string) =>
    // 'Notatki' is the legacy default project name stored on older note threads.
    project === 'notes' || project === 'Notatki'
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
    const threadAgentBadge =
      (thread.acpAgentId &&
        (acpAgents.find((a) => a.id === thread.acpAgentId)?.name || thread.acpAgentId)) ||
      (thread.model && thread.model !== NO_MODEL_PLACEHOLDER ? thread.model : '');
    const showSubBadges = Boolean(parentTitle || showNotesMcpBadge || thread.branch || threadAgentBadge);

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

    return (
      <div
        key={thread.id}
        role="button"
        tabIndex={0}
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
              autoFocus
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
                    className="t3-status-dot t3-status-dot--warning"
                    title={t('agentsNeedsApproval')}
                  />
                ) : thread.state === 'failed' ? (
                  <span className="t3-status-dot t3-status-dot--danger" />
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
            <div className="chat-thread-actions t3-thread-row__actions" onClick={(e) => e.stopPropagation()}>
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
            {showNotesMcpBadge ? (
              <span
                className="t3-thread-notes-badge"
                data-testid={`thread-notes-badge-${thread.id}`}
              >
                {t('agentsNotesAccessBadge')}
              </span>
            ) : null}
            {thread.branch ? (
              <span className="t3-thread-branch-badge voice-meta">
                <GitBranch size={10} aria-hidden="true" />
                <span>{thread.branch}</span>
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
        sum +
        (host.online
          ? host.chats.filter((chat) => matchesRemoteChatSearch(host, chat)).length
          : 0),
      0,
    );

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
          const activeCode = mainView === 'code' && project.id === activeSidebarProjectId;
          const folderDotState = folderThreads.some((th) => th.state === 'failed')
            ? 'danger'
            : folderThreads.some((th) => th.state === 'waiting')
              ? 'warning'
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
                className={`t3-project-folder__head ${activeCode ? 't3-project-folder__head--active' : ''}`.trim()}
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
                  className={`agents-unified-project-row t3-project-folder__btn ${activeCode ? 'agents-unified-project-row--active' : ''}`.trim()}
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
      activeThread && (activeAiStream?.threadId === activeThread.id || isLinkedAcpBusy),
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
      <div className="t3-composer-shell">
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
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                // A key that confirms or cancels an IME candidate is neither a send nor a stop.
                if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                if (
                  e.key === 'Escape' &&
                  activeThread &&
                  (activeAiStream?.threadId === activeThread.id || isLinkedAcpBusy)
                ) {
                  e.preventDefault();
                  void handleCancelActiveThreadTurn();
                  return;
                }
                if (e.key === 'Enter' && !e.shiftKey) {
                  e.preventDefault();
                  if (isActiveThreadBusy && linkedThreadAcpSessionId) {
                    void submitComposerMessage(e.metaKey || e.ctrlKey ? 'steer' : 'queue');
                  } else if (!isActiveThreadBusy) {
                    void submitComposerMessage('send');
                  }
                }
              }}
            />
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
                      title={t('aiChatStop')}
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
                    title={t('aiChatStop')}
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
                    {activeThread?.state === 'working' ? (
                      <Spinner size={14} />
                    ) : (
                      <ArrowUp size={16} strokeWidth={2.2} aria-hidden="true" />
                    )}
                  </button>
                )}
              </div>
            </div>
          </div>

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

              {isT3CodeComposer && envMode === 'scratch' ? (
                <span className="t3-context-label" data-testid="agents-scratch-label">
                  <Terminal size={12} aria-hidden="true" />
                  <span>{t('agentsEnvScratch')}</span>
                </span>
              ) : sidebarProjects.length > 0 ? (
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

              {activeBranchLabel && envMode !== 'scratch' ? (
                <span className="t3-context-branch" data-testid="agents-project-branch">
                  <GitBranch size={12} aria-hidden="true" />
                  <span>{activeBranchLabel}</span>
                </span>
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
                        {wt.branch || (wt.detached ? 'detached' : wt.path)}
                      </option>
                    ))}
                  </select>
                </label>
              ) : null}
            </div>

            <div className="t3-branch-toolbar__right" />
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
      <div
        className={`agents-empty-canvas t3-draft-hero ${isEmptyNoThreads ? 't3-draft-hero--no-threads' : ''}`.trim()}
        data-testid={isEmptyNoThreads ? 'agents-empty-canvas' : 'agents-draft-hero'}
      >
        <div className="t3-draft-hero__inner">
          <div className="agents-empty-canvas__card t3-draft-hero__head">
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
                    setDraft(prompt);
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
        </div>
      </div>
    );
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

  const automationsActiveCount =
    scheduledRules.length + (webhookState.listenerRunning ? 1 : 0) + webhookState.hooks.length;
  const showAutomationsStrip =
    nativeTauri && !compact && activeTab === 'chat' && (automationsOpen || automationsActiveCount > 0);
  const showsRemoteCanvas =
    activeTab === 'chat' &&
    Boolean((activeRemoteHost && activeRemoteThread) || (newRemoteHost && newRemoteDraft));
  const showAcpSetupStrip =
    nativeTauri &&
    ((acpDiscoveredOnce && !hasInstalledAcpAgent && sidebarDevices.length === 0) ||
      Boolean(acpSetupNotice));
  const activeParentThread = activeThread?.parentThreadId
    ? (threads.find((th) => th.id === activeThread.parentThreadId) ?? null)
    : null;
  const activeManagerSessions: AcpAgentsManagerSessionItem[] = (() => {
    const map = new Map<string, AcpAgentsManagerSessionItem>();
    if (acpSessionId && acpSessionStatus !== 'stopped') {
      map.set(acpSessionId, {
        sessionId: acpSessionId,
        agentId: selectedAgentId || 'claude',
        agentName: acpSessionAgentName || selectedAgentId || 'ACP',
        workingDir: acpWorkingDir || vaultPath || '.',
        status: acpSessionStatus,
        notesAccess: acpSessionNotesAccess,
      });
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
    activeTab === 'acp'
      ? t('agentsTabAcp')
      : activeTab === 'usage'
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

  return (
    <div
      className={`agents-layout agents-unified ${compact ? 'agents-layout--mobile' : ''}`.trim()}
      data-testid="agents-view"
      data-agents-unified="true"
      data-scope={mainView === 'code' ? 'projects' : breadcrumbScope}
      data-main-view={mainView}
    >
      {!compact ? (
        <aside
          className="agents-sidebar agents-unified-sidebar"
          aria-label={t('navAgents')}
          data-testid="agents-unified-sidebar"
        >
          <div className="agents-unified-sidebar__header t3-sidebar-header">
            <AgentsDestinationSwitcher />
            <div style={{ display: 'flex', alignItems: 'center', gap: 2 }}>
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
                  if (breadcrumbScope === 'projects' || (sidebarProjects.length > 0 && !activeThread)) {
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
                <button
                  type="button"
                  className={`agents-unified-icon-btn ${mainView === 'code' ? 'agents-unified-icon-btn--active' : ''}`.trim()}
                  data-testid="agents-open-code-btn"
                  aria-label={t('agentsUnifiedOpenCodeWorkspace')}
                  aria-pressed={mainView === 'code'}
                  title={t('agentsUnifiedOpenCodeWorkspace')}
                  onClick={handleOpenCodeWorkspace}
                >
                  <BrulionIcon name="code" size={14} />
                </button>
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
                  const filteredRemoteChats =
                    remoteHost && remoteHost.online
                      ? remoteHost.chats
                          .map((chat, idx) => ({ chat, idx }))
                          .filter(({ chat }) => matchesRemoteChatSearch(remoteHost, chat))
                      : [];
                  return (
                    <div key={dev.id} className="agents-device-group">
                      {renderDeviceRow(dev, 'agents', () =>
                        setTargetDeviceId((prev) => (prev === dev.id ? null : dev.id)),
                      )}
                      {remoteHost && remoteHost.online ? (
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

          <AgentsUsageFooter
            limits={limitsStatus}
            usage={usageSummary}
            onOpenDetails={() => openAgentsTab('usage')}
            activeTab={activeTab}
            onSelectTab={openAgentsTab}
            acpRunning={Boolean(
              (acpSessionId && acpSessionStatus !== 'stopped') ||
                (linkedThreadAcpSession && linkedThreadAcpSession.status !== 'stopped'),
            )}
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
        data-main-view={mainView}
        data-terminal-open={mainView === 'thread' && terminalOpen ? 'true' : undefined}
      >
        {showAcpSetupStrip ? (
          <div className="agents-acp-setup-strip" data-testid="agents-acp-setup-strip" role="status">
            <span className="agents-acp-setup-strip__text">
              {acpSetupNotice || t('agentsAcpNoInstalledHint')}
            </span>
            <div className="agents-acp-setup-strip__actions">
              <Button
                type="button"
                variant={mainView === 'thread' && activeTab === 'chat' && !showsRemoteCanvas ? 'primary' : 'secondary'}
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
              {acpSetupNotice ? (
                <button
                  type="button"
                  className="agents-unified-icon-btn"
                  aria-label={t('close')}
                  onClick={clearAcpSetupNotice}
                >
                  <X size={13} aria-hidden="true" />
                </button>
              ) : null}
            </div>
          </div>
        ) : null}
        {compact && mainView === 'code' ? (
          <div className="agents-unified-mobile-scope" data-testid="agents-unified-mobile-scope">
            <SegmentedControl<AgentsScope>
              ariaLabel={t('agentsUnifiedScopeAria')}
              value="projects"
              block
              onChange={(next) => {
                setScope(next);
                setMainView(next === 'projects' ? 'code' : 'thread');
              }}
              options={[
                {
                  value: 'notes',
                  label: t('agentsUnifiedSectionNotes'),
                  icon: <BrulionIcon name="book-open" size={13} />,
                },
                {
                  value: 'projects',
                  label: t('agentsUnifiedSectionProjects'),
                  icon: <BrulionIcon name="code" size={13} />,
                },
              ]}
            />
          </div>
        ) : null}

        {mainView === 'code' ? (
          <div className="agents-unified-code" data-testid="agents-code-workspace">
            {nativeTauri ? (
              <CodeWorkspaceBody
                ws={codeWs}
                embedded
                compact={compact}
                onSwitchToNotes={
                  compact
                    ? () => {
                        setScope('notes');
                        setMainView('thread');
                      }
                    : undefined
                }
              />
            ) : (
              <LegacyProjectsFallback />
            )}
          </div>
        ) : (
          <>
        {compact ? (
          <header className="agents-mobile-bar t3-mobile-bar" data-testid="agents-mobile-bar">
            <button
              type="button"
              className="agents-mobile-bar__thread-btn t3-mobile-bar__thread-btn"
              data-testid="agents-mobile-threads-btn"
              aria-label={t('agentsMobileThreadsTitle')}
              onClick={() => setMobileThreadsOpen(true)}
            >
              <BrulionIcon name="panel-left" size={16} />
              <span className="agents-mobile-bar__thread-title">
                {activeTab !== 'chat'
                  ? activeTabLabel
                  : activeRemoteHost && activeRemoteThread
                    ? `${activeRemoteHost.name} · ${activeRemoteSummary?.name || activeRemoteThread.path.split('/').pop()?.replace(/\.md$/i, '')}`
                    : newRemoteHost
                      ? t('agentsRemoteStartTitle', { device: newRemoteHost.name })
                      : (activeThread?.title ?? t('agentsMobileThreadsBtn'))}
              </span>
              {remoteActiveCount > 0 ? <Badge kind="info">{remoteActiveCount}</Badge> : null}
              <BrulionIcon name="chevron-down" size={13} className="agents-mobile-bar__chev" />
            </button>

            <div className="t3-mobile-bar__right">
              <button
                type="button"
                className="t3-panel-btn t3-mobile-projects-btn"
                data-testid="agents-mobile-projects-btn"
                aria-label={t('agentsUnifiedSectionProjects')}
                title={t('agentsUnifiedSectionProjects')}
                onClick={() => {
                  setScope('projects');
                  setMainView('code');
                }}
              >
                <Code2 size={15} aria-hidden="true" />
                <span>{t('agentsUnifiedSectionProjects')}</span>
              </button>
              <button
                type="button"
                className="t3-panel-btn t3-panel-btn--icon agents-mobile-bar__new-btn"
                data-testid="agents-mobile-new-thread-btn"
                aria-label={t('agentsUnifiedNewNoteThread')}
                title={t('agentsUnifiedNewNoteThread')}
                onClick={() => {
                  if (activeTab !== 'chat') setActiveTab('chat');
                  void startNewThread();
                }}
              >
                <SquarePen size={15} aria-hidden="true" />
              </button>
            </div>
          </header>
        ) : showsRemoteCanvas ? null : (
        <header className="agents-unified-head t3-chat-header" data-testid="agents-unified-head">
          <nav
            className="agents-unified-crumbs t3-chat-header__crumbs"
            aria-label={t('agentsUnifiedBreadcrumbAria')}
            data-testid="agents-breadcrumb"
          >
            {activeRemoteHost && activeRemoteThread ? (
              <>
                <span className="agents-unified-crumbs__scope">{activeRemoteHost.name}</span>
                {activeRemoteSummary?.project ? (
                  <>
                    <span className="agents-unified-crumbs__sep" aria-hidden="true">/</span>
                    <span className="agents-unified-crumbs__project">{activeRemoteSummary.project}</span>
                  </>
                ) : null}
                <span className="agents-unified-crumbs__sep" aria-hidden="true">/</span>
                <strong className="agents-unified-crumbs__title">
                  {activeRemoteSummary?.name ?? activeRemoteThread.path}
                </strong>
              </>
            ) : newRemoteHost ? (
              <>
                <span className="agents-unified-crumbs__scope">{newRemoteHost.name}</span>
                <span className="agents-unified-crumbs__sep" aria-hidden="true">/</span>
                <strong className="agents-unified-crumbs__title">
                  {t('agentsRemoteStartTitle', { device: newRemoteHost.name })}
                </strong>
              </>
            ) : (
              <>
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
                    autoFocus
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
              </>
            )}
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
                onClick={() => setDelegateModal({ open: true })}
              >
                <GitFork size={14} aria-hidden="true" />
                <span>{t('agentsDelegateBtn')}</span>
              </button>
            ) : null}
            {acpSessionId && acpSessionStatus !== 'stopped' ? (
              <button
                type="button"
                className="t3-head-status"
                data-testid="agents-acp-status-pill"
                onClick={() => openAgentsTab('acp')}
              >
                <span className="t3-status-dot t3-status-dot--working" aria-hidden="true" />
                <span>
                  {acpSessionAgentName || selectedAgentId} · {acpStatusLabel}
                </span>
              </button>
            ) : null}
            <button
              type="button"
              className="t3-panel-btn"
              data-testid="agents-header-code-btn"
              aria-label={t('agentsUnifiedOpenCodeWorkspace')}
              title={t('agentsUnifiedOpenCodeWorkspace')}
              onClick={handleOpenCodeWorkspace}
            >
              <Code2 size={15} aria-hidden="true" />
            </button>
            <button
              type="button"
              className={`t3-panel-btn ${diffOpen ? 't3-panel-btn--active' : ''}`.trim()}
              data-testid="agents-toggle-diff"
              aria-pressed={diffOpen}
              aria-label={t('agentsUnifiedToggleDiffAria')}
              title={t('agentsUnifiedToggleDiff')}
              onClick={() => setDiffOpen((prev) => !prev)}
            >
              <PanelRight size={15} aria-hidden="true" />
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
            onCancel={() => setNewRemoteDraft(null)}
            onStarted={(deviceId, path) => {
              setNewRemoteDraft(null);
              setOpenedRemoteSummary(null);
              setActiveRemoteThread({ deviceId, path });
              void refreshRemoteOverview();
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
            compact={compact}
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
          <>
            <div className="agents-transcript-wrap">
              <div
                ref={transcriptScrollRef}
                className="agents-transcript-scroll"
                onScroll={handleTranscriptScroll}
              >
                <div
                  className="agents-transcript"
                  role="log"
                  aria-live="polite"
                  aria-relevant="additions"
                  onKeyDown={(e) => {
                    if (
                      e.key === 'Escape' &&
                      (activeAiStream?.threadId === activeThread.id || isLinkedAcpBusy)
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
                          <UserPromptText text={userCopyText} />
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
                                <AcpMarkdownBody text={msg.text} testId="chat-msg-markdown" />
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
                            onClick={() =>
                              setDelegateModal({
                                open: true,
                                fromMessageId: msg.id,
                              })
                            }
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

                  {activeAiStream && activeAiStream.threadId === activeThread.id ? (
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
                      <ChatThinking thinking={activeAiStream.thinking} streaming={true} />
                      <div className="chat-msg__body">
                        {activeAiStream.text ? (
                          <AcpMarkdownBody text={activeAiStream.text} />
                        ) : null}
                        <span className="chat-caret" data-testid="chat-caret" aria-hidden="true" />
                      </div>
                      {activeAiStream.proposedChanges.length > 0 ? (
                        <ChatChanges
                          changes={activeAiStream.proposedChanges}
                          streaming={true}
                          onOpenPage={(pid) => void openPage(pid)}
                          onApply={(c, o) =>
                            applyAiProposedChange(activeThread.id, activeAiStream.messageId, c, o)
                          }
                          onReject={(cid) =>
                            rejectAiProposedChange(activeThread.id, activeAiStream.messageId, cid)
                          }
                        />
                      ) : null}
                    </article>
                  ) : isLinkedAcpBusy && linkedThreadAcpSession ? (
                    <article
                      className="agent-msg-assistant chat-msg"
                      data-testid="chat-msg-acp-live"
                      data-streaming="true"
                      aria-busy="true"
                    >
                      <span className="sp-sr" role="status">
                        {t('aiChatStreamingAria')}
                      </span>
                      <ChatThinking thinking={linkedThreadAcpSession.streamingThoughts} streaming={true} />
                      {linkedThreadAcpSession.activity && linkedThreadAcpSession.activity.plan.length > 0 ? (
                        <AgentsPlanChecklist
                          steps={linkedThreadAcpSession.activity.plan.map((entry, idx) => ({
                            id: `thread-acp-plan-${idx}`,
                            label: entry.content,
                            status:
                              entry.status === 'completed' || entry.status === 'done'
                                ? 'done'
                                : entry.status === 'in_progress' || entry.status === 'active'
                                  ? 'active'
                                  : entry.status === 'failed' || entry.status === 'error'
                                    ? 'failed'
                                    : 'pending',
                          }))}
                        />
                      ) : null}
                      {linkedThreadAcpSession.streamingText ? (
                        <div className="chat-msg__body">
                          <AcpMarkdownBody text={linkedThreadAcpSession.streamingText} />
                          <span className="chat-caret" data-testid="chat-caret" aria-hidden="true" />
                        </div>
                      ) : (
                        <WorkingElapsedIndicator label={t('agentsAiWorkingLabel')} />
                      )}
                    </article>
                  ) : activeThread.state === 'working' ? (
                    <WorkingElapsedIndicator label={t('agentsAiWorkingLabel')} />
                  ) : null}

                  {linkedThreadAcpSession && linkedThreadAcpSession.pendingApprovals.length > 0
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
                    : null}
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
          </>
        ) : activeTab === 'chat' ? (
          renderDraftHero(true)
        ) : null}

        {activeTab === 'acp' ? (
          <div className="acp-panel-scroll agents-acp-panel" data-testid="acp-agents-panel">
            {!nativeTauri ? (
              <div className="acp-notice" data-testid="acp-desktop-only-notice">
                {t('acpDesktopOnlyNotice')}
              </div>
            ) : null}

            <section className="acp-card">
              <div className="acp-card__head">
                <div>
                  <h2 className="acp-card__title">
                    <BrulionIcon name="terminal" size={16} />
                    <span>{t('acpLocalAgentsTitle')}</span>
                  </h2>
                  {!acpSessionId || acpSetupExpanded ? (
                    <p className="acp-card__subtitle">{t('acpLocalAgentsSubtitle')}</p>
                  ) : null}
                </div>
                <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                  {acpSessionId ? (
                    <>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        icon={
                          <BrulionIcon
                            name={acpSetupExpanded ? 'chevron-up' : 'chevron-down'}
                            size={13}
                          />
                        }
                        data-testid="acp-toggle-setup-btn"
                        onClick={() => setAcpSetupExpanded((prev) => !prev)}
                      >
                        {acpSessionAgentName || selectedAgentId}
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        icon={<BrulionIcon name="refresh-cw" size={13} />}
                        data-testid="acp-poll-session-btn"
                        onClick={() => void syncAcpSession(acpSessionId)}
                      >
                        {t('acpPollSessionBtn')}
                      </Button>
                      <Button
                        type="button"
                        variant="danger"
                        size="sm"
                        icon={<BrulionIcon name="square" size={13} />}
                        data-testid="acp-stop-session-btn"
                        onClick={() => void handleStopAcpSession()}
                      >
                        {t('acpStopSessionBtn')}
                      </Button>
                    </>
                  ) : (
                    <>
                      <AcpTargetPicker
                        devices={devicesState.devices}
                        selectedDeviceId={targetDeviceId}
                        onSelectDevice={(devId) => setTargetDeviceId(devId)}
                        onPairNew={() => setActiveTab('security')}
                      />
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        icon={<Wrench size={13} aria-hidden="true" />}
                        data-testid="acp-open-manager-btn"
                        onClick={() => setAcpManagerOpen(true)}
                      >
                        {t('agentsManageAcpAgents')}
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        icon={<BrulionIcon name="refresh-cw" size={13} />}
                        loading={acpDiscovering}
                        disabled={!nativeTauri}
                        data-testid="acp-refresh-discovery-btn"
                        onClick={() => void refreshAcpDiscovery()}
                      >
                        {t('acpRefreshDiscoveryBtn')}
                      </Button>
                    </>
                  )}
                </div>
              </div>

              {!acpSessionId || acpSetupExpanded ? (
                <>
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
                      icon={<BrulionIcon name="folder-open" size={14} />}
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
                    <label className="acp-manual-notes-toggle">
                      <input
                        type="checkbox"
                        data-testid="acp-manual-notes-access-toggle"
                        checked={acpManualNotesAccess}
                        onChange={(e) => setAcpManualNotesAccess(e.target.checked)}
                      />
                      <span>{t('agentsNotesAccessToggle')}</span>
                    </label>
                    {!acpSessionId ? (
                      <Button
                        type="button"
                        variant="primary"
                        size="sm"
                        icon={<BrulionIcon name="play" size={14} />}
                        loading={acpStarting}
                        disabled={!nativeTauri}
                        data-testid="acp-start-session-btn"
                        onClick={() => void handleStartAcpSession()}
                      >
                        {t('acpStartSessionBtn')}
                      </Button>
                    ) : null}
                  </div>
                </>
              ) : null}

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

                  {acpApprovals.map((approval) =>
                    renderAcpApprovalCard(
                      approval,
                      (reqId, approved, optionId) =>
                        void handleRespondAcpPermission(reqId, approved, optionId),
                      decideAcpApproval,
                    ),
                  )}

                  {acpActivity && acpActivity.plan.length > 0 ? (
                    <AgentsPlanChecklist
                      steps={acpActivity.plan.map((entry, idx) => ({
                        id: `acp-plan-${idx}`,
                        label: entry.content,
                        status:
                          entry.status === 'completed' || entry.status === 'done'
                            ? 'done'
                            : entry.status === 'in_progress' || entry.status === 'active'
                              ? 'active'
                              : entry.status === 'failed' || entry.status === 'error'
                                ? 'failed'
                                : 'pending',
                      }))}
                    />
                  ) : null}

                  {acpActivity && acpActivity.tools.length > 0 ? (
                    <div className="acp-tool-calls" data-testid="acp-tool-calls">
                      {acpActivity.tools.map((tool, idx) => {
                        const toolKey = tool.id ?? `${tool.title}-${idx}`;
                        const completed = isAcpToolCompleted(tool.status || '');
                        const failed = isAcpToolFailed(tool.status || '');
                        const isOpen = acpToolOpenOverrides[toolKey] ?? !completed;
                        const parsedDiff = parseAcpToolDiff(tool);
                        const hasBody = Boolean(
                          parsedDiff ||
                            tool.output ||
                            (tool.paths && tool.paths.length > 0),
                        );
                        return (
                          <details
                            key={toolKey}
                            className={`acp-tool-call ${completed ? 'acp-tool-call--done' : failed ? 'acp-tool-call--failed' : 'acp-tool-call--running'}`}
                            data-testid={`acp-tool-call-${idx}`}
                            data-status={tool.status || tool.kind || 'tool'}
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
                              <Chip
                                kind={
                                  completed ? 'done' : failed ? 'overdue' : 'agent'
                                }
                              >
                                {tool.status || tool.kind || 'tool'}
                              </Chip>
                              <span className="acp-tool-call__title">{tool.title}</span>
                              {tool.paths && tool.paths.length > 0 && !isOpen ? (
                                <code className="acp-tool-call__path-hint">
                                  {tool.paths[0]}
                                </code>
                              ) : null}
                            </summary>
                            {hasBody ? (
                              <div className="acp-tool-call__body">
                                {tool.paths && tool.paths.length > 0 && !parsedDiff?.path ? (
                                  <div className="acp-tool-call__paths">
                                    {tool.paths.map((p) => (
                                      <code key={p} className="agent-approval__cmd">
                                        {p}
                                      </code>
                                    ))}
                                  </div>
                                ) : null}
                                {parsedDiff ? (
                                  <div
                                    className="acp-tool-call__diff"
                                    data-testid={`acp-tool-diff-${idx}`}
                                  >
                                    {parsedDiff.path ? (
                                      <code className="agent-approval__cmd">
                                        {parsedDiff.path}
                                      </code>
                                    ) : null}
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
                                  <pre className="chat-diff acp-tool-call__output">
                                    {tool.output}
                                  </pre>
                                ) : null}
                              </div>
                            ) : null}
                          </details>
                        );
                      })}
                    </div>
                  ) : null}

                  <div className="acp-session-transcript" data-testid="acp-session-transcript">
                    {acpMessages.length === 0 ? (
                      <div style={{ color: 'var(--brulion-fg-muted)', fontSize: 13 }}>
                        {t('acpPromptPlaceholder')}
                      </div>
                    ) : (
                      acpMessages.map((msg) => {
                        // (Pictures another device sent with the message: shown, not named.)
                        const own = msg.role === 'user' ? splitChatPictures(msg.text) : null;
                        return (
                          <div
                            key={msg.id}
                            className={msg.role === 'user' ? 'agent-msg-user' : 'agent-msg-assistant'}
                          >
                            {msg.thoughts ? <div className="acp-thoughts">{msg.thoughts}</div> : null}
                            {own && own.pictures.length > 0 ? (
                              <OwnMessagePictures pictures={own.pictures} />
                            ) : null}
                            <AcpMarkdownBody text={own ? own.text : msg.text} />
                          </div>
                        );
                      })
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
                        // Enter that confirms an IME candidate is not a send.
                        if (e.nativeEvent.isComposing || e.keyCode === 229) return;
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
                        icon={<BrulionIcon name="corner-down-left" size={14} />}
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
                  onClick={() => setDiffOpen(false)}
                >
                  <BrulionIcon name="x" size={14} />
                </button>
              </div>
              <div className="agents-unified-dock__body">
                {nativeDiffReady ? (
                  <CodeChangesPanel ws={codeWs} />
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
                    <p className="agents-unified-dock__hint voice-meta">
                      {nativeTauri ? t('agentsUnifiedDiffNoProject') : t('agentsUnifiedDesktopOnlyHint')}
                    </p>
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
                <CodeTerminalPanel ws={codeWs} />
              ) : (
                <p className="agents-unified-dock__hint voice-meta">
                  {nativeTauri ? t('agentsUnifiedDiffNoProject') : t('agentsUnifiedDesktopOnlyHint')}
                </p>
              )}
            </div>
          </section>
        ) : null}
          </>
        )}
      </div>

      {compact && mobileThreadsOpen ? (
        <div
          className="agents-mobile-threads-scrim"
          role="presentation"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setMobileThreadsOpen(false);
          }}
        >
          <div
            className="agents-mobile-threads-sheet"
            role="dialog"
            aria-modal="true"
            aria-label={t('agentsMobileThreadsTitle')}
            data-testid="agents-mobile-threads-sheet"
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
                      const filteredRemoteChats =
                        remoteHost && remoteHost.online
                          ? remoteHost.chats
                              .map((chat, idx) => ({ chat, idx }))
                              .filter(({ chat }) => matchesRemoteChatSearch(remoteHost, chat))
                          : [];
                      return (
                        <div key={dev.id} className="agents-device-group">
                          {renderDeviceRow(dev, 'agents-mobile', () => {
                            setTargetDeviceId((prev) => (prev === dev.id ? null : dev.id));
                            if (!remoteHost?.online) {
                              setMobileThreadsOpen(false);
                            }
                          })}
                          {remoteHost && remoteHost.online ? (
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
                      { id: 'acp' as const, label: t('agentsTabAcp'), Icon: Terminal },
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
          </div>
        </div>
      ) : null}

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

      {activeThread ? (
        <AcpDelegateModal
          open={delegateModal.open}
          onClose={() => setDelegateModal({ open: false })}
          parentThread={activeThread}
          fromMessageId={delegateModal.fromMessageId}
          initialPrompt={delegateModal.initialPrompt}
          agents={acpAgents}
          defaultAgentId={undefined}
          branches={(codeWs.gitStatus.branches ?? []).map((b) => b.name)}
          isCodeProject={!isNotesThread(activeThread) && !isScratchThread(activeThread)}
          onSubmit={handleDelegateSubmit}
        />
      ) : null}
    </div>
  );
}
