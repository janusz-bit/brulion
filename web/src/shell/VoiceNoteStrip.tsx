import { AlertCircle, Mic, Pause, Play, Square, Trash2 } from 'lucide-react';
import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { PlatformKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { canPlayEmbeddedMedia } from './MediaEmbedTiles';

export interface RecordedVoiceNote {
  blob: Blob;
  base64Data: string;
  filename: string;
  durationSec: number;
  objectUrl: string;
}

export interface VoiceNoteStripHandle {
  toggleRecording: () => void;
  stopIfRecording: () => Promise<RecordedVoiceNote | null>;
  clearRecording: () => void;
  isRecording: () => boolean;
}

export interface VoiceNoteStripProps {
  recording: RecordedVoiceNote | null;
  onChange: (recording: RecordedVoiceNote | null) => void;
  onRecordingStateChange?: (recording: boolean) => void;
}

type VoiceState = 'idle' | 'requesting' | 'recording' | 'recorded' | 'error' | 'unsupported';

export function formatVoiceDuration(totalSeconds: number): string {
  const clamped = Math.max(0, Math.floor(totalSeconds));
  const mins = Math.floor(clamped / 60);
  const secs = clamped % 60;
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

/**
 * The Android app asks for no microphone permission on purpose (docs/PRIVACY.md), so its WebView
 * refuses every `getUserMedia()` although the API is there.
 */
function isMediaRecordingSupported(platform: PlatformKind): boolean {
  return (
    platform !== 'android' &&
    typeof navigator !== 'undefined' &&
    Boolean(navigator.mediaDevices?.getUserMedia) &&
    typeof MediaRecorder !== 'undefined'
  );
}

function blobToDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '');
    reader.onerror = () => reject(new Error('Failed to encode audio'));
    reader.readAsDataURL(blob);
  });
}

export const VoiceNoteStrip = forwardRef<VoiceNoteStripHandle, VoiceNoteStripProps>(
  function VoiceNoteStrip({ recording, onChange, onRecordingStateChange }, ref) {
    const { t } = useI18n();
    const platform = useAppStore((s) => s.platform);
    const supported = isMediaRecordingSupported(platform);
    // A WebView without a media backend gets no `Audio` at all: loading a recording there ends
    // the page's process (`canPlayEmbeddedMedia`). The strip says that it cannot be played.
    const canPlay = canPlayEmbeddedMedia();

    const [state, setState] = useState<VoiceState>(() => {
      if (recording) return 'recorded';
      return supported ? 'idle' : 'unsupported';
    });
    const [elapsedSec, setElapsedSec] = useState<number>(recording?.durationSec ?? 0);
    const [errorMsg, setErrorMsg] = useState<string>('');
    const [statusAnnouncement, setStatusAnnouncement] = useState<string>('');
    const [playing, setPlaying] = useState(false);
    const [playbackSec, setPlaybackSec] = useState(0);

    const recorderRef = useRef<MediaRecorder | null>(null);
    const streamRef = useRef<MediaStream | null>(null);
    const chunksRef = useRef<Blob[]>([]);
    const startedAtRef = useRef<number>(0);
    const audioRef = useRef<HTMLAudioElement | null>(null);
    const stateRef = useRef<VoiceState>(state);
    stateRef.current = state;

    useEffect(() => {
      if (recording && state !== 'recorded') {
        setState('recorded');
        setElapsedSec(recording.durationSec);
      } else if (!recording && state === 'recorded') {
        setState(supported ? 'idle' : 'unsupported');
        setElapsedSec(0);
        setPlaybackSec(0);
        setPlaying(false);
      }
    }, [recording, state, supported]);

    useEffect(() => {
      onRecordingStateChange?.(state === 'recording' || state === 'requesting');
    }, [state, onRecordingStateChange]);

    useEffect(() => {
      if (state !== 'recording') return;
      const id = window.setInterval(() => {
        setElapsedSec(Math.max(0, Math.floor((Date.now() - startedAtRef.current) / 1000)));
      }, 250);
      return () => window.clearInterval(id);
    }, [state]);

    // Cleanup streams and audio playback on unmount
    useEffect(() => {
      return () => {
        if (recorderRef.current && recorderRef.current.state !== 'inactive') {
          try {
            recorderRef.current.stop();
          } catch {
            // ignore
          }
        }
        streamRef.current?.getTracks().forEach((tr) => tr.stop());
        audioRef.current?.pause();
      };
    }, []);

    const startRecording = useCallback(async () => {
      if (!supported) {
        setState('unsupported');
        return;
      }
      setErrorMsg('');
      setState('requesting');
      chunksRef.current = [];
      try {
        const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        streamRef.current = stream;
        const recorder = new MediaRecorder(stream);
        recorder.ondataavailable = (ev) => {
          if (ev.data.size > 0) {
            chunksRef.current.push(ev.data);
          }
        };
        recorder.start();
        recorderRef.current = recorder;
        startedAtRef.current = Date.now();
        setElapsedSec(0);
        setState('recording');
        setStatusAnnouncement(t('voiceStartedStatus'));
      } catch (err) {
        const isDenied =
          err instanceof Error &&
          (err.name === 'NotAllowedError' || err.name === 'PermissionDeniedError');
        setErrorMsg(isDenied ? t('voiceErrorDenied') : t('voiceErrorGeneric'));
        setState('error');
      }
    }, [supported, t]);

    const stopRecording = useCallback(async (): Promise<RecordedVoiceNote | null> => {
      const rec = recorderRef.current;
      if (!rec || rec.state === 'inactive') {
        return null;
      }
      const durSec = Math.max(1, Math.round((Date.now() - startedAtRef.current) / 1000));
      const blob = await new Promise<Blob>((resolve) => {
        rec.onstop = () => {
          resolve(new Blob(chunksRef.current, { type: rec.mimeType || 'audio/webm' }));
        };
        rec.stop();
      });
      recorderRef.current = null;
      streamRef.current?.getTracks().forEach((tr) => tr.stop());
      streamRef.current = null;

      try {
        const base64Data = await blobToDataUrl(blob);
        const stamp = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19);
        const filename = `recording-${stamp}.webm`;
        const objectUrl =
          typeof URL !== 'undefined' && typeof URL.createObjectURL === 'function'
            ? URL.createObjectURL(blob)
            : '';
        const note: RecordedVoiceNote = {
          blob,
          base64Data,
          filename,
          durationSec: durSec,
          objectUrl,
        };
        setElapsedSec(durSec);
        setPlaybackSec(0);
        setPlaying(false);
        setState('recorded');
        setStatusAnnouncement(
          t('voiceStoppedStatus', { duration: formatVoiceDuration(durSec) }),
        );
        onChange(note);
        return note;
      } catch {
        setErrorMsg(t('voiceErrorGeneric'));
        setState('error');
        return null;
      }
    }, [onChange, t]);

    const removeRecording = useCallback(() => {
      audioRef.current?.pause();
      if (recording?.objectUrl && typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
        URL.revokeObjectURL(recording.objectUrl);
      }
      setPlaying(false);
      setPlaybackSec(0);
      setElapsedSec(0);
      setState(supported ? 'idle' : 'unsupported');
      setStatusAnnouncement(t('voiceRemovedStatus'));
      onChange(null);
    }, [onChange, recording, supported, t]);

    const togglePlayback = useCallback(() => {
      if (!canPlay || !recording?.objectUrl) return;
      if (!audioRef.current) {
        const audio = new Audio(recording.objectUrl);
        audio.ontimeupdate = () => setPlaybackSec(audio.currentTime || 0);
        audio.onended = () => {
          setPlaying(false);
          setPlaybackSec(0);
        };
        audioRef.current = audio;
      } else if (audioRef.current.src !== recording.objectUrl) {
        audioRef.current.src = recording.objectUrl;
      }

      if (playing) {
        audioRef.current.pause();
        setPlaying(false);
      } else {
        void audioRef.current.play().then(
          () => setPlaying(true),
          () => setPlaying(false),
        );
      }
    }, [canPlay, playing, recording]);

    useImperativeHandle(
      ref,
      () => ({
        toggleRecording: () => {
          if (stateRef.current === 'recording') {
            void stopRecording();
          } else if (stateRef.current === 'idle' || stateRef.current === 'error') {
            void startRecording();
          }
        },
        stopIfRecording: async () => {
          if (stateRef.current === 'recording') {
            return stopRecording();
          }
          return recording;
        },
        clearRecording: removeRecording,
        isRecording: () => stateRef.current === 'recording',
      }),
      [recording, removeRecording, startRecording, stopRecording],
    );

    const progressPct =
      recording && recording.durationSec > 0
        ? Math.min(100, (playbackSec / recording.durationSec) * 100)
        : 0;

    // Nothing to record with and nothing recorded: on Android that is always so, not a fault to
    // report under every quick capture.
    if (platform === 'android' && state === 'unsupported') return null;

    return (
      <div className="voice-strip" data-testid="voice-strip" data-state={state}>
        <span className="sr-only" role="status" aria-live="polite">
          {statusAnnouncement}
        </span>

        {state === 'idle' || state === 'requesting' ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            icon={<Mic size={14} />}
            loading={state === 'requesting'}
            data-testid="voice-record-btn"
            onClick={() => void startRecording()}
          >
            {state === 'requesting' ? t('voiceRequesting') : t('voiceRecord')}
          </Button>
        ) : null}

        {state === 'recording' ? (
          <>
            <span className="voice-strip__dot" aria-hidden="true" />
            <span className="voice-strip__time" role="timer" data-testid="voice-recording-time">
              {t('voiceRecording')} {formatVoiceDuration(elapsedSec)}
            </span>
            <span className="intro__footer-spacer" />
            <Button
              type="button"
              variant="danger"
              size="sm"
              icon={<Square size={13} />}
              data-testid="voice-stop-btn"
              onClick={() => void stopRecording()}
            >
              {t('voiceStop')}
            </Button>
          </>
        ) : null}

        {state === 'recorded' && recording ? (
          <>
            {canPlay ? (
              <>
                <Button
                  type="button"
                  variant="icon"
                  size="sm"
                  aria-label={playing ? t('voicePause') : t('voicePlay')}
                  title={playing ? t('voicePause') : t('voicePlay')}
                  aria-pressed={playing}
                  data-testid="voice-play-btn"
                  icon={playing ? <Pause size={14} /> : <Play size={14} />}
                  onClick={togglePlayback}
                />
                <div className="voice-strip__track" aria-hidden="true">
                  <div className="voice-strip__track-fill" style={{ width: `${progressPct}%` }} />
                </div>
              </>
            ) : (
              <span className="rich-error-inline" role="alert" data-testid="voice-play-error">
                {t('mediaNpError')}
              </span>
            )}
            <span className="voice-strip__time" data-testid="voice-duration">
              {formatVoiceDuration(playbackSec)} / {formatVoiceDuration(recording.durationSec)}
            </span>
            <span className="voice-strip__filename" title={recording.filename} data-testid="voice-filename">
              {recording.filename}
            </span>
            <Button
              type="button"
              variant="icon"
              size="sm"
              className="logs-clear-danger"
              aria-label={t('voiceRemove')}
              title={t('voiceRemove')}
              data-testid="voice-remove-btn"
              icon={<Trash2 size={14} />}
              onClick={removeRecording}
            />
          </>
        ) : null}

        {state === 'error' ? (
          <>
            <span className="voice-strip__error" role="alert" data-testid="voice-error">
              <AlertCircle size={14} aria-hidden="true" />
              <span>{errorMsg || t('voiceErrorGeneric')}</span>
            </span>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="voice-retry-btn"
              onClick={() => void startRecording()}
            >
              {t('voiceRetry')}
            </Button>
          </>
        ) : null}

        {state === 'unsupported' ? (
          <span className="voice-meta" data-testid="voice-unsupported">
            {t('voiceUnsupported')}
          </span>
        ) : null}
      </div>
    );
  },
);
