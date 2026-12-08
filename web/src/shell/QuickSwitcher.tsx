import { FileText, Search, X } from 'lucide-react';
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

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  return (
    <Modal open={open} onClose={() => setOpen(false)} ariaLabel={t('shortcutSwitcher')}>
      <div className="palette-input-row">
        <Search size={17} style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }} />
        <input
          ref={inputRef}
          type="text"
          className="palette-input"
          placeholder={t('switcherPlaceholder')}
          aria-label={t('switcherPlaceholder')}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setSelectedIndex((prev) => (pages.length === 0 ? 0 : (prev + 1) % pages.length));
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              setSelectedIndex((prev) =>
                pages.length === 0 ? 0 : (prev - 1 + pages.length) % pages.length,
              );
            } else if (e.key === 'Enter') {
              e.preventDefault();
              const chosen = pages[selectedIndex];
              if (chosen) void openPage(chosen.id);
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

      <div className="palette-list" role="listbox" aria-label="Matching pages">
        {pages.length === 0 ? (
          <div style={{ padding: '16px 12px', color: 'var(--brulion-fg-muted)' }}>
            {t('switcherEmpty')}
          </div>
        ) : (
          pages.map((page, index) => {
            const active = index === selectedIndex;
            return (
              <button
                key={page.id}
                type="button"
                role="option"
                aria-selected={active}
                className={`palette-row ${active ? 'palette-row--active' : ''}`.trim()}
                onMouseEnter={() => setSelectedIndex(index)}
                onClick={() => void openPage(page.id)}
              >
                <span className="palette-row__main">
                  <FileText size={16} style={{ color: 'var(--brulion-fg-muted)', flexShrink: 0 }} />
                  <span className="palette-row__text">
                    <span className="palette-row__title">{page.title}</span>
                    <span className="palette-row__desc">{page.folderName}</span>
                  </span>
                </span>
                <span className="voice-meta" style={{ fontSize: 11, color: 'var(--brulion-fg-faint)' }}>
                  {page.updatedAt}
                </span>
              </button>
            );
          })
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
        </span>
      </div>
    </Modal>
  );
}
