import {
  AlarmClock,
  BarChart3,
  Bell,
  Calculator,
  Calendar,
  CalendarClock,
  CheckSquare,
  Code2,
  FileText,
  GitBranch,
  Heading1,
  Heading2,
  Heading3,
  Image as ImageIcon,
  MessageSquareQuote,
  Minus,
  PenTool,
  Puzzle,
  Table2,
  X,
} from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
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
import type { AutocompleteOption, AutocompleteTrigger } from './EditorAutocomplete';
import { recordQaMenu } from './qaCoverage';
import { useViewport } from './useViewport';

export interface SlashMenuProps {
  trigger: AutocompleteTrigger;
  options: AutocompleteOption[];
  selectedIndex: number;
  datePickerOpen: boolean;
  onHighlight: (index: number) => void;
  onSelect: (option: AutocompleteOption) => void;
  onOpenDatePicker: () => void;
  onCloseDatePicker: () => void;
  onInsertDateToken: (token: string) => void;
}

const DATE_PRESETS_BY_LANG: Record<string, string[]> = {
  pl: ['jutro o 9', 'za 2 dni o 14:30', 'w piątek o 18'],
  en: ['tomorrow 9am', 'next friday 6pm', 'in 2 days'],
  de: ['morgen um 9', 'nächsten freitag 18:00', 'in 2 tagen'],
};

const DATE_SHORTCUT_PRESS_KEY = 'date-shortcut';
const SLASH_MENU_MAX_HEIGHT = 360;
const SLASH_MENU_TOP_CLEARANCE = 44;
const SLASH_MENU_BOTTOM_CLEARANCE = 36;

function iconForSlashOption(option: AutocompleteOption): ReactNode {
  switch (option.action) {
    case 'todo':
      return <CheckSquare size={14} />;
    case 'heading1':
      return <Heading1 size={14} />;
    case 'heading':
      return <Heading2 size={14} />;
    case 'heading3':
      return <Heading3 size={14} />;
    case 'code':
      return <Code2 size={14} />;
    case 'calc':
      return <Calculator size={14} />;
    case 'dataview':
      return <Table2 size={14} />;
    case 'mermaid':
      return <GitBranch size={14} />;
    case 'chart':
      return <BarChart3 size={14} />;
    case 'callout':
      return <MessageSquareQuote size={14} />;
    case 'today':
      return <Calendar size={14} />;
    case 'date-picker':
      return <CalendarClock size={14} />;
    case 'image':
      return <ImageIcon size={14} />;
    case 'drawing':
      return <PenTool size={14} />;
    case 'separator':
      return <Minus size={14} />;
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
  onHighlight,
  onSelect,
  onOpenDatePicker,
  onCloseDatePicker,
  onInsertDateToken,
}: SlashMenuProps) {
  const { t } = useI18n();
  const viewport = useViewport();
  const language = useAppStore((s) => s.language);
  const parseNaturalDate = useAppStore((s) => s.parseNaturalDate);

  const [phrase, setPhrase] = useState('');
  const [parsed, setParsed] = useState<DatesParseResult | null>(null);
  const [parsing, setParsing] = useState(false);
  const [placement, setPlacement] = useState<'below' | 'above'>('below');
  const [maxHeightPx, setMaxHeightPx] = useState<number | undefined>(undefined);
  const popupRef = useRef<HTMLDivElement>(null);
  const dateInputRef = useRef<HTMLInputElement>(null);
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
  }, [viewport.usesPill, datePickerOpen, options.length]);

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
    if (!datePickerOpen) return;
    setPhrase('');
    setParsed(null);
    const raf = requestAnimationFrame(() => dateInputRef.current?.focus());
    return () => cancelAnimationFrame(raf);
  }, [datePickerOpen]);

  useEffect(() => {
    if (!datePickerOpen) return;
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
  }, [datePickerOpen, phrase, language, parseNaturalDate]);

  if (datePickerOpen) {
    const presets = DATE_PRESETS_BY_LANG[language] ?? DATE_PRESETS_BY_LANG.en!;
    return (
      <div
        ref={popupRef}
        className="editor-autocomplete slash-date-picker"
        role="dialog"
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
            onClick={onCloseDatePicker}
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
                onCloseDatePicker();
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
      ) : (
        options.map((option, index) => {
          const active = index === selectedIndex;
          return (
            <button
              key={option.id}
              type="button"
              role="option"
              aria-selected={active}
              className={`editor-autocomplete__item ${active ? 'editor-autocomplete__item--active' : ''}`.trim()}
              onMouseEnter={() => onHighlight(index)}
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
        })
      )}
    </div>
  );
}
