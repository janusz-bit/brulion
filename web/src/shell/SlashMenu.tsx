import {
  AlarmClock,
  AlertTriangle,
  BarChart3,
  Bell,
  BellRing,
  Braces,
  Calculator,
  Calendar,
  CalendarClock,
  CheckSquare,
  ChevronRightSquare,
  Code2,
  Database,
  Dumbbell,
  EyeOff,
  FileInput,
  FileText,
  Film,
  Flame,
  GitBranch,
  Heading1,
  Heading2,
  Heading3,
  Highlighter,
  Image as ImageIcon,
  Kanban,
  Layers,
  LayoutTemplate,
  Lightbulb,
  Link2,
  Lock,
  MessageSquareQuote,
  Minus,
  PenTool,
  Puzzle,
  Quote,
  Search,
  Sigma,
  Sparkles,
  Superscript,
  Table2,
  Tag,
  X,
  Youtube,
} from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from 'react';
import { Button } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { DatesParseResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';
import type { AutocompleteOption, AutocompleteTrigger, SlashSubPicker } from './EditorAutocomplete';
import { ContributionIcon } from './ShellContributionItems';
import { useOverlay } from './overlayStack';
import { recordQaMenu } from './qaCoverage';
import { pointerMoved } from './pointerMoved';
import { useViewport } from './useViewport';
import { buildXEmbedMarkdownSnippet } from './xEmbedFallback';
import { buildYouTubeMarkdownSnippet, formatYouTubeTimestamp } from './youtubeEmbedFallback';
import {
  buildMediaMarkdownSnippet,
  getMediaProviderDisplayName,
} from './mediaEmbedFallback';
import {
  buildSocialMarkdownSnippet,
  getSocialProviderDisplayName,
} from './socialEmbedFallback';

export interface SlashMenuProps {
  trigger: AutocompleteTrigger;
  options: AutocompleteOption[];
  selectedIndex: number;
  datePickerOpen: boolean;
  /** Active inline sub-picker (`date`, `x-embed`, `youtube-embed`, `media-embed`, `social-embed`). Takes precedence over `datePickerOpen`. */
  subPicker?: SlashSubPicker;
  onHighlight: (index: number) => void;
  onSelect: (option: AutocompleteOption) => void;
  onOpenDatePicker: () => void;
  onCloseDatePicker: () => void;
  onInsertDateToken: (token: string) => void;
  onCloseSubPicker?: () => void;
  onInsertEmbedMarkdown?: (markdown: string) => void;
}

const DATE_PRESETS_BY_LANG: Record<string, string[]> = {
  pl: ['jutro o 9', 'za 2 dni o 14:30', 'w piątek o 18'],
  en: ['tomorrow 9am', 'next friday 6pm', 'in 2 days'],
  de: ['morgen um 9', 'nächsten freitag 18:00', 'in 2 tagen'],
};

const DATE_SHORTCUT_PRESS_KEY = 'date-shortcut';
const SLASH_MENU_MAX_HEIGHT = 400;
const SLASH_MENU_TOP_CLEARANCE = 44;
const SLASH_MENU_BOTTOM_CLEARANCE = 36;

function XBrandGlyph({ size = 14 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="currentColor"
      aria-hidden="true"
    >
      <path d="M18.244 2.25h3.308l-7.227 8.26 8.502 11.24H16.17l-5.214-6.817L4.99 21.75H1.68l7.73-8.835L1.254 2.25H8.08l4.713 6.231zm-1.161 17.52h1.833L7.084 4.126H5.117z" />
    </svg>
  );
}

function iconForSlashOption(option: AutocompleteOption): ReactNode {
  if (option.contribution) return <ContributionIcon name={option.contribution.icon} size={14} />;
  switch (option.action) {
    case 'todo':
      return <CheckSquare size={14} />;
    case 'heading1':
      return <Heading1 size={14} />;
    case 'heading':
      return <Heading2 size={14} />;
    case 'heading3':
      return <Heading3 size={14} />;
    case 'callout':
      return <MessageSquareQuote size={14} />;
    case 'callout-tip':
      return <Lightbulb size={14} />;
    case 'callout-warning':
      return <AlertTriangle size={14} />;
    case 'callout-fold':
      return <ChevronRightSquare size={14} />;
    case 'quote':
      return <Quote size={14} />;
    case 'separator':
      return <Minus size={14} />;
    case 'x-embed':
      return <XBrandGlyph size={13} />;
    case 'youtube-embed':
      return <Youtube size={14} />;
    case 'social-embed':
      return <Link2 size={14} />;
    case 'image':
      return <ImageIcon size={14} />;
    case 'drawing':
      return <PenTool size={14} />;
    case 'embed-note':
      return <FileInput size={14} />;
    case 'block-ref':
      return <Link2 size={14} />;
    case 'table':
      return <Table2 size={14} />;
    case 'calc':
    case 'inline-calc':
      return <Calculator size={14} />;
    case 'query':
      return <Search size={14} />;
    case 'board':
      return <Kanban size={14} />;
    case 'dataview':
      return <Table2 size={14} />;
    case 'base':
      return <Database size={14} />;
    case 'mermaid':
      return <GitBranch size={14} />;
    case 'chart':
      return <BarChart3 size={14} />;
    case 'math':
      return <Sigma size={14} />;
    case 'code':
      return <Code2 size={14} />;
    case 'date-picker':
      return <CalendarClock size={14} />;
    case 'today':
    case 'due-date':
      return <Calendar size={14} />;
    case 'reminder':
      return <AlarmClock size={14} />;
    case 'alarm':
      return <BellRing size={14} />;
    case 'habit':
      return <Flame size={14} />;
    case 'workout':
      return <Dumbbell size={14} />;
    case 'ai-writing':
      return <Sparkles size={14} />;
    case 'flashcard':
    case 'cloze':
      return <Layers size={14} />;
    case 'highlight':
      return <Highlighter size={14} />;
    case 'footnote':
      return <Superscript size={14} />;
    case 'comment':
      return <EyeOff size={14} />;
    case 'property':
      return <Tag size={14} />;
    case 'macro':
      return <Braces size={14} />;
    case 'encrypt-inline':
      return <Lock size={14} />;
    case 'template':
      return <LayoutTemplate size={14} />;
    case 'extension':
      return <Puzzle size={14} />;
    default:
      return <FileText size={14} />;
  }
}

/**
 * Lets a menu button act on mouse-down (so the block editor keeps its focus and caret) and still
 * answer a bare `click` — keyboard Enter/Space, assistive technology, `element.click()` — while
 * one pointer press (mousedown → mouseup → click) runs the action only once.
 */
function usePressOrClick() {
  const pressedKeyRef = useRef<string | null>(null);

  useEffect(() => {
    let timer: number | undefined;
    // A press released elsewhere gets no click of its own: forget it after the mouseup, so it
    // cannot swallow a later click. The click of the same press is dispatched right after its
    // mouseup, before any timer runs.
    const forgetPress = () => {
      const pressed = pressedKeyRef.current;
      if (pressed === null) return;
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        if (pressedKeyRef.current === pressed) pressedKeyRef.current = null;
      }, 0);
    };
    window.addEventListener('mouseup', forgetPress);
    return () => {
      window.removeEventListener('mouseup', forgetPress);
      window.clearTimeout(timer);
    };
  }, []);

  return (key: string, activate: () => void) => ({
    onMouseDown: (e: ReactMouseEvent<HTMLButtonElement>) => {
      e.preventDefault();
      pressedKeyRef.current = key;
      activate();
    },
    onClick: () => {
      if (pressedKeyRef.current === key) {
        pressedKeyRef.current = null;
        return;
      }
      activate();
    },
  });
}

export function SlashMenu({
  trigger,
  options,
  selectedIndex,
  datePickerOpen,
  subPicker,
  onHighlight,
  onSelect,
  onOpenDatePicker,
  onCloseDatePicker,
  onInsertDateToken,
  onCloseSubPicker,
  onInsertEmbedMarkdown,
}: SlashMenuProps) {
  const { t } = useI18n();
  const viewport = useViewport();
  const language = useAppStore((s) => s.language);
  const parseNaturalDate = useAppStore((s) => s.parseNaturalDate);

  const activeSubPicker: SlashSubPicker =
    subPicker !== undefined ? subPicker : datePickerOpen ? 'date' : null;
  const closeActiveSubPicker = onCloseSubPicker ?? onCloseDatePicker;
  const insertEmbed = onInsertEmbedMarkdown ?? onInsertDateToken;

  useAndroidBackHandler(activeSubPicker !== null, BACK_PRIORITY.POPOVER, () => {
    closeActiveSubPicker();
    return true;
  });

  useOverlay(activeSubPicker !== null, {
    blocking: false,
    onEscape: () => {
      closeActiveSubPicker();
      return true;
    },
  });

  // Date picker state
  const [phrase, setPhrase] = useState('');
  const [parsed, setParsed] = useState<DatesParseResult | null>(null);
  const [parsing, setParsing] = useState(false);

  // X & YouTube embed picker state
  const [embedInput, setEmbedInput] = useState('');
  const [embedCaption, setEmbedCaption] = useState('');

  const [placement, setPlacement] = useState<'below' | 'above'>('below');
  const [maxHeightPx, setMaxHeightPx] = useState<number | undefined>(undefined);
  const popupRef = useRef<HTMLDivElement>(null);
  const dateInputRef = useRef<HTMLInputElement>(null);
  const embedInputRef = useRef<HTMLTextAreaElement>(null);
  const pressOrClick = usePressOrClick();

  useLayoutEffect(() => {
    if (viewport.usesPill || typeof window === 'undefined') {
      setPlacement('below');
      setMaxHeightPx(undefined);
      return;
    }
    const updatePosition = () => {
      const popup = popupRef.current;
      const anchor = popup?.parentElement;
      if (!popup || !anchor) return;
      const anchorRect = anchor.getBoundingClientRect();
      // In unmocked jsdom, zero rects mean layout is absent; keep default placement.
      if (anchorRect.top === 0 && anchorRect.bottom === 0 && anchorRect.height === 0) {
        setPlacement('below');
        setMaxHeightPx(undefined);
        return;
      }
      const vh = window.innerHeight || 800;
      const spaceBelow = vh - anchorRect.bottom - SLASH_MENU_BOTTOM_CLEARANCE;
      const spaceAbove = anchorRect.top - SLASH_MENU_TOP_CLEARANCE;
      const naturalHeight = Math.min(
        SLASH_MENU_MAX_HEIGHT,
        Math.max(popup.scrollHeight || 0, popup.offsetHeight || 0) || 320,
      );
      if (spaceBelow < naturalHeight && spaceAbove > spaceBelow) {
        setPlacement('above');
        setMaxHeightPx(Math.max(140, Math.min(SLASH_MENU_MAX_HEIGHT, Math.floor(spaceAbove))));
      } else if (spaceBelow < naturalHeight) {
        setPlacement('below');
        setMaxHeightPx(Math.max(140, Math.min(SLASH_MENU_MAX_HEIGHT, Math.floor(spaceBelow))));
      } else {
        setPlacement('below');
        setMaxHeightPx(undefined);
      }
    };
    updatePosition();
    window.addEventListener('resize', updatePosition);
    window.addEventListener('scroll', updatePosition, true);
    return () => {
      window.removeEventListener('resize', updatePosition);
      window.removeEventListener('scroll', updatePosition, true);
    };
  }, [viewport.usesPill, activeSubPicker, options.length]);

  const popupStyle: CSSProperties | undefined = viewport.usesPill
    ? undefined
    : placement === 'above'
      ? {
          top: 'auto',
          bottom: 'calc(100% + 6px)',
          ...(maxHeightPx !== undefined ? { maxHeight: `${maxHeightPx}px` } : {}),
        }
      : maxHeightPx !== undefined
        ? { maxHeight: `${maxHeightPx}px` }
        : undefined;

  useEffect(() => {
    recordQaMenu('slash-command-menu');
  }, []);

  useEffect(() => {
    if (activeSubPicker !== 'date') return;
    setPhrase('');
    setParsed(null);
    const raf = requestAnimationFrame(() => dateInputRef.current?.focus());
    return () => cancelAnimationFrame(raf);
  }, [activeSubPicker]);

  useEffect(() => {
    if (
      activeSubPicker !== 'x-embed' &&
      activeSubPicker !== 'youtube-embed' &&
      activeSubPicker !== 'media-embed' &&
      activeSubPicker !== 'social-embed'
    )
      return;
    setEmbedInput('');
    setEmbedCaption('');
    const raf = requestAnimationFrame(() => embedInputRef.current?.focus());
    return () => cancelAnimationFrame(raf);
  }, [activeSubPicker]);

  useEffect(() => {
    if (activeSubPicker !== 'date') return;
    const trimmed = phrase.trim();
    if (!trimmed) {
      setParsed(null);
      setParsing(false);
      return;
    }
    let cancelled = false;
    setParsing(true);
    void parseNaturalDate(trimmed, language).then((res) => {
      if (cancelled) return;
      setParsed(res);
      setParsing(false);
    });
    return () => {
      cancelled = true;
    };
  }, [activeSubPicker, phrase, language, parseNaturalDate]);

  // Keep keyboard-highlighted item scrolled into view in the expanded slash list.
  useEffect(() => {
    if (activeSubPicker !== null) return;
    const activeEl = popupRef.current?.querySelector<HTMLElement>(
      '.editor-autocomplete__item--active',
    );
    if (activeEl && typeof activeEl.scrollIntoView === 'function') {
      activeEl.scrollIntoView({ block: 'nearest' });
    }
  }, [selectedIndex, activeSubPicker, options.length]);

  const xPreview = useMemo(() => {
    if (activeSubPicker !== 'x-embed') return null;
    return buildXEmbedMarkdownSnippet(embedInput, embedCaption);
  }, [activeSubPicker, embedInput, embedCaption]);

  const youtubePreview = useMemo(() => {
    if (activeSubPicker !== 'youtube-embed') return null;
    return buildYouTubeMarkdownSnippet(embedInput, embedCaption);
  }, [activeSubPicker, embedInput, embedCaption]);

  const mediaPreview = useMemo(() => {
    if (activeSubPicker !== 'media-embed') return null;
    return buildMediaMarkdownSnippet(embedInput, embedCaption);
  }, [activeSubPicker, embedInput, embedCaption]);

  const socialPreview = useMemo(() => {
    if (activeSubPicker !== 'social-embed') return null;
    return buildSocialMarkdownSnippet(embedInput, embedCaption);
  }, [activeSubPicker, embedInput, embedCaption]);

  // ── 1. Natural-language Date Picker ─────────────────────────────────────────
  if (activeSubPicker === 'date') {
    const presets = DATE_PRESETS_BY_LANG[language] ?? DATE_PRESETS_BY_LANG.en!;
    return (
      <div
        ref={popupRef}
        className="editor-autocomplete slash-date-picker"
        role="region"
        aria-label={t('slashDatePickerTitle')}
        data-testid="slash-date-picker"
        data-placement={placement}
        style={popupStyle}
      >
        <div className="slash-date-picker__head">
          <span className="slash-date-picker__title">
            <CalendarClock size={14} aria-hidden="true" />
            <span>{t('slashDatePickerTitle')}</span>
          </span>
          <button
            type="button"
            className="slash-date-picker__close"
            aria-label={t('close')}
            onClick={closeActiveSubPicker}
          >
            <X size={13} />
          </button>
        </div>

        <div className="slash-date-picker__body">
          <input
            ref={dateInputRef}
            type="text"
            className="b-field slash-date-picker__input"
            data-testid="slash-date-input"
            aria-label={t('slashDateInputAria')}
            placeholder={t('slashDatePlaceholder')}
            value={phrase}
            onChange={(e) => setPhrase(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeActiveSubPicker();
              } else if (e.key === 'Enter' && parsed?.matched) {
                e.preventDefault();
                e.stopPropagation();
                const token = parsed.time ? parsed.reminderToken : parsed.markdownToken;
                if (token) {
                  onInsertDateToken(token);
                }
              }
            }}
          />

          <div className="slash-date-picker__presets">
            {presets.map((sample) => (
              <button
                key={sample}
                type="button"
                className="slash-date-picker__preset"
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => setPhrase(sample)}
              >
                {sample}
              </button>
            ))}
          </div>

          {phrase.trim().length > 0 ? (
            parsing ? (
              <div className="slash-date-picker__status voice-meta">{t('slashDateParsing')}</div>
            ) : parsed?.matched ? (
              <div className="slash-date-picker__result" data-testid="slash-date-preview">
                <div className="slash-date-picker__preview-meta">
                  <strong className="voice-meta">
                    {parsed.isoDate ?? parsed.label}
                    {parsed.time ? ` ${parsed.time}` : ''}
                  </strong>
                  {parsed.label ? (
                    <span className="slash-date-picker__rel">{parsed.label}</span>
                  ) : null}
                </div>
                <div className="slash-date-picker__actions">
                  {parsed.markdownToken ? (
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<Calendar size={13} />}
                      data-testid="slash-date-insert-date"
                      onClick={() => onInsertDateToken(parsed.markdownToken)}
                    >
                      {t('slashDateInsertDate')}
                    </Button>
                  ) : null}
                  {parsed.reminderToken ? (
                    <Button
                      type="button"
                      variant="primary"
                      size="sm"
                      icon={<Bell size={13} />}
                      data-testid="slash-date-insert-reminder"
                      onClick={() => onInsertDateToken(parsed.reminderToken)}
                    >
                      {t('slashDateInsertReminder')}
                    </Button>
                  ) : null}
                  {parsed.alarmToken ? (
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      icon={<AlarmClock size={13} />}
                      data-testid="slash-date-insert-alarm"
                      onClick={() => onInsertDateToken(parsed.alarmToken)}
                    >
                      {t('slashDateInsertAlarm')}
                    </Button>
                  ) : null}
                </div>
              </div>
            ) : (
              <div className="slash-date-picker__status voice-meta" data-testid="slash-date-no-match">
                {t('slashDateNoMatch')}
              </div>
            )
          ) : (
            <div className="slash-date-picker__status voice-meta">{t('slashDateHint')}</div>
          )}
        </div>
      </div>
    );
  }

  // ── 2. X (Twitter) Post Embed Picker ────────────────────────────────────────
  if (activeSubPicker === 'x-embed') {
    const trimmed = embedInput.trim();
    const isHtmlSnippet = trimmed.startsWith('<');
    const submitX = () => {
      if (!xPreview) return;
      insertEmbed(xPreview.markdown);
    };

    const previewQuoteText = xPreview?.embed.paragraphs
      ?.map((runs) =>
        runs
          .map((run) => {
            if (run.kind === 'text') return run.text;
            if (run.kind === 'link') return run.label;
            return ' ';
          })
          .join(''),
      )
      .join(' ')
      .trim();

    return (
      <div
        ref={popupRef}
        className="editor-autocomplete slash-date-picker slash-embed-picker"
        role="region"
        aria-label={t('slashXEmbedPickerTitle')}
        data-testid="slash-x-picker"
        data-placement={placement}
        style={popupStyle}
      >
        <div className="slash-date-picker__head">
          <span className="slash-date-picker__title">
            <XBrandGlyph size={13} />
            <span>{t('slashXEmbedPickerTitle')}</span>
          </span>
          <button
            type="button"
            className="slash-date-picker__close"
            aria-label={t('close')}
            onClick={closeActiveSubPicker}
          >
            <X size={13} />
          </button>
        </div>

        <div className="slash-date-picker__body">
          <textarea
            ref={embedInputRef}
            rows={3}
            className="b-field slash-embed-picker__textarea"
            data-testid="slash-x-input"
            aria-label={t('slashXEmbedInputAria')}
            placeholder={t('slashXEmbedPlaceholder')}
            value={embedInput}
            onChange={(e) => setEmbedInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeActiveSubPicker();
              } else if (
                e.key === 'Enter' &&
                xPreview &&
                (e.ctrlKey || e.metaKey || (!e.shiftKey && !embedInput.includes('\n')))
              ) {
                e.preventDefault();
                e.stopPropagation();
                submitX();
              }
            }}
          />

          {!isHtmlSnippet ? (
            <input
              type="text"
              className="b-field slash-embed-picker__caption"
              data-testid="slash-x-caption"
              aria-label={t('slashEmbedCaptionAria')}
              placeholder={t('slashEmbedCaptionPlaceholder')}
              value={embedCaption}
              onChange={(e) => setEmbedCaption(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  e.stopPropagation();
                  closeActiveSubPicker();
                } else if (e.key === 'Enter' && xPreview) {
                  e.preventDefault();
                  e.stopPropagation();
                  submitX();
                }
              }}
            />
          ) : null}

          {trimmed.length > 0 ? (
            xPreview ? (
              <div className="slash-date-picker__result" data-testid="slash-x-preview">
                <div className="slash-date-picker__preview-meta">
                  <strong className="voice-meta">
                    {xPreview.embed.authorHandle
                      ? `@${xPreview.embed.authorHandle}`
                      : xPreview.embed.authorName || 'X'}
                  </strong>
                  <span className="slash-date-picker__rel">
                    {xPreview.embed.sourceKind === 'html'
                      ? t('slashXEmbedBadgeOfflineHtml')
                      : `#${xPreview.embed.statusId}`}
                  </span>
                </div>
                {previewQuoteText ? (
                  <p className="slash-embed-picker__quote">{previewQuoteText}</p>
                ) : (
                  <p className="slash-embed-picker__url voice-meta">{xPreview.embed.url}</p>
                )}
                <div className="slash-date-picker__actions">
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    data-testid="slash-x-insert"
                    onClick={submitX}
                  >
                    {t('slashXEmbedInsert')}
                  </Button>
                </div>
              </div>
            ) : (
              <div className="slash-date-picker__status voice-meta" data-testid="slash-x-invalid">
                {t('slashXEmbedInvalid')}
              </div>
            )
          ) : (
            <div className="slash-date-picker__status voice-meta">{t('slashXEmbedHint')}</div>
          )}
        </div>
      </div>
    );
  }

  // ── 3. YouTube Video Embed Picker ───────────────────────────────────────────
  if (activeSubPicker === 'youtube-embed') {
    const trimmed = embedInput.trim();
    const submitYouTube = () => {
      if (!youtubePreview) return;
      insertEmbed(youtubePreview.markdown);
    };

    const startBadge =
      youtubePreview?.parsed.startSeconds !== undefined
        ? formatYouTubeTimestamp(youtubePreview.parsed.startSeconds)
        : null;

    return (
      <div
        ref={popupRef}
        className="editor-autocomplete slash-date-picker slash-embed-picker"
        role="region"
        aria-label={t('slashYouTubePickerTitle')}
        data-testid="slash-youtube-picker"
        data-placement={placement}
        style={popupStyle}
      >
        <div className="slash-date-picker__head">
          <span className="slash-date-picker__title">
            <Youtube size={14} aria-hidden="true" />
            <span>{t('slashYouTubePickerTitle')}</span>
          </span>
          <button
            type="button"
            className="slash-date-picker__close"
            aria-label={t('close')}
            onClick={closeActiveSubPicker}
          >
            <X size={13} />
          </button>
        </div>

        <div className="slash-date-picker__body">
          <textarea
            ref={embedInputRef}
            rows={2}
            className="b-field slash-embed-picker__textarea"
            data-testid="slash-youtube-input"
            aria-label={t('slashYouTubeInputAria')}
            placeholder={t('slashYouTubePlaceholder')}
            value={embedInput}
            onChange={(e) => setEmbedInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeActiveSubPicker();
              } else if (
                e.key === 'Enter' &&
                youtubePreview &&
                (e.ctrlKey || e.metaKey || (!e.shiftKey && !embedInput.includes('\n')))
              ) {
                e.preventDefault();
                e.stopPropagation();
                submitYouTube();
              }
            }}
          />

          <input
            type="text"
            className="b-field slash-embed-picker__caption"
            data-testid="slash-youtube-caption"
            aria-label={t('slashEmbedCaptionAria')}
            placeholder={t('slashEmbedCaptionPlaceholder')}
            value={embedCaption}
            onChange={(e) => setEmbedCaption(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeActiveSubPicker();
              } else if (e.key === 'Enter' && youtubePreview) {
                e.preventDefault();
                e.stopPropagation();
                submitYouTube();
              }
            }}
          />

          {trimmed.length > 0 ? (
            youtubePreview ? (
              <div className="slash-date-picker__result" data-testid="slash-youtube-preview">
                <div className="slash-date-picker__preview-meta">
                  <strong className="voice-meta">
                    {youtubePreview.parsed.isShorts ? 'YouTube Shorts' : 'YouTube'} ·{' '}
                    {youtubePreview.parsed.videoId}
                  </strong>
                  {startBadge ? (
                    <span className="slash-date-picker__rel">@ {startBadge}</span>
                  ) : null}
                </div>
                {youtubePreview.caption ? (
                  <p className="slash-embed-picker__quote">{youtubePreview.caption}</p>
                ) : (
                  <p className="slash-embed-picker__url voice-meta">
                    {youtubePreview.parsed.canonicalUrl}
                  </p>
                )}
                <div className="slash-date-picker__actions">
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    icon={<Youtube size={13} />}
                    data-testid="slash-youtube-insert"
                    onClick={submitYouTube}
                  >
                    {t('slashYouTubeInsert')}
                  </Button>
                </div>
              </div>
            ) : (
              <div
                className="slash-date-picker__status voice-meta"
                data-testid="slash-youtube-invalid"
              >
                {t('slashYouTubeInvalid')}
              </div>
            )
          ) : (
            <div className="slash-date-picker__status voice-meta">{t('slashYouTubeHint')}</div>
          )}
        </div>
      </div>
    );
  }

  // ── 3c. Media Embed Picker (Vimeo, Spotify, SoundCloud, Loom) ───────────────
  if (activeSubPicker === 'media-embed') {
    const trimmed = embedInput.trim();
    const submitMedia = () => {
      if (!mediaPreview) return;
      insertEmbed(mediaPreview.markdown);
    };
    const startBadge = mediaPreview?.parsed.startSeconds
      ? formatYouTubeTimestamp(mediaPreview.parsed.startSeconds)
      : null;
    const providerLabel = mediaPreview
      ? getMediaProviderDisplayName(mediaPreview.parsed.provider)
      : null;

    return (
      <div
        ref={popupRef}
        className="editor-autocomplete slash-date-picker slash-embed-picker"
        role="region"
        aria-label={t('slashMediaPickerTitle')}
        data-testid="slash-media-picker"
        data-placement={placement}
        style={popupStyle}
      >
        <div className="slash-date-picker__head">
          <span className="slash-date-picker__title">
            <Film size={14} aria-hidden="true" />
            <span>{t('slashMediaPickerTitle')}</span>
          </span>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="slash-date-picker__close"
            aria-label={t('close')}
            icon={<X size={13} />}
            onClick={closeActiveSubPicker}
          />
        </div>

        <div className="slash-date-picker__body">
          <textarea
            ref={embedInputRef}
            rows={2}
            className="slash-embed-picker__textarea slash-embed-picker__media-input"
            data-testid="slash-media-input"
            aria-label={t('slashMediaInputAria')}
            placeholder={t('slashMediaPlaceholder')}
            value={embedInput}
            onChange={(e) => setEmbedInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeActiveSubPicker();
              } else if (
                e.key === 'Enter' &&
                mediaPreview &&
                (e.ctrlKey || e.metaKey || (!e.shiftKey && !embedInput.includes('\n')))
              ) {
                e.preventDefault();
                e.stopPropagation();
                submitMedia();
              }
            }}
          />

          <input
            type="text"
            className="slash-embed-picker__caption slash-embed-picker__media-input"
            data-testid="slash-media-caption"
            aria-label={t('slashEmbedCaptionAria')}
            placeholder={t('slashEmbedCaptionPlaceholder')}
            value={embedCaption}
            onChange={(e) => setEmbedCaption(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeActiveSubPicker();
              } else if (e.key === 'Enter' && mediaPreview) {
                e.preventDefault();
                e.stopPropagation();
                submitMedia();
              }
            }}
          />

          {trimmed.length > 0 ? (
            mediaPreview ? (
              <div className="slash-date-picker__result" data-testid="slash-media-preview">
                <div className="slash-date-picker__preview-meta">
                  <strong className="voice-meta">
                    {providerLabel} · {mediaPreview.parsed.itemId}
                  </strong>
                  {startBadge ? (
                    <span className="slash-date-picker__rel">@ {startBadge}</span>
                  ) : null}
                </div>
                {mediaPreview.caption ? (
                  <p className="slash-embed-picker__quote">{mediaPreview.caption}</p>
                ) : (
                  <p className="slash-embed-picker__url voice-meta">
                    {mediaPreview.parsed.canonicalUrl}
                  </p>
                )}
                <div className="slash-date-picker__actions">
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    icon={<Film size={13} />}
                    data-testid="slash-media-insert"
                    onClick={submitMedia}
                  >
                    {t('slashMediaInsert')}
                  </Button>
                </div>
              </div>
            ) : (
              <div
                className="slash-date-picker__status voice-meta"
                data-testid="slash-media-invalid"
              >
                {t('slashMediaInvalid')}
              </div>
            )
          ) : (
            <div className="slash-date-picker__status voice-meta">{t('slashMediaHint')}</div>
          )}
        </div>
      </div>
    );
  }

  // ── 3d. Social & Developer Embed Picker (Bluesky, Reddit, CodePen, Figma) ──
  if (activeSubPicker === 'social-embed') {
    const trimmed = embedInput.trim();
    const submitSocial = () => {
      if (!socialPreview) return;
      insertEmbed(socialPreview.markdown);
    };
    const providerLabel = socialPreview
      ? getSocialProviderDisplayName(socialPreview.parsed.provider)
      : null;

    return (
      <div
        ref={popupRef}
        className="editor-autocomplete slash-date-picker slash-embed-picker"
        role="region"
        aria-label={t('slashSocialPickerTitle')}
        data-testid="slash-social-picker"
        data-placement={placement}
        style={popupStyle}
      >
        <div className="slash-date-picker__head">
          <span className="slash-date-picker__title">
            <Link2 size={14} aria-hidden="true" />
            <span>{t('slashSocialPickerTitle')}</span>
          </span>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="slash-date-picker__close"
            aria-label={t('close')}
            icon={<X size={13} />}
            onClick={closeActiveSubPicker}
          />
        </div>

        <div className="slash-date-picker__body">
          <textarea
            ref={embedInputRef}
            rows={2}
            className="slash-embed-picker__textarea slash-embed-picker__media-input"
            data-testid="slash-social-input"
            aria-label={t('slashSocialInputAria')}
            placeholder={t('slashSocialPlaceholder')}
            value={embedInput}
            onChange={(e) => setEmbedInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeActiveSubPicker();
              } else if (
                e.key === 'Enter' &&
                socialPreview &&
                (e.ctrlKey || e.metaKey || (!e.shiftKey && !embedInput.includes('\n')))
              ) {
                e.preventDefault();
                e.stopPropagation();
                submitSocial();
              }
            }}
          />

          <input
            type="text"
            className="slash-embed-picker__caption slash-embed-picker__media-input"
            data-testid="slash-social-caption"
            aria-label={t('slashEmbedCaptionAria')}
            placeholder={t('slashEmbedCaptionPlaceholder')}
            value={embedCaption}
            onChange={(e) => setEmbedCaption(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeActiveSubPicker();
              } else if (e.key === 'Enter' && socialPreview) {
                e.preventDefault();
                e.stopPropagation();
                submitSocial();
              }
            }}
          />

          {trimmed.length > 0 ? (
            socialPreview ? (
              <div className="slash-date-picker__result" data-testid="slash-social-preview">
                <div className="slash-date-picker__preview-meta">
                  <strong className="voice-meta">
                    {providerLabel} · {socialPreview.parsed.itemId}
                  </strong>
                </div>
                {socialPreview.caption ? (
                  <p className="slash-embed-picker__quote">{socialPreview.caption}</p>
                ) : (
                  <p className="slash-embed-picker__url voice-meta">
                    {socialPreview.parsed.canonicalUrl}
                  </p>
                )}
                <div className="slash-date-picker__actions">
                  <Button
                    type="button"
                    variant="primary"
                    size="sm"
                    icon={<Link2 size={13} />}
                    data-testid="slash-social-insert"
                    onClick={submitSocial}
                  >
                    {t('slashSocialInsert')}
                  </Button>
                </div>
              </div>
            ) : (
              <div
                className="slash-date-picker__status voice-meta"
                data-testid="slash-social-invalid"
              >
                {t('slashSocialInvalid')}
              </div>
            )
          ) : (
            <div className="slash-date-picker__status voice-meta">{t('slashSocialHint')}</div>
          )}
        </div>
      </div>
    );
  }

  // ── 4. Main Slash Menu List ─────────────────────────────────────────────────
  const showGroups = !trigger.query.trim() && options.some((opt) => Boolean(opt.group));

  const renderOption = (option: AutocompleteOption, index: number) => {
    const active = index === selectedIndex;
    return (
      <button
        key={option.id}
        id={`editor-ac-opt-${index}`}
        type="button"
        role="option"
        aria-selected={active}
        data-testid={`slash-option-${option.id}`}
        className={`editor-autocomplete__item ${active ? 'editor-autocomplete__item--active' : ''}`.trim()}
        onMouseMove={() => {
          if (pointerMoved()) onHighlight(index);
        }}
        {...pressOrClick(`option:${option.id}`, () => onSelect(option))}
      >
        <span className="editor-autocomplete__main">
          <span className="editor-autocomplete__icon">{iconForSlashOption(option)}</span>
          <span className="editor-autocomplete__text">
            <span className="editor-autocomplete__label">{option.label}</span>
            {option.description ? (
              <span className="editor-autocomplete__desc">{option.description}</span>
            ) : null}
          </span>
        </span>
        {option.badge ? (
          <span className="editor-autocomplete__badge voice-meta">{option.badge}</span>
        ) : null}
      </button>
    );
  };

  const groupedSections = (() => {
    if (!showGroups) return null;
    const sections: Array<{
      group: string | null;
      label: string;
      items: Array<{ option: AutocompleteOption; index: number }>;
    }> = [];
    options.forEach((option, index) => {
      const grp = option.group ?? null;
      const last = sections[sections.length - 1];
      if (last && last.group === grp) {
        last.items.push({ option, index });
      } else {
        sections.push({
          group: grp,
          label: option.groupLabel ?? grp ?? '',
          items: [{ option, index }],
        });
      }
    });
    return sections;
  })();

  return (
    <div
      ref={popupRef}
      className="editor-autocomplete slash-menu"
      role="listbox"
      aria-label={t('autocompleteSlashTitle')}
      data-testid="editor-autocomplete"
      data-kind={trigger.kind}
      data-placement={placement}
      style={popupStyle}
    >
      <div className="editor-autocomplete__head slash-menu__head">
        <span>{t('autocompleteSlashTitle')}</span>
        <button
          type="button"
          className="slash-menu__date-shortcut"
          data-testid="slash-menu-open-date-picker"
          {...pressOrClick(DATE_SHORTCUT_PRESS_KEY, onOpenDatePicker)}
        >
          <CalendarClock size={12} aria-hidden="true" />
          <span>{t('slashDateQuickBtn')}</span>
        </button>
      </div>
      {options.length === 0 ? (
        <div className="editor-autocomplete__empty">{t('autocompleteEmpty')}</div>
      ) : groupedSections ? (
        groupedSections.map((sec, sIdx) =>
          sec.group ? (
            <div
              key={`${sec.group}-${sIdx}`}
              className="editor-autocomplete__group-wrap"
              role="group"
              aria-label={sec.label}
            >
              <div
                className="editor-autocomplete__group"
                role="presentation"
                data-testid={`slash-group-${sec.group}`}
              >
                {sec.label}
              </div>
              {sec.items.map(({ option, index }) => renderOption(option, index))}
            </div>
          ) : (
            <div key={`ungrouped-${sIdx}`}>
              {sec.items.map(({ option, index }) => renderOption(option, index))}
            </div>
          ),
        )
      ) : (
        options.map((option, index) => renderOption(option, index))
      )}
    </div>
  );
}
