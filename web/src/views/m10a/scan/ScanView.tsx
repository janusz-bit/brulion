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
import { FLUSH_ACTIVE_EDIT_EVENT, type FlushActiveEditDetail } from '@/shell/draftFlush';
import { ToastSlot } from '@/shell/toastSlot';
import { useLatestWins, type LatestTicket } from '@/utils/latestWins';
import {
  diagLogEvent,
  docscanDetectCorners,
  docscanPagesPdf,
  docscanSavePagesPdf,
  isTauriRuntime,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { M10aInlineConfirm } from '../shared/M10aPrimitives';
import {
  allPages,
  clamp01,
  CORNERS_ORDER,
  FULL_FRAME_QUAD,
  newScanPage,
  NO_WORK,
  outlinesPage,
  photoShare,
  previewKey,
  tupleToQuad,
  turnedShare,
  withCornerMoved,
  withDraftKept,
  withoutPages,
  withPageChanged,
  type ScanCorner,
  type ScanLook,
  type ScanPage,
  type ScanWork,
} from './scanPages';
import {
  clearScanDraft,
  createScanDraftWriter,
  flushScanDraft,
  isScanDraftSnapshotEqual,
  isScanDraftStorageAvailable,
  loadScanDraft,
  maxScanPageSeq,
  type ScanDraftSnapshot,
  type ScanDraftWriter,
} from './scanDraft';
import { downloadPdf, lookFilter, pagePicture, PREVIEW_SIDE, SAVED_SIDE, wholePhoto } from './scanPicture';
import '@/styles/views/ScanView.css';

export type CameraState = 'requesting' | 'live' | 'denied' | 'unavailable' | 'error';

/** The longer side of the photo its corners are looked for on. */
const DETECT_SIDE = 900;

function reason(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function logFailure(what: string, err: unknown) {
  void diagLogEvent('app', 'warning', `${what}: ${reason(err)}`);
}

/** So long without a byte, and a photo is given up: one in a cloud that is not there never comes. */
const READ_STALLED_MS = 30_000;

function readAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    let stalled = 0;
    const waitOn = () => {
      window.clearTimeout(stalled);
      stalled = window.setTimeout(() => {
        reject(new Error(`${file.name}: nothing was read for ${READ_STALLED_MS / 1000} s`));
        reader.abort();
      }, READ_STALLED_MS);
    };
    reader.onprogress = waitOn;
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error(file.name));
    reader.onloadend = () => window.clearTimeout(stalled);
    waitOn();
    reader.readAsDataURL(file);
  });
}

export function ScanView() {
  const { t } = useI18n();
  // The Android app omits CAMERA on purpose (docs/PRIVACY.md), so WebView getUserMedia()
  // always rejects with NotAllowedError; import photos instead without touching WebView camera.
  const isAndroid = useAppStore((s) => s.platform === 'android');
  const open = useAppStore((s) => s.scanViewOpen);
  const insertTargetPageId = useAppStore((s) => s.scanInsertTargetPageId);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const isLocked = useAppStore((s) => s.lockStatus.locked);
  const closeScanView = useAppStore((s) => s.closeScanView);
  const loadAttachments = useAppStore((s) => s.loadAttachments);
  const refreshCoreData = useAppStore((s) => s.refreshCoreData);
  const pushToast = useAppStore((s) => s.pushToast);
  const dismissToast = useAppStore((s) => s.dismissToast);

  const [mode, setMode] = useState<'capture' | 'edit'>('capture');
  const modeRef = useRef<'capture' | 'edit'>('capture');
  modeRef.current = mode;
  const [title, setTitle] = useState('');
  const titleRef = useRef('');
  titleRef.current = title;
  const [work, showWork] = useState<ScanWork>(NO_WORK);
  const { pages, draft: draftPage, currentId } = work;
  /** The pages as they are by now, for what comes back between two renders; none once closed. */
  const workRef = useRef(NO_WORK);
  const setWork = useCallback((change: (prev: ScanWork) => ScanWork) => {
    workRef.current = change(workRef.current);
    showWork(workRef.current);
  }, []);
  const hasPage = (id: string) => allPages(workRef.current).some((p) => p.id === id);
  const [insertLink, setInsertLink] = useState<boolean>(Boolean(insertTargetPageId));
  /** Once an opening targets an encrypted note, keep its pages in memory only even if unlinked. */
  const encryptedSessionRef = useRef(false);
  if (open && insertTargetPageId && isEncryptedPageId(insertTargetPageId)) {
    encryptedSessionRef.current = true;
  }
  const draftHydratedRef = useRef(false);
  const draftHydrationKeyRef = useRef<string | null>(null);
  const draftStoredRef = useRef(false);
  const lastDraftRef = useRef<ScanDraftSnapshot | null>(null);
  const draftSaveErrorShownRef = useRef(false);
  const draftWriterRef = useRef<ScanDraftWriter | null>(null);
  const discardingRef = useRef(false);

  const [cameraState, setCameraState] = useState<CameraState>(
    isAndroid ? 'unavailable' : 'requesting',
  );
  const [facing, setFacing] = useState<'environment' | 'user'>('environment');
  const [canSwitch, setCanSwitch] = useState(false);
  const [torchSupported, setTorchSupported] = useState(false);
  const [torchOn, setTorchOn] = useState(false);
  const [flashFire, setFlashFire] = useState(false);

  const [dragOver, setDragOver] = useState(false);
  const [dragged, setDragged] = useState<{ corner: ScanCorner; pointerId: number } | null>(null);
  const [loupePos, setLoupePos] = useState<{ x: number; y: number } | null>(null);
  const [adjustOpen, setAdjustOpen] = useState(false);
  /** Photos that were chosen and are still being read. */
  const [reading, setReading] = useState(0);
  const [saving, setSaving] = useState(false);
  /** How far a save is: a page takes a second or two. */
  const [savingPage, setSavingPage] = useState<{ page: number; total: number } | null>(null);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [liveMsg, setLiveMsg] = useState('');
  const [dragThumbIdx, setDragThumbIdx] = useState<number | null>(null);
  /** The pixel size of the photo in the stage, known once it is loaded. */
  const [photo, setPhoto] = useState<{ src: string; width: number; height: number } | null>(null);

  const videoRef = useRef<HTMLVideoElement | null>(null);
  const streamRef = useRef<MediaStream | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const frameRef = useRef<HTMLDivElement | null>(null);
  const cancelRef = useRef<HTMLButtonElement | null>(null);
  const seqRef = useRef(0);
  const readingRef = useRef(0);
  readingRef.current = reading;
  const savingRef = useRef(false);
  const undoToasts = useRef<string[]>([]);
  /** Photos that could not be read, so far: a save stops when one is missing. */
  const unreadable = useRef(0);
  /** Settles when "Discard the pages?" is answered. */
  const question = useRef<{ answered: Promise<void>; answer: () => void } | null>(null);

  const activePage = useMemo(() => {
    if (draftPage) return draftPage;
    return pages.find((p) => p.id === currentId) ?? null;
  }, [draftPage, pages, currentId]);
  const detecting = Boolean(activePage?.search);
  const totalCount = allPages(work).length;

  /** This opening of the scanner: what comes back after it was closed must not reach the next one. */
  const opening = useLatestWins();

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

  // Asked anew for each scanner opened, and never again while it is open: an unticked box stays so.
  useEffect(() => {
    if (open) setInsertLink(Boolean(insertTargetPageId));
  }, [open, insertTargetPageId]);

  useEffect(() => {
    if (!open) {
      stopCamera();
      return;
    }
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
  }, [open, mode, isAndroid, startCamera, stopCamera]);

  const askDiscard = useCallback(() => {
    let answer = () => {};
    const answered = new Promise<void>((resolve) => (answer = resolve));
    question.current = { answered, answer };
    setConfirmDiscard(true);
  }, []);

  const endQuestion = useCallback(() => {
    question.current?.answer();
    question.current = null;
    setConfirmDiscard(false);
  }, []);

  /** Nothing of this opening is left in memory for the next one (persisted draft stays until saved or discarded). */
  const reset = useCallback(() => {
    opening.invalidate();
    savingRef.current = false;
    encryptedSessionRef.current = false;
    draftHydratedRef.current = false;
    draftHydrationKeyRef.current = null;
    draftStoredRef.current = false;
    lastDraftRef.current = null;
    draftSaveErrorShownRef.current = false;
    discardingRef.current = false;
    setSaving(false);
    setSavingPage(null);
    setPhoto(null);
    setWork(() => NO_WORK);
    setReading(0);
    setDragged(null);
    setLoupePos(null);
    setTitle('');
    setMode('capture');
    endQuestion();
    // "Undo" of a deleted page has no scanner to put it back into.
    for (const id of undoToasts.current.splice(0)) dismissToast(id);
  }, [dismissToast, endQuestion, opening, setWork]);

  useEffect(() => {
    if (!open) reset();
    // (The shell unmounts the scanner when it closes.)
    return reset;
  }, [open, reset]);

  const getDraftWriter = useCallback(
    (targetVault: string) => {
      if (draftWriterRef.current?.vaultPath === targetVault) {
        return draftWriterRef.current;
      }
      const writer = createScanDraftWriter(targetVault, {
        onSaveOk: () => {
          draftSaveErrorShownRef.current = false;
        },
        onSaveError: (error) => {
          logFailure('the scan draft could not be saved', error);
          if (draftSaveErrorShownRef.current) return;
          draftSaveErrorShownRef.current = true;
          pushToast({
            id: 'scan-draft-save-err',
            message: t('scanDraftSaveFailed', { error }),
            tone: 'warning',
          });
        },
        onClearError: (error) => {
          logFailure('the scan draft could not be cleared', error);
          pushToast({
            id: 'scan-draft-clear-err',
            message: t('scanDraftClearFailed', { error }),
            tone: 'warning',
          });
        },
      });
      draftWriterRef.current = writer;
      return writer;
    },
    [pushToast, t],
  );

  const clearPersistedDraft = useCallback((): Promise<void> | null => {
    const targetVault = draftHydrationKeyRef.current ?? useAppStore.getState().vaultPath;
    draftStoredRef.current = false;
    draftSaveErrorShownRef.current = false;
    lastDraftRef.current = null;
    if (
      !encryptedSessionRef.current &&
      !useAppStore.getState().lockStatus.locked &&
      isScanDraftStorageAvailable()
    ) {
      return getDraftWriter(targetVault).clear();
    }
    return null;
  }, [getDraftWriter]);

  // Restore any persisted unsaved scan for this vault when opening without active work.
  useEffect(() => {
    if (!open || isLocked || encryptedSessionRef.current) {
      draftHydratedRef.current = true;
      return;
    }
    if (draftHydrationKeyRef.current === vaultPath) return;
    if (draftHydrationKeyRef.current !== null && allPages(workRef.current).length > 0) {
      // Never adopt pages opened in another vault into the newly active vault.
      return;
    }
    if (draftHydrationKeyRef.current !== null && draftHydrationKeyRef.current !== vaultPath) {
      lastDraftRef.current = null;
      draftStoredRef.current = false;
      draftSaveErrorShownRef.current = false;
    }
    draftHydrationKeyRef.current = vaultPath;
    if (allPages(workRef.current).length > 0 || readingRef.current > 0) {
      draftHydratedRef.current = true;
      return;
    }
    draftHydratedRef.current = false;
    const ticket = opening.watch();
    const targetVault = vaultPath;
    void loadScanDraft(targetVault).then(async (result) => {
      if (!ticket.isCurrent()) return;
      if (useAppStore.getState().lockStatus.locked || encryptedSessionRef.current) return;
      if (useAppStore.getState().vaultPath !== targetVault) return;
      if (allPages(workRef.current).length > 0 || readingRef.current > 0) {
        draftHydratedRef.current = true;
        return;
      }
      if (result.status === 'restored') {
        const { draft } = result;
        const keptTitle = titleRef.current.length > 0 ? titleRef.current : draft.title;
        seqRef.current = Math.max(seqRef.current, maxScanPageSeq(draft.work));
        workRef.current = draft.work;
        showWork(draft.work);
        setTitle(keptTitle);
        setMode(draft.mode);
        draftStoredRef.current = true;
        lastDraftRef.current =
          keptTitle === draft.title
            ? { title: draft.title, mode: draft.mode, work: draft.work }
            : null;
        draftHydratedRef.current = true;
        pushToast({
          id: 'scan-draft-restored',
          message: t('scanDraftRestored'),
          tone: 'neutral',
        });
        return;
      }
      draftHydratedRef.current = true;
      if (result.status === 'corrupt') {
        logFailure('the saved scan draft was corrupt', result.error);
        const cleared = await clearScanDraft(targetVault);
        if (!cleared.ok && cleared.reason === 'error') {
          logFailure('the corrupt scan draft could not be cleared', cleared.error);
        }
        if (!ticket.isCurrent()) return;
        pushToast({
          id: 'scan-draft-corrupt',
          message: t('scanDraftCorrupt'),
          tone: 'warning',
        });
      } else if (result.status === 'error') {
        logFailure('the saved scan draft could not be loaded', result.error);
        pushToast({
          id: 'scan-draft-load-err',
          message: t('scanDraftLoadFailed', { error: result.error }),
          tone: 'warning',
        });
      }
    });
  }, [open, isLocked, vaultPath, opening, pushToast, t]);

  // Persist unsaved scan pages as they change (coalesced by serial writer; skip mid-drag frames).
  useEffect(() => {
    if (!open || isLocked || encryptedSessionRef.current || discardingRef.current) return;
    if (draftHydrationKeyRef.current !== vaultPath) return;
    const count = allPages(work).length;
    if (!draftHydratedRef.current) {
      if (count === 0) return;
      // User started a new scan before the async load resolved; own the draft from now on.
      draftHydratedRef.current = true;
    }
    if (count === 0) {
      if (reading === 0 && draftStoredRef.current) {
        draftStoredRef.current = false;
        draftSaveErrorShownRef.current = false;
        lastDraftRef.current = null;
        getDraftWriter(vaultPath).clear();
      }
      return;
    }
    if (dragged !== null) return;
    const snapshot: ScanDraftSnapshot = { title, mode, work };
    if (isScanDraftSnapshotEqual(lastDraftRef.current, snapshot)) return;
    lastDraftRef.current = snapshot;
    draftStoredRef.current = true;
    getDraftWriter(vaultPath).save(snapshot);
  }, [open, isLocked, vaultPath, work, title, mode, reading, dragged, getDraftWriter]);

  // Flush immediately when Android moves the WebView to the background or desktop quits.
  useEffect(() => {
    if (!open) return;
    const flushDraft = (): Promise<void> | null => {
      const currentVault = useAppStore.getState().vaultPath;
      if (
        !draftHydratedRef.current ||
        draftHydrationKeyRef.current !== currentVault ||
        encryptedSessionRef.current ||
        discardingRef.current ||
        useAppStore.getState().lockStatus.locked ||
        allPages(workRef.current).length === 0
      ) {
        return flushScanDraft(currentVault);
      }
      const snapshot: ScanDraftSnapshot = {
        title: titleRef.current,
        mode: modeRef.current,
        work: workRef.current,
      };
      if (isScanDraftSnapshotEqual(lastDraftRef.current, snapshot)) {
        return flushScanDraft(currentVault);
      }
      lastDraftRef.current = snapshot;
      draftStoredRef.current = true;
      return getDraftWriter(currentVault).save(snapshot);
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'hidden') void flushDraft();
    };
    const onPageHide = () => {
      void flushDraft();
    };
    const onFlushActiveEdit = (e: Event) => {
      const detail = (e as CustomEvent<FlushActiveEditDetail>).detail;
      const pending = flushDraft();
      if (pending && detail?.promises) detail.promises.push(pending);
    };
    document.addEventListener('visibilitychange', onVisibilityChange);
    window.addEventListener('pagehide', onPageHide);
    window.addEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlushActiveEdit);
    return () => {
      document.removeEventListener('visibilitychange', onVisibilityChange);
      window.removeEventListener('pagehide', onPageHide);
      window.removeEventListener(FLUSH_ACTIVE_EDIT_EVENT, onFlushActiveEdit);
    };
  }, [open, getDraftWriter]);

  const resetAndClose = useCallback(() => {
    stopCamera();
    reset();
    closeScanView();
  }, [closeScanView, reset, stopCamera]);

  const discardAndClose = useCallback(() => {
    if (discardingRef.current) return;
    const clearing = clearPersistedDraft();
    if (!clearing) {
      resetAndClose();
      return;
    }
    discardingRef.current = true;
    const ticket = opening.watch();
    void clearing.finally(() => {
      discardingRef.current = false;
      if (ticket.isCurrent()) resetAndClose();
    });
  }, [clearPersistedDraft, opening, resetAndClose]);

  const requestClose = useCallback(() => {
    if (confirmDiscard) {
      endQuestion();
      return;
    }
    if (pages.length > 0 || draftPage || reading > 0) {
      askDiscard();
    } else {
      resetAndClose();
    }
  }, [askDiscard, confirmDiscard, draftPage, endQuestion, pages.length, reading, resetAndClose]);

  /** A new page goes on the stage; the one there before is kept. */
  const showNewPage = useCallback((sourceUrl: string, name?: string) => {
    seqRef.current += 1;
    const draft = newScanPage(`scan-page-${seqRef.current}`, sourceUrl, name);
    setWork((prev) => ({ ...withDraftKept(prev), draft, currentId: null }));
    setMode('edit');
  }, [setWork]);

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
    showNewPage(dataUrl);
  }, [cameraState, showNewPage]);

  /** Files are read one after another, in the order in which they were chosen. */
  const imports = useRef<Promise<void>>(Promise.resolve());

  const handleImportFiles = useCallback(
    (files: FileList | File[] | null) => {
      if (!files || files.length === 0) return;
      const images: File[] = [];
      for (const file of Array.from(files)) {
        if (file.type.startsWith('image/') || /\.(jpe?g|png|webp)$/i.test(file.name)) {
          images.push(file);
          continue;
        }
        pushToast({
          id: `scan-bad-${file.name}`,
          message: t('scanUnsupportedFile', { name: file.name }),
          tone: 'warning',
        });
      }
      const ticket = opening.watch();
      const takeIn = async () => {
        for (const file of images) {
          const url = await readAsDataUrl(file).catch((err: unknown) => {
            logFailure('a picture for the scanner could not be read', err);
            return null;
          });
          if (!ticket.isCurrent()) return;
          setReading((n) => n - 1);
          if (url === null) {
            unreadable.current += 1;
            pushToast({
              id: `scan-bad-${file.name}`,
              message: t('scanUnreadableFile', { name: file.name }),
              tone: 'warning',
            });
            continue;
          }
          showNewPage(url, file.name);
          // Several at once are pages already; the last is on the stage.
          if (images.length > 1) {
            setWork((prev) => ({ ...withDraftKept(prev), currentId: prev.draft?.id ?? null }));
          }
        }
      };
      setReading((n) => n + images.length);
      imports.current = imports.current.then(takeIn);
    },
    [opening, pushToast, setWork, showNewPage, t],
  );

  const patchActivePage = useCallback(
    (patch: Partial<ScanPage>) => {
      const id = activePage?.id;
      if (id) setWork((prev) => withPageChanged(prev, id, (p) => ({ ...p, ...patch })));
    },
    [activePage?.id, setWork],
  );

  /** A picture the engine cannot read is said so, and is no page. */
  const dropUnreadable = useCallback(
    (page: ScanPage) => {
      if (!allPages(workRef.current).some((p) => p.id === page.id)) return;
      unreadable.current += 1;
      pushToast({
        id: `scan-bad-${page.id}`,
        // A photo of the camera has no name.
        message: page.name ? t('scanUnreadableFile', { name: page.name }) : t('scanUnreadablePhoto'),
        tone: 'warning',
      });
      setWork((prev) => withoutPages(prev, new Set([page.id])));
    },
    [pushToast, setWork, t],
  );

  // The page on the stage is gone: the last one there is, else back to the camera.
  useEffect(() => {
    if (mode !== 'edit' || activePage) return;
    const last = pages[pages.length - 1];
    if (last) setWork((prev) => ({ ...prev, currentId: last.id }));
    else setMode('capture');
  }, [mode, activePage, pages, setWork]);

  // A drag ends with its page: another one on the stage is not under that finger.
  const stagePageId = mode === 'edit' ? activePage?.id : undefined;
  useEffect(() => {
    setDragged(null);
    setLoupePos(null);
  }, [stagePageId]);

  const lookForCorners = async (page: ScanPage) => {
    const { search } = page;
    if (!search) return;
    const isOnStage = page.id === activePage?.id;
    if (isOnStage) setLiveMsg(t('scanDetecting'));
    let found: ScanPage['quad'] | null = null;
    try {
      const photo = await wholePhoto(page.sourceUrl, DETECT_SIDE);
      if (!photo) {
        dropUnreadable(page);
        return;
      }
      const res = await docscanDetectCorners(photo.jpegDataUrl);
      const quad = res.detected ? tupleToQuad(res.corners) : null;
      if (quad && outlinesPage(quad)) found = quad;
    } catch (err) {
      logFailure("a scanned page's corners could not be looked for", err);
    }
    if (!hasPage(page.id)) {
      // (Another message may stand there by now.)
      setLiveMsg((said) => (said === t('scanDetecting') ? '' : said));
      return;
    }
    if (isOnStage) setLiveMsg(found ? '' : t('scanDetectFailed'));
    if (!found && search.asked) {
      pushToast({ id: 'scan-no-corners', message: t('scanDetectFailed'), tone: 'warning' });
    }
    setWork((prev) =>
      withPageChanged(prev, page.id, (p) => {
        // Corners the person has moved meanwhile stay theirs.
        return { ...p, search: null, quad: found && p.quad === search.from ? found : p.quad };
      }),
    );
  };

  const makePreview = async (page: ScanPage) => {
    const key = previewKey(page);
    let previewUrl: string | null;
    try {
      previewUrl = await pagePicture(page, PREVIEW_SIDE);
    } catch (err) {
      // The thumbnail stays the photo.
      logFailure("a scanned page's preview failed", err);
      previewUrl = page.sourceUrl;
    }
    if (previewUrl === null) {
      dropUnreadable(page);
      return;
    }
    const made = previewUrl;
    setWork((prev) =>
      withPageChanged(prev, page.id, (p) =>
        previewKey(p) === key ? { ...p, previewUrl: made, previewKey: key } : p,
      ),
    );
  };

  // Every page gets its corners looked for and its preview made, on the stage or not: one thing at
  // a time (a phone's memory), the page on the stage first. A page changed while its preview was
  // made is made again.
  const pageStep = useRef<Promise<void> | null>(null);
  const [pageStepsDone, setPageStepsDone] = useState(0);
  const waiting = saving
    ? undefined
    : [activePage, ...allPages(work)].find((p) => p && (p.search || p.previewKey !== previewKey(p)));
  const waitingFor = waiting ? `${waiting.id}:${waiting.search ? 'corners' : previewKey(waiting)}` : '';

  useEffect(() => {
    if (!open || !waiting || pageStep.current) return;
    // A moment's pause before a preview: a corner being dragged changes the page many times a second.
    const timer = window.setTimeout(
      () => {
        pageStep.current = (waiting.search ? lookForCorners(waiting) : makePreview(waiting))
          .catch((err: unknown) => logFailure('a step for a scanned page failed', err))
          .finally(() => {
            pageStep.current = null;
            setPageStepsDone((n) => n + 1);
          });
      },
      waiting.search ? 0 : 120,
    );
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, waitingFor, pageStepsDone]);

  const handleKeepPage = useCallback(() => {
    setWork((prev) => ({ ...withDraftKept(prev), currentId: null }));
    setMode('capture');
  }, [setWork]);

  const handleRetake = useCallback(() => {
    setWork((prev) => ({ ...prev, draft: null }));
    setMode('capture');
  }, [setWork]);

  const movePage = (from: number, to: number) =>
    setWork((prev) => {
      const next = [...prev.pages];
      const [moved] = next.splice(from, 1);
      if (moved) next.splice(to, 0, moved);
      return { ...prev, pages: next };
    });

  const handleMovePage = useCallback(
    (index: number, dir: -1 | 1) => {
      const target = index + dir;
      if (target < 0 || target >= pages.length) return;
      movePage(index, target);
      setLiveMsg(t('scanPageMoved', { position: target + 1, total: pages.length }));
    },
    [pages.length, t],
  );

  const handleDeletePage = useCallback(
    (id: string) => {
      const idx = pages.findIndex((p) => p.id === id);
      if (idx < 0) return;
      const removed = pages[idx]!;
      const fallback = pages[idx + 1] ?? pages[idx - 1] ?? null;
      setWork((prev) => ({
        ...withoutPages(prev, new Set([id])),
        ...(prev.currentId === id ? { currentId: fallback?.id ?? null } : {}),
      }));
      const toastId = `scan-del-${id}-${Date.now()}`;
      undoToasts.current.push(toastId);
      pushToast({
        id: toastId,
        message: t('scanPageDeletedToast'),
        tone: 'neutral',
        actionLabel: t('undoAction'),
        onAction: () => {
          setWork((prev) => {
            const kept = [...withDraftKept(prev).pages];
            kept.splice(Math.min(idx, kept.length), 0, removed);
            return { pages: kept, draft: null, currentId: removed.id };
          });
          setMode('edit');
        },
      });
    },
    [pages, pushToast, setWork, t],
  );

  /** Every photo chosen is a page by then, and each has had its corners looked for. */
  const pagesToSave = async (ticket: LatestTicket): Promise<ScanPage[]> => {
    let awaited: Promise<void> | null = null;
    while (awaited !== imports.current) {
      awaited = imports.current;
      await awaited;
    }
    // (The step that goes on: two photos at once are much for a phone.)
    await pageStep.current;
    for (;;) {
      const page = allPages(workRef.current).find((p) => p.search);
      if (!page || !ticket.isCurrent()) return allPages(workRef.current);
      await lookForCorners(page);
    }
  };

  /** Writes the pages; false when nothing was. */
  const savePages = async (saved: ScanPage[], ticket: LatestTicket): Promise<boolean> => {
    const jpegDataUrls: string[] = [];
    for (const [i, page] of saved.entries()) {
      if (saved.length > 1) setSavingPage({ page: i + 1, total: saved.length });
      const picture = await pagePicture(page, SAVED_SIDE);
      // Closed meanwhile, which asks first: nothing is saved.
      if (!ticket.isCurrent()) return false;
      if (picture === null) {
        dropUnreadable(page);
        return false;
      }
      jpegDataUrls.push(picture);
    }
    setSavingPage(null);
    const pdf = isTauriRuntime() ? null : await docscanPagesPdf(jpegDataUrls);
    const { client, activePage } = useAppStore.getState();
    const target = !pdf && insertLink ? insertTargetPageId : null;
    // (The shell has the key of an encrypted page and the template of a note that is not written
    // yet, not the code that writes the PDF.)
    const isUnwritten = activePage?.id === target && Boolean(activePage?.unwritten);
    const pageOfShell = target && client && (isEncryptedPageId(target) || isUnwritten) ? target : null;
    if (client && pageOfShell) {
      const name = pageOfShell.replace(/^.*\//, '').replace(/\.[^.]+$/, '');
      await refuseLockedPage(client, pageOfShell, name, {
        lockedMessage: (locked) => t('androidSharePageLocked', { page: locked }),
      });
      // (A sync may have brought the encrypted page of a day that was not written yet.)
      if (isUnwritten) await client.call('page.read', { pageId: pageOfShell });
    }
    // Nothing is written behind an open "Discard the pages?".
    while (question.current) await question.current.answered;
    if (!ticket.isCurrent()) return false;

    if (!pdf) {
      const res = await docscanSavePagesPdf({
        jpegDataUrls,
        ...(title.trim() ? { outputName: title.trim() } : {}),
        ...(target && !pageOfShell ? { insertIntoPageId: target } : {}),
      });
      let unlinked = '';
      if (client && pageOfShell) {
        await client
          .call('page.append', { pageId: pageOfShell, text: `- ${res.markdownEmbed}`, separator: 'line' })
          .catch((err: unknown) => (unlinked = reason(err)));
      }
      pushToast({
        id: `scan-saved-${Date.now()}`,
        message: unlinked
          ? t('scanSavedNoLink', { path: res.savedPath, reason: unlinked })
          : t('scanSavedToast', { path: res.savedPath }),
        tone: unlinked ? 'danger' : 'success',
      });
      // The scan is saved whatever becomes of the lists: another try would save it twice.
      await Promise.all([loadAttachments(), refreshCoreData()]).catch((err: unknown) =>
        logFailure('the lists were not read again after a scan was saved', err),
      );
    } else {
      const name = downloadPdf(pdf, title);
      pushToast({
        id: `scan-saved-web-${Date.now()}`,
        message: t('scanDownloadedToast', { name }),
        tone: 'success',
      });
    }
    return true;
  };

  const handleSavePdf = async () => {
    if ((totalCount === 0 && reading === 0) || savingRef.current) return;
    savingRef.current = true;
    setSaving(true);
    // The parts that rest during a save lose the focus: it waits on "Cancel", and comes back.
    const focused = document.activeElement;
    if (focused instanceof HTMLElement && focused.closest('[data-rests]')) cancelRef.current?.focus();
    const ticket = opening.watch();
    const missing = unreadable.current;
    let isSaved = false;
    try {
      const saved = await pagesToSave(ticket);
      // Without a photo that was chosen it is another scan than the person thinks: they see it first.
      if (!ticket.isCurrent() || saved.length === 0 || unreadable.current !== missing) return;
      isSaved = await savePages(saved, ticket);
      if (!isSaved || !ticket.isCurrent()) return;
      // A photo chosen during the save is a page that is not saved yet.
      const ids = new Set(saved.map((p) => p.id));
      if (allPages(workRef.current).every((p) => ids.has(p.id)) && readingRef.current === 0) {
        discardingRef.current = true;
        await clearPersistedDraft();
        if (!ticket.isCurrent()) return;
        resetAndClose();
      } else {
        setWork((prev) => withoutPages(prev, ids));
      }
    } catch (err) {
      if (!ticket.isCurrent()) return;
      pushToast({ id: `scan-save-err-${Date.now()}`, message: t('scanSaveFailed', { error: reason(err) }), tone: 'danger' });
    } finally {
      if (ticket.isCurrent()) {
        savingRef.current = false;
        setSaving(false);
        setSavingPage(null);
        const isWaiting = [cancelRef.current, document.body].some((el) => el === document.activeElement);
        if (!isSaved && isWaiting && focused instanceof HTMLElement) window.setTimeout(() => focused.focus(), 0);
      }
    }
  };

  const handleCornerPointerDown = (corner: ScanCorner, e: ReactPointerEvent<HTMLButtonElement>) => {
    e.preventDefault();
    e.stopPropagation();
    // One finger moves one corner; another that comes down meanwhile moves none.
    if (dragged) return;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    setDragged({ corner, pointerId: e.pointerId });
  };

  const handleFramePointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!dragged || e.pointerId !== dragged.pointerId || !activePage || !frameRef.current) return;
    const rect = frameRef.current.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const shown = {
      x: clamp01((e.clientX - rect.left) / rect.width),
      y: clamp01((e.clientY - rect.top) / rect.height),
    };
    patchActivePage({
      quad: withCornerMoved(activePage.quad, dragged.corner, photoShare(shown, activePage.rotation)),
    });
    setLoupePos(shown);
  };

  const handleFramePointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.pointerId !== dragged?.pointerId) return;
    setDragged(null);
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
      quad: withCornerMoved(activePage.quad, corner, photoShare(shown, activePage.rotation)),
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
            endQuestion();
            return;
          }
          if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
          if ((e.ctrlKey || e.metaKey) && (e.key === 'Enter' || e.key.toLowerCase() === 's')) {
            e.preventDefault();
            void handleSavePdf();
            return;
          }
          // The pages being saved are as they were when that began.
          if (saving) return;
          if (mode === 'capture' && (e.key === ' ' || e.key === 'Enter') && cameraState === 'live') {
            // On a button these keys press that button (the shutter is one, too).
            if (e.target instanceof Element && e.target.closest('button')) return;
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
            readOnly={saving}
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
                  <div className="scan-dropzone" data-testid="scan-dropzone" data-rests inert={saving}>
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
                  data-rests
                  inert={saving}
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
                        data-dragging={dragged?.corner === corner ? 'true' : undefined}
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
                <div className="scan-capturebar" data-rests inert={saving}>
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
              <div className="scan-toolrow" data-rests inert={saving}>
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
            <aside className="scan-side" aria-label={t('scanTitle')} data-rests inert={saving}>
              <section className="scan-side__group">
                <h3 className="scan-side__label">{t('scanCornersLabel')}</h3>
                <div className="scan-side__row">
                  <Button
                    variant="secondary"
                    size="sm"
                    icon={<ScanSearch size={14} />}
                    disabled={detecting}
                    data-testid="scan-auto-detect-btn"
                    onClick={() => patchActivePage({ search: { from: activePage.quad, asked: true } })}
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

        <div className="scan-filmstrip" data-testid="scan-filmstrip" role="list" data-rests inert={saving}>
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
                    movePage(dragThumbIdx, idx);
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
                    setWork((prev) => ({ ...withDraftKept(prev), currentId: pg.id }));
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
            onClick={handleKeepPage}
          >
            <Plus size={18} aria-hidden="true" />
            <span>{t('scanAddPage')}</span>
          </button>
        </div>

        <footer className="scan-view__foot">
          {confirmDiscard ? (
            <M10aInlineConfirm
              message={t('scanDiscardConfirm', { count: totalCount + reading })}
              confirmLabel={t('scanDiscard')}
              cancelLabel={t('scanKeepScanning')}
              onConfirm={discardAndClose}
              onCancel={endQuestion}
              testId="scan-discard-confirm"
            />
          ) : (
            <>
              {isTauriRuntime() ? (
                <label className="scan-view__insert">
                  <input
                    type="checkbox"
                    checked={insertLink}
                    disabled={!insertTargetPageId || saving}
                    data-testid="scan-insert-checkbox"
                    onChange={(e) => setInsertLink(e.target.checked)}
                  />
                  <span>{t('scanInsertIntoNote')}</span>
                </label>
              ) : (
                <span className="scan-view__insert" data-testid="scan-browser-note">
                  {t('scanBrowserDownloads')}
                </span>
              )}
              <div className="scan-view__foot-actions">
                <Button ref={cancelRef} variant="ghost" size="sm" onClick={requestClose}>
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
                  {savingPage ? t('scanSavingPage', savingPage) : saving ? t('scanSaving') : t('scanSavePdf')}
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
