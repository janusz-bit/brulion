import { Square } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Badge, Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  speechDictationPushPcm,
  speechDictationStart,
  speechDictationStop,
  subscribeDictationUpdate,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InlineConfirm } from '@/views/SettingsM7Primitives';

const LANGS = ['auto', 'pl', 'en', 'de'] as const;
type DictationLang = (typeof LANGS)[number];

interface BrowserSpeechRecognition {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((ev: { results: ArrayLike<{ isFinal: boolean; 0: { transcript: string } }> }) => void) | null;
  onerror: ((ev: { error?: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
}

function getSpeechRecognitionCtor(): (new () => BrowserSpeechRecognition) | null {
  if (typeof window === 'undefined') return null;
  const w = window as unknown as Record<string, unknown>;
  const ctor = w.SpeechRecognition ?? w.webkitSpeechRecognition;
  return typeof ctor === 'function' ? (ctor as new () => BrowserSpeechRecognition) : null;
}

function encodeFloat32PcmBase64(samples: Float32Array): string {
  const bytes = new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
  let binary = '';
  const chunk = 0x4000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

/** What `brulion:dictation-insert` carries to whoever can take the dictated text. */
export interface DictationInsertDetail {
  text: string;
  target: 'editor' | 'chat';
  /** Set by the one that takes it. */
  handled?: boolean;
  /**
   * Set beside `handled` when the text is only on its way into the note: the bar keeps it until
   * then, and for another try when it could not be saved: `false`, never a rejection, once the
   * taker has said why.
   */
  saved?: Promise<boolean>;
}

export function LiveDictationBar() {
  const { t } = useI18n();
  // The Android app asks for no microphone permission on purpose (docs/PRIVACY.md), so its WebView
  // refuses every `getUserMedia()` and speech recognition: there is nothing to dictate with.
  const unavailable = useAppStore((s) => s.platform === 'android');
  const requested = useAppStore((s) => s.dictationOpen);
  const open = requested && !unavailable;
  const target = useAppStore((s) => s.dictationTarget);
  const settings = useAppStore((s) => s.settings);
  const stopDictation = useAppStore((s) => s.stopDictation);
  const pushToast = useAppStore((s) => s.pushToast);

  const initialLang: DictationLang = (() => {
    const raw = settings?.whisperLanguage ?? 'auto';
    return LANGS.includes(raw as DictationLang) ? (raw as DictationLang) : 'auto';
  })();

  const [lang, setLang] = useState<DictationLang>(initialLang);
  const [state, setState] = useState<'loading' | 'listening' | 'processing' | 'error'>('loading');
  const [committed, setCommitted] = useState('');
  const [interim, setInterim] = useState('');
  const [level, setLevel] = useState(0.25);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [usingWebSpeech, setUsingWebSpeech] = useState(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [inserting, setInserting] = useState(false);

  const sessionIdRef = useRef<string | null>(null);
  const mediaStreamRef = useRef<MediaStream | null>(null);
  const audioCtxRef = useRef<AudioContext | null>(null);
  const recognitionRef = useRef<BrowserSpeechRecognition | null>(null);
  const pcmQueueRef = useRef<Float32Array[]>([]);
  const flushTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);

  const teardownCapture = useCallback(async () => {
    if (flushTimerRef.current) {
      clearInterval(flushTimerRef.current);
      flushTimerRef.current = null;
    }
    if (recognitionRef.current) {
      try {
        recognitionRef.current.stop();
      } catch {
        // ignore
      }
      recognitionRef.current = null;
    }
    if (audioCtxRef.current) {
      await audioCtxRef.current.close().catch(() => {});
      audioCtxRef.current = null;
    }
    if (mediaStreamRef.current) {
      for (const track of mediaStreamRef.current.getTracks()) {
        track.stop();
      }
      mediaStreamRef.current = null;
    }
    if (sessionIdRef.current) {
      const id = sessionIdRef.current;
      sessionIdRef.current = null;
      await speechDictationStop(id).catch(() => {});
    }
    pcmQueueRef.current = [];
  }, []);

  const startCapture = useCallback(async () => {
    await teardownCapture();
    setState('loading');
    setErrorMsg(null);
    setUsingWebSpeech(false);

    const startWebSpeechFallback = () => {
      const Ctor = getSpeechRecognitionCtor();
      if (!Ctor) {
        setState('listening');
        setUsingWebSpeech(true);
        return;
      }
      try {
        const rec = new Ctor();
        rec.continuous = true;
        rec.interimResults = true;
        if (lang !== 'auto') {
          rec.lang = lang === 'pl' ? 'pl-PL' : lang === 'de' ? 'de-DE' : 'en-US';
        }
        rec.onresult = (ev) => {
          let nextFinal = '';
          let nextInterim = '';
          for (let i = 0; i < ev.results.length; i += 1) {
            const res = ev.results[i];
            if (!res) continue;
            const text = res[0]?.transcript ?? '';
            if (res.isFinal) nextFinal += `${text} `;
            else nextInterim += text;
          }
          setCommitted(nextFinal.trim());
          setInterim(nextInterim.trim());
          setLevel(0.65);
        };
        rec.onerror = (ev) => {
          if (ev.error === 'not-allowed') {
            setErrorMsg(t('dictationMicDenied'));
            setState('error');
          }
        };
        rec.start();
        recognitionRef.current = rec;
        setUsingWebSpeech(true);
        setState('listening');
      } catch (err) {
        setErrorMsg(
          t('dictationFailed', { error: err instanceof Error ? err.message : String(err) }),
        );
        setState('error');
      }
    };

    if (isTauriRuntime()) {
      try {
        const started = await speechDictationStart({
          language: lang,
          modelId: settings?.whisperModel || 'whisper-small',
          sampleRate: 16000,
        });
        if (started.sessionId && started.runtimeAvailable && started.modelInstalled) {
          sessionIdRef.current = started.sessionId;
          if (typeof navigator !== 'undefined' && navigator.mediaDevices?.getUserMedia) {
            try {
              const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
              mediaStreamRef.current = stream;
              const AudioCtx = window.AudioContext;
              if (AudioCtx) {
                const ctx = new AudioCtx({ sampleRate: 16000 });
                audioCtxRef.current = ctx;
                const source = ctx.createMediaStreamSource(stream);
                const processor = ctx.createScriptProcessor(4096, 1, 1);
                processor.onaudioprocess = (ev) => {
                  const ch = ev.inputBuffer.getChannelData(0);
                  const copy = new Float32Array(ch.length);
                  copy.set(ch);
                  pcmQueueRef.current.push(copy);
                  let sq = 0;
                  for (let i = 0; i < ch.length; i += 1) sq += ch[i]! * ch[i]!;
                  const rms = Math.min(1, Math.sqrt(sq / Math.max(1, ch.length)) * 4);
                  setLevel(Math.max(0.15, rms));
                };
                source.connect(processor);
                processor.connect(ctx.destination);
                flushTimerRef.current = setInterval(() => {
                  const sid = sessionIdRef.current;
                  if (!sid || pcmQueueRef.current.length === 0) return;
                  const chunks = pcmQueueRef.current.splice(0, pcmQueueRef.current.length);
                  const totalLen = chunks.reduce((acc, c) => acc + c.length, 0);
                  const merged = new Float32Array(totalLen);
                  let offset = 0;
                  for (const c of chunks) {
                    merged.set(c, offset);
                    offset += c.length;
                  }
                  const b64 = encodeFloat32PcmBase64(merged);
                  void speechDictationPushPcm(sid, b64)
                    .then((upd) => {
                      setCommitted(upd.committed);
                      setInterim(upd.provisional);
                      if (upd.error) {
                        setErrorMsg(t('dictationFailed', { error: upd.error }));
                      }
                    })
                    .catch(() => {});
                }, 700);
              }
              setState('listening');
              return;
            } catch {
              setErrorMsg(t('dictationMicDenied'));
              setState('error');
              return;
            }
          }
          setState('listening');
          return;
        }
      } catch {
        // Fall through to Web Speech API
      }
    }

    startWebSpeechFallback();
  }, [lang, settings?.whisperModel, t, teardownCapture]);

  useEffect(() => {
    if (requested && unavailable) stopDictation();
  }, [requested, unavailable, stopDictation]);

  useEffect(() => {
    if (!open) {
      setCommitted('');
      setInterim('');
      setConfirmDiscard(false);
      void teardownCapture();
      return;
    }
    void startCapture();
    return () => {
      void teardownCapture();
    };
  }, [open, startCapture, teardownCapture]);

  useEffect(() => {
    if (!open) return;
    return subscribeDictationUpdate((upd) => {
      if (sessionIdRef.current && upd.sessionId !== sessionIdRef.current) return;
      setCommitted(upd.committed);
      setInterim(upd.provisional);
      setLevel(Math.max(0.15, Math.min(1, upd.level * 4)));
    });
  }, [open]);

  const fullText = [committed.trim(), interim.trim()].filter(Boolean).join(' ');

  const handleInsert = useCallback(() => {
    const toInsert = fullText;
    if (!toInsert || inserting) return;
    const detail: DictationInsertDetail = { text: toInsert, target, handled: false };
    const event = new CustomEvent('brulion:dictation-insert', {
      detail,
      cancelable: true,
    });
    window.dispatchEvent(event);
    const { activeDestination, chatSidePaneOpen } = useAppStore.getState();
    const handled =
      detail.handled === true ||
      event.defaultPrevented ||
      (target === 'chat' && (activeDestination === 'agents' || chatSidePaneOpen));
    if (!handled) return;
    const inserted = () => {
      pushToast({
        id: `dictation-inserted-${Date.now()}`,
        message: t('dictationInserted'),
        tone: 'success',
      });
    };
    if (!detail.saved) {
      setCommitted('');
      setInterim('');
      inserted();
      return;
    }
    // The text stays here until it is in the note: whoever could not save it has said why.
    setInserting(true);
    detail.saved
      .then((isSaved) => {
        if (!isSaved) return;
        // (More may have been dictated meanwhile.)
        setCommitted((now) => (now.startsWith(committed) ? now.slice(committed.length) : now));
        setInterim((now) => (now === interim ? '' : now));
        inserted();
      })
      .finally(() => setInserting(false));
  }, [fullText, committed, interim, inserting, target, pushToast, t]);

  const handleStopClick = useCallback(() => {
    if (fullText.length > 0 && !confirmDiscard) {
      setConfirmDiscard(true);
      return;
    }
    setConfirmDiscard(false);
    stopDictation();
  }, [fullText, confirmDiscard, stopDictation]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && fullText.length > 0) {
        e.preventDefault();
        handleInsert();
      } else if (e.key === 'Escape') {
        e.preventDefault();
        stopDictation();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, fullText, handleInsert, stopDictation]);

  if (!open) return null;

  const langLabel =
    lang === 'auto' ? t('dictationLangAuto') : lang.toUpperCase();

  return (
    <div
      className="dictation-bar"
      role="region"
      aria-label={t('dictationBarAria')}
      data-testid="dictation-bar"
      data-state={state}
    >
      <span className="dictation-bar__dot" aria-hidden="true" />
      <span
        className="dictation-bar__levels"
        aria-hidden="true"
        style={{ '--asm-level': String(level) } as React.CSSProperties}
      >
        <i />
        <i />
        <i />
        <i />
        <i />
      </span>

      <button
        type="button"
        className="dictation-bar__lang"
        aria-haspopup="listbox"
        aria-label={t('dictationLanguage')}
        data-testid="dictation-lang"
        onClick={() => {
          const nextIdx = (LANGS.indexOf(lang) + 1) % LANGS.length;
          setLang(LANGS[nextIdx]!);
        }}
      >
        {langLabel}
      </button>

      {usingWebSpeech ? <Badge kind="neutral">{t('dictationFallback')}</Badge> : null}

      {confirmDiscard ? (
        <InlineConfirm
          prompt={t('dictationDiscardConfirm')}
          confirmLabel={t('dictationDiscard')}
          onConfirm={() => {
            setConfirmDiscard(false);
            stopDictation();
          }}
          onCancel={() => setConfirmDiscard(false)}
        />
      ) : state === 'error' && errorMsg ? (
        <div className="dictation-bar__error" role="alert" data-testid="dictation-error">
          {errorMsg}
        </div>
      ) : (
        <div
          className="dictation-bar__text"
          role="log"
          aria-live="polite"
          aria-relevant="additions"
          data-testid="dictation-transcript"
        >
          <bdi>
            {state === 'loading' ? (
              <span className="dictation-bar__empty">{t('dictationLoading')}</span>
            ) : committed || interim ? (
              <>
                <span className="dictation-bar__final">{committed}</span>
                {interim ? (
                  <span className="dictation-bar__interim" aria-hidden="true">
                    {committed ? ` ${interim}` : interim}
                  </span>
                ) : null}
              </>
            ) : (
              <span className="dictation-bar__empty">{t('dictationEmpty')}</span>
            )}
          </bdi>
        </div>
      )}

      {!confirmDiscard ? (
        <>
          <Button
            type="button"
            variant="primary"
            size="sm"
            disabled={fullText.length === 0 || inserting}
            data-testid="dictation-insert"
            onClick={handleInsert}
          >
            {t('dictationInsert')}
          </Button>
          <button
            type="button"
            className="asm-icon-btn"
            aria-label={t('dictationStop')}
            title={t('dictationStop')}
            data-testid="dictation-stop"
            onClick={handleStopClick}
          >
            <Square size={14} />
          </button>
        </>
      ) : null}
    </div>
  );
}
