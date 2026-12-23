import { ScanLine } from 'lucide-react';
import { type FormEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import {
  Badge,
  BrulionIcon,
  Button,
  Chip,
  EmptyState,
  SegmentedControl,
  type BrulionIconName,
} from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  docscanToPdf,
  isTauriRuntime,
  mediaInspect,
  mediaSaveTranscript,
  normalizeRpcError,
  openExternalPath,
  pdfAddAnnotation,
  pdfInspect,
  pickScanImageFiles,
  resolveVaultAssetUrl,
  speechTranscribeFile,
  subscribeSpeechProgress,
  webpictureDownload,
  type AttachmentFilterKind,
  type AttachmentItem,
  type AttachmentKind,
  type MediaInspectResultDto,
  type PdfAnnotationDto,
  type PdfInspectResultDto,
  type PdfOutlineEntryDto,
  type SpeechSegmentDto,
} from '@/rpc';
import { findVaultAttachment } from '@/shell/assetUrls';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import {
  copyNotebookImage,
  getImageActionCapabilities,
  revealNotebookImage,
  saveNotebookImageCopy,
  shareNotebookImage,
} from '@/shell/imageActions';
import { canPlayEmbeddedMedia, embeddedMediaKind } from '@/shell/MediaEmbedTiles';
import { ImageLightbox } from '@/shell/OfmBlocks';
import {
  clearPdfAttachmentAnnotationDraft,
  getPdfAttachmentAnnotationDraft,
  setPdfAttachmentAnnotationDraft,
} from '@/shell/sessionDrafts';
import { useFocusReturn } from '@/components/overlay/useFocusReturn';
import { useOverlay } from '@/shell/overlayStack';
import { InlineConfirm } from './SettingsM7Primitives';
import { PdfVisualPreview, PDF_ZOOM_LEVELS, type PdfZoomLevel } from './PdfVisualPreview';
import { useAppStore } from '@/store/appStore';
import '@/styles/views/AttachmentsView.css';

const DRAWER_FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(', ');

const EMPTY_PDF_OUTLINE: PdfOutlineEntryDto[] = [];
const EMPTY_PDF_ANNOTATIONS: PdfAnnotationDto[] = [];

/**
 * A video by its name, as in a note's embed (`embeddedMediaKind`): a `.webm` is one, the app's
 * own voice note (`recording-<date>T<time>.webm`) is a sound.
 */
function isVideoPath(path: string): boolean {
  return embeddedMediaKind(path) === 'video';
}

/** A sound or a video: what the backend lists as audio, and every file that embeds as a player. */
function isMediaItem(item: AttachmentItem): boolean {
  return item.kind === 'audio' || embeddedMediaKind(item.path) !== null;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

function formatSecondsToFragment(seconds: number): {
  fragment: string;
  display: string;
  wholeSeconds: number;
} {
  const safe = Number.isFinite(seconds) && seconds > 0 ? Math.floor(seconds) : 0;
  const hrs = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const secs = safe % 60;
  const display =
    hrs > 0
      ? `${hrs}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`
      : `${mins}:${String(secs).padStart(2, '0')}`;
  return {
    fragment: `#t=${display}`,
    display,
    wholeSeconds: safe,
  };
}

async function copyTextSafe(text: string): Promise<boolean> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Ignore clipboard rejection in headless/test environments.
  }
  return false;
}

function iconNameForKind(kind: AttachmentKind, path: string): BrulionIconName {
  const media = embeddedMediaKind(path);
  if (media === 'video') return 'film';
  if (media === 'audio') return 'music';
  switch (kind) {
    case 'image':
      return 'image';
    case 'pdf':
      return 'file-text';
    case 'audio':
      return 'music';
    case 'other':
      return 'file';
  }
}

function iconForKind(kind: AttachmentKind, path: string, size = 20) {
  return <BrulionIcon name={iconNameForKind(kind, path)} size={size} strokeWidth={1.75} />;
}

function joinVaultPath(vaultPath: string, relPath: string): string {
  const vault = vaultPath.trim().replace(/[\\/]+$/, '');
  const rel = relPath.trim().replace(/^(?:\.[\\/])+/, '').replace(/^[\\/]+/, '');
  if (!vault) return rel;
  const sep = vault.includes('\\') && !vault.includes('/') ? '\\' : '/';
  return `${vault}${sep}${sep === '\\' ? rel.replaceAll('/', '\\') : rel}`;
}

export function AttachmentsView() {
  const { t, tp } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const activePageId = useAppStore((s) => s.activePageId);
  const tree = useAppStore((s) => s.tree);
  const attachments = useAppStore((s) => s.attachments);
  const attachmentsHydrated = useAppStore((s) => s.attachmentsHydrated);
  const attachmentOpenRequest = useAppStore((s) => s.attachmentOpenRequest);
  const totalBytes = useAppStore((s) => s.attachmentsTotalBytes);
  const activeKind = useAppStore((s) => s.attachmentsKind);
  const query = useAppStore((s) => s.attachmentsQuery);
  const loadAttachments = useAppStore((s) => s.loadAttachments);
  const openPage = useAppStore((s) => s.openPage);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const playGlobalMedia = useAppStore((s) => s.playGlobalMedia);
  const openScanView = useAppStore((s) => s.openScanView);
  const navigate = useAppStore((s) => s.navigate);
  const settings = useAppStore((s) => s.settings);
  const platform = useAppStore((s) => s.platform);
  const pushToast = useAppStore((s) => s.pushToast);

  const isNative = isTauriRuntime();
  // A WebView without a media backend gets no `<audio>` or `<video>` at all: loading a file there
  // ends the page's process (`canPlayEmbeddedMedia`). The preview says the file cannot be played.
  const canPlayMedia = canPlayEmbeddedMedia();

  const [layout, setLayout] = useState<'grid' | 'list'>('grid');
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [missingRequestedPath, setMissingRequestedPath] = useState<string | null>(null);
  const handledRequestSeqRef = useRef<number>(0);
  useEffect(() => {
    if (!attachmentOpenRequest) {
      setMissingRequestedPath(null);
      return;
    }
    if (handledRequestSeqRef.current === attachmentOpenRequest.seq) return;
    if (!attachmentsHydrated || activeKind !== 'all' || query !== '') return;
    handledRequestSeqRef.current = attachmentOpenRequest.seq;
    const hit = findVaultAttachment(attachmentOpenRequest.path, attachments);
    if (hit) {
      setMissingRequestedPath(null);
      setSelectedId(hit.id);
    } else {
      setSelectedId(null);
      setMissingRequestedPath(attachmentOpenRequest.path);
    }
  }, [attachmentOpenRequest, attachments, attachmentsHydrated, activeKind, query]);
  // The drawer's picture opened in the fullscreen viewer (zoom, pan, pinch).
  const [imageViewerOpen, setImageViewerOpen] = useState(false);
  const [imageCopied, setImageCopied] = useState(false);
  const [imageActionBusy, setImageActionBusy] = useState<'copy' | 'share' | 'save' | null>(null);
  const previewImgRef = useRef<HTMLImageElement | null>(null);
  const imageCopiedTimerRef = useRef<number | null>(null);
  const [activePdfPage, setActivePdfPage] = useState(1);
  const [pdfZoom, setPdfZoom] = useState<PdfZoomLevel>(100);
  const [pdfPreviewVisible, setPdfPreviewVisible] = useState(true);

  // Header quick tools (Web Picture Download & Document Scan to PDF)
  const [activeTool, setActiveTool] = useState<'none' | 'webpicture' | 'docscan'>('none');

  // Web Picture Download state
  const [webPicUrl, setWebPicUrl] = useState('');
  const [webPicName, setWebPicName] = useState('');
  const [webPicPageId, setWebPicPageId] = useState('');
  const [webPicBusy, setWebPicBusy] = useState(false);
  const [webPicResult, setWebPicResult] = useState<{
    ok: boolean;
    message: string;
    embed?: string;
  } | null>(null);

  // Document Scan to PDF state
  const [scanPathsText, setScanPathsText] = useState('');
  const [scanOutputName, setScanOutputName] = useState('');
  const [scanPageId, setScanPageId] = useState('');
  const [scanBusy, setScanBusy] = useState(false);
  const [scanResult, setScanResult] = useState<{
    ok: boolean;
    message: string;
    embed?: string;
  } | null>(null);

  // PDF Outline & Annotations state
  const [pdfInfo, setPdfInfo] = useState<PdfInspectResultDto | null>(null);
  const [pdfLoading, setPdfLoading] = useState(false);
  const [annText, setAnnText] = useState('');
  const [annAuthor, setAnnAuthor] = useState('');
  const [annDraftRestored, setAnnDraftRestored] = useState(false);
  const [shownAnnPdfKey, setShownAnnPdfKey] = useState('');
  const [annBusy, setAnnBusy] = useState(false);
  const [annFeedback, setAnnFeedback] = useState<{ ok: boolean; message: string } | null>(null);

  // Audio/Video #t= Player & Transcript state
  const mediaRef = useRef<HTMLMediaElement | null>(null);
  const [mediaFragment, setMediaFragment] = useState('');
  const [mediaInfo, setMediaInfo] = useState<MediaInspectResultDto | null>(null);
  const [mediaCopiedNote, setMediaCopiedNote] = useState<string | null>(null);
  const [transcriptPageId, setTranscriptPageId] = useState('');
  const [transcriptBody, setTranscriptBody] = useState('');
  const [transcriptBusy, setTranscriptBusy] = useState(false);
  const [transcriptFeedback, setTranscriptFeedback] = useState<{
    ok: boolean;
    message: string;
  } | null>(null);
  const [whisperLang, setWhisperLang] = useState('auto');
  const [whisperState, setWhisperState] = useState<'idle' | 'needs-model' | 'running' | 'done' | 'failed'>('idle');
  const [whisperPercent, setWhisperPercent] = useState(0);
  const [whisperError, setWhisperError] = useState<string | null>(null);
  const [whisperSegments, setWhisperSegments] = useState<SpeechSegmentDto[]>([]);
  const [confirmRetranscribe, setConfirmRetranscribe] = useState(false);

  const selectedItem = useMemo<AttachmentItem | null>(
    () => (selectedId ? attachments.find((a) => a.id === selectedId) ?? null : null),
    [attachments, selectedId],
  );

  const selectedPdfDraftPath = selectedItem?.kind === 'pdf' ? selectedItem.path : '';
  const currentAnnPdfKey = `${vaultPath}\u0000${selectedPdfDraftPath}`;
  if (shownAnnPdfKey !== currentAnnPdfKey) {
    setShownAnnPdfKey(currentAnnPdfKey);
    const saved = getPdfAttachmentAnnotationDraft(vaultPath, selectedPdfDraftPath);
    setAnnAuthor(saved?.author ?? '');
    setAnnText(saved?.text ?? '');
    setAnnDraftRestored(Boolean(saved && saved.text.trim().length > 0));
    setAnnFeedback(null);
  }

  const selectedIsMedia = useMemo(
    () => Boolean(selectedItem && isMediaItem(selectedItem)),
    [selectedItem],
  );

  const selectedIsVideo = useMemo(
    () => Boolean(selectedItem && isVideoPath(selectedItem.path)),
    [selectedItem],
  );

  const selectedPreviewUrl = useMemo(
    () =>
      selectedItem?.kind === 'image'
        ? resolveVaultAssetUrl(vaultPath, selectedItem.path, selectedItem.previewUrl)
        : undefined,
    [selectedItem, vaultPath],
  );

  const selectedMediaUrl = useMemo(
    () =>
      selectedItem && selectedIsMedia
        ? resolveVaultAssetUrl(vaultPath, selectedItem.path, selectedItem.previewUrl)
        : undefined,
    [selectedIsMedia, selectedItem, vaultPath],
  );

  const selectedPdfUrl = useMemo(
    () =>
      selectedItem?.kind === 'pdf'
        ? resolveVaultAssetUrl(vaultPath, selectedItem.path, selectedItem.previewUrl)
        : undefined,
    [selectedItem, vaultPath],
  );

  const pdfTotalPages = Math.max(1, selectedItem?.pageCount ?? 1);

  const jumpToPdfPage = (page: number) => {
    if (!Number.isFinite(page) || page < 1) return;
    setActivePdfPage(Math.min(pdfTotalPages, Math.floor(page)));
    setPdfPreviewVisible(true);
  };

  const stepPdfZoom = (direction: 1 | -1) => {
    setPdfZoom((current) => {
      const idx = PDF_ZOOM_LEVELS.indexOf(current);
      const next = PDF_ZOOM_LEVELS[Math.min(PDF_ZOOM_LEVELS.length - 1, Math.max(0, idx + direction))];
      return next ?? current;
    });
  };

  // The drawer's page is a preview; the PDF's own tab has the outline, search, notes and the
  // whole window (`PdfTabView`).
  const handleOpenPdfInTab = () => {
    if (!selectedItem) return;
    const target =
      activePdfPage > 1 ? `${selectedItem.path}#page=${activePdfPage}` : selectedItem.path;
    setSelectedId(null);
    void navigate({ destination: 'pdf', filePath: target });
  };

  const handleOpenPdfExternally = () => {
    if (!selectedItem) return;
    void openExternalPath(joinVaultPath(vaultPath, selectedItem.path));
  };

  const availablePages = useMemo(() => {
    const folders = tree?.folders ?? [];
    const seen = new Set<string>();
    const out: Array<{ id: string; title: string }> = [];
    for (const folder of folders) {
      for (const page of folder.pages) {
        if (!seen.has(page.id)) {
          seen.add(page.id);
          out.push({ id: page.id, title: page.title });
        }
      }
    }
    return out;
  }, [tree]);

  const prevSelectedIdRef = useRef<string | null>(null);
  useEffect(() => {
    if (prevSelectedIdRef.current !== selectedId) {
      prevSelectedIdRef.current = selectedId;
      setActivePdfPage(1);
      setPdfZoom(100);
      setPdfPreviewVisible(true);
      setPdfInfo(null);
      setAnnFeedback(null);
      setMediaInfo(null);
      setMediaFragment('');
      setMediaCopiedNote(null);
      setTranscriptBody('');
      setTranscriptFeedback(null);
      setWhisperState('idle');
      setWhisperPercent(0);
      setWhisperError(null);
      setWhisperSegments([]);
      setConfirmRetranscribe(false);
      setImageCopied(false);
      setImageActionBusy(null);
      if (imageCopiedTimerRef.current !== null) {
        window.clearTimeout(imageCopiedTimerRef.current);
        imageCopiedTimerRef.current = null;
      }
      if (selectedItem) {
        const defaultPage =
          selectedItem.referencedBy[0]?.pageId ?? activePageId ?? availablePages[0]?.id ?? '';
        setTranscriptPageId(defaultPage);
      }
    }
  }, [selectedId, selectedItem, activePageId, availablePages]);

  useEffect(
    () => () => {
      if (imageCopiedTimerRef.current !== null) {
        window.clearTimeout(imageCopiedTimerRef.current);
      }
    },
    [],
  );

  const selectedImageCaps = useMemo(
    () => getImageActionCapabilities(platform, Boolean(selectedItem?.path)),
    [platform, selectedItem?.path],
  );

  const buildSelectedImageTarget = () =>
    selectedItem && selectedPreviewUrl
      ? {
          src: selectedPreviewUrl,
          vaultPath: selectedItem.path,
          alt: selectedItem.name,
          imgElement: previewImgRef.current,
        }
      : null;

  const handleCopySelectedImage = async () => {
    const target = buildSelectedImageTarget();
    if (!target || imageActionBusy) return;
    setImageActionBusy('copy');
    const res = await copyNotebookImage(target, platform);
    setImageActionBusy(null);
    if (res.ok) {
      setImageCopied(true);
      if (imageCopiedTimerRef.current !== null) {
        window.clearTimeout(imageCopiedTimerRef.current);
      }
      imageCopiedTimerRef.current = window.setTimeout(() => {
        setImageCopied(false);
        imageCopiedTimerRef.current = null;
      }, 1800);
      pushToast({
        id: `att-img-copy-${Date.now()}`,
        message: t('mediaImageCopied'),
        tone: 'success',
      });
    } else {
      pushToast({
        id: `att-img-copy-err-${Date.now()}`,
        message: res.error ? `${t('mediaImageCopyFailed')}: ${res.error}` : t('mediaImageCopyFailed'),
        tone: 'danger',
      });
    }
  };

  const handleShareSelectedImage = async () => {
    const target = buildSelectedImageTarget();
    if (!target || imageActionBusy) return;
    setImageActionBusy('share');
    const res = await shareNotebookImage(target, { chooserTitle: t('mediaImageShare'), platform });
    setImageActionBusy(null);
    if (!res.ok && !res.cancelled) {
      pushToast({
        id: `att-img-share-err-${Date.now()}`,
        message: res.error ? `${t('mediaImageShareFailed')}: ${res.error}` : t('mediaImageShareFailed'),
        tone: 'danger',
      });
    }
  };

  const handleSaveSelectedImage = async () => {
    const target = buildSelectedImageTarget();
    if (!target || imageActionBusy) return;
    setImageActionBusy('save');
    const res = await saveNotebookImageCopy(target, {
      dialogTitle: t('mediaImageSaveCopy'),
      platform,
    });
    setImageActionBusy(null);
    if (res.cancelled) return;
    if (res.ok) {
      pushToast({
        id: `att-img-save-${Date.now()}`,
        message: t('mediaImageSavedCopy'),
        tone: 'success',
      });
    } else {
      pushToast({
        id: `att-img-save-err-${Date.now()}`,
        message: res.error ? `${t('mediaImageSaveFailed')}: ${res.error}` : t('mediaImageSaveFailed'),
        tone: 'danger',
      });
    }
  };

  const handleRevealSelectedImage = async () => {
    const target = buildSelectedImageTarget();
    if (!target) return;
    const ok = await revealNotebookImage(target, platform);
    if (!ok) {
      pushToast({
        id: `att-img-reveal-err-${Date.now()}`,
        message: t('mediaImageRevealFailed'),
        tone: 'danger',
      });
    }
  };

  useEffect(() => {
    if (!selectedItem || transcriptPageId) return;
    const defaultPage =
      selectedItem.referencedBy[0]?.pageId ?? activePageId ?? availablePages[0]?.id ?? '';
    if (defaultPage) {
      setTranscriptPageId(defaultPage);
    }
  }, [selectedItem, transcriptPageId, activePageId, availablePages]);

  useAndroidBackHandler(Boolean(selectedItem), BACK_PRIORITY.MODAL, () => {
    setSelectedId(null);
  });

  // The preview drawer is a modal sheet: it is drawn in a portal on `document.body` (a fixed
  // layer inside the scrolled view let the view's overlay scrollbar paint across the page), takes
  // Escape and Tab as the top of the overlay stack, and gives the focus back to the card that
  // opened it.
  const drawerRef = useRef<HTMLElement | null>(null);
  const drawerOpen = Boolean(selectedItem);
  const handleDrawerTab = useCallback((event: KeyboardEvent) => {
    const drawer = drawerRef.current;
    if (!drawer) return;
    const focusables = Array.from(
      drawer.querySelectorAll<HTMLElement>(DRAWER_FOCUSABLE_SELECTOR),
    ).filter((el) => el.offsetParent !== null || el === document.activeElement);
    if (focusables.length === 0) {
      event.preventDefault();
      drawer.focus();
      return;
    }
    const first = focusables[0]!;
    const last = focusables[focusables.length - 1]!;
    const current = document.activeElement as HTMLElement | null;
    if (event.shiftKey) {
      if (!current || current === first || !drawer.contains(current)) {
        event.preventDefault();
        last.focus();
      }
    } else if (!current || current === last || !drawer.contains(current)) {
      event.preventDefault();
      first.focus();
    }
  }, []);
  useOverlay(drawerOpen, {
    blocking: true,
    // The fullscreen picture viewer is on top and takes Escape and Tab for itself.
    onEscape: () => {
      if (imageViewerOpen) return false;
      setSelectedId(null);
    },
    onTab: (event) => {
      if (imageViewerOpen) return;
      handleDrawerTab(event);
    },
  });
  useFocusReturn(drawerOpen, drawerRef);
  useEffect(() => {
    if (!drawerOpen) return;
    const drawer = drawerRef.current;
    if (drawer && !drawer.contains(document.activeElement)) drawer.focus();
  }, [drawerOpen]);

  // The viewer belongs to the attachment it was opened for.
  useEffect(() => {
    setImageViewerOpen(false);
  }, [selectedId]);

  // Load real PDF outline & annotations via Tauri when a PDF attachment is selected
  useEffect(() => {
    if (!selectedItem || selectedItem.kind !== 'pdf' || !isNative) {
      return;
    }
    let cancelled = false;
    setPdfLoading(true);
    void pdfInspect(selectedItem.path)
      .then((res) => {
        if (!cancelled) {
          setPdfInfo(res);
          setPdfLoading(false);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setPdfInfo(null);
          setPdfLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [selectedItem?.path, selectedItem?.kind, isNative]);

  // Load media metadata & paired transcript via Tauri when an audio/video attachment is selected
  useEffect(() => {
    if (!selectedItem || !selectedIsMedia || !isNative) {
      return;
    }
    let cancelled = false;
    void mediaInspect(selectedItem.path)
      .then((res) => {
        if (!cancelled && res) {
          setMediaInfo(res);
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [selectedItem?.path, selectedIsMedia, isNative]);

  // Subscribe to live Whisper transcription progress
  useEffect(() => {
    if (!selectedItem || !selectedIsMedia || !isNative) return;
    return subscribeSpeechProgress((ev) => {
      if (ev.path !== selectedItem.path) return;
      setWhisperPercent(ev.percent);
      if (ev.stage === 'error') {
        setWhisperState('failed');
        setWhisperError(ev.error ?? 'Error');
      } else if (ev.stage === 'done') {
        setWhisperState('done');
      }
    });
  }, [selectedItem, selectedIsMedia, isNative]);

  const handleWhisperTranscribe = async () => {
    if (!selectedItem) return;
    setWhisperState('running');
    setWhisperPercent(10);
    setWhisperError(null);
    setConfirmRetranscribe(false);
    try {
      const res = await speechTranscribeFile({
        path: selectedItem.path,
        language: whisperLang,
        modelId: settings?.whisperModel || 'whisper-small',
        saveToNote: true,
      });
      if (res.ok) {
        setWhisperSegments(res.segments);
        setWhisperPercent(100);
        setWhisperState('done');
        if (isNative) {
          const refreshed = await mediaInspect(selectedItem.path, mediaFragment || undefined);
          if (refreshed) setMediaInfo(refreshed);
        }
      } else {
        const msg = res.error ?? t('attachTranscribeNeedsModel');
        if (msg.toLowerCase().includes('not downloaded') || msg.toLowerCase().includes('model')) {
          setWhisperState('needs-model');
        } else {
          setWhisperState('failed');
        }
        setWhisperError(msg);
      }
    } catch (err) {
      setWhisperState('failed');
      setWhisperError(normalizeRpcError(err).message);
    }
  };

  const handleOpenInGlobalPlayer = (fullscreen = false) => {
    if (!selectedItem || !selectedMediaUrl) return;
    const firstRef = selectedItem.referencedBy[0];
    playGlobalMedia({
      id: selectedItem.id,
      path: selectedItem.path,
      title: selectedItem.name,
      src: selectedMediaUrl,
      kind: selectedIsVideo ? 'video' : 'audio',
      ...(firstRef ? { sourcePageId: firstRef.pageId, sourcePageTitle: firstRef.pageTitle } : {}),
      startSeconds: mediaRef.current?.currentTime || 0,
      ...(whisperSegments.length > 0 ? { transcript: whisperSegments } : {}),
      fullscreenOpen: fullscreen && selectedIsVideo,
    });
  };

  useEffect(() => {
    if (!selectedItem) return;
    const onKeyDown = (event: KeyboardEvent) => {
      // The fullscreen viewer is on top and has its own keys (Escape closes it, not the drawer).
      // Escape for the drawer itself is the overlay stack's (`useOverlay` above).
      if (imageViewerOpen) return;
      const target = event.target as HTMLElement | null;
      const isEditable =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement;
      if (isEditable) return;

      if (selectedItem.kind === 'pdf' && selectedItem.pageCount) {
        if (event.key === 'ArrowRight') {
          setActivePdfPage((prev) => Math.min(selectedItem.pageCount ?? 1, prev + 1));
        } else if (event.key === 'ArrowLeft') {
          setActivePdfPage((prev) => Math.max(1, prev - 1));
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [selectedItem, imageViewerOpen]);

  const pdfCount = useMemo(
    () => attachments.filter((item) => item.kind === 'pdf').length,
    [attachments],
  );

  const filters: Array<{ id: AttachmentFilterKind; label: string }> = [
    { id: 'all', label: t('attachmentsFilterAll') },
    { id: 'image', label: t('attachmentsFilterImages') },
    { id: 'pdf', label: t('attachmentsFilterPdf') },
    { id: 'audio', label: t('attachmentsFilterAudio') },
    { id: 'other', label: t('attachmentsFilterOther') },
  ];

  const handleJumpToPage = (pageId: string) => {
    setSelectedId(null);
    void openPage(pageId, {
      title: t('navAttachments'),
      target: { destination: 'attachments' },
    });
  };

  const handleAddPdfAnnotation = async (event: FormEvent) => {
    event.preventDefault();
    if (!selectedItem || selectedItem.kind !== 'pdf' || !annText.trim()) return;
    setAnnBusy(true);
    setAnnFeedback(null);
    try {
      const res = await pdfAddAnnotation({
        relativePath: selectedItem.path,
        page: activePdfPage,
        text: annText.trim(),
        ...(annAuthor.trim() ? { author: annAuthor.trim() } : {}),
      });
      if (res.ok) {
        setAnnText('');
        setAnnDraftRestored(false);
        setPdfAttachmentAnnotationDraft(vaultPath, selectedItem.path, {
          author: annAuthor,
          text: '',
        });
        setAnnFeedback({
          ok: true,
          message: t('pdfAnnotationSaved', { count: res.annotationsCount }),
        });
        const refreshed = await pdfInspect(selectedItem.path);
        if (refreshed) {
          setPdfInfo(refreshed);
        }
      } else {
        setAnnFeedback({
          ok: false,
          message: res.error ?? t('attachmentsNativeOnlyNotice'),
        });
      }
    } catch (err) {
      setAnnFeedback({
        ok: false,
        message: normalizeRpcError(err).message,
      });
    } finally {
      setAnnBusy(false);
    }
  };

  const handleCaptureMediaTimestamp = async () => {
    if (!selectedItem) return;
    try {
      const rawCurrentTime = mediaRef.current?.currentTime ?? 0;
      const computed = formatSecondsToFragment(rawCurrentTime);
      const fragToInspect =
        mediaFragment.trim().length > 0 && rawCurrentTime <= 0
          ? mediaFragment.trim()
          : computed.fragment;
      setMediaFragment(fragToInspect);

      if (isNative) {
        const inspected = await mediaInspect(selectedItem.path, fragToInspect);
        if (inspected) {
          setMediaInfo(inspected);
          await copyTextSafe(inspected.markdownSnippet);
          setMediaCopiedNote(t('mediaSnippetCopied', { snippet: inspected.markdownSnippet }));
          return;
        }
      }

      const fallbackSnippet = `![[${selectedItem.path}${fragToInspect}]]`;
      setMediaInfo({
        path: selectedItem.path,
        kind: selectedIsVideo ? 'video' : 'audio',
        startSeconds: computed.wholeSeconds,
        formattedTime: computed.display,
        markdownSnippet: fallbackSnippet,
      });
      await copyTextSafe(fallbackSnippet);
      setMediaCopiedNote(t('mediaSnippetCopied', { snippet: fallbackSnippet }));
    } catch {
      // Ignore media timestamp capture errors cleanly
    }
  };

  const handleInspectFragmentChange = async (nextFragment: string) => {
    setMediaFragment(nextFragment);
    if (!selectedItem || !isNative) return;
    try {
      const inspected = await mediaInspect(selectedItem.path, nextFragment);
      if (inspected) {
        setMediaInfo(inspected);
      }
    } catch {
      // Ignore transient inspect error
    }
  };

  const handleCopyMediaSnippet = async () => {
    if (!selectedItem) return;
    try {
      const snippet =
        mediaInfo?.markdownSnippet ??
        (mediaFragment.trim()
          ? `![[${selectedItem.path}#${mediaFragment.trim().replace(/^#/, '')}]]`
          : `![[${selectedItem.path}]]`);
      await copyTextSafe(snippet);
      setMediaCopiedNote(t('mediaSnippetCopied', { snippet }));
    } catch {
      // Ignore clipboard failure cleanly
    }
  };

  const handleSaveTranscript = async (event: FormEvent) => {
    event.preventDefault();
    if (!selectedItem || !transcriptBody.trim() || !transcriptPageId.trim()) return;
    setTranscriptBusy(true);
    setTranscriptFeedback(null);
    try {
      const liveSeconds = mediaRef.current?.currentTime ?? 0;
      const timestampSeconds =
        mediaInfo?.startSeconds ?? (liveSeconds > 0 ? Math.floor(liveSeconds) : undefined);
      const res = await mediaSaveTranscript({
        relativePath: selectedItem.path,
        pageId: transcriptPageId.trim(),
        transcriptText: transcriptBody.trim(),
        ...(typeof timestampSeconds === 'number' ? { timestampSeconds } : {}),
      });
      if (res.ok) {
        setTranscriptBody('');
        setTranscriptFeedback({
          ok: true,
          message: t('mediaTranscriptSaved', { page: res.pageId }),
        });
        const refreshed = await mediaInspect(selectedItem.path, mediaFragment || undefined);
        if (refreshed) {
          setMediaInfo(refreshed);
        }
      } else {
        setTranscriptFeedback({
          ok: false,
          message: res.error ?? t('attachmentsNativeOnlyNotice'),
        });
      }
    } catch (err) {
      setTranscriptFeedback({
        ok: false,
        message: normalizeRpcError(err).message,
      });
    } finally {
      setTranscriptBusy(false);
    }
  };

  const handleWebPictureSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (!webPicUrl.trim()) return;
    setWebPicBusy(true);
    setWebPicResult(null);
    try {
      const res = await webpictureDownload({
        url: webPicUrl.trim(),
        ...(webPicName.trim() ? { targetName: webPicName.trim() } : {}),
        ...(webPicPageId.trim() ? { insertIntoPageId: webPicPageId.trim() } : {}),
      });
      if (res.ok) {
        setWebPicUrl('');
        setWebPicName('');
        setWebPicResult({
          ok: true,
          message: t('attachmentsWebPictureDone', { embed: res.markdownEmbed }),
          embed: res.markdownEmbed,
        });
        await loadAttachments(activeKind, query);
      } else {
        setWebPicResult({
          ok: false,
          message: res.error ?? t('attachmentsNativeOnlyNotice'),
        });
      }
    } catch (err) {
      setWebPicResult({
        ok: false,
        message: normalizeRpcError(err).message,
      });
    } finally {
      setWebPicBusy(false);
    }
  };

  const handlePickScanImages = async () => {
    try {
      const picked = await pickScanImageFiles({
        title: t('attachmentsDocScanTitle'),
        extensions: ['jpg', 'jpeg'],
        filterName: 'JPEG',
      });
      if (picked.length > 0) {
        setScanPathsText((prev) => {
          const existing = prev
            .split('\n')
            .map((line) => line.trim())
            .filter(Boolean);
          return [...existing, ...picked].join('\n');
        });
      }
    } catch {
      // Ignore canceled picker errors
    }
  };

  const handleDocScanSubmit = async (event: FormEvent) => {
    event.preventDefault();
    const paths = scanPathsText
      .split('\n')
      .map((line) => line.trim())
      .filter(Boolean);
    if (paths.length === 0) return;
    setScanBusy(true);
    setScanResult(null);
    try {
      const res = await docscanToPdf({
        sourceImagePaths: paths,
        ...(scanOutputName.trim() ? { outputName: scanOutputName.trim() } : {}),
        ...(scanPageId.trim() ? { insertIntoPageId: scanPageId.trim() } : {}),
      });
      if (res.ok) {
        setScanPathsText('');
        setScanOutputName('');
        setScanResult({
          ok: true,
          message: tp('attachmentsDocScanDone', res.pageCount, { embed: res.markdownEmbed }),
          embed: res.markdownEmbed,
        });
        await loadAttachments(activeKind, query);
      } else {
        setScanResult({
          ok: false,
          message: res.error ?? t('attachmentsNativeOnlyNotice'),
        });
      }
    } catch (err) {
      setScanResult({
        ok: false,
        message: normalizeRpcError(err).message,
      });
    } finally {
      setScanBusy(false);
    }
  };

  const effectiveMediaSnippet =
    mediaInfo?.markdownSnippet ??
    (selectedItem
      ? mediaFragment.trim()
        ? `![[${selectedItem.path}#${mediaFragment.trim().replace(/^#/, '')}]]`
        : `![[${selectedItem.path}]]`
      : '');

  return (
    <div className="view-container" data-testid="attachments-view">
      <div className="view-header">
        <div>
          <h1 className="view-title">{t('navAttachments')}</h1>
          <p className="view-subtitle">{t('attachmentsSubtitle')}</p>
        </div>
        <div className="attachments-header-actions">
          <Button
            variant={activeTool === 'webpicture' ? 'primary' : 'secondary'}
            size="sm"
            data-testid="attachments-webpicture-btn"
            icon={<BrulionIcon name="download" size={14} />}
            onClick={() =>
              setActiveTool((prev) => (prev === 'webpicture' ? 'none' : 'webpicture'))
            }
          >
            {t('attachmentsWebPictureBtn')}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            data-testid="attachments-scan-camera-btn"
            icon={<ScanLine size={14} />}
            onClick={() => openScanView(activePageId ? { insertIntoPageId: activePageId } : undefined)}
          >
            {t('scanOpenBtn')}
          </Button>
          <Button
            variant={activeTool === 'docscan' ? 'primary' : 'secondary'}
            size="sm"
            data-testid="attachments-docscan-btn"
            icon={<BrulionIcon name="scan-text" size={14} />}
            onClick={() => setActiveTool((prev) => (prev === 'docscan' ? 'none' : 'docscan'))}
          >
            {t('attachmentsDocScanBtn')}
          </Button>
          <SegmentedControl<'grid' | 'list'>
            ariaLabel={t('navAttachments')}
            value={layout}
            onChange={setLayout}
            options={[
              {
                value: 'grid',
                label: t('attachmentsViewGrid'),
                icon: <BrulionIcon name="layout-grid" size={13} />,
              },
              {
                value: 'list',
                label: t('attachmentsViewList'),
                icon: <BrulionIcon name="list" size={13} />,
              },
            ]}
          />
        </div>
      </div>

      {activeTool === 'webpicture' ? (
        <section className="attachments-tool-panel" data-testid="attachments-webpicture-panel">
          <div className="attachments-tool-panel__head">
            <h2 className="attachments-tool-panel__title">{t('attachmentsWebPictureTitle')}</h2>
            <Button
              variant="icon"
              aria-label={t('close')}
              icon={<BrulionIcon name="x" size={15} />}
              onClick={() => setActiveTool('none')}
            />
          </div>
          {!isNative ? (
            <p className="attachments-tool-notice">{t('attachmentsNativeOnlyNotice')}</p>
          ) : null}
          <form className="attachments-tool-form" onSubmit={(e) => void handleWebPictureSubmit(e)}>
            <div className="attachments-tool-form__field">
              <label
                className="attachments-tool-form__label"
                htmlFor="attachments-webpicture-url"
              >
                {t('attachmentsWebPictureUrlLabel')}
              </label>
              <input
                id="attachments-webpicture-url"
                type="url"
                className="b-field"
                data-testid="attachments-webpicture-url-input"
                placeholder={t('attachmentsWebPictureUrlPlaceholder')}
                value={webPicUrl}
                onChange={(e) => setWebPicUrl(e.target.value)}
              />
            </div>
            <div className="attachments-tool-form__row">
              <div className="attachments-tool-form__field">
                <label
                  className="attachments-tool-form__label"
                  htmlFor="attachments-webpicture-name"
                >
                  {t('attachmentsWebPictureNameLabel')}
                </label>
                <input
                  id="attachments-webpicture-name"
                  type="text"
                  className="b-field"
                  value={webPicName}
                  onChange={(e) => setWebPicName(e.target.value)}
                />
              </div>
              <div className="attachments-tool-form__field">
                <label
                  className="attachments-tool-form__label"
                  htmlFor="attachments-webpicture-page"
                >
                  {t('attachmentsWebPictureInsertLabel')}
                </label>
                <input
                  id="attachments-webpicture-page"
                  type="text"
                  className="b-field"
                  list="attachments-vault-pages-list"
                  placeholder={t('mediaTranscriptPagePlaceholder')}
                  value={webPicPageId}
                  onChange={(e) => setWebPicPageId(e.target.value)}
                />
              </div>
            </div>
            <div className="attachments-tool-form__actions">
              <Button
                type="submit"
                variant="primary"
                size="sm"
                data-testid="attachments-webpicture-submit"
                disabled={webPicBusy || !webPicUrl.trim()}
                icon={<BrulionIcon name="download" size={14} />}
              >
                {t('attachmentsWebPictureSubmitBtn')}
              </Button>
            </div>
          </form>
          {webPicResult ? (
            <div
              className={`attachments-tool-feedback ${webPicResult.ok ? '' : 'attachments-tool-feedback--error'}`.trim()}
              data-testid="attachments-webpicture-feedback"
            >
              <span>{webPicResult.message}</span>
              {webPicResult.embed ? (
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<BrulionIcon name="copy" size={13} />}
                  onClick={() => void copyTextSafe(webPicResult.embed ?? '')}
                >
                  {t('mediaCopySnippetBtn')}
                </Button>
              ) : null}
            </div>
          ) : null}
        </section>
      ) : null}

      {activeTool === 'docscan' ? (
        <section className="attachments-tool-panel" data-testid="attachments-docscan-panel">
          <div className="attachments-tool-panel__head">
            <h2 className="attachments-tool-panel__title">{t('attachmentsDocScanTitle')}</h2>
            <Button
              variant="icon"
              aria-label={t('close')}
              icon={<BrulionIcon name="x" size={15} />}
              onClick={() => setActiveTool('none')}
            />
          </div>
          {!isNative ? (
            <p className="attachments-tool-notice">{t('attachmentsNativeOnlyNotice')}</p>
          ) : null}
          <form className="attachments-tool-form" onSubmit={(e) => void handleDocScanSubmit(e)}>
            <div className="attachments-tool-form__field">
              <label
                className="attachments-tool-form__label"
                htmlFor="attachments-docscan-paths"
              >
                {t('attachmentsDocScanPathsLabel')}
              </label>
              <textarea
                id="attachments-docscan-paths"
                rows={3}
                className="b-field"
                data-testid="attachments-docscan-paths-input"
                placeholder={t('attachmentsDocScanPathsPlaceholder')}
                value={scanPathsText}
                onChange={(e) => setScanPathsText(e.target.value)}
              />
            </div>
            <div className="attachments-tool-form__row">
              <div className="attachments-tool-form__field">
                <label
                  className="attachments-tool-form__label"
                  htmlFor="attachments-docscan-output"
                >
                  {t('attachmentsDocScanOutputLabel')}
                </label>
                <input
                  id="attachments-docscan-output"
                  type="text"
                  className="b-field"
                  data-testid="attachments-docscan-output-input"
                  placeholder={t('attachmentsDocScanOutputPlaceholder')}
                  value={scanOutputName}
                  onChange={(e) => setScanOutputName(e.target.value)}
                />
              </div>
              <div className="attachments-tool-form__field">
                <label
                  className="attachments-tool-form__label"
                  htmlFor="attachments-docscan-page"
                >
                  {t('attachmentsWebPictureInsertLabel')}
                </label>
                <input
                  id="attachments-docscan-page"
                  type="text"
                  className="b-field"
                  list="attachments-vault-pages-list"
                  placeholder={t('mediaTranscriptPagePlaceholder')}
                  value={scanPageId}
                  onChange={(e) => setScanPageId(e.target.value)}
                />
              </div>
            </div>
            <div className="attachments-tool-form__actions">
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="attachments-docscan-pick-btn"
                disabled={!isNative}
                icon={<BrulionIcon name="folder-open" size={14} />}
                onClick={() => void handlePickScanImages()}
              >
                {t('attachmentsDocScanPickBtn')}
              </Button>
              <Button
                type="submit"
                variant="primary"
                size="sm"
                data-testid="attachments-docscan-submit"
                disabled={scanBusy || !scanPathsText.trim()}
                icon={<BrulionIcon name="scan-text" size={14} />}
              >
                {t('attachmentsDocScanSubmitBtn')}
              </Button>
            </div>
          </form>
          {scanResult ? (
            <div
              className={`attachments-tool-feedback ${scanResult.ok ? '' : 'attachments-tool-feedback--error'}`.trim()}
              data-testid="attachments-docscan-feedback"
            >
              <span>{scanResult.message}</span>
              {scanResult.embed ? (
                <Button
                  variant="secondary"
                  size="sm"
                  icon={<BrulionIcon name="copy" size={13} />}
                  onClick={() => void copyTextSafe(scanResult.embed ?? '')}
                >
                  {t('mediaCopySnippetBtn')}
                </Button>
              ) : null}
            </div>
          ) : null}
        </section>
      ) : null}

      <datalist id="attachments-vault-pages-list">
        {availablePages.map((page) => (
          <option key={page.id} value={page.id}>
            {page.title}
          </option>
        ))}
      </datalist>

      <div className="attachments-kpi-strip" data-testid="attachments-kpi-strip">
        <div className="attachments-kpi">
          <span className="attachments-kpi__label">{t('attachmentsKpiStorage')}</span>
          <span className="attachments-kpi__value voice-meta" data-testid="attachments-total-bytes">
            {formatBytes(totalBytes)}
          </span>
        </div>
        <div className="attachments-kpi">
          <span className="attachments-kpi__label">{t('attachmentsKpiFiles')}</span>
          <span className="attachments-kpi__value voice-meta" data-testid="attachments-count">
            {attachments.length}
          </span>
        </div>
        <div className="attachments-kpi">
          <span className="attachments-kpi__label">{t('attachmentsKpiPdfs')}</span>
          <span className="attachments-kpi__value voice-meta">{pdfCount}</span>
        </div>
      </div>

      <div className="attachments-toolbar">
        <div className="attachments-search-wrap">
          <BrulionIcon name="search" size={15} className="attachments-search-icon" />
          <input
            type="search"
            className="b-field b-field--page b-field--capsule attachments-search-input"
            aria-label={t('attachmentsSearchPlaceholder')}
            placeholder={t('attachmentsSearchPlaceholder')}
            value={query}
            onChange={(e) => {
              setMissingRequestedPath(null);
              void loadAttachments(activeKind, e.target.value);
            }}
          />
        </div>

        <div className="filter-strip" role="group" aria-label={t('navAttachments')}>
          {filters.map((filter) => (
            <Chip
              key={filter.id}
              kind={activeKind === filter.id ? 'accent' : 'neutral'}
              active={activeKind === filter.id}
              onClick={() => {
                setMissingRequestedPath(null);
                void loadAttachments(filter.id, query);
              }}
            >
              {filter.label}
            </Chip>
          ))}
        </div>
      </div>

      {missingRequestedPath ? (
        <div
          className="attachments-tool-feedback attachments-tool-feedback--error"
          role="alert"
          data-testid="attachments-missing-file"
        >
          {t('attachmentsFileNotFound', { path: missingRequestedPath })}
        </div>
      ) : null}

      {attachments.length === 0 ? (
        <EmptyState message={t('attachmentsEmpty')} />
      ) : (
        <div
          className={layout === 'grid' ? 'attachments-grid' : 'attachments-list'}
          data-testid="attachments-collection"
          data-layout={layout}
        >
          {attachments.map((item) => {
            const cardPreviewUrl =
              item.kind === 'image'
                ? resolveVaultAssetUrl(vaultPath, item.path, item.previewUrl)
                : undefined;
            return (
              <article
                key={item.id}
                className={`attachment-card ${layout === 'list' ? 'attachment-card--list' : ''}`.trim()}
                data-testid={`attachment-card-${item.id}`}
              >
                <button
                  type="button"
                  className="attachment-card__preview"
                  aria-label={`${t('attachmentsPreviewBtn')}: ${item.name}`}
                  onClick={() => {
                    setMissingRequestedPath(null);
                    setSelectedId(item.id);
                  }}
                >
                  {item.kind === 'image' && cardPreviewUrl ? (
                    <img
                      src={cardPreviewUrl}
                      alt={item.name}
                      className="attachment-card__img"
                    />
                  ) : (
                    <div className="attachment-card__icon-stage">
                      <span className="attachment-card__kind-icon" aria-hidden="true">
                        {iconForKind(item.kind, item.path, layout === 'list' ? 18 : 26)}
                      </span>
                      {item.kind === 'pdf' && item.pageCount ? (
                        <Badge kind="neutral">
                          {tp('attachmentsPagesCount', item.pageCount)}
                        </Badge>
                      ) : null}
                    </div>
                  )}
                </button>

                <div className="attachment-card__body">
                  <div className="attachment-card__top">
                    <button
                      type="button"
                      className="attachment-card__name"
                      onClick={() => setSelectedId(item.id)}
                    >
                      {item.name}
                    </button>
                    <span className="attachment-card__size voice-meta">
                      {formatBytes(item.sizeBytes)}
                    </span>
                  </div>

                  <div className="attachment-card__meta voice-meta">
                    <span>{item.path}</span>
                    <span>·</span>
                    <span>{item.updatedAt}</span>
                  </div>

                  {item.ocrSnippet ? (
                    <p className="attachment-card__ocr">{item.ocrSnippet}</p>
                  ) : null}

                  <div className="attachment-card__refs">
                    <span className="attachment-card__refs-label">
                      <BrulionIcon name="link" size={12} />
                      <span>{t('attachmentsReferencedIn')}:</span>
                    </span>
                    {item.referencedBy.length === 0 ? (
                      <span className="attachment-card__refs-empty">
                        {t('attachmentsNoBacklinks')}
                      </span>
                    ) : (
                      item.referencedBy.map((ref) => (
                        <button
                          key={`${item.id}-${ref.pageId}`}
                          type="button"
                          className="attachment-ref-link"
                          onClick={() => handleJumpToPage(ref.pageId)}
                        >
                          {ref.pageTitle}
                        </button>
                      ))
                    )}
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {selectedItem
        ? createPortal(
            <div
              className="attachment-drawer-backdrop"
              role="presentation"
              onMouseDown={(event) => {
                if (event.target === event.currentTarget) {
                  setSelectedId(null);
                }
              }}
            >
              <aside
                ref={drawerRef}
                tabIndex={-1}
                className={`attachment-drawer ${selectedItem.kind === 'pdf' ? 'attachment-drawer--pdf' : ''}`.trim()}
                role="dialog"
                aria-modal="true"
                aria-label={selectedItem.name}
                data-testid="attachment-preview-drawer"
              >
                <header className="modal-header">
                  <div className="modal-header__title-group">
                    <BrulionIcon name="paperclip" size={17} className="modal-header__icon" />
                    <h2 className="modal-header__title attachment-drawer__title">
                      {selectedItem.name}
                    </h2>
                  </div>
                  <Button
                    variant="icon"
                    aria-label={t('close')}
                    icon={<BrulionIcon name="x" size={16} />}
                    onClick={() => setSelectedId(null)}
                  />
                </header>

                <div className="attachment-drawer__body">
                  {selectedItem.kind === 'image' && selectedPreviewUrl ? (
                    <>
                      <div className="attachment-lightbox__frame" data-testid="attachment-image-preview">
                        <button
                          type="button"
                          className="attachment-lightbox__open"
                          data-testid="attachment-image-open"
                          aria-label={`${t('mediaImageOpen')}: ${selectedItem.name}`}
                          onClick={() => setImageViewerOpen(true)}
                        >
                          <img
                            ref={previewImgRef}
                            src={selectedPreviewUrl}
                            alt={selectedItem.name}
                            className="attachment-lightbox__img"
                          />
                        </button>
                      </div>
                      <div
                        className="attachment-image-actions"
                        data-testid="attachment-image-actions"
                        role="toolbar"
                        aria-label={selectedItem.name}
                      >
                        {selectedImageCaps.canCopy ? (
                          <Button
                            variant="secondary"
                            size="sm"
                            data-testid="attachment-image-copy"
                            disabled={imageActionBusy !== null}
                            icon={<BrulionIcon name={imageCopied ? 'check' : 'copy'} size={14} />}
                            onClick={() => void handleCopySelectedImage()}
                          >
                            {imageCopied ? t('mediaImageCopiedShort') : t('mediaImageCopy')}
                          </Button>
                        ) : null}
                        {selectedImageCaps.canShare ? (
                          <Button
                            variant="primary"
                            size="sm"
                            data-testid="attachment-image-share"
                            disabled={imageActionBusy !== null}
                            icon={<BrulionIcon name="share" size={14} />}
                            onClick={() => void handleShareSelectedImage()}
                          >
                            {t('mediaImageShare')}
                          </Button>
                        ) : null}
                        {selectedImageCaps.canSaveCopy ? (
                          <Button
                            variant="secondary"
                            size="sm"
                            data-testid="attachment-image-save"
                            disabled={imageActionBusy !== null}
                            icon={<BrulionIcon name="download" size={14} />}
                            onClick={() => void handleSaveSelectedImage()}
                          >
                            {t('mediaImageSaveCopy')}
                          </Button>
                        ) : null}
                        {selectedImageCaps.canReveal ? (
                          <Button
                            variant="ghost"
                            size="sm"
                            data-testid="attachment-image-reveal"
                            aria-label={t('mediaImageReveal')}
                            title={t('mediaImageReveal')}
                            icon={<BrulionIcon name="folder-open" size={14} />}
                            onClick={() => void handleRevealSelectedImage()}
                          >
                            {t('mediaImageReveal')}
                          </Button>
                        ) : null}
                      </div>
                    </>
                  ) : null}
                  {imageViewerOpen && selectedItem.kind === 'image' && selectedPreviewUrl ? (
                    <ImageLightbox
                      images={[
                        {
                          src: selectedPreviewUrl,
                          alt: selectedItem.name,
                          vaultPath: selectedItem.path,
                        },
                      ]}
                      initialIndex={0}
                      onClose={() => setImageViewerOpen(false)}
                    />
                  ) : null}

                  {selectedItem.kind === 'pdf' ? (
                    <div className="attachment-pdf-preview" data-testid="attachment-pdf-preview">
                      <div
                        className="pdf-preview-toolbar attachment-pdf-pager"
                        role="toolbar"
                        aria-label={t('pdfPreviewToolbarAria')}
                        data-testid="pdf-preview-toolbar"
                      >
                        <Button
                          variant={pdfPreviewVisible ? 'primary' : 'secondary'}
                          size="sm"
                          data-testid="pdf-preview-toggle"
                          aria-pressed={pdfPreviewVisible}
                          icon={<BrulionIcon name={pdfPreviewVisible ? 'eye' : 'eye-off'} size={14} />}
                          onClick={() => setPdfPreviewVisible((prev) => !prev)}
                        >
                          {pdfPreviewVisible ? t('pdfPreviewHide') : t('pdfPreviewShow')}
                        </Button>

                        <div className="pdf-preview-toolbar__pager">
                          <Button
                            variant="secondary"
                            size="sm"
                            data-testid="pdf-page-prev"
                            disabled={activePdfPage <= 1}
                            aria-label={t('attachmentsPdfPrevPage')}
                            icon={<BrulionIcon name="chevron-left" size={14} />}
                            onClick={() => setActivePdfPage((prev) => Math.max(1, prev - 1))}
                          />
                          <span
                            className="voice-meta attachment-pdf-pager__label pdf-preview-toolbar__indicator"
                            data-testid="pdf-page-indicator"
                            aria-live="polite"
                          >
                            <span data-testid="attachment-pdf-page-indicator">
                              {t('attachmentsPdfPageIndicator', {
                                current: activePdfPage,
                                total: pdfTotalPages,
                              })}
                            </span>
                          </span>
                          <Button
                            variant="secondary"
                            size="sm"
                            data-testid="pdf-page-next"
                            disabled={activePdfPage >= pdfTotalPages}
                            aria-label={t('attachmentsPdfNextPage')}
                            icon={<BrulionIcon name="chevron-right" size={14} />}
                            onClick={() =>
                              setActivePdfPage((prev) => Math.min(pdfTotalPages, prev + 1))
                            }
                          />
                        </div>

                        <div
                          className="pdf-preview-toolbar__zoom"
                          role="group"
                          aria-label={t('pdfPreviewZoomAria')}
                        >
                          <Button
                            variant="icon"
                            size="sm"
                            data-testid="pdf-zoom-out"
                            disabled={pdfZoom <= PDF_ZOOM_LEVELS[0]}
                            aria-label={t('pdfPreviewZoomOut')}
                            icon={<BrulionIcon name="zoom-out" size={14} />}
                            onClick={() => stepPdfZoom(-1)}
                          />
                          {PDF_ZOOM_LEVELS.map((level) => (
                            <button
                              key={level}
                              type="button"
                              className={`pdf-preview-zoom-chip ${pdfZoom === level ? 'pdf-preview-zoom-chip--active' : ''}`.trim()}
                              aria-pressed={pdfZoom === level}
                              data-testid={`pdf-zoom-${level}`}
                              onClick={() => setPdfZoom(level)}
                            >
                              {level}%
                            </button>
                          ))}
                          <Button
                            variant="icon"
                            size="sm"
                            data-testid="pdf-zoom-in"
                            disabled={pdfZoom >= PDF_ZOOM_LEVELS[PDF_ZOOM_LEVELS.length - 1]!}
                            aria-label={t('pdfPreviewZoomIn')}
                            icon={<BrulionIcon name="zoom-in" size={14} />}
                            onClick={() => stepPdfZoom(1)}
                          />
                        </div>

                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid="pdf-open-in-tab"
                          icon={<BrulionIcon name="file-text" size={14} />}
                          onClick={handleOpenPdfInTab}
                        >
                          {t('mediaPdfOpen')}
                        </Button>

                        {isNative ? (
                          <Button
                            variant="ghost"
                            size="sm"
                            data-testid="pdf-open-external"
                            icon={<BrulionIcon name="external-link" size={14} />}
                            onClick={handleOpenPdfExternally}
                          >
                            {t('pdfPreviewOpenExternal')}
                          </Button>
                        ) : null}
                      </div>

                      {pdfPreviewVisible ? (
                        <PdfVisualPreview
                          fileName={selectedItem.name}
                          filePath={selectedItem.path}
                          pdfSrc={selectedPdfUrl}
                          activePage={activePdfPage}
                          totalPages={pdfTotalPages}
                          zoom={pdfZoom}
                          outline={pdfInfo?.outline ?? EMPTY_PDF_OUTLINE}
                          annotations={pdfInfo?.annotations ?? EMPTY_PDF_ANNOTATIONS}
                          excerpt={selectedItem.ocrSnippet}
                          onJumpToPage={jumpToPdfPage}
                          onAnnotationPersisted={() => {
                            if (isNative && selectedItem) {
                              void pdfInspect(selectedItem.path)
                                .then((res) => setPdfInfo(res))
                                .catch(() => {});
                            }
                          }}
                        />
                      ) : null}

                      {isNative ? (
                        <section className="pdf-inspector-panel" data-testid="pdf-inspector-panel">
                          <h3 className="attachment-drawer__section-title">
                            {t('pdfInspectorHeading')}
                          </h3>
                          {pdfLoading ? (
                            <p className="attachments-tool-notice">{t('pdfInspectLoading')}</p>
                          ) : (
                            <>
                              <div>
                                <h4 className="attachments-tool-form__label">
                                  {t('pdfOutlineHeading')}
                                </h4>
                                {pdfInfo && pdfInfo.outline.length > 0 ? (
                                  <ul className="pdf-outline-list" data-testid="pdf-outline-list">
                                    {pdfInfo.outline.map((entry, idx) => (
                                      <li key={`${entry.title}-${entry.page}-${idx}`}>
                                        <button
                                          type="button"
                                          className="pdf-outline-item"
                                          style={{ paddingLeft: `${8 + Math.min(entry.level, 5) * 14}px` }}
                                          data-active={
                                            entry.page > 0 && entry.page === activePdfPage
                                              ? 'true'
                                              : undefined
                                          }
                                          onClick={() => {
                                            if (entry.page > 0) {
                                              jumpToPdfPage(entry.page);
                                            }
                                          }}
                                        >
                                          <span>{entry.title}</span>
                                          {entry.page > 0 ? (
                                            <Badge kind="neutral">
                                              {t('pdfOutlinePageLabel', { page: entry.page })}
                                            </Badge>
                                          ) : null}
                                        </button>
                                      </li>
                                    ))}
                                  </ul>
                                ) : (
                                  <p className="attachment-card__refs-empty">{t('pdfOutlineEmpty')}</p>
                                )}
                              </div>

                              <div>
                                <h4 className="attachments-tool-form__label">
                                  {t('pdfAnnotationsHeading', {
                                    count: pdfInfo?.annotations.length ?? 0,
                                  })}
                                </h4>
                                {pdfInfo && pdfInfo.annotations.length > 0 ? (
                                  <ul
                                    className="pdf-annotations-list"
                                    data-testid="pdf-annotations-list"
                                  >
                                    {pdfInfo.annotations.map((ann) => (
                                      <li
                                        key={`${ann.page}-${ann.index}`}
                                        className="pdf-annotation-card"
                                      >
                                        <div className="pdf-annotation-card__meta voice-meta">
                                          <Badge kind="accent">
                                            {t('pdfOutlinePageLabel', { page: ann.page })}
                                          </Badge>
                                          <span>{ann.kind}</span>
                                          {ann.author ? <span>· {ann.author}</span> : null}
                                          <button
                                            type="button"
                                            className="pdf-annotation-jump"
                                            data-testid={`pdf-annotation-jump-${ann.page}-${ann.index}`}
                                            aria-label={t('pdfPreviewJumpToAnnotation', { page: ann.page })}
                                            onClick={() => jumpToPdfPage(ann.page)}
                                          >
                                            <BrulionIcon name="eye" size={13} />
                                            <span>{t('pdfPreviewJumpShort')}</span>
                                          </button>
                                        </div>
                                        <p className="pdf-annotation-card__text">{ann.text}</p>
                                      </li>
                                    ))}
                                  </ul>
                                ) : (
                                  <p className="attachment-card__refs-empty">
                                    {t('pdfAnnotationsEmpty')}
                                  </p>
                                )}
                              </div>

                              <form
                                className="attachments-tool-form"
                                data-testid="pdf-add-annotation-form"
                                onSubmit={(e) => void handleAddPdfAnnotation(e)}
                              >
                                <h4 className="attachments-tool-form__label">
                                  {t('pdfAddAnnotationHeading')}
                                </h4>
                                {annDraftRestored && annText.trim().length > 0 ? (
                                  <div
                                    className="capture__draft-bar"
                                    data-testid="pdf-ann-draft-restored"
                                  >
                                    <span>{t('captureDraftRestored')}</span>
                                    <Button
                                      type="button"
                                      variant="ghost"
                                      size="sm"
                                      data-testid="pdf-ann-draft-clear"
                                      onClick={() => {
                                        setAnnAuthor('');
                                        setAnnText('');
                                        setAnnDraftRestored(false);
                                        clearPdfAttachmentAnnotationDraft(
                                          vaultPath,
                                          selectedItem.path,
                                        );
                                      }}
                                    >
                                      {t('captureDraftClear')}
                                    </Button>
                                  </div>
                                ) : null}
                                <div className="attachments-tool-form__row">
                                  <div className="attachments-tool-form__field">
                                    <label
                                      className="attachments-tool-form__label"
                                      htmlFor="pdf-ann-page"
                                    >
                                      {t('pdfAnnotationPageLabel')}
                                    </label>
                                    <input
                                      id="pdf-ann-page"
                                      type="number"
                                      min={1}
                                      max={selectedItem.pageCount ?? 9999}
                                      className="b-field"
                                      value={activePdfPage}
                                      onChange={(e) =>
                                        setActivePdfPage(Math.max(1, Number(e.target.value) || 1))
                                      }
                                    />
                                  </div>
                                  <div className="attachments-tool-form__field">
                                    <label
                                      className="attachments-tool-form__label"
                                      htmlFor="pdf-ann-author"
                                    >
                                      {t('pdfAnnotationAuthorLabel')}
                                    </label>
                                    <input
                                      id="pdf-ann-author"
                                      type="text"
                                      className="b-field"
                                      placeholder={t('pdfAnnotationAuthorPlaceholder')}
                                      value={annAuthor}
                                      onChange={(e) => {
                                        const nextAuthor = e.target.value;
                                        setAnnAuthor(nextAuthor);
                                        setPdfAttachmentAnnotationDraft(
                                          vaultPath,
                                          selectedItem.path,
                                          { author: nextAuthor, text: annText },
                                        );
                                      }}
                                    />
                                  </div>
                                </div>
                                <div className="attachments-tool-form__field">
                                  <label
                                    className="attachments-tool-form__label"
                                    htmlFor="pdf-ann-text"
                                  >
                                    {t('pdfAnnotationTextLabel')}
                                  </label>
                                  <textarea
                                    id="pdf-ann-text"
                                    rows={2}
                                    className="b-field"
                                    data-testid="pdf-ann-text-input"
                                    placeholder={t('pdfAnnotationTextPlaceholder')}
                                    value={annText}
                                    onChange={(e) => {
                                      const nextText = e.target.value;
                                      setAnnText(nextText);
                                      setPdfAttachmentAnnotationDraft(
                                        vaultPath,
                                        selectedItem.path,
                                        { author: annAuthor, text: nextText },
                                      );
                                    }}
                                  />
                                </div>
                                <div className="attachments-tool-form__actions">
                                  <Button
                                    type="submit"
                                    variant="primary"
                                    size="sm"
                                    data-testid="pdf-ann-submit-btn"
                                    disabled={annBusy || !annText.trim()}
                                    icon={<BrulionIcon name="message-square" size={14} />}
                                  >
                                    {t('pdfAnnotationSubmitBtn')}
                                  </Button>
                                </div>
                                {annFeedback ? (
                                  <div
                                    className={`attachments-tool-feedback ${annFeedback.ok ? '' : 'attachments-tool-feedback--error'}`.trim()}
                                    data-testid="pdf-ann-feedback"
                                  >
                                    <span>{annFeedback.message}</span>
                                  </div>
                                ) : null}
                              </form>
                            </>
                          )}
                        </section>
                      ) : null}
                    </div>
                  ) : null}

                  {selectedIsMedia ? (
                    <section className="media-player-panel" data-testid="media-player-panel">
                      <h3 className="attachment-drawer__section-title">{t('mediaPlayerHeading')}</h3>
                      {!canPlayMedia ? (
                        <span className="rich-error-inline" role="alert" data-testid="media-player-error">
                          {t('mediaNpError')}
                        </span>
                      ) : selectedIsVideo ? (
                        // oxlint-disable-next-line jsx-a11y/media-has-caption -- the notebook has no caption track for the user's own recording; a caption feature would have to be built first, an empty track would only silence the rule
                        <video
                          ref={(el) => {
                            mediaRef.current = el;
                          }}
                          className="media-player-element"
                          controls
                          src={selectedMediaUrl}
                          data-testid="media-video-player"
                        />
                      ) : (
                        // oxlint-disable-next-line jsx-a11y/media-has-caption -- the notebook has no caption track for the user's own recording; a caption feature would have to be built first, an empty track would only silence the rule
                        <audio
                          ref={(el) => {
                            mediaRef.current = el;
                          }}
                          className="media-player-element"
                          controls
                          src={selectedMediaUrl}
                          data-testid="media-audio-player"
                        />
                      )}

                      <div className="media-fragment-bar">
                        <Button
                          type="button"
                          variant="secondary"
                          size="sm"
                          data-testid="media-play-global-btn"
                          onClick={() => handleOpenInGlobalPlayer(false)}
                        >
                          {t('mediaNpRegion')}
                        </Button>
                        {selectedIsVideo ? (
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            data-testid="media-open-fullscreen-btn"
                            onClick={() => handleOpenInGlobalPlayer(true)}
                          >
                            {t('mediaNpFullscreen')}
                          </Button>
                        ) : null}
                      </div>

                      <div className="media-fragment-bar">
                        <input
                          type="text"
                          className="b-field"
                          aria-label={t('mediaFragmentLabel')}
                          placeholder={t('mediaFragmentPlaceholder')}
                          data-testid="media-fragment-input"
                          value={mediaFragment}
                          onChange={(e) => void handleInspectFragmentChange(e.target.value)}
                          style={{ flex: 1, minWidth: 160 }}
                        />
                        <Button
                          variant="secondary"
                          size="sm"
                          data-testid="media-capture-time-btn"
                          icon={<BrulionIcon name="clock" size={14} />}
                          onClick={() => void handleCaptureMediaTimestamp()}
                        >
                          {t('mediaCaptureTimeBtn')}
                        </Button>
                      </div>

                      <div className="media-snippet-box">
                        <span data-testid="media-markdown-snippet">{effectiveMediaSnippet}</span>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                          {mediaInfo?.formattedTime ? (
                            <span data-testid="media-formatted-time">
                              <Badge kind="accent">{mediaInfo.formattedTime}</Badge>
                            </span>
                          ) : null}
                          <Button
                            variant="secondary"
                            size="sm"
                            data-testid="media-copy-snippet-btn"
                            icon={<BrulionIcon name="copy" size={13} />}
                            onClick={() => void handleCopyMediaSnippet()}
                          >
                            {t('mediaCopySnippetBtn')}
                          </Button>
                        </div>
                      </div>

                      {mediaCopiedNote ? (
                        <div className="attachments-tool-feedback" data-testid="media-copied-feedback">
                          <span>{mediaCopiedNote}</span>
                        </div>
                      ) : null}

                      {mediaInfo?.existingTranscript ? (
                        <div className="attachment-drawer__ocr-box voice-reading" data-testid="media-existing-transcript">
                          {mediaInfo.existingTranscript}
                        </div>
                      ) : null}

                      <section
                        className="att-transcribe"
                        data-testid="media-transcribe"
                        data-state={whisperState}
                      >
                        {whisperState === 'idle' ? (
                          confirmRetranscribe ? (
                            <InlineConfirm
                              prompt={t('attachTranscribeReplaceConfirm')}
                              confirmLabel={t('attachTranscribeAgain')}
                              onConfirm={() => void handleWhisperTranscribe()}
                              onCancel={() => setConfirmRetranscribe(false)}
                            />
                          ) : (
                            <div className="att-transcribe__row">
                              <select
                                className="b-field"
                                aria-label={t('attachTranscribeLang')}
                                data-testid="media-transcribe-lang"
                                value={whisperLang}
                                onChange={(e) => setWhisperLang(e.target.value)}
                              >
                                <option value="auto">{t('mediaSetWhisperLangAuto')}</option>
                                <option value="pl">PL</option>
                                <option value="en">EN</option>
                                <option value="de">DE</option>
                              </select>
                              <Button
                                type="button"
                                variant="primary"
                                size="sm"
                                data-testid="media-transcribe-btn"
                                onClick={() => {
                                  if (mediaInfo?.existingTranscript) {
                                    setConfirmRetranscribe(true);
                                  } else {
                                    void handleWhisperTranscribe();
                                  }
                                }}
                              >
                                {mediaInfo?.existingTranscript
                                  ? t('attachTranscribeAgain')
                                  : t('attachTranscribe')}
                              </Button>
                            </div>
                          )
                        ) : null}

                        {whisperState === 'needs-model' ? (
                          <div className="att-transcribe__row">
                            <span className="sp-hint">{t('attachTranscribeNeedsModel')}</span>
                            <Button
                              type="button"
                              variant="secondary"
                              size="sm"
                              data-testid="media-transcribe-open-settings"
                              onClick={() => {
                                setSelectedId(null);
                                void openSettingsSection('media');
                              }}
                            >
                              {t('attachTranscribeOpenSettings')}
                            </Button>
                          </div>
                        ) : null}

                        {whisperState === 'running' ? (
                          <>
                            <div
                              className="sp-progress"
                              role="progressbar"
                              aria-valuemin={0}
                              aria-valuemax={100}
                              aria-valuenow={whisperPercent}
                              data-testid="media-transcribe-progress"
                            >
                              <div
                                className="sp-progress__bar"
                                style={{ width: `${whisperPercent}%` }}
                              />
                            </div>
                            <div className="att-transcribe__meta">
                              <span>
                                {t('attachTranscribeProgress', { percent: whisperPercent })}
                              </span>
                              <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                data-testid="media-transcribe-cancel"
                                onClick={() => setWhisperState('idle')}
                              >
                                {t('attachTranscribeCancel')}
                              </Button>
                            </div>
                          </>
                        ) : null}

                        {whisperState === 'done' ? (
                          <div className="att-transcribe__done" role="status">
                            <span>{t('attachTranscribeDone')}</span>
                            <Button
                              type="button"
                              variant="ghost"
                              size="sm"
                              data-testid="media-transcribe-again"
                              onClick={() => setWhisperState('idle')}
                            >
                              {t('attachTranscribeAgain')}
                            </Button>
                          </div>
                        ) : null}

                        {whisperState === 'failed' ? (
                          <div
                            className="sp-inline-error"
                            role="alert"
                            data-testid="media-transcribe-error"
                          >
                            <span>
                              {t('attachTranscribeFailed', { error: whisperError ?? '' })}
                            </span>
                            <Button
                              type="button"
                              variant="ghost"
                              size="sm"
                              onClick={() => void handleWhisperTranscribe()}
                            >
                              {t('commonRetry')}
                            </Button>
                          </div>
                        ) : null}

                        <details
                          className="att-transcribe__manual"
                          open={whisperState === 'needs-model' || !isNative}
                          data-testid="media-transcript-manual"
                        >
                          <summary>{t('attachTranscribeManual')}</summary>
                          <form
                            className="attachments-tool-form"
                            data-testid="media-transcript-form"
                            onSubmit={(e) => void handleSaveTranscript(e)}
                          >
                            <h4 className="attachments-tool-form__label">
                              {t('mediaSaveTranscriptHeading')}
                            </h4>
                            <div className="attachments-tool-form__field">
                              <label
                                className="attachments-tool-form__label"
                                htmlFor="media-transcript-page"
                              >
                                {t('mediaTranscriptPageLabel')}
                              </label>
                              <input
                                id="media-transcript-page"
                                type="text"
                                className="b-field"
                                list="attachments-vault-pages-list"
                                data-testid="media-transcript-page-input"
                                placeholder={t('mediaTranscriptPagePlaceholder')}
                                value={transcriptPageId}
                                onChange={(e) => setTranscriptPageId(e.target.value)}
                              />
                            </div>
                            <div className="attachments-tool-form__field">
                              <label
                                className="attachments-tool-form__label"
                                htmlFor="media-transcript-text"
                              >
                                {t('mediaTranscriptTextLabel')}
                              </label>
                              <textarea
                                id="media-transcript-text"
                                rows={3}
                                className="b-field"
                                data-testid="media-transcript-text-input"
                                placeholder={t('mediaTranscriptTextPlaceholder')}
                                value={transcriptBody}
                                onChange={(e) => setTranscriptBody(e.target.value)}
                              />
                            </div>
                            <div className="attachments-tool-form__actions">
                              <Button
                                type="submit"
                                variant="primary"
                                size="sm"
                                data-testid="media-transcript-submit-btn"
                                disabled={
                                  transcriptBusy || !transcriptBody.trim() || !transcriptPageId.trim()
                                }
                              >
                                {t('mediaTranscriptSaveBtn')}
                              </Button>
                            </div>
                            {transcriptFeedback ? (
                              <div
                                className={`attachments-tool-feedback ${transcriptFeedback.ok ? '' : 'attachments-tool-feedback--error'}`.trim()}
                                data-testid="media-transcript-feedback"
                              >
                                <span>{transcriptFeedback.message}</span>
                              </div>
                            ) : null}
                          </form>
                        </details>
                      </section>
                    </section>
                  ) : null}

                  {selectedItem.ocrSnippet ? (
                    <section className="attachment-drawer__section" data-testid="attachment-ocr-snippet">
                      <h3 className="attachment-drawer__section-title">
                        {selectedItem.kind === 'audio'
                          ? t('attachmentsTranscriptHeading')
                          : t('attachmentsOcrHeading')}
                      </h3>
                      <p className="attachment-drawer__ocr-box voice-reading">
                        {selectedItem.ocrSnippet}
                      </p>
                    </section>
                  ) : null}

                  <section className="attachment-drawer__section">
                    <h3 className="attachment-drawer__section-title">{t('attachmentsFileDetails')}</h3>
                    <dl className="attachment-details-list">
                      <div className="attachment-details-row">
                        <dt>{t('settingsBackupsColName')}</dt>
                        <dd className="voice-meta">{selectedItem.path}</dd>
                      </div>
                      <div className="attachment-details-row">
                        <dt>{t('settingsBackupsColSize')}</dt>
                        <dd className="voice-meta">{formatBytes(selectedItem.sizeBytes)}</dd>
                      </div>
                      <div className="attachment-details-row">
                        <dt>{t('settingsBackupsColDate')}</dt>
                        <dd className="voice-meta">{selectedItem.updatedAt}</dd>
                      </div>
                      {selectedItem.pageCount ? (
                        <div className="attachment-details-row">
                          <dt>{t('pages')}</dt>
                          <dd className="voice-meta">
                            {tp('attachmentsPagesCount', selectedItem.pageCount)}
                          </dd>
                        </div>
                      ) : null}
                    </dl>
                  </section>

                  <section className="attachment-drawer__section">
                    <h3 className="attachment-drawer__section-title">
                      {t('attachmentsReferencedIn')}
                    </h3>
                    {selectedItem.referencedBy.length === 0 ? (
                      <p className="attachment-card__refs-empty">{t('attachmentsNoBacklinks')}</p>
                    ) : (
                      <div className="attachment-drawer__refs">
                        {selectedItem.referencedBy.map((ref) => (
                          <Button
                            key={`drawer-${selectedItem.id}-${ref.pageId}`}
                            variant="secondary"
                            size="sm"
                            icon={<BrulionIcon name="link" size={13} />}
                            onClick={() => handleJumpToPage(ref.pageId)}
                          >
                            {ref.pageTitle}
                          </Button>
                        ))}
                      </div>
                    )}
                  </section>
                </div>
              </aside>
            </div>,
            document.body,
          )
        : null}
    </div>
  );
}
