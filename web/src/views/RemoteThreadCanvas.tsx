import {
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  Check,
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  CloudOff,
  Copy,
  CornerUpRight,
  Eye,
  FileDiff,
  FilePenLine,
  FolderGit2,
  GitBranch,
  ImagePlus,
  ListPlus,
  Maximize2,
  Minimize2,
  Play,
  RefreshCw,
  RotateCcw,
  Search,
  Send,
  Server,
  ShieldAlert,
  Square,
  Terminal,
  Wrench,
  X,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ClipboardEvent as ReactClipboardEvent,
  type CSSProperties,
  type DragEvent as ReactDragEvent,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from 'react';
import { Button, Kbd, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  acpRemoteProjectBranches,
  acpRemoteProjectChanges,
  acpRemoteTerminalClose,
  acpRemoteTerminalInput,
  acpRemoteTerminalOpen,
  acpRemoteTerminalResize,
  acpRemoteThreadAnswer,
  acpRemoteThreadOption,
  acpRemoteThreadRead,
  acpRemoteThreadResume,
  acpRemoteThreadSend,
  acpRemoteThreadStart,
  acpRemoteThreadStop,
  subscribeRemoteTerminalOutput,
  type PtyLinkDto,
  type RemoteBranchDto,
  type RemoteFileChangeDto,
  type RemoteHostStateDto,
  type RemoteTerminalSnapshotDto,
  type RemoteTerminalState,
  type RemoteThreadDetailDto,
  type RemoteThreadMessageDto,
  type RemoteThreadSnapshotDto,
  type RemoteThreadSummaryDto,
  type RemoteThreadToolDto,
} from '@/rpc';
import { type LatestTicket, useLatestWins } from '@/utils/latestWins';
import '@/styles/views/RemoteThreadCanvas.css';
import {
  computeTerminalGrid,
  openSafeTerminalUrl,
  PASTE_WAIT_MS,
  renderTerminalRowContent,
  useTerminalInputQueue,
  type TerminalInputPayload,
} from '@/views/m10a/code/terminalShared';
import { enterSends } from '@/shell/composerEnter';
import { focusIfAllowed } from '@/shell/focusGuard';
import { fieldFocusWanted } from '@/shell/useViewport';
import {
  getPromptDraft,
  isPromptOnItsWay,
  messageIdFor,
  messageTaken,
  movePromptDraft,
  setPromptOnItsWay,
  type PromptPlace,
} from '@/shell/sessionDrafts';
import { holdQuitFor, textAfterSend, usePromptDraft } from '@/shell/useTypedDrafts';
import { AgentMarkdown } from './AgentMarkdown';
import { ChatThinking, computeSimpleDiff } from './ChatRichCards';
import {
  detectInvisibleCharsInMany,
  formatInvisibleCodeList,
  splitInvisibleChars,
} from './invisibleChars';
import {
  ComposerPictureStrip,
  RemoteMessagePictures,
  pictureRefusalText,
  picturesRefusedText,
} from './RemoteThreadPictures';
import {
  REMOTE_PICTURE_ACCEPT,
  REMOTE_PICTURE_MAX_BYTES,
  addComposerPictures,
  isPicturesRefusal,
  pictureFilesOf,
} from './remotePictures';

type RemoteHostWithCache = RemoteHostStateDto & {
  cached?: boolean;
  lastSyncedAt?: string;
};

type RemoteSnapshotWithCache = RemoteThreadSnapshotDto & {
  cached?: boolean;
  lastSyncedAt?: string;
};

type RemoteFileChangeWithDiff = RemoteFileChangeDto & {
  diff?: string;
  patch?: string;
  oldText?: string;
  newText?: string;
};

interface ParsedRemoteApprovalDetails {
  kind: 'structured' | 'command' | 'raw-json' | 'plain';
  description?: string;
  command?: string;
  path?: string;
  entries: Array<{ key: string; value: string }>;
  prettyJson?: string;
  raw: string;
}

const DESTRUCTIVE_OPTION_RE =
  /^(?:reject|deny|cancel|decline|refuse|abort|block|no|odrzuć|odmów|anuluj|nie|ablehnen|verweigern|abbrechen|nein)\b/i;

function isDestructiveApprovalOption(label: string): boolean {
  return DESTRUCTIVE_OPTION_RE.test(label.trim());
}

function isEditableKeyboardTarget(target: EventTarget | null): boolean {
  if (!target || typeof (target as HTMLElement).tagName !== 'string') return false;
  const el = target as HTMLElement;
  const tag = el.tagName.toLowerCase();
  if (tag === 'input' || tag === 'textarea' || tag === 'select') return true;
  if (el.isContentEditable || el.getAttribute('contenteditable') === 'true') return true;
  return Boolean(el.closest('[data-keys-owner="terminal"]'));
}

function renderInvisibleText(text: string, keyPrefix: string): ReactNode {
  const segments = splitInvisibleChars(text);
  if (segments.length === 0) return null;
  if (segments.length === 1 && segments[0]!.kind === 'text') return text;
  return segments.map((seg, idx) =>
    seg.kind === 'text' ? (
      <span key={`${keyPrefix}-t-${idx}`}>{seg.text}</span>
    ) : (
      <span
        key={`${keyPrefix}-inv-${seg.match.index}-${idx}`}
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

function formatApprovalValue(value: unknown): string | undefined {
  if (typeof value === 'string') {
    return value.trim() || undefined;
  }
  if (typeof value === 'number' || typeof value === 'boolean') {
    return String(value);
  }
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

function parseRemoteApprovalDetails(details: string): ParsedRemoteApprovalDetails {
  const trimmed = details.trim();
  if (!trimmed.startsWith('{')) {
    if (!trimmed.includes('\n') && trimmed.length > 0 && trimmed.length <= 240) {
      return { kind: 'command', command: trimmed, entries: [], raw: details };
    }
    return { kind: 'plain', entries: [], raw: details };
  }
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return { kind: 'plain', entries: [], raw: details };
    }
    const obj = parsed as Record<string, unknown>;
    const prettyJson = JSON.stringify(obj, null, 2);
    const consumedKeys = new Set<string>();

    const readStr = (...keys: string[]): string | undefined => {
      for (const key of keys) {
        const val = obj[key];
        if (typeof val === 'string' && val.trim().length > 0) {
          consumedKeys.add(key);
          return val.trim();
        }
      }
      return undefined;
    };

    const description = readStr('description', 'reason', 'summary', 'message');
    let command: string | undefined;
    for (const cmdKey of ['command', 'cmd']) {
      const rawCmd = obj[cmdKey];
      if (typeof rawCmd === 'string' && rawCmd.trim()) {
        command = rawCmd.trim();
        consumedKeys.add(cmdKey);
        break;
      }
      if (Array.isArray(rawCmd)) {
        const joined = rawCmd.map((x) => String(x)).filter(Boolean).join(' ');
        if (joined) {
          command = joined;
          consumedKeys.add(cmdKey);
          break;
        }
      }
    }
    const path = readStr('path', 'filePath', 'file_path', 'targetPath', 'target_path', 'file', 'cwd');

    const entries: Array<{ key: string; value: string }> = [];
    for (const argKey of ['args', 'arguments', 'params']) {
      if (argKey in obj) {
        const formatted = formatApprovalValue(obj[argKey]);
        consumedKeys.add(argKey);
        if (formatted) {
          entries.push({ key: argKey, value: formatted });
        }
      }
    }
    for (const [key, val] of Object.entries(obj)) {
      if (consumedKeys.has(key)) continue;
      if (typeof val === 'string' || typeof val === 'number' || typeof val === 'boolean') {
        const formatted = String(val).trim();
        if (formatted && formatted.length <= 200) {
          entries.push({ key, value: formatted });
        }
      }
    }

    if (description || command || path || entries.length > 0) {
      return {
        kind: 'structured',
        description,
        command,
        path,
        entries,
        prettyJson,
        raw: details,
      };
    }
    return { kind: 'raw-json', entries: [], prettyJson, raw: details };
  } catch {
    return { kind: 'plain', entries: [], raw: details };
  }
}

interface RemoteDiffLine {
  kind: 'add' | 'del' | 'ctx' | 'hunk';
  sign: string;
  text: string;
}

function parseUnifiedDiffLines(patch: string): RemoteDiffLine[] {
  const result: RemoteDiffLine[] = [];
  for (const rawLine of patch.replace(/\r\n?/g, '\n').split('\n')) {
    if (
      rawLine.startsWith('diff --git ') ||
      rawLine.startsWith('index ') ||
      rawLine.startsWith('--- ') ||
      rawLine.startsWith('+++ ')
    ) {
      continue;
    }
    if (rawLine.startsWith('@@')) {
      result.push({ kind: 'hunk', sign: '@@', text: rawLine });
    } else if (rawLine.startsWith('+')) {
      result.push({ kind: 'add', sign: '+', text: rawLine.slice(1) });
    } else if (rawLine.startsWith('-')) {
      result.push({ kind: 'del', sign: '-', text: rawLine.slice(1) });
    } else if (rawLine.startsWith(' ')) {
      result.push({ kind: 'ctx', sign: ' ', text: rawLine.slice(1) });
    } else if (rawLine.length > 0) {
      result.push({ kind: 'ctx', sign: ' ', text: rawLine });
    }
  }
  return result;
}

function extractRemoteChangeDiffLines(item: RemoteFileChangeWithDiff): RemoteDiffLine[] {
  if (typeof item.oldText === 'string' || typeof item.newText === 'string') {
    return computeSimpleDiff(item.oldText ?? '', item.newText ?? '');
  }
  const rawPatch = item.diff || item.patch;
  if (rawPatch && rawPatch.trim().length > 0) {
    return parseUnifiedDiffLines(rawPatch);
  }
  return [];
}

function formatSyncTimestamp(isoOrText: string | undefined): string | null {
  if (!isoOrText) return null;
  const trimmed = isoOrText.trim();
  if (!trimmed) return null;
  const parsed = Date.parse(trimmed);
  if (Number.isNaN(parsed)) return trimmed;
  try {
    return new Intl.DateTimeFormat(undefined, {
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
    }).format(new Date(parsed));
  } catch {
    return trimmed;
  }
}

function RemoteCopyButton({ text, label }: { text: string; label: string }) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, []);

  const handleCopy = async () => {
    try {
      await navigator.clipboard?.writeText(text);
      setCopied(true);
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        setCopied(false);
      }, 1500);
    } catch {
      // Clipboard unavailable in restricted context
    }
  };

  return (
    <button
      type="button"
      className="rtc-msg-copy"
      data-testid="remote-msg-copy-btn"
      data-copied={copied ? 'true' : undefined}
      aria-label={copied ? t('commonCopied') : label}
      title={copied ? t('commonCopied') : label}
      onClick={() => void handleCopy()}
    >
      {copied ? <Check size={12} aria-hidden="true" /> : <Copy size={12} aria-hidden="true" />}
    </button>
  );
}

function workLogToolIcon(tool: RemoteThreadToolDto): { icon: ReactNode; tone: string } {
  const status = tool.status.trim().toLowerCase();
  if (status === 'in_progress' || status === 'pending' || status === 'running') {
    return { icon: <Spinner size={12} />, tone: 'active' };
  }
  if (status === 'failed' || status === 'error') {
    return { icon: <CircleAlert size={13} aria-hidden="true" />, tone: 'failed' };
  }
  const kind = tool.kind.trim().toLowerCase();
  if (kind.includes('read') || kind.includes('view')) {
    return { icon: <Eye size={13} aria-hidden="true" />, tone: 'default' };
  }
  if (kind.includes('edit') || kind.includes('write') || kind.includes('patch')) {
    return { icon: <FilePenLine size={13} aria-hidden="true" />, tone: 'default' };
  }
  if (kind.includes('search') || kind.includes('grep') || kind.includes('find')) {
    return { icon: <Search size={13} aria-hidden="true" />, tone: 'default' };
  }
  if (kind.includes('term') || kind.includes('bash') || kind.includes('shell') || kind.includes('exec')) {
    return { icon: <Terminal size={13} aria-hidden="true" />, tone: 'default' };
  }
  return { icon: <Wrench size={13} aria-hidden="true" />, tone: 'default' };
}

function splitFilePath(filePath: string): { dir: string; base: string } {
  const idx = filePath.lastIndexOf('/');
  if (idx === -1) return { dir: '', base: filePath };
  return { dir: filePath.slice(0, idx), base: filePath.slice(idx + 1) };
}

function normalizeChangeKind(change: string): { code: string; kind: string } {
  const lower = change.trim().toLowerCase();
  if (lower.startsWith('add') || lower === 'untracked' || lower === 'new') {
    return { code: 'A', kind: 'added' };
  }
  if (lower.startsWith('del') || lower.startsWith('rem')) {
    return { code: 'D', kind: 'deleted' };
  }
  if (lower.startsWith('ren') || lower.startsWith('mov')) {
    return { code: 'R', kind: 'renamed' };
  }
  return { code: 'M', kind: 'modified' };
}

export interface RemoteComposerFocusHandoff {
  token: number;
  selectionStart: number;
  selectionEnd: number;
}

export interface RemoteThreadCanvasProps {
  host: RemoteHostStateDto;
  path: string;
  initialSummary?: RemoteThreadSummaryDto | null;
  initialFocus?: RemoteComposerFocusHandoff | null;
  compact?: boolean;
  onBack: () => void;
  onOpenMobileThreads?: () => void;
  onRefreshOverview: () => void;
  onNotify: (message: string, tone: 'success' | 'danger' | 'neutral') => void;
}

type DockTerminalState = 'starting' | 'stopped' | RemoteTerminalState;

interface RemoteTerminalDockProps {
  host: RemoteHostStateDto;
  project: string;
  worktree: string;
  compact: boolean;
  onCloseDock: () => void;
  onNotify: RemoteThreadCanvasProps['onNotify'];
}

function formatRemoteTerminalError(
  rawError: string | undefined,
  errorCode: string | undefined,
  state: DockTerminalState,
  hostName: string,
  t: ReturnType<typeof useI18n>['t'],
): string {
  const code = (errorCode ?? '').trim().toLowerCase();
  const raw = (rawError ?? '').trim();
  if (
    code === 'no_terminals' ||
    code === 'not_found' ||
    raw.startsWith('no_terminals:') ||
    raw.startsWith('not_found:')
  ) {
    return t('agentsRemoteTerminalUnsupported', { device: hostName });
  }
  if (code === 'scope' || raw.startsWith('scope:')) {
    return t('agentsRemoteTerminalScopeDenied', { device: hostName });
  }
  if (state === 'stopped') {
    return t('agentsRemoteTerminalStopped');
  }
  if (state === 'disconnected' || code === 'no_terminal') {
    return t('agentsRemoteTerminalDisconnected', { device: hostName });
  }
  return raw || t('agentsRemoteTerminalDisconnected', { device: hostName });
}

function RemoteTerminalDock({
  host,
  project,
  worktree,
  compact,
  onCloseDock,
  onNotify,
}: RemoteTerminalDockProps) {
  const { t } = useI18n();
  const [termState, setTermState] = useState<DockTerminalState>('starting');
  const [snapshot, setSnapshot] = useState<RemoteTerminalSnapshotDto | null>(null);
  const [exitCode, setExitCode] = useState<number | null>(null);
  const [reconnectAttempt, setReconnectAttempt] = useState(0);
  const [errorText, setErrorText] = useState<string | undefined>(undefined);
  const [errorCode, setErrorCode] = useState<string | undefined>(undefined);
  const [maximized, setMaximized] = useState(false);
  // What is typed on the command line waits for the terminal of the same folder.
  const commandPlace: PromptPlace = {
    of: 'remoteTerminal',
    deviceId: host.deviceId,
    project,
    worktree: worktree ?? '',
  };
  const { text: commandDraft, setText: setCommandDraft } = usePromptDraft(commandPlace, host.name);

  const sessionIdRef = useRef<string | null>(null);
  const sessionOpenings = useLatestWins();
  const mountedRef = useRef(true);
  const screenRef = useRef<HTMLDivElement | null>(null);
  const pinnedBottomRef = useRef(true);
  const lastSizeRef = useRef<{ cols: number; rows: number } | null>(null);
  const fontSize = compact ? 12 : 13;

  const { send: sendRemoteInput, drop: dropRemoteInput } =
    useTerminalInputQueue<TerminalInputPayload>((sessionId, input) =>
      acpRemoteTerminalInput({ ...input, sessionId }),
    );

  const closeCurrentSession = useCallback(() => {
    sessionOpenings.invalidate();
    const sid = sessionIdRef.current;
    sessionIdRef.current = null;
    lastSizeRef.current = null;
    if (sid) {
      dropRemoteInput(sid);
      void acpRemoteTerminalClose(sid).catch(() => {});
    }
  }, [dropRemoteInput, sessionOpenings]);

  const openSession = useCallback(async () => {
    closeCurrentSession();
    const opening = sessionOpenings.watch();
    setTermState('starting');
    setExitCode(null);
    setReconnectAttempt(0);
    setErrorText(undefined);
    setErrorCode(undefined);

    const rect = screenRef.current?.getBoundingClientRect();
    const dims =
      rect && rect.width > 0 && rect.height > 0
        ? computeTerminalGrid(rect.width, rect.height, fontSize)
        : compact
          ? { cols: 48, rows: 14 }
          : { cols: 100, rows: 24 };

    try {
      const opened = await acpRemoteTerminalOpen({
        deviceId: host.deviceId,
        project,
        worktree: worktree || undefined,
        cols: dims.cols,
        rows: dims.rows,
        title: `${host.name} · ${project}`,
      });
      if (!mountedRef.current || !opening.isCurrent()) {
        if (opened?.sessionId) {
          void acpRemoteTerminalClose(opened.sessionId).catch(() => {});
        }
        return;
      }
      if (!opened?.sessionId) {
        setTermState('failed');
        setErrorText(opened?.error);
        setErrorCode(opened?.errorCode ?? 'no_terminals');
        return;
      }
      sessionIdRef.current = opened.sessionId;
      lastSizeRef.current = { cols: opened.cols, rows: opened.rows };
      setSnapshot(opened);
      setTermState(opened.state);
      setExitCode(opened.exitCode ?? null);
      setReconnectAttempt(opened.reconnectAttempt ?? 0);
      setErrorText(opened.error);
      setErrorCode(opened.errorCode);
    } catch (err) {
      if (!mountedRef.current || !opening.isCurrent()) return;
      const msg = err instanceof Error ? err.message : String(err);
      const colonIdx = msg.indexOf(':');
      const inferredCode = colonIdx > 0 && colonIdx <= 24 ? msg.slice(0, colonIdx).trim() : undefined;
      setTermState('failed');
      setErrorText(msg);
      setErrorCode(inferredCode);
    }
  }, [closeCurrentSession, compact, fontSize, host.deviceId, host.name, project, sessionOpenings, worktree]);

  // Open on mount / target change and ALWAYS close the host terminal when leaving!
  useEffect(() => {
    mountedRef.current = true;
    void openSession();
    const handleBeforeUnload = () => {
      closeCurrentSession();
    };
    window.addEventListener('beforeunload', handleBeforeUnload);
    return () => {
      mountedRef.current = false;
      window.removeEventListener('beforeunload', handleBeforeUnload);
      closeCurrentSession();
    };
  }, [openSession, closeCurrentSession]);

  // Subscribe to streamed remote terminal snapshots from `src-tauri`
  useEffect(() => {
    return subscribeRemoteTerminalOutput((snap) => {
      if (!sessionIdRef.current || snap.sessionId !== sessionIdRef.current) return;
      setSnapshot(snap);
      setTermState(snap.state);
      setExitCode(snap.exitCode ?? null);
      setReconnectAttempt(snap.reconnectAttempt ?? 0);
      setErrorText(snap.error);
      setErrorCode(snap.errorCode);
    });
  }, []);

  // Keep host PTY dimensions in sync with container size
  const syncSize = useCallback(() => {
    const sid = sessionIdRef.current;
    const el = screenRef.current;
    if (!sid || !el || (termState !== 'running' && termState !== 'reconnecting')) return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const dims = computeTerminalGrid(rect.width, rect.height, fontSize);
    const prev = lastSizeRef.current;
    if (prev && prev.cols === dims.cols && prev.rows === dims.rows) return;
    lastSizeRef.current = dims;
    void acpRemoteTerminalResize(sid, dims.cols, dims.rows)
      .then((resized) => {
        if (mountedRef.current && sessionIdRef.current === sid && resized?.sessionId === sid) {
          setSnapshot(resized);
        }
      })
      .catch(() => {});
  }, [fontSize, termState]);

  useEffect(() => {
    const el = screenRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const schedule = () => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => {
        timer = null;
        syncSize();
      }, 80);
    };
    const observer = new ResizeObserver(schedule);
    observer.observe(el);
    syncSize();
    return () => {
      observer.disconnect();
      if (timer) clearTimeout(timer);
    };
  }, [syncSize, maximized]);

  // Auto-scroll to latest output while pinned to bottom
  const rows = snapshot ? [...snapshot.historyRows, ...snapshot.screenRows] : [];
  useEffect(() => {
    const el = screenRef.current;
    if (!el || !pinnedBottomRef.current) return;
    el.scrollTop = el.scrollHeight;
  }, [rows.length, snapshot?.cursorRow, snapshot?.cursorCol]);

  const isLive = termState === 'running' || termState === 'reconnecting';

  const handleStop = () => {
    closeCurrentSession();
    setTermState('stopped');
    setErrorText(undefined);
    setErrorCode(undefined);
  };

  const handleClose = () => {
    closeCurrentSession();
    onCloseDock();
  };

  const handleKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const sid = sessionIdRef.current;
    if (!sid || !isLive) return;
    if ((e.ctrlKey || e.metaKey) && e.shiftKey) {
      const k = e.key.toLowerCase();
      if (k === 'v' && typeof navigator !== 'undefined' && navigator.clipboard?.readText) {
        e.preventDefault();
        const pasted = Promise.race([
          navigator.clipboard
            .readText()
            .then((txt): TerminalInputPayload | null => (txt ? { data: txt, isPaste: true } : null)),
          new Promise<null>((resolve) => setTimeout(() => resolve(null), PASTE_WAIT_MS)),
        ]);
        void sendRemoteInput(sid, pasted).catch(() => {});
        return;
      }
      if (k === 'm') {
        e.preventDefault();
        setMaximized((v) => !v);
        return;
      }
    }
    if (e.key === 'Shift' || e.key === 'Control' || e.key === 'Alt' || e.key === 'Meta') return;
    e.preventDefault();

    const modifiers = {
      shift: e.shiftKey,
      ctrl: e.ctrlKey,
      alt: e.altKey,
      meta: e.metaKey,
    };
    if (e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey) {
      void sendRemoteInput(sid, { data: e.key }).catch(() => {});
    } else {
      void sendRemoteInput(sid, { keyName: e.key, modifiers }).catch(() => {});
    }
  };

  const handlePaste = (e: ReactClipboardEvent<HTMLDivElement>) => {
    const sid = sessionIdRef.current;
    if (!sid || !isLive) return;
    const text = e.clipboardData?.getData('text');
    if (!text) return;
    e.preventDefault();
    void sendRemoteInput(sid, { data: text, isPaste: true }).catch(() => {});
  };

  const sendQuickKey = (
    keyName: string,
    modifiers = { shift: false, ctrl: false, alt: false, meta: false },
  ) => {
    const sid = sessionIdRef.current;
    if (!sid || !isLive) return;
    void sendRemoteInput(sid, { keyName, modifiers }).catch(() => {});
    screenRef.current?.focus();
  };

  const handleCommandSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const sid = sessionIdRef.current;
    if (!sid || !isLive) return;
    const cmd = commandDraft;
    setCommandDraft('');
    try {
      await sendRemoteInput(sid, { data: `${cmd}\r` });
    } catch {
      if (getPromptDraft(commandPlace).text === '') {
        setCommandDraft(cmd);
        return;
      }
      // (The next command is being typed there: this one is told of instead.)
      onNotify(
        t('agentsRemoteTerminalCommandNotSent', { command: cmd, device: host.name }),
        'danger',
      );
    }
  };

  const handleOpenLink = (link: PtyLinkDto) => {
    if (link.kind === 'url') {
      openSafeTerminalUrl(link.target);
    }
  };

  const dotState =
    termState === 'running'
      ? 'online'
      : termState === 'reconnecting' || termState === 'starting'
        ? 'asking'
        : termState === 'failed' || termState === 'disconnected'
          ? 'failed'
          : 'offline';

  const showExitRow =
    termState === 'stopped' ||
    termState === 'exited' ||
    termState === 'disconnected' ||
    termState === 'failed' ||
    termState === 'closed';

  return (
    <section
      className="rtc-terminal-dock"
      data-maximized={maximized ? 'true' : undefined}
      data-testid="remote-terminal-dock"
      aria-label={t('agentsRemoteTerminalScreenAria', { device: host.name, project })}
    >
      <div className="rtc-terminal__head">
        <div className="rtc-terminal__title">
          <span className="rtc-conn-dot" data-state={dotState} aria-hidden="true" />
          <Terminal size={13} aria-hidden="true" />
          <span className="rtc-terminal__title-text">
            {t('agentsRemoteTerminalTitle', { project })}
          </span>
          <span className="rtc-terminal__meta">
            {host.name}
            {snapshot ? ` · ${snapshot.cols}×${snapshot.rows}` : ''}
          </span>
          {termState === 'running' ? (
            <span className="rtc-terminal__live">{t('agentsRemoteTerminalStatusConnected')}</span>
          ) : null}
        </div>
        <div className="rtc-terminal__actions">
          {isLive ? (
            <button
              type="button"
              className="rtc-panel-btn"
              data-testid="remote-terminal-stop-btn"
              aria-label={t('agentsRemoteTerminalStopBtn')}
              title={t('agentsRemoteTerminalStopBtn')}
              onClick={handleStop}
            >
              <Square size={11} aria-hidden="true" />
              <span className="rtc-panel-btn__label">{t('agentsRemoteTerminalStopBtn')}</span>
            </button>
          ) : termState !== 'starting' && !showExitRow ? (
            <button
              type="button"
              className="rtc-panel-btn"
              data-testid="remote-terminal-header-reconnect-btn"
              aria-label={t('agentsRemoteTerminalReconnectBtn')}
              title={t('agentsRemoteTerminalReconnectBtn')}
              onClick={() => void openSession()}
            >
              <RotateCcw size={12} aria-hidden="true" />
              <span className="rtc-panel-btn__label">{t('agentsRemoteTerminalReconnectBtn')}</span>
            </button>
          ) : null}
          <button
            type="button"
            className="rtc-panel-btn rtc-panel-btn--icon"
            aria-label={
              maximized
                ? t('agentsRemoteTerminalRestoreAria')
                : t('agentsRemoteTerminalMaximizeAria')
            }
            title={
              maximized
                ? t('agentsRemoteTerminalRestoreAria')
                : t('agentsRemoteTerminalMaximizeAria')
            }
            data-testid="remote-terminal-maximize-btn"
            onClick={() => setMaximized((v) => !v)}
          >
            {maximized ? (
              <Minimize2 size={13} aria-hidden="true" />
            ) : (
              <Maximize2 size={13} aria-hidden="true" />
            )}
          </button>
          <button
            type="button"
            className="rtc-panel-btn rtc-panel-btn--icon"
            aria-label={t('agentsRemoteTerminalCloseAria')}
            title={t('agentsRemoteTerminalCloseAria')}
            data-testid="remote-terminal-close-btn"
            onClick={handleClose}
          >
            <X size={13} aria-hidden="true" />
          </button>
        </div>
      </div>

      {termState === 'reconnecting' ? (
        <div
          className="rtc-terminal__status"
          role="status"
          data-testid="remote-terminal-status"
        >
          <Spinner size={12} />
          <span>
            {t('agentsRemoteTerminalReconnecting', {
              device: host.name,
              attempt: Math.max(1, reconnectAttempt),
            })}
          </span>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => void openSession()}
          >
            {t('agentsRemoteTerminalReconnectBtn')}
          </Button>
        </div>
      ) : null}

      <div className="rtc-terminal__body">
        {termState === 'starting' && rows.length === 0 ? (
          <div className="rtc-terminal__connecting" data-testid="remote-terminal-connecting">
            <Spinner size={14} />
            <span>{t('agentsRemoteTerminalConnecting', { device: host.name })}</span>
          </div>
        ) : (
          <div
            ref={screenRef}
            className="cide-term__screen rtc-terminal__screen"
            tabIndex={0}
            role="textbox"
            aria-multiline="true"
            aria-label={t('agentsRemoteTerminalScreenAria', { device: host.name, project })}
            data-cursor="block"
            data-testid="remote-terminal-output"
            style={{ '--m10a-term-font': `${fontSize}px` } as CSSProperties}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
            onScroll={(e) => {
              const el = e.currentTarget;
              pinnedBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 28;
            }}
          >
            {rows.length === 0 ? (
              <div className="cide-term__row voice-meta">
                {worktree || project} $
              </div>
            ) : (
              rows.map((row, idx) => {
                const isCursorRow =
                  isLive &&
                  snapshot != null &&
                  snapshot.cursorVisible &&
                  row.index === snapshot.cursorRow;
                return (
                  <div key={`${row.index}-${idx}`} className="cide-term__row">
                    {renderTerminalRowContent(
                      row,
                      handleOpenLink,
                      t('codeModeTermOpenLinkHint'),
                      isCursorRow ? snapshot.cursorCol : null,
                      false,
                    )}
                  </div>
                );
              })
            )}
          </div>
        )}
      </div>

      {showExitRow ? (
        <div
          className="rtc-terminal__exit"
          data-failed={termState === 'failed' || termState === 'disconnected' ? 'true' : undefined}
          data-testid="remote-terminal-exit-row"
        >
          <span>
            {termState === 'exited'
              ? t('codeModeTermExited', { code: exitCode ?? 0 })
              : formatRemoteTerminalError(errorText, errorCode, termState, host.name, t)}
          </span>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            icon={<RotateCcw size={12} />}
            data-testid="remote-terminal-reconnect-btn"
            onClick={() => void openSession()}
          >
            {t('agentsRemoteTerminalReconnectBtn')}
          </Button>
        </div>
      ) : null}

      <div className="rtc-terminal__controls">
        <div className="rtc-terminal__keys" role="toolbar" aria-label={t('remoteTerminalKeysAria')}>
          <button
            type="button"
            className="rtc-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-ctrlc"
            onClick={() =>
              sendQuickKey('c', { shift: false, ctrl: true, alt: false, meta: false })
            }
          >
            Ctrl+C
          </button>
          <button
            type="button"
            className="rtc-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-tab"
            onClick={() => sendQuickKey('Tab')}
          >
            Tab
          </button>
          <button
            type="button"
            className="rtc-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-esc"
            onClick={() => sendQuickKey('Escape')}
          >
            Esc
          </button>
          <button
            type="button"
            className="rtc-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-up"
            aria-label={t('remoteTerminalKeyUp')}
            onClick={() => sendQuickKey('ArrowUp')}
          >
            ↑
          </button>
          <button
            type="button"
            className="rtc-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-down"
            aria-label={t('remoteTerminalKeyDown')}
            onClick={() => sendQuickKey('ArrowDown')}
          >
            ↓
          </button>
        </div>
        <form
          className="rtc-terminal__form"
          onSubmit={(e) => void handleCommandSubmit(e)}
        >
          <input
            type="text"
            className="rtc-terminal__input"
            placeholder={t('agentsRemoteTerminalInputPlaceholder', { device: host.name })}
            aria-label={t('agentsRemoteTerminalInputPlaceholder', { device: host.name })}
            data-testid="remote-terminal-input"
            disabled={!isLive}
            value={commandDraft}
            onChange={(e) => setCommandDraft(e.target.value)}
          />
          <Button
            type="submit"
            variant="secondary"
            size="sm"
            disabled={!isLive}
            data-testid="remote-terminal-send-btn"
            icon={<Send size={11} />}
          >
            {t('agentsRemoteTerminalSendBtn')}
          </Button>
        </form>
      </div>
    </section>
  );
}

interface ThreadTicket {
  key: string;
  opening: LatestTicket;
}

export function RemoteThreadCanvas({
  host,
  path,
  initialSummary = null,
  initialFocus = null,
  compact = false,
  onBack,
  onOpenMobileThreads,
  onRefreshOverview,
  onNotify,
}: RemoteThreadCanvasProps) {
  const { t, tp } = useI18n();
  const hostWithCache = host as RemoteHostWithCache;
  const isOffline = !host.online;
  const [summary, setSummary] = useState<RemoteThreadSummaryDto | null>(initialSummary);
  const [detail, setDetail] = useState<RemoteThreadDetailDto | null>(null);
  const [messages, setMessages] = useState<RemoteThreadMessageDto[]>([]);
  const [snapshotCached, setSnapshotCached] = useState(false);
  const [snapshotLastSyncedAt, setSnapshotLastSyncedAt] = useState<string | undefined>(undefined);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [pictureError, setPictureError] = useState<string | null>(null);
  const [attaching, setAttaching] = useState(0);
  // Asked of the host from this field, and not answered yet (a send is told by the draft).
  const [isAsking, setBusy] = useState(false);
  const [changesOpen, setChangesOpen] = useState(false);
  const [changesLoading, setChangesLoading] = useState(false);
  const [changes, setChanges] = useState<RemoteFileChangeWithDiff[]>([]);
  const [changesError, setChangesError] = useState<string | null>(null);
  const [expandedChanges, setExpandedChanges] = useState<Record<string, boolean>>({});
  const [expandedTools, setExpandedTools] = useState<Record<string, boolean>>({});
  const [terminalOpen, setTerminalOpen] = useState(false);
  const [showScrollBottom, setShowScrollBottom] = useState(false);
  const [dragOver, setDragOver] = useState(false);

  // The open thread: a host's device and the thread's path. Everything asked of the host
  // answers for the thread that was open when it was asked: by then another one may be.
  const threadKey = `${host.deviceId}\0${path}`;
  const threadKeyRef = useRef(threadKey);
  threadKeyRef.current = threadKey;
  // Invalidated each time a thread is opened (again): a ticket of an earlier opening is stale.
  const threadOpenings = useLatestWins();
  const mountedRef = useRef(true);
  const initialSummaryRef = useRef(initialSummary);
  initialSummaryRef.current = initialSummary;
  // The long poll's `since`, and the thread it is a revision of.
  const lastRevisionRef = useRef<{ key: string; revision: number }>({ key: '', revision: -1 });
  const lastMsgCountRef = useRef<number>(-1);
  const prevActiveRef = useRef<boolean>(false);
  const transcriptRef = useRef<HTMLDivElement | null>(null);
  const pinnedBottomRef = useRef(true);
  const composerInputRef = useRef<HTMLTextAreaElement | null>(null);
  const consumedFocusTokenRef = useRef<number | null>(null);
  const pictureInputRef = useRef<HTMLInputElement | null>(null);
  const attachQueueRef = useRef<Promise<void>>(Promise.resolve());

  const title = summary?.name || path.split('/').pop()?.replace(/\.md$/i, '') || path;
  // The open thread's own text and pictures: each thread keeps them until they are sent.
  const promptPlace: PromptPlace = { of: 'remoteThread', deviceId: host.deviceId, path };
  const {
    text: draft,
    pictures,
    isOnItsWay,
    setText: setDraft,
    setPictures,
  } = usePromptDraft(promptPlace, title);
  const busy = isAsking || isOnItsWay;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  /** A ticket for the thread open now, to check once an answer comes back. */
  const currentTicket = useCallback(
    (): ThreadTicket => ({ key: threadKeyRef.current, opening: threadOpenings.watch() }),
    [threadOpenings],
  );

  /** Whether the thread `ticket` was taken for is still the one open (and shown at all). */
  const isCurrent = useCallback(
    (ticket: ThreadTicket): boolean =>
      mountedRef.current &&
      threadKeyRef.current === ticket.key &&
      ticket.opening.isCurrent(),
    [],
  );

  const loadSnapshot = useCallback(
    async (opts?: { includePage?: boolean; waitSecs?: number }) => {
      const includePage = opts?.includePage ?? true;
      const waitSecs = opts?.waitSecs ?? 0;
      const key = `${host.deviceId}\0${path}`;
      // (The thread this callback was made for, which may already be closed.)
      const ticket: ThreadTicket = { key, opening: threadOpenings.watch() };
      const stale = () => !isCurrent(ticket);
      if (stale()) return;
      const last = lastRevisionRef.current;
      const since = waitSecs > 0 && last.key === key ? last.revision : -1;
      try {
        const snap = (await acpRemoteThreadRead({
          deviceId: host.deviceId,
          path,
          since,
          waitSecs,
          includePage,
        })) as RemoteSnapshotWithCache;
        if (stale()) return;
        if (snap.error) {
          setError(snap.error);
          return;
        }
        setError(null);
        setSnapshotCached(Boolean(snap.cached));
        if (snap.lastSyncedAt) {
          setSnapshotLastSyncedAt(snap.lastSyncedAt);
        }
        lastRevisionRef.current = { key, revision: snap.revision };
        if (snap.chat) {
          setSummary(snap.chat);
        }
        if (snap.detail) {
          setDetail(snap.detail);
        }
        if (snap.pageLoaded) {
          setMessages(snap.messages);
          lastMsgCountRef.current = snap.messages.length;
        } else {
          const reportedCount = snap.detail?.messages ?? snap.chat?.messages ?? -1;
          const nowActive =
            snap.detail?.state === 'running' ||
            snap.detail?.state === 'queued' ||
            snap.detail?.state === 'asking';
          const transitionedToDone = prevActiveRef.current && !nowActive;
          prevActiveRef.current = nowActive;
          if (
            (reportedCount >= 0 && reportedCount !== lastMsgCountRef.current) ||
            transitionedToDone
          ) {
            const withPage = (await acpRemoteThreadRead({
              deviceId: host.deviceId,
              path,
              since: -1,
              waitSecs: 0,
              includePage: true,
            })) as RemoteSnapshotWithCache;
            if (stale()) return;
            setSnapshotCached(Boolean(withPage.cached));
            if (withPage.lastSyncedAt) {
              setSnapshotLastSyncedAt(withPage.lastSyncedAt);
            }
            if (withPage.pageLoaded) {
              setMessages(withPage.messages);
              lastMsgCountRef.current = withPage.messages.length;
            }
            if (withPage.chat) setSummary(withPage.chat);
            if (withPage.detail) setDetail(withPage.detail);
            lastRevisionRef.current = { key, revision: withPage.revision };
          }
        }
      } catch (err) {
        if (stale()) return;
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        if (!stale()) setLoading(false);
      }
    },
    [host.deviceId, path, isCurrent, threadOpenings],
  );

  // Initial load + responsive long-poll loop while open
  // (Only a new thread or host starts it again: a new summary object for the same thread
  // does not.)
  useEffect(() => {
    let cancelled = false;
    // Whatever the thread opened before still has in flight is dropped when it answers.
    threadOpenings.invalidate();
    lastRevisionRef.current = { key: `${host.deviceId}\0${path}`, revision: -1 };
    lastMsgCountRef.current = -1;
    prevActiveRef.current = false;
    pinnedBottomRef.current = true;
    setLoading(true);
    setSummary(initialSummaryRef.current);
    setDetail(null);
    setMessages([]);
    setSnapshotCached(false);
    setSnapshotLastSyncedAt(undefined);
    setError(null);
    setChangesOpen(false);
    setChangesLoading(false);
    setChangesError(null);
    setChanges([]);
    setExpandedChanges({});
    setExpandedTools({});
    setTerminalOpen(false);
    setShowScrollBottom(false);
    setPictureError(null);
    setAttaching(0);
    setBusy(false);

    const run = async () => {
      await loadSnapshot({ includePage: true, waitSecs: 0 });
      while (!cancelled) {
        await loadSnapshot({ includePage: false, waitSecs: 6 });
        if (cancelled) break;
        await new Promise((resolve) => window.setTimeout(resolve, 400));
      }
    };
    void run();

    return () => {
      cancelled = true;
    };
  }, [host.deviceId, path, loadSnapshot]);

  // Preserve keyboard focus and caret when transitioning from RemoteNewThreadComposer.
  useLayoutEffect(() => {
    if (!initialFocus || consumedFocusTokenRef.current === initialFocus.token) return;
    const el = composerInputRef.current;
    if (!el || isOffline) return;
    consumedFocusTokenRef.current = initialFocus.token;
    if (focusIfAllowed(el)) {
      const len = el.value.length;
      const start = Math.max(0, Math.min(len, initialFocus.selectionStart));
      const end = Math.max(start, Math.min(len, initialFocus.selectionEnd));
      el.setSelectionRange(start, end);
    }
  }, [initialFocus, isOffline]);

  // Auto-grow composer textarea up to 180px
  useEffect(() => {
    const el = composerInputRef.current;
    if (!el) return;
    el.style.height = 'auto';
    if (el.scrollHeight > 0) {
      el.style.height = `${Math.min(el.scrollHeight, 180)}px`;
    }
  }, [draft]);

  const effectiveState = detail?.state || summary?.state || 'idle';
  const isActive =
    effectiveState === 'running' || effectiveState === 'queued' || effectiveState === 'asking';
  const project = summary?.project || '';
  const branch = summary?.branch || '';
  const worktree = summary?.worktree || '';
  const canUseTerminal = Boolean(project) && !host.viaDeviceId;
  // (A device that publishes through a host takes what is asked of it from an inbox of a few
  // kilobytes a request: no pictures.)
  const canAttachPictures = !host.viaDeviceId && !isOffline;
  // (A message does not leave while offline or while a file attached to it is still being read.)
  const canSend =
    !isOffline && (draft.trim().length > 0 || pictures.length > 0) && !busy && attaching === 0;
  const changedCount = changes.length > 0 ? changes.length : (summary?.changed ?? 0);
  const isCached = Boolean(hostWithCache.cached || snapshotCached);
  const lastSyncedLabel = formatSyncTimestamp(
    snapshotLastSyncedAt ?? hostWithCache.lastSyncedAt ?? host.lastSeen,
  );
  const offlineActionHint = `${host.name} (${t('agentsDeviceOffline')})`;

  const connectionDotState = (() => {
    if (!host.online || host.connection === 'asleep') return 'offline';
    if (effectiveState === 'asking') return 'asking';
    if (effectiveState === 'failed') return 'failed';
    if (isActive) return 'running';
    return 'online';
  })();

  const stateLabel = (() => {
    switch (effectiveState) {
      case 'running':
        return t('agentsRemoteStateRunning');
      case 'asking':
        return t('agentsRemoteStateAsking');
      case 'queued':
        return t('agentsRemoteStateQueued');
      case 'failed':
        return t('agentsRemoteStateFailed');
      default:
        return t('agentsRemoteStateIdle');
    }
  })();

  const syncStatusText = !host.online
    ? t('agentsDeviceOffline')
    : host.connection === 'asleep'
      ? t('agentsDeviceAsleep')
      : stateLabel;

  const loadRemoteChanges = useCallback(async () => {
    if (!project) return;
    const ticket = currentTicket();
    setChangesLoading(true);
    setChangesError(null);
    try {
      const res = await acpRemoteProjectChanges(
        host.deviceId,
        project,
        worktree || undefined,
      );
      if (!isCurrent(ticket)) return;
      if (res.ok) {
        setChanges(res.changes as RemoteFileChangeWithDiff[]);
      } else {
        setChangesError(res.error ?? 'Failed to load remote changes');
      }
    } catch (err) {
      if (!isCurrent(ticket)) return;
      setChangesError(err instanceof Error ? err.message : String(err));
    } finally {
      if (isCurrent(ticket)) setChangesLoading(false);
    }
  }, [host.deviceId, project, worktree, currentTicket, isCurrent]);

  const handleToggleChanges = () => {
    const next = !changesOpen;
    setChangesOpen(next);
    if (next) {
      void loadRemoteChanges();
    }
  };

  const attachPictures = (files: File[]) => {
    if (files.length === 0 || !canAttachPictures) return;
    const ticket = currentTicket();
    setAttaching((n) => n + 1);
    // One after another: each reads the pictures the one before it left.
    attachQueueRef.current = attachQueueRef.current
      .then(async () => {
        if (!isCurrent(ticket)) return;
        const before = getPromptDraft(promptPlace).pictures;
        const added = await addComposerPictures(before, files);
        // (Pictures read for a thread no longer open are not attached to another.)
        if (!isCurrent(ticket)) return;
        // (Those sent or taken away while these were read are gone.)
        setPictures((now) => [...now, ...added.pictures.slice(before.length)]);
        const refusal = added.refusals[0];
        setPictureError(refusal ? pictureRefusalText(refusal, t, tp) : null);
      })
      .catch(() => {})
      .finally(() => {
        if (isCurrent(ticket)) setAttaching((n) => n - 1);
      });
  };

  const removePicture = (id: string) => {
    setPictures((list) => list.filter((p) => p.id !== id));
    setPictureError(null);
  };

  const handleComposerPaste = (e: ReactClipboardEvent<HTMLTextAreaElement>) => {
    const files = pictureFilesOf(e.clipboardData);
    if (files.length === 0 || !canAttachPictures) return;
    e.preventDefault();
    attachPictures(files);
  };

  const handleComposerDrop = (e: ReactDragEvent<HTMLFormElement>) => {
    setDragOver(false);
    const files = pictureFilesOf(e.dataTransfer);
    if (files.length === 0 || !canAttachPictures) return;
    e.preventDefault();
    attachPictures(files);
  };

  const handleSend = async (mode: '' | 'queue' | 'steer', event?: FormEvent) => {
    event?.preventDefault();
    if (isOffline) return;
    const text = draft.trim();
    if ((!text && pictures.length === 0) || busy || attaching > 0) return;
    // (Asked now: a second press may come before the field is drawn as sending.)
    if (isPromptOnItsWay(promptPlace)) return;
    // What leaves now; the composer stays editable while it does.
    const ticket = currentTicket();
    const sentDraft = draft;
    const sentPictures = pictures;
    setPromptOnItsWay(promptPlace, true);
    const settle = holdQuitFor();
    setError(null);
    setPictureError(null);
    try {
      await acpRemoteThreadSend({
        deviceId: host.deviceId,
        path,
        text,
        id: messageIdFor(promptPlace, text, sentPictures),
        ...(mode ? { mode } : {}),
        ...(sentPictures.length > 0
          ? { pictures: sentPictures.map((p) => ({ name: p.name, data: p.data })) }
          : {}),
      });
      // Only what was sent leaves its composer, also one left meanwhile: what was typed or
      // attached since stays.
      messageTaken(promptPlace);
      setDraft((current) => textAfterSend(current, sentDraft));
      const sentIds = new Set(sentPictures.map((p) => p.id));
      setPictures((list) => list.filter((p) => !sentIds.has(p.id)));
      settle();
      if (!isCurrent(ticket)) {
        // Sent to a thread no longer open: the open one is another.
        onRefreshOverview();
        return;
      }
      pinnedBottomRef.current = true;
      await loadSnapshot({ includePage: true, waitSecs: 0 });
      onRefreshOverview();
    } catch (err) {
      const raw = err instanceof Error ? err.message : String(err);
      const current = isCurrent(ticket);
      if (isPicturesRefusal(raw)) {
        // The host's own words are English: its refusal is said in the user's language.
        const msg = picturesRefusedText(host.name, t);
        if (current) setPictureError(msg);
        onNotify(msg, 'danger');
      } else {
        if (current) setError(raw);
        onNotify(raw, 'danger');
      }
    } finally {
      setPromptOnItsWay(promptPlace, false);
      settle();
    }
  };

  const keepTranscriptAtEnd = useCallback(() => {
    const el = transcriptRef.current;
    if (el && el.scrollHeight - el.scrollTop - el.clientHeight < 480) {
      el.scrollTop = el.scrollHeight;
    }
  }, []);

  // The composer grows with what is attached (and with a refusal's words): the end of the
  // conversation stays in view above it.
  useEffect(() => {
    keepTranscriptAtEnd();
  }, [pictures.length, pictureError, keepTranscriptAtEnd]);

  const handleStop = async () => {
    if (busy || isOffline) return;
    const ticket = currentTicket();
    setBusy(true);
    try {
      await acpRemoteThreadStop(host.deviceId, path);
      await loadSnapshot({ includePage: true, waitSecs: 0 });
      onRefreshOverview();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), 'danger');
    } finally {
      if (isCurrent(ticket)) setBusy(false);
    }
  };

  const handleAnswer = useCallback(
    async (option: string) => {
      if (busy || isOffline) return;
      const ticket = currentTicket();
      setBusy(true);
      try {
        await acpRemoteThreadAnswer(host.deviceId, path, option);
        await loadSnapshot({ includePage: true, waitSecs: 0 });
        onRefreshOverview();
      } catch (err) {
        onNotify(err instanceof Error ? err.message : String(err), 'danger');
      } finally {
        if (isCurrent(ticket)) setBusy(false);
      }
    },
    [busy, isOffline, currentTicket, host.deviceId, path, loadSnapshot, onRefreshOverview, isCurrent, onNotify],
  );

  const handleResumeQueue = async () => {
    if (busy || isOffline) return;
    const ticket = currentTicket();
    setBusy(true);
    try {
      await acpRemoteThreadResume(host.deviceId, path);
      await loadSnapshot({ includePage: true, waitSecs: 0 });
      onRefreshOverview();
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), 'danger');
    } finally {
      if (isCurrent(ticket)) setBusy(false);
    }
  };

  const handleOptionChange = async (optionId: string, optionName: string, value: string) => {
    if (busy || isOffline) return;
    const ticket = currentTicket();
    setBusy(true);
    try {
      await acpRemoteThreadOption(host.deviceId, path, optionId, value);
      onNotify(
        t('agentsRemoteOptionUpdated', { option: optionName, device: host.name }),
        'success',
      );
      await loadSnapshot({ includePage: false, waitSecs: 0 });
    } catch (err) {
      onNotify(err instanceof Error ? err.message : String(err), 'danger');
    } finally {
      if (isCurrent(ticket)) setBusy(false);
    }
  };

  const pendingQuestion = detail?.question ?? null;

  // Wire 1 / 2 / 3 keyboard shortcuts for pending remote approvals (respecting editable targets).
  useEffect(() => {
    if (!pendingQuestion || pendingQuestion.options.length === 0 || busy || isOffline) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) return;
      if (isEditableKeyboardTarget(event.target)) return;
      if (event.key !== '1' && event.key !== '2' && event.key !== '3') return;
      const idx = Number.parseInt(event.key, 10) - 1;
      const chosen = pendingQuestion.options[idx];
      if (!chosen) return;
      event.preventDefault();
      void handleAnswer(chosen);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [pendingQuestion, busy, isOffline, handleAnswer]);

  const parsedQuestionDetails = useMemo(
    () => (pendingQuestion?.details ? parseRemoteApprovalDetails(pendingQuestion.details) : null),
    [pendingQuestion?.details],
  );

  const approvalInvisibleSummary = useMemo(() => {
    if (!pendingQuestion) return null;
    const summaryResult = detectInvisibleCharsInMany([
      pendingQuestion.text,
      pendingQuestion.details,
      pendingQuestion.plan,
      pendingQuestion.file,
      pendingQuestion.oldText,
      pendingQuestion.newText,
    ]);
    return summaryResult.total > 0 ? summaryResult : null;
  }, [pendingQuestion]);

  const approvalInvisibleCodes = useMemo(
    () => (approvalInvisibleSummary ? formatInvisibleCodeList(approvalInvisibleSummary) : ''),
    [approvalInvisibleSummary],
  );

  useEffect(() => {
    const el = transcriptRef.current;
    if (!el || !pinnedBottomRef.current) return;
    el.scrollTop = el.scrollHeight;
  }, [path, messages.length, detail?.partial, detail?.state, pendingQuestion?.text]);

  const handleTimelineScroll = () => {
    const el = transcriptRef.current;
    if (!el) return;
    const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
    pinnedBottomRef.current = dist < 80;
    setShowScrollBottom(dist > 140);
  };

  const scrollToBottom = () => {
    const el = transcriptRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
    pinnedBottomRef.current = true;
    setShowScrollBottom(false);
  };

  const questionDiffLines =
    pendingQuestion && pendingQuestion.file && (pendingQuestion.oldText || pendingQuestion.newText)
      ? computeSimpleDiff(pendingQuestion.oldText, pendingQuestion.newText)
      : [];

  const totalAdditions = changes.reduce((sum, item) => sum + item.additions, 0);
  const totalDeletions = changes.reduce((sum, item) => sum + item.deletions, 0);
  const hasLiveTurn = Boolean(
    detail &&
      (isActive ||
        detail.partial ||
        detail.thoughts ||
        detail.tools.length > 0 ||
        detail.plan.length > 0),
  );
  const isEmptyThread =
    !loading && messages.length === 0 && !detail?.partial && !isActive && !hasLiveTurn;
  const workingStatusText = detail?.status || summary?.status || t('agentsAiWorkingLabel');
  const handleHeaderBack = onOpenMobileThreads ?? onBack;
  const headerBackLabel = onOpenMobileThreads
    ? t('agentsMobileThreadsTitle')
    : t('agentsRemoteBackLocal');

  return (
    <div
      className={`rtc-canvas remote-thread-canvas${compact ? ' rtc-canvas--compact' : ''}`}
      data-testid="remote-thread-canvas"
      data-offline={isOffline ? 'true' : undefined}
    >
      {/* 1. T3 Code Crisp 48px Top Bar */}
      <header className="rtc-header" data-testid="remote-thread-banner">
        <div className="rtc-header__left">
          <button
            type="button"
            className="rtc-header__back"
            aria-label={headerBackLabel}
            title={headerBackLabel}
            data-testid="remote-thread-back-btn"
            onClick={handleHeaderBack}
          >
            {compact ? (
              <ChevronLeft size={16} aria-hidden="true" />
            ) : (
              <ArrowLeft size={14} aria-hidden="true" />
            )}
          </button>

          <span
            className="rtc-conn-dot"
            data-state={connectionDotState}
            data-testid="remote-connection-dot"
            title={`${host.name} · ${syncStatusText}`}
            aria-label={syncStatusText}
          />

          <nav className="rtc-breadcrumb" aria-label={t('agentsUnifiedBreadcrumbAria')}>
            <span className="rtc-breadcrumb__host" data-testid="remote-thread-host">
              {host.name}
            </span>
            {project ? (
              <>
                <span className="rtc-breadcrumb__dot" aria-hidden="true">
                  ·
                </span>
                <span className="rtc-breadcrumb__project" data-testid="remote-thread-project">
                  {project}
                </span>
              </>
            ) : null}
            <span className="rtc-breadcrumb__sep" aria-hidden="true">
              /
            </span>
            <h2 className="rtc-breadcrumb__title" data-testid="remote-thread-title" title={title}>
              {title}
            </h2>
          </nav>
        </div>

        <div className="rtc-header__controls" data-panel-layout-controls="true">
          {project ? (
            <button
              type="button"
              className="rtc-panel-btn"
              aria-pressed={changesOpen}
              aria-label={t('agentsUnifiedToggleDiffAria')}
              title={t('agentsUnifiedToggleDiff')}
              data-testid="remote-toggle-changes-btn"
              onClick={handleToggleChanges}
            >
              <FileDiff size={14} aria-hidden="true" />
              <span className="rtc-panel-btn__label">{t('agentsUnifiedToggleDiff')}</span>
              {changedCount > 0 ? (
                <span className="rtc-panel-btn__badge" data-testid="remote-changes-count">
                  {changedCount}
                </span>
              ) : null}
            </button>
          ) : null}

          {canUseTerminal ? (
            <button
              type="button"
              className="rtc-panel-btn"
              aria-pressed={terminalOpen}
              aria-label={t('agentsUnifiedToggleTerminalAria')}
              title={t('agentsUnifiedToggleTerminal')}
              data-testid="remote-toggle-terminal-btn"
              onClick={() => setTerminalOpen((v) => !v)}
            >
              <Terminal size={14} aria-hidden="true" />
              <span className="rtc-panel-btn__label">{t('agentsUnifiedToggleTerminal')}</span>
            </button>
          ) : null}

          <button
            type="button"
            className="rtc-panel-btn rtc-panel-btn--icon"
            aria-label={t('agentsRemoteRefresh')}
            title={t('agentsRemoteRefresh')}
            data-testid="remote-thread-refresh-btn"
            onClick={() => void loadSnapshot({ includePage: true, waitSecs: 0 })}
          >
            <RefreshCw size={13} className={loading ? 'rtc-spin' : undefined} aria-hidden="true" />
          </button>
        </div>
      </header>

      {/* Main Split Workspace: Center Timeline/Composer/Terminal + Sleek Side Changes Panel */}
      <div className={`rtc-workspace${changesOpen && project ? ' rtc-workspace--with-changes' : ''}`}>
        <div
          className="rtc-center"
          data-terminal-open={terminalOpen && canUseTerminal ? 'true' : undefined}
        >
          {isOffline ? (
            <div
              className="rtc-offline-notice"
              role="status"
              data-testid="remote-offline-notice"
              data-cached={isCached ? 'true' : undefined}
            >
              <CloudOff size={14} aria-hidden="true" />
              <div className="rtc-offline-notice__body">
                <span className="rtc-offline-notice__title">
                  {host.name} · {t('agentsDeviceOffline')}
                  {lastSyncedLabel
                    ? ` · ${t('agentsPublishedLastSeen', { time: lastSyncedLabel })}`
                    : ''}
                </span>
                <span className="rtc-offline-notice__desc">
                  {t('acpPublishStateOffline')}
                </span>
              </div>
            </div>
          ) : null}

          {error && !(isOffline && messages.length > 0) ? (
            <div className="rtc-error-strip" role="alert" data-testid="remote-thread-error">
              {error}
            </div>
          ) : null}

          {/* 2. Centered Thread Timeline (full-width scroll pane so scrollbar sits flush to edge) */}
          <div className="rtc-timeline-wrap">
            <div
              ref={transcriptRef}
              className="rtc-timeline"
              role="log"
              aria-live="polite"
              data-testid="remote-thread-transcript"
              onScroll={handleTimelineScroll}
            >
              <div className="rtc-timeline__inner">
                {loading && messages.length === 0 && !detail ? (
                  <div className="rtc-working-row" role="status">
                    <span className="rtc-working-dot" aria-hidden="true" />
                    <span>{t('agentsAiWorkingLabel')}</span>
                  </div>
                ) : isEmptyThread ? (
                  <div className="rtc-empty-hero" data-testid="remote-empty-hero">
                    <div className="rtc-empty-hero__eyebrow">
                      <Server size={13} aria-hidden="true" />
                      <span>
                        {host.name}
                        {project ? ` · ${project}` : ''}
                      </span>
                    </div>
                    <h1 className="rtc-empty-hero__title">{title}</h1>
                    <p className="rtc-empty-hero__sub">{t('agentsRemoteNoMessages')}</p>
                  </div>
                ) : null}

                {messages.map((msg) =>
                  msg.role === 'user' ? (
                    <div key={msg.id} className="rtc-user-row">
                      <div className="rtc-user-bubble" data-testid="remote-msg-user">
                        {msg.pictures && msg.pictures.length > 0 ? (
                          <RemoteMessagePictures
                            deviceId={host.deviceId}
                            pictures={msg.pictures}
                            onShown={keepTranscriptAtEnd}
                          />
                        ) : null}
                        {msg.text}
                      </div>
                      <div className="rtc-msg-meta rtc-msg-meta--user">
                        {msg.timestamp ? <span>{msg.timestamp}</span> : null}
                        {msg.text ? (
                          <RemoteCopyButton text={msg.text} label={t('bulkCopy')} />
                        ) : null}
                      </div>
                    </div>
                  ) : (
                    <article
                      key={msg.id}
                      className="rtc-assistant-row"
                      data-testid="remote-msg-assistant"
                    >
                      <AgentMarkdown text={msg.text} testId="remote-msg-markdown" />
                      <div className="rtc-msg-meta rtc-msg-meta--assistant">
                        {msg.text ? (
                          <RemoteCopyButton text={msg.text} label={t('aiChatCopy')} />
                        ) : null}
                        {msg.timestamp ? <span>{msg.timestamp}</span> : null}
                      </div>
                    </article>
                  ),
                )}

                {hasLiveTurn && detail ? (
                  <article
                    className="rtc-assistant-row rtc-live-turn"
                    data-testid="remote-live-turn"
                    data-streaming={isActive ? 'true' : 'false'}
                  >
                    {detail.thoughts || detail.plan.length > 0 || detail.tools.length > 0 ? (
                      <div className="rtc-worklog">
                        {detail.thoughts ? (
                          <ChatThinking thinking={detail.thoughts} streaming={isActive} />
                        ) : null}

                        {detail.plan.length > 0 ? (
                          <div
                            className="rtc-worklog-group"
                            data-testid="remote-plan-list"
                            aria-label={t('agentsUnifiedPlanProgressAria')}
                          >
                            {detail.plan.map((step, idx) => {
                              const done = step.status === 'completed';
                              const running = step.status === 'in_progress';
                              return (
                                <div key={`plan-${idx}`} className="rtc-worklog-row">
                                  <span
                                    className="rtc-worklog-row__icon"
                                    data-tone={done ? 'done' : running ? 'active' : 'default'}
                                    aria-hidden="true"
                                  >
                                    {done ? (
                                      <Check size={13} />
                                    ) : running ? (
                                      <Spinner size={11} />
                                    ) : (
                                      '·'
                                    )}
                                  </span>
                                  <span
                                    className={`rtc-worklog-row__label ${
                                      running
                                        ? 'rtc-worklog-row__label--active'
                                        : done
                                          ? 'rtc-worklog-row__label--done'
                                          : ''
                                    }`}
                                  >
                                    {step.content}
                                  </span>
                                </div>
                              );
                            })}
                          </div>
                        ) : null}

                        {detail.tools.length > 0 ? (
                          <div
                            className="rtc-worklog-group"
                            data-testid="remote-tools-list"
                            aria-label={t('aiChatWorklog')}
                          >
                            {detail.tools.map((tool, idx) => {
                              const toolKey = `${idx}:${tool.title}`;
                              const expanded = Boolean(expandedTools[toolKey]);
                              const { icon, tone } = workLogToolIcon(tool);
                              return (
                                <div key={`tool-${idx}`} className="rtc-worklog-entry">
                                  <button
                                    type="button"
                                    className="rtc-worklog-row"
                                    aria-expanded={expanded}
                                    onClick={() =>
                                      setExpandedTools((prev) => ({
                                        ...prev,
                                        [toolKey]: !prev[toolKey],
                                      }))
                                    }
                                  >
                                    <span
                                      className="rtc-worklog-row__icon"
                                      data-tone={tone}
                                      aria-hidden="true"
                                    >
                                      {icon}
                                    </span>
                                    <span className="rtc-worklog-row__label">{tool.title}</span>
                                    <span className="rtc-worklog-row__status">{tool.status}</span>
                                    <ChevronRight
                                      size={12}
                                      className="rtc-worklog-row__chev"
                                      aria-hidden="true"
                                    />
                                  </button>
                                  {expanded ? (
                                    <div
                                      className="rtc-worklog-detail"
                                      data-testid={`remote-tool-detail-${idx}`}
                                    >
                                      <div>{tool.title}</div>
                                      <div className="rtc-worklog-detail__meta">
                                        {tool.kind ? <span>{tool.kind}</span> : null}
                                        <span>{tool.status}</span>
                                      </div>
                                    </div>
                                  ) : null}
                                </div>
                              );
                            })}
                          </div>
                        ) : null}
                      </div>
                    ) : null}

                    {detail.partial ? (
                      <div className="rtc-prose">
                        <AgentMarkdown
                          text={detail.partial}
                          streaming={isActive}
                          testId="remote-msg-markdown"
                        />
                        {isActive ? <span className="chat-caret" aria-hidden="true" /> : null}
                      </div>
                    ) : null}

                    {isActive ? (
                      <div
                        className="rtc-working-row"
                        role="status"
                        data-testid="remote-working-indicator"
                      >
                        <span className="rtc-working-dot" aria-hidden="true" />
                        <span>{workingStatusText}</span>
                      </div>
                    ) : null}
                  </article>
                ) : null}

                {detail?.failure || summary?.failure ? (
                  <div className="rtc-error-strip" role="alert" data-testid="remote-thread-failure">
                    {detail?.failure || summary?.failure}
                  </div>
                ) : null}

                {pendingQuestion ? (
                  <section
                    className="rtc-approval"
                    data-testid="remote-approval-card"
                    data-has-invisible={approvalInvisibleSummary ? 'true' : undefined}
                  >
                    <div className="rtc-approval__head">
                      <span className="rtc-approval__icon" aria-hidden="true">
                        <ShieldAlert size={15} />
                      </span>
                      <div className="rtc-approval__title-wrap">
                        <span className="rtc-approval__eyebrow">{t('agentsRemoteStateAsking')}</span>
                        <strong className="rtc-approval__question">
                          {renderInvisibleText(pendingQuestion.text, 'rq-text')}
                        </strong>
                      </div>
                    </div>

                    {approvalInvisibleSummary ? (
                      <div
                        className={`invisible-char-banner invisible-char-banner--${approvalInvisibleSummary.hasBidi ? 'bidi' : 'zero-width'}`}
                        role="alert"
                        data-testid="remote-approval-invisible-warning"
                        data-severity={approvalInvisibleSummary.hasBidi ? 'bidi' : 'zero-width'}
                      >
                        <CircleAlert size={14} aria-hidden="true" />
                        <span>
                          {t(
                            approvalInvisibleSummary.hasBidi
                              ? 'agentsApprovalInvisibleBidiWarning'
                              : 'agentsApprovalInvisibleZeroWidthWarning',
                            {
                              count: approvalInvisibleSummary.total,
                              codes: approvalInvisibleCodes,
                            },
                          )}
                        </span>
                      </div>
                    ) : null}

                    {parsedQuestionDetails ? (
                      parsedQuestionDetails.kind === 'command' && parsedQuestionDetails.command ? (
                        <code className="rtc-approval__cmd" data-testid="remote-approval-command">
                          $ {renderInvisibleText(parsedQuestionDetails.command, 'rq-cmd')}
                        </code>
                      ) : parsedQuestionDetails.kind === 'structured' ? (
                        <div className="rtc-approval__structured" data-testid="remote-approval-details">
                          {parsedQuestionDetails.description ? (
                            <p
                              className="rtc-approval__reason"
                              data-testid="remote-approval-reason"
                            >
                              {renderInvisibleText(parsedQuestionDetails.description, 'rq-desc')}
                            </p>
                          ) : null}
                          {parsedQuestionDetails.command ? (
                            <code
                              className="rtc-approval__cmd"
                              data-testid="remote-approval-command"
                            >
                              $ {renderInvisibleText(parsedQuestionDetails.command, 'rq-cmd')}
                            </code>
                          ) : null}
                          {parsedQuestionDetails.path || parsedQuestionDetails.entries.length > 0 ? (
                            <dl className="rtc-approval__kv" data-testid="remote-approval-args">
                              {parsedQuestionDetails.path ? (
                                <div className="rtc-approval__kv-row">
                                  <dt className="rtc-approval__kv-key">{t('remoteApprovalPathKey')}</dt>
                                  <dd
                                    className="rtc-approval__kv-val"
                                    data-testid="remote-approval-path"
                                  >
                                    {renderInvisibleText(parsedQuestionDetails.path, 'rq-path')}
                                  </dd>
                                </div>
                              ) : null}
                              {parsedQuestionDetails.entries.map((entry) => (
                                <div key={entry.key} className="rtc-approval__kv-row">
                                  <dt className="rtc-approval__kv-key">{entry.key}</dt>
                                  <dd className="rtc-approval__kv-val">
                                    {renderInvisibleText(entry.value, `rq-arg-${entry.key}`)}
                                  </dd>
                                </div>
                              ))}
                            </dl>
                          ) : null}
                          {parsedQuestionDetails.prettyJson ? (
                            <details
                              className="rtc-approval__raw"
                              data-testid="remote-approval-raw-details"
                            >
                              <summary className="rtc-approval__raw-summary">
                                <ChevronRight
                                  size={12}
                                  className="rtc-approval__raw-chev"
                                  aria-hidden="true"
                                />
                                <span>{t('extQuestionDetailsAria')}</span>
                              </summary>
                              <pre className="rtc-approval__details">
                                {renderInvisibleText(parsedQuestionDetails.prettyJson, 'rq-json')}
                              </pre>
                            </details>
                          ) : null}
                        </div>
                      ) : (
                        <details
                          className="rtc-approval__raw"
                          data-testid="remote-approval-raw-details"
                        >
                          <summary className="rtc-approval__raw-summary">
                            <ChevronRight
                              size={12}
                              className="rtc-approval__raw-chev"
                              aria-hidden="true"
                            />
                            <span>{t('extQuestionDetailsAria')}</span>
                          </summary>
                          <pre className="rtc-approval__details">
                            {renderInvisibleText(
                              parsedQuestionDetails.prettyJson ?? parsedQuestionDetails.raw,
                              'rq-raw',
                            )}
                          </pre>
                        </details>
                      )
                    ) : null}

                    {pendingQuestion.plan ? (
                      <div className="rtc-prose">
                        <AgentMarkdown text={pendingQuestion.plan} testId="remote-msg-markdown" />
                      </div>
                    ) : null}

                    {questionDiffLines.length > 0 ? (
                      <div>
                        <div className="rtc-approval__diff-file">
                          {renderInvisibleText(pendingQuestion.file, 'rq-diff-file')}
                        </div>
                        <pre className="rtc-approval__diff-pre">
                          {questionDiffLines.slice(0, 40).map((line, i) => (
                            <div
                              key={i}
                              className="rtc-approval__diff-line"
                              data-diff-kind={line.kind}
                            >
                              {line.sign} {renderInvisibleText(line.text, `rq-diff-${i}`)}
                            </div>
                          ))}
                        </pre>
                      </div>
                    ) : null}

                    <div className="rtc-approval__actions">
                      {pendingQuestion.options.map((opt, idx) => {
                        const isPrimary = idx === 0;
                        const isDestructive = !isPrimary && isDestructiveApprovalOption(opt);
                        const btnClass = isPrimary
                          ? 'rtc-approval__btn rtc-approval__btn--primary'
                          : isDestructive
                            ? 'rtc-approval__btn rtc-approval__btn--danger'
                            : 'rtc-approval__btn rtc-approval__btn--secondary';
                        return (
                          <Button
                            key={opt}
                            type="button"
                            variant={isPrimary ? 'primary' : 'secondary'}
                            size="sm"
                            className={btnClass}
                            disabled={busy || isOffline}
                            title={isOffline ? offlineActionHint : undefined}
                            data-destructive={isDestructive ? 'true' : undefined}
                            data-testid={`remote-answer-btn-${idx}`}
                            onClick={() => void handleAnswer(opt)}
                          >
                            <span>{opt}</span>
                            {idx < 3 ? <Kbd>{String(idx + 1)}</Kbd> : null}
                          </Button>
                        );
                      })}
                    </div>
                  </section>
                ) : null}
              </div>
            </div>

            {showScrollBottom ? (
              <button
                type="button"
                className="rtc-scroll-bottom"
                aria-label={t('agentsScrollToBottom')}
                title={t('agentsScrollToBottom')}
                data-testid="remote-scroll-bottom-btn"
                onClick={scrollToBottom}
              >
                <ArrowDown size={15} aria-hidden="true" />
              </button>
            ) : null}
          </div>

          {/* 3. T3 Code Floating Composer + Quiet BranchToolbar Context Strip */}
          <div className="rtc-composer-dock">
            <div className="rtc-composer-shell">
              {detail && detail.waiting.length > 0 ? (
                <div className="rtc-queued-banner" data-testid="remote-queued-strip">
                  <div className="rtc-queued-banner__head">
                    <span>
                      {t('agentsRemoteQueuedTitle', {
                        device: host.name,
                        count: detail.waiting.length,
                      })}
                    </span>
                    {detail.held ? (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy || isOffline}
                        title={isOffline ? offlineActionHint : undefined}
                        data-testid="remote-resume-queue-btn"
                        icon={<Play size={12} />}
                        onClick={() => void handleResumeQueue()}
                      >
                        {t('agentsRemoteResumeQueueBtn')}
                      </Button>
                    ) : null}
                  </div>
                  {detail.held ? (
                    <div className="rtc-queued-banner__hint">{t('agentsRemoteQueueHeldHint')}</div>
                  ) : null}
                  <ul className="rtc-queued-banner__list">
                    {detail.waiting.map((item, idx) => (
                      <li key={`q-${idx}`}>{item}</li>
                    ))}
                  </ul>
                </div>
              ) : null}

              {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- the form is a drop target for files, a pointer gesture; the attach button is the keyboard path */}
              <form
                className="rtc-composer-form"
                data-testid="remote-thread-composer"
                onSubmit={(e) => void handleSend(isActive ? 'queue' : '', e)}
                onDragEnter={(e) => {
                  if (canAttachPictures && Array.from(e.dataTransfer.types).includes('Files')) {
                    setDragOver(true);
                  }
                }}
                onDragLeave={(e) => {
                  if (e.currentTarget === e.target) {
                    setDragOver(false);
                  }
                }}
                onDragOver={(e) => {
                  if (canAttachPictures && Array.from(e.dataTransfer.types).includes('Files')) {
                    e.preventDefault();
                    if (!dragOver) setDragOver(true);
                  }
                }}
                onDrop={handleComposerDrop}
              >
                <div
                  className="rtc-composer-card"
                  data-drag-over={dragOver ? 'true' : undefined}
                  data-offline={isOffline ? 'true' : undefined}
                >
                  <ComposerPictureStrip
                    pictures={pictures}
                    disabled={busy || isOffline}
                    onRemove={removePicture}
                  />
                  {pictureError ? (
                    <div
                      className="remote-composer-picture-error"
                      role="alert"
                      data-testid="remote-picture-error"
                    >
                      {pictureError}
                    </div>
                  ) : null}

                  <textarea
                    ref={composerInputRef}
                    className="rtc-composer__input"
                    rows={1}
                    disabled={isOffline}
                    placeholder={
                      isOffline
                        ? `${host.name} · ${t('agentsDeviceOffline')}`
                        : t('agentsRemoteComposerPlaceholder', { device: host.name })
                    }
                    aria-label={
                      isOffline
                        ? `${host.name} · ${t('agentsDeviceOffline')}`
                        : t('agentsRemoteComposerPlaceholder', { device: host.name })
                    }
                    data-testid="remote-composer-input"
                    value={draft}
                    onChange={(e) => setDraft(e.target.value)}
                    onPaste={handleComposerPaste}
                    onKeyDown={(e) => {
                      // Enter that confirms an IME candidate is not a send.
                      if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                      if (enterSends(e)) {
                        e.preventDefault();
                        if (canSend) {
                          void handleSend(isActive ? 'queue' : '');
                        }
                      }
                    }}
                  />

                  <div className="rtc-composer__footer">
                    <div className="rtc-composer__left">
                      {!host.viaDeviceId ? (
                        <>
                          <input
                            ref={pictureInputRef}
                            type="file"
                            accept={REMOTE_PICTURE_ACCEPT}
                            multiple
                            hidden
                            tabIndex={-1}
                            aria-hidden="true"
                            data-testid="remote-attach-input"
                            onChange={(e) => {
                              const files = Array.from(e.target.files ?? []);
                              e.target.value = '';
                              attachPictures(files);
                            }}
                          />
                          <button
                            type="button"
                            className="rtc-attach-icon"
                            disabled={busy || isOffline}
                            aria-label={t('agentsRemoteAttachPictures')}
                            title={
                              isOffline
                                ? offlineActionHint
                                : t('agentsRemoteAttachPicturesHint', {
                                    limit: REMOTE_PICTURE_MAX_BYTES / (1024 * 1024),
                                  })
                            }
                            data-testid="remote-attach-btn"
                            onClick={() => pictureInputRef.current?.click()}
                          >
                            <ImagePlus size={15} aria-hidden="true" />
                          </button>
                        </>
                      ) : null}

                      <span className="rtc-meta-pill" data-testid="remote-composer-meta">
                        <Server size={12} aria-hidden="true" />
                        <span>{summary?.partnerName || host.name}</span>
                      </span>

                      {detail && detail.options.length > 0 ? (
                        <div className="rtc-options-inline" data-testid="remote-options-bar">
                          {detail.options.map((opt) => (
                            <label key={opt.id} className="rtc-option-control">
                              {opt.boolean ? (
                                <>
                                  <input
                                    type="checkbox"
                                    checked={opt.current === 'true'}
                                    disabled={busy || isOffline}
                                    data-testid={`remote-option-${opt.id}`}
                                    onChange={(e) =>
                                      void handleOptionChange(
                                        opt.id,
                                        opt.name,
                                        e.target.checked ? 'true' : 'false',
                                      )
                                    }
                                  />
                                  <span className="rtc-option-control__label">{opt.name}</span>
                                </>
                              ) : (
                                <select
                                  className="rtc-option-select"
                                  aria-label={opt.name}
                                  value={opt.current}
                                  disabled={busy || isOffline}
                                  data-testid={`remote-option-${opt.id}`}
                                  onChange={(e) =>
                                    void handleOptionChange(opt.id, opt.name, e.target.value)
                                  }
                                >
                                  {opt.choices.map((ch) => (
                                    <option key={ch.value} value={ch.value}>
                                      {ch.name}
                                    </option>
                                  ))}
                                </select>
                              )}
                            </label>
                          ))}
                        </div>
                      ) : null}
                    </div>

                    <div className="rtc-composer__right">
                      {isActive ? (
                        <>
                          <button
                            type="button"
                            className="rtc-action-pill"
                            disabled={!canSend}
                            data-testid="remote-queue-btn"
                            title={isOffline ? offlineActionHint : t('agentsRemoteQueueBtn')}
                            aria-label={t('agentsRemoteQueueBtn')}
                            onClick={() => void handleSend('queue')}
                          >
                            <ListPlus size={13} aria-hidden="true" />
                            <span className="rtc-action-pill__label">
                              {t('agentsRemoteQueueBtn')}
                            </span>
                          </button>
                          <button
                            type="button"
                            className="rtc-action-pill rtc-action-pill--steer"
                            disabled={!canSend}
                            data-testid="remote-steer-btn"
                            title={isOffline ? offlineActionHint : t('agentsRemoteSteerBtn')}
                            aria-label={t('agentsRemoteSteerBtn')}
                            onClick={() => void handleSend('steer')}
                          >
                            <CornerUpRight size={13} aria-hidden="true" />
                            <span className="rtc-action-pill__label">
                              {t('agentsRemoteSteerBtn')}
                            </span>
                          </button>
                          <button
                            type="button"
                            className="rtc-circle-btn rtc-circle-btn--stop"
                            disabled={busy || isOffline}
                            data-testid="remote-stop-btn"
                            aria-label={t('agentsRemoteStopBtn')}
                            title={isOffline ? offlineActionHint : t('agentsRemoteStopBtn')}
                            onClick={() => void handleStop()}
                          >
                            <svg
                              width="12"
                              height="12"
                              viewBox="0 0 12 12"
                              fill="currentColor"
                              aria-hidden="true"
                            >
                              <rect x="2" y="2" width="8" height="8" rx="1.5" />
                            </svg>
                          </button>
                        </>
                      ) : (
                        <button
                          type="submit"
                          className="rtc-circle-btn rtc-circle-btn--send"
                          disabled={!canSend}
                          data-testid="remote-send-btn"
                          aria-label={t('agentsSend')}
                          title={isOffline ? offlineActionHint : t('agentsSend')}
                        >
                          {busy ? (
                            <Spinner size={13} />
                          ) : (
                            <ArrowUp size={15} strokeWidth={2.2} aria-hidden="true" />
                          )}
                        </button>
                      )}
                    </div>
                  </div>
                </div>
              </form>

              {/* Quiet BranchToolbar-style Context Strip directly below composer */}
              <div className="rtc-context-strip" data-testid="remote-context-strip">
                <div className="rtc-context-strip__left">
                  <span className="rtc-context-strip__item">
                    <Server size={12} aria-hidden="true" />
                    <span>{host.name}</span>
                  </span>
                  {worktree || project ? (
                    <span
                      className="rtc-context-strip__item rtc-context-strip__path"
                      title={worktree || project}
                    >
                      <FolderGit2 size={12} aria-hidden="true" />
                      <span>{worktree || project}</span>
                    </span>
                  ) : null}
                  {branch ? (
                    <span
                      className="rtc-context-strip__branch"
                      data-testid="remote-thread-branch"
                      title={branch}
                    >
                      <GitBranch size={12} aria-hidden="true" />
                      <span>{branch}</span>
                    </span>
                  ) : null}
                </div>
                <div className="rtc-context-strip__right">
                  <span
                    className="rtc-conn-dot"
                    data-state={connectionDotState}
                    aria-hidden="true"
                  />
                  <span>{syncStatusText}</span>
                </div>
              </div>
            </div>
          </div>

          {/* 4b. Refined Remote Terminal Dock (ThreadTerminalDrawer style) */}
          {terminalOpen && canUseTerminal ? (
            <RemoteTerminalDock
              key={`${host.deviceId}:${project}:${worktree}`}
              host={host}
              project={project}
              worktree={worktree}
              compact={compact}
              onCloseDock={() => setTerminalOpen(false)}
              onNotify={onNotify}
            />
          ) : null}
        </div>

        {/* 4a. Refined Changes Panel (T3 Code DiffPanel style) */}
        {changesOpen && project ? (
          <aside className="rtc-changes-panel" data-testid="remote-changes-panel">
            <div className="rtc-changes-panel__head">
              <div className="rtc-changes-panel__title">
                <FileDiff size={14} aria-hidden="true" />
                <span>{t('agentsRemoteChangesTitle', { device: host.name })}</span>
                {changes.length > 0 ? (
                  <span className="rtc-panel-btn__badge">{changes.length}</span>
                ) : null}
              </div>
              <div className="rtc-changes-panel__actions">
                {totalAdditions > 0 || totalDeletions > 0 ? (
                  <span className="rtc-changes-panel__totals">
                    {totalAdditions > 0 ? (
                      <span className="rtc-stat-add">+{totalAdditions}</span>
                    ) : null}
                    {totalDeletions > 0 ? (
                      <span className="rtc-stat-del">-{totalDeletions}</span>
                    ) : null}
                  </span>
                ) : null}
                <button
                  type="button"
                  className="rtc-panel-btn rtc-panel-btn--icon"
                  aria-label={t('agentsRemoteRefresh')}
                  title={t('agentsRemoteRefresh')}
                  onClick={() => void loadRemoteChanges()}
                >
                  <RefreshCw
                    size={12}
                    className={changesLoading ? 'rtc-spin' : undefined}
                    aria-hidden="true"
                  />
                </button>
                <button
                  type="button"
                  className="rtc-panel-btn rtc-panel-btn--icon"
                  aria-label={t('agentsUnifiedDiffClose')}
                  title={t('agentsUnifiedDiffClose')}
                  data-testid="remote-changes-close-btn"
                  onClick={() => setChangesOpen(false)}
                >
                  <X size={13} aria-hidden="true" />
                </button>
              </div>
            </div>

            <div className="rtc-changes-panel__body">
              {changesError ? (
                <div className="rtc-error-strip" role="alert">
                  {changesError}
                </div>
              ) : changes.length === 0 ? (
                <p className="rtc-changes-empty">{t('agentsRemoteChangesEmpty', { device: host.name })}</p>
              ) : (
                <ul className="rtc-changes-list">
                  {changes.map((item, idx) => {
                    const { dir, base } = splitFilePath(item.path);
                    const { code, kind } = normalizeChangeKind(item.change);
                    const expanded = Boolean(expandedChanges[item.path]);
                    return (
                      <li key={item.path} className="rtc-change-item">
                        <button
                          type="button"
                          className="rtc-change-row"
                          aria-expanded={expanded}
                          data-testid={`remote-change-toggle-${idx}`}
                          onClick={() =>
                            setExpandedChanges((prev) => ({
                              ...prev,
                              [item.path]: !prev[item.path],
                            }))
                          }
                        >
                          <ChevronRight
                            size={12}
                            className="rtc-change-row__chev"
                            aria-hidden="true"
                          />
                          <span className="rtc-change-row__kind" data-change={kind}>
                            {code}
                          </span>
                          <span className="rtc-change-row__name-wrap">
                            <span className="rtc-change-row__base">{base}</span>
                            {dir ? <span className="rtc-change-row__dir">{dir}</span> : null}
                          </span>
                          <span className="rtc-change-row__stats">
                            {item.binary ? (
                              <span>{t('remoteChangeBinaryShort')}</span>
                            ) : (
                              <>
                                {item.additions > 0 ? (
                                  <span className="rtc-stat-add">+{item.additions}</span>
                                ) : null}
                                {item.deletions > 0 ? (
                                  <span className="rtc-stat-del">-{item.deletions}</span>
                                ) : null}
                              </>
                            )}
                          </span>
                        </button>
                        {expanded ? (
                          (() => {
                            const diffLines = extractRemoteChangeDiffLines(item);
                            const totalDelta = item.additions + item.deletions;
                            const addPct =
                              totalDelta > 0 ? Math.round((item.additions / totalDelta) * 100) : 0;
                            const delPct = totalDelta > 0 ? 100 - addPct : 0;
                            return (
                              <div
                                className="rtc-change-detail"
                                data-testid={`remote-change-detail-${idx}`}
                              >
                                <div className="rtc-change-detail__path">
                                  {item.oldPath ? `${item.oldPath} → ${item.path}` : item.path}
                                </div>
                                <div className="rtc-change-detail__meta">
                                  <span className="rtc-change-detail__status" data-change={kind}>
                                    {item.change}
                                  </span>
                                  {item.binary ? (
                                    <span className="rtc-change-detail__binary">{t('remoteChangeBinary')}</span>
                                  ) : (
                                    <span className="rtc-change-detail__counts">
                                      <span className="rtc-stat-add">+{item.additions}</span>
                                      <span className="rtc-stat-del">-{item.deletions}</span>
                                      {totalDelta > 0 ? (
                                        <span
                                          className="rtc-change-bar"
                                          aria-hidden="true"
                                          title={`+${item.additions} / -${item.deletions}`}
                                        >
                                          {addPct > 0 ? (
                                            <span
                                              className="rtc-change-bar__add"
                                              style={{ width: `${addPct}%` }}
                                            />
                                          ) : null}
                                          {delPct > 0 ? (
                                            <span
                                              className="rtc-change-bar__del"
                                              style={{ width: `${delPct}%` }}
                                            />
                                          ) : null}
                                        </span>
                                      ) : null}
                                    </span>
                                  )}
                                </div>
                                {(branch || worktree) ? (
                                  <div className="rtc-change-detail__context">
                                    {branch ? (
                                      <span className="rtc-change-detail__chip">
                                        <GitBranch size={11} aria-hidden="true" />
                                        <span>{branch}</span>
                                      </span>
                                    ) : null}
                                    {worktree ? (
                                      <span className="rtc-change-detail__chip" title={worktree}>
                                        <FolderGit2 size={11} aria-hidden="true" />
                                        <span>{worktree}</span>
                                      </span>
                                    ) : null}
                                  </div>
                                ) : null}
                                {diffLines.length > 0 ? (
                                  <pre
                                    className="rtc-change-diff"
                                    data-testid={`remote-change-diff-${idx}`}
                                  >
                                    {diffLines.slice(0, 120).map((line, lineIdx) => (
                                      <div
                                        key={lineIdx}
                                        className="rtc-change-diff__line"
                                        data-diff-kind={line.kind}
                                      >
                                        <span className="rtc-change-diff__sign" aria-hidden="true">
                                          {line.sign}
                                        </span>
                                        <span className="rtc-change-diff__text">
                                          {renderInvisibleText(line.text, `rcd-${idx}-${lineIdx}`)}
                                        </span>
                                      </div>
                                    ))}
                                  </pre>
                                ) : (
                                  <div
                                    className="rtc-change-detail__note"
                                    data-testid={`remote-change-summary-only-${idx}`}
                                  >
                                    <span>
                                      {item.binary
                                        ? `${host.name} · ${t('remoteChangeBinary')}`
                                        : `${host.name} · ${project}`}
                                    </span>
                                    {canUseTerminal && !isOffline && !terminalOpen ? (
                                      <button
                                        type="button"
                                        className="rtc-change-detail__term-btn"
                                        onClick={() => setTerminalOpen(true)}
                                      >
                                        <Terminal size={11} aria-hidden="true" />
                                        <span>{t('agentsUnifiedToggleTerminal')}</span>
                                      </button>
                                    ) : null}
                                  </div>
                                )}
                              </div>
                            );
                          })()
                        ) : null}
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          </aside>
        ) : null}
      </div>
    </div>
  );
}

export interface RemoteNewThreadComposerProps {
  host: RemoteHostStateDto;
  initialProject?: string;
  onCancel: () => void;
  onOpenMobileThreads?: () => void;
  onStarted: (deviceId: string, path: string, project?: string, branch?: string) => void;
  onFocusHandoff?: (
    deviceId: string,
    path: string,
    focus: { selectionStart: number; selectionEnd: number },
  ) => void;
  onNotify: (message: string, tone: 'success' | 'danger' | 'neutral') => void;
}

export function RemoteNewThreadComposer({
  host,
  initialProject = '',
  onCancel,
  onOpenMobileThreads,
  onStarted,
  onFocusHandoff,
  onNotify,
}: RemoteNewThreadComposerProps) {
  const { t } = useI18n();
  const hostWithCache = host as RemoteHostWithCache;
  const isOffline = !host.online;
  const lastSyncedLabel = formatSyncTimestamp(hostWithCache.lastSyncedAt ?? host.lastSeen);
  const [project, setProject] = useState(initialProject);
  const [partner, setPartner] = useState(() => {
    if (initialProject) {
      const acpPartner = host.agents.find((a) => a.id.startsWith('acp:'));
      if (acpPartner) return acpPartner.id;
    }
    return host.agents[0]?.id ?? '';
  });
  const [envMode, setEnvMode] = useState<'local' | 'worktree'>('local');
  const [branches, setBranches] = useState<RemoteBranchDto[]>([]);
  const [baseBranch, setBaseBranch] = useState('');
  // One for each project it is opened for; a choice of another one inside keeps the text.
  const startPlace: PromptPlace = {
    of: 'remoteStart',
    deviceId: host.deviceId,
    project: initialProject,
  };
  const {
    text: prompt,
    isOnItsWay: starting,
    setText: setPrompt,
  } = usePromptDraft(startPlace, host.name);
  const [error, setError] = useState<string | null>(null);
  const formRef = useRef<HTMLFormElement | null>(null);
  const promptInputRef = useRef<HTMLTextAreaElement | null>(null);

  useEffect(() => {
    setProject(initialProject);
  }, [initialProject]);

  useEffect(() => {
    if (!project || envMode !== 'worktree' || isOffline) {
      setBranches([]);
      setBaseBranch('');
      return;
    }
    let active = true;
    void acpRemoteProjectBranches(host.deviceId, project)
      .then((res) => {
        if (!active) return;
        if (res.ok) {
          setBranches(res.branches);
          const def = res.branches.find((b) => b.isDefault) ?? res.branches.find((b) => b.current);
          if (def) setBaseBranch(def.name);
        }
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [host.deviceId, project, envMode, isOffline]);

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = prompt.trim();
    if (!trimmed || starting || isPromptOnItsWay(startPlace) || isOffline) return;
    const sent = prompt;
    setPromptOnItsWay(startPlace, true);
    const settle = holdQuitFor();
    setError(null);
    try {
      const res = await acpRemoteThreadStart({
        deviceId: host.deviceId,
        text: trimmed,
        // (Another choice makes another thread, in the same words too.)
        id: messageIdFor(startPlace, trimmed, [], [project, partner, envMode, baseBranch].join('\n')),
        ...(project ? { project } : {}),
        ...(partner ? { partner } : {}),
        ...(project && envMode === 'worktree' ? { createWorktree: true } : {}),
        ...(project && envMode === 'worktree' && baseBranch ? { branch: baseBranch } : {}),
      });
      if (!res.ok || !res.path) {
        throw new Error(res.message || 'Failed to start remote thread');
      }
      // The new thread has the text now; what was typed since follows it there, along with focus.
      const inputEl = promptInputRef.current;
      const activeEl = document.activeElement;
      const hadInputFocus = Boolean(inputEl && activeEl === inputEl);
      const hadFormFocus = Boolean(
        formRef.current && activeEl && formRef.current.contains(activeEl),
      );
      const wantsFocus = hadInputFocus || (hadFormFocus && fieldFocusWanted());
      const currentText = inputEl ? inputEl.value : getPromptDraft(startPlace).text;
      const remainingText = textAfterSend(currentText, sent);
      const stripped = Math.max(0, currentText.length - remainingText.length);
      const focusHandoff = wantsFocus
        ? (() => {
            const rawStart =
              hadInputFocus && inputEl && typeof inputEl.selectionStart === 'number'
                ? inputEl.selectionStart - stripped
                : remainingText.length;
            const rawEnd =
              hadInputFocus && inputEl && typeof inputEl.selectionEnd === 'number'
                ? inputEl.selectionEnd - stripped
                : rawStart;
            const selectionStart = Math.max(0, Math.min(remainingText.length, rawStart));
            const selectionEnd = Math.max(selectionStart, Math.min(remainingText.length, rawEnd));
            return { selectionStart, selectionEnd };
          })()
        : undefined;
      messageTaken(startPlace);
      setPrompt((current) => textAfterSend(current, sent));
      movePromptDraft(
        startPlace,
        { of: 'remoteThread', deviceId: host.deviceId, path: res.path },
        // (As the thread is called until it is read: by its file.)
        res.path.split('/').pop()?.replace(/\.md$/i, '') || res.path,
      );
      if (focusHandoff) {
        onFocusHandoff?.(host.deviceId, res.path, focusHandoff);
      }
      onStarted(host.deviceId, res.path, project || undefined, res.branch);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      onNotify(msg, 'danger');
    } finally {
      setPromptOnItsWay(startPlace, false);
      settle();
    }
  };

  const selectedProjectObj = host.projects.find((p) => p.id === project);
  const handleNewHeaderBack = onOpenMobileThreads ?? onCancel;
  const newHeaderBackLabel = onOpenMobileThreads
    ? t('agentsMobileThreadsTitle')
    : t('agentsRemoteCancelBtn');

  return (
    <form
      ref={formRef}
      className="rtc-new-canvas"
      data-testid="remote-new-thread-composer"
      data-offline={isOffline ? 'true' : undefined}
      onSubmit={(e) => void handleSubmit(e)}
    >
      <header className="rtc-header">
        <div className="rtc-header__left">
          <button
            type="button"
            className="rtc-header__back"
            aria-label={newHeaderBackLabel}
            title={newHeaderBackLabel}
            data-testid="remote-new-back-btn"
            onClick={handleNewHeaderBack}
          >
            {onOpenMobileThreads ? (
              <ChevronLeft size={16} aria-hidden="true" />
            ) : (
              <ArrowLeft size={14} aria-hidden="true" />
            )}
          </button>
          <span
            className="rtc-conn-dot"
            data-state={host.online ? 'online' : 'offline'}
            aria-hidden="true"
          />
          <nav className="rtc-breadcrumb" aria-label={t('agentsUnifiedBreadcrumbAria')}>
            <span className="rtc-breadcrumb__host">{host.name}</span>
            {project ? (
              <>
                <span className="rtc-breadcrumb__dot" aria-hidden="true">
                  ·
                </span>
                <span className="rtc-breadcrumb__project">
                  {selectedProjectObj?.name || project}
                </span>
              </>
            ) : null}
          </nav>
        </div>
        <div className="rtc-header__controls">
          <Button type="button" variant="ghost" size="sm" icon={<X size={13} />} onClick={onCancel}>
            {t('agentsRemoteCancelBtn')}
          </Button>
        </div>
      </header>

      <div className="rtc-new-stage">
        <div className="rtc-new-hero">
          <div className="rtc-new-hero__heading">
            <h1 className="rtc-new-hero__title" data-testid="remote-new-hero-title">
              {t('agentsRemoteStartTitle', { device: host.name })}
            </h1>
            <div className="rtc-new-hero__sub">
              <Server size={13} aria-hidden="true" />
              <span>{selectedProjectObj?.path || host.host || host.name}</span>
            </div>
          </div>

          {isOffline ? (
            <div
              className="rtc-offline-notice"
              role="status"
              data-testid="remote-offline-notice"
            >
              <CloudOff size={14} aria-hidden="true" />
              <div className="rtc-offline-notice__body">
                <span className="rtc-offline-notice__title">
                  {host.name} · {t('agentsDeviceOffline')}
                  {lastSyncedLabel
                    ? ` · ${t('agentsPublishedLastSeen', { time: lastSyncedLabel })}`
                    : ''}
                </span>
                <span className="rtc-offline-notice__desc">{t('acpPublishStateOffline')}</span>
              </div>
            </div>
          ) : null}

          {error ? (
            <div className="rtc-error-strip" role="alert">
              {error}
            </div>
          ) : null}

          <div className="rtc-composer-shell">
            <div className="rtc-composer-card" data-offline={isOffline ? 'true' : undefined}>
              <textarea
                ref={promptInputRef}
                className="rtc-composer__input"
                disabled={isOffline}
                placeholder={
                  isOffline
                    ? `${host.name} · ${t('agentsDeviceOffline')}`
                    : t('agentsRemotePromptPlaceholder', { device: host.name })
                }
                aria-label={
                  isOffline
                    ? `${host.name} · ${t('agentsDeviceOffline')}`
                    : t('agentsRemotePromptPlaceholder', { device: host.name })
                }
                data-testid="remote-new-prompt-input"
                rows={4}
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                onKeyDown={(e) => {
                  if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                  if (enterSends(e)) {
                    e.preventDefault();
                    if (prompt.trim() && !starting && !isOffline) {
                      void handleSubmit(e as unknown as FormEvent);
                    }
                  }
                }}
              />

              <div className="rtc-composer__footer">
                <div className="rtc-new-selects">
                  <label className="rtc-new-select-wrap">
                    <FolderGit2 size={13} aria-hidden="true" />
                    <select
                      className="rtc-new-select"
                      aria-label={t('agentsRemoteScopeLabel')}
                      data-testid="remote-new-project-select"
                      disabled={isOffline}
                      value={project}
                      onChange={(e) => {
                        const nextProj = e.target.value;
                        setProject(nextProj);
                        if (nextProj && !partner.startsWith('acp:')) {
                          const acpPartner = host.agents.find((a) => a.id.startsWith('acp:'));
                          if (acpPartner) setPartner(acpPartner.id);
                        }
                      }}
                    >
                      <option value="">{t('agentsUnifiedSectionNotes')}</option>
                      {host.projects.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name}
                        </option>
                      ))}
                    </select>
                  </label>

                  {host.agents.length > 0 ? (
                    <label className="rtc-new-select-wrap">
                      <select
                        className="rtc-new-select"
                        aria-label={t('agentsRemotePartnerLabel')}
                        data-testid="remote-new-partner-select"
                        disabled={isOffline}
                        value={partner}
                        onChange={(e) => setPartner(e.target.value)}
                      >
                        {host.agents.map((a) => (
                          <option key={a.id || '__assistant'} value={a.id}>
                            {a.name}
                          </option>
                        ))}
                      </select>
                    </label>
                  ) : null}
                </div>

                <div className="rtc-composer__right">
                  <Button
                    type="submit"
                    variant="primary"
                    size="sm"
                    loading={starting}
                    disabled={!prompt.trim() || isOffline}
                    data-testid="remote-new-start-btn"
                    icon={<ArrowUp size={13} />}
                  >
                    {starting
                      ? t('agentsRemoteStarting', { device: host.name })
                      : t('agentsRemoteStartBtn', { device: host.name })}
                  </Button>
                </div>
              </div>
            </div>

            {project ? (
              <div className="rtc-new-branch-strip">
                <div className="rtc-new-branch-strip__group">
                  <SegmentedControl<'local' | 'worktree'>
                    ariaLabel={t('agentsRemoteEnvLabel')}
                    testIdPrefix="remote-new-env"
                    value={envMode}
                    onChange={setEnvMode}
                    options={[
                      { value: 'local', label: t('agentsRemoteEnvLocal') },
                      { value: 'worktree', label: t('agentsRemoteEnvWorktree') },
                    ]}
                  />
                </div>

                {envMode === 'worktree' && branches.length > 0 ? (
                  <label className="rtc-new-select-wrap">
                    <GitBranch size={13} aria-hidden="true" />
                    <select
                      className="rtc-new-select"
                      aria-label={t('agentsRemoteBaseBranchLabel')}
                      data-testid="remote-new-branch-select"
                      value={baseBranch}
                      onChange={(e) => setBaseBranch(e.target.value)}
                    >
                      {branches.map((b) => (
                        <option key={b.name} value={b.name}>
                          {b.name}
                        </option>
                      ))}
                    </select>
                  </label>
                ) : null}
              </div>
            ) : null}
          </div>
        </div>
      </div>
    </form>
  );
}
