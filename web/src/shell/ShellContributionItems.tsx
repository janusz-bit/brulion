import { Dumbbell, Flame, Layers, MoreHorizontal, Puzzle, Sparkles } from 'lucide-react';
import { useState } from 'react';
import { Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ExtensionContributionDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export type ContributionSlot = 'sidebar' | 'pageMenu' | 'blockMenu' | 'mobileBar';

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

function canonicalContributionExtensionId(raw: string): string {
  switch (raw.trim()) {
    case 'ext-gym':
    case 'gym':
      return 'silownia';
    case 'ext-habits':
    case 'habits':
      return 'nawyki';
    case 'ext-flashcards':
    case 'flashcards':
      return 'fiszki';
    case 'ext-assistant':
    case 'assistant':
      return 'asystent';
    default:
      return raw.trim();
  }
}

export function ShellContributionItems({
  slot,
  collapsed = false,
  pagePath,
  line,
  onInsertText,
  onAfterRun,
}: {
  slot: ContributionSlot;
  collapsed?: boolean;
  pagePath?: string;
  line?: number;
  onInsertText?: (text: string) => void;
  onAfterRun?: () => void;
}) {
  const { t } = useI18n();
  const allContributions = useAppStore((s) => s.extensionContributions);
  const extensions = useAppStore((s) => s.extensions);
  const activateExtensionContribution = useAppStore((s) => s.activateExtensionContribution);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [expanded, setExpanded] = useState(false);

  const disabledExtensions = new Set<string>();
  for (const ext of extensions) {
    if (!ext.enabled) {
      disabledExtensions.add(canonicalContributionExtensionId(ext.id));
    }
  }

  const items = allContributions.filter(
    (item) =>
      item.slot === slot && !disabledExtensions.has(canonicalContributionExtensionId(item.extension)),
  );
  if (items.length === 0) return null;

  const limit = slot === 'sidebar' ? 6 : slot === 'mobileBar' ? 12 : 5;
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

  if (slot === 'mobileBar') {
    return (
      <>
        <span className="m9b-contrib-sep" aria-hidden="true" />
        <div
          style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}
          data-testid="ext-contrib-mobileBar"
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
                data-testid={`ext-contrib-mobileBar-${item.id}`}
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

  if (slot === 'pageMenu' || slot === 'blockMenu') {
    return (
      <div data-testid={`ext-contrib-${slot}`}>
        <div className="m9b-contrib-divider" role="separator" />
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

  // `sidebar` slot
  return (
    <div className="m9b-contrib-section" data-testid="ext-contrib-sidebar">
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
            data-testid={`ext-contrib-sidebar-${item.id}`}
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
          data-testid="ext-contrib-sidebar-more"
        >
          <MoreHorizontal size={16} />
          <span className="m9b-contrib__title">{t('extSlotMore')}</span>
        </button>
      ) : null}
    </div>
  );
}
