import {
  Columns2,
  Maximize2,
  Minimize2,
  Plus,
  RotateCcw,
  Rows2,
  Search,
  Settings2,
  SquareTerminal,
  Terminal,
  X,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { BrulionIcon, Button, Chip, EmptyState, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  codePtyClose,
  codePtyInput,
  codePtyResize,
  codePtySearch,
  codePtySnapshot,
  codePtySpawn,
  openExternalUrl,
  subscribeTerminalOutput,
  type PtyLinkDto,
  type PtyRowDto,
  type PtyScreenSnapshotDto,
  type PtySearchHitDto,
  type PtySpanDto,
} from '@/rpc';
import type { CodeWorkspace } from '@/views/CodeView';
import { M10aFindBar, M10aInlineConfirm } from '@/views/m10a/shared/M10aPrimitives';

type TerminalSplit = 'none' | 'right' | 'down';
type TerminalCursor = 'block' | 'bar' | 'underline';

interface TermTab {
  id: string;
  name: string;
  sessionId: string | null;
  state: 'starting' | 'running' | 'exited' | 'failed';
  exitCode: number | null;
  bell: boolean;
  altScreen: boolean;
  snapshot: PtyScreenSnapshotDto | null;
  error?: string;
}

/** How long the keys after a paste wait for the clipboard's answer. */
const PASTE_WAIT_MS = 5_000;

type PtyInputPayload = Omit<Parameters<typeof codePtyInput>[0], 'sessionId'>;

interface PtyInputQueue {
  /** Settles when everything queued so far has been written (or has failed). */
  tail: Promise<void>;
  /** The session was closed: what is still queued is dropped, not sent. */
  closed: boolean;
}

/**
 * A terminal session's input, written strictly in the order it was given. Each key used to be
 * an invoke of its own, none waiting for the one before, and they overtook one another on the way
 * to the shell ("git status" arrived as "igt status"). Now each write waits for the previous one.
 * `send` takes its place in the queue when called, even when its payload is still on the way (a
 * paste waiting for the clipboard); a failed write rejects its own promise and the queue goes on;
 * `drop` forgets a closed session's queue and what is still in it.
 */
function usePtyInputQueue() {
  const queuesRef = useRef(new Map<string, PtyInputQueue>());

  const send = useCallback(
    (
      sessionId: string,
      payload: PtyInputPayload | Promise<PtyInputPayload | null>,
    ): Promise<void> => {
      const queues = queuesRef.current;
      let queue = queues.get(sessionId);
      if (!queue) {
        queue = { tail: Promise.resolve(), closed: false };
        queues.set(sessionId, queue);
      }
      const own = queue;
      const pending = Promise.resolve(payload);
      // (Handled here too, so a payload that fails before its turn is no unhandled rejection.)
      pending.catch(() => {});
      const written = own.tail.then(async () => {
        if (own.closed) return;
        const input = await pending;
        if (!input || own.closed) return;
        await codePtyInput({ ...input, sessionId });
      });
      own.tail = written.catch(() => {});
      return written;
    },
    [],
  );

  const drop = useCallback((sessionId: string) => {
    const queue = queuesRef.current.get(sessionId);
    if (!queue) return;
    queue.closed = true;
    queuesRef.current.delete(sessionId);
  }, []);

  return { send, drop };
}

const ANSI_NAME_TO_IDX: Record<string, number> = {
  black: 0,
  red: 1,
  green: 2,
  yellow: 3,
  blue: 4,
  magenta: 5,
  cyan: 6,
  white: 7,
  bright_black: 8,
  bright_red: 9,
  bright_green: 10,
  bright_yellow: 11,
  bright_blue: 12,
  bright_magenta: 13,
  bright_cyan: 14,
  bright_white: 15,
};

function spanClasses(span: PtySpanDto): string {
  const cls: string[] = [];
  if (span.fg && span.fg in ANSI_NAME_TO_IDX) {
    cls.push(`cide-ansi-fg-${ANSI_NAME_TO_IDX[span.fg]}`);
  }
  if (span.bg && span.bg in ANSI_NAME_TO_IDX) {
    const idx = ANSI_NAME_TO_IDX[span.bg]!;
    cls.push(`cide-ansi-bg-${idx % 8}`);
  }
  if (span.bold) cls.push('cide-ansi-b');
  if (span.dim) cls.push('cide-ansi-d');
  if (span.italic) cls.push('cide-ansi-i');
  if (span.underline) cls.push('cide-ansi-u');
  if (span.strike) cls.push('cide-ansi-s');
  if (span.inverse) cls.push('cide-ansi-inv');
  return cls.join(' ');
}

function renderRowContent(
  row: PtyRowDto,
  onOpenLink: (link: PtyLinkDto) => void,
  hint: string,
) {
  if (row.links && row.links.length > 0) {
    const text = row.text;
    const parts: Array<{ key: string; text: string; link?: PtyLinkDto }> = [];
    let cursor = 0;
    for (const lnk of row.links) {
      const start = Math.max(cursor, Math.min(text.length, lnk.startCol));
      const end = Math.max(start, Math.min(text.length, lnk.endCol));
      if (start > cursor) {
        parts.push({ key: `t-${cursor}`, text: text.slice(cursor, start) });
      }
      if (end > start) {
        parts.push({ key: `l-${start}`, text: text.slice(start, end), link: lnk });
      }
      cursor = end;
    }
    if (cursor < text.length) {
      parts.push({ key: `t-${cursor}`, text: text.slice(cursor) });
    }
    return parts.map((p) =>
      p.link ? (
        <span
          key={p.key}
          role="link"
          tabIndex={0}
          className="cide-term__link"
          title={hint}
          onClick={(e) => {
            if (e.ctrlKey || e.metaKey || p.link!.kind === 'file') {
              e.stopPropagation();
              onOpenLink(p.link!);
            }
          }}
        >
          {p.text}
        </span>
      ) : (
        <span key={p.key}>{p.text}</span>
      ),
    );
  }
  if (row.spans && row.spans.length > 0) {
    return row.spans.map((sp, i) => {
      const c = spanClasses(sp);
      return c ? (
        <span key={i} className={c}>
          {sp.text}
        </span>
      ) : (
        <span key={i}>{sp.text}</span>
      );
    });
  }
  return row.text || '\u00A0';
}

export interface EnhancedTerminalProps {
  ws: CodeWorkspace;
  onOpenFile?: (path: string, line?: number) => void;
  pendingScript?: { id: string; name: string; command: string } | null;
  onPendingScriptHandled?: () => void;
}

export function EnhancedCodeTerminalPanel({
  ws,
  onOpenFile,
  pendingScript,
  onPendingScriptHandled,
}: EnhancedTerminalProps) {
  const { t } = useI18n();
  const {
    activeProject,
    termCommand,
    setTermCommand,
    termRunning,
    termEntries,
    setTermEntries,
    handleTerminalSubmit,
    handleTerminalKeyDown,
  } = ws;

  const [ptyAvailable, setPtyAvailable] = useState(true);
  const [tabs, setTabs] = useState<TermTab[]>([]);
  const [activeTabId, setActiveTabId] = useState<string>('');
  const [split, setSplit] = useState<TerminalSplit>('none');
  const [splitTabId, setSplitTabId] = useState<string>('');
  const [focusedPane, setFocusedPane] = useState<'primary' | 'secondary'>('primary');
  const [maximized, setMaximized] = useState(false);
  const [commandBarOpen, setCommandBarOpen] = useState(true);

  const [renamingTabId, setRenamingTabId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const [confirmCloseTabId, setConfirmCloseTabId] = useState<string | null>(null);

  // Settings popover
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [shellOverride, setShellOverride] = useState('');
  const [fontSize, setFontSize] = useState(13);
  const [cursorStyle, setCursorStyle] = useState<TerminalCursor>('block');

  // Scrollback search
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [searchCase, setSearchCase] = useState(false);
  const [searchHits, setSearchHits] = useState<PtySearchHitDto[]>([]);
  const [searchHitIdx, setSearchHitIdx] = useState(0);

  const tabSeqRef = useRef(0);
  const spawnedProjectRef = useRef<string>('');
  const tabsRef = useRef<TermTab[]>([]);
  tabsRef.current = tabs;
  const panesContainerRef = useRef<HTMLDivElement | null>(null);
  const lastResizeSizeRef = useRef<Map<string, { cols: number; rows: number }>>(new Map());
  const { send: sendPtyInput, drop: dropPtyInput } = usePtyInputQueue();

  const computePtyDimensions = useCallback(
    (container: HTMLElement | null, splitMode: TerminalSplit, fSize: number) => {
      const rect = container?.getBoundingClientRect();
      if (!rect || rect.width <= 0 || rect.height <= 0) {
        return { cols: 100, rows: 28 };
      }
      const paneWidth = splitMode === 'right' ? rect.width / 2 : rect.width;
      const paneHeight = splitMode === 'down' ? rect.height / 2 : rect.height;
      const charW = Math.max(6, fSize * 0.62);
      const lineH = Math.max(14, fSize * 1.4);
      const cols = Math.max(20, Math.min(300, Math.floor((paneWidth - 16) / charW)));
      const rows = Math.max(6, Math.min(120, Math.floor((paneHeight - 16) / lineH)));
      return { cols, rows };
    },
    [],
  );

  const syncVisiblePtySizes = useCallback(
    (fSize = fontSize, splitMode = split) => {
      if (!ptyAvailable) return;
      const { cols, rows } = computePtyDimensions(panesContainerRef.current, splitMode, fSize);
      const visibleIds = new Set<string>();
      const primary = tabsRef.current.find((tb) => tb.id === activeTabId) ?? tabsRef.current[0];
      if (primary?.sessionId && primary.state === 'running') visibleIds.add(primary.sessionId);
      if (splitMode !== 'none') {
        const sec = tabsRef.current.find((tb) => tb.id === splitTabId);
        if (sec?.sessionId && sec.state === 'running') visibleIds.add(sec.sessionId);
      }
      for (const sid of visibleIds) {
        const prev = lastResizeSizeRef.current.get(sid);
        if (prev && prev.cols === cols && prev.rows === rows) continue;
        lastResizeSizeRef.current.set(sid, { cols, rows });
        void codePtyResize(sid, cols, rows).catch(() => {});
      }
    },
    [ptyAvailable, computePtyDimensions, fontSize, split, activeTabId, splitTabId],
  );

  useEffect(() => {
    if (!ptyAvailable) return;
    const el = panesContainerRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const scheduleResize = () => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => {
        timer = null;
        syncVisiblePtySizes();
      }, 60);
    };
    const observer = new ResizeObserver(() => {
      scheduleResize();
    });
    observer.observe(el);
    syncVisiblePtySizes();
    return () => {
      observer.disconnect();
      if (timer) clearTimeout(timer);
    };
  }, [ptyAvailable, syncVisiblePtySizes, maximized, tabs.length]);

  const closeAllOpenPtys = useCallback(() => {
    for (const tb of tabsRef.current) {
      if (tb.sessionId) {
        dropPtyInput(tb.sessionId);
        void codePtyClose(tb.sessionId).catch(() => {});
      }
    }
  }, [dropPtyInput]);

  useEffect(() => {
    return () => {
      closeAllOpenPtys();
    };
  }, [closeAllOpenPtys]);

  const spawnTab = useCallback(
    async (opts?: { name?: string; command?: string; openInSplit?: TerminalSplit }) => {
      if (!activeProject) return;
      tabSeqRef.current += 1;
      const localId = `tt-${tabSeqRef.current}`;
      const title = opts?.name || t('codeModeTermDefaultName', { index: tabSeqRef.current });

      setTabs((prev) => [
        ...prev,
        {
          id: localId,
          name: title,
          sessionId: null,
          state: 'starting',
          exitCode: null,
          bell: false,
          altScreen: false,
          snapshot: null,
        },
      ]);
      if (opts?.openInSplit && opts.openInSplit !== 'none') {
        setSplit(opts.openInSplit);
        setSplitTabId(localId);
        setFocusedPane('secondary');
      } else {
        setActiveTabId(localId);
        setFocusedPane('primary');
      }

      try {
        const info = await codePtySpawn({
          projectId: activeProject.id,
          shell: shellOverride.trim() || undefined,
          command: opts?.command,
          cols: 100,
          rows: 28,
          title,
        });
        if (!info || !info.sessionId) {
          throw new Error('PTY unavailable');
        }
        setPtyAvailable(true);
        const snap = await codePtySnapshot(info.sessionId).catch(() => null);
        setTabs((prev) =>
          prev.map((tb) =>
            tb.id === localId
              ? {
                  ...tb,
                  sessionId: info.sessionId,
                  state: info.running ? 'running' : info.exitCode === 0 ? 'exited' : 'failed',
                  exitCode: info.exitCode ?? null,
                  altScreen: info.altScreen,
                  snapshot: snap,
                }
              : tb,
          ),
        );
      } catch (err) {
        setPtyAvailable(false);
        setTabs((prev) =>
          prev.map((tb) =>
            tb.id === localId
              ? {
                  ...tb,
                  state: 'failed',
                  error: err instanceof Error ? err.message : t('codeModeTermStartFailed', { error: '' }),
                }
              : tb,
          ),
        );
      }
    },
    [activeProject, shellOverride, t],
  );

  // Spawn initial PTY tab when project opens (closing any prior project's PTYs first)
  useEffect(() => {
    if (!activeProject) return;
    if (spawnedProjectRef.current === activeProject.id) return;
    closeAllOpenPtys();
    spawnedProjectRef.current = activeProject.id;
    setTabs([]);
    setSplit('none');
    setSplitTabId('');
    void spawnTab();
  }, [activeProject, spawnTab, closeAllOpenPtys]);

  // Handle "Run script in terminal" requests from CodeScriptsModal
  useEffect(() => {
    if (!pendingScript || !activeProject) return;
    if (ptyAvailable) {
      void spawnTab({ name: pendingScript.name, command: pendingScript.command });
    } else {
      setTermCommand(pendingScript.command);
    }
    onPendingScriptHandled?.();
  }, [pendingScript, activeProject, ptyAvailable, spawnTab, setTermCommand, onPendingScriptHandled]);

  // Subscribe to live PTY snapshots from Tauri
  useEffect(() => {
    if (!ptyAvailable) return;
    return subscribeTerminalOutput((snap) => {
      setTabs((prev) =>
        prev.map((tb) =>
          tb.sessionId === snap.sessionId
            ? {
                ...tb,
                state: snap.running ? 'running' : snap.exitCode === 0 ? 'exited' : 'failed',
                exitCode: snap.exitCode ?? null,
                altScreen: snap.altScreen,
                snapshot: snap,
              }
            : tb,
        ),
      );
    });
  }, [ptyAvailable]);

  const activeTab = useMemo(
    () => tabs.find((tb) => tb.id === activeTabId) ?? tabs[0] ?? null,
    [tabs, activeTabId],
  );
  const secondaryTab = useMemo(
    () => (split !== 'none' ? tabs.find((tb) => tb.id === splitTabId) ?? null : null),
    [tabs, split, splitTabId],
  );
  const focusedTab = focusedPane === 'secondary' && secondaryTab ? secondaryTab : activeTab;

  // Scrollback search
  useEffect(() => {
    const q = searchQuery.trim();
    if (!searchOpen || !q) {
      setSearchHits([]);
      setSearchHitIdx(0);
      return;
    }
    if (ptyAvailable && focusedTab?.sessionId) {
      let cancelled = false;
      void codePtySearch(focusedTab.sessionId, q, searchCase)
        .then((res) => {
          if (!cancelled) {
            setSearchHits(res.hits);
            setSearchHitIdx(0);
          }
        })
        .catch(() => {
          if (!cancelled) setSearchHits([]);
        });
      return () => {
        cancelled = true;
      };
    }
    // Exec fallback local search
    const needle = searchCase ? q : q.toLowerCase();
    const hits: PtySearchHitDto[] = [];
    termEntries.forEach((entry, eIdx) => {
      entry.outputLines.forEach((line, lIdx) => {
        const hay = searchCase ? line : line.toLowerCase();
        const col = hay.indexOf(needle);
        if (col >= 0) {
          hits.push({
            line: eIdx * 100 + lIdx,
            startCol: col,
            endCol: col + q.length,
            snippet: line,
          });
        }
      });
    });
    setSearchHits(hits);
    setSearchHitIdx(0);
    return undefined;
  }, [searchOpen, searchQuery, searchCase, ptyAvailable, focusedTab?.sessionId, termEntries]);

  const actuallyCloseTab = async (id: string) => {
    const target = tabs.find((tb) => tb.id === id);
    if (target?.sessionId) {
      dropPtyInput(target.sessionId);
      void codePtyClose(target.sessionId).catch(() => {});
    }
    setTabs((prev) => {
      const next = prev.filter((tb) => tb.id !== id);
      if (activeTabId === id) setActiveTabId(next[0]?.id ?? '');
      if (splitTabId === id) {
        setSplit('none');
        setSplitTabId('');
        setFocusedPane('primary');
      }
      return next;
    });
    setConfirmCloseTabId(null);
  };

  const requestCloseTab = (tb: TermTab) => {
    if (ptyAvailable && tb.state === 'running' && tb.sessionId) {
      setConfirmCloseTabId(tb.id);
    } else {
      void actuallyCloseTab(tb.id);
    }
  };

  const handleRestartTab = async (tb: TermTab) => {
    if (!activeProject) return;
    if (tb.sessionId) {
      dropPtyInput(tb.sessionId);
      void codePtyClose(tb.sessionId).catch(() => {});
    }
    setTabs((prev) =>
      prev.map((item) => (item.id === tb.id ? { ...item, state: 'starting', error: undefined } : item)),
    );
    try {
      const info = await codePtySpawn({
        projectId: activeProject.id,
        shell: shellOverride.trim() || undefined,
        cols: 100,
        rows: 28,
        title: tb.name,
      });
      const snap = await codePtySnapshot(info.sessionId).catch(() => null);
      setPtyAvailable(true);
      setTabs((prev) =>
        prev.map((item) =>
          item.id === tb.id
            ? {
                ...item,
                sessionId: info.sessionId,
                state: info.running ? 'running' : 'exited',
                exitCode: info.exitCode ?? null,
                altScreen: info.altScreen,
                snapshot: snap,
              }
            : item,
        ),
      );
    } catch (err) {
      setPtyAvailable(false);
      setTabs((prev) =>
        prev.map((item) =>
          item.id === tb.id
            ? {
                ...item,
                state: 'failed',
                error:
                  err instanceof Error
                    ? err.message
                    : t('codeModeTermStartFailed', { error: String(err) }),
              }
            : item,
        ),
      );
    }
  };

  const handleScreenKeyDown = (tb: TermTab, e: ReactKeyboardEvent<HTMLDivElement>) => {
    if ((e.ctrlKey || e.metaKey) && e.shiftKey) {
      const k = e.key.toLowerCase();
      if (k === 'f') {
        e.preventDefault();
        setSearchOpen(true);
        return;
      }
      if (k === 't') {
        e.preventDefault();
        void spawnTab();
        return;
      }
      if (k === 'w') {
        e.preventDefault();
        requestCloseTab(tb);
        return;
      }
      if (k === 'd') {
        e.preventDefault();
        void spawnTab({ openInSplit: 'right' });
        return;
      }
      if (k === 'e') {
        e.preventDefault();
        void spawnTab({ openInSplit: 'down' });
        return;
      }
      if (k === 'm') {
        e.preventDefault();
        setMaximized((v) => !v);
        return;
      }
      if (k === 'v' && typeof navigator !== 'undefined' && navigator.clipboard?.readText) {
        e.preventDefault();
        if (tb.sessionId) {
          // The paste keeps its place among the keys while the clipboard answers (if it does not
          // within a few seconds, the keys after it go on without it).
          const pasted = Promise.race([
            navigator.clipboard
              .readText()
              .then((txt): PtyInputPayload | null => (txt ? { data: txt, isPaste: true } : null)),
            new Promise<null>((resolve) => setTimeout(() => resolve(null), PASTE_WAIT_MS)),
          ]);
          void sendPtyInput(tb.sessionId, pasted).catch(() => {});
        }
        return;
      }
    }

    if (!tb.sessionId || tb.state !== 'running') return;
    if (e.key === 'Shift' || e.key === 'Control' || e.key === 'Alt' || e.key === 'Meta') return;
    e.preventDefault();

    const modifiers = {
      shift: e.shiftKey,
      ctrl: e.ctrlKey,
      alt: e.altKey,
      meta: e.metaKey,
    };
    if (e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey) {
      void sendPtyInput(tb.sessionId, { data: e.key }).catch(() => {});
    } else {
      void sendPtyInput(tb.sessionId, { keyName: e.key, modifiers }).catch(() => {});
    }
  };

  const handleOpenLink = (link: PtyLinkDto) => {
    if (link.kind === 'file') {
      onOpenFile?.(link.target, link.line);
      return;
    }
    try {
      const parsed = new URL(link.target);
      if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
        void openExternalUrl(parsed.toString()).catch(() => {});
      }
    } catch {
      // Ignore malformed/unsupported terminal URLs
    }
  };

  const handleCommandFormSubmit = async (e: FormEvent) => {
    if (ptyAvailable && focusedTab?.sessionId && focusedTab.state === 'running') {
      e.preventDefault();
      const cmd = termCommand.trim();
      if (!cmd) return;
      setTermCommand('');
      try {
        await sendPtyInput(focusedTab.sessionId, { data: `${cmd}\r` });
      } catch {
        setTermCommand(cmd);
      }
      return;
    }
    await handleTerminalSubmit(e);
  };

  if (!activeProject) {
    return <EmptyState message={t('codeModeSelectProjectPrompt')} />;
  }

  const renderPtyPane = (tb: TermTab, isPrimary: boolean) => {
    const isFocused = (isPrimary && focusedPane === 'primary') || (!isPrimary && focusedPane === 'secondary');
    const rows = tb.snapshot
      ? [...tb.snapshot.historyRows, ...tb.snapshot.screenRows]
      : [];

    return (
      <div
        key={tb.id}
        className="cide-term__pane"
        data-focused={isFocused ? 'true' : undefined}
        data-testid={`code-terminal-pane-${tb.id}`}
        onClick={() => setFocusedPane(isPrimary ? 'primary' : 'secondary')}
      >
        {tb.altScreen ? (
          <div className="cide-term__alt" data-testid="code-terminal-alt-badge">
            <Chip kind="neutral">{t('codeModeTermAltScreen')}</Chip>
          </div>
        ) : null}

        {tb.state === 'starting' ? (
          <div className="code-center-state">
            <Spinner size={16} />
            <span className="voice-meta">{t('codeModeTermStarting')}</span>
          </div>
        ) : (
          <div
            className="cide-term__screen"
            tabIndex={0}
            role="textbox"
            aria-multiline="true"
            aria-label={t('codeModeTermScreenAria', { name: tb.name })}
            data-cursor={cursorStyle}
            data-testid={isPrimary ? 'code-terminal-output' : `code-terminal-screen-${tb.id}`}
            style={{ '--m10a-term-font': `${fontSize}px` } as CSSProperties}
            onKeyDown={(e) => handleScreenKeyDown(tb, e)}
          >
            {rows.length === 0 ? (
              <div className="cide-term__row voice-meta">
                {activeProject.rootPath} $
              </div>
            ) : (
              rows.map((row, idx) => (
                <div key={`${row.index}-${idx}`} className="cide-term__row">
                  {renderRowContent(row, handleOpenLink, t('codeModeTermOpenLinkHint'))}
                </div>
              ))
            )}
          </div>
        )}

        {(tb.state === 'exited' || tb.state === 'failed') ? (
          <div
            className="cide-term__exit"
            data-failed={tb.state === 'failed' ? 'true' : undefined}
            data-testid="code-terminal-exit-row"
          >
            <span className="voice-meta" data-testid={isPrimary ? 'code-terminal-exit-badge' : undefined}>
              {tb.error
                ? tb.error
                : t('codeModeTermExited', { code: tb.exitCode ?? 1 })}
            </span>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              icon={<RotateCcw size={13} />}
              data-testid="code-terminal-restart-btn"
              onClick={() => void handleRestartTab(tb)}
            >
              {t('codeModeTermRestart')}
            </Button>
          </div>
        ) : null}
      </div>
    );
  };

  return (
    <div
      className="code-terminal-layout cide-term"
      data-maximized={maximized ? 'true' : undefined}
      data-testid="code-terminal-panel"
    >
      {/* Multi-tab strip + split/find/maximize/settings tools */}
      <div className="cide-term__strip">
        <div className="cide-term__tabs" role="tablist" data-testid="code-terminal-tabs">
          {tabs.map((tb) => {
            const active = tb.id === activeTab?.id;
            return (
              <div
                key={tb.id}
                role="tab"
                aria-selected={active}
                className={`cide-term__tab ${active ? 'cide-term__tab--active' : ''}`.trim()}
                data-state={tb.bell ? 'bell' : tb.state}
                data-testid={`code-terminal-tab-${tb.id}`}
                onClick={() => {
                  setActiveTabId(tb.id);
                  setFocusedPane('primary');
                }}
                onDoubleClick={() => {
                  setRenamingTabId(tb.id);
                  setRenameDraft(tb.name);
                }}
              >
                <span className="cide-term__dot" aria-hidden="true" />
                {renamingTabId === tb.id ? (
                  <input
                    type="text"
                    className="cide-term__tab-input"
                    autoFocus
                    value={renameDraft}
                    data-testid="code-terminal-tab-rename-input"
                    onChange={(e) => setRenameDraft(e.target.value)}
                    onBlur={() => {
                      const clean = renameDraft.trim();
                      if (clean) {
                        setTabs((prev) =>
                          prev.map((x) => (x.id === tb.id ? { ...x, name: clean } : x)),
                        );
                      }
                      setRenamingTabId(null);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        const clean = renameDraft.trim();
                        if (clean) {
                          setTabs((prev) =>
                            prev.map((x) => (x.id === tb.id ? { ...x, name: clean } : x)),
                          );
                        }
                        setRenamingTabId(null);
                      } else if (e.key === 'Escape') {
                        setRenamingTabId(null);
                      }
                    }}
                  />
                ) : (
                  <span className="cide-term__tab-name">{tb.name}</span>
                )}
                {tabs.length > 1 ? (
                  <button
                    type="button"
                    className="cide-term__tab-close"
                    aria-label={t('close')}
                    data-testid={`code-terminal-tab-close-${tb.id}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      requestCloseTab(tb);
                    }}
                  >
                    <X size={12} />
                  </button>
                ) : null}
              </div>
            );
          })}
        </div>

        <div className="cide-term__tools">
          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('codeModeTermNew')}
            title={t('codeModeTermNew')}
            data-testid="code-terminal-new-btn"
            onClick={() => void spawnTab()}
          >
            <Plus size={14} />
          </button>

          {ptyAvailable ? (
            <>
              <button
                type="button"
                className="m10a-iconbtn"
                aria-label={t('codeModeTermSplitRight')}
                title={t('codeModeTermSplitRight')}
                aria-pressed={split === 'right'}
                data-testid="code-terminal-split-right-btn"
                onClick={() => void spawnTab({ openInSplit: 'right' })}
              >
                <Columns2 size={14} />
              </button>
              <button
                type="button"
                className="m10a-iconbtn"
                aria-label={t('codeModeTermSplitDown')}
                title={t('codeModeTermSplitDown')}
                aria-pressed={split === 'down'}
                data-testid="code-terminal-split-down-btn"
                onClick={() => void spawnTab({ openInSplit: 'down' })}
              >
                <Rows2 size={14} />
              </button>
              {split !== 'none' ? (
                <button
                  type="button"
                  className="m10a-iconbtn"
                  aria-label={t('codeModeTermUnsplit')}
                  title={t('codeModeTermUnsplit')}
                  data-testid="code-terminal-unsplit-btn"
                  onClick={() => {
                    setSplit('none');
                    setSplitTabId('');
                    setFocusedPane('primary');
                  }}
                >
                  <X size={14} />
                </button>
              ) : null}
            </>
          ) : null}

          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('codeModeTermFind')}
            title={t('codeModeTermFind')}
            aria-pressed={searchOpen}
            data-testid="code-terminal-find-btn"
            onClick={() => setSearchOpen((v) => !v)}
          >
            <Search size={14} />
          </button>

          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={maximized ? t('codeModeTermRestore') : t('codeModeTermMaximize')}
            title={maximized ? t('codeModeTermRestore') : t('codeModeTermMaximize')}
            aria-pressed={maximized}
            data-testid="code-terminal-maximize-btn"
            onClick={() => setMaximized((v) => !v)}
          >
            {maximized ? <Minimize2 size={14} /> : <Maximize2 size={14} />}
          </button>

          {ptyAvailable ? (
            <button
              type="button"
              className="m10a-iconbtn"
              aria-label={t('codeModeTermSettings')}
              title={t('codeModeTermSettings')}
              aria-expanded={settingsOpen}
              data-testid="code-terminal-settings-btn"
              onClick={() => setSettingsOpen((v) => !v)}
            >
              <Settings2 size={14} />
            </button>
          ) : null}

          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('codeModeTermCommandBar')}
            title={t('codeModeTermCommandBar')}
            aria-pressed={commandBarOpen}
            data-testid="code-terminal-command-bar-toggle"
            onClick={() => setCommandBarOpen((v) => !v)}
          >
            <Terminal size={14} />
          </button>

          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setTermEntries([]);
              if (ptyAvailable && focusedTab?.sessionId) {
                void sendPtyInput(focusedTab.sessionId, { data: '\x0c' }).catch(() => {});
              }
            }}
            data-testid="code-terminal-clear-btn"
          >
            {t('codeModeTerminalClearBtn')}
          </Button>
        </div>
      </div>

      {confirmCloseTabId ? (
        <M10aInlineConfirm
          message={t('codeModeTermKillConfirm', {
            name: tabs.find((x) => x.id === confirmCloseTabId)?.name ?? '',
          })}
          confirmLabel={t('codeModeTermCloseAnyway')}
          cancelLabel={t('cancel')}
          danger
          onConfirm={() => void actuallyCloseTab(confirmCloseTabId)}
          onCancel={() => setConfirmCloseTabId(null)}
        />
      ) : null}

      {settingsOpen && ptyAvailable ? (
        <div
          className="m10a-popover m10a-popover--end cide-term__settings"
          role="dialog"
          aria-label={t('codeModeTermSettings')}
          data-testid="code-terminal-settings"
        >
          <label className="cide-field">
            <span className="voice-meta">{t('codeModeTermShellPath')}</span>
            <input
              type="text"
              className="b-input"
              value={shellOverride}
              placeholder={t('codeModeTermShellPlaceholder')}
              data-testid="code-terminal-shell-input"
              onChange={(e) => setShellOverride(e.target.value)}
            />
          </label>
          <label className="cide-field">
            <span className="voice-meta">{t('codeModeTermFontSize')}</span>
            <input
              type="number"
              min={10}
              max={20}
              className="b-input"
              value={fontSize}
              data-testid="code-terminal-font-size-input"
              onChange={(e) => {
                const next = Math.max(10, Math.min(20, Number(e.target.value) || 13));
                setFontSize(next);
                syncVisiblePtySizes(next, split);
              }}
            />
          </label>
          <div className="cide-field">
            <span className="voice-meta">{t('codeModeTermCursorStyle')}</span>
            <SegmentedControl<TerminalCursor>
              ariaLabel={t('codeModeTermCursorStyle')}
              testIdPrefix="code-terminal-cursor"
              value={cursorStyle}
              onChange={setCursorStyle}
              options={[
                { value: 'block', label: t('codeModeTermCursorBlock') },
                { value: 'bar', label: t('codeModeTermCursorBar') },
                { value: 'underline', label: t('codeModeTermCursorUnderline') },
              ]}
            />
          </div>
          <Button variant="ghost" size="sm" onClick={() => setSettingsOpen(false)}>
            {t('close')}
          </Button>
        </div>
      ) : null}

      {searchOpen ? (
        <M10aFindBar
          query={searchQuery}
          onQueryChange={setSearchQuery}
          current={searchHitIdx}
          total={searchHits.length}
          onPrev={() =>
            setSearchHitIdx((i) => (searchHits.length ? (i - 1 + searchHits.length) % searchHits.length : 0))
          }
          onNext={() =>
            setSearchHitIdx((i) => (searchHits.length ? (i + 1) % searchHits.length : 0))
          }
          onClose={() => {
            setSearchOpen(false);
            setSearchQuery('');
            setSearchHits([]);
          }}
          placeholder={t('codeModeTermFindPlaceholder')}
          ariaLabel={t('codeModeTermFind')}
          caseSensitive={searchCase}
          onToggleCase={() => setSearchCase((v) => !v)}
          variant="sticky"
          testIdPrefix="code-terminal-search"
        />
      ) : null}

      {/* Header metadata & exec fallback banner */}
      <div className="code-terminal-header">
        <div className="code-terminal-header__cwd voice-meta">
          <span>{t('codeModeTerminalCwdLabel')}:</span>
          <code className="code-terminal-cwd-path">{activeProject.rootPath}</code>
        </div>
        <div className="code-terminal-header__actions">
          {!ptyAvailable && termEntries.length > 0 ? (
            <Chip kind={termEntries[termEntries.length - 1]!.exitCode === 0 ? 'done' : 'overdue'}>
              <span className="voice-meta" data-testid="code-terminal-exit-badge">
                {t('codeModeTerminalExitCode', {
                  code: termEntries[termEntries.length - 1]!.exitCode,
                })}
              </span>
            </Chip>
          ) : null}
        </div>
      </div>

      {!ptyAvailable ? (
        <>
          <div className="m10a-banner" data-testid="code-terminal-pty-banner">
            <SquareTerminal size={14} aria-hidden="true" />
            <span>
              {t('codeModeTermPtyUnavailable')}
              {activeTab?.error ? ` — ${activeTab.error}` : ''}
            </span>
          </div>
          {activeTab?.error ? (
            <div
              className="m10a-banner m10a-banner--danger"
              role="alert"
              data-testid="code-terminal-error"
            >
              <span>{activeTab.error}</span>
            </div>
          ) : null}

          <div className="code-terminal-log" data-testid="code-terminal-output">
            {termEntries.length === 0 ? (
              <p className="voice-meta code-terminal-empty">{t('codeModeTerminalEmpty')}</p>
            ) : (
              termEntries.map((entry) => (
                <div key={entry.id} className="code-terminal-entry">
                  <div className="code-terminal-entry__cmd">
                    <span>$ {entry.command}</span>
                    <span className="voice-meta">
                      {t('codeModeTerminalExitCode', { code: entry.exitCode })} · {entry.durationMs} ms
                    </span>
                  </div>
                  {entry.outputLines.length > 0 ? (
                    <pre className="code-terminal-entry__lines">
                      {entry.outputLines.join('\n')}
                    </pre>
                  ) : null}
                  {entry.truncated ? (
                    <div className="voice-meta code-terminal-entry__truncated">
                      {t('codeModeTerminalTruncated')}
                    </div>
                  ) : null}
                </div>
              ))
            )}
          </div>
        </>
      ) : (
        <div ref={panesContainerRef} className="cide-term__panes" data-split={split}>
          {activeTab ? renderPtyPane(activeTab, true) : null}
          {secondaryTab ? renderPtyPane(secondaryTab, false) : null}
        </div>
      )}

      {/* Command bar stays in DOM (exec fallback & quick send in PTY mode) */}
      <form
        className={`code-terminal-form ${ptyAvailable && !commandBarOpen ? 'cide-term__form--collapsed' : ''}`.trim()}
        onSubmit={(e) => void handleCommandFormSubmit(e)}
      >
        <input
          type="text"
          className="b-input code-terminal-form__input"
          value={termCommand}
          onChange={(e) => setTermCommand(e.target.value)}
          onKeyDown={handleTerminalKeyDown}
          placeholder={t('codeModeTerminalInputPlaceholder')}
          disabled={termRunning}
          data-testid="code-terminal-input"
        />
        <Button
          type="submit"
          variant="primary"
          size="sm"
          loading={termRunning}
          disabled={!termCommand.trim()}
          icon={<BrulionIcon name="play" size={13} />}
          data-testid="code-terminal-run-btn"
        >
          {t('codeModeTerminalRunBtn')}
        </Button>
      </form>
    </div>
  );
}
