import { ImageOff, Minus, Pencil, Plus, Trash2, ZoomIn, ZoomOut } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent as ReactKeyboardEvent, PointerEvent as ReactPointerEvent } from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { FlashcardOcclusion, FlashcardOcclusionMask } from '@/rpc';

/**
 * Picture occlusion cards (docs/SYNTAX.md §15 "Picture occlusion cards"): a picture with masks
 * over it, each mask a rectangle in hundredths of a per cent of the picture's width and height
 * (0–10000), so the masks stay on their places at any size the picture is drawn.
 */

/** 100 % in the units masks are kept in. */
export const FULL = 10_000;
/** The smallest mask the editor keeps (1 % a side). */
const MIN_SIDE = 100;
const MAX_GROUP = 100;

const pct = (v: number) => `${v / 100}%`;

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

/** A mask kept inside the picture with a group of 1–100. */
export function normalizeMask(m: FlashcardOcclusionMask): FlashcardOcclusionMask {
  const x = clamp(Math.round(m.x), 0, FULL - MIN_SIDE);
  const y = clamp(Math.round(m.y), 0, FULL - MIN_SIDE);
  return {
    ...m,
    group: clamp(Math.round(m.group) || 1, 1, MAX_GROUP),
    x,
    y,
    width: clamp(Math.round(m.width), MIN_SIDE, FULL - x),
    height: clamp(Math.round(m.height), MIN_SIDE, FULL - y),
  };
}

/** The rectangle between two points (in the masks' units), kept inside the picture. */
export function rectBetween(
  a: { x: number; y: number },
  b: { x: number; y: number },
): { x: number; y: number; width: number; height: number } {
  const x0 = clamp(Math.min(a.x, b.x), 0, FULL);
  const y0 = clamp(Math.min(a.y, b.y), 0, FULL);
  const x1 = clamp(Math.max(a.x, b.x), 0, FULL);
  const y1 = clamp(Math.max(a.y, b.y), 0, FULL);
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
}

/** A wiki link's or Markdown link's picture target as a notebook path (`%20` decoded). */
export function occlusionImageTarget(image: string): string {
  if (!/%[0-9a-f]{2}/i.test(image)) return image;
  try {
    return decodeURIComponent(image);
  } catch {
    return image;
  }
}

interface OcclusionPictureProps {
  occlusion: FlashcardOcclusion;
  src: string | null;
  revealed: boolean;
}

/**
 * The review side of a picture occlusion card: the masks of the card's group opaque (their hint
 * on them), the other groups' masks outlined only, and on the answer side the card's masks open
 * with their labels.
 */
export function OcclusionPicture({ occlusion, src, revealed }: OcclusionPictureProps) {
  const { t } = useI18n();
  const [zoomed, setZoomed] = useState(false);
  const [broken, setBroken] = useState(false);
  useEffect(() => {
    setBroken(false);
  }, [src]);

  if (!src || broken) {
    return (
      <div className="occlusion-missing" role="note" data-testid="occlusion-missing">
        <ImageOff size={16} aria-hidden="true" />
        <span>{t('flashcardsOcclusionMissing', { image: occlusion.image })}</span>
      </div>
    );
  }

  return (
    <div className="occlusion-review" data-testid="occlusion-review" data-zoomed={zoomed}>
      <div className="occlusion-review__tools">
        <Button
          variant="ghost"
          size="sm"
          data-testid="occlusion-zoom"
          aria-pressed={zoomed}
          icon={zoomed ? <ZoomOut size={14} /> : <ZoomIn size={14} />}
          onClick={() => setZoomed((z) => !z)}
        >
          {zoomed ? t('flashcardsOcclusionZoomOut') : t('flashcardsOcclusionZoomIn')}
        </Button>
      </div>
      <div className="occlusion-scroll">
        <div className="occlusion-stage" data-testid="occlusion-stage">
          <img
            className="occlusion-stage__img"
            src={src}
            alt={occlusion.image}
            draggable={false}
            onError={() => setBroken(true)}
          />
          {occlusion.masks.map((m, i) => {
            const active = m.group === occlusion.group;
            const kind = active ? (revealed ? 'revealed' : 'active') : 'sibling';
            return (
              <div
                key={i}
                className={`occlusion-mask occlusion-mask--${kind}`}
                data-testid={`occlusion-mask-${i}`}
                data-kind={kind}
                role={active && !revealed ? 'img' : undefined}
                aria-label={
                  active
                    ? revealed
                      ? m.label || t('flashcardsOcclusionRegion', { group: m.group })
                      : t('flashcardsOcclusionHidden', { group: m.group })
                    : t('flashcardsOcclusionSibling', { group: m.group })
                }
                style={{
                  left: pct(m.x),
                  top: pct(m.y),
                  width: pct(m.width),
                  height: pct(m.height),
                }}
              >
                {active && !revealed ? (
                  <span className="occlusion-mask__text">{m.hint || '?'}</span>
                ) : null}
                {active && revealed && m.label ? (
                  <span className="occlusion-mask__label">{m.label}</span>
                ) : null}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

type Drag =
  | { kind: 'draw'; from: { x: number; y: number }; index: number }
  | { kind: 'move'; index: number; from: { x: number; y: number }; start: FlashcardOcclusionMask }
  | { kind: 'resize'; index: number; start: FlashcardOcclusionMask };

interface OcclusionEditorProps {
  image: string;
  src: string | null;
  masks: FlashcardOcclusionMask[];
  onSave: (masks: FlashcardOcclusionMask[]) => Promise<void>;
  onClose: () => void;
}

/**
 * The editor of a picture's masks: drag over the picture to draw one, drag a mask to move it and
 * its corner to resize it; the side list sets each one's group, label and hint. "Save masks"
 * writes them into the note (`flashcards.saveOcclusion`).
 */
export function OcclusionEditor({ image, src, masks: initial, onSave, onClose }: OcclusionEditorProps) {
  const { t } = useI18n();
  const [masks, setMasks] = useState<FlashcardOcclusionMask[]>(() => initial.map((m) => ({ ...m })));
  const [selected, setSelected] = useState<number | null>(initial.length > 0 ? 0 : null);
  const [saving, setSaving] = useState(false);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const dirty = useMemo(() => JSON.stringify(masks) !== JSON.stringify(initial), [masks, initial]);

  const nextGroup = useCallback(
    (list: FlashcardOcclusionMask[]) =>
      Math.min(MAX_GROUP, list.reduce((g, m) => Math.max(g, m.group), 0) + 1),
    [],
  );

  const pointOf = useCallback((e: { clientX: number; clientY: number }) => {
    const rect = stageRef.current?.getBoundingClientRect();
    if (!rect || rect.width <= 0 || rect.height <= 0) return { x: 0, y: 0 };
    return {
      x: clamp(Math.round(((e.clientX - rect.left) / rect.width) * FULL), 0, FULL),
      y: clamp(Math.round(((e.clientY - rect.top) / rect.height) * FULL), 0, FULL),
    };
  }, []);

  const update = useCallback((index: number, patch: Partial<FlashcardOcclusionMask>) => {
    setMasks((list) => list.map((m, i) => (i === index ? { ...m, ...patch } : m)));
  }, []);

  const remove = useCallback((index: number) => {
    setMasks((list) => list.filter((_, i) => i !== index));
    setSelected(null);
  }, []);

  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const target = e.target instanceof Element ? e.target : null;
    const p = pointOf(e);
    const handle = target?.closest('[data-handle-index]');
    const maskEl = target?.closest('[data-mask-index]');
    if (handle) {
      const index = Number(handle.getAttribute('data-handle-index'));
      dragRef.current = { kind: 'resize', index, start: { ...masks[index]! } };
      setSelected(index);
    } else if (maskEl) {
      const index = Number(maskEl.getAttribute('data-mask-index'));
      dragRef.current = { kind: 'move', index, from: p, start: { ...masks[index]! } };
      setSelected(index);
    } else {
      const index = masks.length;
      const group = nextGroup(masks);
      setMasks((list) => [
        ...list,
        { group, x: p.x, y: p.y, width: 0, height: 0, label: '', hint: '' },
      ]);
      dragRef.current = { kind: 'draw', from: p, index };
      setSelected(index);
    }
    e.currentTarget.setPointerCapture?.(e.pointerId);
    e.preventDefault();
  };

  const onPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    const p = pointOf(e);
    if (drag.kind === 'draw') {
      update(drag.index, rectBetween(drag.from, p));
    } else if (drag.kind === 'move') {
      const s = drag.start;
      update(drag.index, {
        x: clamp(s.x + p.x - drag.from.x, 0, FULL - s.width),
        y: clamp(s.y + p.y - drag.from.y, 0, FULL - s.height),
      });
    } else {
      const s = drag.start;
      update(drag.index, {
        width: clamp(p.x - s.x, MIN_SIDE, FULL - s.x),
        height: clamp(p.y - s.y, MIN_SIDE, FULL - s.y),
      });
    }
  };

  const onPointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    dragRef.current = null;
    e.currentTarget.releasePointerCapture?.(e.pointerId);
    if (drag?.kind === 'draw') {
      const m = masks[drag.index];
      if (!m) return;
      if (m.width < MIN_SIDE || m.height < MIN_SIDE) {
        setSelected(null);
        setMasks(masks.filter((_, i) => i !== drag.index));
      } else {
        setMasks(masks.map((x, i) => (i === drag.index ? normalizeMask(x) : x)));
      }
    }
  };

  const addMask = () => {
    const offset = (masks.length % 5) * 400;
    setMasks([
      ...masks,
      normalizeMask({
        group: nextGroup(masks),
        x: 3500 + offset,
        y: 3500 + offset,
        width: 2000,
        height: 1200,
        label: '',
        hint: '',
      }),
    ]);
    setSelected(masks.length);
  };

  const onKeyDown = (e: ReactKeyboardEvent<HTMLElement>) => {
    if (selected === null || !masks[selected]) return;
    const target = e.target instanceof HTMLElement ? e.target : null;
    if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA')) return;
    const step = e.shiftKey ? 500 : 50;
    const m = masks[selected];
    if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      remove(selected);
    } else if (e.key === 'Escape') {
      setSelected(null);
    } else if (e.key.startsWith('Arrow')) {
      e.preventDefault();
      const dx = e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0;
      const dy = e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0;
      update(selected, {
        x: clamp(m.x + dx, 0, FULL - m.width),
        y: clamp(m.y + dy, 0, FULL - m.height),
      });
    }
  };

  const save = async () => {
    setSaving(true);
    try {
      await onSave(masks.map(normalizeMask));
    } finally {
      setSaving(false);
    }
  };

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
    <section
      className="occlusion-editor"
      data-testid="occlusion-editor"
      aria-label={t('flashcardsOcclusionEditorTitle', { image })}
      onKeyDown={onKeyDown}
    >
      <header className="occlusion-editor__head">
        <h2 className="occlusion-editor__title">{t('flashcardsOcclusionEditorTitle', { image })}</h2>
        <p className="occlusion-editor__hint">{t('flashcardsOcclusionDrawHint')}</p>
      </header>
      <div className="occlusion-editor__body">
        <div className="occlusion-scroll occlusion-editor__canvas">
          {src ? (
            <div
              ref={stageRef}
              className="occlusion-stage occlusion-stage--editing"
              data-testid="occlusion-editor-stage"
              onPointerDown={onPointerDown}
              onPointerMove={onPointerMove}
              onPointerUp={onPointerUp}
              onPointerCancel={onPointerUp}
            >
              <img className="occlusion-stage__img" src={src} alt={image} draggable={false} />
              {masks.map((m, i) => (
                <div
                  key={i}
                  className={`occlusion-mask occlusion-mask--edit${selected === i ? ' occlusion-mask--selected' : ''}`}
                  data-mask-index={i}
                  data-testid={`occlusion-edit-mask-${i}`}
                  style={{
                    left: pct(m.x),
                    top: pct(m.y),
                    width: pct(m.width),
                    height: pct(m.height),
                  }}
                >
                  <span className="occlusion-mask__group">{m.group}</span>
                  {selected === i ? (
                    <span
                      className="occlusion-mask__handle"
                      data-handle-index={i}
                      data-testid={`occlusion-handle-${i}`}
                      aria-hidden="true"
                    />
                  ) : null}
                </div>
              ))}
            </div>
          ) : (
            <div className="occlusion-missing" role="note">
              <ImageOff size={16} aria-hidden="true" />
              <span>{t('flashcardsOcclusionMissing', { image })}</span>
            </div>
          )}
        </div>
        <div className="occlusion-editor__side">
          <Button
            variant="secondary"
            size="sm"
            icon={<Plus size={14} />}
            data-testid="occlusion-add"
            onClick={addMask}
          >
            {t('flashcardsOcclusionAdd')}
          </Button>
          {masks.length === 0 ? (
            <p className="occlusion-editor__empty">{t('flashcardsOcclusionNoMasks')}</p>
          ) : (
            <ol className="occlusion-list" data-testid="occlusion-list">
              {masks.map((m, i) => (
                // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- the focus handler only selects the mask whose controls took focus; it is not an action
                <li
                  key={i}
                  className={`occlusion-list__item${selected === i ? ' occlusion-list__item--selected' : ''}`}
                  data-testid={`occlusion-row-${i}`}
                  onFocus={() => setSelected(i)}
                >
                  <div className="occlusion-list__head">
                    <button
                      type="button"
                      className="occlusion-list__select"
                      aria-pressed={selected === i}
                      onClick={() => setSelected(i)}
                    >
                      {t('flashcardsOcclusionMaskName', { index: i + 1, group: m.group })}
                    </button>
                    <Button
                      variant="ghost"
                      size="sm"
                      aria-label={t('flashcardsOcclusionDelete')}
                      title={t('flashcardsOcclusionDelete')}
                      data-testid={`occlusion-delete-${i}`}
                      icon={<Trash2 size={14} />}
                      onClick={() => remove(i)}
                    />
                  </div>
                  <label className="occlusion-field occlusion-field--group">
                    <span>{t('flashcardsOcclusionGroup')}</span>
                    <span className="occlusion-stepper">
                      <button
                        type="button"
                        aria-label="−"
                        onClick={() => update(i, { group: clamp(m.group - 1, 1, MAX_GROUP) })}
                      >
                        <Minus size={12} aria-hidden="true" />
                      </button>
                      <input
                        type="number"
                        min={1}
                        max={MAX_GROUP}
                        inputMode="numeric"
                        className="b-field"
                        data-testid={`occlusion-group-${i}`}
                        value={m.group}
                        onChange={(e) =>
                          update(i, { group: clamp(Number(e.target.value) || 1, 1, MAX_GROUP) })
                        }
                      />
                      <button
                        type="button"
                        aria-label="+"
                        onClick={() => update(i, { group: clamp(m.group + 1, 1, MAX_GROUP) })}
                      >
                        <Plus size={12} aria-hidden="true" />
                      </button>
                    </span>
                  </label>
                  <label className="occlusion-field">
                    <span>{t('flashcardsOcclusionLabel')}</span>
                    <input
                      type="text"
                      className="b-field"
                      data-testid={`occlusion-label-${i}`}
                      value={m.label}
                      onChange={(e) => update(i, { label: e.target.value })}
                    />
                  </label>
                  <label className="occlusion-field">
                    <span>{t('flashcardsOcclusionHint')}</span>
                    <input
                      type="text"
                      className="b-field"
                      data-testid={`occlusion-hint-${i}`}
                      value={m.hint}
                      onChange={(e) => update(i, { hint: e.target.value })}
                    />
                  </label>
                </li>
              ))}
            </ol>
          )}
          <div className="occlusion-editor__actions">
            <Button variant="ghost" onClick={onClose} data-testid="occlusion-cancel">
              {t('flashcardsOcclusionCancel')}
            </Button>
            <Button
              variant="primary"
              loading={saving}
              disabled={!dirty || saving}
              data-testid="occlusion-save"
              onClick={() => void save()}
            >
              {t('flashcardsOcclusionSave')}
            </Button>
          </div>
        </div>
      </div>
    </section>
  );
}

/** The pencil button that opens a card's picture in the editor. */
export function EditMasksButton({ onClick }: { onClick: () => void }) {
  const { t } = useI18n();
  return (
    <Button
      variant="ghost"
      size="sm"
      data-testid="occlusion-edit"
      icon={<Pencil size={14} />}
      onClick={onClick}
    >
      {t('flashcardsOcclusionEdit')}
    </Button>
  );
}
