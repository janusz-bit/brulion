import {
  FileText,
  Film,
  Link2,
  Maximize2,
  MoreHorizontal,
  Music,
  Pause,
  Play,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { canPlayEmbeddedMedia } from './MediaEmbedTiles';

const PLAYBACK_RATES = [0.75, 1, 1.25, 1.5, 2] as const;

export function formatMediaTime(seconds: number): string {
  const safe = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0;
  const hrs = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const secs = safe % 60;
  if (hrs > 0) {
    return `${String(hrs).padStart(2, '0')}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
  }
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

export function MediaNowPlaying() {
  const { t } = useI18n();
  const track = useAppStore((s) => s.mediaPlayer);
  const setFullscreenOpen = useAppStore((s) => s.setMediaFullscreenOpen);
  const closeMedia = useAppStore((s) => s.closeGlobalMedia);
  const openPage = useAppStore((s) => s.openPage);
  const pushToast = useAppStore((s) => s.pushToast);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [rateIdx, setRateIdx] = useState(1);
  const [status, setStatus] = useState<'playing' | 'paused' | 'buffering' | 'ended' | 'error'>('paused');
  const [moreOpen, setMoreOpen] = useState(false);
  // A WebView without a media backend gets no `<audio>` at all: loading a file there ends the
  // page's process (`canPlayEmbeddedMedia`). The bar says that the file cannot be played.
  const canPlay = canPlayEmbeddedMedia();

  const rate = PLAYBACK_RATES[rateIdx] ?? 1;

  useEffect(() => {
    if (!track) return;
    setCurrentTime(track.startSeconds ?? 0);
    setDuration(0);
    setStatus('paused');
    setPlaying(false);
    setMoreOpen(false);
    const el = audioRef.current;
    if (el && !track.fullscreenOpen) {
      el.currentTime = track.startSeconds ?? 0;
      el.playbackRate = rate;
      const playRes = el.play?.();
      if (playRes && typeof playRes.then === 'function') {
        void playRes
          .then(() => {
            setPlaying(true);
            setStatus('playing');
          })
          .catch(() => {
            // Autoplay may be blocked in headless/jsdom
          });
      }
    }
  }, [track?.id, track?.src, track?.startSeconds, track?.fullscreenOpen, rate]);

  useEffect(() => {
    const el = audioRef.current;
    if (!el) return;
    if (track?.fullscreenOpen && !el.paused) {
      el.pause();
      setPlaying(false);
      setStatus('paused');
    }
  }, [track?.fullscreenOpen]);

  const togglePlay = useCallback(() => {
    if (!canPlay) return;
    const el = audioRef.current;
    if (!el) {
      setPlaying((prev) => {
        const next = !prev;
        setStatus(next ? 'playing' : 'paused');
        return next;
      });
      return;
    }
    if (el.paused) {
      if (status === 'ended') el.currentTime = 0;
      const res = el.play?.();
      setPlaying(true);
      setStatus('playing');
      if (res && typeof res.catch === 'function') {
        res.catch(() => {});
      }
    } else {
      el.pause();
      setPlaying(false);
      setStatus('paused');
    }
  }, [canPlay, status]);

  const handleSeek = (nextSec: number) => {
    const clamped = Math.max(0, Math.min(duration || nextSec, nextSec));
    setCurrentTime(clamped);
    if (audioRef.current) {
      audioRef.current.currentTime = clamped;
    }
  };

  const cycleRate = () => {
    const nextIdx = (rateIdx + 1) % PLAYBACK_RATES.length;
    setRateIdx(nextIdx);
    const nextRate = PLAYBACK_RATES[nextIdx] ?? 1;
    if (audioRef.current) {
      audioRef.current.playbackRate = nextRate;
    }
  };

  const handleCopyTimestampLink = async () => {
    if (!track) return;
    const formatted = formatMediaTime(currentTime);
    const link = `![[${track.path}#t=${formatted}]]`;
    try {
      await navigator.clipboard?.writeText(link);
    } catch {
      // ignore
    }
    pushToast({
      id: `media-np-link-${Date.now()}`,
      message: t('mediaNpLinkCopied', { time: formatted }),
      tone: 'success',
    });
  };

  // Wire Media Session API when supported
  useEffect(() => {
    if (!track || typeof navigator === 'undefined' || !('mediaSession' in navigator)) return;
    try {
      navigator.mediaSession.setActionHandler('play', () => togglePlay());
      navigator.mediaSession.setActionHandler('pause', () => togglePlay());
    } catch {
      // ignore unsupported MediaSession
    }
  }, [track, togglePlay]);

  if (!track || track.fullscreenOpen) return null;

  const pct = duration > 0 ? Math.min(100, Math.max(0, (currentTime / duration) * 100)) : 0;
  const curLabel = formatMediaTime(currentTime);
  const durLabel = formatMediaTime(duration);
  const shownStatus = canPlay ? status : 'error';

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
    <section
      className="media-np"
      aria-label={t('mediaNpRegion')}
      data-testid="media-np"
      data-kind={track.kind}
      data-state={shownStatus}
      onKeyDown={(e) => {
        if (e.key === ' ' || e.key === 'k' || e.key === 'K') {
          if (e.target instanceof HTMLInputElement) return;
          e.preventDefault();
          togglePlay();
        }
      }}
    >
      {canPlay ? (
        // oxlint-disable-next-line jsx-a11y/media-has-caption -- the notebook has no caption track for the user's own recording; a caption feature would have to be built first, an empty track would only silence the rule
        <audio
          ref={audioRef}
          src={track.src}
          preload="metadata"
          onLoadedMetadata={(e) => setDuration(e.currentTarget.duration || 0)}
          onTimeUpdate={(e) => setCurrentTime(e.currentTarget.currentTime || 0)}
          onPlay={() => {
            setPlaying(true);
            setStatus('playing');
          }}
          onPause={() => {
            setPlaying(false);
            setStatus((s) => (s === 'ended' ? 'ended' : 'paused'));
          }}
          onEnded={() => {
            setPlaying(false);
            setStatus('ended');
          }}
          onError={() => {
            setPlaying(false);
            setStatus('error');
          }}
        />
      ) : null}

      <div className="media-np__thumb" aria-hidden="true">
        {track.kind === 'video' ? <Film size={16} /> : <Music size={16} />}
      </div>

      <div className="media-np__meta">
        <span className="media-np__title" data-testid="media-np-title">
          {shownStatus === 'error' ? t('mediaNpError') : track.title}
        </span>
        {track.sourcePageId ? (
          <button
            type="button"
            className="media-np__source"
            aria-label={t('mediaNpSource', { page: track.sourcePageTitle || track.sourcePageId })}
            data-testid="media-np-source"
            onClick={() => void openPage(track.sourcePageId!)}
          >
            <FileText size={11} aria-hidden="true" />
            <span>{track.sourcePageTitle || track.sourcePageId}</span>
          </button>
        ) : null}
      </div>

      <button
        type="button"
        className="asm-icon-btn"
        aria-label={playing ? t('mediaNpPause') : t('mediaNpPlay')}
        aria-pressed={playing}
        data-testid="media-np-play"
        disabled={!canPlay}
        onClick={togglePlay}
      >
        {playing ? <Pause size={16} /> : <Play size={16} />}
      </button>

      <span className="media-np__time" data-testid="media-np-current">
        {curLabel}
      </span>

      <input
        type="range"
        className="media-np__seek"
        min={0}
        max={Math.max(1, Math.floor(duration || 100))}
        step={1}
        value={Math.floor(currentTime)}
        aria-label={t('mediaNpSeek')}
        aria-valuetext={t('mediaNpSeekValue', { current: curLabel, total: durLabel })}
        data-testid="media-np-seek"
        style={{ '--asm-pct': `${pct.toFixed(1)}%` } as React.CSSProperties}
        onChange={(e) => handleSeek(Number(e.target.value))}
      />

      <span className="media-np__time" data-testid="media-np-duration">
        {durLabel}
      </span>

      <button
        type="button"
        className="media-np__rate"
        aria-label={t('mediaNpRate')}
        data-testid="media-np-rate"
        onClick={cycleRate}
      >
        {t('mediaNpRateValue', { rate })}
      </button>

      <button
        type="button"
        className="asm-icon-btn"
        aria-label={t('mediaNpCopyLink')}
        title={t('mediaNpCopyLink')}
        data-testid="media-np-copy-link"
        onClick={() => void handleCopyTimestampLink()}
      >
        <Link2 size={15} />
      </button>

      {track.kind === 'video' ? (
        <button
          type="button"
          className="asm-icon-btn"
          aria-label={t('mediaNpFullscreen')}
          title={t('mediaNpFullscreen')}
          data-testid="media-np-fullscreen"
          onClick={() => setFullscreenOpen(true)}
        >
          <Maximize2 size={15} />
        </button>
      ) : null}

      <button
        type="button"
        className="asm-icon-btn media-np__more"
        aria-label={t('mediaNpMore')}
        aria-expanded={moreOpen}
        data-testid="media-np-more"
        onClick={() => setMoreOpen((v) => !v)}
      >
        <MoreHorizontal size={16} />
      </button>

      <button
        type="button"
        className="asm-icon-btn"
        aria-label={t('mediaNpClose')}
        title={t('mediaNpClose')}
        data-testid="media-np-close"
        onClick={closeMedia}
      >
        <X size={16} />
      </button>
    </section>
  );
}
