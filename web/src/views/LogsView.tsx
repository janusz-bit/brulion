import {
  AlertCircle,
  ArrowDown,
  ChevronRight,
  Copy,
  Download,
  Ellipsis,
  FolderOpen,
  ScrollText,
  Search,
  SlidersHorizontal,
  Trash2,
  X,
} from 'lucide-react';
import { flushSync } from 'react-dom';
import {
  Fragment,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from 'react';
import { Badge, Button, Chip, EmptyState, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  diagClearLogs,
  diagExportLogs,
  diagGetLogs,
  diagSetDetailed,
  isDesktopTauri,
  openExternalPath,
  type DiagLogEntryDto,
  type DiagLogsSnapshotDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import '@/styles/views/LogsView.css';

type SeverityFilter = 'all' | 'warnings' | 'errors';

const CATEGORY_IDS = [
  'all',
  'sync',
  'net',
  'vault',
  'index',
  'reminders',
  'io',
  'app',
  'system',
] as const;

function shortTime(ts: string): string {
  const match = ts.match(/\b(\d{2}:\d{2}:\d{2})/);
  return match ? match[1]! : ts.slice(-8);
}

function normalizeLevel(lvl: string): 'error' | 'warning' | 'info' | 'debug' {
  const lower = lvl.toLowerCase();
  if (lower === 'error' || lower === 'fatal' || lower === 'critical') return 'error';
  if (lower === 'warning' || lower === 'warn') return 'warning';
  if (lower === 'debug' || lower === 'trace') return 'debug';
  return 'info';
}

function highlightText(text: string, query: string): ReactNode {
  const q = query.trim();
  if (!q) return text;
  const escaped = q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const parts = text.split(new RegExp(`(${escaped})`, 'gi'));
  return parts.map((part, idx) =>
    part.toLowerCase() === q.toLowerCase() ? (
      <mark key={idx}>{part}</mark>
    ) : (
      <Fragment key={idx}>{part}</Fragment>
    ),
  );
}

export function LogsView({ compact = false }: { compact?: boolean }) {
  const { t, tp } = useI18n();
  const open = useAppStore((s) => s.logsOpen);
  const setOpen = useAppStore((s) => s.setLogsOpen);
  const platform = useAppStore((s) => s.platform);
  const pushToast = useAppStore((s) => s.pushToast);

  const desktopNative = isDesktopTauri(platform);

  const [snapshot, setSnapshot] = useState<DiagLogsSnapshotDto | null>(null);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [category, setCategory] = useState<string>('all');
  const [severity, setSeverity] = useState<SeverityFilter>('all');
  const [searchInput, setSearchInput] = useState('');
  const [debouncedSearch, setDebouncedSearch] = useState('');
  const [includeEarlier, setIncludeEarlier] = useState(false);
  const [expandedSeqs, setExpandedSeqs] = useState<Set<number>>(() => new Set());
  const [clearArmed, setClearArmed] = useState(false);
  const [actionsMenuOpen, setActionsMenuOpen] = useState(false);
  // Only on a low window (CSS): the filters are folded away behind the header's button.
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [pinnedBottom, setPinnedBottom] = useState(true);
  const [activeRowIdx, setActiveRowIdx] = useState<number>(0);

  const listRef = useRef<HTMLDivElement | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    const id = window.setTimeout(() => setDebouncedSearch(searchInput), 120);
    return () => window.clearTimeout(id);
  }, [searchInput]);

  const loadLogs = useCallback(async () => {
    setLoading(true);
    setLoadError(null);
    try {
      const snap = await diagGetLogs({ includeEarlier, limit: 1000 });
      setSnapshot(snap);
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : t('logsLoadError'));
    } finally {
      setLoading(false);
    }
  }, [includeEarlier, t]);

  useEffect(() => {
    if (!open) return;
    setClearArmed(false);
    setActionsMenuOpen(false);
    void loadLogs();
  }, [open, loadLogs]);

  const allEntries = useMemo(() => snapshot?.entries ?? [], [snapshot]);

  const categoryCounts = useMemo(() => {
    const counts: Record<string, number> = { all: allEntries.length };
    for (const entry of allEntries) {
      const grp = entry.group || 'app';
      counts[grp] = (counts[grp] ?? 0) + 1;
    }
    return counts;
  }, [allEntries]);

  const filteredEntries = useMemo(() => {
    const q = debouncedSearch.trim().toLowerCase();
    return allEntries.filter((entry) => {
      if (category !== 'all' && entry.group !== category && entry.category !== category) {
        return false;
      }
      const lvl = normalizeLevel(entry.level);
      if (severity === 'errors' && lvl !== 'error') return false;
      if (severity === 'warnings' && lvl !== 'error' && lvl !== 'warning') return false;
      if (
        q &&
        !entry.message.toLowerCase().includes(q) &&
        !entry.category.toLowerCase().includes(q) &&
        !entry.group.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [allEntries, category, severity, debouncedSearch]);

  const visibleEntries = useMemo(() => {
    if (filteredEntries.length <= 500) return filteredEntries;
    return filteredEntries.slice(-500);
  }, [filteredEntries]);

  const hasErrors = useMemo(
    () => allEntries.some((e) => normalizeLevel(e.level) === 'error'),
    [allEntries],
  );
  const problemCount = snapshot?.problemCount ?? 0;

  useEffect(() => {
    if (!open || !pinnedBottom) return;
    const el = listRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, [open, pinnedBottom, visibleEntries.length]);

  const catLabel = (cat: string): string => {
    switch (cat) {
      case 'all':
        return t('logsCatAll');
      case 'sync':
        return t('logsCatSync');
      case 'net':
        return t('logsCatNet');
      case 'vault':
        return t('logsCatVault');
      case 'index':
        return t('logsCatIndex');
      case 'reminders':
        return t('logsCatReminders');
      case 'io':
        return t('logsCatIo');
      case 'app':
        return t('logsCatApp');
      case 'system':
        return t('logsCatSystem');
      default:
        return cat;
    }
  };

  const levelWord = (lvl: 'error' | 'warning' | 'info' | 'debug'): string => {
    switch (lvl) {
      case 'error':
        return t('logsLevelError');
      case 'warning':
        return t('logsLevelWarning');
      case 'info':
        return t('logsLevelInfo');
      case 'debug':
        return t('logsLevelDebug');
    }
  };

  const formatEntryText = (entry: DiagLogEntryDto): string =>
    `${entry.timestamp} [${entry.level.toUpperCase()}] ${entry.category}: ${entry.message}${entry.repeat > 1 ? ` (×${entry.repeat})` : ''}`;

  const copyToClipboard = async (text: string, toastMessage: string) => {
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      }
      pushToast({ id: `logs-copy-${Date.now()}`, message: toastMessage, tone: 'success' });
    } catch {
      pushToast({ id: `logs-copy-err-${Date.now()}`, message: toastMessage, tone: 'neutral' });
    }
  };

  const handleCopyFiltered = async () => {
    const text = filteredEntries.map(formatEntryText).join('\n');
    await copyToClipboard(text, tp('logsCopiedToast', filteredEntries.length));
  };

  const handleSaveAs = async () => {
    try {
      const res = await diagExportLogs({ forClipboard: false });
      if (res.savedPath) {
        pushToast({
          id: `logs-save-${Date.now()}`,
          message: t('logsSavedToast', { path: res.savedPath }),
          tone: 'success',
        });
      } else {
        const blob = new Blob([res.text], { type: 'text/plain;charset=utf-8' });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = res.fileName || 'brulion-log.txt';
        a.click();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
        pushToast({
          id: `logs-save-${Date.now()}`,
          message: t('logsSavedToast', { path: res.fileName }),
          tone: 'success',
        });
      }
    } catch (err) {
      pushToast({
        id: `logs-save-err-${Date.now()}`,
        message: err instanceof Error ? err.message : t('logsLoadError'),
        tone: 'danger',
      });
    }
  };

  const handleToggleDetailed = async () => {
    try {
      const nextVal = !(snapshot?.detailed ?? false);
      const snap = await diagSetDetailed(nextVal);
      setSnapshot(snap);
    } catch (err) {
      pushToast({
        id: `logs-detailed-err-${Date.now()}`,
        message: err instanceof Error ? err.message : t('logsLoadError'),
        tone: 'danger',
      });
    }
  };

  const handleClearConfirm = async () => {
    try {
      const snap = await diagClearLogs();
      setSnapshot(snap);
      setClearArmed(false);
      setExpandedSeqs(new Set());
    } catch (err) {
      pushToast({
        id: `logs-clear-err-${Date.now()}`,
        message: err instanceof Error ? err.message : t('logsLoadError'),
        tone: 'danger',
      });
    }
  };

  const handleClearFilters = () => {
    setCategory('all');
    setSeverity('all');
    setSearchInput('');
    setDebouncedSearch('');
  };

  const toggleRowExpand = (seq: number) => {
    setExpandedSeqs((prev) => {
      const next = new Set(prev);
      if (next.has(seq)) next.delete(seq);
      else next.add(seq);
      return next;
    });
  };

  const handleListKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === '/' && document.activeElement !== searchRef.current) {
      event.preventDefault();
      // On a low window the filters are folded away, and a hidden field takes no focus.
      flushSync(() => setFiltersOpen(true));
      searchRef.current?.focus();
      return;
    }
    if (visibleEntries.length === 0) return;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      setActiveRowIdx((i) => Math.min(visibleEntries.length - 1, i + 1));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      setActiveRowIdx((i) => Math.max(0, i - 1));
    } else if (event.key === 'Home') {
      event.preventDefault();
      setActiveRowIdx(0);
    } else if (event.key === 'End') {
      event.preventDefault();
      setActiveRowIdx(visibleEntries.length - 1);
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'c') {
      const selected = window.getSelection()?.toString();
      if (selected && selected.length > 0) return;
      const active = visibleEntries[activeRowIdx];
      if (active) {
        event.preventDefault();
        void copyToClipboard(formatEntryText(active), t('settingsSystemCopied'));
      }
    }
  };

  const isFiltered = category !== 'all' || severity !== 'all' || debouncedSearch.trim().length > 0;
  const detailed = snapshot?.detailed ?? false;

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      onEscape={() => {
        if (searchInput.length > 0) {
          setSearchInput('');
          setDebouncedSearch('');
          return true;
        }
        return false;
      }}
      ariaLabel={t('logsTitle')}
      className="b-modal--wide b-modal--logs"
    >
      <div
        className="logs-modal"
        data-testid="logs-modal"
        data-filters-open={filtersOpen ? 'true' : 'false'}
      >
        <div className="modal-header">
          <div className="modal-header__title-group">
            <ScrollText size={16} aria-hidden="true" />
            <h2 className="modal-header__title">{t('logsTitle')}</h2>
            {problemCount > 0 ? (
              <Badge
                kind={hasErrors ? 'danger' : 'warning'}
                aria-label={tp('logsProblemCountAria', problemCount)}
                data-testid="logs-problem-badge"
              >
                {problemCount}
              </Badge>
            ) : null}
          </div>

          <div className="logs-header__controls">
            <Button
              type="button"
              variant="icon"
              size="sm"
              className="logs-filters-toggle"
              aria-label={t('logsFiltersToggle')}
              title={t('logsFiltersToggle')}
              aria-expanded={filtersOpen}
              aria-controls="logs-filters"
              aria-describedby={isFiltered ? 'logs-count' : undefined}
              data-testid="logs-filters-toggle"
              data-active={isFiltered ? 'true' : 'false'}
              icon={<SlidersHorizontal size={16} />}
              onClick={() => setFiltersOpen((v) => !v)}
            />
            {!compact ? (
              <>
                <span className="logs-detailed-toggle">
                  <span id="logs-detailed-label">{t('logsDetailed')}</span>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={detailed}
                    aria-label={t('logsDetailed')}
                    aria-labelledby="logs-detailed-label"
                    className={`b-switch ${detailed ? 'b-switch--on' : ''}`.trim()}
                    data-testid="logs-detailed-switch"
                    onClick={() => void handleToggleDetailed()}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                  </button>
                </span>

                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<Copy size={13} />}
                  data-testid="logs-copy-btn"
                  onClick={() => void handleCopyFiltered()}
                >
                  {t('logsCopy')}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  icon={<Download size={13} />}
                  data-testid="logs-save-btn"
                  onClick={() => void handleSaveAs()}
                >
                  {t('logsSaveAs')}
                </Button>
                {desktopNative && snapshot?.logDir ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    icon={<FolderOpen size={13} />}
                    data-testid="logs-open-folder-btn"
                    onClick={() => {
                      void openExternalPath(snapshot.logDir).catch((err) => {
                        pushToast({
                          id: `logs-open-dir-err-${Date.now()}`,
                          message: err instanceof Error ? err.message : t('logsLoadError'),
                          tone: 'danger',
                        });
                      });
                    }}
                  >
                    {t('logsOpenFolder')}
                  </Button>
                ) : null}
                {clearArmed ? (
                  <>
                    <Button
                      type="button"
                      variant="danger"
                      size="sm"
                      data-testid="logs-clear-confirm-btn"
                      onClick={() => void handleClearConfirm()}
                    >
                      {tp('logsClearConfirm', snapshot?.totalCount ?? allEntries.length)}
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      onClick={() => setClearArmed(false)}
                    >
                      {t('cancel')}
                    </Button>
                  </>
                ) : (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="logs-clear-danger"
                    icon={<Trash2 size={13} />}
                    data-testid="logs-clear-btn"
                    onClick={() => setClearArmed(true)}
                  >
                    {t('logsClear')}
                  </Button>
                )}
              </>
            ) : (
              <div style={{ position: 'relative' }}>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  aria-label={t('logsActionsAria')}
                  title={t('logsActionsAria')}
                  aria-expanded={actionsMenuOpen}
                  data-testid="logs-actions-btn"
                  icon={<Ellipsis size={16} />}
                  onClick={() => setActionsMenuOpen((v) => !v)}
                />
                {actionsMenuOpen ? (
                  <div
                    className="b-popover"
                    data-testid="logs-actions-menu"
                    style={{ position: 'absolute', right: 0, top: '100%', zIndex: 40, minWidth: 220 }}
                  >
                    <div className="sheet-row">
                      <span id="logs-detailed-mobile-label">{t('logsDetailed')}</span>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={detailed}
                        aria-label={t('logsDetailed')}
                        aria-labelledby="logs-detailed-mobile-label"
                        className={`b-switch ${detailed ? 'b-switch--on' : ''}`.trim()}
                        data-testid="logs-detailed-switch"
                        onClick={() => void handleToggleDetailed()}
                      >
                        <span className="b-switch__track" aria-hidden="true">
                          <span className="b-switch__thumb" />
                        </span>
                      </button>
                    </div>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      icon={<Copy size={13} />}
                      data-testid="logs-copy-btn"
                      onClick={() => {
                        setActionsMenuOpen(false);
                        void handleCopyFiltered();
                      }}
                    >
                      {t('logsCopy')}
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      icon={<Download size={13} />}
                      data-testid="logs-save-btn"
                      onClick={() => {
                        setActionsMenuOpen(false);
                        void handleSaveAs();
                      }}
                    >
                      {t('logsSaveAs')}
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      className="logs-clear-danger"
                      icon={<Trash2 size={13} />}
                      data-testid="logs-clear-btn"
                      onClick={() => {
                        setActionsMenuOpen(false);
                        void handleClearConfirm();
                      }}
                    >
                      {t('logsClear')}
                    </Button>
                  </div>
                ) : null}
              </div>
            )}

            <Button
              type="button"
              variant="icon"
              size="sm"
              aria-label={t('close')}
              title={t('close')}
              data-testid="logs-close-btn"
              icon={<X size={16} />}
              onClick={() => setOpen(false)}
            />
          </div>
        </div>

        {/* Used means open: a phone's keyboard makes the window low under the search field. */}
        <div className="logs-filters" id="logs-filters" onFocus={() => setFiltersOpen(true)}>
          <div className="logs-filters__cats" role="group" aria-label={t('logsCategoryAria')}>
            {CATEGORY_IDS.map((cat) => {
              const count = categoryCounts[cat] ?? 0;
              return (
                <Chip
                  key={cat}
                  active={category === cat}
                  ariaPressed={category === cat}
                  data-testid={`logs-cat-${cat}`}
                  onClick={() => setCategory(cat)}
                >
                  {cat !== 'all' && count > 0 ? `${catLabel(cat)} ${count}` : catLabel(cat)}
                </Chip>
              );
            })}
          </div>

          <SegmentedControl<SeverityFilter>
            role="radiogroup"
            ariaLabel={t('logsSeverityAria')}
            testIdPrefix="logs-severity"
            value={severity}
            onChange={setSeverity}
            options={[
              { value: 'all', label: t('logsSeverityAll') },
              { value: 'warnings', label: t('logsSeverityWarnings') },
              { value: 'errors', label: t('logsSeverityErrors') },
            ]}
          />

          <div className="logs-filters__search">
            <Search size={14} className="logs-filters__search-icon" aria-hidden="true" />
            <input
              ref={searchRef}
              type="search"
              className="b-field b-field--page b-field--capsule logs-filters__search-input"
              placeholder={t('logsSearchPlaceholder')}
              aria-label={t('logsSearchPlaceholder')}
              data-testid="logs-search-input"
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
            />
          </div>
        </div>

        {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG) */}
        <div
          ref={listRef}
          className="logs-list"
          role="list"
          aria-label={t('logsListAria')}
          data-testid="logs-list"
          // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a composite widget: one tab stop with its own arrow-key handling inside (WAI-ARIA APG)
          tabIndex={0}
          onKeyDown={handleListKeyDown}
          onScroll={(e) => {
            const el = e.currentTarget;
            const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
            setPinnedBottom(atBottom);
          }}
        >
          {loading && !snapshot ? (
            <div style={{ display: 'flex', justifyContent: 'center', padding: 'var(--brulion-space-6)' }}>
              <Spinner size={20} label={t('loading')} />
            </div>
          ) : loadError ? (
            <div className="settings-system-inline-error" role="alert" style={{ padding: 'var(--brulion-space-4)' }}>
              <AlertCircle size={15} aria-hidden="true" />
              <span>{loadError}</span>
              <Button type="button" variant="secondary" size="sm" onClick={() => void loadLogs()}>
                {t('retry')}
              </Button>
            </div>
          ) : visibleEntries.length === 0 ? (
            <div data-testid="logs-empty">
              <EmptyState
                message={isFiltered ? t('logsEmptyFiltered') : t('logsEmpty')}
                action={
                  isFiltered ? (
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      data-testid="logs-clear-filters-btn"
                      onClick={handleClearFilters}
                    >
                      {t('logsClearFilters')}
                    </Button>
                  ) : undefined
                }
              />
            </div>
          ) : (
            visibleEntries.map((entry, idx) => {
              const lvl = normalizeLevel(entry.level);
              const expanded = expandedSeqs.has(entry.seq);
              const detailId = `logs-detail-${entry.seq}`;
              const prev = idx > 0 ? visibleEntries[idx - 1] : null;
              const showSessionSep = entry.earlier && (!prev || !prev.earlier);

              return (
                <Fragment key={`${entry.seq}-${idx}`}>
                  {showSessionSep ? (
                    <div className="logs-session-sep">
                      {t('logsEarlierSession', { when: entry.timestamp.slice(0, 16) })}
                    </div>
                  ) : null}
                  <div
                    role="listitem"
                    className={`logs-row logs-row--${lvl}`}
                    data-testid="logs-row"
                    data-severity={lvl}
                    data-category={entry.group}
                  >
                    <button
                      type="button"
                      className="logs-row__main"
                      tabIndex={idx === activeRowIdx ? 0 : -1}
                      aria-expanded={expanded}
                      aria-controls={detailId}
                      onClick={() => {
                        setActiveRowIdx(idx);
                        toggleRowExpand(entry.seq);
                      }}
                    >
                      <time className="logs-row__time" dateTime={entry.timestamp} title={entry.timestamp}>
                        {shortTime(entry.timestamp)}
                      </time>
                      <span className="logs-row__sev">
                        <span className={`logs-sev-dot logs-sev-dot--${lvl}`} aria-hidden="true" />
                        <span className="logs-row__sev-word">{levelWord(lvl)}</span>
                      </span>
                      <span className="logs-row__cat b-chip">{catLabel(entry.group)}</span>
                      <span className="logs-row__msg">
                        {highlightText(entry.message, debouncedSearch)}
                        {entry.repeat > 1 ? ` (×${entry.repeat})` : ''}
                      </span>
                      <ChevronRight size={14} className="logs-row__chev" aria-hidden="true" />
                    </button>

                    {expanded ? (
                      <div id={detailId} className="logs-row__detail" data-testid="logs-row-detail">
                        <div className="logs-row__detail-meta">
                          <span>
                            {entry.timestamp} · {entry.category} · #{entry.seq}
                          </span>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            icon={<Copy size={12} />}
                            data-testid="logs-row-copy-btn"
                            onClick={() =>
                              void copyToClipboard(formatEntryText(entry), t('settingsSystemCopied'))
                            }
                          >
                            {t('logsRowCopy')}
                          </Button>
                        </div>
                        <div>{entry.message}</div>
                      </div>
                    ) : null}
                  </div>
                </Fragment>
              );
            })
          )}
        </div>

        {!pinnedBottom && visibleEntries.length > 0 ? (
          <div className="logs-jump-latest">
            <Button
              type="button"
              variant="secondary"
              size="sm"
              icon={<ArrowDown size={13} />}
              data-testid="logs-jump-latest-btn"
              onClick={() => {
                setPinnedBottom(true);
                if (listRef.current) {
                  listRef.current.scrollTop = listRef.current.scrollHeight;
                }
              }}
            >
              {t('logsJumpLatest')}
            </Button>
          </div>
        ) : null}

        <div className="logs-footer">
          <div id="logs-count" role="status" aria-live="polite" data-testid="logs-count">
            <span className="voice-meta">
              {tp('logsCountLine', snapshot?.totalCount ?? allEntries.length, { shown: filteredEntries.length })}
            </span>
            {' · '}
            <span>{t('logsThisSession')}</span>
            {detailed ? <span> · {t('logsDetailedHint')}</span> : null}
          </div>

          <span className="logs-detailed-toggle">
            <span id="logs-earlier-label">{t('logsIncludeEarlier')}</span>
            <button
              type="button"
              role="switch"
              aria-checked={includeEarlier}
              aria-label={t('logsIncludeEarlier')}
              aria-labelledby="logs-earlier-label"
              className={`b-switch ${includeEarlier ? 'b-switch--on' : ''}`.trim()}
              data-testid="logs-earlier-switch"
              onClick={() => setIncludeEarlier((v) => !v)}
            >
              <span className="b-switch__track" aria-hidden="true">
                <span className="b-switch__thumb" />
              </span>
            </button>
          </span>
        </div>
      </div>
    </Modal>
  );
}
