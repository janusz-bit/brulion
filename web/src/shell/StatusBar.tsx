import { CloudDownload, CloudOff, RefreshCw, ShieldAlert } from 'lucide-react';
import { useMemo } from 'react';
import { BrulionIcon, Kbd, Spinner } from '@/components';
import { normalizePolishCountdown } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import { isTauriRuntime, isWasmRuntime } from '@/rpc';
import { isLocalSyncProvider, useAppStore } from '@/store/appStore';
import { ExtensionSlot } from './ShellContributionItems';
import { usePwaState } from './usePwaState';

const FRONTMATTER_RE = /^---[ \t]*\r?\n(?:[\s\S]*?\r?\n)?---[ \t]*(?:\r?\n|$)/;
const THEMATIC_BREAK_RE = /^([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const TABLE_SEPARATOR_RE = /^\|?(?:[ \t]*:?-+:?[ \t]*\|)+(?:[ \t]*:?-+:?[ \t]*)?$/;
const SETEXT_UNDERLINE_RE = /^[= \t]+$/;
const PROPERTY_LINE_RE = /^[\p{L}\p{N}_.-]+::(?:[ \t]|$)/u;
const STANDALONE_BLOCK_ID_RE = /^\^[A-Za-z0-9-]+$/;
const CALLOUT_RE = /^\[![A-Za-z0-9_-]+\][+-]?[ \t]*/;
const LIST_MARKER_RE = /^(?:[-*+]|\d{1,9}[.)])(?:[ \t]+|$)/;
const CHECKBOX_RE = /^\[[^\]]\](?:[ \t]+|$)/;
const TASK_KEYWORD_RE = /^(?:TODO|LATER|NOW|DOING|DONE|WAITING|CANCELED|CANCELLED)(?:[ \t]+|$)/;
const HEADING_RE = /^#{1,6}(?:[ \t]+|$)/;
const WORD_CHAR_RE = /[\p{L}\p{N}]/u;

const graphemeSegmenter =
  typeof Intl !== 'undefined' && 'Segmenter' in Intl
    ? new Intl.Segmenter(undefined, { granularity: 'grapheme' })
    : null;

function countGraphemes(text: string): number {
  if (!text) return 0;
  if (graphemeSegmenter) {
    let count = 0;
    for (const _ of graphemeSegmenter.segment(text)) {
      count += 1;
    }
    return count;
  }
  return Array.from(text).length;
}

function stripContainers(line: string): string {
  let s = line;
  while (true) {
    s = s.replace(/^[ \t]+/, '');
    if (!s.startsWith('>')) return s;
    s = s.slice(1);
    if (s.startsWith(' ')) s = s.slice(1);
  }
}

function parseFenceOpening(line: string): { ch: string; len: number } | null {
  const match = line.match(/^(`{3,}|~{3,})(.*)$/);
  if (!match) return null;
  const marker = match[1]!;
  const rest = match[2] ?? '';
  if (marker[0] === '`' && rest.includes('`')) return null;
  return { ch: marker[0]!, len: marker.length };
}

function closesFence(line: string, fence: { ch: string; len: number }): boolean {
  let count = 0;
  while (count < line.length && line[count] === fence.ch) {
    count += 1;
  }
  return count >= fence.len && /^[ \t]*$/.test(line.slice(count));
}

function stripCommentsFromLine(
  line: string,
  state: { inPercent: boolean; inHtml: boolean },
): string {
  let out = '';
  let i = 0;
  while (i < line.length) {
    if (state.inPercent || state.inHtml) {
      const marker = state.inPercent ? '%%' : '-->';
      const end = line.indexOf(marker, i);
      if (end === -1) return out;
      i = end + marker.length;
      state.inPercent = false;
      state.inHtml = false;
      continue;
    }
    const percentIdx = line.indexOf('%%', i);
    const htmlIdx = line.indexOf('<!--', i);
    if (percentIdx === -1 && htmlIdx === -1) {
      out += line.slice(i);
      break;
    }
    const isPercent = percentIdx !== -1 && (htmlIdx === -1 || percentIdx < htmlIdx);
    const at = isPercent ? percentIdx : htmlIdx;
    out += line.slice(i, at);
    if (isPercent) {
      state.inPercent = true;
      i = at + 2;
    } else {
      state.inHtml = true;
      i = at + 4;
    }
  }
  return out;
}

function extractTableCells(row: string): string {
  const cells: string[] = [];
  let cell = '';
  for (let i = 0; i < row.length; i += 1) {
    const ch = row[i]!;
    if (ch === '\\' && row[i + 1] === '|') {
      cell += '|';
      i += 1;
    } else if (ch === '|') {
      const trimmed = cell.trim();
      if (trimmed) cells.push(trimmed);
      cell = '';
    } else {
      cell += ch;
    }
  }
  const trimmed = cell.trim();
  if (trimmed) cells.push(trimmed);
  return cells.join(' ');
}

function stripInlineMarkdown(text: string): string {
  let out = text
    // Embeds & images
    .replace(/!\[\[[^\]\n]*\]\]|!\[[^\]\n]*\]\([^)\n]*\)/g, '')
    // Block refs & footnotes
    .replace(/\(\([A-Za-z0-9-]+\)\)|\[\^[^\s\]]+\]:?/g, '')
    // Autolinks
    .replace(/<((?:[A-Za-z][A-Za-z0-9+.-]*:|www\.)[^>\s]+)>/g, '$1')
    // HTML tags
    .replace(/<\/?[A-Za-z][A-Za-z0-9-]*(?:\s[^>\n]*)?\/?>/g, '')
    // Wikilinks [[target|label]] -> label, [[target]] -> target
    .replace(/\[\[([^\]|\n]+)\|([^\]\n]+)\]\]/g, '$2')
    .replace(/\[\[([^\]\n]+)\]\]/g, '$1')
    // Markdown links [label](url) -> label
    .replace(/\[([^\]\n]+)\]\([^)\n]*\)/g, '$1')
    // Inline code spans
    .replace(/`+([^`\n]+)`+/g, '$1')
    // Emphasis, strikethrough, highlight markers
    .replace(/(\*\*|__|~~|==)(?=\S)(.+?)(?<=\S)\1/g, '$2')
    .replace(/(^|[\s([{"'„])([*_])(?=\S)([^*\n_]+?)(?<=\S)\2(?=$|[\s)\]}"'”.,!?;:])/g, '$1$3')
    // Markdown backslash escapes
    .replace(/\\([!-/:-@[-`{-~])/g, '$1');
  out = out.replace(/[ \t]+/g, ' ');
  return out;
}

function countFallbackMarkdownDetailed(content: string): {
  words: number;
  chars: number;
  noSpaces: number;
} {
  const withoutBom = content.startsWith('\uFEFF') ? content.slice(1) : content;
  const body = withoutBom.replace(FRONTMATTER_RE, '');
  const visibleLines: string[] = [];
  let fence: { ch: string; len: number } | null = null;
  let inMath = false;
  const commentState = { inPercent: false, inHtml: false };

  for (const rawLine of body.split('\n')) {
    const raw = rawLine.endsWith('\r') ? rawLine.slice(0, -1) : rawLine;
    const inner = stripContainers(raw);
    if (fence) {
      if (closesFence(inner, fence)) fence = null;
      continue;
    }
    if (inMath) {
      if (inner.trim() === '$$') inMath = false;
      continue;
    }
    const withoutComments = stripCommentsFromLine(raw, commentState);
    let line = stripContainers(withoutComments);
    const bodyAfterList = line.replace(LIST_MARKER_RE, '');
    const opening = parseFenceOpening(bodyAfterList);
    if (opening) {
      fence = opening;
      continue;
    }
    const trimmedBody = bodyAfterList.trim();
    if (trimmedBody === '$$') {
      inMath = true;
      continue;
    }
    if (trimmedBody.length >= 4 && trimmedBody.startsWith('$$') && trimmedBody.endsWith('$$')) {
      continue;
    }
    if (
      !line ||
      THEMATIC_BREAK_RE.test(line) ||
      TABLE_SEPARATOR_RE.test(line) ||
      SETEXT_UNDERLINE_RE.test(line)
    ) {
      continue;
    }
    if (line.startsWith('|')) {
      line = extractTableCells(line);
    } else {
      line = line.replace(CALLOUT_RE, '');
      const listMatch = line.match(LIST_MARKER_RE);
      const isListItem = Boolean(listMatch);
      if (listMatch) {
        line = line.slice(listMatch[0].length);
      }
      if (PROPERTY_LINE_RE.test(line) || STANDALONE_BLOCK_ID_RE.test(line.trim())) {
        continue;
      }
      if (isListItem) {
        line = line.replace(CHECKBOX_RE, '').replace(TASK_KEYWORD_RE, '');
      }
      line = line.replace(HEADING_RE, '');
    }
    const cleaned = stripInlineMarkdown(line).trim();
    if (cleaned) {
      visibleLines.push(cleaned);
    }
  }

  let words = 0;
  let chars = 0;
  let noSpaces = 0;
  for (const line of visibleLines) {
    chars += countGraphemes(line);
    noSpaces += countGraphemes(line.replace(/\s+/g, ''));
    // Keep thousands-grouping NBSP/thin spaces between digits inside a single word token.
    const wordNormalized = line.replace(/(\d)[\u00A0\u202F\u2007\u2009](?=\d)/g, '$1');
    for (const token of wordNormalized.split(/[\s\u200B]+/)) {
      if (token && WORD_CHAR_RE.test(token)) {
        words += 1;
      }
    }
  }
  return { words, chars, noSpaces };
}

/**
 * Fallback Markdown/frontmatter-aware word & character counter mirroring Rust's
 * `brulion_stats::count_markdown` before `stats.summary` arrives from the backend.
 */
export function countFallbackMarkdownStats(content: string): { words: number; chars: number } {
  const { words, chars } = countFallbackMarkdownDetailed(content);
  return { words, chars };
}

/**
 * Obsidian-compatible full-document word counter: strips optional BOM and YAML frontmatter,
 * then counts whitespace-separated tokens holding at least one letter or digit (including
 * tables, code blocks, and Mermaid diagrams).
 */
export function countFullDocumentWords(content: string): number {
  const withoutBom = content.startsWith('\uFEFF') ? content.slice(1) : content;
  const body = withoutBom.replace(FRONTMATTER_RE, '');
  let words = 0;
  for (const token of body.split(/[\s\u200B]+/)) {
    if (token && WORD_CHAR_RE.test(token)) {
      words += 1;
    }
  }
  return words;
}

export function StatusBar() {
  const { t, tp } = useI18n();
  const syncStatus = useAppStore((s) => s.syncStatus);
  const syncProgress = useAppStore((s) => s.syncProgress);
  const syncPendingDeletions = useAppStore((s) => s.syncPendingDeletions);
  const conflicts = useAppStore((s) => s.conflicts);
  const upcomingReminder = useAppStore((s) => s.upcomingReminder);
  const waitingAgents = useAppStore((s) => s.waitingAgentsCount);
  const runningAgents = useAppStore((s) => s.runningAgentsCount);
  const totalPages = useAppStore((s) => s.tree?.totalPages ?? 0);
  const activePage = useAppStore((s) => s.activePage);
  const activePageStats = useAppStore((s) => s.activePageStats);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const openTasks = useAppStore((s) => s.taskCounts.open);
  const unreadNotifications = useAppStore((s) => s.notificationsUnreadCount);
  const notificationsOpen = useAppStore((s) => s.notificationsOpen);
  const lockEnabled = useAppStore((s) => s.lockStatus.enabled);
  const pinConfigured = useAppStore((s) => s.lockStatus.pinConfigured);
  const vimModeEnabled = useAppStore((s) => s.vimModeEnabled);
  const vimStatusText = useAppStore((s) => s.vimStatusText);
  const vimCommandBuffer = useAppStore((s) => s.vimCommandBuffer);
  const triggerSync = useAppStore((s) => s.triggerSync);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const setSyncDeletionGuardOpen = useAppStore((s) => s.setSyncDeletionGuardOpen);
  const navigate = useAppStore((s) => s.navigate);
  const setPaletteOpen = useAppStore((s) => s.setPaletteOpen);
  const setSwitcherOpen = useAppStore((s) => s.setSwitcherOpen);
  const setShortcutsOpen = useAppStore((s) => s.setShortcutsOpen);
  const setConflictModalOpen = useAppStore((s) => s.setConflictModalOpen);
  const setNotificationsOpen = useAppStore((s) => s.setNotificationsOpen);
  const openMaintenanceTab = useAppStore((s) => s.openMaintenanceTab);
  const setAppLockModalOpen = useAppStore((s) => s.setAppLockModalOpen);
  const lockVault = useAppStore((s) => s.lockVault);
  const toggleVimMode = useAppStore((s) => s.toggleVimMode);
  const setThemePagesModalOpen = useAppStore((s) => s.setThemePagesModalOpen);
  const pwa = usePwaState();
  const isBrowserRuntime = !isTauriRuntime() && isWasmRuntime();
  const pwaPillState: 'update' | 'offline' | 'cached' | null = !isBrowserRuntime
    ? null
    : pwa.updateWaiting
      ? 'update'
      : pwa.offline
        ? 'offline'
        : pwa.cacheReady
          ? 'cached'
          : null;

  const pageCounts = useMemo(() => {
    if (activeDestination !== 'page' || !activePage) return null;
    const rawContent = activePage.content ?? '';
    const fullWords = countFullDocumentWords(rawContent);
    if (activePageStats && activePageStats.pageId === activePage.id) {
      return {
        words: activePageStats.words,
        chars: activePageStats.characters,
        noSpaces: activePageStats.charactersNoSpaces,
        totalWords: Math.max(activePageStats.words, fullWords),
      };
    }
    const fallback = countFallbackMarkdownDetailed(rawContent);
    return {
      words: fallback.words,
      chars: fallback.chars,
      noSpaces: fallback.noSpaces,
      totalWords: Math.max(fallback.words, fullWords),
    };
  }, [activeDestination, activePage, activePageStats]);

  const isSyncing = syncStatus.state === 'syncing' || Boolean(syncProgress?.running);
  const totalConflicts = Math.max(0, syncStatus.conflictCount, conflicts.length);
  const hasConflicts = totalConflicts > 0;
  const isLocalProvider = isLocalSyncProvider(syncStatus.provider);
  const syncProgressPct =
    syncProgress && syncProgress.total > 0
      ? Math.min(100, Math.round((syncProgress.done / syncProgress.total) * 100))
      : null;

  const syncLabel = isSyncing
    ? t('syncSyncing')
    : syncStatus.state === 'offline'
      ? t('syncOffline')
      : syncStatus.state === 'local' || (syncStatus.state === 'conflict' && isLocalProvider)
        ? t('syncLocal')
        : t('syncSynced');

  return (
    <footer className="shell-statusbar" data-testid="status-bar">
      <div className="shell-statusbar__group">
        <div
          className={`shell-statusbar__sync-cluster ${hasConflicts ? 'shell-statusbar__sync-cluster--conflict' : ''}`.trim()}
          data-testid="statusbar-sync-cluster"
        >
          <button
            type="button"
            className={`shell-statusbar__item ${isSyncing ? 'shell-statusbar__item--syncing' : ''}`.trim()}
            data-testid="statusbar-sync-btn"
            aria-label={
              isSyncing && syncProgress && syncProgress.total > 0
                ? t('statusbarSyncProgressAria', {
                    done: syncProgress.done,
                    total: syncProgress.total,
                  })
                : undefined
            }
            onClick={() => {
              if (isSyncing) {
                void openSettingsSection('sync');
              } else {
                void triggerSync();
              }
            }}
            title={
              isSyncing && syncProgress
                ? `${syncProgress.phase}${syncProgress.path ? ` · ${syncProgress.path}` : ''}`
                : syncStatus.provider
            }
          >
            {isSyncing ? (
              <Spinner size={11} />
            ) : (
              <span
                className={`status-dot ${
                  syncStatus.state === 'offline'
                    ? 'status-dot--offline'
                    : hasConflicts
                      ? 'status-dot--conflict'
                      : ''
                }`.trim()}
                aria-hidden="true"
              />
            )}
            <span>{syncLabel}</span>
            {isSyncing && syncProgress && syncProgress.total > 0 ? (
              <span
                className="voice-meta shell-statusbar__sync-count"
                data-testid="statusbar-sync-progress"
              >
                {syncProgress.done}/{syncProgress.total}
              </span>
            ) : (
              <span className="voice-meta">{syncStatus.lastSyncedAt}</span>
            )}
            {isSyncing ? (
              <span
                className="shell-statusbar__sync-line"
                aria-hidden="true"
                style={{ width: `${syncProgressPct ?? 35}%` }}
              />
            ) : null}
          </button>

          {hasConflicts ? (
            <button
              type="button"
              className="shell-statusbar__item shell-statusbar__item--conflict"
              data-testid="statusbar-conflicts-btn"
              onClick={() => setConflictModalOpen(true)}
              aria-label={t('conflictsOpenResolver')}
              title={`${t('conflictsOpenResolver')} · ${tp('syncConflict', totalConflicts)}`}
            >
              <BrulionIcon name="file-diff" size={13} />
              <span>{tp('syncConflict', totalConflicts)}</span>
            </button>
          ) : null}
        </div>

        {syncPendingDeletions.length > 0 ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--guard"
            data-testid="statusbar-sync-guard-btn"
            aria-label={t('statusbarSyncPausedAria')}
            onClick={() => setSyncDeletionGuardOpen(true)}
          >
            <ShieldAlert size={13} aria-hidden="true" />
            <span>{t('statusbarSyncPaused')}</span>
          </button>
        ) : null}

        {pwaPillState ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--pwa"
            data-state={pwaPillState}
            data-testid="statusbar-pwa-pill"
            aria-label={
              pwaPillState === 'update'
                ? t('pwaPillUpdateAria')
                : pwaPillState === 'offline'
                  ? t('pwaPillOfflineAria')
                  : t('pwaPillCachedAria')
            }
            title={
              pwaPillState === 'update'
                ? t('pwaPillUpdateAria')
                : pwaPillState === 'offline'
                  ? t('pwaPillOfflineAria')
                  : t('pwaPillCachedAria')
            }
            onClick={() => void openSettingsSection('system')}
          >
            {pwaPillState === 'update' ? (
              <>
                <RefreshCw size={13} aria-hidden="true" />
                <span>{t('pwaPillUpdate')}</span>
              </>
            ) : pwaPillState === 'offline' ? (
              <>
                <CloudOff size={13} aria-hidden="true" />
                <span>{t('pwaPillOffline')}</span>
              </>
            ) : (
              <CloudDownload size={13} aria-hidden="true" />
            )}
          </button>
        ) : null}

        {upcomingReminder ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--reminder"
            onClick={() => void navigate({ destination: 'calendar' })}
          >
            <BrulionIcon name="alarm-clock" size={13} />
            <span className="voice-meta">{upcomingReminder.time}</span>
            <span>{normalizePolishCountdown(upcomingReminder.countdown)}</span>
          </button>
        ) : null}

        {waitingAgents > 0 || runningAgents > 0 ? (
          <button
            type="button"
            className="shell-statusbar__item shell-statusbar__item--agent"
            onClick={() => void navigate({ destination: 'agents' })}
          >
            {runningAgents > 0 ? <Spinner size={11} /> : <BrulionIcon name="sparkles" size={13} />}
            <span>
              {waitingAgents > 0
                ? t('statusAgentWaiting', { count: waitingAgents })
                : t('statusAgentRunning', { count: runningAgents })}
            </span>
          </button>
        ) : null}
      </div>

      <div className="shell-statusbar__group">
        <ExtensionSlot slot="statusbar" />
        <button
          type="button"
          className={`shell-statusbar__item ${vimModeEnabled ? 'shell-statusbar__item--vim' : ''}`.trim()}
          data-testid="statusbar-vim-btn"
          aria-pressed={vimModeEnabled}
          aria-label={t('vimToggleAria')}
          title={t('vimToggleAria')}
          onClick={() => void toggleVimMode()}
        >
          <BrulionIcon name="terminal" size={12} />
          <span className="voice-meta">
            {vimModeEnabled
              ? `VIM ${vimStatusText}${vimCommandBuffer ? ` ${vimCommandBuffer}` : ''}`
              : 'VIM'}
          </span>
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-themes-btn"
          aria-label={t('themePagesOpenAria')}
          title={t('themePagesTitle')}
          onClick={() => setThemePagesModalOpen(true)}
        >
          <BrulionIcon name="palette" size={13} />
        </button>
        {pageCounts ? (
          <span
            className="shell-statusbar__metric"
            data-testid="statusbar-word-count"
            title={t('statsBreakdownTooltip', {
              prose: pageCounts.words,
              total: pageCounts.totalWords,
              noSpaces: pageCounts.noSpaces,
            })}
          >
            {t('lifecycleStatsPagePill', {
              words: pageCounts.words,
              chars: pageCounts.chars,
              minutes: 0,
            })
              .split(' · ')
              .slice(0, 2)
              .join(' · ')}
          </span>
        ) : null}
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-stats-btn"
          onClick={() => void openMaintenanceTab('stats')}
          aria-label={t('lifecycleMaintenanceTabStats')}
        >
          <span className="shell-statusbar__metric">{t('statusPagesCount', { count: totalPages })}</span>
        </button>
        <span className="shell-statusbar__metric">{t('statusTasksCount', { count: openTasks })}</span>
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-maintenance-btn"
          onClick={() => void openMaintenanceTab('backups')}
          aria-label={t('lifecycleMaintenanceOpenAria')}
          title={t('lifecycleMaintenanceTitle')}
        >
          <BrulionIcon name="hard-drive" size={13} />
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          onClick={() => setSwitcherOpen(true)}
          aria-label={t('quickOpen')}
        >
          <Kbd>Ctrl+O</Kbd>
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          onClick={() => setPaletteOpen(true)}
          aria-label={t('shortcutPalette')}
        >
          <Kbd>Ctrl+K</Kbd>
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-shortcuts-btn"
          onClick={() => setShortcutsOpen(true)}
          aria-label={t('shortcutsOpenAria')}
        >
          <Kbd>?</Kbd>
        </button>
        <button
          type="button"
          className={`shell-statusbar__item ${unreadNotifications > 0 ? 'shell-statusbar__item--notif' : ''}`.trim()}
          data-testid="statusbar-notifications-btn"
          aria-label={t('notificationsOpenAria')}
          aria-expanded={notificationsOpen}
          onClick={() => setNotificationsOpen(!notificationsOpen)}
        >
          <BrulionIcon name="bell" size={13} />
          {unreadNotifications > 0 ? (
            <span
              className="shell-statusbar__notif-count voice-meta"
              data-testid="statusbar-notifications-badge"
            >
              {unreadNotifications}
            </span>
          ) : null}
        </button>
        <button
          type="button"
          className="shell-statusbar__item"
          data-testid="statusbar-applock-settings-btn"
          aria-label={t('appLockOpenAria')}
          title={t('appLockOpenAria')}
          onClick={() => setAppLockModalOpen(true)}
        >
          <BrulionIcon
            name="shield-check"
            size={13}
            style={pinConfigured ? { color: 'var(--brulion-accent)' } : undefined}
          />
        </button>
        {lockEnabled ? (
          <button
            type="button"
            className="shell-statusbar__item"
            data-testid="statusbar-lock-btn"
            aria-label={t('lockStatusBarAria')}
            title={t('lockStatusBarAria')}
            onClick={() => void lockVault()}
          >
            <BrulionIcon name="lock" size={13} />
          </button>
        ) : null}
      </div>
    </footer>
  );
}
