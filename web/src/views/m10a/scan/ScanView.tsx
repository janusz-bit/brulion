import {
  CameraOff,
  ChevronLeft,
  ChevronRight,
  FileDown,
  Flashlight,
  FlashlightOff,
  ImagePlus,
  Maximize,
  Plus,
  RotateCcw,
  RotateCw,
  ScanSearch,
  SlidersHorizontal,
  SwitchCamera,
  Trash2,
  X,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type DragEvent,
  type KeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import { Button, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isEncryptedPageId, refuseLockedPage } from '@/shell/androidShareSave';
import { ToastSlot } from '@/shell/toastSlot';
import { useLatestWins } from '@/utils/latestWins';
import {
  diagLogEvent,
  docscanDetectCorners,
  docscanProcessPage,
  docscanSavePagesPdf,
  isTauriRuntime,
  type NormalizedCornerDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { M10aInlineConfirm } from '../shared/M10aPrimitives';
import '@/styles/views/ScanView.css';

export type ScanLook = 'original' | 'color' | 'gray' | 'bw';
export type ScanCorner = 'tl' | 'tr' | 'br' | 'bl';
export type ScanQuad = Record<ScanCorner, { x: number; y: number }>;
export type CameraState = 'requesting' | 'live' | 'denied' | 'unavailable' | 'error';

export interface ScanPage {
  id: string;
  sourceUrl: string;
  previewUrl: string;
  width: number;
  height: number;
  quad: ScanQuad;
  look: ScanLook;
  rotation: 0 | 90 | 180 | 270;
  brightness: number;
  contrast: number;
  /** The imported file's name, to say which one could not be read. */
  name?: string;
  /** What `previewUrl` was made from (`previewKey`). */
  previewKey?: string;
}

const DEFAULT_QUAD: ScanQuad = {
  tl: { x: 0.06, y: 0.06 },
  tr: { x: 0.94, y: 0.06 },
  br: { x: 0.94, y: 0.94 },
  bl: { x: 0.06, y: 0.94 },
};

const FULL_FRAME_QUAD: ScanQuad = {
  tl: { x: 0, y: 0 },
  tr: { x: 1, y: 0 },
  br: { x: 1, y: 1 },
  bl: { x: 0, y: 1 },
};

const CORNERS_ORDER: ScanCorner[] = ['tl', 'tr', 'br', 'bl'];

/** The longer side of a preview: it is only ever shown small. */
const PREVIEW_SIDE = 1024;

function clamp01(v: number): number {
  return Math.min(1, Math.max(0, v));
}

/** Where a point of the photo, in shares of it, is drawn once it is turned clockwise by `rotation`. */
function turnedShare({ x, y }: { x: number; y: number }, rotation: ScanPage['rotation']) {
  switch (rotation) {
    case 90:
      return { x: 1 - y, y: x };
    case 180:
      return { x: 1 - x, y: 1 - y };
    case 270:
      return { x: y, y: 1 - x };
    default:
      return { x, y };
  }
}

/** The point of the photo that is drawn at `shown` of the turned photo. */
function photoShare(shown: { x: number; y: number }, rotation: ScanPage['rotation']) {
  return turnedShare(shown, ((360 - rotation) % 360) as ScanPage['rotation']);
}

/** A page's look and adjustments as a filter: the stage and the canvas draw with the same one. */
function lookFilter({ look, brightness, contrast }: ScanPage): string {
  const bPct = Math.max(20, 100 + brightness);
  const cPct = Math.max(20, 100 + contrast);
  switch (look) {
    case 'gray':
      return `grayscale(100%) brightness(${bPct + 8}%) contrast(${cPct + 18}%)`;
    case 'bw':
      return `grayscale(100%) brightness(${bPct + 14}%) contrast(${cPct + 85}%)`;
    case 'color':
      return `saturate(118%) brightness(${bPct + 6}%) contrast(${cPct + 16}%)`;
    default:
      return `brightness(${bPct}%) contrast(${cPct}%)`;
  }
}

function quadToTuple(
  quad: ScanQuad,
): [NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto] {
  return [quad.tl, quad.tr, quad.br, quad.bl];
}

function tupleToQuad(
  arr: [NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto, NormalizedCornerDto],
): ScanQuad {
  return {
    tl: { x: clamp01(arr[0].x), y: clamp01(arr[0].y) },
    tr: { x: clamp01(arr[1].x), y: clamp01(arr[1].y) },
    br: { x: clamp01(arr[2].x), y: clamp01(arr[2].y) },
    bl: { x: clamp01(arr[3].x), y: clamp01(arr[3].y) },
  };
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunk = 8192;
  for (let i = 0; i < bytes.length; i += chunk) {
    const slice = bytes.subarray(i, Math.min(i + chunk, bytes.length));
    binary += String.fromCharCode(...slice);
  }
  return btoa(binary);
}

async function imageUrlToRgba(
  url: string,
  maxSide = 1280,
): Promise<{ rgbaBase64: string; width: number; height: number } | null> {
  if (typeof document === 'undefined') return null;
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => {
      const scale = Math.min(1, maxSide / Math.max(img.naturalWidth || 1, img.naturalHeight || 1));
      const w = Math.max(1, Math.round((img.naturalWidth || 1) * scale));
      const h = Math.max(1, Math.round((img.naturalHeight || 1) * scale));
      const canvas = document.createElement('canvas');
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        resolve(null);
        return;
      }
      ctx.drawImage(img, 0, 0, w, h);
      const data = ctx.getImageData(0, 0, w, h).data;
      resolve({ rgbaBase64: bytesToBase64(new Uint8Array(data.buffer)), width: w, height: h });
    };
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

/**
 * Pure-browser Canvas processor (crop/rotate/filter/brightness/contrast) used both for live
 * previews and as a seamless fallback when running outside Tauri.
 */
async function renderPageClientCanvas(
  page: ScanPage,
  asJpeg = false,
  maxSide = Infinity,
): Promise<string | null> {
  if (typeof document === 'undefined') return page.sourceUrl;
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => {
      const iw = img.naturalWidth || 800;
      const ih = img.naturalHeight || 1100;
      const minX = Math.min(page.quad.tl.x, page.quad.bl.x) * iw;
      const maxX = Math.max(page.quad.tr.x, page.quad.br.x) * iw;
      const minY = Math.min(page.quad.tl.y, page.quad.tr.y) * ih;
      const maxY = Math.max(page.quad.bl.y, page.quad.br.y) * ih;
      const cropW = Math.max(16, Math.round(maxX - minX));
      const cropH = Math.max(16, Math.round(maxY - minY));

      const swapped = page.rotation === 90 || page.rotation === 270;
      const outW = swapped ? cropH : cropW;
      const outH = swapped ? cropW : cropH;

      const scale = Math.min(1, maxSide / Math.max(outW, outH));
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.round(outW * scale));
      canvas.height = Math.max(1, Math.round(outH * scale));
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        resolve(page.sourceUrl);
        return;
      }

      ctx.save();
      ctx.translate(canvas.width / 2, canvas.height / 2);
      ctx.rotate((page.rotation * Math.PI) / 180);
      ctx.filter = lookFilter(page);
      const [w, h] = [cropW * scale, cropH * scale];
      ctx.drawImage(img, minX, minY, cropW, cropH, -w / 2, -h / 2, w, h);
      ctx.restore();

      try {
        resolve(canvas.toDataURL(asJpeg ? 'image/jpeg' : 'image/png', asJpeg ? 0.88 : undefined));
      } catch {
        resolve(page.sourceUrl);
      }
    };
    img.onerror = () => resolve(null);
    img.src = page.sourceUrl;
  });
}

/** Everything a page's preview is made from (its photo never changes). */
function previewKey({ look, rotation, brightness, contrast, quad }: ScanPage): string {
  const corners = quadToTuple(quad)
    .map(({ x, y }) => `${x.toFixed(4)},${y.toFixed(4)}`)
    .join(',');
  return `${look}:${rotation}:${brightness}:${contrast}:${corners}`;
}

function logPreviewFailure(err: unknown) {
  void diagLogEvent('app', 'warning', `a scanned page's preview failed: ${err instanceof Error ? err.message : String(err)}`);
}

/** The page as it will look, for its thumbnail; null when the engine cannot read the photo. */
async function renderPagePreview(page: ScanPage): Promise<string | null> {
  try {
    if (isTauriRuntime() && page.brightness === 0 && page.contrast === 0) {
      const rgba = await imageUrlToRgba(page.sourceUrl, PREVIEW_SIDE);
      if (rgba) {
        try {
          const processed = await docscanProcessPage({
            rgbaBase64: rgba.rgbaBase64,
            width: rgba.width,
            height: rgba.height,
            corners: quadToTuple(page.quad),
            look: page.look === 'gray' ? 'document' : page.look,
            rotationSteps: Math.round(page.rotation / 90),
          });
          return processed.pngDataUrl;
        } catch (err) {
          // The canvas below draws it.
          logPreviewFailure(err);
        }
      }
    }
    return await renderPageClientCanvas(page, false, PREVIEW_SIDE);
  } catch (err) {
    // The thumbnail stays the photo.
    logPreviewFailure(err);
    return page.sourceUrl;
  }
}

export function ScanView() {
  const { t } = useI18n();
  // The Android app omits CAMERA on purpose (docs/PRIVACY.md), so WebView getUserMedia()
  // always rejects with NotAllowedError; import photos instead without touching WebView camera.
  const isAndroid = useAppStore((s) => s.platform === 'android');
  const open = useAppStore((s) => s.scanViewOpen);
  const insertTargetPageId = useAppStore((s) => s.scanInsertTargetPageId);
  const closeScanView = useAppStore((s) => s.closeScanView);
  const loadAttachments = useAppStore((s) => s.loadAttachments);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);

  const [mode, setMode] = useState<'capture' | 'edit'>('capture');
  const [title, setTitle] = useState('');
  const [pages, setPages] = useState<ScanPage[]>([]);
  const [currentId, setCurrentId] = useState<string | null>(null);
  const [draftPage, setDraftPage] = useState<ScanPage | null>(null);
  const [insertLink, setInsertLink] = useState<boolean>(Boolean(insertTargetPageId));

  const [cameraState, setCameraState] = useState<CameraState>(
    isAndroid ? 'unavailable' : 'requesting',
  );
  const [facing, setFacing] = useState<'environment' | 'user'>('environment');
  const [canSwitch, setCanSwitch] = useState(false);
  const [torchSupported, setTorchSupported] = useState(false);
  const [torchOn, setTorchOn] = useState(false);
  const [flashFire, setFlashFire] = useState(false);

  const [detecting, setDetecting] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [draggingCorner, setDraggingCorner] = useState<ScanCorner | null>(null);
  const [loupePos, setLoupePos] = useState<{ x: number; y: number } | null>(null);
  const [adjustOpen, setAdjustOpen] = useState(false);
  const [saving, setSaving] = useState(false);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [liveMsg, setLiveMsg] = useState('');
  const [dragThumbIdx, setDragThumbIdx] = useState<number | null>(null);
  /** The pixel size of the photo in the stage, known once it is loaded. */
  const [photo, setPhoto] = useState<{ src: string; width: number; height: number } | null>(null);

  const videoRef = useRef<HTMLVideoElement | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const frameRef = useRef<HTMLDivElement | null>(null);
  const seqRef = useRef(0);

  const activePage = useMemo(() => {
    if (draftPage) return draftPage;
    return pages.find((p) => p.id === currentId) ?? null;
  }, [draftPage, pages, currentId]);

  /**
   * Invalidated by every `stopCamera()` (and so by every `startCamera()`, closing, leaving capture
   * mode, switching cameras and unmounting). A `startCamera()` whose ticket is no longer current
   * was superseded: it must not open, keep or show a camera, nor report its errors.
   */
  const cameraRequests = useLatestWins();

  const stopCamera = useCallback(() => {
    cameraRequests.invalidate();
    const stream = streamRef.current;
    if (stream) {
      for (const track of stream.getTracks()) {
        track.stop();
      }
      streamRef.current = null;
      if (videoRef.current && videoRef.current.srcObject === stream) {
        videoRef.current.srcObject = null;
      }
    }
    setTorchOn(false);
    setTorchSupported(false);
  }, [cameraRequests]);

  const startCamera = useCallback(async () => {
    stopCamera();
    if (isAndroid) {
      setCameraState('unavailable');
      return;
    }
    const ticket = cameraRequests.watch();
    const isCurrent = () => ticket.isCurrent();
    if (typeof navigator === 'undefined' || !navigator.mediaDevices?.getUserMedia) {
      setCameraState('unavailable');
      return;
    }
    setCameraState('requesting');
    try {
      const devices = await navigator.mediaDevices.enumerateDevices().catch(() => []);
      if (!isCurrent()) return;
      const videoInputs = devices.filter((d) => d.kind === 'videoinput');
      setCanSwitch(videoInputs.length >= 2);

      const stream = await navigator.mediaDevices.getUserMedia({
        video: { facingMode: { ideal: facing }, width: { ideal: 1920 }, height: { ideal: 1440 } },
        audio: false,
      });
      if (!isCurrent()) {
        // Closed, unmounted, left capture mode or switched cameras meanwhile: never keep it.
        for (const track of stream.getTracks()) {
          track.stop();
        }
        return;
      }
      streamRef.current = stream;
      const track = stream.getVideoTracks()[0];
      const caps = track?.getCapabilities?.() as { torch?: boolean } | undefined;
      setTorchSupported(Boolean(caps?.torch));
      if (videoRef.current) {
        videoRef.current.srcObject = stream;
        await videoRef.current.play().catch(() => {});
      }
      // A stop during `play()` has already stopped this stream and detached it.
      if (!isCurrent()) return;
      setCameraState('live');
    } catch (err) {
      if (!isCurrent()) return;
      const name = err instanceof DOMException ? err.name : '';
      if (name === 'NotAllowedError' || name === 'PermissionDeniedError') {
        setCameraState('denied');
      } else if (name === 'NotFoundError' || name === 'DevicesNotFoundError') {
        setCameraState('unavailable');
      } else {
        setCameraState('error');
      }
    }
  }, [cameraRequests, facing, isAndroid, stopCamera]);

  useEffect(() => {
    if (!open) {
      stopCamera();
      return;
    }
    setInsertLink(Boolean(insertTargetPageId));
    setConfirmDiscard(false);
    if (mode === 'capture' && !isAndroid) {
      void startCamera();
    } else {
      stopCamera();
      if (isAndroid) {
        setCameraState('unavailable');
      }
    }
    return () => {
      stopCamera();
    };
  }, [open, mode, isAndroid, insertTargetPageId, startCamera, stopCamera]);

  const resetAndClose = useCallback(() => {
    stopCamera();
    setPages([]);
    setDraftPage(null);
    setCurrentId(null);
    setTitle('');
    setMode('capture');
    setConfirmDiscard(false);
    closeScanView();
  }, [closeScanView, stopCamera]);

  const requestClose = useCallback(() => {
    if (confirmDiscard) {
      setConfirmDiscard(false);
      return;
    }
    if (pages.length > 0 || draftPage) {
      setConfirmDiscard(true);
    } else {
      resetAndClose();
    }
  }, [confirmDiscard, draftPage, pages.length, resetAndClose]);

  const runCornerDetect = useCallback(
    async (page: ScanPage) => {
      setDetecting(true);
      setLiveMsg(t('scanDetecting'));
      try {
        if (isTauriRuntime()) {
          const rgba = await imageUrlToRgba(page.sourceUrl, 900);
          if (rgba) {
            const res = await docscanDetectCorners(rgba.rgbaBase64, rgba.width, rgba.height);
            const nextQuad = tupleToQuad(res.corners);
            if (!res.detected) {
              setLiveMsg(t('scanDetectFailed'));
            }
            return nextQuad;
          }
        }
        return DEFAULT_QUAD;
      } catch {
        setLiveMsg(t('scanDetectFailed'));
        return FULL_FRAME_QUAD;
      } finally {
        setDetecting(false);
      }
    },
    [t],
  );

  const ingestImageUrl = useCallback(
    async (
      sourceUrl: string,
      { name, width = 800, height = 1100 }: { name?: string; width?: number; height?: number } = {},
    ) => {
      seqRef.current += 1;
      const newPage: ScanPage = {
        id: `scan-page-${seqRef.current}`,
        sourceUrl,
        previewUrl: sourceUrl,
        width,
        height,
        quad: DEFAULT_QUAD,
        look: 'color',
        rotation: 0,
        brightness: 0,
        contrast: 0,
        ...(name ? { name } : {}),
      };
      setDraftPage(newPage);
      setCurrentId(null);
      setMode('edit');
      const quad = await runCornerDetect(newPage);
      // The page may have been kept meanwhile; corners the person has moved stay theirs.
      const found = (p: ScanPage) => (p.id === newPage.id && p.quad === DEFAULT_QUAD ? { ...p, quad } : p);
      setDraftPage((prev) => prev && found(prev));
      setPages((prev) => prev.map(found));
    },
    [runCornerDetect],
  );

  const handleCaptureShutter = useCallback(() => {
    const video = videoRef.current;
    if (!video || cameraState !== 'live') return;
    setFlashFire(true);
    window.setTimeout(() => setFlashFire(false), 200);
    const w = video.videoWidth || 1280;
    const h = video.videoHeight || 960;
    const canvas = document.createElement('canvas');
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.drawImage(video, 0, 0, w, h);
    const dataUrl = canvas.toDataURL('image/jpeg', 0.92);
    void ingestImageUrl(dataUrl, { width: w, height: h });
  }, [cameraState, ingestImageUrl]);

  const handleImportFiles = useCallback(
    (files: FileList | File[] | null) => {
      if (!files || files.length === 0) return;
      const list = Array.from(files);
      const images = list.filter((f) => f.type.startsWith('image/') || /\.(jpe?g|png|webp)$/i.test(f.name));
      if (images.length === 0) {
        pushToast({
          id: `scan-bad-${Date.now()}`,
          message: t('scanUnsupportedFile', { name: list[0]?.name ?? '' }),
          tone: 'warning',
        });
        return;
      }
      for (const file of images) {
        const reader = new FileReader();
        reader.onload = () => {
          if (typeof reader.result === 'string') {
            if (images.length === 1) {
              void ingestImageUrl(reader.result, { name: file.name });
            } else {
              seqRef.current += 1;
              const pageObj: ScanPage = {
                id: `scan-page-${seqRef.current}`,
                sourceUrl: reader.result,
                previewUrl: reader.result,
                width: 800,
                height: 1100,
                quad: DEFAULT_QUAD,
                look: 'color',
                rotation: 0,
                brightness: 0,
                contrast: 0,
                name: file.name,
              };
              setPages((prev) => [...prev, pageObj]);
              setCurrentId(pageObj.id);
              setDraftPage(null);
              setMode('edit');
            }
          }
        };
        reader.readAsDataURL(file);
      }
    },
    [ingestImageUrl, pushToast, t],
  );

  const patchActivePage = useCallback(
    (patch: Partial<ScanPage>) => {
      if (draftPage) {
        setDraftPage((prev) => (prev ? { ...prev, ...patch } : prev));
      } else if (currentId) {
        setPages((prev) => prev.map((p) => (p.id === currentId ? { ...p, ...patch } : p)));
      }
    },
    [currentId, draftPage],
  );

  /**
   * The pages there are, for what comes back after one has gone. None once the scanner is closed:
   * the shell unmounts it, and one opened again numbers its pages anew.
   */
  const livePages = useRef(new Set<string>());
  useEffect(() => {
    livePages.current = new Set(open ? [...pages, ...(draftPage ? [draftPage] : [])].map((p) => p.id) : []);
    return () => {
      livePages.current = new Set();
    };
  }, [open, pages, draftPage]);

  /** A picture the engine cannot read is said so, and is no page. */
  const dropUnreadable = useCallback(
    (page: ScanPage) => {
      if (!livePages.current.delete(page.id)) return;
      pushToast({
        id: `scan-bad-${page.id}`,
        // A photo of the camera has no name.
        message: page.name ? t('scanUnreadableFile', { name: page.name }) : t('scanUnreadablePhoto'),
        tone: 'warning',
      });
      setDraftPage((prev) => (prev?.id === page.id ? null : prev));
      setPages((prev) => prev.filter((p) => p.id !== page.id));
    },
    [pushToast, t],
  );

  // The page on the stage is gone: the last one there is, else back to the camera.
  useEffect(() => {
    if (mode !== 'edit' || activePage) return;
    const last = pages[pages.length - 1];
    if (last) setCurrentId(last.id);
    else setMode('capture');
  }, [mode, activePage, pages]);

  // Every page gets its preview, on the stage or not: one at a time (a phone's memory), the one on
  // the stage first. A page changed while its preview was made is made again.
  const previewBusy = useRef(false);
  const [previewsMade, setPreviewsMade] = useState(0);
  const stalePage = [activePage, ...pages, draftPage].find((p) => p && p.previewKey !== previewKey(p));
  const staleSignature = stalePage ? `${stalePage.id}:${previewKey(stalePage)}` : '';

  useEffect(() => {
    if (!open || !stalePage || previewBusy.current) return;
    // A moment's pause: a corner being dragged changes the page many times a second.
    const timer = window.setTimeout(() => {
      previewBusy.current = true;
      const key = previewKey(stalePage);
      void renderPagePreview(stalePage).then((previewUrl) => {
        previewBusy.current = false;
        if (previewUrl === null) {
          dropUnreadable(stalePage);
        } else {
          const made = (p: ScanPage) =>
            p.id === stalePage.id && previewKey(p) === key ? { ...p, previewUrl, previewKey: key } : p;
          setPages((prev) => prev.map(made));
          setDraftPage((prev) => prev && made(prev));
        }
        setPreviewsMade((n) => n + 1);
      });
    }, 120);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, staleSignature, previewsMade]);

  const handleKeepPage = useCallback(() => {
    if (draftPage) {
      setPages((prev) => [...prev, draftPage]);
      setDraftPage(null);
      setCurrentId(null);
    }
    setMode('capture');
  }, [draftPage]);

  const handleRetake = useCallback(() => {
    if (draftPage) {
      setDraftPage(null);
    }
    setMode('capture');
  }, [draftPage]);

  const handleMovePage = useCallback(
    (index: number, dir: -1 | 1) => {
      const target = index + dir;
      if (target < 0 || target >= pages.length) return;
      setPages((prev) => {
        const next = [...prev];
        const [item] = next.splice(index, 1);
        if (item) next.splice(target, 0, item);
        return next;
      });
      setLiveMsg(t('scanPageMoved', { position: target + 1, total: pages.length }));
    },
    [pages.length, t],
  );

  const handleDeletePage = useCallback(
    (id: string) => {
      const idx = pages.findIndex((p) => p.id === id);
      if (idx < 0) return;
      const removed = pages[idx]!;
      setPages((prev) => prev.filter((p) => p.id !== id));
      if (currentId === id) {
        const fallback = pages[idx + 1] ?? pages[idx - 1] ?? null;
        setCurrentId(fallback?.id ?? null);
        if (!fallback) setMode('capture');
      }
      pushToast({
        id: `scan-del-${Date.now()}`,
        message: t('scanPageDeletedToast'),
        tone: 'neutral',
        actionLabel: t('undoAction'),
        onAction: () => {
          setPages((prev) => {
            const copy = [...prev];
            copy.splice(Math.min(idx, copy.length), 0, removed);
            return copy;
          });
          setCurrentId(removed.id);
          setMode('edit');
        },
      });
    },
    [currentId, pages, pushToast, t],
  );

  const handleSavePdf = useCallback(async () => {
    const allPages = draftPage ? [...pages, draftPage] : pages;
    if (allPages.length === 0) return;
    setSaving(true);
    try {
      const jpegDataUrls: string[] = [];
      for (const pg of allPages) {
        const jpg = await renderPageClientCanvas(pg, true);
        if (jpg === null) {
          dropUnreadable(pg);
          return;
        }
        jpegDataUrls.push(jpg);
      }

      if (isTauriRuntime()) {
        const { client, activePage } = useAppStore.getState();
        const page = insertLink ? insertTargetPageId : null;
        // (The shell has the key of an encrypted page and the template of a note that is not written
        // yet, not the code that writes the PDF.)
        const isUnwritten = activePage?.id === page && Boolean(activePage?.unwritten);
        const pageOfShell = page && client && (isEncryptedPageId(page) || isUnwritten) ? page : null;
        if (client && pageOfShell) {
          const name = pageOfShell.replace(/^.*\//, '').replace(/\.[^.]+$/, '');
          await refuseLockedPage(client, pageOfShell, name, {
            lockedMessage: (locked) => t('androidSharePageLocked', { page: locked }),
          });
          // (A sync may have brought the encrypted page of a day that was not written yet.)
          if (isUnwritten) await client.call('page.read', { pageId: pageOfShell });
        }
        const res = await docscanSavePagesPdf({
          jpegDataUrls,
          ...(title.trim() ? { outputName: title.trim() } : {}),
          ...(page && !pageOfShell ? { insertIntoPageId: page } : {}),
        });
        let unlinked = '';
        if (client && pageOfShell) {
          const text = `- ${res.markdownEmbed}`;
          await client
            .call('page.append', { pageId: pageOfShell, text, separator: 'line' })
            .catch((err: unknown) => (unlinked = err instanceof Error ? err.message : String(err)));
        }
        // (The scan is saved: another try would save it twice.)
        pushToast({
          id: `scan-saved-${Date.now()}`,
          message: unlinked
            ? t('scanSavedNoLink', { path: res.savedPath, reason: unlinked })
            : t('scanSavedToast', { path: res.savedPath }),
          tone: unlinked ? 'danger' : 'success',
        });
        await loadAttachments();
        await refreshCoreData();
      } else {
        // Browser fallback: download first processed JPEG while preserving diacritics
        const safeName =
          (title.trim() || 'scan')
            .replace(/[<>:"/\\|?*\p{Cc}]+/gu, '-')
            .replace(/\s+/g, '-')
            .replace(/-+/g, '-')
            .replace(/^-|-$/g, '') || 'scan';
        const link = document.createElement('a');
        link.href = jpegDataUrls[0]!;
        link.download = `${safeName}.jpg`;
        link.click();
        pushToast({
          id: `scan-saved-web-${Date.now()}`,
          message: t('scanSavedToast', { path: `${safeName}.jpg` }),
          tone: 'success',
        });
      }
      resetAndClose();
    } catch (err) {
      pushToast({
        id: `scan-save-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setSaving(false);
    }
  }, [
    draftPage,
    dropUnreadable,
    insertLink,
    insertTargetPageId,
    loadAttachments,
    pages,
    pushToast,
    refreshCoreData,
    resetAndClose,
    t,
    title,
  ]);

  const handleCornerPointerDown = (corner: ScanCorner, e: ReactPointerEvent<HTMLButtonElement>) => {
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture?.(e.pointerId);
    setDraggingCorner(corner);
  };

  const handleFramePointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!draggingCorner || !activePage || !frameRef.current) return;
    const rect = frameRef.current.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const shown = {
      x: clamp01((e.clientX - rect.left) / rect.width),
      y: clamp01((e.clientY - rect.top) / rect.height),
    };
    patchActivePage({
      quad: { ...activePage.quad, [draggingCorner]: photoShare(shown, activePage.rotation) },
    });
    setLoupePos(shown);
  };

  const handleFramePointerUp = () => {
    setDraggingCorner(null);
    setLoupePos(null);
  };

  const handleCornerKeyDown = (corner: ScanCorner, e: KeyboardEvent<HTMLButtonElement>) => {
    if (!activePage) return;
    const step = e.shiftKey ? 0.03 : 0.005;
    // The arrows move the handle the way they point on the photo as it is turned.
    const pt = turnedShare(activePage.quad[corner], activePage.rotation);
    let dx = 0;
    let dy = 0;
    if (e.key === 'ArrowLeft') dx = -step;
    else if (e.key === 'ArrowRight') dx = step;
    else if (e.key === 'ArrowUp') dy = -step;
    else if (e.key === 'ArrowDown') dy = step;
    else return;
    e.preventDefault();
    const shown = { x: clamp01(pt.x + dx), y: clamp01(pt.y + dy) };
    patchActivePage({
      quad: { ...activePage.quad, [corner]: photoShare(shown, activePage.rotation) },
    });
  };

  const handleToggleTorch = async () => {
    const track = streamRef.current?.getVideoTracks()[0];
    if (!track || !torchSupported) return;
    const next = !torchOn;
    try {
      await track.applyConstraints({ advanced: [{ torch: next } as MediaTrackConstraintSet] });
      setTorchOn(next);
    } catch {
      // Ignore unsupported hardware constraints
    }
  };

  const handleDrop = (e: DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setDragOver(false);
    handleImportFiles(e.dataTransfer?.files ?? null);
  };

  const activeIdx = activePage && !draftPage ? pages.findIndex((p) => p.id === activePage.id) : -1;
  const totalCount = pages.length + (draftPage ? 1 : 0);

  const cornerLabel = (c: ScanCorner) => {
    switch (c) {
      case 'tl':
        return t('scanCornerTL');
      case 'tr':
        return t('scanCornerTR');
      case 'br':
        return t('scanCornerBR');
      case 'bl':
        return t('scanCornerBL');
    }
  };

  if (!open) return null;

  // The frame around the photo is sized from these (ScanView.css): it has to be the photo as it is
  // drawn, because the corners are shares of the photo and the handles stand at shares of the frame.
  const size = photo && photo.src === activePage?.sourceUrl ? photo : null;
  const sideways = activePage?.rotation === 90 || activePage?.rotation === 270;
  const shownWidth = size ? (sideways ? size.height : size.width) : 0;
  const shownHeight = size ? (sideways ? size.width : size.height) : 0;
  const frameStyle = size
    ? ({
        '--scan-photo-width': `${shownWidth}px`,
        '--scan-photo-ratio': shownWidth / shownHeight,
        '--scan-photo-turn': `${activePage?.rotation ?? 0}deg`,
      } as CSSProperties)
    : undefined;
  const shownQuad = activePage
    ? CORNERS_ORDER.map((corner) => turnedShare(activePage.quad[corner], activePage.rotation))
    : [];

  return (
    <Modal
      open={open}
      onClose={requestClose}
      ariaLabel={t('scanTitle')}
      className="m10a-modal--stage"
    >
      <div
        role="presentation"
        className="scan-view"
        data-testid="scan-view"
        onKeyDown={(e) => {
          if (e.key === 'Escape' && confirmDiscard) {
            e.preventDefault();
            e.stopPropagation();
            setConfirmDiscard(false);
            return;
          }
          if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
          if ((e.ctrlKey || e.metaKey) && (e.key === 'Enter' || e.key.toLowerCase() === 's')) {
            e.preventDefault();
            if (totalCount > 0) void handleSavePdf();
          } else if (mode === 'capture' && (e.key === ' ' || e.key === 'Enter') && cameraState === 'live') {
            e.preventDefault();
            handleCaptureShutter();
          } else if (e.key.toLowerCase() === 'i') {
            fileInputRef.current?.click();
          } else if (mode === 'edit' && activePage) {
            if (e.key === '[') {
              patchActivePage({ rotation: (((activePage.rotation + 270) % 360) as ScanPage['rotation']) });
            } else if (e.key === ']') {
              patchActivePage({ rotation: (((activePage.rotation + 90) % 360) as ScanPage['rotation']) });
            } else if (e.key === '1') patchActivePage({ look: 'original' });
            else if (e.key === '2') patchActivePage({ look: 'color' });
            else if (e.key === '3') patchActivePage({ look: 'gray' });
            else if (e.key === '4') patchActivePage({ look: 'bw' });
          }
        }}
      >
        <input
          ref={fileInputRef}
          type="file"
          accept="image/*"
          multiple
          hidden
          data-testid="scan-file-input"
          onChange={(e) => {
            handleImportFiles(e.target.files);
            e.target.value = '';
          }}
        />

        <header className="scan-view__head">
          <input
            type="text"
            className="scan-view__title-input"
            value={title}
            placeholder={t('scanTitlePlaceholder')}
            aria-label={t('scanTitleLabel')}
            data-testid="scan-title-input"
            onChange={(e) => setTitle(e.target.value)}
          />
          <span className="m10a-count" data-testid="scan-page-count">
            {t('scanPagesCount', { count: totalCount })}
          </span>
          <button
            type="button"
            className="m10a-iconbtn"
            aria-label={t('close')}
            data-testid="scan-close-btn"
            onClick={requestClose}
          >
            <X size={16} aria-hidden="true" />
          </button>
        </header>

        <div className="scan-view__body" data-mode={mode}>
          <div className="scan-view__main">
            <div
              className="scan-stage"
              data-testid="scan-stage"
              data-mode={mode}
              data-camera={cameraState}
              data-over={dragOver ? 'true' : undefined}
              onDragOver={(e) => {
                e.preventDefault();
                setDragOver(true);
              }}
              onDragLeave={() => setDragOver(false)}
              onDrop={handleDrop}
            >
              {mode === 'capture' ? (
                cameraState === 'live' || cameraState === 'requesting' ? (
                  <>
                    <video
                      ref={videoRef}
                      className="scan-stage__video"
                      data-testid="scan-video"
                      data-facing={facing}
                      autoPlay
                      playsInline
                      muted
                    />
                    <div className="scan-guides" aria-hidden="true" />
                    <div className="scan-stage__hint">
                      {cameraState === 'requesting' ? (
                        <>
                          <Spinner size={14} /> <span>{t('scanStartingCamera')}</span>
                        </>
                      ) : (
                        t('scanViewfinderHint')
                      )}
                    </div>
                    <div
                      className="scan-stage__flash"
                      data-fire={flashFire ? 'true' : undefined}
                      aria-hidden="true"
                    />
                  </>
                ) : (
                  <div className="scan-dropzone" data-testid="scan-dropzone">
                    {isAndroid ? (
                      <ImagePlus size={28} aria-hidden="true" />
                    ) : (
                      <CameraOff size={28} aria-hidden="true" />
                    )}
                    <strong className="scan-dropzone__title">
                      {isAndroid
                        ? t('scanAndroidTitle')
                        : cameraState === 'denied'
                          ? t('scanCameraDeniedTitle')
                          : cameraState === 'unavailable'
                            ? t('scanCameraUnavailableTitle')
                            : t('scanCameraErrorTitle')}
                    </strong>
                    <p className="scan-dropzone__hint">
                      {isAndroid
                        ? t('scanAndroidHint')
                        : cameraState === 'denied'
                          ? t('scanCameraDeniedHint')
                          : t('scanCameraUnavailableHint')}
                    </p>
                    <div className="scan-dropzone__actions">
                      <Button
                        variant="primary"
                        size="sm"
                        icon={<ImagePlus size={15} />}
                        data-testid={isAndroid ? 'scan-import-btn' : undefined}
                        onClick={() => fileInputRef.current?.click()}
                      >
                        {t('scanImportPhotos')}
                      </Button>
                      {!isAndroid && cameraState !== 'unavailable' ? (
                        <Button
                          variant="secondary"
                          size="sm"
                          data-testid="scan-retry-camera-btn"
                          onClick={() => void startCamera()}
                        >
                          {t('scanTryCameraAgain')}
                        </Button>
                      ) : null}
                    </div>
                  </div>
                )
              ) : activePage ? (
                <div
                  ref={frameRef}
                  className="scan-stage__frame"
                  data-sized={size ? 'true' : undefined}
                  data-turn={activePage.rotation}
                  style={frameStyle}
                  onPointerMove={handleFramePointerMove}
                  onPointerUp={handleFramePointerUp}
                  onPointerCancel={handleFramePointerUp}
                >
                  <img
                    src={activePage.sourceUrl}
                    alt={t('scanPageThumbAria', { page: activeIdx >= 0 ? activeIdx + 1 : totalCount, total: Math.max(1, totalCount) })}
                    className="scan-stage__photo"
                    data-testid="scan-photo"
                    draggable={false}
                    style={{ filter: lookFilter(activePage) }}
                    onError={() => dropUnreadable(activePage)}
                    onLoad={(e) => {
                      const { naturalWidth: width, naturalHeight: height } = e.currentTarget;
                      if (width > 0 && height > 0) setPhoto({ src: activePage.sourceUrl, width, height });
                    }}
                  />
                  <svg
                    className="scan-stage__overlay"
                    viewBox="0 0 100 100"
                    preserveAspectRatio="none"
                    data-testid="scan-quad"
                    data-detecting={detecting ? 'true' : undefined}
                    aria-hidden="true"
                  >
                    <polygon
                      className="scan-stage__quad"
                      fill="var(--brulion-accent-bg)"
                      stroke="var(--brulion-accent)"
                      strokeWidth={2}
                      strokeLinejoin="round"
                      vectorEffect="non-scaling-stroke"
                      points={shownQuad.map((pt) => `${pt.x * 100},${pt.y * 100}`).join(' ')}
                    />
                  </svg>
                  <span id="scan-corner-hint" className="sr-only">
                    {t('scanCornerHint')}
                  </span>
                  {CORNERS_ORDER.map((corner, index) => {
                    const pt = turnedShare(activePage.quad[corner], activePage.rotation);
                    // Named by where the handle stands on the photo as it is turned.
                    const stands = CORNERS_ORDER[(index + activePage.rotation / 90) % 4]!;
                    return (
                      <button
                        key={corner}
                        type="button"
                        className="scan-handle"
                        data-testid={`scan-handle-${corner}`}
                        data-dragging={draggingCorner === corner ? 'true' : undefined}
                        aria-label={cornerLabel(stands)}
                        aria-describedby="scan-corner-hint"
                        style={{ left: `${pt.x * 100}%`, top: `${pt.y * 100}%` }}
                        onPointerDown={(e) => handleCornerPointerDown(corner, e)}
                        onKeyDown={(e) => handleCornerKeyDown(corner, e)}
                      />
                    );
                  })}
                </div>
              ) : null}
              {loupePos ? (
                // In the stage's corner across from the handle, so that it is whole and no finger is on it.
                <div
                  className="scan-loupe"
                  data-testid="scan-loupe"
                  data-x={loupePos.x < 0.5 ? 'right' : 'left'}
                  data-y={loupePos.y < 0.5 ? 'bottom' : 'top'}
                  aria-hidden="true"
                />
              ) : null}
              <ToastSlot />
            </div>

            {mode === 'capture' ? (
              isAndroid ? null : (
                <div className="scan-capturebar">
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<ImagePlus size={15} />}
                  data-testid="scan-import-btn"
                  onClick={() => fileInputRef.current?.click()}
                >
                  {t('scanImportPhotos')}
                </Button>
                <button
                  type="button"
                  className="scan-shutter"
                  aria-label={t('scanShutterAria')}
                  disabled={cameraState !== 'live'}
                  data-testid="scan-shutter-btn"
                  onClick={handleCaptureShutter}
                />
                <div className="scan-capturebar__right">
                  {canSwitch ? (
                    <button
                      type="button"
                      className="m10a-iconbtn"
                      aria-label={t('scanSwitchCamera')}
                      title={t('scanSwitchCamera')}
                      data-testid="scan-switch-camera-btn"
                      onClick={() => setFacing((f) => (f === 'environment' ? 'user' : 'environment'))}
                    >
                      <SwitchCamera size={16} aria-hidden="true" />
                    </button>
                  ) : null}
                  {torchSupported ? (
                    <button
                      type="button"
                      className="m10a-iconbtn"
                      aria-label={torchOn ? t('scanTorchOff') : t('scanTorchOn')}
                      aria-pressed={torchOn}
                      data-testid="scan-torch-btn"
                      onClick={() => void handleToggleTorch()}
                    >
                      {torchOn ? <Flashlight size={16} /> : <FlashlightOff size={16} />}
                    </button>
                  ) : null}
                </div>
                </div>
              )
            ) : (
              <div className="scan-toolrow">
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid="scan-retake-btn"
                  onClick={handleRetake}
                >
                  {t('scanRetake')}
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  data-testid="scan-keep-page-btn"
                  onClick={handleKeepPage}
                >
                  {t('scanKeepPage')}
                </Button>
              </div>
            )}
          </div>

          {mode === 'edit' && activePage ? (
            <aside className="scan-side" aria-label={t('scanTitle')}>
              <section className="scan-side__group">
                <h3 className="scan-side__label">{t('scanCornersLabel')}</h3>
                <div className="scan-side__row">
                  <Button
                    variant="secondary"
                    size="sm"
                    icon={<ScanSearch size={14} />}
                    disabled={detecting}
                    data-testid="scan-auto-detect-btn"
                    onClick={() =>
                      void runCornerDetect(activePage).then((q) => patchActivePage({ quad: q }))
                    }
                  >
                    {t('scanAutoDetect')}
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={<Maximize size={14} />}
                    data-testid="scan-reset-frame-btn"
                    onClick={() => patchActivePage({ quad: FULL_FRAME_QUAD })}
                  >
                    {t('scanResetFrame')}
                  </Button>
                </div>
              </section>

              <section className="scan-side__group">
                <h3 className="scan-side__label">{t('scanLookLabel')}</h3>
                <SegmentedControl<ScanLook>
                  ariaLabel={t('scanLookLabel')}
                  testIdPrefix="scan-look"
                  value={activePage.look}
                  onChange={(look) => patchActivePage({ look })}
                  options={[
                    { value: 'original', label: t('scanLookOriginal') },
                    { value: 'color', label: t('scanLookColor') },
                    { value: 'gray', label: t('scanLookGray') },
                    { value: 'bw', label: t('scanLookBw') },
                  ]}
                />
              </section>

              <section className="scan-side__group">
                <h3 className="scan-side__label">{t('scanRotateLabel')}</h3>
                <div className="scan-side__row">
                  <button
                    type="button"
                    className="m10a-iconbtn"
                    aria-label={t('scanRotateLeft')}
                    title={t('scanRotateLeft')}
                    data-testid="scan-rotate-left-btn"
                    onClick={() =>
                      patchActivePage({
                        rotation: (((activePage.rotation + 270) % 360) as ScanPage['rotation']),
                      })
                    }
                  >
                    <RotateCcw size={15} aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    className="m10a-iconbtn"
                    aria-label={t('scanRotateRight')}
                    title={t('scanRotateRight')}
                    data-testid="scan-rotate-right-btn"
                    onClick={() =>
                      patchActivePage({
                        rotation: (((activePage.rotation + 90) % 360) as ScanPage['rotation']),
                      })
                    }
                  >
                    <RotateCw size={15} aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    className="m10a-iconbtn"
                    aria-label={t('scanAdjustToggle')}
                    aria-expanded={adjustOpen}
                    data-testid="scan-adjust-toggle"
                    onClick={() => setAdjustOpen((v) => !v)}
                  >
                    <SlidersHorizontal size={15} aria-hidden="true" />
                  </button>
                </div>
              </section>

              <section className="scan-side__group scan-side__adjust" data-open={adjustOpen ? 'true' : undefined}>
                <div className="m10a-row">
                  <label className="m10a-row__label" htmlFor="scan-bright">
                    {t('scanBrightness')}
                  </label>
                  <input
                    id="scan-bright"
                    type="range"
                    min={-50}
                    max={50}
                    value={activePage.brightness}
                    className="m10a-slider"
                    data-testid="scan-brightness-slider"
                    onChange={(e) => patchActivePage({ brightness: Number(e.target.value) })}
                  />
                  <span className="m10a-value">{activePage.brightness}</span>
                </div>
                <div className="m10a-row">
                  <label className="m10a-row__label" htmlFor="scan-contrast">
                    {t('scanContrast')}
                  </label>
                  <input
                    id="scan-contrast"
                    type="range"
                    min={-50}
                    max={50}
                    value={activePage.contrast}
                    className="m10a-slider"
                    data-testid="scan-contrast-slider"
                    onChange={(e) => patchActivePage({ contrast: Number(e.target.value) })}
                  />
                  <span className="m10a-value">{activePage.contrast}</span>
                </div>
                {activePage.brightness !== 0 || activePage.contrast !== 0 ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    data-testid="scan-adjust-reset-btn"
                    onClick={() => patchActivePage({ brightness: 0, contrast: 0 })}
                  >
                    {t('scanAdjustReset')}
                  </Button>
                ) : null}
              </section>

              {activeIdx >= 0 ? (
                <section className="scan-side__group">
                  <h3 className="scan-side__label">{t('scanPageLabel')}</h3>
                  <div className="scan-side__row">
                    <button
                      type="button"
                      className="m10a-iconbtn"
                      aria-label={t('scanMoveLeft')}
                      disabled={activeIdx <= 0}
                      onClick={() => handleMovePage(activeIdx, -1)}
                    >
                      <ChevronLeft size={15} />
                    </button>
                    <button
                      type="button"
                      className="m10a-iconbtn"
                      aria-label={t('scanMoveRight')}
                      disabled={activeIdx >= pages.length - 1}
                      onClick={() => handleMovePage(activeIdx, 1)}
                    >
                      <ChevronRight size={15} />
                    </button>
                    <button
                      type="button"
                      className="m10a-iconbtn m10a-iconbtn--danger"
                      aria-label={t('delete')}
                      onClick={() => handleDeletePage(activePage.id)}
                    >
                      <Trash2 size={15} />
                    </button>
                  </div>
                </section>
              ) : null}
            </aside>
          ) : null}
        </div>

        <div className="scan-filmstrip" data-testid="scan-filmstrip" role="list">
          {pages.map((pg, idx) => {
            const isActiveThumb = pg.id === currentId && !draftPage;
            return (
              // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a thumbnail is dragged to reorder it, a pointer gesture; the move-left and move-right buttons on it are the keyboard path
              <div
                key={pg.id}
                role="listitem"
                className={`scan-thumb ${isActiveThumb ? 'scan-thumb--active' : ''}`.trim()}
                aria-current={isActiveThumb ? 'true' : undefined}
                data-testid={`scan-thumb-${idx}`}
                draggable
                onDragStart={() => setDragThumbIdx(idx)}
                onDragOver={(e) => e.preventDefault()}
                onDrop={() => {
                  if (dragThumbIdx !== null && dragThumbIdx !== idx) {
                    setPages((prev) => {
                      const copy = [...prev];
                      const [moved] = copy.splice(dragThumbIdx, 1);
                      if (moved) copy.splice(idx, 0, moved);
                      return copy;
                    });
                    setLiveMsg(t('scanPageMoved', { position: idx + 1, total: pages.length }));
                  }
                  setDragThumbIdx(null);
                }}
              >
                <button
                  type="button"
                  className="scan-thumb__btn"
                  aria-current={isActiveThumb ? 'true' : undefined}
                  aria-label={t('scanPageThumbAria', { page: idx + 1, total: pages.length })}
                  data-testid={`scan-thumb-btn-${idx}`}
                  onClick={() => {
                    setDraftPage(null);
                    setCurrentId(pg.id);
                    setMode('edit');
                  }}
                >
                  <img src={pg.previewUrl} alt="" className="scan-thumb__img" />
                </button>
                <span className="scan-thumb__num scan-thumb__index">{idx + 1}</span>
                <div className="scan-thumb__actions">
                  <button
                    type="button"
                    className="scan-thumb__act"
                    aria-label={t('scanMoveLeft')}
                    disabled={idx === 0}
                    data-testid={`scan-thumb-move-left-${idx}`}
                    onClick={() => handleMovePage(idx, -1)}
                  >
                    <ChevronLeft size={12} />
                  </button>
                  <button
                    type="button"
                    className="scan-thumb__act"
                    aria-label={t('scanMoveRight')}
                    disabled={idx === pages.length - 1}
                    data-testid={`scan-thumb-move-right-${idx}`}
                    onClick={() => handleMovePage(idx, 1)}
                  >
                    <ChevronRight size={12} />
                  </button>
                  <button
                    type="button"
                    className="scan-thumb__act scan-thumb__act--danger"
                    aria-label={t('delete')}
                    data-testid={`scan-thumb-delete-${idx}`}
                    onClick={() => handleDeletePage(pg.id)}
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
              </div>
            );
          })}
          <button
            type="button"
            className="scan-thumb scan-thumb--add scan-thumb__add"
            data-testid="scan-add-page-btn"
            onClick={() => {
              if (draftPage) {
                setPages((prev) => [...prev, draftPage]);
                setDraftPage(null);
              }
              setMode('capture');
            }}
          >
            <Plus size={18} aria-hidden="true" />
            <span>{t('scanAddPage')}</span>
          </button>
        </div>

        <footer className="scan-view__foot">
          {confirmDiscard ? (
            <M10aInlineConfirm
              message={t('scanDiscardConfirm', { count: totalCount })}
              confirmLabel={t('scanDiscard')}
              cancelLabel={t('scanKeepScanning')}
              onConfirm={resetAndClose}
              onCancel={() => setConfirmDiscard(false)}
              testId="scan-discard-confirm"
            />
          ) : (
            <>
              <label className="scan-view__insert">
                <input
                  type="checkbox"
                  checked={insertLink}
                  disabled={!insertTargetPageId}
                  data-testid="scan-insert-checkbox"
                  onChange={(e) => setInsertLink(e.target.checked)}
                />
                <span>{t('scanInsertIntoNote')}</span>
              </label>
              <div className="scan-view__foot-actions">
                <Button variant="ghost" size="sm" onClick={requestClose}>
                  {t('cancel')}
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  icon={<FileDown size={15} />}
                  disabled={totalCount === 0 || saving}
                  loading={saving}
                  data-testid="scan-save-btn"
                  onClick={() => void handleSavePdf()}
                >
                  {saving ? t('scanSaving') : t('scanSavePdf')}
                </Button>
              </div>
            </>
          )}
        </footer>

        <div className="sr-only" aria-live="polite" data-testid="scan-live-region">
          {liveMsg}
        </div>
      </div>
    </Modal>
  );
}
