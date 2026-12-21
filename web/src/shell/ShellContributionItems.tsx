import { Dumbbell, Flame, Layers, MoreHorizontal, Puzzle, Sparkles } from 'lucide-react';
import { useState } from 'react';
import { BRULION_ICONS, BrulionIcon, Spinner, type BrulionIconName } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ExtensionContributionDto } from '@/rpc';
import { canonicalExtensionId } from '@/shell/destinations';
import { useAppStore } from '@/store/appStore';

/**
 * All 11 documented UI contribution slots (`docs/EXTENSIONS.md` + `mobileBar` alias for
 * `keyboardToolbar`) rendered through one unified `<ExtensionSlot>` component.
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
  | 'share';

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

function slotIcon(name: string, size: number) {
  switch (name) {
    case 'dumbbell':
      return <Dumbbell size={size} />;
    case 'flame':
      return <Flame size={size} />;
    case 'layers':
      return <Layers size={size} />;
    case 'sparkles':
      return <Sparkles size={size} />;
    default:
      return <Puzzle size={size} />;
  }
}

function railSlotIcon(name: string, size: number) {
  const safeName: BrulionIconName = name in BRULION_ICONS ? (name as BrulionIconName) : 'puzzle';
  return <BrulionIcon name={safeName} size={size} strokeWidth={1.85} />;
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
  onInsertText,
  onAfterRun,
}: ExtensionSlotProps) {
  const { t } = useI18n();
  const allContributions = useAppStore((s) => s.extensionContributions);
  const extensions = useAppStore((s) => s.extensions);
  const restrictedMode = useAppStore((s) => s.restrictedMode);
  const activateExtensionContribution = useAppStore((s) => s.activateExtensionContribution);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [expanded, setExpanded] = useState(false);

  const disabledExtensions = new Set<string>();
  const builtInIds = new Set<string>();
  for (const ext of extensions) {
    const cid = canonicalExtensionId(ext.id);
    if (ext.builtIn) builtInIds.add(cid);
    if (!ext.enabled) disabledExtensions.add(cid);
  }

  const excludedSet = new Set(
    (excludeExtensions ?? []).map((extId) => canonicalExtensionId(extId)),
  );

  const items = allContributions
    .filter((item) => {
      if (!matchesSlot(item.slot, slot)) return false;
      const cid = canonicalExtensionId(item.extension);
      if (disabledExtensions.has(cid)) return false;
      if (excludedSet.has(cid)) return false;
      if (restrictedMode && !builtInIds.has(cid)) return false;
      return true;
    })
    .sort((a, b) => (a.order ?? 100) - (b.order ?? 100));

  if (items.length === 0) return null;

  const limit =
    slot === 'sidebar'
      ? 6
      : slot === 'mobileBar' || slot === 'keyboardToolbar'
        ? 12
        : slot === 'statusbar' || slot === 'toolbar'
          ? 4
          : 5;
  const visible = expanded ? items : items.slice(0, limit);
  const hasMore = !expanded && items.length > limit;

  const runItem = async (item: ExtensionContributionDto) => {
    const key = `${item.extension}:${item.id}`;
    if (busyKey === key) return;
    setBusyKey(key);
    try {
      const inserted = await activateExtensionContribution(item, {
        ...(pagePath ? { pagePath } : {}),
        ...(line !== undefined ? { line } : {}),
      });
      if (inserted && onInsertText) {
        onInsertText(inserted);
      }
      onAfterRun?.();
    } finally {
      setBusyKey(null);
    }
  };

  if (slot === 'mobileBar' || slot === 'keyboardToolbar') {
    return (
      <>
        <span className="m9b-contrib-sep" aria-hidden="true" />
        <div
          style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
          data-testid={`ext-contrib-${slot}`}
        >
          {visible.map((item) => {
            const key = `${item.extension}:${item.id}`;
            const isBusy = busyKey === key;
            return (
              <button
                key={key}
                type="button"
                className="m9b-contrib-pill"
                aria-busy={isBusy}
                aria-label={t('extSlotItemAria', {
                  title: item.label,
                  name: item.extensionTitle,
                })}
                onClick={() => void runItem(item)}
                data-testid={`ext-contrib-${slot}-${item.id}`}
              >
                {isBusy ? <Spinner size={14} /> : slotIcon(item.icon, 15)}
                <span>{item.label}</span>
              </button>
            );
          })}
        </div>
      </>
    );
  }

  if (slot === 'statusbar' || slot === 'toolbar') {
    return (
      <div
        className={`m9b-contrib-inline m9b-contrib-inline--${slot}`}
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
      <div data-testid={`ext-contrib-${slot}`}>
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
    <div className="m9b-contrib-section" data-testid={`ext-contrib-${slot}`}>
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

/** Backwards-compatible alias for existing callers and tests. */
export const ShellContributionItems = ExtensionSlot;
