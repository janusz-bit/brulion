import {
  AlertTriangle,
  Camera,
  Check,
  ChevronLeft,
  ChevronRight,
  Eye,
  EyeOff,
  Image as ImageIcon,
  QrCode,
  X,
} from 'lucide-react';
import { type ClipboardEvent, type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { Badge, Button, EmptyState, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { PageQrResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export interface PageQrModalProps {
  open: boolean;
  pageId: string;
  pageTitle: string;
  onClose: () => void;
}

type QrModeTab = 'note' | 'pairing' | 'scan';
type QrScope = 'page' | 'block';
type QrTextFormat = 'plain' | 'markdown';
type QrPayloadKind = 'recovery' | 'custom';
type CameraState = 'idle' | 'requesting' | 'live' | 'denied' | 'unsupported';

interface BarcodeDetectorLike {
  detect: (source: ImageBitmapSource) => Promise<Array<{ rawValue: string }>>;
}

declare global {
  interface Window {
    BarcodeDetector?: new (options?: { formats?: string[] }) => BarcodeDetectorLike;
  }
}

const QUIET_ZONE_MODULES = 4;
const SENSITIVE_REVEAL_SECONDS = 60;

/** The batch of headerless parts, collected in the order they are scanned. */
const SEQUENTIAL_BATCH = 'sequential';

type ParsedQrChunk =
  | { kind: 'headered'; batchKey: string; index: number; total: number; body: string }
  | { kind: 'sequential'; body: string };

/**
 * Parses a QR payload. One with a multi-part header (`BRULION:id:i/n\n…` or `[i/n] …`) names its
 * place; any other is the next part of a headerless batch, the way Brulion's own codes come
 * (`page.qr` encodes the bare parts `brulion-qr`'s `split_text` makes, cut right after a line
 * break or a space). The body keeps every byte: boundary whitespace is part of the note.
 */
function parseQrPayloadChunk(raw: string): ParsedQrChunk {
  const brulionMatch = /^BRULION:([^:\s]+):(\d+)\/(\d+)\r?\n([\s\S]*)$/i.exec(raw);
  if (brulionMatch) {
    const total = Math.max(1, Number(brulionMatch[3]));
    const index = Math.min(total, Math.max(1, Number(brulionMatch[2])));
    return {
      kind: 'headered',
      batchKey: brulionMatch[1] ?? 'default',
      index,
      total,
      body: brulionMatch[4] ?? '',
    };
  }
  // One space separates the header from the body; any more belong to the body.
  const bracketMatch = /^\[(\d+)\/(\d+)\] ?([\s\S]*)$/.exec(raw);
  if (bracketMatch) {
    const total = Math.max(1, Number(bracketMatch[2]));
    const index = Math.min(total, Math.max(1, Number(bracketMatch[1])));
    return {
      kind: 'headered',
      batchKey: `parts-${total}`,
      index,
      total,
      body: bracketMatch[3] ?? '',
    };
  }
  return { kind: 'sequential', body: raw };
}

function formatRevealTimer(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${m}:${String(r).padStart(2, '0')}`;
}

export function PageQrModal({ open, pageId, pageTitle, onClose }: PageQrModalProps) {
  const { t, tp } = useI18n();
  const qr = useAppStore((s) => s.pageQr);
  const activePage = useAppStore((s) => s.activePage);
  const editorBlocks = activePage?.blocks ?? [];
  const loadPageQr = useAppStore((s) => s.loadPageQr);
  const encodeQrText = useAppStore((s) => s.encodeQrText);
  const receiveQrText = useAppStore((s) => s.receiveQrText);
  const navigate = useAppStore((s) => s.navigate);
  const clearPageQr = useAppStore((s) => s.clearPageQr);

  const [mode, setMode] = useState<QrModeTab>('note');
  const [scope, setScope] = useState<QrScope>('page');
  const [blockIndex, setBlockIndex] = useState(0);
  const [format, setFormat] = useState<QrTextFormat>('markdown');
  const [loadingNoteQr, setLoadingNoteQr] = useState(false);
  const [partIdx, setPartIdx] = useState(0);

  // Pairing / Key state
  const [payloadKind, setPayloadKind] = useState<QrPayloadKind>('custom');
  const [customSecret, setCustomSecret] = useState('');
  const [pairingQr, setPairingQr] = useState<PageQrResult | null>(null);
  const [revealed, setRevealed] = useState(false);
  const [revealSecondsLeft, setRevealSecondsLeft] = useState(SENSITIVE_REVEAL_SECONDS);

  // Scan / Receive state
  // The Android app asks for no camera permission on purpose (docs/PRIVACY.md), so its WebView
  // refuses every `getUserMedia()`: a code is read from a photo taken with the camera app.
  const isAndroid = useAppStore((s) => s.platform === 'android');
  const canDecodeImage =
    typeof window !== 'undefined' && typeof window.BarcodeDetector === 'function';
  const hasLiveScan =
    !isAndroid &&
    canDecodeImage &&
    typeof navigator !== 'undefined' &&
    Boolean(navigator.mediaDevices?.getUserMedia);
  const [cameraState, setCameraState] = useState<CameraState>(
    hasLiveScan ? 'idle' : 'unsupported',
  );
  const [cameras, setCameras] = useState<MediaDeviceInfo[]>([]);
  const [selectedCameraId, setSelectedCameraId] = useState('');
  const [pasteInput, setPasteInput] = useState('');
  const [scanBatchKey, setScanBatchKey] = useState<string | null>(null);
  const [scanTotal, setScanTotal] = useState(0);
  const [scanChunks, setScanChunks] = useState<Record<number, string>>({});
  const [lastChunkIdx, setLastChunkIdx] = useState<number | null>(null);
  const [scanError, setScanError] = useState<string | null>(null);
  const [scanMismatch, setScanMismatch] = useState(false);
  const [saveTitle, setSaveTitle] = useState('');
  const [savingScan, setSavingScan] = useState(false);
  const [savedResult, setSavedResult] = useState<{ pageId: string; title: string } | null>(null);

  const videoRef = useRef<HTMLVideoElement | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const scanLoopRef = useRef<number | null>(null);
  const imageInputRef = useRef<HTMLInputElement | null>(null);
  // The timer that takes the mark off the part that came last: one at a time, and none left
  // once the dialog is gone.
  const chunkFlashTimer = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (chunkFlashTimer.current !== null) {
        window.clearTimeout(chunkFlashTimer.current);
        chunkFlashTimer.current = null;
      }
    },
    [],
  );

  const stopCamera = () => {
    if (scanLoopRef.current !== null) {
      window.clearInterval(scanLoopRef.current);
      scanLoopRef.current = null;
    }
    if (streamRef.current) {
      for (const track of streamRef.current.getTracks()) {
        track.stop();
      }
      streamRef.current = null;
    }
    if (videoRef.current) {
      videoRef.current.srcObject = null;
    }
    setCameraState((prev) => (prev === 'unsupported' ? 'unsupported' : 'idle'));
  };

  // Stop camera and re-blur/clear secrets on close / tab switch / document hidden
  useEffect(() => {
    if (!open) {
      stopCamera();
      clearPageQr();
      setRevealed(false);
      setCustomSecret('');
      setPairingQr(null);
      setPartIdx(0);
      setMode('note');
      setSavedResult(null);
      return;
    }
    const onVisChange = () => {
      if (document.hidden) {
        setRevealed(false);
      }
    };
    document.addEventListener('visibilitychange', onVisChange);
    return () => {
      document.removeEventListener('visibilitychange', onVisChange);
      stopCamera();
    };
  }, [open, clearPageQr]);

  useEffect(() => {
    if (mode !== 'pairing') {
      setRevealed(false);
    }
    if (mode !== 'scan') {
      stopCamera();
    }
  }, [mode]);

  // Countdown for sensitive Pairing / Key QR reveal
  useEffect(() => {
    if (!revealed) {
      setRevealSecondsLeft(SENSITIVE_REVEAL_SECONDS);
      return;
    }
    const timer = window.setInterval(() => {
      setRevealSecondsLeft((prev) => {
        if (prev <= 1) {
          setRevealed(false);
          return SENSITIVE_REVEAL_SECONDS;
        }
        return prev - 1;
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }, [revealed]);

  // Fetch note / block QR when options change
  useEffect(() => {
    if (!open || mode !== 'note') return;
    setPartIdx(0);
    setLoadingNoteQr(true);
    void loadPageQr(pageId, {
      ...(scope === 'block' && editorBlocks.length > 0 ? { blockIndex } : {}),
      format,
    })
      .catch(() => {})
      .finally(() => setLoadingNoteQr(false));
  }, [open, mode, pageId, scope, blockIndex, format, editorBlocks.length, loadPageQr]);

  // Encode custom secret QR in Pairing / Key mode
  useEffect(() => {
    if (!open || mode !== 'pairing') return;
    if (payloadKind === 'recovery') {
      setPairingQr(null);
      return;
    }
    const text = customSecret.trim();
    if (!text) {
      setPairingQr(null);
      return;
    }
    let cancelled = false;
    void encodeQrText(t('lifecycleQrPayloadCustom'), text)
      .then((res) => {
        if (!cancelled) {
          setPairingQr(res);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setPairingQr(null);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [open, mode, payloadKind, customSecret, encodeQrText, t]);

  const activeNoteQr = qr && qr.pageId === pageId ? qr : null;
  const activeQr = mode === 'pairing' ? pairingQr : activeNoteQr;
  const activePart = activeQr?.parts[partIdx] ?? activeQr?.parts[0] ?? null;

  const renderQrSvg = (part: PageQrResult['parts'][number], title: string, hidden: boolean) => {
    const darkModules: Array<{ x: number; y: number }> = [];
    for (let y = 0; y < part.rows.length; y += 1) {
      const row = part.rows[y] ?? '';
      for (let x = 0; x < row.length; x += 1) {
        if (row[x] === '1') {
          darkModules.push({ x, y });
        }
      }
    }
    const totalSide = part.size + QUIET_ZONE_MODULES * 2;
    return (
      <svg
        className="qr-svg"
        data-testid="qr-code-svg"
        viewBox={`0 0 ${totalSide} ${totalSide}`}
        role="img"
        aria-hidden={hidden ? 'true' : undefined}
        aria-label={
          hidden ? t('lifecycleQrHiddenLabel') : `${title} (${part.index}/${part.total})`
        }
        shapeRendering="crispEdges"
      >
        <rect
          x={0}
          y={0}
          width={totalSide}
          height={totalSide}
          fill="var(--brulion-preview-light-bg)"
        />
        {darkModules.map((mod) => (
          <rect
            key={`${mod.x}-${mod.y}`}
            x={mod.x + QUIET_ZONE_MODULES}
            y={mod.y + QUIET_ZONE_MODULES}
            width={1}
            height={1}
            fill="var(--brulion-preview-dark-bg)"
          />
        ))}
      </svg>
    );
  };

  // The batch as the last ingested part left it, ahead of the next render: two camera reads can
  // come before React renders the first.
  const scanBatchRef = useRef({ batchKey: scanBatchKey, total: scanTotal, chunks: scanChunks });
  scanBatchRef.current = { batchKey: scanBatchKey, total: scanTotal, chunks: scanChunks };

  // Scan chunk ingestion
  const ingestDecodedText = (raw: string) => {
    // Only the emptiness check trims: the part itself keeps its boundary whitespace.
    if (!raw.trim()) return;
    setScanError(null);
    const current = scanBatchRef.current;
    const parsed = parseQrPayloadChunk(raw);
    const batchKey = parsed.kind === 'sequential' ? SEQUENTIAL_BATCH : parsed.batchKey;
    if (
      current.batchKey !== null &&
      (batchKey !== current.batchKey || (parsed.kind === 'headered' && parsed.total !== current.total))
    ) {
      setScanMismatch(true);
      return;
    }
    let index: number;
    let total: number;
    if (parsed.kind === 'sequential') {
      // The camera reads the code in view again every sweep: a part already collected is that
      // same code again, not a new part.
      if (Object.values(current.chunks).includes(parsed.body)) return;
      index = Object.keys(current.chunks).length + 1;
      total = index;
    } else {
      index = parsed.index;
      total = parsed.total;
    }
    const chunks = { ...current.chunks, [index]: parsed.body };
    scanBatchRef.current = { batchKey, total, chunks };
    setScanMismatch(false);
    setScanBatchKey(batchKey);
    setScanTotal(total);
    setScanChunks(chunks);
    if (!saveTitle.trim() && index === 1) {
      const firstLine = parsed.body
        .split('\n')[0]
        ?.replace(/^#+\s*/, '')
        .trim()
        .slice(0, 48);
      if (firstLine) setSaveTitle(firstLine);
    }
    setLastChunkIdx(index);
    if (chunkFlashTimer.current !== null) {
      window.clearTimeout(chunkFlashTimer.current);
    }
    chunkFlashTimer.current = window.setTimeout(() => {
      chunkFlashTimer.current = null;
      setLastChunkIdx(null);
    }, 250);
  };

  const ingestDecodedTextRef = useRef(ingestDecodedText);
  ingestDecodedTextRef.current = ingestDecodedText;

  const resetScan = () => {
    scanBatchRef.current = { batchKey: null, total: 0, chunks: {} };
    setScanBatchKey(null);
    setScanTotal(0);
    setScanChunks({});
    setScanMismatch(false);
    setScanError(null);
    setPasteInput('');
    setSaveTitle('');
    setSavedResult(null);
  };

  const startCamera = async (deviceId?: string) => {
    if (!hasLiveScan || !navigator.mediaDevices?.getUserMedia) {
      setCameraState('unsupported');
      return;
    }
    stopCamera();
    setCameraState('requesting');
    setScanError(null);
    try {
      const constraints: MediaStreamConstraints = {
        video: deviceId ? { deviceId: { exact: deviceId } } : { facingMode: 'environment' },
      };
      const stream = await navigator.mediaDevices.getUserMedia(constraints);
      streamRef.current = stream;
      if (videoRef.current) {
        videoRef.current.srcObject = stream;
        await videoRef.current.play().catch(() => {});
      }
      if (navigator.mediaDevices.enumerateDevices) {
        const devs = await navigator.mediaDevices.enumerateDevices();
        setCameras(devs.filter((d) => d.kind === 'videoinput'));
      }
      setCameraState('live');
      if (window.BarcodeDetector) {
        const detector = new window.BarcodeDetector({ formats: ['qr_code'] });
        scanLoopRef.current = window.setInterval(() => {
          const vid = videoRef.current;
          if (!vid || vid.readyState < 2) return;
          void detector
            .detect(vid)
            .then((codes) => {
              const first = codes[0]?.rawValue;
              if (first) ingestDecodedTextRef.current(first);
            })
            .catch(() => {});
        }, 350);
      }
    } catch {
      setCameraState('denied');
    }
  };

  const decodeImageFile = async (file: File) => {
    setScanError(null);
    if (!window.BarcodeDetector || typeof createImageBitmap !== 'function') {
      setScanError(t('lifecycleQrScanUnsupported'));
      return;
    }
    try {
      const bitmap = await createImageBitmap(file);
      const detector = new window.BarcodeDetector({ formats: ['qr_code'] });
      const results = await detector.detect(bitmap);
      bitmap.close?.();
      const first = results[0]?.rawValue;
      if (!first) {
        setScanError(t('lifecycleQrScanNoCode'));
      } else {
        ingestDecodedText(first);
      }
    } catch {
      setScanError(t('lifecycleQrScanNoCode'));
    }
  };

  const handlePaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    const items = Array.from(e.clipboardData?.items ?? []);
    const imgItem = items.find((i) => i.type.startsWith('image/'));
    if (imgItem) {
      const file = imgItem.getAsFile();
      if (file) {
        e.preventDefault();
        void decodeImageFile(file);
      }
      return;
    }
    // Pasted text is one whole part: take it as it is and leave the box empty for the next one.
    const text = e.clipboardData?.getData('text/plain') ?? '';
    if (text) {
      e.preventDefault();
      setPasteInput('');
      ingestDecodedText(text);
    }
  };

  const addTypedPart = () => {
    if (!pasteInput.trim()) return;
    ingestDecodedText(pasteInput);
    setPasteInput('');
  };

  const receivedCount = Object.keys(scanChunks).length;
  const isSequentialScan = scanBatchKey === SEQUENTIAL_BATCH;
  // A headerless batch has no count to reach: it is done when the person saves it.
  const isScanComplete = scanTotal > 0 && receivedCount >= scanTotal;
  const assembledText =
    scanTotal > 0
      ? Array.from({ length: scanTotal }, (_, i) => scanChunks[i + 1] ?? '').join('')
      : '';

  const handleSaveReceived = async (target: 'page' | 'journal') => {
    if (!isScanComplete || !assembledText.trim() || savingScan) return;
    setSavingScan(true);
    setScanError(null);
    try {
      const res = await receiveQrText({
        text: assembledText,
        target,
        ...(target === 'page' && saveTitle.trim() ? { title: saveTitle.trim() } : {}),
      });
      if (res?.ok) {
        stopCamera();
        setSavedResult({ pageId: res.pageId, title: res.title });
      }
    } catch (err) {
      setScanError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingScan(false);
    }
  };

  const handleNoteKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (mode !== 'note' || !activeNoteQr || activeNoteQr.parts.length <= 1) return;
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    if (e.key === 'ArrowLeft') {
      e.preventDefault();
      setPartIdx((prev) => Math.max(0, prev - 1));
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      setPartIdx((prev) => Math.min(activeNoteQr.parts.length - 1, prev + 1));
    } else if (e.key === 'Home') {
      e.preventDefault();
      setPartIdx(0);
    } else if (e.key === 'End') {
      e.preventDefault();
      setPartIdx(activeNoteQr.parts.length - 1);
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('lifecycleQrTitle')}
      className="lifecycle-modal"
    >
      <div className="lifecycle-modal__header" data-testid="page-qr-modal">
        <div className="lifecycle-modal__heading">
          <QrCode size={18} aria-hidden="true" />
          <h2>{t('lifecycleQrTitle')}</h2>
        </div>
        <Button
          variant="icon"
          aria-label={t('close')}
          onClick={onClose}
          icon={<X size={16} />}
        />
      </div>

      <div role="presentation" className="lifecycle-modal__body qr-modal-body" onKeyDown={handleNoteKeyDown}>
        <SegmentedControl<QrModeTab>
          role="tablist"
          block
          ariaLabel={t('lifecycleQrModeLabel')}
          data-testid="qr-mode"
          testIdPrefix="qr-mode"
          value={mode}
          onChange={setMode}
          options={[
            { value: 'note', label: t('lifecycleQrModeNote') },
            { value: 'pairing', label: t('lifecycleQrModePairing') },
            { value: 'scan', label: t('lifecycleQrModeScan') },
          ]}
        />

        {/* 1. Note / Block QR Tab */}
        {mode === 'note' ? (
          <div className="qr-controls" role="tabpanel" data-testid="qr-panel-note">
            <div className="qr-modal__title">{activeNoteQr?.title ?? pageTitle}</div>

            <div className="io-option-row">
              <span className="settings-sync-label">{t('lifecycleQrScopeLabel')}</span>
              <SegmentedControl<QrScope>
                role="radiogroup"
                ariaLabel={t('lifecycleQrScopeLabel')}
                data-testid="qr-scope"
                testIdPrefix="qr-scope"
                value={scope}
                onChange={(next) => {
                  setScope(next);
                  setPartIdx(0);
                }}
                options={[
                  { value: 'page', label: t('lifecycleQrScopePage') },
                  {
                    value: 'block',
                    label: t('lifecycleQrScopeBlock'),
                    disabled: editorBlocks.length === 0,
                    title: editorBlocks.length === 0 ? t('lifecycleQrNoBlocks') : undefined,
                  },
                ]}
              />
            </div>

            {scope === 'block' && editorBlocks.length > 0 ? (
              <div className="io-option-row">
                <label className="settings-sync-label" htmlFor="qr-block-select">
                  {t('lifecycleQrBlockLabel')}
                </label>
                <select
                  id="qr-block-select"
                  className="b-field"
                  data-testid="qr-block-select"
                  value={blockIndex}
                  onChange={(e) => {
                    setBlockIndex(Number(e.target.value));
                    setPartIdx(0);
                  }}
                >
                  {editorBlocks.map((b, idx) => (
                    <option key={b.id || idx} value={idx}>
                      {'\u00A0'.repeat(b.indent * 2)}
                      {(b.text || `Block ${idx + 1}`).slice(0, 60)}
                    </option>
                  ))}
                </select>
              </div>
            ) : null}

            <div className="io-option-row">
              <span className="settings-sync-label">{t('lifecycleQrFormatLabel')}</span>
              <SegmentedControl<QrTextFormat>
                role="radiogroup"
                ariaLabel={t('lifecycleQrFormatLabel')}
                data-testid="qr-format"
                testIdPrefix="qr-format"
                value={format}
                onChange={(next) => {
                  setFormat(next);
                  setPartIdx(0);
                }}
                options={[
                  { value: 'plain', label: t('lifecycleQrFormatPlain') },
                  { value: 'markdown', label: t('lifecycleQrFormatMarkdown') },
                ]}
              />
            </div>

            {activeNoteQr?.truncated ? (
              <div className="qr-modal__warning" role="status">
                <Badge kind="danger">{t('lifecycleQrTruncatedWarning')}</Badge>
              </div>
            ) : null}

            {!activePart ? (
              <EmptyState message={t('lifecycleQrEmpty')} />
            ) : (
              <>
                <div
                  className="qr-frame"
                  data-testid="qr-svg-frame"
                  aria-busy={loadingNoteQr ? 'true' : undefined}
                >
                  {renderQrSvg(activePart, activeNoteQr?.title ?? pageTitle, false)}
                </div>

                <div className="qr-modal__meta voice-meta">
                  {t('lifecycleQrModuleInfo', { size: activePart.size })}
                </div>

                {activeNoteQr && activeNoteQr.parts.length > 1 ? (
                  <>
                    <div className="qr-pagination" data-testid="qr-pagination">
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={partIdx === 0}
                        icon={<ChevronLeft size={14} />}
                        data-testid="qr-prev-btn"
                        onClick={() => setPartIdx((prev) => Math.max(0, prev - 1))}
                      >
                        {t('lifecycleQrPrevPart')}
                      </Button>
                      <span
                        className="voice-meta"
                        aria-live="polite"
                        data-testid="qr-part-counter"
                      >
                        {t('lifecycleQrPartCounter', {
                          index: activePart.index,
                          total: activePart.total,
                        })}
                      </span>
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={partIdx >= activeNoteQr.parts.length - 1}
                        icon={<ChevronRight size={14} />}
                        data-testid="qr-next-btn"
                        onClick={() =>
                          setPartIdx((prev) => Math.min(activeNoteQr.parts.length - 1, prev + 1))
                        }
                      >
                        {t('lifecycleQrNextPart')}
                      </Button>
                    </div>
                    <div className="qr-dots" data-testid="qr-part-dots" aria-hidden="true">
                      {activeNoteQr.parts.map((part, idx) => (
                        <span
                          key={part.index}
                          className={`qr-dot ${idx === partIdx ? 'qr-dot--active' : ''}`}
                        />
                      ))}
                    </div>
                  </>
                ) : null}
              </>
            )}
          </div>
        ) : null}

        {/* 2. Pairing / Key QR Tab */}
        {mode === 'pairing' ? (
          <div className="qr-controls" role="tabpanel" data-testid="qr-panel-pairing">
            <div className="io-option-row">
              <span className="settings-sync-label">{t('lifecycleQrPayloadLabel')}</span>
              <SegmentedControl<QrPayloadKind>
                role="radiogroup"
                ariaLabel={t('lifecycleQrPayloadLabel')}
                data-testid="qr-payload-kind"
                testIdPrefix="qr-payload-kind"
                value={payloadKind}
                onChange={(next) => {
                  setPayloadKind(next);
                  setRevealed(false);
                }}
                options={[
                  { value: 'recovery', label: t('lifecycleQrPayloadRecovery') },
                  { value: 'custom', label: t('lifecycleQrPayloadCustom') },
                ]}
              />
            </div>

            {payloadKind === 'custom' ? (
              <textarea
                rows={3}
                className="b-field voice-meta"
                data-testid="qr-custom-payload-input"
                placeholder={t('lifecycleQrCustomPlaceholder')}
                value={customSecret}
                onChange={(e) => {
                  setCustomSecret(e.target.value);
                  setRevealed(false);
                }}
              />
            ) : (
              <div data-testid="qr-pairing-empty">
                <EmptyState
                  message={t('lifecycleQrNoEncryption')}
                  action={
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => {
                        onClose();
                        void navigate({ destination: 'settings' });
                      }}
                    >
                      {t('lifecycleQrOpenSyncSettings')}
                    </Button>
                  }
                />
              </div>
            )}

            <div className="io-banner--warning" role="note" data-testid="qr-sensitive-warning">
              <AlertTriangle size={16} aria-hidden="true" />
              <div>
                <div>{t('lifecycleQrSensitiveTitle')}</div>
                <div className="voice-meta">{t('lifecycleQrSensitiveBody')}</div>
              </div>
            </div>

            {pairingQr?.parts[0] ? (
              <>
                <div
                  className="qr-sensitive"
                  data-revealed={revealed ? 'true' : 'false'}
                  style={{ marginInline: 'auto' }}
                >
                  <div className="qr-frame" data-testid="qr-svg-frame">
                    {renderQrSvg(pairingQr.parts[0], pairingQr.title, !revealed)}
                  </div>
                  {!revealed ? (
                    <div className="qr-sensitive__overlay">
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        icon={<Eye size={14} />}
                        aria-pressed={revealed}
                        data-testid="qr-reveal-btn"
                        onClick={() => setRevealed(true)}
                      >
                        {t('lifecycleQrRevealBtn')}
                      </Button>
                    </div>
                  ) : null}
                </div>

                {revealed ? (
                  <div className="io-oauth__status" role="status">
                    <span data-testid="qr-reveal-countdown">
                      {t('lifecycleQrRevealCountdown', {
                        time: formatRevealTimer(revealSecondsLeft),
                      })}
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      icon={<EyeOff size={14} />}
                      data-testid="qr-hide-btn"
                      onClick={() => setRevealed(false)}
                    >
                      {t('lifecycleQrHideBtn')}
                    </Button>
                  </div>
                ) : null}
              </>
            ) : null}
          </div>
        ) : null}

        {/* 3. Scan / Receive QR Tab */}
        {mode === 'scan' ? (
          <div className="qr-controls" role="tabpanel" data-testid="qr-panel-scan">
            {cameraState !== 'unsupported' ? (
              <>
                <div className="qr-viewfinder" data-testid="qr-scan-viewfinder">
                  {cameraState === 'live' ? (
                    <>
                      <video
                        ref={videoRef}
                        playsInline
                        muted
                        data-testid="qr-scan-video"
                      />
                      <div className="qr-viewfinder__reticle" aria-hidden="true" />
                    </>
                  ) : cameraState === 'requesting' ? (
                    <div className="io-oauth__status" data-testid="qr-scan-camera-status">
                      <Spinner size={16} />
                      <span>{t('lifecycleQrScanRequesting')}</span>
                    </div>
                  ) : (
                    <Camera size={28} aria-hidden="true" />
                  )}
                </div>

                <div className="io-panel__head">
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    icon={<Camera size={14} />}
                    data-testid="qr-scan-camera-btn"
                    onClick={() => {
                      if (cameraState === 'live') {
                        stopCamera();
                      } else {
                        void startCamera(selectedCameraId || undefined);
                      }
                    }}
                  >
                    {cameraState === 'live'
                      ? t('lifecycleQrScanStopBtn')
                      : t('lifecycleQrScanStartBtn')}
                  </Button>

                  {cameras.length > 1 ? (
                    <select
                      className="b-field"
                      aria-label={t('lifecycleQrScanCameraLabel')}
                      data-testid="qr-scan-camera-select"
                      value={selectedCameraId}
                      onChange={(e) => {
                        setSelectedCameraId(e.target.value);
                        if (cameraState === 'live') {
                          void startCamera(e.target.value);
                        }
                      }}
                    >
                      {cameras.map((cam, idx) => (
                        <option key={cam.deviceId || idx} value={cam.deviceId}>
                          {cam.label || `${t('lifecycleQrScanCameraLabel')} ${idx + 1}`}
                        </option>
                      ))}
                    </select>
                  ) : null}
                </div>

                {cameraState === 'denied' ? (
                  <div
                    className="io-banner--warning"
                    role="status"
                    data-testid="qr-scan-camera-status"
                  >
                    <AlertTriangle size={15} aria-hidden="true" />
                    <span>{t('lifecycleQrScanDenied')}</span>
                  </div>
                ) : null}
              </>
            ) : (
              <div className="voice-meta" data-testid="qr-scan-camera-status">
                {t(isAndroid && canDecodeImage ? 'lifecycleQrScanAndroidHint' : 'lifecycleQrScanUnsupported')}
              </div>
            )}

            <div className="settings-sync-field">
              <div className="settings-sync-input-row">
                <textarea
                  rows={2}
                  className="b-field voice-meta"
                  data-testid="qr-scan-paste-input"
                  placeholder={t('lifecycleQrScanPastePlaceholder')}
                  value={pasteInput}
                  onPaste={handlePaste}
                  onChange={(e) => {
                    const val = e.target.value;
                    setPasteInput(val);
                    // A part with a header names its place, so it can be taken as it is typed;
                    // a headerless one waits for "Add", or every keystroke would be a part.
                    if (val.trim() && parseQrPayloadChunk(val).kind === 'headered') {
                      ingestDecodedText(val);
                    }
                  }}
                />
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={!pasteInput.trim()}
                  data-testid="qr-scan-add-btn"
                  onClick={addTypedPart}
                >
                  {t('add')}
                </Button>
                <input
                  ref={imageInputRef}
                  type="file"
                  accept="image/*"
                  style={{ display: 'none' }}
                  data-testid="qr-scan-image-input"
                  onChange={(e) => {
                    const file = e.target.files?.[0];
                    if (file) void decodeImageFile(file);
                    e.target.value = '';
                  }}
                />
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  icon={<ImageIcon size={14} />}
                  data-testid="qr-scan-image-btn"
                  onClick={() => imageInputRef.current?.click()}
                >
                  {t('lifecycleQrScanImageBtn')}
                </Button>
              </div>
            </div>

            {scanMismatch ? (
              <div className="io-banner--warning" role="alert">
                <AlertTriangle size={15} aria-hidden="true" />
                <span>{t('lifecycleQrScanMismatch')}</span>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid="qr-scan-reset-btn"
                  onClick={resetScan}
                >
                  {t('lifecycleQrScanResetBtn')}
                </Button>
              </div>
            ) : null}

            {scanError ? (
              <div
                className="io-result-banner io-result-banner--error"
                data-testid="qr-scan-error"
                role="alert"
              >
                <span>{scanError}</span>
              </div>
            ) : null}

            {scanTotal > 0 ? (
              <>
                <div className="io-panel__head">
                  <ul
                    className="qr-chunks"
                    // oxlint-disable-next-line jsx-a11y/no-redundant-roles -- role=list on a ul without list markers keeps the list semantics in WebKit and VoiceOver, which drop them otherwise
                    role="list"
                    aria-label={t('lifecycleQrScanPartsLabel')}
                    data-testid="qr-scan-chunks"
                  >
                    {Array.from({ length: scanTotal }, (_, i) => {
                      const idx = i + 1;
                      const done = scanChunks[idx] !== undefined;
                      return (
                        <li
                          key={idx}
                          className={`qr-chunk ${done ? 'qr-chunk--done' : ''} ${
                            lastChunkIdx === idx ? 'qr-chunk--new' : ''
                          }`}
                          aria-label={
                            done
                              ? t('lifecycleQrScanPartDone', { index: idx })
                              : t('lifecycleQrScanPartMissing', { index: idx })
                          }
                          data-testid={`qr-scan-chunk-${idx}`}
                        >
                          {idx}
                          {done ? <Check size={11} aria-hidden="true" /> : null}
                        </li>
                      );
                    })}
                  </ul>
                  <span className="voice-meta" role="status" data-testid="qr-scan-progress">
                    {isSequentialScan
                      ? `${t('lifecycleQrScanPartsLabel')}: ${receivedCount}`
                      : tp('lifecycleQrScanProgress', scanTotal, { received: receivedCount })}
                  </span>
                </div>

                <pre className="qr-scan-preview" data-testid="qr-scan-preview">
                  {assembledText}
                </pre>

                <label className="settings-sync-field" htmlFor="qr-scan-title">
                  <span className="settings-sync-label">{t('lifecycleQrScanTitleLabel')}</span>
                  <input
                    id="qr-scan-title"
                    type="text"
                    className="b-field"
                    data-testid="qr-scan-title-input"
                    value={saveTitle}
                    onChange={(e) => setSaveTitle(e.target.value)}
                  />
                </label>

                <div className="qr-actions">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    data-testid="qr-scan-reset-btn"
                    onClick={resetScan}
                  >
                    {t('lifecycleQrScanResetBtn')}
                  </Button>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={!isScanComplete || savingScan}
                    data-testid="qr-scan-append-journal-btn"
                    onClick={() => void handleSaveReceived('journal')}
                  >
                    {t('lifecycleQrScanAppendJournalBtn')}
                  </Button>
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    loading={savingScan}
                    disabled={!isScanComplete}
                    data-testid="qr-scan-save-page-btn"
                    onClick={() => void handleSaveReceived('page')}
                  >
                    {t('lifecycleQrScanSavePageBtn')}
                  </Button>
                </div>
              </>
            ) : null}

            {savedResult ? (
              <div
                className="io-result-banner io-result-banner--ok"
                data-testid="qr-scan-result"
                role="status"
              >
                <Badge kind="success">
                  {t('lifecycleQrScanSaved', { title: savedResult.title })}
                </Badge>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    onClose();
                    void navigate({ destination: 'page', pageId: savedResult.pageId });
                  }}
                >
                  {t('lifecycleQrScanOpenBtn')}
                </Button>
              </div>
            ) : null}
          </div>
        ) : null}
      </div>
    </Modal>
  );
}
