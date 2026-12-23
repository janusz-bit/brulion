import { Database, FilePlus2, FileText, LayoutGrid, Search, X } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Kbd, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { fuzzyScore } from './fuzzy';
import { hasSidePanes } from './pageActions';
import { pointerMoved } from './pointerMoved';

interface SwitcherItem {
  id: string;
  title: string;
  folderName: string;
  updatedAt: string;
  kind: 'page' | 'base' | 'canvas';
}

export function QuickSwitcher() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.switcherOpen);
  const setOpen = useAppStore((s) => s.setSwitcherOpen);
  const client = useAppStore((s) => s.client);
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);
  const createPage = useAppStore((s) => s.createPage);
  const navigate = useAppStore((s) => s.navigate);
  const openInSplitPane = useAppStore((s) => s.openInSplitPane);

  const [query, setQuery] = useState('');
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [extraItems, setExtraItems] = useState<SwitcherItem[]>([]);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setSelectedIndex(0);
    const rafId = requestAnimationFrame(() => inputRef.current?.focus());
    let cancelled = false;
    if (client) {
      void Promise.all([
        client.call('bases.list', {}).catch(() => ({ bases: [] })),
        client.call('canvas.list', {}).catch(() => ({ canvases: [] })),
      ]).then(([basesRes, canvasRes]) => {
        if (cancelled) return;
        const next: SwitcherItem[] = [];
        for (const base of basesRes?.bases ?? []) {
          if (!base?.path) continue;
          next.push({
            id: base.path,
            title: base.name || base.path.replace(/\.base$/i, ''),
            folderName: base.path,
            updatedAt: '.base',
            kind: 'base',
          });
        }
        for (const canvas of canvasRes?.canvases ?? []) {
          if (!canvas?.id) continue;
          const canvasLabelPath = canvas.id.toLowerCase().endsWith('.canvas')
            ? canvas.id
            : `${canvas.title || canvas.id}.canvas`;
          next.push({
            id: canvas.id,
            title: canvas.title || canvas.id.replace(/\.canvas$/i, ''),
            folderName: canvasLabelPath,
            updatedAt: '.canvas',
            kind: 'canvas',
          });
        }
        setExtraItems(next);
      });
    } else {
      setExtraItems([]);
    }
    return () => {
      cancelled = true;
      cancelAnimationFrame(rafId);
    };
  }, [open, client]);

  const pages = useMemo<SwitcherItem[]>(() => {
    const pageItems: SwitcherItem[] = (tree?.folders.flatMap((folder) => folder.pages) ?? []).map(
      (page) => ({
        id: page.id,
        title: page.title,
        folderName: page.folderName,
        updatedAt: page.updatedAt,
        kind: 'page',
      }),
    );
    const seen = new Set(pageItems.map((item) => item.id.toLowerCase()));
    const all: SwitcherItem[] = [...pageItems];
    for (const item of extraItems) {
      if (!seen.has(item.id.toLowerCase())) {
        seen.add(item.id.toLowerCase());
        all.push(item);
      }
    }
    const trimmed = query.trim();
    if (!trimmed) return all;
    return all
      .map((page) => ({
        page,
        score: Math.max(
          fuzzyScore(trimmed, page.title),
          fuzzyScore(trimmed, page.folderName),
          fuzzyScore(trimmed, page.id),
        ),
      }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => b.score - a.score)
      .map((entry) => entry.page);
  }, [tree, extraItems, query]);

  const trimmedQuery = query.trim();
  const hasExactMatch = useMemo(() => {
    const q = trimmedQuery.toLowerCase();
    return pages.some(
      (p) =>
        p.title.toLowerCase() === q ||
        p.id.toLowerCase() === q ||
        p.folderName.toLowerCase() === q,
    );
  }, [pages, trimmedQuery]);
  const canCreate = trimmedQuery.length > 0 && !hasExactMatch;

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  const handleOpenChosen = async (
    item: SwitcherItem,
    opts?: { newTab?: boolean; split?: boolean },
  ) => {
    setOpen(false);
    if (item.kind === 'canvas') {
      await navigate(
        { destination: 'canvas', canvasId: item.id },
        opts?.newTab ? { openTab: true, newTab: true } : undefined,
      );
      return;
    }
    if (item.kind === 'base') {
      await openPage(item.id);
      return;
    }
    if (opts?.split && hasSidePanes()) {
      await openInSplitPane(item.id);
    } else if (opts?.newTab) {
      await navigate({ destination: 'page', pageId: item.id }, { openTab: true, newTab: true });
    } else {
      await openPage(item.id);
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
            // An IME composition owns its keys: Enter confirms the composed text (Chromium: `isComposing`;
            // WebKit fires the confirming Enter with `keyCode` 229 after `compositionend`).
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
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
                void handleOpenChosen(chosen, {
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
                      onMouseMove={() => {
                        if (pointerMoved()) setSelectedIndex(index);
                      }}
                      onClick={(e) =>
                        void handleOpenChosen(page, {
                          split: (e.ctrlKey || e.metaKey) && e.altKey,
                          newTab: (e.ctrlKey || e.metaKey) && !e.altKey,
                        })
                      }
                    >
                      <span className="palette-row__main">
                        {page.kind === 'base' ? (
                          <Database size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                        ) : page.kind === 'canvas' ? (
                          <LayoutGrid size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                        ) : (
                          <FileText size={16} style={{ color: 'var(--brulion-fg)', flexShrink: 0 }} />
                        )}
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
                  onMouseMove={() => {
                    if (pointerMoved()) setSelectedIndex(pages.length);
                  }}
                  onClick={() => void handleCreateFromQuery()}
                >
                  <span className="palette-row__main">
                    <FilePlus2 size={16} style={{ color: 'var(--brulion-accent)', flexShrink: 0 }} />
                    <span className="palette-row__text">
                      {/* The palette's words and quotation marks, in the UI's language. */}
                      <span className="palette-row__title">
                        {t('paletteCreateNamed', { title: trimmedQuery })}
                      </span>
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
            <Kbd>Ctrl+↵</Kbd> {t('switcherFooterNewTab')}
          </span>
        </span>
      </div>
    </Modal>
  );
}
