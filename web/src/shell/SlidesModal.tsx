import { ChevronLeft, ChevronRight, Grid, X } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import { resolveNoteAssetUrl } from './assetUrls';
import { InlineMarkdown } from './InlineMarkdown';

export interface SlidesModalProps {
  open: boolean;
  title: string;
  markdown: string;
  onClose: () => void;
  onNavigatePage?: (titleOrId: string) => void;
}

export function splitMarkdownSlides(raw: string): string[] {
  // Strip frontmatter if present
  let body = raw.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n?/, '');
  body = body.trim();
  if (!body) return [''];

  const lines = body.split(/\r?\n/);
  const slides: string[] = [];
  let current: string[] = [];
  let fence: { ch: string; len: number } | null = null;

  for (const line of lines) {
    const trimmed = line.trim();
    if (fence) {
      current.push(line);
      const closeMatch = new RegExp(`^${fence.ch}{${fence.len},}\\s*$`).test(trimmed);
      if (closeMatch) {
        fence = null;
      }
      continue;
    }

    const openFence = /^(`{3,}|~{3,})/.exec(trimmed);
    if (openFence) {
      const marker = openFence[1]!;
      fence = { ch: marker[0]!, len: marker.length };
      current.push(line);
      continue;
    }

    if (trimmed === '---' || trimmed === '--') {
      const chunk = current.join('\n').trim();
      if (chunk.length > 0) slides.push(chunk);
      current = [];
      continue;
    }

    current.push(line);
  }

  const tail = current.join('\n').trim();
  if (tail.length > 0) slides.push(tail);
  return slides.length > 0 ? slides : [''];
}

export function SlidesModal({
  open,
  title,
  markdown,
  onClose,
  onNavigatePage,
}: SlidesModalProps) {
  const { t } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const attachments = useAppStore((s) => s.attachments);
  const tree = useAppStore((s) => s.tree);
  const openPage = useAppStore((s) => s.openPage);

  const slides = useMemo(() => splitMarkdownSlides(markdown), [markdown]);
  const [index, setIndex] = useState(0);
  const [overview, setOverview] = useState(false);
  const overlayRef = useRef<HTMLDivElement | null>(null);
  const previousFocusRef = useRef<HTMLElement | null>(null);

  useAndroidBackHandler(open, BACK_PRIORITY.MODAL, () => {
    onClose();
    return true;
  });

  useEffect(() => {
    if (open) {
      setIndex(0);
      setOverview(false);
    }
  }, [open, markdown]);

  useEffect(() => {
    if (!open) return;
    previousFocusRef.current = document.activeElement as HTMLElement | null;
    const raf = requestAnimationFrame(() => {
      overlayRef.current?.focus();
    });
    return () => {
      cancelAnimationFrame(raf);
      previousFocusRef.current?.focus();
    };
  }, [open]);

  const resolveAssetUrl = useCallback(
    (target: string) => resolveNoteAssetUrl(target, vaultPath, attachments),
    [vaultPath, attachments],
  );

  const handleOpenLink = useCallback(
    (linkTarget: string) => {
      onClose();
      if (onNavigatePage) {
        onNavigatePage(linkTarget);
        return;
      }
      const pages = tree?.folders.flatMap((f) => f.pages) ?? [];
      const normalized = linkTarget.trim().toLowerCase();
      const match = pages.find(
        (p) => p.id === linkTarget || p.title.toLowerCase() === normalized,
      );
      if (match) {
        void openPage(match.id);
      }
    },
    [onClose, onNavigatePage, tree, openPage],
  );

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        onClose();
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      const isInteractive = Boolean(
        target &&
          (target.tagName === 'BUTTON' ||
            target.tagName === 'INPUT' ||
            target.tagName === 'TEXTAREA' ||
            target.tagName === 'SELECT' ||
            target.tagName === 'A' ||
            target.isContentEditable),
      );
      if (e.key === 'ArrowRight') {
        e.preventDefault();
        setIndex((i) => Math.min(slides.length - 1, i + 1));
      } else if (e.key === ' ') {
        if (isInteractive) return;
        e.preventDefault();
        setIndex((i) => Math.min(slides.length - 1, i + 1));
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        setIndex((i) => Math.max(0, i - 1));
      } else if (e.key.toLowerCase() === 'o') {
        if (isInteractive) return;
        e.preventDefault();
        setOverview((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [open, slides.length, onClose]);

  if (!open) return null;

  const current = slides[index] ?? '';
  const progress = slides.length > 0 ? ((index + 1) / slides.length) * 100 : 100;

  return (
    <div
      ref={overlayRef}
      tabIndex={-1}
      className="slides-overlay"
      data-testid="slides-modal"
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      <div
        className="slides-overlay__bar"
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 'var(--brulion-space-3)',
          padding: '12px 24px',
          borderBottom: '1px solid var(--brulion-border)',
          background: 'var(--brulion-bg-pane)',
        }}
      >
        <span className="slides-overlay__title" style={{ fontWeight: 600 }}>
          {title}
        </span>
        <div
          className="slides-overlay__controls"
          style={{ display: 'flex', alignItems: 'center', gap: 'var(--brulion-space-2)' }}
        >
          <span className="voice-meta">
            {index + 1} / {slides.length}
          </span>
          <Button
            variant={overview ? 'primary' : 'secondary'}
            size="sm"
            icon={<Grid size={14} />}
            onClick={() => setOverview((v) => !v)}
          >
            {t('slidesOverview')}
          </Button>
          <Button variant="secondary" size="sm" icon={<X size={14} />} onClick={onClose}>
            {t('slidesExit')}
          </Button>
        </div>
      </div>

      {overview ? (
        <div className="slides-overview">
          {slides.map((s, idx) => (
            <button
              key={idx}
              type="button"
              className={`slides-overview__card ${idx === index ? 'slides-overview__card--active' : ''}`.trim()}
              onClick={() => {
                setIndex(idx);
                setOverview(false);
              }}
            >
              <span className="voice-meta">#{idx + 1}</span>
              <div className="slides-overview__snippet">{s.slice(0, 140)}</div>
            </button>
          ))}
        </div>
      ) : (
        <div className="slides-stage">
          <button
            type="button"
            className="ofm-lightbox__nav ofm-lightbox__nav--prev"
            disabled={index === 0}
            aria-label="Previous slide"
            onClick={() => setIndex((i) => Math.max(0, i - 1))}
          >
            <ChevronLeft size={22} />
          </button>

          <article className="slides-card voice-reading">
            {current.split(/\r?\n/).map((line, li) => {
              const hMatch = /^(#{1,6})\s+(.+)$/.exec(line);
              if (hMatch) {
                const level = hMatch[1]!.length;
                return (
                  <div key={li} className={`slides-heading slides-heading--h${level}`}>
                    <InlineMarkdown
                      text={hMatch[2]!}
                      resolveAssetUrl={resolveAssetUrl}
                      onOpenLink={handleOpenLink}
                    />
                  </div>
                );
              }
              if (/^\s*[-*+]\s+/.test(line)) {
                return (
                  <div key={li} className="slides-bullet">
                    •{' '}
                    <InlineMarkdown
                      text={line.replace(/^\s*[-*+]\s+/, '')}
                      resolveAssetUrl={resolveAssetUrl}
                      onOpenLink={handleOpenLink}
                    />
                  </div>
                );
              }
              if (!line.trim()) return <div key={li} className="slides-spacer" />;
              return (
                <p key={li} className="slides-p">
                  <InlineMarkdown
                    text={line}
                    resolveAssetUrl={resolveAssetUrl}
                    onOpenLink={handleOpenLink}
                  />
                </p>
              );
            })}
          </article>

          <button
            type="button"
            className="ofm-lightbox__nav ofm-lightbox__nav--next"
            disabled={index >= slides.length - 1}
            aria-label="Next slide"
            onClick={() => setIndex((i) => Math.min(slides.length - 1, i + 1))}
          >
            <ChevronRight size={22} />
          </button>
        </div>
      )}

      <div className="slides-progress">
        <div className="slides-progress__fill" style={{ width: `${progress}%` }} />
      </div>
    </div>
  );
}
