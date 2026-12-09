import { ChevronLeft, ChevronRight, Grid, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { InlineMarkdown } from './InlineMarkdown';

export interface SlidesModalProps {
  open: boolean;
  title: string;
  markdown: string;
  onClose: () => void;
}

function splitMarkdownSlides(raw: string): string[] {
  // Strip frontmatter if present
  let body = raw.replace(/^---\r?\n[\s\S]*?\r?\n---\r?\n?/, '');
  body = body.trim();
  if (!body) return [''];
  return body
    .split(/\r?\n(?:---|--)\r?\n/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

export function SlidesModal({ open, title, markdown, onClose }: SlidesModalProps) {
  const { t } = useI18n();
  const slides = useMemo(() => splitMarkdownSlides(markdown), [markdown]);
  const [index, setIndex] = useState(0);
  const [overview, setOverview] = useState(false);

  useEffect(() => {
    if (open) {
      setIndex(0);
      setOverview(false);
    }
  }, [open, markdown]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      } else if (e.key === 'ArrowRight' || e.key === ' ') {
        e.preventDefault();
        setIndex((i) => Math.min(slides.length - 1, i + 1));
      } else if (e.key === 'ArrowLeft') {
        e.preventDefault();
        setIndex((i) => Math.max(0, i - 1));
      } else if (e.key.toLowerCase() === 'o') {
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
    <div className="slides-overlay" data-testid="slides-modal" role="dialog" aria-modal="true" aria-label={title}>
      <div className="slides-overlay__bar">
        <span className="slides-overlay__title">{title}</span>
        <div className="slides-overlay__controls">
          <span className="voice-meta">
            {index + 1} / {slides.length}
          </span>
          <Button
            variant={overview ? 'primary' : 'secondary'}
            size="sm"
            icon={<Grid size={14} />}
            onClick={() => setOverview((v) => !v)}
          >
            Grid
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
                    <InlineMarkdown text={hMatch[2]!} />
                  </div>
                );
              }
              if (/^\s*[-*+]\s+/.test(line)) {
                return (
                  <div key={li} className="slides-bullet">
                    • <InlineMarkdown text={line.replace(/^\s*[-*+]\s+/, '')} />
                  </div>
                );
              }
              if (!line.trim()) return <div key={li} className="slides-spacer" />;
              return (
                <p key={li} className="slides-p">
                  <InlineMarkdown text={line} />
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
