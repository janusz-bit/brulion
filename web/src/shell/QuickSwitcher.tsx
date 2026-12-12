import { FilePlus2, FileText, Search, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Kbd, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { fuzzyScore } from './fuzzy';

export function QuickSwitcher() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.switcherOpen);
  const setOpen = useAppStore((s) => s.setSwitcherOpen);
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);
  const createPage = useAppStore((s) => s.createPage);
  const navigate = useAppStore((s) => s.navigate);
  const openInSplitPane = useAppStore((s) => s.openInSplitPane);

  const [query, setQuery] = useState('');
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setSelectedIndex(0);
    const rafId = requestAnimationFrame(() => inputRef.current?.focus());
    return () => cancelAnimationFrame(rafId);
  }, [open]);

  const pages = useMemo(() => {
    const all = tree?.folders.flatMap((folder) => folder.pages) ?? [];
    const trimmed = query.trim();
    if (!trimmed) return all;
    return all
      .map((page) => ({
        page,
        score: Math.max(fuzzyScore(trimmed, page.title), fuzzyScore(trimmed, page.folderName)),
      }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score)
      .map((entry) => entry.page);
  }, [tree, query]);

  const trimmedQuery = query.trim();
  const hasExactMatch = useMemo(
    () => pages.some((p) => p.title.toLowerCase() === trimmedQuery.toLowerCase()),
    [pages, trimmedQuery],
  );
  const canCreate = trimmedQuery.length > 0 && !hasExactMatch;

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  const handleOpenChosen = async (
    pageId: string,
    opts?: { newTab?: boolean; split?: boolean },
  ) => {
    setOpen(false);
    if (opts?.split) {
      await openInSplitPane(pageId);
    } else if (opts?.newTab) {
      await navigate({ destination: 'page', pageId }, { openTab: true, newTab: true });
    } else {
      await openPage(pageId);
    }
  };

  const handleCreateFromQuery = async () => {
    if (!trimmedQuery) return;
    setOpen(false);
    await createPage(trimmedQuery);
  };

  const totalItems = pages.length + (canCreate ? 1 : 0);
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const activeEl = listRef.current?.querySelector<HTMLElement>(
      `[data-switcher-index="${selectedIndex}"]`,
    );
    activeEl?.scrollIntoView?.({ block: 'nearest' });
  }, [open, selectedIndex, totalItems]);

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('shortcutSwitcher')}
      className="b-modal--palette"
    >
      <div className="palette-input-row">
        <Search size={17} style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }} />
        <input
          ref={inputRef}
          type="text"
          className="palette-input"
          placeholder={t('switcherPlaceholder')}
          aria-label={t('switcherPlaceholder')}
          aria-activedescendant={
            totalItems > 0 ? `switcher-opt-${selectedIndex}` : undefined
          }
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setSelectedIndex((prev) => (totalItems === 0 ? 0 : (prev + 1) % totalItems));
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              setSelectedIndex((prev) =>
                totalItems === 0 ? 0 : (prev - 1 + totalItems) % totalItems,
              );
            } else if (e.key === 'Enter') {
              e.preventDefault();
              if (canCreate && selectedIndex === pages.length) {
                void handleCreateFromQuery();
                return;
              }
              const chosen = pages[selectedIndex];
              if (chosen) {
                void handleOpenChosen(chosen.id, {
                  split: (e.ctrlKey || e.metaKey) && e.altKey,
                  newTab: (e.ctrlKey || e.metaKey) && !e.altKey,
                });
              } else if (canCreate) {
                void handleCreateFromQuery();
              }
            }
          }}
        />
        <Kbd className="palette-esc-kbd">Esc</Kbd>
        <button
          type="button"
          className="palette-close-btn"
          data-testid="switcher-close-btn"
          aria-label={t('close')}
          onClick={() => setOpen(false)}
        >
          <X size={18} />
        </button>
      </div>

      <div
        ref={listRef}
        className="palette-list"
        role="listbox"
        aria-label={t('shortcutSwitcher')}
      >
        {pages.length === 0 && !canCreate ? (
          <div style={{ padding: '16px 12px', color: 'var(--brulion-fg-muted)' }}>
            {t('switcherEmpty')}
          </div>
        ) : (
          <>
            {pages.length > 0 ? (
              <div className="palette-group-card">
                {pages.map((page, index) => {
                  const active = index === selectedIndex;
                  return (
                    <button
                      key={page.id}
                      id={`switcher-opt-${index}`}
                      data-switcher-index={index}
                      type="button"
                      role="option"
                      aria-selected={active}
                      className={`palette-row ${active ? 'palette-row--active' : ''}`.trim()}
                      onMouseEnter={() => setSelectedIndex(index)}
                      onClick={(e) =>
                        void handleOpenChosen(page.id, {
                          split: (e.ctrlKey || e.metaKey) && e.altKey,
                          newTab: (e.ctrlKey || e.metaKey) && !e.altKey,
                        })
                      }
                    >
                      <span className="palette-row__main">
                        <FileText size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        <span className="palette-row__text">
                          <span className="palette-row__title">{page.title}</span>
                          <span className="palette-row__desc">{page.folderName}</span>
                        </span>
                      </span>
                      <span className="voice-meta palette-row__meta">{page.updatedAt}</span>
                    </button>
                  );
                })}
              </div>
            ) : null}
            {canCreate ? (
              <div className="palette-group-card">
                <button
                  type="button"
                  role="option"
                  aria-selected={selectedIndex === pages.length}
                  className={`palette-row ${selectedIndex === pages.length ? 'palette-row--active' : ''}`.trim()}
                  data-testid="switcher-create-note-btn"
                  onMouseEnter={() => setSelectedIndex(pages.length)}
                  onClick={() => void handleCreateFromQuery()}
                >
                  <span className="palette-row__main">
                    <FilePlus2 size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                    <span className="palette-row__text">
                      <span className="palette-row__title">
                        {t('create')}: “{trimmedQuery}”
                      </span>
                      <span className="palette-row__desc">{t('newPage')}</span>
                    </span>
                  </span>
                </button>
              </div>
            ) : null}
          </>
        )}
      </div>

      <div className="palette-footer">
        <span className="voice-meta">{pages.length}</span>
        <span className="palette-footer__keys">
          <span>
            <Kbd>↑↓</Kbd> {t('paletteFooterNavigate')}
          </span>
          <span>
            <Kbd>↵</Kbd> {t('paletteFooterOpen')}
          </span>
          <span>
            <Kbd>Ctrl+↵</Kbd> Tab
          </span>
        </span>
      </div>
    </Modal>
  );
}
