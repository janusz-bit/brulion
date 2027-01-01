import { MoreHorizontal } from 'lucide-react';
import { useCallback, useMemo, useState } from 'react';
import {
  BRULION_ICONS,
  BrulionIcon,
  Button,
  Menu,
  Spinner,
  Tooltip,
  type BrulionIconName,
  type MenuEntry,
} from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ExtensionContributionDto, ExtensionSummary, TreeFolder } from '@/rpc';
import { canonicalExtensionId } from '@/shell/destinations';
import { DEFAULT_SLOT_LIMIT, SLOT_LIMITS } from '@/shell/slotResolver';
import { useAppStore, type ContributionContext } from '@/store/appStore';

export { SLOT_LIMITS };

/**
 * All 15 documented UI contribution slots (11 from `docs/EXTENSIONS.md` + `mobileBar` alias +
 * 4 Stage 3 Plugin Kernel slots) rendered through one unified `<ExtensionSlot>` component.
 */
export type ContributionSlot =
  | 'sidebar'
  | 'toolbar'
  | 'statusbar'
  | 'pageMenu'
  | 'blockMenu'
  | 'slash'
  | 'tabMenu'
  | 'folderMenu'
  | 'bottomNav'
  | 'keyboardToolbar'
  | 'mobileBar'
  | 'share'
  | 'page.header'
  | 'page.footer'
  | 'agents.composer.controls'
  | 'agents.composer.below';

function matchesSlot(itemSlot: string, targetSlot: ContributionSlot): boolean {
  if (itemSlot === targetSlot) return true;
  if (
    (targetSlot === 'mobileBar' && itemSlot === 'keyboardToolbar') ||
    (targetSlot === 'keyboardToolbar' && itemSlot === 'mobileBar')
  ) {
    return true;
  }
  return false;
}

function itemGeneration(item: ExtensionContributionDto): string {
  return String(typeof item.generation === 'number' && Number.isFinite(item.generation) ? item.generation : 0);
}

/**
 * The app's icon an item asks for (`icon`, one of the app's icons: docs/EXTENSIONS.md "Items of
 * the UI"); a puzzle piece for a name the app has no icon of, or none.
 */
export function contributionIconName(name: string | undefined | null): BrulionIconName {
  const wanted = (name ?? '').trim();
  return wanted && Object.prototype.hasOwnProperty.call(BRULION_ICONS, wanted)
    ? (wanted as BrulionIconName)
    : 'puzzle';
}

/** An item's icon, drawn as the app draws its own. */
export function ContributionIcon({ name, size }: { name: string | undefined; size: number }) {
  return <BrulionIcon name={contributionIconName(name)} size={size} strokeWidth={1.85} />;
}

function slotIcon(name: string, size: number) {
  return <ContributionIcon name={name} size={size} />;
}

function railSlotIcon(name: string, size: number) {
  return <ContributionIcon name={name} size={size} />;
}

/** The top bar's buttons of extensions; the others are in its "More…" menu. */
const TOOLBAR_BUTTONS = 4;

/**
 * The items of `slot` to show, in their order (`order`, smaller first; the extensions' own order
 * after that): none of an extension that is off or excluded here, only the built-ins' in
 * Restricted mode, and no more than the place takes.
 */
export function selectSlotItems(
  all: readonly ExtensionContributionDto[],
  slot: ContributionSlot,
  options: {
    extensions: readonly ExtensionSummary[];
    restrictedMode: boolean;
    excludeExtensions?: readonly string[];
  },
): ExtensionContributionDto[] {
  const disabled = new Set<string>();
  const builtIn = new Set<string>();
  for (const ext of options.extensions) {
    const id = canonicalExtensionId(ext.id);
    if (ext.builtIn) builtIn.add(id);
    if (!ext.enabled) disabled.add(id);
  }
  const excluded = new Set((options.excludeExtensions ?? []).map(canonicalExtensionId));
  const limit = SLOT_LIMITS[slot] ?? DEFAULT_SLOT_LIMIT;
  const perExtension = new Map<string, number>();
  const out: ExtensionContributionDto[] = [];
  const sorted = all
    .map((item, index) => ({ item, index }))
    .filter(({ item }) => {
      if (!matchesSlot(item.slot, slot)) return false;
      const id = canonicalExtensionId(item.extension);
      if (disabled.has(id) || excluded.has(id)) return false;
      return !options.restrictedMode || builtIn.has(id);
    })
    .sort((a, b) => (a.item.order ?? 100) - (b.item.order ?? 100) || a.index - b.index);
  for (const { item } of sorted) {
    if (out.length >= limit.total) break;
    const id = canonicalExtensionId(item.extension);
    const count = perExtension.get(id) ?? 0;
    if (count >= limit.perExtension) continue;
    perExtension.set(id, count + 1);
    out.push(item);
  }
  return out;
}

/** The items of `slot` the app shows now (`selectSlotItems` over the store). */
export function useSlotItems(
  slot: ContributionSlot,
  excludeExtensions?: readonly string[],
): ExtensionContributionDto[] {
  const all = useAppStore((s) => s.extensionContributions);
  const extensions = useAppStore((s) => s.extensions);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const excludeKey = (excludeExtensions ?? []).join('\n');
  return useMemo(
    () =>
      selectSlotItems(all, slot, {
        extensions,
        restrictedMode,
        excludeExtensions: excludeKey ? excludeKey.split('\n') : [],
      }),
    [all, slot, extensions, restrictedMode, excludeKey],
  );
}

/** A folder row's path from the notebook's root (`ctx.path`): "" for the root's "Pages". */
export function treeFolderPath(folder: Pick<TreeFolder, 'id' | 'systemKind'>): string {
  return folder.systemKind === 'pages' ? '' : folder.id;
}

/**
 * What the keyboard's toolbar gives an item: the page and line of the block being edited in
 * `field` (from the outliner around it) and the text selected in it.
 */
export function editedBlockContext(field: HTMLInputElement | HTMLTextAreaElement | null): ContributionContext {
  if (!field) return {};
  const page = field.closest<HTMLElement>('[data-outliner-page]')?.dataset.outlinerPage;
  const rawLine = field.closest<HTMLElement>('[data-block-line]')?.dataset.blockLine;
  const line = rawLine !== undefined && /^\d+$/.test(rawLine) ? Number(rawLine) : undefined;
  const start = field.selectionStart ?? 0;
  const end = field.selectionEnd ?? start;
  const selection = end > start ? field.value.slice(start, end) : '';
  return {
    ...(page ? { pagePath: page } : {}),
    ...(page && line !== undefined ? { line } : {}),
    ...(selection ? { selection } : {}),
  };
}

/** The key an item is known by in a place (its extension and its id). */
export function contributionKey(item: Pick<ExtensionContributionDto, 'extension' | 'id'>): string {
  return `${item.extension}:${item.id}`;
}

/**
 * Runs an item with what its place gives it (`ContributionContext`); one run of an item at a
 * time. Resolves with the Markdown an `insert` item writes, else null.
 */
export function useContributionRunner(): {
  busyKey: string | null;
  run: (item: ExtensionContributionDto, context?: ContributionContext) => Promise<string | null>;
} {
  const activate = useAppStore((s) => s.activateExtensionContribution);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const run = useCallback(
    async (item: ExtensionContributionDto, context?: ContributionContext) => {
      const key = contributionKey(item);
      setBusyKey(key);
      try {
        return await activate(item, context);
      } finally {
        setBusyKey((current) => (current === key ? null : current));
      }
    },
    [activate],
  );
  return { busyKey, run };
}

export interface ExtensionSlotProps {
  slot: ContributionSlot;
  collapsed?: boolean;
  inRail?: boolean;
  /** Canonical extension IDs whose contributions are suppressed here (e.g. deduplicated native rail destinations). */
  excludeExtensions?: readonly string[];
  describedById?: string;
  activeTipId?: string | null;
  onRailItemFocus?: (id: string, label: string, anchor: HTMLElement) => void;
  onRailItemBlur?: (id: string) => void;
  onRailItemPointerEnter?: (id: string, label: string, anchor: HTMLElement) => void;
  onRailItemPointerLeave?: (id: string) => void;
  pagePath?: string;
  line?: number;
  /** What the place gives an item's command beyond `pagePath` and `line` (`ContributionContext`). */
  context?: ContributionContext;
  /** Like `context`, read when the item is used (the editor's block and selection of that moment). */
  getContext?: () => ContributionContext;
  onInsertText?: (text: string) => void;
  onAfterRun?: () => void;
}

export function ExtensionSlot({
  slot,
  collapsed = false,
  inRail = false,
  excludeExtensions,
  describedById,
  activeTipId,
  onRailItemFocus,
  onRailItemBlur,
  onRailItemPointerEnter,
  onRailItemPointerLeave,
  pagePath,
  line,
  context,
  getContext,
  onInsertText,
  onAfterRun,
}: ExtensionSlotProps) {
  const { t } = useI18n();
  const items = useSlotItems(slot, excludeExtensions);
  const { busyKey, run } = useContributionRunner();
  const [expanded, setExpanded] = useState(false);
  const [moreAnchor, setMoreAnchor] = useState<HTMLElement | null>(null);

  if (items.length === 0) return null;

  const limit =
    slot === 'sidebar'
      ? 6
      : slot === 'mobileBar' || slot === 'keyboardToolbar'
        ? 12
        : slot === 'page.header' || slot === 'page.footer'
          ? 12
          : slot === 'agents.composer.controls'
            ? 6
            : slot === 'agents.composer.below'
              ? 4
              : slot === 'statusbar' || slot === 'toolbar'
                ? 4
                : 5;
  const visible = expanded ? items : items.slice(0, limit);
  const hasMore = !expanded && items.length > limit;

  const runItem = async (item: ExtensionContributionDto) => {
    if (busyKey === contributionKey(item)) return;
    const inserted = await run(item, {
      ...context,
      ...(pagePath ? { pagePath } : {}),
      ...(line !== undefined ? { line } : {}),
      ...getContext?.(),
    });
    if (inserted && onInsertText) {
      onInsertText(inserted);
    }
    onAfterRun?.();
  };

  if (
    slot === 'page.header' ||
    slot === 'page.footer' ||
    slot === 'agents.composer.controls' ||
    slot === 'agents.composer.below'
  ) {
    const slotClass =
      slot === 'page.header'
        ? 'ext-slot--page-header'
        : slot === 'page.footer'
          ? 'ext-slot--page-footer'
          : slot === 'agents.composer.controls'
            ? 'ext-slot--composer-controls'
            : 'ext-slot--composer-below';
    const variant = slot === 'agents.composer.below' ? 'secondary' : 'ghost';
    return (
      <div
        className={`ext-slot-list ${slotClass}`}
        role="group"
        aria-label={t('extSlotMenuGroup')}
        data-slot={slot}
        data-testid={`ext-contrib-${slot}`}
      >
        {visible.map((item) => {
          const key = contributionKey(item);
          const isBusy = busyKey === key;
          const tip = item.title || item.label;
          return (
            <Tooltip key={key} label={tip}>
              <Button
                type="button"
                variant={variant}
                size="sm"
                aria-busy={isBusy}
                aria-label={t('extSlotItemAria', {
                  title: item.label,
                  name: item.extensionTitle,
                })}
                onClick={() => void runItem(item)}
                data-slot={slot}
                data-plugin={item.extension}
                data-plugin-gen={itemGeneration(item)}
                data-testid={`ext-contrib-${slot}-${item.id}`}
                icon={isBusy ? <Spinner size={13} /> : slotIcon(item.icon, 14)}
              >
                {item.label}
              </Button>
            </Tooltip>
          );
        })}
        {hasMore ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={t('extSlotMore')}
            onClick={() => setExpanded(true)}
            data-testid={`ext-contrib-${slot}-more`}
            icon={<MoreHorizontal size={14} aria-hidden="true" />}
          >
            {t('extSlotMore')}
          </Button>
        ) : null}
      </div>
    );
  }

  if (slot === 'mobileBar' || slot === 'keyboardToolbar') {
    // The keyboard's toolbar: an icon each, the label its name and tooltip; a press keeps the
    // caret in the block being edited.
    return (
      <>
        <span className="mobile-keyboard-bar__sep" aria-hidden="true" />
        <div
          className="mobile-keyboard-bar__ext"
          role="group"
          aria-label={t('extSlotMenuGroup')}
          data-slot={slot}
          data-testid={`ext-contrib-${slot}`}
        >
          {items.map((item) => {
            const key = contributionKey(item);
            const isBusy = busyKey === key;
            return (
              <Tooltip key={key} label={item.label}>
                <button
                  type="button"
                  className="mobile-keyboard-bar__icon-btn"
                  aria-busy={isBusy}
                  aria-label={t('extSlotItemAria', {
                    title: item.label,
                    name: item.extensionTitle,
                  })}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => void runItem(item)}
                  data-slot={slot}
                  data-plugin={item.extension}
                  data-plugin-gen={itemGeneration(item)}
                  data-testid={`ext-contrib-${slot}-${item.id}`}
                >
                  {isBusy ? <Spinner size={16} /> : slotIcon(item.icon, 18)}
                </button>
              </Tooltip>
            );
          })}
        </div>
      </>
    );
  }

  if (slot === 'toolbar') {
    // Buttons of the top bar: the icon, the label as name and tooltip; what does not fit is in
    // a menu of its own.
    const shown = items.slice(0, TOOLBAR_BUTTONS);
    const rest = items.slice(TOOLBAR_BUTTONS);
    return (
      <div
        className="m9b-contrib-inline m9b-contrib-inline--toolbar"
        data-slot={slot}
        data-testid="ext-contrib-toolbar"
      >
        {shown.map((item) => {
          const key = contributionKey(item);
          const isBusy = busyKey === key;
          return (
            <Button
              key={key}
              variant="icon"
              aria-busy={isBusy}
              title={item.title || item.label}
              aria-label={t('extSlotItemAria', { title: item.label, name: item.extensionTitle })}
              onClick={() => void runItem(item)}
              data-slot={slot}
              data-plugin={item.extension}
              data-plugin-gen={itemGeneration(item)}
              data-testid={`ext-contrib-toolbar-${item.id}`}
              icon={isBusy ? <Spinner size={14} /> : slotIcon(item.icon, 15)}
            />
          );
        })}
        {rest.length > 0 ? (
          <>
            <Button
              variant="icon"
              aria-label={t('extSlotMore')}
              title={t('extSlotMore')}
              aria-haspopup="menu"
              aria-expanded={moreAnchor !== null}
              onClick={(event) => setMoreAnchor(event.currentTarget)}
              data-testid="ext-contrib-toolbar-more"
              icon={<MoreHorizontal size={15} aria-hidden="true" />}
            />
            <Menu
              open={moreAnchor !== null}
              onClose={() => setMoreAnchor(null)}
              anchor={moreAnchor ? { element: moreAnchor } : null}
              returnFocusTo={moreAnchor}
              aria-label={t('extSlotMenuGroup')}
              entries={contributionMenuEntries(rest, t('extSlotMenuGroup'), (item) => {
                setMoreAnchor(null);
                void runItem(item);
              })}
              itemTestIdPrefix="ext-contrib-toolbar-menu-"
              testId="ext-contrib-toolbar-menu"
            />
          </>
        ) : null}
      </div>
    );
  }

  if (slot === 'statusbar') {
    return (
      <div
        className={`m9b-contrib-inline m9b-contrib-inline--${slot}`}
        data-slot={slot}
        data-testid={`ext-contrib-${slot}`}
      >
        {visible.map((item) => {
          const key = `${item.extension}:${item.id}`;
          const isBusy = busyKey === key;
          return (
            <button
              key={key}
              type="button"
              className={slot === 'statusbar' ? 'shell-statusbar__item' : 'm9b-contrib-pill'}
              aria-busy={isBusy}
              title={item.title || item.label}
              aria-label={t('extSlotItemAria', {
                title: item.label,
                name: item.extensionTitle,
              })}
              onClick={() => void runItem(item)}
              data-slot={slot}
              data-plugin={item.extension}
              data-plugin-gen={itemGeneration(item)}
              data-testid={`ext-contrib-${slot}-${item.id}`}
            >
              {isBusy ? <Spinner size={12} /> : slotIcon(item.icon, 13)}
              <span>{item.label}</span>
            </button>
          );
        })}
      </div>
    );
  }

  if (
    slot === 'pageMenu' ||
    slot === 'blockMenu' ||
    slot === 'tabMenu' ||
    slot === 'folderMenu' ||
    slot === 'share' ||
    slot === 'slash'
  ) {
    return (
      <div data-slot={slot} data-testid={`ext-contrib-${slot}`}>
        <div className="m9b-contrib-divider" aria-hidden="true" />
        {visible.map((item) => {
          const key = `${item.extension}:${item.id}`;
          const isBusy = busyKey === key;
          return (
            <button
              key={key}
              type="button"
              role="menuitem"
              className="m9b-contrib"
              aria-busy={isBusy}
              onClick={() => void runItem(item)}
              data-slot={slot}
              data-plugin={item.extension}
              data-plugin-gen={itemGeneration(item)}
              data-testid={`ext-contrib-${slot}-${item.id}`}
            >
              {isBusy ? <Spinner size={14} /> : slotIcon(item.icon, 15)}
              <span className="m9b-contrib__title">{item.label}</span>
              <span className="m9b-contrib__hint">{item.extensionTitle}</span>
            </button>
          );
        })}
        {hasMore ? (
          <button
            type="button"
            role="menuitem"
            className="m9b-contrib"
            onClick={() => setExpanded(true)}
            data-testid={`ext-contrib-${slot}-more`}
          >
            <MoreHorizontal size={15} />
            <span className="m9b-contrib__title">{t('extSlotMore')}</span>
          </button>
        ) : null}
      </div>
    );
  }

  if (slot === 'sidebar' && inRail) {
    return (
      <div
        className="m9b-contrib-section m9b-contrib-section--rail"
        data-slot={slot}
        data-testid={`ext-contrib-${slot}`}
      >
        <div className="m9b-contrib-section__divider" aria-hidden="true" />
        <div className="m9b-contrib-section__group">
          {visible.map((item) => {
            const key = `${item.extension}:${item.id}`;
            const tipId = `contrib:${key}`;
            const isBusy = busyKey === key;
            return (
              <button
                key={key}
                type="button"
                className="shell-rail__item m9b-contrib"
                aria-label={t('extSlotItemAria', {
                  title: item.label,
                  name: item.extensionTitle,
                })}
                aria-busy={isBusy}
                aria-describedby={activeTipId === tipId ? describedById : undefined}
                onClick={() => void runItem(item)}
                onFocus={(e) => onRailItemFocus?.(tipId, item.label, e.currentTarget)}
                onBlur={() => onRailItemBlur?.(tipId)}
                onPointerEnter={(e) =>
                  onRailItemPointerEnter?.(tipId, item.label, e.currentTarget)
                }
                onPointerLeave={() => onRailItemPointerLeave?.(tipId)}
                data-slot={slot}
                data-plugin={item.extension}
                data-plugin-gen={itemGeneration(item)}
                data-testid={`ext-contrib-${slot}-${item.id}`}
              >
                <span className="shell-rail__icon">
                  {isBusy ? <Spinner size={16} /> : railSlotIcon(item.icon, 19)}
                </span>
                <span className="shell-rail__label">{item.label}</span>
              </button>
            );
          })}
          {hasMore ? (
            <button
              type="button"
              className="shell-rail__item m9b-contrib"
              aria-label={t('extSlotMore')}
              onClick={() => setExpanded(true)}
              data-testid={`ext-contrib-${slot}-more`}
            >
              <span className="shell-rail__icon">
                <MoreHorizontal size={18} strokeWidth={1.85} aria-hidden="true" />
              </span>
              <span className="shell-rail__label">{t('extSlotMore')}</span>
            </button>
          ) : null}
        </div>
      </div>
    );
  }

  // `sidebar` / `bottomNav` slot (standalone outside desktop rail)
  return (
    <div className="m9b-contrib-section" data-slot={slot} data-testid={`ext-contrib-${slot}`}>
      {!collapsed ? (
        <div className="m9b-contrib-section__title">{t('extSlotSidebarTitle')}</div>
      ) : null}
      {visible.map((item) => {
        const key = `${item.extension}:${item.id}`;
        const isBusy = busyKey === key;
        return (
          <button
            key={key}
            type="button"
            className={`m9b-contrib ${collapsed ? 'm9b-contrib--collapsed' : ''}`.trim()}
            title={t('extSlotItemAria', { title: item.label, name: item.extensionTitle })}
            aria-label={t('extSlotItemAria', { title: item.label, name: item.extensionTitle })}
            aria-busy={isBusy}
            onClick={() => void runItem(item)}
            data-slot={slot}
            data-plugin={item.extension}
            data-plugin-gen={itemGeneration(item)}
            data-testid={`ext-contrib-${slot}-${item.id}`}
          >
            {isBusy ? <Spinner size={16} /> : slotIcon(item.icon, 17)}
            {!collapsed ? <span className="m9b-contrib__title">{item.label}</span> : null}
          </button>
        );
      })}
      {hasMore && !collapsed ? (
        <button
          type="button"
          className="m9b-contrib"
          onClick={() => setExpanded(true)}
          data-testid={`ext-contrib-${slot}-more`}
        >
          <MoreHorizontal size={16} />
          <span className="m9b-contrib__title">{t('extSlotMore')}</span>
        </button>
      ) : null}
    </div>
  );
}

/**
 * The items of a menu's slot as a group of that menu ("Extensions"), each run with what `run`
 * gives it; nothing when no extension adds one.
 */
export function contributionMenuEntries(
  items: readonly ExtensionContributionDto[],
  label: string,
  run: (item: ExtensionContributionDto) => void,
): MenuEntry[] {
  if (items.length === 0) return [];
  return [
    {
      kind: 'group',
      id: 'ext-items',
      label,
      entries: items.map((item) => ({
        id: `ext-${item.extension}-${item.id}`,
        label: item.label,
        icon: <ContributionIcon name={item.icon} size={15} />,
        run: () => run(item),
      })),
    },
  ];
}

/** Backwards-compatible alias for existing callers and tests. */
export const ShellContributionItems = ExtensionSlot;
