import {
  Check,
  GitBranch,
  ImagePlus,
  Maximize2,
  Minimize2,
  Play,
  RefreshCw,
  RotateCcw,
  Send,
  Square,
  Terminal,
  X,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ClipboardEvent as ReactClipboardEvent,
  type CSSProperties,
  type DragEvent as ReactDragEvent,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { Badge, BrulionIcon, Button, Chip, SegmentedControl, Spinner } from '@/components';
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
  type RemoteThreadSummaryDto,
} from '@/rpc';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { CodeBlockView } from '@/shell/OfmBlocks';
import {
  computeTerminalGrid,
  openSafeTerminalUrl,
  PASTE_WAIT_MS,
  renderTerminalRowContent,
  useTerminalInputQueue,
  type TerminalInputPayload,
} from '@/views/m10a/code/terminalShared';
import { ChatThinking, computeSimpleDiff } from './ChatRichCards';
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
  type ComposerPicture,
} from './remotePictures';

function RemoteMarkdownBody({ text }: { text: string }) {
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
  if (parts.length === 0) {
    return <div className="acp-msg-body">{text}</div>;
  }

  return (
    <div className="acp-msg-body" data-testid="remote-msg-markdown">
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
        const lines = part.content.split('\n');
        return (
          <div key={`txt-${pIdx}`} className="acp-msg-md-lines">
            {lines.map((line, lIdx) => {
              const trimmed = line.trim();
              if (!trimmed) return <div key={lIdx} style={{ height: 6 }} />;
              const headingMatch = /^(#{1,4})\s+(.+)$/.exec(trimmed);
              if (headingMatch) {
                return (
                  <div
                    key={lIdx}
                    style={{
                      fontWeight: 600,
                      fontSize: headingMatch[1]!.length <= 2 ? 15 : 14,
                      marginTop: 6,
                    }}
                  >
                    <InlineMarkdown text={headingMatch[2]!} />
                  </div>
                );
              }
              const listMatch = /^[-*+]\s+(.+)$/.exec(trimmed);
              if (listMatch) {
                return (
                  <div key={lIdx} style={{ paddingLeft: 14 }}>
                    {'• '}
                    <InlineMarkdown text={listMatch[1]!} />
                  </div>
                );
              }
              return (
                <div key={lIdx}>
                  <InlineMarkdown text={line} />
                </div>
              );
            })}
          </div>
        );
      })}
    </div>
  );
}

export interface RemoteThreadCanvasProps {
  host: RemoteHostStateDto;
  path: string;
  initialSummary?: RemoteThreadSummaryDto | null;
  compact?: boolean;
  onBack: () => void;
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
}: RemoteTerminalDockProps) {
  const { t } = useI18n();
  const [termState, setTermState] = useState<DockTerminalState>('starting');
  const [snapshot, setSnapshot] = useState<RemoteTerminalSnapshotDto | null>(null);
  const [exitCode, setExitCode] = useState<number | null>(null);
  const [reconnectAttempt, setReconnectAttempt] = useState(0);
  const [errorText, setErrorText] = useState<string | undefined>(undefined);
  const [errorCode, setErrorCode] = useState<string | undefined>(undefined);
  const [maximized, setMaximized] = useState(false);
  const [commandDraft, setCommandDraft] = useState('');

  const sessionIdRef = useRef<string | null>(null);
  const openGenRef = useRef(0);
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
    openGenRef.current += 1;
    const sid = sessionIdRef.current;
    sessionIdRef.current = null;
    lastSizeRef.current = null;
    if (sid) {
      dropRemoteInput(sid);
      void acpRemoteTerminalClose(sid).catch(() => {});
    }
  }, [dropRemoteInput]);

  const openSession = useCallback(async () => {
    closeCurrentSession();
    const gen = openGenRef.current;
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
      if (!mountedRef.current || openGenRef.current !== gen) {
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
      if (!mountedRef.current || openGenRef.current !== gen) return;
      const msg = err instanceof Error ? err.message : String(err);
      const colonIdx = msg.indexOf(':');
      const inferredCode = colonIdx > 0 && colonIdx <= 24 ? msg.slice(0, colonIdx).trim() : undefined;
      setTermState('failed');
      setErrorText(msg);
      setErrorCode(inferredCode);
    }
  }, [closeCurrentSession, compact, fontSize, host.deviceId, host.name, project, worktree]);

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
      setCommandDraft(cmd);
    }
  };

  const handleOpenLink = (link: PtyLinkDto) => {
    if (link.kind === 'url') {
      openSafeTerminalUrl(link.target);
    }
  };

  const dotState =
    termState === 'running'
      ? 'running'
      : termState === 'reconnecting' || termState === 'starting'
        ? 'bell'
        : termState === 'failed' || termState === 'disconnected'
          ? 'failed'
          : 'idle';

  const showExitRow =
    termState === 'stopped' ||
    termState === 'exited' ||
    termState === 'disconnected' ||
    termState === 'failed' ||
    termState === 'closed';

  return (
    <section
      className="remote-terminal-dock"
      data-maximized={maximized ? 'true' : undefined}
      data-testid="remote-terminal-dock"
      aria-label={t('agentsRemoteTerminalScreenAria', { device: host.name, project })}
    >
      <div className="remote-terminal-dock__head">
        <div className="remote-terminal-dock__title">
          <span className="cide-term__tab-dot" data-state={dotState} aria-hidden="true" />
          <Terminal size={13} aria-hidden="true" />
          <span className="remote-terminal-dock__title-text">
            {t('agentsRemoteTerminalTitle', { project })}
          </span>
          <span className="voice-meta remote-terminal-dock__host">
            {host.name}
            {snapshot ? ` · ${snapshot.cols}×${snapshot.rows}` : ''}
          </span>
          {termState === 'running' ? (
            <Badge kind="success">{t('agentsRemoteTerminalStatusConnected')}</Badge>
          ) : null}
        </div>
        <div className="remote-terminal-dock__actions">
          {isLive ? (
            <Button
              type="button"
              variant="danger"
              size="sm"
              data-testid="remote-terminal-stop-btn"
              icon={<Square size={11} />}
              onClick={handleStop}
            >
              {t('agentsRemoteTerminalStopBtn')}
            </Button>
          ) : termState !== 'starting' && !showExitRow ? (
            <Button
              type="button"
              variant="secondary"
              size="sm"
              data-testid="remote-terminal-header-reconnect-btn"
              icon={<RotateCcw size={12} />}
              onClick={() => void openSession()}
            >
              {t('agentsRemoteTerminalReconnectBtn')}
            </Button>
          ) : null}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={
              maximized
                ? t('agentsRemoteTerminalRestoreAria')
                : t('agentsRemoteTerminalMaximizeAria')
            }
            data-testid="remote-terminal-maximize-btn"
            icon={maximized ? <Minimize2 size={13} /> : <Maximize2 size={13} />}
            onClick={() => setMaximized((v) => !v)}
          />
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={t('agentsRemoteTerminalCloseAria')}
            data-testid="remote-terminal-close-btn"
            icon={<X size={13} />}
            onClick={handleClose}
          />
        </div>
      </div>

      {termState === 'reconnecting' ? (
        <div
          className="remote-terminal-dock__status"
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

      <div className="remote-terminal-dock__body">
        {termState === 'starting' && rows.length === 0 ? (
          <div className="remote-terminal-dock__connecting" data-testid="remote-terminal-connecting">
            <Spinner size={15} />
            <span className="voice-meta">
              {t('agentsRemoteTerminalConnecting', { device: host.name })}
            </span>
          </div>
        ) : (
          <div
            ref={screenRef}
            className="cide-term__screen remote-terminal-dock__screen"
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
          className="cide-term__exit remote-terminal-dock__exit"
          data-failed={termState === 'failed' || termState === 'disconnected' ? 'true' : undefined}
          data-testid="remote-terminal-exit-row"
        >
          <span className="voice-meta">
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

      <div className="remote-terminal-dock__controls">
        <div className="remote-terminal-dock__keys" role="toolbar" aria-label="Terminal keys">
          <button
            type="button"
            className="remote-term-key"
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
            className="remote-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-tab"
            onClick={() => sendQuickKey('Tab')}
          >
            Tab
          </button>
          <button
            type="button"
            className="remote-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-esc"
            onClick={() => sendQuickKey('Escape')}
          >
            Esc
          </button>
          <button
            type="button"
            className="remote-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-up"
            aria-label="Up"
            onClick={() => sendQuickKey('ArrowUp')}
          >
            ↑
          </button>
          <button
            type="button"
            className="remote-term-key"
            disabled={!isLive}
            data-testid="remote-terminal-key-down"
            aria-label="Down"
            onClick={() => sendQuickKey('ArrowDown')}
          >
            ↓
          </button>
        </div>
        <form
          className="remote-terminal-dock__form"
          onSubmit={(e) => void handleCommandSubmit(e)}
        >
          <input
            type="text"
            className="b-input remote-terminal-dock__input"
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
  generation: number;
}

/**
 * The composer's text once `sent` has left: what was typed after it while it was being sent
 * stays (an edit of the sent words themselves keeps the whole text).
 */
function draftAfterSend(current: string, sent: string): string {
  if (current === sent) return '';
  if (sent && current.startsWith(sent)) return current.slice(sent.length).replace(/^\s+/, '');
  return current;
}

export function RemoteThreadCanvas({
  host,
  path,
  initialSummary = null,
  compact = false,
  onBack,
  onRefreshOverview,
  onNotify,
}: RemoteThreadCanvasProps) {
  const { t } = useI18n();
  const [summary, setSummary] = useState<RemoteThreadSummaryDto | null>(initialSummary);
  const [detail, setDetail] = useState<RemoteThreadDetailDto | null>(null);
  const [messages, setMessages] = useState<RemoteThreadMessageDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [draft, setDraft] = useState('');
  const [pictures, setPictures] = useState<ComposerPicture[]>([]);
  const [pictureError, setPictureError] = useState<string | null>(null);
  const [attaching, setAttaching] = useState(0);
  const [busy, setBusy] = useState(false);
  const [changesOpen, setChangesOpen] = useState(false);
  const [changesLoading, setChangesLoading] = useState(false);
  const [changes, setChanges] = useState<RemoteFileChangeDto[]>([]);
  const [changesError, setChangesError] = useState<string | null>(null);
  const [terminalOpen, setTerminalOpen] = useState(false);

  // The open thread: a host's device and the thread's path. Everything asked of the host
  // answers for the thread that was open when it was asked: by then another one may be.
  const threadKey = `${host.deviceId}\0${path}`;
  const threadKeyRef = useRef(threadKey);
  threadKeyRef.current = threadKey;
  // Bumped each time a thread is opened (again): a ticket of an earlier opening is stale.
  const generationRef = useRef(0);
  const mountedRef = useRef(true);
  const initialSummaryRef = useRef(initialSummary);
  initialSummaryRef.current = initialSummary;
  // The long poll's `since`, and the thread it is a revision of.
  const lastRevisionRef = useRef<{ key: string; revision: number }>({ key: '', revision: -1 });
  const lastMsgCountRef = useRef<number>(-1);
  const prevActiveRef = useRef<boolean>(false);
  const transcriptRef = useRef<HTMLDivElement | null>(null);
  const pictureInputRef = useRef<HTMLInputElement | null>(null);
  const picturesRef = useRef<ComposerPicture[]>([]);
  picturesRef.current = pictures;
  const attachQueueRef = useRef<Promise<void>>(Promise.resolve());

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  /** A ticket for the thread open now, to check once an answer comes back. */
  const currentTicket = useCallback(
    (): ThreadTicket => ({ key: threadKeyRef.current, generation: generationRef.current }),
    [],
  );

  /** Whether the thread `ticket` was taken for is still the one open (and shown at all). */
  const isCurrent = useCallback(
    (ticket: ThreadTicket): boolean =>
      mountedRef.current &&
      threadKeyRef.current === ticket.key &&
      generationRef.current === ticket.generation,
    [],
  );

  const loadSnapshot = useCallback(
    async (opts?: { includePage?: boolean; waitSecs?: number }) => {
      const includePage = opts?.includePage ?? true;
      const waitSecs = opts?.waitSecs ?? 0;
      const key = `${host.deviceId}\0${path}`;
      // (The thread this callback was made for, which may already be closed.)
      const ticket: ThreadTicket = { key, generation: generationRef.current };
      const stale = () => !isCurrent(ticket);
      if (stale()) return;
      const last = lastRevisionRef.current;
      const since = waitSecs > 0 && last.key === key ? last.revision : -1;
      try {
        const snap = await acpRemoteThreadRead({
          deviceId: host.deviceId,
          path,
          since,
          waitSecs,
          includePage,
        });
        if (stale()) return;
        if (snap.error) {
          setError(snap.error);
          return;
        }
        setError(null);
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
            const withPage = await acpRemoteThreadRead({
              deviceId: host.deviceId,
              path,
              since: -1,
              waitSecs: 0,
              includePage: true,
            });
            if (stale()) return;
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
    [host.deviceId, path, isCurrent],
  );

  // Initial load + responsive long-poll loop while open
  // (Only a new thread or host starts it again: a new summary object for the same thread
  // does not.)
  useEffect(() => {
    let cancelled = false;
    // Whatever the thread opened before still has in flight is dropped when it answers.
    generationRef.current += 1;
    lastRevisionRef.current = { key: `${host.deviceId}\0${path}`, revision: -1 };
    lastMsgCountRef.current = -1;
    prevActiveRef.current = false;
    setLoading(true);
    setSummary(initialSummaryRef.current);
    setDetail(null);
    setMessages([]);
    setError(null);
    setChangesOpen(false);
    setChangesLoading(false);
    setChangesError(null);
    setChanges([]);
    setTerminalOpen(false);
    setDraft('');
    setPictures([]);
    picturesRef.current = [];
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

  const effectiveState = detail?.state || summary?.state || 'idle';
  const isActive =
    effectiveState === 'running' || effectiveState === 'queued' || effectiveState === 'asking';
  const project = summary?.project || '';
  const branch = summary?.branch || '';
  const worktree = summary?.worktree || '';
  const canUseTerminal = Boolean(project) && !host.viaDeviceId;
  // (A device that publishes through a host takes what is asked of it from an inbox of a few
  // kilobytes a request: no pictures.)
  const canAttachPictures = !host.viaDeviceId;
  // (A message does not leave while a file attached to it is still being read.)
  const canSend = (draft.trim().length > 0 || pictures.length > 0) && !busy && attaching === 0;
  const title = summary?.name || path.split('/').pop()?.replace(/\.md$/i, '') || path;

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
        setChanges(res.changes);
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
        const added = await addComposerPictures(picturesRef.current, files);
        // (Pictures read for a thread no longer open are not attached to another.)
        if (!isCurrent(ticket)) return;
        picturesRef.current = added.pictures;
        setPictures(added.pictures);
        const refusal = added.refusals[0];
        setPictureError(refusal ? pictureRefusalText(refusal, t) : null);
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
    const files = pictureFilesOf(e.dataTransfer);
    if (files.length === 0 || !canAttachPictures) return;
    e.preventDefault();
    attachPictures(files);
  };

  const handleSend = async (mode: '' | 'queue' | 'steer', event?: FormEvent) => {
    event?.preventDefault();
    const text = draft.trim();
    if ((!text && pictures.length === 0) || busy || attaching > 0) return;
    // What leaves now; the composer stays editable while it does.
    const ticket = currentTicket();
    const sentDraft = draft;
    const sentPictures = pictures;
    setBusy(true);
    setError(null);
    setPictureError(null);
    try {
      await acpRemoteThreadSend({
        deviceId: host.deviceId,
        path,
        text,
        ...(mode ? { mode } : {}),
        ...(sentPictures.length > 0
          ? { pictures: sentPictures.map((p) => ({ name: p.name, data: p.data })) }
          : {}),
      });
      if (!isCurrent(ticket)) {
        // Sent to a thread no longer open: the open one's composer is not this message's.
        onRefreshOverview();
        return;
      }
      // Only what was sent leaves the composer: what was typed or attached meanwhile stays.
      setDraft((current) => draftAfterSend(current, sentDraft));
      const sentIds = new Set(sentPictures.map((p) => p.id));
      picturesRef.current = picturesRef.current.filter((p) => !sentIds.has(p.id));
      setPictures((list) => list.filter((p) => !sentIds.has(p.id)));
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
      if (isCurrent(ticket)) setBusy(false);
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
    if (busy) return;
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

  const handleAnswer = async (option: string) => {
    if (busy) return;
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
  };

  const handleResumeQueue = async () => {
    if (busy) return;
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
    if (busy) return;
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

  useEffect(() => {
    const el = transcriptRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
  }, [path, messages.length, detail?.partial, detail?.state, pendingQuestion?.text]);
  const questionDiffLines =
    pendingQuestion && pendingQuestion.file && (pendingQuestion.oldText || pendingQuestion.newText)
      ? computeSimpleDiff(pendingQuestion.oldText, pendingQuestion.newText)
      : [];

  return (
    <div className="remote-thread-canvas" data-testid="remote-thread-canvas">
      <div className="remote-thread-banner" data-testid="remote-thread-banner">
        <div className="remote-thread-banner__main">
          <div className="remote-thread-banner__top">
            <Chip
              kind={
                effectiveState === 'asking'
                  ? 'reminder'
                  : effectiveState === 'failed'
                    ? 'overdue'
                    : isActive
                      ? 'agent'
                      : 'done'
              }
              icon={isActive ? <Spinner size={11} /> : <BrulionIcon name="server" size={11} />}
            >
              <span>
                {isActive
                  ? t('agentsRemoteRunningOn', { device: host.name })
                  : t('agentsRemoteConnectedTo', { device: host.name })}
              </span>
            </Chip>
            <Badge
              kind={
                effectiveState === 'asking'
                  ? 'warning'
                  : effectiveState === 'failed'
                    ? 'danger'
                    : isActive
                      ? 'info'
                      : 'success'
              }
            >
              {stateLabel}
            </Badge>
            {project ? (
              <span className="agents-unified-branch-badge" data-testid="remote-thread-project">
                <BrulionIcon name="folder" size={11} />
                <span>{project}</span>
              </span>
            ) : null}
            {branch ? (
              <span className="agents-unified-branch-badge" data-testid="remote-thread-branch">
                <GitBranch size={11} aria-hidden="true" />
                <span>{branch}</span>
              </span>
            ) : null}
          </div>
          <div className="remote-thread-banner__title" data-testid="remote-thread-title">
            {title}
          </div>
          {detail?.status || summary?.status ? (
            <div className="voice-meta remote-thread-banner__status">
              {detail?.status || summary?.status}
            </div>
          ) : null}
        </div>
        <div className="remote-thread-banner__actions">
          {project ? (
            <Button
              type="button"
              variant={changesOpen ? 'primary' : 'secondary'}
              size="sm"
              data-testid="remote-toggle-changes-btn"
              icon={<BrulionIcon name="file-diff" size={13} />}
              onClick={handleToggleChanges}
            >
              {t('agentsUnifiedToggleDiff')}
              {summary && summary.changed > 0 ? ` (${summary.changed})` : ''}
            </Button>
          ) : null}
          {canUseTerminal ? (
            <Button
              type="button"
              variant={terminalOpen ? 'primary' : 'secondary'}
              size="sm"
              data-testid="remote-toggle-terminal-btn"
              icon={<Terminal size={13} />}
              onClick={() => setTerminalOpen((v) => !v)}
            >
              {t('agentsUnifiedToggleTerminal')}
            </Button>
          ) : null}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={t('agentsRemoteRefresh')}
            data-testid="remote-thread-refresh-btn"
            icon={<RefreshCw size={13} />}
            onClick={() => void loadSnapshot({ includePage: true, waitSecs: 0 })}
          />
          {!compact ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="remote-thread-back-btn"
              icon={<X size={13} />}
              onClick={onBack}
            >
              {t('agentsRemoteBackLocal')}
            </Button>
          ) : (
            <Button
              type="button"
              variant="icon"
              aria-label={t('agentsRemoteBackLocal')}
              data-testid="remote-thread-back-btn"
              icon={<X size={15} />}
              onClick={onBack}
            />
          )}
        </div>
      </div>

      {changesOpen && project ? (
        <div className="remote-changes-panel" data-testid="remote-changes-panel">
          <div className="remote-changes-panel__head">
            <strong>{t('agentsRemoteChangesTitle', { device: host.name })}</strong>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              loading={changesLoading}
              icon={<RefreshCw size={12} />}
              onClick={() => void loadRemoteChanges()}
            />
          </div>
          {changesError ? (
            <div className="acp-error-banner" role="alert">
              {changesError}
            </div>
          ) : changes.length === 0 ? (
            <p className="voice-meta">{t('agentsRemoteChangesEmpty')}</p>
          ) : (
            <ul className="remote-changes-list">
              {changes.map((item) => (
                <li key={item.path} className="remote-changes-item">
                  <span className="remote-changes-item__path">{item.path}</span>
                  <span className="voice-meta">
                    {item.additions > 0 ? `+${item.additions} ` : ''}
                    {item.deletions > 0 ? `-${item.deletions}` : ''}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      ) : null}

      {error ? (
        <div className="acp-error-banner" role="alert" data-testid="remote-thread-error">
          {error}
        </div>
      ) : null}

      <div
        ref={transcriptRef}
        className="agents-transcript remote-thread-transcript"
        role="log"
        aria-live="polite"
        data-testid="remote-thread-transcript"
      >
        {loading && messages.length === 0 && !detail ? (
          <div className="agent-msg-working">
            <Spinner size={14} />
            <span>{t('agentsAiWorkingLabel')}</span>
          </div>
        ) : messages.length === 0 && !detail?.partial && !isActive ? (
          <p className="agents-unified-empty">{t('agentsRemoteNoMessages')}</p>
        ) : null}

        {messages.map((msg) =>
          msg.role === 'user' ? (
            <div key={msg.id} className="agent-msg-user" data-testid="remote-msg-user">
              {msg.pictures && msg.pictures.length > 0 ? (
                <RemoteMessagePictures
                  deviceId={host.deviceId}
                  pictures={msg.pictures}
                  onShown={keepTranscriptAtEnd}
                />
              ) : null}
              {msg.text}
            </div>
          ) : (
            <article
              key={msg.id}
              className="agent-msg-assistant chat-msg"
              data-testid="remote-msg-assistant"
            >
              <div className="chat-msg__body">
                <RemoteMarkdownBody text={msg.text} />
              </div>
            </article>
          ),
        )}

        {detail && (isActive || detail.partial || detail.thoughts || detail.tools.length > 0 || detail.plan.length > 0) ? (
          <article
            className="agent-msg-assistant chat-msg remote-live-turn"
            data-testid="remote-live-turn"
            data-streaming={isActive ? 'true' : 'false'}
          >
            {detail.thoughts ? (
              <ChatThinking thinking={detail.thoughts} streaming={isActive} />
            ) : null}

            {detail.plan.length > 0 ? (
              <div className="remote-plan-list" data-testid="remote-plan-list">
                {detail.plan.map((step, idx) => (
                  <div key={`plan-${idx}`} className="remote-plan-step">
                    <span className="remote-plan-step__icon">
                      {step.status === 'completed' ? (
                        <Check size={12} />
                      ) : step.status === 'in_progress' ? (
                        <Spinner size={11} />
                      ) : (
                        '•'
                      )}
                    </span>
                    <span>{step.content}</span>
                  </div>
                ))}
              </div>
            ) : null}

            {detail.tools.length > 0 ? (
              <div className="remote-tools-list" data-testid="remote-tools-list">
                {detail.tools.map((tool, idx) => (
                  <div key={`tool-${idx}`} className="remote-tool-row voice-meta">
                    {tool.status === 'in_progress' || tool.status === 'pending' ? (
                      <Spinner size={11} />
                    ) : (
                      <Terminal size={11} aria-hidden="true" />
                    )}
                    <span>{tool.title}</span>
                    <span className="remote-tool-row__status">{tool.status}</span>
                  </div>
                ))}
              </div>
            ) : null}

            {detail.partial ? (
              <div className="chat-msg__body">
                <RemoteMarkdownBody text={detail.partial} />
                {isActive ? <span className="chat-caret" aria-hidden="true" /> : null}
              </div>
            ) : isActive ? (
              <div className="agent-msg-working" role="status">
                <Spinner size={14} />
                <span>{detail.status || t('agentsAiWorkingLabel')}</span>
              </div>
            ) : null}
          </article>
        ) : null}

        {detail?.failure || summary?.failure ? (
          <div className="acp-error-banner" role="alert" data-testid="remote-thread-failure">
            {detail?.failure || summary?.failure}
          </div>
        ) : null}

        {pendingQuestion ? (
          <section className="remote-approval-card" data-testid="remote-approval-card">
            <div className="remote-approval-card__head">
              <Chip kind="reminder">{t('agentsRemoteStateAsking')}</Chip>
              <strong>{pendingQuestion.text}</strong>
            </div>
            {pendingQuestion.details ? (
              <pre className="remote-approval-card__details">{pendingQuestion.details}</pre>
            ) : null}
            {pendingQuestion.plan ? (
              <div className="remote-approval-card__plan">
                <RemoteMarkdownBody text={pendingQuestion.plan} />
              </div>
            ) : null}
            {questionDiffLines.length > 0 ? (
              <div className="remote-approval-card__diff">
                <div className="voice-meta">{pendingQuestion.file}</div>
                <pre className="remote-diff-pre">
                  {questionDiffLines.slice(0, 40).map((line, i) => (
                    <div key={i} data-diff-kind={line.kind}>
                      {line.sign} {line.text}
                    </div>
                  ))}
                </pre>
              </div>
            ) : null}
            <div className="remote-approval-card__actions">
              {pendingQuestion.options.map((opt, idx) => (
                <Button
                  key={opt}
                  type="button"
                  variant={idx === 0 ? 'primary' : 'secondary'}
                  size="sm"
                  disabled={busy}
                  data-testid={`remote-answer-btn-${idx}`}
                  onClick={() => void handleAnswer(opt)}
                >
                  {opt}
                </Button>
              ))}
            </div>
          </section>
        ) : null}
      </div>

      {detail && detail.waiting.length > 0 ? (
        <div className="remote-queued-strip" data-testid="remote-queued-strip">
          <div className="remote-queued-strip__head">
            <span className="voice-meta">
              {t('agentsRemoteQueuedTitle', { device: host.name, count: detail.waiting.length })}
            </span>
            {detail.held ? (
              <Button
                type="button"
                variant="primary"
                size="sm"
                disabled={busy}
                data-testid="remote-resume-queue-btn"
                icon={<Play size={12} />}
                onClick={() => void handleResumeQueue()}
              >
                {t('agentsRemoteResumeQueueBtn')}
              </Button>
            ) : null}
          </div>
          {detail.held ? (
            <div className="voice-meta">{t('agentsRemoteQueueHeldHint')}</div>
          ) : null}
          <ul className="remote-queued-list">
            {detail.waiting.map((item, idx) => (
              <li key={`q-${idx}`} className="voice-meta">
                {item}
              </li>
            ))}
          </ul>
        </div>
      ) : null}

      {detail && detail.options.length > 0 ? (
        <div className="remote-options-bar" data-testid="remote-options-bar">
          {detail.options.map((opt) => (
            <label key={opt.id} className="remote-option-item">
              <span className="voice-meta">{opt.name}</span>
              {opt.boolean ? (
                <input
                  type="checkbox"
                  checked={opt.current === 'true'}
                  disabled={busy}
                  onChange={(e) =>
                    void handleOptionChange(opt.id, opt.name, e.target.checked ? 'true' : 'false')
                  }
                />
              ) : (
                <select
                  className="b-input remote-option-select"
                  value={opt.current}
                  disabled={busy}
                  data-testid={`remote-option-${opt.id}`}
                  onChange={(e) => void handleOptionChange(opt.id, opt.name, e.target.value)}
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

      {terminalOpen && canUseTerminal ? (
        <RemoteTerminalDock
          key={`${host.deviceId}:${project}:${worktree}`}
          host={host}
          project={project}
          worktree={worktree}
          compact={compact}
          onCloseDock={() => setTerminalOpen(false)}
        />
      ) : null}

      <form
        className="agents-composer-wrap"
        data-testid="remote-thread-composer"
        onSubmit={(e) => void handleSend(isActive ? 'queue' : '', e)}
        onDragOver={(e) => {
          if (canAttachPictures && Array.from(e.dataTransfer.types).includes('Files')) {
            e.preventDefault();
          }
        }}
        onDrop={handleComposerDrop}
      >
        <div className="agents-composer">
          <ComposerPictureStrip pictures={pictures} disabled={busy} onRemove={removePicture} />
          {pictureError ? (
            <div className="remote-composer-picture-error" role="alert" data-testid="remote-picture-error">
              {pictureError}
            </div>
          ) : null}
          <textarea
            className="agents-composer__input"
            placeholder={t('agentsRemoteComposerPlaceholder', { device: host.name })}
            aria-label={t('agentsRemoteComposerPlaceholder', { device: host.name })}
            data-testid="remote-composer-input"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onPaste={handleComposerPaste}
            onKeyDown={(e) => {
              // Enter that confirms an IME candidate is not a send.
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                if (canSend) {
                  void handleSend(isActive ? 'queue' : '');
                }
              }
            }}
          />
          <div className="agents-composer__foot remote-composer-foot">
            <div className="agents-composer__chips">
              {canAttachPictures ? (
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
                  <Button
                    type="button"
                    variant="icon"
                    className="remote-attach-btn"
                    disabled={busy}
                    aria-label={t('agentsRemoteAttachPictures')}
                    title={t('agentsRemoteAttachPicturesHint', {
                      limit: REMOTE_PICTURE_MAX_BYTES / (1024 * 1024),
                    })}
                    data-testid="remote-attach-btn"
                    icon={<ImagePlus size={15} aria-hidden="true" />}
                    onClick={() => pictureInputRef.current?.click()}
                  />
                </>
              ) : null}
              <Chip kind="neutral" icon={<BrulionIcon name="server" size={12} />}>
                {host.name}
              </Chip>
              {summary?.partnerName ? <Chip kind="agent">{summary.partnerName}</Chip> : null}
            </div>
            <div className="remote-composer-actions">
              {isActive ? (
                <>
                  <Button
                    type="button"
                    variant="danger"
                    size="sm"
                    disabled={busy}
                    data-testid="remote-stop-btn"
                    icon={<Square size={12} />}
                    onClick={() => void handleStop()}
                  >
                    {t('agentsRemoteStopBtn')}
                  </Button>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={!canSend}
                    data-testid="remote-queue-btn"
                    onClick={() => void handleSend('queue')}
                  >
                    {t('agentsRemoteQueueBtn')}
                  </Button>
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    disabled={!canSend}
                    data-testid="remote-steer-btn"
                    icon={<Send size={12} />}
                    onClick={() => void handleSend('steer')}
                  >
                    {t('agentsRemoteSteerBtn')}
                  </Button>
                </>
              ) : (
                <Button
                  type="submit"
                  variant={draft.trim() || pictures.length > 0 ? 'primary' : 'secondary'}
                  size="sm"
                  disabled={!canSend}
                  loading={busy}
                  data-testid="remote-send-btn"
                  icon={<Send size={12} />}
                >
                  {t('agentsSend')}
                </Button>
              )}
            </div>
          </div>
        </div>
      </form>
    </div>
  );
}

export interface RemoteNewThreadComposerProps {
  host: RemoteHostStateDto;
  initialProject?: string;
  onCancel: () => void;
  onStarted: (deviceId: string, path: string, project?: string, branch?: string) => void;
  onNotify: (message: string, tone: 'success' | 'danger' | 'neutral') => void;
}

export function RemoteNewThreadComposer({
  host,
  initialProject = '',
  onCancel,
  onStarted,
  onNotify,
}: RemoteNewThreadComposerProps) {
  const { t } = useI18n();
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
  const [prompt, setPrompt] = useState('');
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setProject(initialProject);
  }, [initialProject]);

  useEffect(() => {
    if (!project || envMode !== 'worktree') {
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
  }, [host.deviceId, project, envMode]);

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = prompt.trim();
    if (!trimmed || starting) return;
    setStarting(true);
    setError(null);
    try {
      const res = await acpRemoteThreadStart({
        deviceId: host.deviceId,
        text: trimmed,
        ...(project ? { project } : {}),
        ...(partner ? { partner } : {}),
        ...(project && envMode === 'worktree' ? { createWorktree: true } : {}),
        ...(project && envMode === 'worktree' && baseBranch ? { branch: baseBranch } : {}),
      });
      if (!res.ok || !res.path) {
        throw new Error(res.message || 'Failed to start remote thread');
      }
      onStarted(host.deviceId, res.path, project || undefined, res.branch);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      onNotify(msg, 'danger');
    } finally {
      setStarting(false);
    }
  };

  return (
    <form
      className="remote-new-thread"
      data-testid="remote-new-thread-composer"
      onSubmit={(e) => void handleSubmit(e)}
    >
      <div className="remote-new-thread__head">
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <BrulionIcon name="server" size={16} />
          <h3>{t('agentsRemoteStartTitle', { device: host.name })}</h3>
        </div>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          icon={<X size={14} />}
          onClick={onCancel}
        >
          {t('agentsRemoteCancelBtn')}
        </Button>
      </div>

      <div className="remote-new-thread__grid">
        <label className="acp-field">
          <span className="acp-field__label">{t('agentsRemoteScopeLabel')}</span>
          <select
            className="b-input"
            data-testid="remote-new-project-select"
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
          <label className="acp-field">
            <span className="acp-field__label">{t('agentsRemotePartnerLabel')}</span>
            <select
              className="b-input"
              data-testid="remote-new-partner-select"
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

      {project ? (
        <div className="remote-new-thread__grid">
          <div className="acp-field">
            <span className="acp-field__label">{t('agentsRemoteEnvLabel')}</span>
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
            <label className="acp-field">
              <span className="acp-field__label">{t('agentsRemoteBaseBranchLabel')}</span>
              <select
                className="b-input"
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

      {error ? (
        <div className="acp-error-banner" role="alert">
          {error}
        </div>
      ) : null}

      <textarea
        className="agents-composer__input remote-new-thread__textarea"
        placeholder={t('agentsRemotePromptPlaceholder', { device: host.name })}
        aria-label={t('agentsRemotePromptPlaceholder', { device: host.name })}
        data-testid="remote-new-prompt-input"
        rows={4}
        value={prompt}
        onChange={(e) => setPrompt(e.target.value)}
      />

      <div className="remote-new-thread__actions">
        <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
          {t('agentsRemoteCancelBtn')}
        </Button>
        <Button
          type="submit"
          variant="primary"
          size="sm"
          loading={starting}
          disabled={!prompt.trim()}
          data-testid="remote-new-start-btn"
          icon={<Play size={13} />}
        >
          {starting
            ? t('agentsRemoteStarting', { device: host.name })
            : t('agentsRemoteStartBtn', { device: host.name })}
        </Button>
      </div>
    </form>
  );
}
