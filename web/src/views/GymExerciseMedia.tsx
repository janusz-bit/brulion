import { ChevronLeft, ChevronRight, ExternalLink, FileX, Film, ImageOff, Pause, Play, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Button, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  evictGymPhotoMemoryUrl,
  gymPhotoCacheResolve,
  isGymPhotoCacheAvailable,
  openExternalUrl,
  safePinnedExercisePhotoUrl,
  type GymMediaDto,
} from '@/rpc';
import { resolveNoteAssetUrl } from '@/shell/assetUrls';
import { canPlayEmbeddedMedia } from '@/shell/MediaEmbedTiles';
import { isPrivateHost, parseWebPictureUrl } from '@/shell/webPictures';
import { useAppStore } from '@/store/appStore';

/** How long one frame of the start ↔ end preview stays, in ms. */
export const GYM_MEDIA_ANIMATION_MS = 900;

/** An `https://` address, parsed: anything else (`javascript:`, `data:`, `http:`) is refused. */
export function safeHttpsUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  try {
    const url = new URL(trimmed);
    if (url.protocol !== 'https:' || !url.hostname || url.username || url.password) return null;
    return url.toString();
  } catch {
    return null;
  }
}

/** A notebook path the backend resolved: never a scheme, an absolute path or a `..` step. */
export function safeNotebookPath(raw: string): string | null {
  const path = raw.trim().replace(/\\/g, '/');
  if (!path || /^[a-z][a-z0-9+.-]*:/i.test(path) || path.startsWith('/') || path.startsWith('~')) {
    return null;
  }
  if (path.split('/').some((part) => part === '..')) return null;
  return path;
}

/** Text compared the way the backend's `fold_key` does it: lower case, no diacritics. */
export function foldName(text: string): string {
  return text
    .normalize('NFD')
    .replace(/\p{M}+/gu, '')
    .replace(/ł/g, 'l')
    .replace(/Ł/g, 'l')
    .toLowerCase()
    .replace(/\s+/g, ' ')
    .trim();
}

export interface ExerciseMediaNote {
  name: string;
  catalogId?: string;
  aliases?: string[];
  media: GymMediaDto[];
}

/**
 * The media of an exercise from `gym.summary`'s exercise notes: the note named as the exercise
 * (or one of its aliases), else the note that names its catalog id (`katalog::`).
 */
export function findExerciseNoteMedia(
  notes: ExerciseMediaNote[] | undefined,
  names: string[],
  catalogId?: string,
): GymMediaDto[] {
  if (!notes || notes.length === 0) return [];
  const keys = new Set(names.map(foldName).filter(Boolean));
  const byName = notes.find(
    (n) => keys.has(foldName(n.name)) || (n.aliases ?? []).some((a) => keys.has(foldName(a))),
  );
  if (byName) return byName.media;
  if (catalogId) {
    const byId = notes.find((n) => n.catalogId === catalogId);
    if (byId) return byId.media;
  }
  return [];
}

interface LightboxItem {
  key: string;
  src: string;
  alt: string;
}

type Translate = ReturnType<typeof useI18n>['t'];

/** "Start" / "End" for the catalog's two frames, "Frame n" otherwise. */
function frameLabelOf(t: Translate, count: number, idx: number): string {
  if (count === 2) return idx === 0 ? t('gymMediaStart') : t('gymMediaEnd');
  return t('gymMediaFrame', { n: idx + 1 });
}

export interface ExerciseMediaProps {
  /** The exercise's name: alt texts and labels. */
  name: string;
  /** The catalog's free-exercise-db frames (start, end). */
  pictures?: string[];
  /** Photos, videos and links of the exercise note. */
  media?: GymMediaDto[];
  /** The smaller look inside an active workout's exercise row. */
  compact?: boolean;
  testIdPrefix: string;
}

/**
 * An exercise's photos and videos: the catalog's start and end frames with a start ↔ end toggle,
 * an animated preview and a lightbox, then the exercise note's photos, videos, links and missing
 * files. Remote pictures are `https://` only and wait for consent while the notebook's "Show
 * pictures from the web" is off; notebook files go through the vault asset URL mechanism.
 */
export function ExerciseMedia({
  name,
  pictures = [],
  media = [],
  compact = false,
  testIdPrefix,
}: ExerciseMediaProps) {
  const { t } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const attachments = useAppStore((s) => s.attachments);
  const webPicturesShown = useAppStore((s) => s.settings?.webPicturesShown === true);
  const [webConsent, setWebConsent] = useState(false);
  const [allowedPrivateUrls, setAllowedPrivateUrls] = useState<Set<string>>(() => new Set());
  const webAllowed = webPicturesShown || webConsent;
  const isNoteImageAllowed = (url: string, privateHost: boolean) =>
    privateHost ? allowedPrivateUrls.has(url) : webAllowed;

  const frames = useMemo(
    () =>
      pictures
        .map(safePinnedExercisePhotoUrl)
        .filter((u): u is string => u !== null)
        .slice(0, 8),
    [pictures],
  );
  const framesKey = frames.join('\n');
  const usePhotoCache = isGymPhotoCacheAvailable();
  const [frame, setFrame] = useState(0);
  const [animating, setAnimating] = useState(false);
  const [failed, setFailed] = useState<Set<string>>(() => new Set());
  const [resolvedFrames, setResolvedFrames] = useState<Record<string, string>>({});
  const [lightbox, setLightbox] = useState<number | null>(null);
  const [playing, setPlaying] = useState<Set<string>>(() => new Set());
  // A WebView without a media backend gets no `<video>` at all: loading a file there ends the
  // page's process (`canPlayEmbeddedMedia`). Its videos are listed as ones that cannot be played.
  const canPlay = canPlayEmbeddedMedia();

  useEffect(() => {
    if (!webAllowed || !usePhotoCache || frames.length === 0) return;
    let cancelled = false;
    for (const rawUrl of frames) {
      void gymPhotoCacheResolve(rawUrl, true).then((res) => {
        if (cancelled) return;
        if (res.ok && res.src) {
          setResolvedFrames((prev) =>
            prev[rawUrl] === res.src ? prev : { ...prev, [rawUrl]: res.src! },
          );
        } else {
          setFailed((prev) => {
            if (prev.has(rawUrl)) return prev;
            const next = new Set(prev);
            next.add(rawUrl);
            return next;
          });
        }
      });
    }
    return () => {
      cancelled = true;
    };
  }, [webAllowed, usePhotoCache, framesKey]);

  useEffect(() => {
    if (!animating || frames.length < 2) return;
    const id = window.setInterval(
      () => setFrame((f) => (f + 1) % frames.length),
      GYM_MEDIA_ANIMATION_MS,
    );
    return () => window.clearInterval(id);
  }, [animating, frames.length]);

  const markFailed = (src: string) =>
    setFailed((prev) => {
      if (prev.has(src)) return prev;
      const next = new Set(prev);
      next.add(src);
      return next;
    });

  const frameLabel = (idx: number): string => frameLabelOf(t, frames.length, idx);

  const noteItems = useMemo(
    () =>
      media.flatMap((item) => {
        if (item.missing) {
          return [{ item, url: null as string | null, privateHost: false, host: '' }];
        }
        if (item.remote) {
          const url = safeHttpsUrl(item.src);
          if (!url) {
            return [{ item, url: null as string | null, privateHost: false, host: '' }];
          }
          const parsed = parseWebPictureUrl(url);
          return [
            {
              item,
              url,
              privateHost: parsed ? isPrivateHost(parsed.hostname) : false,
              host: parsed?.host ?? item.label,
            },
          ];
        }
        const path = safeNotebookPath(item.src);
        if (!path) return [];
        return [
          {
            item,
            url: resolveNoteAssetUrl(path, vaultPath, attachments),
            privateHost: false,
            host: '',
          },
        ];
      }),
    [media, vaultPath, attachments],
  );

  const hasRemoteImages =
    frames.length > 0 ||
    noteItems.some(
      ({ item, url, privateHost }) =>
        item.remote && item.kind === 'image' && Boolean(url) && !privateHost,
    );

  const lightboxItems: LightboxItem[] = useMemo(() => {
    const out: LightboxItem[] = [];
    if (webAllowed) {
      frames.forEach((rawUrl, idx) => {
        const displaySrc = usePhotoCache ? resolvedFrames[rawUrl] : rawUrl;
        if (displaySrc && !failed.has(rawUrl)) {
          out.push({
            key: rawUrl,
            src: displaySrc,
            alt: `${name}: ${frameLabelOf(t, frames.length, idx)}`,
          });
        }
      });
    }
    for (const { item, url, privateHost } of noteItems) {
      if (item.kind !== 'image' || !url || failed.has(url)) continue;
      if (item.remote && !isNoteImageAllowed(url, privateHost)) continue;
      out.push({ key: url, src: url, alt: `${name}: ${item.label}` });
    }
    return out;
  }, [
    frames,
    resolvedFrames,
    usePhotoCache,
    noteItems,
    failed,
    webAllowed,
    allowedPrivateUrls,
    name,
    t,
  ]);

  const openLightboxAt = (key: string) => {
    const idx = lightboxItems.findIndex((i) => i.key === key);
    if (idx >= 0) setLightbox(idx);
  };

  if (frames.length === 0 && noteItems.length === 0) return null;

  const currentFrame = frames[Math.min(frame, frames.length - 1)];
  const currentDisplaySrc = currentFrame
    ? usePhotoCache
      ? resolvedFrames[currentFrame]
      : currentFrame
    : undefined;
  const currentFailed = currentFrame ? failed.has(currentFrame) : false;
  const allFramesFailed = frames.length > 0 && frames.every((f) => failed.has(f));
  const shown = lightbox !== null ? lightboxItems[lightbox] : undefined;

  return (
    <div
      className={`gym-media ${compact ? 'gym-media--compact' : ''}`.trim()}
      data-testid={testIdPrefix}
    >
      {hasRemoteImages && !webAllowed ? (
        <div className="gym-media__web-off" data-testid={`${testIdPrefix}-web-off`}>
          <ImageOff size={16} aria-hidden="true" />
          <span>{t('gymMediaWebOff')}</span>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid={`${testIdPrefix}-web-load`}
            onClick={() => setWebConsent(true)}
          >
            {t('gymMediaWebLoad')}
          </Button>
        </div>
      ) : null}

      {frames.length > 0 && webAllowed ? (
        <figure className="gym-media__frames" data-testid={`${testIdPrefix}-frames`}>
          {currentFrame && currentDisplaySrc && !currentFailed ? (
            <button
              type="button"
              className="gym-media__frame-btn"
              data-testid={`${testIdPrefix}-frame-open`}
              aria-label={t('gymMediaOpenLarge', { name: `${name}, ${frameLabel(frame)}` })}
              onClick={() => openLightboxAt(currentFrame)}
            >
              <img
                className="gym-media__frame-img"
                src={currentDisplaySrc}
                alt={`${name}: ${frameLabel(frame)}`}
                loading="lazy"
                decoding="async"
                referrerPolicy="no-referrer"
                data-testid={`${testIdPrefix}-frame-img`}
                onError={() => {
                  evictGymPhotoMemoryUrl(currentFrame);
                  markFailed(currentFrame);
                }}
              />
            </button>
          ) : currentFrame && !currentFailed ? (
            <div
              className="gym-media__fallback"
              aria-busy="true"
              data-testid={`${testIdPrefix}-loading`}
            />
          ) : (
            <div
              className="gym-media__fallback"
              role="img"
              aria-label={t('gymMediaUnavailable')}
              data-testid={`${testIdPrefix}-fallback`}
            >
              <ImageOff size={20} aria-hidden="true" />
              <span>{t('gymMediaUnavailable')}</span>
            </div>
          )}
          {frames.length > 1 && !allFramesFailed ? (
            <div className="gym-media__frame-bar">
              <SegmentedControl<string>
                role="radiogroup"
                className="gym-media__frame-toggle"
                testIdPrefix={`${testIdPrefix}-frame`}
                ariaLabel={t('gymMediaFrames')}
                value={String(frame)}
                onChange={(next) => {
                  setAnimating(false);
                  setFrame(Number(next));
                }}
                options={frames.map((_, idx) => ({ value: String(idx), label: frameLabel(idx) }))}
              />
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid={`${testIdPrefix}-animate`}
                aria-pressed={animating}
                icon={animating ? <Pause size={14} /> : <Play size={14} />}
                onClick={() => setAnimating((a) => !a)}
              >
                {animating ? t('gymMediaStopAnimation') : t('gymMediaAnimate')}
              </Button>
            </div>
          ) : null}
          <figcaption className="gym-media__caption">{t('gymMediaSource')}</figcaption>
        </figure>
      ) : null}

      {noteItems.length > 0 ? (
        <div className="gym-media__note" data-testid={`${testIdPrefix}-note`}>
          <div className="gym-media__label">{t('gymMediaFromNote')}</div>
          <div className="gym-media__grid">
            {noteItems.map(({ item, url, privateHost, host }, idx) => {
              const key = `${item.kind}-${item.src}-${idx}`;
              if (item.missing || !url) {
                return (
                  <div
                    key={key}
                    className="gym-media__missing"
                    data-testid={`${testIdPrefix}-missing-${idx}`}
                  >
                    <FileX size={14} aria-hidden="true" />
                    <span>{t('gymMediaMissing', { file: item.label || item.src })}</span>
                  </div>
                );
              }
              if (item.kind === 'link') {
                return (
                  <Button
                    key={key}
                    type="button"
                    variant="secondary"
                    size="sm"
                    className="gym-media__link"
                    data-testid={`${testIdPrefix}-link-${idx}`}
                    icon={<ExternalLink size={14} />}
                    onClick={() => void openExternalUrl(url)}
                  >
                    {t('gymMediaOpenLink', { site: item.label || url })}
                  </Button>
                );
              }
              if (item.kind === 'video') {
                if (!canPlay || failed.has(url)) {
                  return (
                    <div
                      key={key}
                      className="gym-media__missing"
                      data-testid={`${testIdPrefix}-video-failed-${idx}`}
                    >
                      <Film size={14} aria-hidden="true" />
                      <span>
                        {t('gymMediaVideoUnavailable')} · {item.label}
                      </span>
                    </div>
                  );
                }
                // A player only once asked for: nothing is read before Play (light on a phone's
                // data and battery), and a file the system cannot decode cannot get in the way.
                return playing.has(url) ? (
                  <figure key={key} className="gym-media__video">
                    {/* oxlint-disable-next-line jsx-a11y/media-has-caption -- the notebook has no caption track for the user's own recording; a caption feature would have to be built first, an empty track would only silence the rule */}
                    <video
                      src={url}
                      controls
                      autoPlay
                      playsInline
                      preload="auto"
                      aria-label={t('gymMediaVideo', { name: item.label })}
                      data-testid={`${testIdPrefix}-video-player-${idx}`}
                      onError={() => markFailed(url)}
                    />
                    <figcaption className="gym-media__caption">{item.label}</figcaption>
                  </figure>
                ) : (
                  <button
                    key={key}
                    type="button"
                    className="gym-media__video-tile"
                    data-testid={`${testIdPrefix}-video-${idx}`}
                    aria-label={t('gymMediaPlay', { name: item.label })}
                    onClick={() =>
                      setPlaying((prev) => {
                        const next = new Set(prev);
                        next.add(url);
                        return next;
                      })
                    }
                  >
                    <span className="gym-media__video-play" aria-hidden="true">
                      <Play size={18} />
                    </span>
                    <span className="gym-media__video-name">
                      <Film size={14} aria-hidden="true" />
                      <span>{item.label}</span>
                    </span>
                  </button>
                );
              }
              if (item.remote && !isNoteImageAllowed(url, privateHost)) {
                if (privateHost) {
                  return (
                    <div
                      key={key}
                      className="ofm-web-img-gate"
                      data-testid={`${testIdPrefix}-image-gate-${idx}`}
                      data-private-host="true"
                    >
                      <ImageOff size={14} className="ofm-web-img-gate__icon" aria-hidden="true" />
                      <span className="ofm-web-img-gate__label">
                        {t('mediaImageWebPrivateFrom', { host })}
                      </span>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-testid={`${testIdPrefix}-image-show-${idx}`}
                        aria-label={t('mediaImageWebShowAria', { host })}
                        onClick={() =>
                          setAllowedPrivateUrls((prev) => {
                            const next = new Set(prev);
                            next.add(url);
                            return next;
                          })
                        }
                      >
                        {t('mediaImageWebShow')}
                      </Button>
                    </div>
                  );
                }
                return null;
              }
              return failed.has(url) ? (
                <div
                  key={key}
                  className="gym-media__fallback gym-media__fallback--thumb"
                  role="img"
                  aria-label={t('gymMediaUnavailable')}
                  data-testid={`${testIdPrefix}-image-failed-${idx}`}
                >
                  <ImageOff size={16} aria-hidden="true" />
                </div>
              ) : (
                <button
                  key={key}
                  type="button"
                  className="gym-media__thumb"
                  data-testid={`${testIdPrefix}-image-${idx}`}
                  aria-label={t('gymMediaOpenLarge', { name: item.label })}
                  onClick={() => openLightboxAt(url)}
                >
                  <img
                    src={url}
                    alt={`${name}: ${item.label}`}
                    loading="lazy"
                    decoding="async"
                    referrerPolicy="no-referrer"
                    onError={() => markFailed(url)}
                  />
                </button>
              );
            })}
          </div>
        </div>
      ) : null}

      <Modal
        open={shown !== undefined}
        onClose={() => setLightbox(null)}
        ariaLabel={t('gymMediaLightbox', { name })}
        className="gym-media-lightbox"
      >
        {shown ? (
          <div
            role="presentation"
            className="gym-media-lightbox__body"
            data-testid={`${testIdPrefix}-lightbox`}
            onKeyDown={(event) => {
              if (lightboxItems.length < 2 || lightbox === null) return;
              if (event.key === 'ArrowRight') {
                event.preventDefault();
                setLightbox((lightbox + 1) % lightboxItems.length);
              } else if (event.key === 'ArrowLeft') {
                event.preventDefault();
                setLightbox((lightbox - 1 + lightboxItems.length) % lightboxItems.length);
              }
            }}
          >
            <div className="gym-media-lightbox__bar">
              <span className="gym-media-lightbox__title">{shown.alt}</span>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                // oxlint-disable-next-line jsx-a11y/no-autofocus -- the first control of a dialog the user has just opened: focus moves into it (WAI-ARIA APG dialog)
                autoFocus
                data-testid={`${testIdPrefix}-lightbox-close`}
                aria-label={t('close')}
                icon={<X size={16} />}
                onClick={() => setLightbox(null)}
              />
            </div>
            <img
              className="gym-media-lightbox__img"
              src={shown.src}
              alt={shown.alt}
              referrerPolicy="no-referrer"
              data-testid={`${testIdPrefix}-lightbox-img`}
            />
            {lightboxItems.length > 1 && lightbox !== null ? (
              <div className="gym-media-lightbox__nav">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid={`${testIdPrefix}-lightbox-prev`}
                  aria-label={t('gymMediaPrevious')}
                  icon={<ChevronLeft size={16} />}
                  onClick={() =>
                    setLightbox((lightbox - 1 + lightboxItems.length) % lightboxItems.length)
                  }
                />
                <span className="gym-media-lightbox__count voice-meta">
                  {lightbox + 1} / {lightboxItems.length}
                </span>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid={`${testIdPrefix}-lightbox-next`}
                  aria-label={t('gymMediaNext')}
                  icon={<ChevronRight size={16} />}
                  onClick={() => setLightbox((lightbox + 1) % lightboxItems.length)}
                />
              </div>
            ) : null}
          </div>
        ) : null}
      </Modal>
    </div>
  );
}

export interface ExerciseThumbProps {
  pictures?: string[];
  media?: GymMediaDto[];
}

/** A catalog row's small start frame (decorative: the row names the exercise). */
export function ExerciseThumb({ pictures = [], media = [] }: ExerciseThumbProps) {
  const webPicturesShown = useAppStore((s) => s.settings?.webPicturesShown === true);
  const [failed, setFailed] = useState(false);
  const usePhotoCache = isGymPhotoCacheAvailable();
  const first = pictures
    .map(safePinnedExercisePhotoUrl)
    .find((u): u is string => u !== null);
  const [resolvedSrc, setResolvedSrc] = useState<string | null>(null);
  const hasVideo = media.some((m) => m.kind === 'video' && !m.missing);

  useEffect(() => {
    setFailed(false);
    if (!first || !webPicturesShown || !usePhotoCache) {
      setResolvedSrc(null);
      return;
    }
    let cancelled = false;
    void gymPhotoCacheResolve(first, true).then((res) => {
      if (cancelled) return;
      if (res.ok && res.src) {
        setResolvedSrc(res.src);
      } else {
        setResolvedSrc(null);
        setFailed(true);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [first, webPicturesShown, usePhotoCache]);

  const displaySrc = usePhotoCache ? resolvedSrc : first;
  if (!first || !webPicturesShown || failed || !displaySrc) {
    return hasVideo ? (
      <span className="gym-media-thumb gym-media-thumb--icon" aria-hidden="true">
        <Film size={16} />
      </span>
    ) : null;
  }
  return (
    <span className="gym-media-thumb" aria-hidden="true">
      <img
        src={displaySrc}
        alt=""
        loading="lazy"
        decoding="async"
        referrerPolicy="no-referrer"
        onError={() => {
          evictGymPhotoMemoryUrl(first);
          setFailed(true);
        }}
      />
    </span>
  );
}
