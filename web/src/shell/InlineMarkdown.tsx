import { ImageOff, Lock, Power } from 'lucide-react';
import {
  Fragment,
  memo,
  useEffect,
  useMemo,
  useState,
  type MouseEvent,
  type ReactNode,
} from 'react';
import { BrulionIcon, Button, Menu, Tooltip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { isSafeExternalUrl, isTauriRuntime, openExternalUrl, type SpellMarkDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useExtMacroValue } from './extMacroCache';
import { wikiLinkPagePart } from './fuzzy';
import { MenuEventShield, useItemContextMenu, type ItemMenuState } from './itemContextMenu';
import {
  externalLinkEntries,
  hasSidePanes,
  pageOpenEntries,
  usePageActionDeps,
  type PageActionTarget,
} from './pageActions';
import {
  getPageLookup,
  PageLookupContext,
  usePageLookupContext,
  type PageLookupIndex,
} from './pageLookup';
import { resolveNoteAssetPath } from './assetUrls';
import { LinkHoverPreview } from './LinkHoverPreview';
import { MathRenderer } from './MathRenderer';
import { dispatchBrulionDeepLinkUrl } from './useNativeAppEvents';
import {
  ImageEmbed,
  InlineTimestampPill,
  MediaEmbedTile,
  PdfEmbedTile,
  embeddedMediaKind,
  mayBeSoundOnly,
  type TranscriptLine,
} from './MediaEmbedTiles';
import {
  parseEmbedDimensions,
  resolveHighlightColor,
  type ParsedFootnoteItem,
} from './OfmBlocks';
import {
  clozeAnswersText,
  curlyCloze,
  DEFAULT_CLOZE_KINDS,
  parseClozeInner,
  type ClozeKinds,
  type ClozeParts,
} from './clozeText';
import { findMatchesInText, type FindMatchOptions } from './sourceHighlight';
import {
  MD_LINK_DEST_SRC,
  MD_LINK_LABEL_SRC,
  parseFileLinkHref,
  parseMarkdownLinkToken,
  resolveVaultFileLink,
  type ParsedFileLink,
  type VaultPageRefLike,
} from './markdownLinks';
import { isPrivateHost, parseWebPictureUrl, remoteMediaDisplayName } from './webPictures';
import { XPostEmbedCard } from './XPostEmbedCard';
import { parseXEmbedFallback } from './xEmbedFallback';
import { YouTubeEmbedCard } from './YouTubeEmbedCard';
import { parseYouTubeEmbedFallback } from './youtubeEmbedFallback';
import { MediaEmbedCard } from './MediaEmbedCard';
import { parseMediaEmbedFallback } from './mediaEmbedFallback';
import { SocialEmbedCard } from './SocialEmbedCard';
import { parseSocialEmbedFallback } from './socialEmbedFallback';

export type { ClozeKinds } from './clozeText';
export type { ParsedFileLink } from './markdownLinks';

/** A word drawn as misspelled was right-clicked; `element` draws it. */
export type SpellWordTrigger = (anchor: { x: number; y: number }, element: HTMLElement) => void;

export interface InlineMarkdownProps {
  text: string;
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  /** Optional predicate telling InlineMarkdown whether a local `file://` link can be opened directly (e.g. a Code project file). */
  canOpenFileLink?: (link: ParsedFileLink) => boolean;
  /** Optional handler invoked when a local `file://` link accepted by `canOpenFileLink` is clicked. */
  onOpenFileLink?: (link: ParsedFileLink) => void;
  onOpenImage?: (src: string, alt: string, vaultPath?: string) => void;
  onResizeImage?: (rawToken: string, width: number | null) => void;
  onClickFootnote?: (id: string) => void;
  resolveAssetUrl?: (target: string) => string | null;
  resolveAssetPath?: (target: string) => string | null;
  /** Bumped for media-bearing blocks when vault attachment state changes so memoized embeds refresh. */
  assetRevision?: number;
  footnotes?: Map<string, ParsedFootnoteItem>;
  refLinks?: Map<string, string>;
  mediaTranscript?: TranscriptLine[];
  spellMarks?: SpellMarkDto[];
  activeSpellWord?: string | null;
  onSpellWordTrigger?: SpellWordTrigger;
  findQuery?: string;
  findOptions?: FindMatchOptions;
  /** Index of the active find match local to this InlineMarkdown render, or -1 if none. */
  activeFindLocalIndex?: number;
  /**
   * Evaluated inline calculations of the page (`` `= 52 * 7` `` / `{= 52 * 7}`): a span whose
   * source token has a result shows the result instead of the raw expression.
   */
  inlineCalcs?: InlineCalcResult[];
  /**
   * `true` when the text is a line of a flashcard deck note (docs/SYNTAX.md §15: the note has a
   * flashcard tag such as `#flashcards` / `#fiszki`): only then is `question::answer` drawn as a
   * card. Elsewhere `key::value` is plain text (a property, a Rust path, …).
   */
  flashcardDeck?: boolean;
  /**
   * Which text makes a cloze in a deck note (the notebook's `clozeHighlights`, `clozeBold`,
   * `clozeCurly`; docs/SYNTAX.md §15). Without it the notebook's settings in the store are used
   * (the plugin's defaults until they are loaded). Anki's `{{c1::…}}` is a cloze whatever they say.
   */
  clozes?: ClozeKinds;
  /** Active vault path forwarded by list callers so rows avoid per-block store subscriptions. */
  vaultPath?: string;
}

/** The connection and notebook the flashcard settings were last asked of (once for each). */
let flashcardSettingsAskedOf: { client: unknown; vaultPath: string } | null = null;

/**
 * The notebook's cloze kinds: given, else the store's settings (asked for once, when
 * `flashcardDeck` says a deck note's line is drawn), else defaults.
 */
export function useClozeKinds(flashcardDeck: boolean, given?: ClozeKinds): ClozeKinds {
  const settings = useAppStore((s) => s.flashcardsSettings);
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const needed = flashcardDeck && !given && !settings && client !== null;
  useEffect(() => {
    if (!needed) return;
    const asked = flashcardSettingsAskedOf;
    if (asked && asked.client === client && asked.vaultPath === vaultPath) return;
    flashcardSettingsAskedOf = { client, vaultPath };
    void useAppStore.getState().loadFlashcardsSettings();
  }, [needed, client, vaultPath]);
  if (given) return given;
  if (!settings) return DEFAULT_CLOZE_KINDS;
  return {
    highlights: settings.clozeHighlights ?? DEFAULT_CLOZE_KINDS.highlights,
    bold: settings.clozeBold ?? DEFAULT_CLOZE_KINDS.bold,
    curly: settings.clozeCurly ?? DEFAULT_CLOZE_KINDS.curly,
  };
}

/** The property line of §15 (`Stolica:: Warszawa`, `id:: 64a1`): never a card. */
const PROPERTY_LINE_RE = /^\s*[\p{L}\p{N}_-]+::\s/u;

/** The part of `RichInlineCalc` the inline renderer needs. */
export interface InlineCalcResult {
  token: string;
  expression: string;
  result?: string;
}

interface ParsedFlashcard {
  question: string;
  answer: string;
  bidirectional: boolean;
}

const IMAGE_EXT_RE = /\.(?:png|jpe?g|gif|webp|svg|bmp|avif|ico)$/i;
const PDF_EXT_RE = /\.pdf$/i;

const BUILTIN_DIRECTIVE_HEADS = new Set(['embed', 'query', 'renderer', 'cards', 'video']);

function InlineMacroChip({ token, pagePath }: { token: string; pagePath?: string }) {
  const { t } = useI18n();
  const userMacros = useAppStore((s) => s.userMacros);
  const extensions = useAppStore((s) => s.extensions);
  const activePage = useAppStore((s) => s.activePage);
  const activePageId = useAppStore((s) => s.activePageId);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const vaultRevision = useAppStore((s) => s.vaultRevision);
  const extensionsRevision = useAppStore((s) => s.extensionsRevision);
  const expandMacro = useAppStore((s) => s.expandMacro);
  const openMacroManager = useAppStore((s) => s.openMacroManager);
  const openExtMacroDialog = useAppStore((s) => s.openExtMacroDialog);

  const inner = token.slice(2, -2).trim();
  const isExt = inner.toLowerCase().startsWith('ext:');
  const body = isExt ? inner.slice(4).trim() : '';
  const spaceIdx = isExt ? body.search(/\s/) : -1;
  const spec = isExt ? (spaceIdx >= 0 ? body.slice(0, spaceIdx) : body) : '';
  const slashIdx = spec.indexOf('/');
  const extId = slashIdx >= 0 ? spec.slice(0, slashIdx) : spec;
  const macroName = slashIdx >= 0 ? spec.slice(slashIdx + 1) : 'default';
  const ext = isExt ? extensions.find((item) => item.id === extId) : undefined;
  const effectivePagePath = pagePath ?? activePageId ?? '';
  const revision = vaultRevision * 10_000 + extensionsRevision;
  const canEvaluate = Boolean(isExt && ext && ext.enabled && ext.trusted && !locked);

  const evaluated = useExtMacroValue({
    enabled: canEvaluate,
    token,
    vaultPath,
    pagePath: effectivePagePath,
    revision,
    evaluate: () =>
      expandMacro(token, {
        ...(effectivePagePath ? { pagePath: effectivePagePath } : {}),
        ...(activePage?.title ? { pageTitle: activePage.title } : {}),
      }),
  });

  if (!inner) return <>{token}</>;

  // Extension macro: {{ext:id/name args...}}
  if (isExt) {
    if (!ext) {
      return (
        <button
          type="button"
          className="m9b-macro-chip"
          data-testid="macro-chip"
          data-state="unknown"
          data-macro={spec}
          aria-label={t('extMacroChipUnknownAria', { macro: token })}
          title={t('extMacroChipUnknownAria', { macro: token })}
          onClick={(e) => {
            e.stopPropagation();
            openExtMacroDialog({
              reason: 'unknown',
              subject: token,
              extensionId: extId,
            });
          }}
        >
          {token}
        </button>
      );
    }

    if (!ext.enabled) {
      return (
        <button
          type="button"
          className="m9b-macro-chip"
          data-testid="macro-chip"
          data-state="off"
          data-macro={spec}
          aria-label={t('extMacroChipOffAria', { macro: token })}
          title={t('extMacroChipOffAria', { macro: token })}
          onClick={(e) => {
            e.stopPropagation();
            openExtMacroDialog({
              reason: 'off',
              subject: token,
              extensionId: extId,
              extensionName: ext.name,
            });
          }}
        >
          <Power size={12} aria-hidden="true" />
          <span>{t('extMacroChipOff')}</span>
        </button>
      );
    }

    if (!ext.trusted) {
      return (
        <button
          type="button"
          className="m9b-macro-chip"
          data-testid="macro-chip"
          data-state="pending"
          data-macro={spec}
          aria-label={t('extMacroChipPendingAria', { macro: token })}
          title={t('extMacroChipPendingAria', { macro: token })}
          onClick={(e) => {
            e.stopPropagation();
            openExtMacroDialog({
              reason: 'approve',
              subject: token,
              extensionId: extId,
              extensionName: ext.name,
            });
          }}
        >
          <Lock size={12} aria-hidden="true" />
          <span>{t('extMacroChipPending')}</span>
        </button>
      );
    }

    const chipState = evaluated?.state ?? 'loading';
    if (chipState !== 'resolved') {
      let reason: 'off' | 'approve' | 'unknown' | 'error';
      let ariaLabel: string;
      let tooltipLabel: string;
      let content: ReactNode;
      if (chipState === 'off') {
        reason = 'off';
        ariaLabel = t('extMacroChipOffAria', { macro: token });
        tooltipLabel = evaluated?.error || ariaLabel;
        content = (
          <>
            <Power size={12} aria-hidden="true" />
            <span>{t('extMacroChipOff')}</span>
          </>
        );
      } else if (chipState === 'pending') {
        reason = 'approve';
        ariaLabel = t('extMacroChipPendingAria', { macro: token });
        tooltipLabel = evaluated?.error || ariaLabel;
        content = (
          <>
            <Lock size={12} aria-hidden="true" />
            <span>{t('extMacroChipPending')}</span>
          </>
        );
      } else if (chipState === 'unknown') {
        reason = 'unknown';
        ariaLabel = t('extMacroChipUnknownAria', { macro: token });
        tooltipLabel = evaluated?.error || ariaLabel;
        content = token;
      } else if (chipState === 'error') {
        reason = 'error';
        ariaLabel = t('extMacroChipErrorAria', { macro: token });
        tooltipLabel = evaluated?.error || ariaLabel;
        content = t('extMacroChipError');
      } else {
        reason = 'approve';
        ariaLabel = t('extMacroChipLoadingAria', { macro: token });
        tooltipLabel = `${ext.name} · ${macroName}`;
        content = '…';
      }
      return (
        <Tooltip label={tooltipLabel}>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="m9b-macro-chip"
            data-testid="macro-chip"
            data-state={chipState}
            data-macro={spec}
            aria-label={ariaLabel}
            onClick={(e) => {
              e.stopPropagation();
              openExtMacroDialog({
                reason,
                subject: token,
                extensionId: extId,
                extensionName: ext.name,
              });
            }}
          >
            {content}
          </Button>
        </Tooltip>
      );
    }

    return (
      <button
        type="button"
        className="m9b-macro-chip"
        data-testid="macro-chip"
        data-state="resolved"
        data-macro={spec}
        title={`${ext.name} · ${macroName}`}
        onClick={(e) => {
          e.stopPropagation();
          openExtMacroDialog({
            reason: 'approve',
            subject: token,
            extensionId: extId,
            extensionName: ext.name,
          });
        }}
      >
        {evaluated?.text || '—'}
      </button>
    );
  }

  // User macro: {{name arg1 arg2}}
  const parts = inner.split(/\s+/);
  const head = parts[0] ?? '';
  const headLower = head.toLowerCase();
  if (BUILTIN_DIRECTIVE_HEADS.has(headLower)) {
    return <>{token}</>;
  }

  const macro = userMacros.find(
    (m) => m.trigger.toLowerCase() === headLower || m.name.toLowerCase() === headLower,
  );
  if (!macro) {
    return (
      <button
        type="button"
        className="m9b-macro-chip"
        data-testid="macro-chip"
        data-state="unknown"
        data-macro={head}
        title={token}
        onClick={(e) => {
          e.stopPropagation();
          openMacroManager({ initialQuery: head });
        }}
      >
        {token}
      </button>
    );
  }

  const args = parts.slice(1);
  const now = new Date();
  // The macro's date is the local calendar day, never the UTC one (`toISOString`).
  const dateStr = localIsoDate(now);
  const timeStr = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
  let expanded = macro.body
    .replaceAll('{{date}}', dateStr)
    .replaceAll('{{time}}', timeStr)
    .replaceAll('{{title}}', activePage?.title ?? '')
    .replaceAll('{{args}}', args.join(' '));
  for (let i = 0; i < 5; i += 1) {
    expanded = expanded.replaceAll(`{{arg${i + 1}}}`, args[i] ?? '');
  }

  return (
    <button
      type="button"
      className="m9b-macro-chip"
      data-testid="macro-chip"
      data-state="resolved"
      data-macro={macro.trigger}
      aria-label={t('userMacroChipResolvedAria', { macro: token, text: expanded })}
      title={t('userMacroChipExpandedFrom', { macro: token })}
      onClick={(e) => {
        e.stopPropagation();
        openMacroManager({ initialMacroId: macro.id });
      }}
    >
      {expanded}
    </button>
  );
}

function isBrulionDeepLink(href: string): boolean {
  return /^brulion:\/\//i.test(href.trim());
}

function parseRelativeMdLink(href: string): string | null {
  const trimmed = href.trim();
  if (!trimmed) return null;
  // Block any URI scheme (javascript:, data:, vbscript:, file:, http:, etc.)
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed)) return null;
  if (trimmed.startsWith('//')) return null;
  let decoded = trimmed;
  try {
    decoded = decodeURIComponent(trimmed);
  } catch {
    decoded = trimmed;
  }
  const hashIdx = decoded.indexOf('#');
  const pathPart = hashIdx >= 0 ? decoded.slice(0, hashIdx) : decoded;
  const fragPart = hashIdx >= 0 ? decoded.slice(hashIdx) : '';
  if (!pathPart && fragPart) {
    return fragPart;
  }
  if (!/\.md$/i.test(pathPart)) {
    return null;
  }
  const cleanPath = pathPart
    .replace(/^(?:\.\/)+/, '')
    .replace(/\.md$/i, '');
  return `${cleanPath}${fragPart}`;
}

function handleExternalLinkClick(event: MouseEvent<HTMLAnchorElement>, href: string): void {
  event.stopPropagation();
  if (isTauriRuntime()) {
    event.preventDefault();
    void openExternalUrl(href);
  }
}

function resolveTargetPageIdForSplit(rawTarget: string): string {
  const cleaned = wikiLinkPagePart(rawTarget) || rawTarget.trim();
  return getPageLookup(useAppStore.getState().tree).resolveLinkedPage(rawTarget)?.id ?? cleaned;
}

function handleModifierWikiClick(event: MouseEvent<HTMLElement>, target: string): boolean {
  // Without a side panel or a split view the click follows the link as a plain one does.
  if (!hasSidePanes()) return false;
  if (event.shiftKey) {
    event.preventDefault();
    event.stopPropagation();
    void useAppStore.getState().pushToSidebarStack(target);
    return true;
  }
  if (event.altKey) {
    event.preventDefault();
    event.stopPropagation();
    const resolvedId = resolveTargetPageIdForSplit(target);
    void useAppStore.getState().openInSplitPane(resolvedId);
    return true;
  }
  return false;
}

/**
 * Mounted lazily ONLY when the user right-clicks, long-presses, or triggers the keyboard context
 * menu on a resolved `[[wiki link]]` — avoids mounting closed `<Menu>` / `<Popover>` / `useI18n` /
 * `usePageActionDeps` subtrees for every link on the page.
 */
function LazyWikiLinkMenu({
  page,
  menuState,
  onClose,
}: {
  page: PageActionTarget;
  menuState: ItemMenuState<string>;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const deps = usePageActionDeps();
  return (
    <MenuEventShield>
      <Menu
        open
        onClose={onClose}
        anchor={{ x: menuState.x, y: menuState.y }}
        returnFocusTo={menuState.returnFocusTo}
        closeOnWindowChange
        aria-label={t('ctxPageLinkMenuAria', { title: page.title })}
        entries={pageOpenEntries(page, {}, deps)}
        itemTestIdPrefix="link-ctx-"
        testId="link-context-menu"
        qaName="link-context-menu"
      />
    </MenuEventShield>
  );
}

/**
 * A `[[wiki link]]` with its lazily-mounted context menu: the page's own actions (open, side panel,
 * split pane, copy link). A link to a page that does not exist yet has no menu, so a right-click on
 * it still reaches the block's menu behind it.
 */
function WikiLinkWithMenu({
  target,
  label,
  onOpenLink,
}: {
  target: string;
  label: string;
  onOpenLink?: (title: string) => void;
}) {
  const pageLookup = usePageLookupContext() ?? getPageLookup(useAppStore.getState().tree);
  const page = pageLookup.resolveLinkedPage(target);
  const unresolved = pageLookup.isUnresolvedWikiTarget(target);
  const menu = useItemContextMenu<string>(() => page !== undefined);
  const triggers = menu.bind(target);
  const shownPage = menu.menuState ? page : undefined;
  return (
    <>
      <span
        role="presentation"
        className="inline-wiki-link-wrap"
        {...triggers}
        onClickCapture={(e) => {
          // The release click of a long press (it opened the menu) is not a click on the link.
          triggers.onClickCapture?.(e);
          if (e.isPropagationStopped()) return;
          if (!(e.target instanceof Element) || !e.target.closest('.wiki-link')) {
            return;
          }
          handleModifierWikiClick(e, target);
        }}
      >
        <LinkHoverPreview
          target={target}
          label={label || target}
          onOpenLink={onOpenLink}
          isUnresolved={unresolved}
          resolvedPageId={page?.id ?? null}
        />
      </span>
      {shownPage && menu.menuState ? (
        <LazyWikiLinkMenu page={shownPage} menuState={menu.menuState} onClose={menu.close} />
      ) : null}
    </>
  );
}

function isMailtoHref(href: string): boolean {
  return /^mailto:/i.test(href.trim());
}

export function openExternalHref(href: string): void {
  const trimmed = href.trim();
  if (!isSafeExternalUrl(trimmed)) return;
  if (isTauriRuntime()) {
    void openExternalUrl(trimmed);
  } else if (isMailtoHref(trimmed)) {
    window.location.href = trimmed;
  } else {
    window.open(trimmed, '_blank', 'noopener,noreferrer');
  }
}

function LazyExternalLinkMenu({
  href,
  menuState,
  onClose,
}: {
  href: string;
  menuState: ItemMenuState<string>;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const deps = usePageActionDeps();
  return (
    <MenuEventShield>
      <Menu
        open
        onClose={onClose}
        anchor={{ x: menuState.x, y: menuState.y }}
        returnFocusTo={menuState.returnFocusTo}
        closeOnWindowChange
        aria-label={t('ctxExternalLinkMenuAria')}
        entries={externalLinkEntries(href, deps, openExternalHref)}
        itemTestIdPrefix="ext-link-ctx-"
        testId="external-link-context-menu"
        qaName="external-link-context-menu"
      />
    </MenuEventShield>
  );
}

/** An external link (web address, `www.` or e-mail) with a lazily-mounted menu of Open and Copy link address. */
function ExternalLinkWithMenu({
  href,
  title,
  children,
}: {
  href: string;
  title?: string | undefined;
  children: ReactNode;
}) {
  const menu = useItemContextMenu<string>();
  const mailto = isMailtoHref(href);
  return (
    <>
      <a
        href={href}
        target={mailto ? undefined : '_blank'}
        rel={mailto ? undefined : 'noopener noreferrer'}
        title={title}
        className="inline-link inline-link--external"
        onClick={(e) => handleExternalLinkClick(e, href)}
        {...menu.bind(href)}
      >
        {children}
      </a>
      {menu.menuState ? (
        <LazyExternalLinkMenu href={href} menuState={menu.menuState} onClose={menu.close} />
      ) : null}
    </>
  );
}

function stripTrailingPunctuation(url: string): { cleanUrl: string; trailing: string } {
  let cleanUrl = url;
  let trailing = '';
  while (cleanUrl.length > 0 && /[.,;:!?)]$/.test(cleanUrl)) {
    const last = cleanUrl[cleanUrl.length - 1]!;
    if (last === ')' && (cleanUrl.match(/\(/g)?.length ?? 0) >= (cleanUrl.match(/\)/g)?.length ?? 0)) {
      break;
    }
    cleanUrl = cleanUrl.slice(0, -1);
    trailing = `${last}${trailing}`;
  }
  return { cleanUrl, trailing };
}

/**
 * The parts of `text` left when its Obsidian `%%...%%` and HTML `<!-- ... -->` comments outside
 * inline backtick code spans are taken out, as `[from, to)` ranges in order.
 */
export function rangesOutsideComments(text: string): Array<[number, number]> {
  if (!text.includes('%%') && !text.includes('<!--')) return [[0, text.length]];
  const ranges: Array<[number, number]> = [];
  let from = 0;
  let i = 0;
  const skipComment = (end: number) => {
    if (i > from) ranges.push([from, i]);
    from = end;
    i = end;
  };
  while (i < text.length) {
    if (text[i] === '`') {
      const end = text.indexOf('`', i + 1);
      if (end > i) {
        i = end + 1;
        continue;
      }
    }
    if (text[i] === '\\' && i + 1 < text.length) {
      i += 2;
      continue;
    }
    if (text.startsWith('%%', i)) {
      const end = text.indexOf('%%', i + 2);
      if (end >= i + 2) {
        skipComment(end + 2);
        continue;
      }
    }
    if (text.startsWith('<!--', i)) {
      const end = text.indexOf('-->', i + 4);
      if (end >= i + 4) {
        skipComment(end + 3);
        continue;
      }
    }
    i += 1;
  }
  if (text.length > from) ranges.push([from, text.length]);
  return ranges;
}

function stripCommentsOutsideCode(text: string): string {
  return rangesOutsideComments(text)
    .map(([from, to]) => text.slice(from, to))
    .join('');
}

/**
 * Extracts a trailing block ID (`^abc123`) when present at the end of a block outside inline code.
 */
export function extractTrailingBlockId(text: string): { body: string; blockId: string | null } {
  const match = /(?:^|\s)(\^[A-Za-z0-9][A-Za-z0-9_-]{1,31})\s*$/.exec(text);
  if (!match || !match[1]) {
    return { body: text, blockId: null };
  }
  const token = match[1];
  const tokenIdx = text.lastIndexOf(token);
  const body = text.slice(0, tokenIdx).trimEnd();
  return { body, blockId: token };
}

/**
 * Detects inline flashcard syntax (`question::answer` or bidirectional `question:::answer`)
 * while safely skipping backtick inline code spans, wiki-links, math, and URLs.
 */
function parseFlashcardLine(text: string): ParsedFlashcard | null {
  // A property line (`Stolica:: Warszawa`, `id:: 64a1`) is never a card (§15).
  if (PROPERTY_LINE_RE.test(text)) return null;
  let i = 0;
  while (i < text.length) {
    const ch = text[i]!;
    if (ch === '`') {
      const end = text.indexOf('`', i + 1);
      if (end > i) {
        i = end + 1;
        continue;
      }
    }
    if (ch === '$') {
      const end = text.indexOf('$', i + 1);
      if (end > i) {
        i = end + 1;
        continue;
      }
    }
    if (text.startsWith('[[', i)) {
      const end = text.indexOf(']]', i + 2);
      if (end > i) {
        i = end + 2;
        continue;
      }
    }
    // Anki clozes `{{c1::żółw::zwierzę}}` and macros `{{embed …}}`: their `::` separates nothing.
    if (text.startsWith('{{', i)) {
      const end = text.indexOf('}}', i + 2);
      if (end > i) {
        i = end + 2;
        continue;
      }
    }
    if (text.startsWith('http://', i) || text.startsWith('https://', i)) {
      let end = i;
      while (end < text.length && !/\s/.test(text[end]!)) {
        end += 1;
      }
      i = end;
      continue;
    }
    if (text.startsWith('::', i)) {
      if (isCodePathSeparator(text, i)) return null;
      const bidirectional = text.startsWith(':::', i);
      const delimLen = bidirectional ? 3 : 2;
      const question = text.slice(0, i).trim();
      const answer = text.slice(i + delimLen).trim();
      if (question.length > 0 && answer.length > 0) {
        return { question, answer, bidirectional };
      }
      return null;
    }
    i += 1;
  }
  return null;
}

/** One run of a deck block's lines, drawn on its own: see {@link splitDeckLines}. */
type DeckSegment =
  | { kind: 'text'; text: string }
  | { kind: 'property'; text: string }
  | { kind: 'card'; card: ParsedFlashcard };

/** The start of a fenced code block (` ``` ` or `~~~`, up to three spaces in), as §15 skips it. */
const FENCE_RE = /^ {0,3}(`{3,}|~{3,})/;

/**
 * Splits the text of a deck note's block into the segments it is drawn as. A `question::answer`
 * (or `:::`) card is **one line** (docs/SYNTAX.md §15: "a single-line card is its line alone"), so
 * each line is tried on its own: consecutive cards are distinct cards, not one garbled one. A run
 * of other lines stays one `text` segment, a run of property lines (`id:: 64a1`) a `property`
 * one (no clozes there), and a fenced code block is text whatever `::` it holds.
 */
function splitDeckLines(body: string): DeckSegment[] {
  const segments: DeckSegment[] = [];
  const push = (kind: 'text' | 'property', line: string) => {
    const last = segments[segments.length - 1];
    if (last && last.kind === kind) {
      last.text += `\n${line}`;
    } else {
      segments.push({ kind, text: line });
    }
  };
  let fence: string | null = null;
  for (const line of body.split('\n')) {
    const marker = FENCE_RE.exec(line)?.[1];
    if (fence !== null) {
      push('text', line);
      if (marker && marker[0] === fence[0] && marker.length >= fence.length) fence = null;
      continue;
    }
    if (marker) {
      fence = marker;
      push('text', line);
      continue;
    }
    if (PROPERTY_LINE_RE.test(line)) {
      push('property', line);
      continue;
    }
    const card = parseFlashcardLine(line);
    if (card) {
      segments.push({ kind: 'card', card });
    } else {
      push('text', line);
    }
  }
  return segments;
}

const CODE_NAMESPACES = new Set(['std', 'core', 'alloc', 'crate', 'self', 'super', 'boost']);

/**
 * Whether the `::` at `at` is a code path separator (`std::vector`, `a::b::c`, `Vec::new()`,
 * `HashMap::<K, V>`) rather than a card's separator: no spaces around it, and a known namespace
 * before it, another `::` in the same word, or a call / generic right after the name.
 */
function isCodePathSeparator(text: string, at: number): boolean {
  if (text[at + 2] === ':') return false;
  const before = text.slice(0, at);
  const after = text.slice(at + 2);
  const left = /([A-Za-z_][\w]*)$/.exec(before)?.[1];
  const right = /^([A-Za-z_~<][\w]*)/.exec(after)?.[1];
  if (!left || !right) return false;
  if (CODE_NAMESPACES.has(left)) return true;
  if (/^(?:[A-Za-z_][\w]*::)+[A-Za-z_]/.test(before.slice(before.lastIndexOf(' ') + 1))) return true;
  const rest = after.slice(right.length);
  return /^(?:::|\(|<)/.test(rest) || right.startsWith('<');
}

/** `YYYY-MM-DD` of a moment's local calendar day. */
function localIsoDate(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}

interface InlineRenderCtx {
  onOpenLink?: (title: string) => void;
  onClickTag?: (tag: string) => void;
  canOpenFileLink?: (link: ParsedFileLink) => boolean;
  onOpenFileLink?: (link: ParsedFileLink) => void;
  vaultPath?: string;
  vaultPages?: readonly VaultPageRefLike[];
  /** True while rendering inline formatting inside an anchor/button link label (prevents nested interactive elements). */
  insideLink?: boolean;
  onOpenImage?: (src: string, alt: string, vaultPath?: string) => void;
  onResizeImage?: (rawToken: string, width: number | null) => void;
  onClickFootnote?: (id: string) => void;
  resolveAssetUrl?: (target: string) => string | null;
  resolveAssetPath?: (target: string) => string | null;
  footnotes?: Map<string, ParsedFootnoteItem>;
  refLinks?: Map<string, string>;
  mediaTranscript?: TranscriptLine[];
  spellMap?: Map<string, SpellMarkDto>;
  activeSpellWord?: string | null;
  onSpellWordTrigger?: SpellWordTrigger;
  findQuery?: string;
  findOptions?: FindMatchOptions;
  activeFindLocalIndex?: number;
  calcMap?: Map<string, InlineCalcResult>;
  /** Set in a deck note's line that can hold clozes: which text is one. */
  clozes?: ClozeKinds;
  findCounter: { count: number };
  embedCounter: { count: number };
  inlineFootnoteCounter: { count: number };
  /** The tooltip of a footnote reference that has no text of its own, in the UI language. */
  footnoteTitle: (id: string) => string;
}

function decoratePlainSegment(segment: string, ctx: InlineRenderCtx, keyBase: string): ReactNode {
  const hasFind = Boolean(ctx.findQuery);
  const hasSpell = Boolean(ctx.spellMap && ctx.spellMap.size > 0);
  if (!hasFind && !hasSpell) return segment;

  type SpanKind =
    | { kind: 'find'; active: boolean }
    | { kind: 'spell'; mark: SpellMarkDto };

  const spans: Array<{ from: number; to: number; meta: SpanKind }> = [];

  if (hasFind && ctx.findQuery) {
    const matches = findMatchesInText(segment, ctx.findQuery, ctx.findOptions);
    for (const m of matches) {
      const idx = ctx.findCounter.count;
      ctx.findCounter.count += 1;
      spans.push({
        from: m.from,
        to: m.to,
        meta: { kind: 'find', active: ctx.activeFindLocalIndex === idx },
      });
    }
  }

  if (hasSpell && ctx.spellMap) {
    const wordRx = /[\p{L}][\p{L}'’-]*[\p{L}]|[\p{L}]/gu;
    let wm: RegExpExecArray | null;
    while ((wm = wordRx.exec(segment)) !== null) {
      const word = wm[0];
      const mark = ctx.spellMap.get(word.toLowerCase());
      if (!mark) continue;
      const from = wm.index;
      const to = from + word.length;
      if (spans.some((s) => !(to <= s.from || from >= s.to))) continue;
      spans.push({ from, to, meta: { kind: 'spell', mark } });
    }
  }

  if (spans.length === 0) return segment;
  spans.sort((a, b) => a.from - b.from);

  const out: ReactNode[] = [];
  let cursor = 0;
  spans.forEach((sp, idx) => {
    if (sp.from > cursor) {
      out.push(segment.slice(cursor, sp.from));
    }
    const piece = segment.slice(sp.from, sp.to);
    if (sp.meta.kind === 'find') {
      out.push(
        <mark
          key={`${keyBase}-f-${idx}`}
          className={sp.meta.active ? 'find-mark find-mark--active' : 'find-mark'}
          data-testid={sp.meta.active ? 'find-mark-active' : 'find-mark'}
        >
          {piece}
        </mark>,
      );
    } else {
      const mark = sp.meta.mark;
      const isActive =
        ctx.activeSpellWord != null && ctx.activeSpellWord.toLowerCase() === mark.word.toLowerCase();
      out.push(
        <span
          key={`${keyBase}-sp-${idx}`}
          className={isActive ? 'spell-mark spell-mark--active' : 'spell-mark'}
          data-spell-word={mark.word}
          data-testid="spell-mark"
          onContextMenu={(e) => {
            if (!ctx.onSpellWordTrigger) return;
            e.preventDefault();
            e.stopPropagation();
            ctx.onSpellWordTrigger({ x: e.clientX, y: e.clientY }, e.currentTarget);
          }}
        >
          {piece}
        </span>,
      );
    }
    cursor = sp.to;
  });
  if (cursor < segment.length) {
    out.push(segment.slice(cursor));
  }
  return out;
}

interface WebImageGateProps {
  index: number;
  src: string;
  host: string;
  hostname: string;
  alt: string;
  width?: number;
  height?: number;
  onOpenLightbox?: (src: string, alt: string, vaultPath?: string) => void;
  onResizeWidth?: (width: number | null) => void;
}

/**
 * Consent gate for pictures from the internet (`docs/SYNTAX.md` §2 "Pictures from the internet").
 * While "Show pictures from the web" (`AppSettings.webPicturesShown`) is off or not yet loaded,
 * renders no `<img>` and keeps the full URL out of the DOM until the user clicks "Show".
 * Private-network hosts always wait for "Show" even when the setting is on.
 */
function WebImageGate({
  index,
  src,
  host,
  hostname,
  alt,
  width,
  height,
  onOpenLightbox,
  onResizeWidth,
}: WebImageGateProps) {
  const { t } = useI18n();
  const webPicturesShown = useAppStore((s) => s.settings?.webPicturesShown === true);
  const [allowedSrc, setAllowedSrc] = useState<string | null>(null);
  const privateHost = isPrivateHost(hostname);
  const allowed = (webPicturesShown && !privateHost) || allowedSrc === src;

  if (!allowed) {
    const label = t(privateHost ? 'mediaImageWebPrivateFrom' : 'mediaImageWebFrom', { host });
    return (
      <span
        className="ofm-web-img-gate"
        data-testid="web-image-gate"
        data-private-host={privateHost ? 'true' : 'false'}
      >
        <ImageOff size={14} className="ofm-web-img-gate__icon" aria-hidden="true" />
        <span className="ofm-web-img-gate__label">{label}</span>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          data-testid="web-image-show"
          aria-label={t('mediaImageWebShowAria', { host })}
          onClick={(e) => {
            e.stopPropagation();
            setAllowedSrc(src);
          }}
        >
          {t('mediaImageWebShow')}
        </Button>
      </span>
    );
  }

  return (
    <ImageEmbed
      index={index}
      src={src}
      alt={alt}
      width={width}
      height={height}
      isWebImage
      onOpenLightbox={onOpenLightbox}
      onResizeWidth={onResizeWidth}
    />
  );
}

function renderEmbedElement(
  rawInner: string,
  key: string,
  ctx: InlineRenderCtx,
): ReactNode {
  const pipe = rawInner.indexOf('|');
  const rawTarget = (pipe >= 0 ? rawInner.slice(0, pipe) : rawInner).trim();
  const rawDisplay = pipe >= 0 ? rawInner.slice(pipe + 1).trim() : '';
  const hashIdx = rawTarget.indexOf('#');
  const filePart = (hashIdx >= 0 ? rawTarget.slice(0, hashIdx) : rawTarget).trim();
  const fragPart = hashIdx >= 0 ? rawTarget.slice(hashIdx + 1).trim() : '';
  const dims = parseEmbedDimensions(rawDisplay);
  const alt = dims.alt || filePart.split('/').pop() || rawTarget;
  const webTargetUrl = parseWebPictureUrl(filePart);
  const hasOtherScheme = !webTargetUrl && /^[a-z][a-z0-9+.-]*:/i.test(filePart);
  const embedIdx = ctx.embedCounter.count;
  ctx.embedCounter.count += 1;
  const rawToken = `![[${rawInner}]]`;

  const xEmbed = parseXEmbedFallback(rawToken, embedIdx);
  if (xEmbed) {
    return (
      <span key={key} className="ofm-embed ofm-embed--x" data-testid="ofm-embed-x">
        <XPostEmbedCard embed={xEmbed} compact />
      </span>
    );
  }

  const ytEmbed = parseYouTubeEmbedFallback(rawToken, embedIdx);
  if (ytEmbed) {
    return (
      <span key={key} className="ofm-embed ofm-embed--youtube" data-testid="ofm-embed-youtube">
        <YouTubeEmbedCard embed={ytEmbed} compact />
      </span>
    );
  }

  const mediaEmbed = parseMediaEmbedFallback(rawToken, embedIdx);
  if (mediaEmbed) {
    return (
      <span
        key={key}
        className={`ofm-embed ofm-embed--media ofm-embed--${mediaEmbed.provider}`}
        data-testid="ofm-embed-media"
      >
        <MediaEmbedCard embed={mediaEmbed} compact />
      </span>
    );
  }

  const socialEmbed = parseSocialEmbedFallback(rawToken, embedIdx);
  if (socialEmbed) {
    return (
      <span
        key={key}
        className={`ofm-embed ofm-embed--social ofm-embed--${socialEmbed.provider}`}
        data-testid="ofm-embed-social"
      >
        <SocialEmbedCard embed={socialEmbed} compact />
      </span>
    );
  }

  if (IMAGE_EXT_RE.test(filePart)) {
    const webUrl = parseWebPictureUrl(filePart);
    if (webUrl) {
      return (
        <span key={key} className="ofm-embed ofm-embed--image" data-testid="ofm-embed-image">
          <WebImageGate
            index={embedIdx}
            src={filePart}
            host={webUrl.host}
            hostname={webUrl.hostname}
            alt={alt}
            width={dims.width}
            height={dims.height}
            onOpenLightbox={ctx.onOpenImage}
            onResizeWidth={
              ctx.onResizeImage ? (w) => ctx.onResizeImage?.(rawToken, w) : undefined
            }
          />
        </span>
      );
    }
    const localUrl = !/^[a-z][a-z0-9+.-]*:/i.test(filePart)
      ? (ctx.resolveAssetUrl?.(filePart) ?? null)
      : null;
    if (localUrl) {
      const vaultPath =
        ctx.resolveAssetPath?.(filePart) ??
        resolveNoteAssetPath(filePart, useAppStore.getState().attachments) ??
        undefined;
      return (
        <span key={key} className="ofm-embed ofm-embed--image" data-testid="ofm-embed-image">
          <ImageEmbed
            index={embedIdx}
            src={localUrl}
            alt={alt}
            vaultPath={vaultPath}
            width={dims.width}
            height={dims.height}
            onOpenLightbox={ctx.onOpenImage}
            onResizeWidth={
              ctx.onResizeImage ? (w) => ctx.onResizeImage?.(rawToken, w) : undefined
            }
          />
        </span>
      );
    }
    return (
      <span
        key={key}
        className="ofm-embed ofm-embed--placeholder"
        data-testid="ofm-embed-image-placeholder"
        data-embed-width={dims.width ?? ''}
        data-embed-height={dims.height ?? ''}
      >
        <BrulionIcon name="image" size={14} />
        <span>{alt}</span>
        {dims.width ? (
          <span className="ofm-embed__dim">
            {dims.height ? `${dims.width}×${dims.height}` : `${dims.width}px`}
          </span>
        ) : null}
      </span>
    );
  }

  // A sound or a video by the file's name (or pathname for http(s) URLs so `?token=…` does not
  // hide the extension); a `.webm` is a video (`embeddedMediaKind` has the rule).
  const mediaTarget = webTargetUrl ? webTargetUrl.pathname : filePart;
  const mediaKind = embeddedMediaKind(mediaTarget);

  if (mediaKind && hasOtherScheme) {
    return (
      <span key={key} className="ofm-embed ofm-embed--placeholder">
        {dims.alt || filePart}
      </span>
    );
  }

  const mediaUrl = webTargetUrl
    ? filePart
    : hasOtherScheme
      ? null
      : (ctx.resolveAssetUrl?.(filePart) ?? null);
  const mediaName = webTargetUrl ? remoteMediaDisplayName(webTargetUrl, dims.alt) : alt;

  if (mediaKind === 'audio' && mediaUrl) {
    return (
      <span key={key} className="ofm-embed ofm-embed--audio" data-testid="ofm-embed-audio">
        <MediaEmbedTile
          index={embedIdx}
          kind="audio"
          src={fragPart ? `${mediaUrl}#${fragPart}` : mediaUrl}
          name={mediaName}
          transcript={ctx.mediaTranscript}
        />
      </span>
    );
  }

  if (mediaKind === 'video' && mediaUrl) {
    return (
      <span key={key} className="ofm-embed ofm-embed--video" data-testid="ofm-embed-video">
        <MediaEmbedTile
          index={embedIdx}
          kind="video"
          soundWithoutPicture={mayBeSoundOnly(mediaTarget)}
          src={fragPart ? `${mediaUrl}#${fragPart}` : mediaUrl}
          name={mediaName}
          transcript={ctx.mediaTranscript}
        />
      </span>
    );
  }

  if (PDF_EXT_RE.test(filePart)) {
    const pageMatch = /page=(\d+)/i.exec(fragPart);
    const initialPage = pageMatch ? Number(pageMatch[1]) : 1;
    return (
      <span key={key} className="ofm-embed ofm-embed--pdf" data-testid="ofm-embed-pdf">
        <PdfEmbedTile
          index={embedIdx}
          name={alt}
          initialPage={initialPage}
          totalPages={Math.max(initialPage, 1)}
          onOpenPdf={(pg) =>
            ctx.onOpenLink?.(pg > 1 ? `${filePart}#page=${pg}` : rawTarget)
          }
        />
      </span>
    );
  }

  return (
    <button
      key={key}
      type="button"
      className="ofm-embed ofm-embed--note"
      data-testid="ofm-embed-note"
      onClick={(e) => {
        if (handleModifierWikiClick(e, rawTarget)) return;
        e.stopPropagation();
        ctx.onOpenLink?.(rawTarget);
      }}
    >
      <BrulionIcon name="layers" size={13} />
      <span>{dims.alt || rawTarget}</span>
    </button>
  );
}

/**
 * A cloze deletion as the editor draws it in a deck note: the answer (its Markdown drawn) on a
 * sunken well underlined in coral, its number (`c1`) and its hint (`[hint]`, the card's front)
 * beside it. Text only: nothing of the note becomes HTML.
 */
function renderCloze(
  parts: ClozeParts,
  kind: 'anki' | 'curly' | 'bold' | 'highlight',
  key: string,
  ctx: InlineRenderCtx,
  depth: number,
): ReactNode {
  return (
    <span
      key={key}
      className="inline-cloze"
      data-testid="inline-cloze"
      data-cloze-kind={kind}
      data-cloze-number={parts.number ?? undefined}
      title={parts.hint ? `[${parts.hint}]` : '[…]'}
    >
      {parts.number !== null ? (
        <span className="inline-cloze__num" aria-hidden="true">
          c{parts.number}
        </span>
      ) : null}
      <span className="inline-cloze__answer">
        {parseInlineNodes(parts.answer, { ...ctx, clozes: undefined }, depth + 1, `${key}-cz`)}
      </span>
      {parts.hint ? <span className="inline-cloze__hint">{parts.hint}</span> : null}
    </span>
  );
}

/** Maximum inline nesting depth before remaining text is emitted verbatim. */
export const INLINE_MAX_DEPTH = 5;

/**
 * Returns a fresh global Unicode `RegExp` matching one inline Markdown token at a time.
 *
 * Returning a fresh instance on every call ensures recursive and interleaved tokenizers
 * (`parseInlineNodes` and `projectInline`) cannot clobber each other's `lastIndex`.
 *
 * Capturing groups:
 * - 1–2: an allowlisted inline HTML tag name and its inner content
 * - 3–4: the leading boundary character before a `#tag` and the `#tag` token itself
 */
const INLINE_TOKEN_PATTERN = [
  '\\\\[\\\\`*_{}[\\]()#+\\-.!~=$<>|]',
  '`[^`\\n]+`',
  String.raw`\{=[^}\n]+\}`,
  String.raw`\$\$[^$\n]+?\$\$`,
  String.raw`\$(?!\s)(?:[^$\n\\]|\\.)+?(?<!\s)\$`,
  String.raw`!\[\[[^\]\n]+\]\]`,
  String.raw`\[\[[^\]\n]+\]\]`,
  String.raw`!\(\([^)\n]+\)\)`,
  String.raw`\(\([^)\n]+\)\)`,
  String.raw`\{\{[^}\n]+\}\}`,
  String.raw`!\[[^\]\n]*\]\([^\s)]+\)`,
  String.raw`\[(?:\d{1,2}:)?\d{2}:\d{2}\]`,
  `\\[${MD_LINK_LABEL_SRC}\\]\\(${MD_LINK_DEST_SRC}\\)`,
  `\\[${MD_LINK_LABEL_SRC}\\]\\[[^\\]\\n]+\\]`,
  String.raw`\[\^[^\s\]^:]+\](?!:)`,
  String.raw`\^\[[^\]\n]+\]`,
  String.raw`<mark(?:\s+[^>\n]*)?>[\s\S]*?<\/mark>`,
  String.raw`<br\s*\/?>`,
  String.raw`<(u|sub|sup|kbd|s|del|ins|small)>([^<\n]*?)<\/\1>`,
  String.raw`https?:\/\/[^\s<>]+`,
  String.raw`\bwww\.[^\s<>]+`,
  String.raw`\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b`,
  String.raw`\*\*\*[^\n]+?\*\*\*`,
  String.raw`___[^\n]+?___`,
  String.raw`\*\*[^\n]+?\*\*`,
  String.raw`__[^\n]+?__`,
  String.raw`==[^=\n]+?==`,
  String.raw`~~[^\n]+?~~`,
  String.raw`\*[^*\s](?:[^*\n]*?[^*\s])?\*`,
  String.raw`(?<![\p{L}\p{N}])_[^_\s](?:[^_\n]*?[^_\s])?_(?![\p{L}\p{N}])`,
  String.raw`(^|[\s([,])(#\[\[[^\]\n]+\]\]|#[\p{L}\p{N}_/-]+)`,
].join('|');

export function createInlineTokenRegex(): RegExp {
  return new RegExp(`(?:${INLINE_TOKEN_PATTERN})`, 'gu');
}

/**
 * Pure React Obsidian Flavored Markdown inline renderer (zero dangerouslySetInnerHTML).
 * Supports:
 * - `**bold**`, `__bold__`, `*italic*`, `_italic_`, `***both***`, `___both___`
 * - `~~strike~~`, `~strike~`, `` `code` ``, `==highlight==`, 6-color `<mark>` / Highlightr
 * - `%%comments%%` & `<!-- comments -->` stripped cleanly, backslash escapes `\*`
 * - `$inline math$` & `$$display math$$` (pure React MathRenderer)
 * - `[^footnote]` & inline `^[footnote]` badges
 * - `![[embed|300x200]]` & `![alt|300](url)` (images with sizing + Lightbox, audio, video, PDF, notes)
 * - `[[Wikilink]]` / `[[Page|Alias]]` / `[[Page#Heading]]` with hover preview
 * - `[label](url)`, `[label][ref]`, bare `https://`, `www.`, and `email@domain` autolinks
 * - Allowlisted safe inline HTML (`<u>`, `<sub>`, `<sup>`, `<kbd>`, `<s>`, `<del>`, `<ins>`, `<small>`, `<br>`)
 * - Clickable nested `#tag` chips, flashcard pills, and muted trailing `^block-id`.
 */
function parseInlineNodes(
  text: string,
  ctx: InlineRenderCtx,
  depth: number,
  keyPrefix: string,
): ReactNode[] {
  if (!text) return [];
  if (depth > INLINE_MAX_DEPTH) return [text];

  const tokenRegex = createInlineTokenRegex();

  const nodes: ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null = tokenRegex.exec(text);

  while (match !== null) {
    if (match.index > lastIndex) {
      nodes.push(
        decoratePlainSegment(text.slice(lastIndex, match.index), ctx, `${keyPrefix}-p-${lastIndex}`),
      );
    }

    const token = match[0];
    const key = `${keyPrefix}-${match.index}`;

    const calc = ctx.calcMap?.get(token);
    if (token.length === 2 && token[0] === '\\') {
      nodes.push(token[1]!);
    } else if (calc) {
      nodes.push(
        <span
          key={key}
          className="eo-inline-calc"
          data-testid="inline-calc"
          title={`${calc.expression} = ${calc.result}`}
        >
          {calc.result}
        </span>,
      );
    } else if (token.startsWith('{=')) {
      // An inline calculation without a result stays as typed.
      nodes.push(decoratePlainSegment(token, ctx, `${key}-raw`));
    } else if (token.startsWith('`') && token.endsWith('`') && token.length >= 3) {
      nodes.push(
        <code key={key} className="inline-code">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (token.startsWith('$$') && token.endsWith('$$') && token.length > 4) {
      nodes.push(<MathRenderer key={key} tex={token.slice(2, -2)} display />);
    } else if (token.startsWith('$') && token.endsWith('$') && token.length > 2) {
      nodes.push(<MathRenderer key={key} tex={token.slice(1, -1)} />);
    } else if (token.startsWith('![[') && token.endsWith(']]')) {
      nodes.push(ctx.insideLink ? token : renderEmbedElement(token.slice(3, -2), key, ctx));
    } else if (token.startsWith('[[') && token.endsWith(']]')) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const raw = token.slice(2, -2);
        const pipe = raw.indexOf('|');
        const target = (pipe >= 0 ? raw.slice(0, pipe) : raw).replace(/\\$/, '').trim();
        const label = (pipe >= 0 ? raw.slice(pipe + 1) : raw).trim();
        nodes.push(
          <WikiLinkWithMenu
            key={key}
            target={target}
            label={label}
            onOpenLink={ctx.onOpenLink}
          />,
        );
      }
    } else if (token.startsWith('!((') && token.endsWith('))')) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const blockRefId = token.slice(3, -2).trim();
        nodes.push(
          <button
            key={key}
            type="button"
            className="ofm-embed ofm-embed--note ofm-embed--block"
            data-testid="ofm-embed-block"
            data-block-ref={blockRefId}
            onClick={(e) => {
              e.stopPropagation();
              ctx.onOpenLink?.(`#^${blockRefId}`);
            }}
          >
            <BrulionIcon name="layers" size={13} />
            <span>{blockRefId}</span>
          </button>,
        );
      }
    } else if (token.startsWith('((') && token.endsWith('))')) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const blockRefId = token.slice(2, -2).trim();
        nodes.push(
          <button
            key={key}
            type="button"
            className="inline-link inline-block-ref"
            data-testid="inline-block-ref"
            data-block-ref={blockRefId}
            title={`((${blockRefId}))`}
            onClick={(e) => {
              e.stopPropagation();
              ctx.onOpenLink?.(`#^${blockRefId}`);
            }}
          >
            <span className="inline-block-ref__hash" aria-hidden="true">
              #
            </span>
            <span>{blockRefId}</span>
          </button>,
        );
      }
    } else if (token.startsWith('{{') && token.endsWith('}}') && token.length > 4) {
      const cloze = ctx.clozes ? curlyCloze(token.slice(2, -2), ctx.clozes.curly) : null;
      const ytMacro =
        !cloze && !ctx.insideLink
          ? parseYouTubeEmbedFallback(token, ctx.embedCounter.count)
          : null;
      const mediaMacro =
        !cloze && !ctx.insideLink && !ytMacro
          ? parseMediaEmbedFallback(token, ctx.embedCounter.count)
          : null;
      if (cloze) {
        nodes.push(renderCloze(cloze, cloze.anki ? 'anki' : 'curly', key, ctx, depth));
      } else if (ctx.insideLink) {
        nodes.push(token);
      } else if (ytMacro) {
        ctx.embedCounter.count += 1;
        nodes.push(
          <span key={key} className="ofm-embed ofm-embed--youtube" data-testid="ofm-macro-youtube">
            <YouTubeEmbedCard embed={ytMacro} compact />
          </span>,
        );
      } else if (mediaMacro) {
        ctx.embedCounter.count += 1;
        nodes.push(
          <span
            key={key}
            className={`ofm-embed ofm-embed--media ofm-embed--${mediaMacro.provider}`}
            data-testid="ofm-macro-media"
          >
            <MediaEmbedCard embed={mediaMacro} compact />
          </span>,
        );
      } else {
        nodes.push(<InlineMacroChip key={key} token={token} />);
      }
    } else if (token.startsWith('![')) {
      const xEmbed = parseXEmbedFallback(token, ctx.embedCounter.count);
      const ytEmbed = !xEmbed ? parseYouTubeEmbedFallback(token, ctx.embedCounter.count) : null;
      const mediaEmbed =
        !xEmbed && !ytEmbed ? parseMediaEmbedFallback(token, ctx.embedCounter.count) : null;
      const socialEmbed =
        !xEmbed && !ytEmbed && !mediaEmbed
          ? parseSocialEmbedFallback(token, ctx.embedCounter.count)
          : null;
      if (xEmbed) {
        ctx.embedCounter.count += 1;
        nodes.push(
          <span key={key} className="ofm-embed ofm-embed--x" data-testid="ofm-md-x-embed">
            <XPostEmbedCard embed={xEmbed} compact />
          </span>,
        );
      } else if (ytEmbed) {
        ctx.embedCounter.count += 1;
        nodes.push(
          <span key={key} className="ofm-embed ofm-embed--youtube" data-testid="ofm-md-youtube">
            <YouTubeEmbedCard embed={ytEmbed} compact />
          </span>,
        );
      } else if (mediaEmbed) {
        ctx.embedCounter.count += 1;
        nodes.push(
          <span
            key={key}
            className={`ofm-embed ofm-embed--media ofm-embed--${mediaEmbed.provider}`}
            data-testid="ofm-md-media"
          >
            <MediaEmbedCard embed={mediaEmbed} compact />
          </span>,
        );
      } else if (socialEmbed) {
        ctx.embedCounter.count += 1;
        nodes.push(
          <span
            key={key}
            className={`ofm-embed ofm-embed--social ofm-embed--${socialEmbed.provider}`}
            data-testid="ofm-md-social"
          >
            <SocialEmbedCard embed={socialEmbed} compact />
          </span>,
        );
      } else {
        const imgMatch = /^!\[([^\]\n]*)\]\(([^\s)]+)\)$/.exec(token);
        if (imgMatch) {
          const dims = parseEmbedDimensions(imgMatch[1] ?? '');
          const rawSrc = (imgMatch[2] ?? '').trim();
          const webUrl = parseWebPictureUrl(rawSrc);
          if (webUrl) {
            const embedIdx = ctx.embedCounter.count;
            ctx.embedCounter.count += 1;
            const webMediaKind = embeddedMediaKind(webUrl.pathname);
            if (webMediaKind) {
              nodes.push(
                <span
                  key={key}
                  className={`ofm-embed ofm-embed--${webMediaKind}`}
                  data-testid={`ofm-md-${webMediaKind}`}
                >
                  <MediaEmbedTile
                    index={embedIdx}
                    kind={webMediaKind}
                    soundWithoutPicture={
                      webMediaKind === 'video' && mayBeSoundOnly(webUrl.pathname)
                    }
                    src={rawSrc}
                    name={remoteMediaDisplayName(webUrl, dims.alt)}
                    transcript={ctx.mediaTranscript}
                  />
                </span>,
              );
            } else {
              nodes.push(
                <span key={key} className="ofm-embed ofm-embed--image" data-testid="ofm-md-image">
                  <WebImageGate
                    index={embedIdx}
                    src={rawSrc}
                    host={webUrl.host}
                    hostname={webUrl.hostname}
                    alt={dims.alt}
                    width={dims.width}
                    height={dims.height}
                    onOpenLightbox={ctx.onOpenImage}
                    onResizeWidth={
                      ctx.onResizeImage ? (w) => ctx.onResizeImage?.(token, w) : undefined
                    }
                  />
                </span>,
              );
            }
          } else {
            const src = !/^[a-z][a-z0-9+.-]*:/i.test(rawSrc)
              ? (ctx.resolveAssetUrl?.(rawSrc) ?? null)
              : null;
            if (src) {
              const embedIdx = ctx.embedCounter.count;
              ctx.embedCounter.count += 1;
              const vaultPath =
                ctx.resolveAssetPath?.(rawSrc) ??
                resolveNoteAssetPath(rawSrc, useAppStore.getState().attachments) ??
                undefined;
              nodes.push(
                <span key={key} className="ofm-embed ofm-embed--image" data-testid="ofm-md-image">
                  <ImageEmbed
                    index={embedIdx}
                    src={src}
                    alt={dims.alt}
                    vaultPath={vaultPath}
                    width={dims.width}
                    height={dims.height}
                    onOpenLightbox={ctx.onOpenImage}
                    onResizeWidth={
                      ctx.onResizeImage ? (w) => ctx.onResizeImage?.(token, w) : undefined
                    }
                  />
                </span>,
              );
            } else {
              nodes.push(
                <span key={key} className="ofm-embed ofm-embed--placeholder">
                  {dims.alt || rawSrc}
                </span>,
              );
            }
          }
        } else {
          nodes.push(token);
        }
      }
    } else if (token.startsWith('[^') && token.endsWith(']')) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const fnId = token.slice(2, -1);
        const entry = ctx.footnotes?.get(fnId);
        const displayNum = entry ? String(entry.index) : fnId;
        nodes.push(
          <sup key={key} className="inline-footnote" id={`ofm-fnref-${fnId}`}>
            <button
              type="button"
              className="inline-footnote-ref"
              data-testid="inline-footnote-ref"
              data-footnote-id={fnId}
              title={entry?.text || ctx.footnoteTitle(fnId)}
              onClick={(e) => {
                e.stopPropagation();
                ctx.onClickFootnote?.(fnId);
              }}
            >
              [{displayNum}]
            </button>
          </sup>,
        );
      }
    } else if (token.startsWith('^[') && token.endsWith(']')) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const inlineBody = token.slice(2, -1).trim();
        ctx.inlineFootnoteCounter.count += 1;
        const fallbackId = `inline-${ctx.inlineFootnoteCounter.count}`;
        let entry = ctx.footnotes?.get(fallbackId);
        if (!entry || entry.text !== inlineBody) {
          if (ctx.footnotes) {
            for (const candidate of ctx.footnotes.values()) {
              if (candidate.inline && candidate.text === inlineBody) {
                entry = candidate;
                break;
              }
            }
          }
        }
        const resolvedId = entry?.id ?? fallbackId;
        const displayLabel = entry ? String(entry.index) : '*';
        nodes.push(
          <sup key={key} className="inline-footnote" id={`ofm-fnref-${resolvedId}`}>
            <button
              type="button"
              className="inline-footnote-ref inline-footnote-ref--inline"
              data-testid="inline-footnote-inline"
              data-footnote-id={resolvedId}
              title={inlineBody}
              onClick={(e) => {
                e.stopPropagation();
                ctx.onClickFootnote?.(resolvedId);
              }}
            >
              [{displayLabel}]
            </button>
          </sup>,
        );
      }
    } else if (/^\[(?:\d{1,2}:)?\d{2}:\d{2}\]$/.test(token)) {
      nodes.push(ctx.insideLink ? token : <InlineTimestampPill key={key} label={token.slice(1, -1)} />);
    } else if (token.startsWith('[')) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const parsedLink = parseMarkdownLinkToken(token);
        const renderLabel = (label: string): ReactNode =>
          parseInlineNodes(label, { ...ctx, insideLink: true }, depth + 1, `${key}-lbl`);
        const renderHrefLink = (
          label: string,
          href: string,
          linkTitle?: string,
        ): ReactNode | null => {
          if (isSafeExternalUrl(href)) {
            return (
              <ExternalLinkWithMenu key={key} href={href} title={linkTitle}>
                {renderLabel(label)}
              </ExternalLinkWithMenu>
            );
          }
          if (isBrulionDeepLink(href)) {
            return (
              <a
                key={key}
                href={href}
                title={linkTitle}
                className="inline-link inline-link--internal"
                data-testid="inline-deep-link"
                onClick={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  dispatchBrulionDeepLinkUrl(href);
                }}
              >
                {renderLabel(label)}
              </a>
            );
          }
          const relTarget = parseRelativeMdLink(href);
          if (relTarget) {
            return (
              <button
                key={key}
                type="button"
                title={linkTitle}
                className="inline-link inline-link--internal"
                data-testid="inline-md-link"
                onClick={(e) => {
                  if (handleModifierWikiClick(e, relTarget)) return;
                  e.stopPropagation();
                  ctx.onOpenLink?.(relTarget);
                }}
              >
                {renderLabel(label)}
              </button>
            );
          }
          const fileLink = parseFileLinkHref(href);
          if (fileLink) {
            if (ctx.canOpenFileLink?.(fileLink) && ctx.onOpenFileLink) {
              return (
                <button
                  key={key}
                  type="button"
                  title={linkTitle || fileLink.displayPath}
                  className="inline-link inline-link--internal inline-link--file"
                  data-testid="inline-file-link"
                  onClick={(e) => {
                    e.stopPropagation();
                    ctx.onOpenFileLink?.(fileLink);
                  }}
                >
                  {renderLabel(label)}
                </button>
              );
            }
            const vaultHit = resolveVaultFileLink(
              fileLink,
              ctx.vaultPath ?? '',
              ctx.vaultPages ?? [],
            );
            if (vaultHit) {
              const tooltip =
                linkTitle ||
                (vaultHit.line !== undefined ? `${vaultHit.relPath}:${vaultHit.line}` : vaultHit.relPath);
              return (
                <button
                  key={key}
                  type="button"
                  title={tooltip}
                  className="inline-link inline-link--internal inline-link--file"
                  data-testid="inline-file-link"
                  onClick={(e) => {
                    if (handleModifierWikiClick(e, vaultHit.target)) return;
                    e.stopPropagation();
                    if (ctx.onOpenLink) {
                      ctx.onOpenLink(vaultHit.target);
                    } else if (vaultHit.pageId && vaultHit.line !== undefined) {
                      void useAppStore.getState().openPage(vaultHit.pageId, { line: vaultHit.line });
                    } else {
                      void useAppStore.getState().followLink(vaultHit.target);
                    }
                  }}
                >
                  {renderLabel(label)}
                </button>
              );
            }
            return (
              <span
                key={key}
                className="inline-file-ref"
                data-testid="inline-file-ref"
                title={linkTitle || fileLink.displayPath}
              >
                {renderLabel(label)}
              </span>
            );
          }
          return null;
        };
        if (parsedLink?.kind === 'inline') {
          const rendered = renderHrefLink(parsedLink.label, parsedLink.target, parsedLink.title);
          nodes.push(rendered ?? token);
        } else if (parsedLink?.kind === 'reference') {
          const refId = parsedLink.target.trim().toLowerCase();
          const href = ctx.refLinks?.get(refId);
          const rendered = href ? renderHrefLink(parsedLink.label, href) : null;
          nodes.push(rendered ?? token);
        } else {
          nodes.push(token);
        }
      }
    } else if (/^<mark(?:\s+[^>\n]*)?>[\s\S]*<\/mark>$/i.test(token)) {
      const openEnd = token.indexOf('>');
      const attrs = token.slice(5, openEnd);
      const inner = token.slice(openEnd + 1, token.length - 7);
      const color = resolveHighlightColor(attrs);
      nodes.push(
        <mark
          key={key}
          className={`inline-highlight inline-highlight--${color}`}
          data-highlight-color={color}
        >
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-mk`)}
        </mark>,
      );
    } else if (/^<br\s*\/?>$/i.test(token)) {
      nodes.push(<br key={key} />);
    } else if (match[1] && match[2] !== undefined) {
      const tag = match[1].toLowerCase();
      const inner = parseInlineNodes(match[2], ctx, depth + 1, `${key}-html`);
      if (tag === 'u') nodes.push(<u key={key}>{inner}</u>);
      else if (tag === 'sub') nodes.push(<sub key={key}>{inner}</sub>);
      else if (tag === 'sup') nodes.push(<sup key={key}>{inner}</sup>);
      else if (tag === 'kbd') nodes.push(<kbd key={key} className="inline-kbd">{inner}</kbd>);
      else if (tag === 's' || tag === 'del') {
        nodes.push(<del key={key} className="inline-strike">{inner}</del>);
      } else if (tag === 'ins') nodes.push(<ins key={key}>{inner}</ins>);
      else if (tag === 'small') nodes.push(<small key={key}>{inner}</small>);
      else nodes.push(token);
    } else if (token.startsWith('http://') || token.startsWith('https://')) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const { cleanUrl, trailing } = stripTrailingPunctuation(token);
        if (isSafeExternalUrl(cleanUrl)) {
          nodes.push(
            <ExternalLinkWithMenu key={key} href={cleanUrl}>
              {cleanUrl}
            </ExternalLinkWithMenu>,
          );
          if (trailing) nodes.push(trailing);
        } else {
          nodes.push(token);
        }
      }
    } else if (token.startsWith('www.')) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const { cleanUrl, trailing } = stripTrailingPunctuation(token);
        const href = `https://${cleanUrl}`;
        nodes.push(
          <ExternalLinkWithMenu key={key} href={href}>
            {cleanUrl}
          </ExternalLinkWithMenu>,
        );
        if (trailing) nodes.push(trailing);
      }
    } else if (/^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$/.test(token)) {
      if (ctx.insideLink) {
        nodes.push(token);
      } else {
        const href = `mailto:${token}`;
        nodes.push(
          <ExternalLinkWithMenu key={key} href={href}>
            {token}
          </ExternalLinkWithMenu>,
        );
      }
    } else if (
      (token.startsWith('***') && token.endsWith('***') && token.length > 6) ||
      (token.startsWith('___') && token.endsWith('___') && token.length > 6)
    ) {
      const inner = token.slice(3, -3);
      nodes.push(
        <strong key={key} className="inline-bold">
          <em className="inline-italic">
            {parseInlineNodes(inner, ctx, depth + 1, `${key}-bi`)}
          </em>
        </strong>,
      );
    } else if (
      (token.startsWith('**') && token.endsWith('**') && token.length > 4) ||
      (token.startsWith('__') && token.endsWith('__') && token.length > 4)
    ) {
      const inner = token.slice(2, -2);
      const cloze =
        ctx.clozes?.bold && token.startsWith('**') ? parseClozeInner(inner, false) : null;
      if (cloze) {
        nodes.push(renderCloze(cloze, 'bold', key, ctx, depth));
      } else {
        nodes.push(
          <strong key={key} className="inline-bold">
            {parseInlineNodes(inner, ctx, depth + 1, `${key}-b`)}
          </strong>,
        );
      }
    } else if (token.startsWith('==') && token.endsWith('==') && token.length > 4) {
      const inner = token.slice(2, -2);
      const cloze = ctx.clozes?.highlights ? parseClozeInner(inner, false) : null;
      if (cloze) {
        nodes.push(renderCloze(cloze, 'highlight', key, ctx, depth));
      } else {
        nodes.push(
          <mark
            key={key}
            className="inline-highlight inline-highlight--yellow"
            data-highlight-color="yellow"
          >
            {parseInlineNodes(inner, ctx, depth + 1, `${key}-hl`)}
          </mark>,
        );
      }
    } else if (token.startsWith('~~') && token.endsWith('~~') && token.length > 4) {
      const inner = token.slice(2, -2);
      nodes.push(
        <del key={key} className="inline-strike">
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-s`)}
        </del>,
      );
    } else if (
      (token.startsWith('*') && token.endsWith('*') && token.length > 2) ||
      (token.startsWith('_') && token.endsWith('_') && token.length > 2)
    ) {
      const inner = token.slice(1, -1);
      nodes.push(
        <em key={key} className="inline-italic">
          {parseInlineNodes(inner, ctx, depth + 1, `${key}-i`)}
        </em>,
      );
    } else if (match[4]?.startsWith('#')) {
      const leading = match[3] ?? '';
      // `#[[two words]]` is the tag "two words" (Logseq/Obsidian), shown as "#two words".
      const bracketed = /^#\[\[(.+)\]\]$/.exec(match[4]);
      const rawTag = bracketed ? `#${bracketed[1]}` : match[4];
      const tag = rawTag.slice(1);
      if (leading) {
        nodes.push(leading);
      }
      if (ctx.insideLink) {
        nodes.push(rawTag);
      } else {
        nodes.push(
          <button
            key={key}
            type="button"
            className="inline-tag"
            onClick={(e) => {
              e.stopPropagation();
              ctx.onClickTag?.(tag);
            }}
          >
            {rawTag}
          </button>,
        );
      }
    } else {
      nodes.push(token);
    }

    lastIndex = tokenRegex.lastIndex;
    match = tokenRegex.exec(text);
  }

  if (lastIndex < text.length) {
    nodes.push(decoratePlainSegment(text.slice(lastIndex), ctx, `${keyPrefix}-t-${lastIndex}`));
  }

  return nodes;
}

/** Clozes only in a deck note's line that is neither a `question::answer` card nor a property. */
function lineHoldsClozes(
  body: string,
  flashcardDeck: boolean,
  flashcard: ParsedFlashcard | null,
): boolean {
  return flashcardDeck && !flashcard && !PROPERTY_LINE_RE.test(body);
}

/**
 * A line's Markdown with each cloze `InlineMarkdown` draws on it replaced by its answer, for
 * plain-text previews of the line (the page outline): `{{c1::gad::zwierzę}}` → `gad`,
 * `==1;;Wisła;;rzeka==` → `Wisła`. The same lines and kinds as the renderer's — a line that is no
 * deck note's (`flashcardDeck`), a `question::answer` card or a property line is returned as it
 * is, since its `**…**`, `==…==` and `{{…}}` are drawn as bold, a highlight and a macro.
 */
export function clozeAnswersOfLine(
  text: string,
  flashcardDeck: boolean,
  kinds: ClozeKinds,
): string {
  if (!flashcardDeck) return text;
  const { body } = extractTrailingBlockId(stripCommentsOutsideCode(text));
  if (!lineHoldsClozes(body, flashcardDeck, parseFlashcardLine(body))) return text;
  return clozeAnswersText(text, kinds);
}

interface InlineMarkdownInnerProps extends InlineMarkdownProps {
  resolvedClozes?: ClozeKinds;
  pageLookup: PageLookupIndex;
}

function InlineMarkdownInner({
  text,
  onOpenLink,
  onClickTag,
  canOpenFileLink,
  onOpenFileLink,
  onOpenImage,
  onResizeImage,
  onClickFootnote,
  resolveAssetUrl,
  resolveAssetPath,
  footnotes,
  refLinks,
  mediaTranscript,
  spellMarks,
  activeSpellWord,
  onSpellWordTrigger,
  findQuery,
  findOptions,
  activeFindLocalIndex,
  inlineCalcs,
  flashcardDeck = false,
  resolvedClozes,
  vaultPath: vaultPathProp,
  pageLookup,
}: InlineMarkdownInnerProps) {
  const { t } = useI18n();
  const vaultPath = vaultPathProp ?? useAppStore.getState().vaultPath;
  const cleaned = stripCommentsOutsideCode(text);
  const { body, blockId } = extractTrailingBlockId(cleaned);
  // Outside a deck note the block is plain text; inside one, each line may be a card (§15).
  const segments: DeckSegment[] = flashcardDeck
    ? splitDeckLines(body)
    : [{ kind: 'text', text: body }];
  const spellMap =
    spellMarks && spellMarks.length > 0
      ? new Map(spellMarks.map((m) => [m.word.toLowerCase(), m]))
      : undefined;
  let calcMap: Map<string, InlineCalcResult> | undefined;
  for (const calc of inlineCalcs ?? []) {
    if (!calc.result || !text.includes(calc.token)) continue;
    calcMap ??= new Map();
    if (!calcMap.has(calc.token)) calcMap.set(calc.token, calc);
  }
  const hasFileScheme =
    /file:\/\//i.test(body) ||
    Boolean(refLinks && Array.from(refLinks.values()).some((href) => /file:\/\//i.test(href)));
  const vaultPages = hasFileScheme && pageLookup.tree ? pageLookup.pages : undefined;
  const ctx: InlineRenderCtx = {
    onOpenLink,
    onClickTag,
    canOpenFileLink,
    onOpenFileLink,
    vaultPath,
    vaultPages,
    onOpenImage,
    onResizeImage,
    onClickFootnote,
    resolveAssetUrl,
    resolveAssetPath,
    footnotes,
    refLinks,
    mediaTranscript,
    spellMap,
    activeSpellWord,
    onSpellWordTrigger,
    findQuery,
    findOptions,
    activeFindLocalIndex,
    calcMap,
    findCounter: { count: 0 },
    embedCounter: { count: 0 },
    inlineFootnoteCounter: { count: 0 },
    footnoteTitle: (id) => t('inlineFootnoteTitle', { id }),
  };

  return (
    <>
      {segments.map((segment, index) => (
        <Fragment key={index}>
          {index > 0 ? '\n' : null}
          {/* A drawn text folds a "\n" into a space: a card keeps its own line. */}
          {index > 0 && (segment.kind === 'card' || segments[index - 1]!.kind === 'card') ? (
            <br />
          ) : null}
          {segment.kind === 'card' ? (
            <span
              className="inline-flashcard"
              data-testid="inline-flashcard"
              data-flashcard-kind={segment.card.bidirectional ? 'bidirectional' : 'basic'}
            >
              <BrulionIcon
                name="layers"
                size={13}
                strokeWidth={1.9}
                className="inline-flashcard__icon"
              />
              <span className="inline-flashcard__q">
                {parseInlineNodes(segment.card.question, ctx, 0, `fc${index}-q`)}
              </span>
              <span className="inline-flashcard__arrow" aria-hidden="true">
                {segment.card.bidirectional ? '↔' : '→'}
              </span>
              <span className="inline-flashcard__a">
                {parseInlineNodes(segment.card.answer, ctx, 0, `fc${index}-a`)}
              </span>
            </span>
          ) : (
            parseInlineNodes(
              segment.text,
              {
                ...ctx,
                clozes: flashcardDeck && segment.kind === 'text' ? resolvedClozes : undefined,
              },
              0,
              index === 0 ? 'md' : `md${index}`,
            )
          )}
        </Fragment>
      ))}
      {blockId ? (
        <span
          className="inline-block-id"
          data-testid="inline-block-id"
          data-block-ref-id={blockId.slice(1)}
          title={blockId}
          aria-label={blockId}
        >
          #
        </span>
      ) : null}
    </>
  );
}

function InlineMarkdownWithClozeSettings(
  props: InlineMarkdownProps & { pageLookup: PageLookupIndex },
) {
  const resolvedClozes = useClozeKinds(true, props.clozes);
  return <InlineMarkdownInner {...props} resolvedClozes={resolvedClozes} />;
}

function InlineMarkdownWithStoreTree(props: InlineMarkdownProps) {
  const tree = useAppStore((s) => s.tree);
  const storeVaultPath = useAppStore((s) => s.vaultPath);
  const vaultPath = props.vaultPath ?? storeVaultPath;
  const pageLookup = useMemo(() => getPageLookup(tree), [tree]);
  const content =
    props.flashcardDeck && !props.clozes ? (
      <InlineMarkdownWithClozeSettings {...props} vaultPath={vaultPath} pageLookup={pageLookup} />
    ) : (
      <InlineMarkdownInner
        {...props}
        vaultPath={vaultPath}
        resolvedClozes={props.clozes}
        pageLookup={pageLookup}
      />
    );
  return <PageLookupContext.Provider value={pageLookup}>{content}</PageLookupContext.Provider>;
}

export const InlineMarkdown = memo(function InlineMarkdown(props: InlineMarkdownProps) {
  const ctxLookup = usePageLookupContext();
  if (ctxLookup === undefined) {
    return <InlineMarkdownWithStoreTree {...props} />;
  }
  if (props.flashcardDeck && !props.clozes) {
    return <InlineMarkdownWithClozeSettings {...props} pageLookup={ctxLookup} />;
  }
  return <InlineMarkdownInner {...props} resolvedClozes={props.clozes} pageLookup={ctxLookup} />;
});
