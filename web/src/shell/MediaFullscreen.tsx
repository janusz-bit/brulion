import {
  Captions,
  FileText,
  Maximize2,
  Minimize2,
  Pause,
  Play,
  RotateCcw,
  RotateCw,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Kbd } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { speechTranscribeFile } from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useAppStore } from '@/store/appStore';
import { canPlayEmbeddedMedia } from './MediaEmbedTiles';
import { formatMediaTime } from './MediaNowPlaying';
import { useNativeFullscreen } from './nativeFullscreen';
import { useUnsavedSources } from './sourceSaves';

const PLAYBACK_RATES = [0.75, 1, 1.25, 1.5, 2] as const;

function canUseNativeFullscreen(): boolean {
  if (typeof document === 'undefined') return false;
  const doc = document as Document & { webkitFullscreenEnabled?: boolean };
  if (doc.fullscreenEnabled === false || doc.webkitFullscreenEnabled === false) return false;
  if (doc.fullscreenEnabled === true) return true;
  return (
    typeof Element !== 'undefined' && typeof Element.prototype.requestFullscreen === 'function'
  );
}

export function MediaFullscreen() {
  const { t } = useI18n();
  const track = useAppStore((s) => s.mediaPlayer);
  const setFullscreenOpen = useAppStore((s) => s.setMediaFullscreenOpen);
  const updateTranscript = useAppStore((s) => s.updateGlobalMediaTranscript);
  const openPage = useAppStore((s) => s.openPage);
  const settings = useAppStore((s) => s.settings);

  const open = Boolean(track && track.fullscreenOpen);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const playBtnRef = useRef<HTMLButtonElement | null>(null);
  const idleTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [rateIdx, setRateIdx] = useState(1);
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const [idle, setIdle] = useState(false);
  const [transcriptOpen, setTranscriptOpen] = useState(true);
  const [followPlayback, setFollowPlayback] = useState(true);
  const nativeFs = useNativeFullscreen();
  const fullscreenSupported = canUseNativeFullscreen();
  const [transcribing, setTranscribing] = useState(false);
  const [announcement, setAnnouncement] = useState('');
  // A WebView without a media backend gets no `<video>` at all: loading a file there ends the
  // page's process (`canPlayEmbeddedMedia`). The stage says that the file cannot be played.
  const canPlay = canPlayEmbeddedMedia();

  const rate = PLAYBACK_RATES[rateIdx] ?? 1;
  const segments = track?.transcript ?? [];

  const activeSegIdx = segments.findIndex((seg, idx) => {
    const curMs = currentTime * 1000;
    const nextStart = segments[idx + 1]?.startMs ?? Number.POSITIVE_INFINITY;
    return curMs >= seg.startMs && curMs < Math.max(seg.endMs, nextStart);
  });

  useAndroidBackHandler(open, BACK_PRIORITY.MODAL, () => {
    setFullscreenOpen(false);
  });

  const resetIdle = useCallback(() => {
    setIdle(false);
    if (idleTimerRef.current) clearTimeout(idleTimerRef.current);
    if (playing) {
      idleTimerRef.current = setTimeout(() => setIdle(true), 2500);
    }
  }, [playing]);

  useEffect(() => {
    if (!open) return;
    requestAnimationFrame(() => playBtnRef.current?.focus());
    return () => {
      if (idleTimerRef.current) clearTimeout(idleTimerRef.current);
    };
  }, [open]);

  const togglePlay = useCallback(() => {
    const el = videoRef.current;
    if (!el) return;
    if (el.paused) {
      const p = el.play?.();
      setPlaying(true);
      if (p && typeof p.catch === 'function') p.catch(() => {});
    } else {
      el.pause();
      setPlaying(false);
      setIdle(false);
    }
  }, []);

  const seekTo = useCallback(
    (nextSec: number) => {
      const clamped = Math.max(0, Math.min(duration || Math.max(nextSec, 0), nextSec));
      setCurrentTime(clamped);
      if (videoRef.current) {
        videoRef.current.currentTime = clamped;
      }
    },
    [duration],
  );

  const stepRate = useCallback((delta: number) => {
    setRateIdx((prev) => {
      const next = Math.max(0, Math.min(PLAYBACK_RATES.length - 1, prev + delta));
      const r = PLAYBACK_RATES[next] ?? 1;
      if (videoRef.current) videoRef.current.playbackRate = r;
      setAnnouncement(t('mediaNpRateChanged', { rate: r }));
      return next;
    });
  }, [t]);

  const toggleNativeFullscreen = useCallback(() => {
    if (typeof document === 'undefined') return;
    if (document.fullscreenElement) {
      void document.exitFullscreen?.().catch(() => {});
    } else if (fullscreenSupported) {
      void containerRef.current?.requestFullscreen?.().catch(() => {});
    }
  }, [fullscreenSupported]);

  // Keyboard shortcuts per spec §6.2
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      // Behind the lock screen and behind a question the keys are not the player's.
      if (useAppStore.getState().lockStatus.locked || useUnsavedSources.getState().asked) return;
      if (
        e.target instanceof HTMLInputElement &&
        e.target.type !== 'range'
      ) {
        return;
      }
      resetIdle();
      switch (e.key) {
        case ' ':
        case 'k':
        case 'K':
          e.preventDefault();
          togglePlay();
          break;
        case 'ArrowLeft':
          e.preventDefault();
          if (e.shiftKey && segments.length > 0) {
            const targetIdx = Math.max(0, (activeSegIdx > 0 ? activeSegIdx : 1) - 1);
            const seg = segments[targetIdx];
            if (seg) seekTo(seg.startMs / 1000);
          } else {
            seekTo(currentTime - 10);
          }
          break;
        case 'ArrowRight':
          e.preventDefault();
          if (e.shiftKey && segments.length > 0) {
            const targetIdx = Math.min(segments.length - 1, activeSegIdx + 1);
            const seg = segments[targetIdx];
            if (seg) seekTo(seg.startMs / 1000);
          } else {
            seekTo(currentTime + 10);
          }
          break;
        case 'ArrowUp':
          e.preventDefault();
          setVolume((v) => {
            const next = Math.min(1, Number((v + 0.05).toFixed(2)));
            if (videoRef.current) videoRef.current.volume = next;
            return next;
          });
          break;
        case 'ArrowDown':
          e.preventDefault();
          setVolume((v) => {
            const next = Math.max(0, Number((v - 0.05).toFixed(2)));
            if (videoRef.current) videoRef.current.volume = next;
            return next;
          });
          break;
        case 'm':
        case 'M':
          e.preventDefault();
          setMuted((m) => {
            const next = !m;
            if (videoRef.current) videoRef.current.muted = next;
            setAnnouncement(next ? t('mediaFsMute') : t('mediaFsUnmute'));
            return next;
          });
          break;
        case 'f':
        case 'F':
          e.preventDefault();
          toggleNativeFullscreen();
          break;
        case 't':
        case 'T':
          e.preventDefault();
          setTranscriptOpen((v) => !v);
          break;
        case '<':
          e.preventDefault();
          stepRate(-1);
          break;
        case '>':
          e.preventDefault();
          stepRate(1);
          break;
        case 'Home':
          e.preventDefault();
          seekTo(0);
          break;
        case 'End':
          e.preventDefault();
          seekTo(duration);
          break;
        case 'Escape':
          e.preventDefault();
          if (typeof document !== 'undefined' && document.fullscreenElement) {
            void document.exitFullscreen?.().catch(() => {});
          } else {
            setFullscreenOpen(false);
          }
          break;
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    open,
    activeSegIdx,
    currentTime,
    duration,
    resetIdle,
    seekTo,
    segments,
    setFullscreenOpen,
    stepRate,
    t,
    toggleNativeFullscreen,
    togglePlay,
  ]);

  if (!open || !track) return null;

  const pct = duration > 0 ? Math.min(100, Math.max(0, (currentTime / duration) * 100)) : 0;

  const handleTranscribe = async () => {
    if (transcribing) return;
    setTranscribing(true);
    try {
      const res = await speechTranscribeFile({
        path: track.path,
        language: settings?.whisperLanguage || 'auto',
        modelId: settings?.whisperModel || 'whisper-small',
        saveToNote: true,
      });
      if (res.ok && res.segments.length > 0) {
        updateTranscript(track.path, res.segments);
      }
    } finally {
      setTranscribing(false);
    }
  };

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- the handler only keeps the click from reaching the editor line or card under it; it is not an action
    <div
      ref={containerRef}
      className="media-fs"
      role="dialog"
      aria-modal="true"
      aria-label={t('mediaFsAria')}
      data-testid="media-fs"
      data-idle={idle ? 'true' : 'false'}
      data-transcript={transcriptOpen ? 'open' : 'closed'}
      onMouseMove={resetIdle}
    >
      <div className="sp-sr" role="status" aria-live="polite">
        {announcement}
      </div>

      <div className="media-fs__stage">
        <header className="media-fs__top">
          <span className="media-fs__title" data-testid="media-fs-title">
            {track.title}
          </span>
          {track.sourcePageId ? (
            <button
              type="button"
              className="media-fs__source"
              data-testid="media-fs-source"
              onClick={() => {
                setFullscreenOpen(false);
                void openPage(track.sourcePageId!);
              }}
            >
              <FileText size={13} aria-hidden="true" />
              <span>{track.sourcePageTitle || track.sourcePageId}</span>
            </button>
          ) : (
            <span className="media-fs__spacer" />
          )}
          <button
            type="button"
            className="asm-icon-btn"
            aria-label={
              transcriptOpen ? t('mediaFsTranscriptHide') : t('mediaFsTranscriptShow')
            }
            aria-pressed={transcriptOpen}
            aria-controls="media-fs-transcript"
            data-testid="media-fs-transcript-toggle"
            onClick={() => setTranscriptOpen((v) => !v)}
          >
            <Captions size={18} />
          </button>
          <button
            type="button"
            className="asm-icon-btn"
            aria-label={t('close')}
            data-testid="media-fs-close"
            onClick={() => setFullscreenOpen(false)}
          >
            <X size={18} />
          </button>
          <Kbd>Esc</Kbd>
        </header>

        {canPlay ? (
          // oxlint-disable-next-line jsx-a11y/media-has-caption -- the notebook has no caption track for the user's own recording; a caption feature would have to be built first, an empty track would only silence the rule
          <video
            ref={videoRef}
            src={track.src}
            data-testid="media-fs-video"
            onClick={togglePlay}
            onDoubleClick={fullscreenSupported ? toggleNativeFullscreen : undefined}
            onLoadedMetadata={(e) => {
              setDuration(e.currentTarget.duration || 0);
              if (track.startSeconds && track.startSeconds > 0) {
                e.currentTarget.currentTime = track.startSeconds;
              }
            }}
            onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime || 0)}
            onPlay={() => setPlaying(true)}
            onPause={() => setPlaying(false)}
          />
        ) : (
          <span className="rich-error-inline" role="alert" data-testid="media-fs-error">
            {t('mediaNpError')}
          </span>
        )}

        <footer className="media-fs__hud">
          <input
            type="range"
            className="media-fs__seek"
            min={0}
            max={Math.max(1, Math.floor(duration || 100))}
            step={1}
            value={Math.floor(currentTime)}
            aria-label={t('mediaNpSeek')}
            data-testid="media-fs-seek"
            style={{ '--asm-pct': `${pct.toFixed(1)}%` } as React.CSSProperties}
            onChange={(e) => seekTo(Number(e.target.value))}
          />

          <div className="media-fs__controls">
            <button
              type="button"
              className="asm-icon-btn"
              aria-label={t('mediaFsBack10')}
              data-testid="media-fs-back"
              onClick={() => seekTo(currentTime - 10)}
            >
              <RotateCcw size={17} />
            </button>
            <button
              ref={playBtnRef}
              type="button"
              className="asm-icon-btn media-fs__play"
              aria-label={playing ? t('mediaNpPause') : t('mediaNpPlay')}
              aria-pressed={playing}
              data-testid="media-fs-play"
              disabled={!canPlay}
              onClick={togglePlay}
            >
              {playing ? <Pause size={20} /> : <Play size={20} />}
            </button>
            <button
              type="button"
              className="asm-icon-btn"
              aria-label={t('mediaFsForward10')}
              data-testid="media-fs-forward"
              onClick={() => seekTo(currentTime + 10)}
            >
              <RotateCw size={17} />
            </button>

            <span className="media-fs__time" data-testid="media-fs-time">
              {formatMediaTime(currentTime)} / {formatMediaTime(duration)}
            </span>

            <span className="media-fs__spacer" />

            <button
              type="button"
              className="media-fs__rate"
              aria-label={t('mediaNpRate')}
              data-testid="media-fs-rate"
              onClick={() =>
                setRateIdx((prev) => {
                  const next = (prev + 1) % PLAYBACK_RATES.length;
                  const r = PLAYBACK_RATES[next] ?? 1;
                  if (videoRef.current) videoRef.current.playbackRate = r;
                  return next;
                })
              }
            >
              {t('mediaNpRateValue', { rate })}
            </button>

            <button
              type="button"
              className="asm-icon-btn"
              aria-label={muted ? t('mediaFsUnmute') : t('mediaFsMute')}
              aria-pressed={muted}
              data-testid="media-fs-mute"
              onClick={() => {
                setMuted((m) => {
                  const next = !m;
                  if (videoRef.current) videoRef.current.muted = next;
                  return next;
                });
              }}
            >
              {muted || volume === 0 ? <VolumeX size={17} /> : <Volume2 size={17} />}
            </button>

            <input
              type="range"
              className="media-fs__volume"
              min={0}
              max={1}
              step={0.05}
              value={muted ? 0 : volume}
              aria-label={t('mediaFsVolume')}
              data-testid="media-fs-volume"
              style={
                {
                  '--asm-pct': `${Math.round((muted ? 0 : volume) * 100)}%`,
                } as React.CSSProperties
              }
              onChange={(e) => {
                const v = Number(e.target.value);
                setVolume(v);
                setMuted(v === 0);
                if (videoRef.current) {
                  videoRef.current.volume = v;
                  videoRef.current.muted = v === 0;
                }
              }}
            />

            {fullscreenSupported ? (
              <button
                type="button"
                className="asm-icon-btn"
                aria-label={
                  nativeFs ? t('mediaFsExitFullscreen') : t('mediaFsEnterFullscreen')
                }
                data-testid="media-fs-fullscreen"
                onClick={toggleNativeFullscreen}
              >
                {nativeFs ? <Minimize2 size={17} /> : <Maximize2 size={17} />}
              </button>
            ) : null}
          </div>
        </footer>
      </div>

      <aside
        id="media-fs-transcript"
        className="media-fs__drawer"
        aria-label={t('mediaFsTranscriptTitle')}
        data-testid="media-fs-transcript"
      >
        <header className="media-fs__drawer-head">
          <span>{t('mediaFsTranscriptTitle')}</span>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-pressed={followPlayback}
            data-testid="media-fs-follow"
            onClick={() => setFollowPlayback((v) => !v)}
          >
            {t('mediaFsFollow')}
          </Button>
        </header>

        {segments.length === 0 ? (
          <div className="media-fs__drawer-empty">
            <p>{t('mediaFsTranscriptEmpty')}</p>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={transcribing}
              data-testid="media-fs-transcribe"
              onClick={() => void handleTranscribe()}
            >
              {t('attachTranscribe')}
            </Button>
          </div>
        ) : (
          <ol onWheel={() => setFollowPlayback(false)}>
            {segments.map((seg, idx) => {
              const segTime = formatMediaTime(seg.startMs / 1000);
              const isCurrent = idx === activeSegIdx;
              return (
                <li key={`${seg.startMs}-${idx}`}>
                  <button
                    type="button"
                    className="media-fs__seg"
                    aria-current={isCurrent ? 'true' : undefined}
                    aria-label={t('mediaFsSegmentAria', { time: segTime, text: seg.text })}
                    data-testid={`media-fs-seg-${idx}`}
                    onClick={() => seekTo(seg.startMs / 1000)}
                  >
                    <span className="media-fs__seg-time">{segTime}</span>
                    <span className="media-fs__seg-text">{seg.text}</span>
                  </button>
                </li>
              );
            })}
          </ol>
        )}
      </aside>
    </div>
  );
}
