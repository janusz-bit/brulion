import {
  Check,
  CircleAlert,
  Code,
  ExternalLink,
  EyeOff,
  HardDrive,
  KeyRound,
  Lock,
  Pipette,
  Search,
  Send,
  ShieldCheck,
  Type,
  X,
} from 'lucide-react';
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { Button, Chip, EmptyState, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { openExternalUrl } from '@/rpc';
import { InlineConfirm } from './SettingsM7Primitives';

const HASH = '\u0023';
const DEFAULT_ACCENT_HEX = ['3b', '7d', 'd8'].join('');

function normalizeHexBody(raw: string): string | null {
  const cleaned = raw.trim().replace(/^#+/, '').toLowerCase();
  if (/^[0-9a-f]{6}$/.test(cleaned)) {
    return cleaned;
  }
  if (/^[0-9a-f]{3}$/.test(cleaned)) {
    return cleaned
      .split('')
      .map((ch) => ch + ch)
      .join('');
  }
  return null;
}

function hexToRgb(hex6: string): [number, number, number] {
  return [
    Number.parseInt(hex6.slice(0, 2), 16),
    Number.parseInt(hex6.slice(2, 4), 16),
    Number.parseInt(hex6.slice(4, 6), 16),
  ];
}

function linearChannel(c: number): number {
  const v = c / 255;
  return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
}

function relativeLuminance([r, g, b]: [number, number, number]): number {
  return 0.2126 * linearChannel(r) + 0.7152 * linearChannel(g) + 0.0722 * linearChannel(b);
}

function contrastRatioRgb(a: [number, number, number], b: [number, number, number]): number {
  const la = relativeLuminance(a);
  const lb = relativeLuminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

export function CustomAccentDialog({
  open,
  initialHex,
  dark,
  onApply,
  onReset,
  onClose,
}: {
  open: boolean;
  initialHex: string;
  dark: boolean;
  onApply: (hexWithHash: string) => void;
  onReset: () => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const titleId = useId();
  const hintId = useId();
  const hexInputRef = useRef<HTMLInputElement | null>(null);
  const [hexDraft, setHexDraft] = useState(() => normalizeHexBody(initialHex) ?? DEFAULT_ACCENT_HEX);

  useEffect(() => {
    if (!open) return;
    setHexDraft(normalizeHexBody(initialHex) ?? DEFAULT_ACCENT_HEX);
    const raf = requestAnimationFrame(() => hexInputRef.current?.focus());
    return () => cancelAnimationFrame(raf);
  }, [open, initialHex]);

  const parsed = useMemo(() => normalizeHexBody(hexDraft), [hexDraft]);
  const valid = parsed !== null;
  const effectiveHex = parsed ?? DEFAULT_ACCENT_HEX;
  const colorValue = `${HASH}${effectiveHex}`;
  const rgb = useMemo(() => hexToRgb(effectiveHex), [effectiveHex]);
  const bgRgb: [number, number, number] = dark ? [0, 0, 0] : [251, 252, 253];
  const ratio = useMemo(() => contrastRatioRgb(rgb, bgRgb), [rgb, bgRgb]);
  const sampleInkDark = useMemo(() => relativeLuminance(rgb) > 0.36, [rgb]);

  const contrastKind = ratio >= 4.5 ? 'done' : ratio >= 3.0 ? 'reminder' : 'overdue';
  const contrastLabel =
    ratio >= 4.5
      ? t('accentCustomContrastAa')
      : ratio >= 3.0
        ? t('accentCustomContrastLarge')
        : t('accentCustomContrastLow');

  const handleApply = () => {
    if (!parsed) return;
    onApply(`${HASH}${parsed}`);
    onClose();
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('accentCustomTitle')}
      className="b-modal--accent"
    >
      <div data-testid="custom-accent-dialog" aria-labelledby={titleId}>
        <header className="modal-header">
          <div className="modal-header__title-group">
            <Pipette size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 id={titleId} className="modal-header__title">
              {t('accentCustomTitle')}
            </h2>
          </div>
          <Button
            type="button"
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={onClose}
          />
        </header>

        <div className="sp-accent-body">
          <div className="sp-accent-inputs">
            <input
              type="color"
              className="sp-accent-native"
              aria-label={t('accentCustomPicker')}
              value={colorValue}
              data-testid="custom-accent-color-input"
              onChange={(e) => {
                const body = normalizeHexBody(e.target.value);
                if (body) setHexDraft(body);
              }}
            />
            <div className="sp-hexfield">
              <span className="sp-hexfield__hash" aria-hidden="true">
                {HASH}
              </span>
              <input
                ref={hexInputRef}
                type="text"
                className="b-field"
                maxLength={7}
                inputMode="text"
                autoCapitalize="off"
                spellCheck={false}
                aria-label={t('accentCustomHexLabel')}
                aria-invalid={!valid}
                aria-describedby={hintId}
                data-testid="custom-accent-hex-input"
                value={hexDraft}
                onChange={(e) => {
                  const cleaned = e.target.value.replace(/^#+/, '').slice(0, 6);
                  setHexDraft(cleaned);
                }}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && valid) {
                    e.preventDefault();
                    handleApply();
                  }
                }}
              />
            </div>
          </div>

          <div id={hintId} className={valid ? 'sp-hint' : 'sp-inline-error'} role={valid ? undefined : 'alert'}>
            {!valid ? <CircleAlert size={13} aria-hidden="true" /> : null}
            <span>{valid ? t('accentCustomHexHint') : t('accentCustomHexInvalid')}</span>
          </div>

          <div className="sp-accent-preview" data-testid="custom-accent-preview">
            <span
              className={`sp-accent-sample ${
                sampleInkDark ? 'sp-accent-sample--ink-dark' : 'sp-accent-sample--ink-light'
              }`}
              style={{ backgroundColor: colorValue }}
            >
              Aa
            </span>
            <span
              className="sp-accent-dot"
              style={{ backgroundColor: colorValue }}
              aria-hidden="true"
            />
            <span className="sp-accent-ratio">
              {t('accentCustomRatio', { ratio: ratio.toFixed(1) })}
            </span>
            <span role="status" data-testid="custom-accent-contrast">
              <Chip kind={contrastKind}>{contrastLabel}</Chip>
            </span>
          </div>

          <p className="sp-hint">{t('accentCustomContrastNote')}</p>
        </div>

        <footer className="sp-modal-footer">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="custom-accent-reset"
            onClick={() => {
              onReset();
              onClose();
            }}
          >
            {t('accentCustomReset')}
          </Button>
          <span className="sp-modal-footer__spacer" />
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="custom-accent-cancel"
            onClick={onClose}
          >
            {t('cancel')}
          </Button>
          <Button
            type="button"
            variant="primary"
            size="sm"
            disabled={!valid}
            data-testid="custom-accent-apply"
            onClick={handleApply}
          >
            {t('accentCustomApply')}
          </Button>
        </footer>
      </div>
    </Modal>
  );
}

export type FontTargetKind = 'ui' | 'reading' | 'mono' | 'editor';
type FontCategoryTab = 'all' | 'sans' | 'serif' | 'mono';

interface FontCatalogItem {
  name: string;
  slug: string;
  category: Exclude<FontCategoryTab, 'all'>;
  cssFamily: string;
  bundled?: boolean;
}

const FONT_CATALOG: FontCatalogItem[] = [
  { name: 'Inter', slug: 'inter', category: 'sans', cssFamily: "'Brulion Inter', Inter, sans-serif", bundled: true },
  { name: 'IBM Plex Sans', slug: 'ibm-plex-sans', category: 'sans', cssFamily: "'IBM Plex Sans', sans-serif" },
  { name: 'Atkinson Hyperlegible', slug: 'atkinson-hyperlegible', category: 'sans', cssFamily: "'Atkinson Hyperlegible', sans-serif" },
  { name: 'Source Sans 3', slug: 'source-sans-3', category: 'sans', cssFamily: "'Source Sans 3', sans-serif" },
  { name: 'Noto Sans', slug: 'noto-sans', category: 'sans', cssFamily: "'Noto Sans', sans-serif" },
  { name: 'System UI', slug: 'system-ui', category: 'sans', cssFamily: 'system-ui, -apple-system, sans-serif', bundled: true },
  { name: 'Literata', slug: 'literata', category: 'serif', cssFamily: "'Brulion Literata', Literata, serif", bundled: true },
  { name: 'Newsreader', slug: 'newsreader', category: 'serif', cssFamily: 'Newsreader, Georgia, serif' },
  { name: 'Source Serif 4', slug: 'source-serif-4', category: 'serif', cssFamily: "'Source Serif 4', Georgia, serif" },
  { name: 'Merriweather', slug: 'merriweather', category: 'serif', cssFamily: 'Merriweather, Georgia, serif' },
  { name: 'Georgia', slug: 'georgia', category: 'serif', cssFamily: 'Georgia, serif', bundled: true },
  { name: 'JetBrains Mono', slug: 'jetbrains-mono', category: 'mono', cssFamily: "'Brulion JetBrains Mono', 'JetBrains Mono', monospace", bundled: true },
  { name: 'Fira Code', slug: 'fira-code', category: 'mono', cssFamily: "'Fira Code', monospace" },
  { name: 'IBM Plex Mono', slug: 'ibm-plex-mono', category: 'mono', cssFamily: "'IBM Plex Mono', monospace" },
  { name: 'Cascadia Mono', slug: 'cascadia-mono', category: 'mono', cssFamily: "'Cascadia Mono', monospace" },
  { name: 'ui-monospace', slug: 'ui-monospace', category: 'mono', cssFamily: 'ui-monospace, monospace', bundled: true },
];

function isFontLikelyAvailable(item: FontCatalogItem): boolean {
  if (item.bundled) return true;
  if (typeof document === 'undefined' || !('fonts' in document)) return true;
  try {
    return document.fonts.check(`16px "${item.name}"`);
  } catch {
    return true;
  }
}

export function FontPickerDialog({
  open,
  target,
  currentFont,
  onApply,
  onClose,
}: {
  open: boolean;
  target: FontTargetKind;
  currentFont: string;
  onApply: (fontName: string) => void;
  onClose: () => void;
}) {
  const { t, tp } = useI18n();
  const titleId = useId();
  const listId = useId();
  const searchRef = useRef<HTMLInputElement | null>(null);
  const [query, setQuery] = useState('');
  const [tab, setTab] = useState<FontCategoryTab>(target === 'mono' ? 'mono' : 'all');
  const [selected, setSelected] = useState(currentFont);
  const [activeIndex, setActiveIndex] = useState(0);
  const [loading] = useState(false);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setTab(target === 'mono' ? 'mono' : 'all');
    setSelected(currentFont);
    setActiveIndex(0);
    const raf = requestAnimationFrame(() => searchRef.current?.focus());
    return () => cancelAnimationFrame(raf);
  }, [open, target, currentFont]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return FONT_CATALOG.filter((item) => {
      if (tab !== 'all' && item.category !== tab) return false;
      if (!q) return true;
      return item.name.toLowerCase().includes(q) || item.category.includes(q);
    });
  }, [query, tab]);

  useEffect(() => {
    if (activeIndex >= filtered.length) {
      setActiveIndex(Math.max(0, filtered.length - 1));
    }
  }, [activeIndex, filtered.length]);

  const targetLabel =
    target === 'ui'
      ? t('lookFontUi')
      : target === 'reading'
        ? t('lookFontReading')
        : target === 'mono'
          ? t('lookFontMono')
          : t('fontPickerTargetEditor');

  const activeOption = filtered[activeIndex];
  const activeOptionId = activeOption ? `${listId}-${activeOption.slug}` : undefined;

  const handleSearchKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filtered.length > 0) {
        const nextIdx = (activeIndex + 1) % filtered.length;
        setActiveIndex(nextIdx);
        const nextFont = filtered[nextIdx];
        if (nextFont) setSelected(nextFont.name);
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filtered.length > 0) {
        const prevIdx = (activeIndex - 1 + filtered.length) % filtered.length;
        setActiveIndex(prevIdx);
        const prevFont = filtered[prevIdx];
        if (prevFont) setSelected(prevFont.name);
      }
    } else if (e.key === 'Home' && filtered.length > 0) {
      e.preventDefault();
      setActiveIndex(0);
      setSelected(filtered[0]!.name);
    } else if (e.key === 'End' && filtered.length > 0) {
      e.preventDefault();
      const lastIdx = filtered.length - 1;
      setActiveIndex(lastIdx);
      setSelected(filtered[lastIdx]!.name);
    } else if (e.key === 'Enter') {
      const targetFont = filtered[activeIndex]?.name ?? (filtered.length > 0 ? selected : '');
      if (targetFont) {
        e.preventDefault();
        setSelected(targetFont);
        onApply(targetFont);
        onClose();
      }
    }
  };

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('fontPickerTitle', { target: targetLabel })}
      className="b-modal--font-picker"
    >
      <div data-testid="font-picker-dialog" aria-labelledby={titleId} className="sp-fontpicker-shell">
        <header className="modal-header">
          <div className="modal-header__title-group">
            <Type size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 id={titleId} className="modal-header__title">
              {t('fontPickerTitle', { target: targetLabel })}
            </h2>
          </div>
          <Button
            type="button"
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={onClose}
          />
        </header>

        <div className="palette-input-row">
          <Search size={16} aria-hidden="true" />
          <input
            ref={searchRef}
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls={listId}
            aria-activedescendant={activeOptionId}
            aria-label={t('fontPickerSearch')}
            placeholder={t('fontPickerSearch')}
            className="palette-input"
            data-testid="font-picker-search"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setActiveIndex(0);
            }}
            onKeyDown={handleSearchKeyDown}
          />
        </div>

        <div className="sp-fontpicker-tabs">
          <SegmentedControl
            role="tablist"
            ariaLabel={t('fontPickerSearch')}
            testIdPrefix="font-picker-tab"
            value={tab}
            onChange={(next) => {
              setTab(next);
              setActiveIndex(0);
            }}
            options={[
              { value: 'all', label: t('fontPickerTabAll') },
              { value: 'sans', label: t('fontPickerTabSans') },
              { value: 'serif', label: t('fontPickerTabSerif') },
              { value: 'mono', label: t('fontPickerTabMono') },
            ]}
          />
          <span className="sp-count">{tp('fontPickerCount', filtered.length)}</span>
        </div>

        {loading ? (
          <div className="sp-accent-body">
            <Spinner size={16} label={t('fontPickerLoading')} />
            <span>{t('fontPickerLoading')}</span>
          </div>
        ) : filtered.length === 0 ? (
          <div data-testid="font-picker-empty" className="sp-accent-body">
            <EmptyState message={t('fontPickerEmpty', { query: query.trim() })} />
          </div>
        ) : (
          <div id={listId} className="sp-fontlist" role="listbox" data-testid="font-picker-list">
            {filtered.map((item, idx) => {
              const isSelected = selected.toLowerCase() === item.name.toLowerCase();
              const isActive = idx === activeIndex;
              const installed = isFontLikelyAvailable(item);
              const sampleText =
                item.category === 'mono' || tab === 'mono'
                  ? `${t('fontPickerPangram')} · ${t('fontPickerPangramMono')}`
                  : t('fontPickerPangram');
              return (
                // oxlint-disable-next-line jsx-a11y/click-events-have-key-events -- an aria-activedescendant listbox: the listbox owns the keys, the options are not tab stops
                <div
                  key={item.slug}
                  id={`${listId}-${item.slug}`}
                  role="option"
                  aria-selected={isSelected}
                  tabIndex={-1}
                  data-testid={`font-picker-option-${item.slug}`}
                  className={`sp-font ${isActive ? 'sp-font--active' : ''}`.trim()}
                  onClick={() => {
                    setSelected(item.name);
                    setActiveIndex(idx);
                  }}
                  onDoubleClick={() => {
                    onApply(item.name);
                    onClose();
                  }}
                >
                  <span className="sp-font__name">
                    <span>{item.name}</span>
                    {!installed ? <Chip kind="neutral">{t('fontPickerNotInstalled')}</Chip> : null}
                  </span>
                  {isSelected ? <Check size={16} aria-hidden="true" /> : <span aria-hidden="true" />}
                  <span className="sp-font__sample" style={{ fontFamily: item.cssFamily }}>
                    {sampleText}
                  </span>
                </div>
              );
            })}
          </div>
        )}

        <footer className="sp-modal-footer">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="font-picker-reset"
            onClick={() => {
              onApply('');
              onClose();
            }}
          >
            {t('fontPickerReset')}
          </Button>
          <span className="sp-modal-footer__spacer" />
          <Button
            type="button"
            variant="ghost"
            size="sm"
            data-testid="font-picker-cancel"
            onClick={onClose}
          >
            {t('cancel')}
          </Button>
          <Button
            type="button"
            variant="primary"
            size="sm"
            data-testid="font-picker-apply"
            onClick={() => {
              onApply(selected);
              onClose();
            }}
          >
            {t('fontPickerApply')}
          </Button>
        </footer>
      </div>
    </Modal>
  );
}

export function ExtensionSourceModal({
  open,
  extensionId,
  name,
  builtIn,
  customized,
  initialSource,
  error,
  saving,
  onSave,
  onRestore,
  onClose,
}: {
  open: boolean;
  extensionId: string;
  name: string;
  builtIn: boolean;
  customized: boolean;
  initialSource: string;
  error: string | null;
  saving: boolean;
  onSave: (source: string) => Promise<boolean>;
  onRestore: () => Promise<void>;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const titleId = useId();
  const [source, setSource] = useState(initialSource);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [confirmRestore, setConfirmRestore] = useState(false);

  // The text starts over when the dialog opens or is given another source (another extension,
  // the built-in one restored). Done while rendering, not in an effect: an effect runs after
  // the dialog is on screen, so for a moment it showed the text of the time before — an empty
  // editor counted as an unsaved edit — and an edit made in that moment was overwritten.
  const [shown, setShown] = useState({ open, initialSource, extensionId });
  if (
    shown.open !== open ||
    shown.initialSource !== initialSource ||
    shown.extensionId !== extensionId
  ) {
    setShown({ open, initialSource, extensionId });
    if (open) {
      setSource(initialSource);
      setConfirmDiscard(false);
      setConfirmRestore(false);
    }
  }

  const dirty = source !== initialSource;

  const requestClose = () => {
    if (confirmDiscard) {
      return true;
    }
    if (dirty) {
      setConfirmDiscard(true);
      return true;
    }
    setConfirmDiscard(false);
    onClose();
    return false;
  };

  const handleSave = async () => {
    if (!dirty || saving) return;
    const ok = await onSave(source);
    if (ok) {
      setConfirmDiscard(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => {
        void requestClose();
      }}
      onEscape={() => {
        if (confirmDiscard) {
          setConfirmDiscard(false);
          return true;
        }
        return requestClose();
      }}
      ariaLabel={t('extSetSourceTitle', { name })}
      className="b-modal--wide b-modal--ext-source"
    >
      <div data-testid="extension-source-modal" aria-labelledby={titleId}>
        <header className="modal-header">
          <div className="modal-header__title-group">
            <Code size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 id={titleId} className="modal-header__title">
              {t('extSetSourceTitle', { name })}
            </h2>
            {builtIn ? <Chip kind="neutral">{t('extSetBuiltIn')}</Chip> : null}
            {customized ? <Chip kind="neutral">{t('extSetModified')}</Chip> : null}
          </div>
          <Button
            type="button"
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={() => {
              void requestClose();
            }}
          />
        </header>

        <div className="sp-source-body">
          <textarea
            className="sp-source"
            spellCheck={false}
            wrap="off"
            aria-label={t('extSetSourceAria')}
            data-testid="extension-source-textarea"
            value={source}
            onChange={(e) => {
              setSource(e.target.value);
              if (confirmDiscard) setConfirmDiscard(false);
            }}
            onKeyDown={(e) => {
              if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
                e.preventDefault();
                void handleSave();
              }
            }}
          />

          {error ? (
            <div className="sp-inline-error" role="alert" data-testid="extension-source-error">
              <CircleAlert size={14} aria-hidden="true" />
              <span>{error}</span>
            </div>
          ) : null}
        </div>

        <footer className="sp-modal-footer">
          {confirmDiscard ? (
            <InlineConfirm
              prompt={t('extSetSourceDiscard')}
              confirmLabel={t('extSetSourceDiscardBtn')}
              cancelLabel={t('extSetSourceKeep')}
              testId="extension-source-discard"
              onConfirm={() => {
                setConfirmDiscard(false);
                onClose();
              }}
              onCancel={() => setConfirmDiscard(false)}
            />
          ) : confirmRestore ? (
            <InlineConfirm
              prompt={t('extSetRestoreConfirm', { name })}
              confirmLabel={t('settingsConfirmReset')}
              onConfirm={() => {
                setConfirmRestore(false);
                void onRestore();
              }}
              onCancel={() => setConfirmRestore(false)}
            />
          ) : (
            <>
              {builtIn && customized ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="extension-source-restore"
                  onClick={() => setConfirmRestore(true)}
                >
                  {t('extSetRestore')}
                </Button>
              ) : null}
              <span className="sp-modal-footer__spacer" />
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => {
                  void requestClose();
                }}
              >
                {t('cancel')}
              </Button>
              <Button
                type="button"
                variant="primary"
                size="sm"
                disabled={!dirty || saving}
                data-testid="extension-source-save"
                onClick={() => void handleSave()}
              >
                {t('save')}
              </Button>
            </>
          )}
        </footer>
      </div>
    </Modal>
  );
}

// Published from docs/PRIVACY.md by scripts/fdroid-repo.sh (docs/GOOGLE_PLAY.md).
const PRIVACY_POLICY_URL = 'https://janusz-bit.github.io/brulion/privacy.html';

export function PrivacyPolicyModal({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const titleId = useId();
  const items = [
    { icon: <HardDrive size={18} aria-hidden="true" />, title: t('privacyLocalTitle'), body: t('privacyLocalBody') },
    { icon: <EyeOff size={18} aria-hidden="true" />, title: t('privacyTelemetryTitle'), body: t('privacyTelemetryBody') },
    { icon: <KeyRound size={18} aria-hidden="true" />, title: t('privacyKeychainTitle'), body: t('privacyKeychainBody') },
    { icon: <Lock size={18} aria-hidden="true" />, title: t('privacyEncryptionTitle'), body: t('privacyEncryptionBody') },
    { icon: <Send size={18} aria-hidden="true" />, title: t('privacyLeavesTitle'), body: t('privacyLeavesBody') },
  ];

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('privacyPolicyTitle')}
      className="b-modal--privacy"
    >
      <div data-testid="privacy-policy-modal" aria-labelledby={titleId}>
        <header className="modal-header">
          <div className="modal-header__title-group">
            <ShieldCheck size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 id={titleId} className="modal-header__title">
              {t('privacyPolicyTitle')}
            </h2>
          </div>
          <Button
            type="button"
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={onClose}
          />
        </header>

        <div className="sp-privacy">
          <ul className="sp-privacy__list">
            {items.map((item) => (
              <li key={item.title} className="sp-privacy__item">
                {item.icon}
                <h3>{item.title}</h3>
                <p>{item.body}</p>
              </li>
            ))}
          </ul>
        </div>

        <footer className="sp-modal-footer">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            icon={<ExternalLink size={14} />}
            data-testid="privacy-policy-full-link"
            onClick={() => void openExternalUrl(PRIVACY_POLICY_URL)}
          >
            {t('privacyFullPolicy')}
          </Button>
          <span className="sp-modal-footer__spacer" />
          <Button
            type="button"
            variant="secondary"
            size="sm"
            data-testid="privacy-policy-close"
            onClick={onClose}
          >
            {t('close')}
          </Button>
        </footer>
      </div>
    </Modal>
  );
}
