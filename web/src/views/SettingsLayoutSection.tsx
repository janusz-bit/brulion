import {
  BookOpen,
  Calendar,
  CheckSquare,
  ChevronRight,
  Clock,
  Copy,
  Dumbbell,
  FileText,
  Flame,
  GitFork,
  Hash,
  Info,
  Layers,
  MoreHorizontal,
  Search,
  Settings,
  Star,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { Button } from '@/components';
import type { TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import type { LayoutItemDto, UiLayoutPatch } from '@/rpc';
import { getBottomNavCandidateIds } from '@/shell/destinations';
import { useAppStore } from '@/store/appStore';
import {
  InlineConfirm,
  ReorderList,
  SettingsCard,
  SettingsSaveStatus,
  SettingsSwitchRow,
  type ReorderItemEntry,
  type SaveStatusState,
} from './SettingsM7Primitives';

/** The top bar's "More" menu entries (`brulion-uilayout`'s "more" vocabulary) and their labels. */
const MORE_LABEL_KEYS: Record<string, TranslationKey> = {
  favorite: 'layoutSetMoreFavorite',
  rename: 'layoutSetMoreRename',
  move: 'layoutSetMoreMove',
  history: 'layoutSetMoreHistory',
  find: 'layoutSetMoreFind',
  replace: 'layoutSetMoreReplace',
  newTab: 'layoutSetMoreNewTab',
  newWindow: 'layoutSetMoreNewWindow',
  splitView: 'layoutSetMoreSplitView',
  sidePanel: 'layoutSetMoreSidePanel',
  otherApp: 'layoutSetMoreOtherApp',
  reveal: 'layoutSetMoreReveal',
  qrCode: 'layoutSetMoreQrCode',
  pictureText: 'layoutSetMorePictureText',
  addProperty: 'layoutSetMoreAddProperty',
  ignoreTasks: 'layoutSetMoreIgnoreTasks',
  noteMode: 'layoutSetMoreNoteMode',
  noteOptions: 'layoutSetMoreNoteOptions',
  notifications: 'layoutSetMoreNotifications',
  importNotes: 'layoutSetMoreImportNotes',
  trash: 'layoutSetMoreTrash',
};

/** A readable label for an entry this build has no translation for: "someNewEntry" → "Some new entry". */
export function humanizeLayoutId(id: string): string {
  const words = id
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/[-_]+/g, ' ')
    .trim()
    .toLowerCase();
  return words.length > 0 ? words.charAt(0).toUpperCase() + words.slice(1) : id;
}

function moveArrayItem<T>(list: T[], index: number, direction: 'up' | 'down'): T[] {
  const target = direction === 'up' ? index - 1 : index + 1;
  if (target < 0 || target >= list.length) return list;
  const copy = [...list];
  const [moved] = copy.splice(index, 1);
  if (moved !== undefined) {
    copy.splice(target, 0, moved);
  }
  return copy;
}

export function SettingsLayoutSection({
  isRowHighlighted,
}: {
  isRowHighlighted?: (section: 'layout', rowId: string) => boolean;
}) {
  const { t } = useI18n();
  const uiLayout = useAppStore((s) => s.uiLayout);
  const extensions = useAppStore((s) => s.extensions);
  const platform = useAppStore((s) => s.platform);
  const loadUiLayout = useAppStore((s) => s.loadUiLayout);
  const updateUiLayout = useAppStore((s) => s.updateUiLayout);
  const resetUiLayout = useAppStore((s) => s.resetUiLayout);
  const pushToast = useAppStore((s) => s.pushToast);

  const [saveStatus, setSaveStatus] = useState<SaveStatusState>('idle');
  const [confirmReset, setConfirmReset] = useState(false);
  const lastPatchRef = useRef<UiLayoutPatch | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (!uiLayout) {
      void loadUiLayout();
    }
  }, [uiLayout, loadUiLayout]);

  useEffect(() => {
    return () => {
      if (timerRef.current) clearTimeout(timerRef.current);
    };
  }, []);

  const persistPatch = useCallback(
    async (patch: UiLayoutPatch) => {
      lastPatchRef.current = patch;
      setSaveStatus('saving');
      if (timerRef.current) clearTimeout(timerRef.current);
      try {
        await updateUiLayout(patch);
        setSaveStatus('saved');
        timerRef.current = setTimeout(() => setSaveStatus('idle'), 2000);
      } catch {
        setSaveStatus('error');
      }
    },
    [updateUiLayout],
  );

  const labelAndIconFor = (id: string): { label: string; icon: ReactNode } => {
    switch (id) {
      case 'journals':
        return { label: t('navJournal'), icon: <BookOpen size={15} /> };
      case 'calendar':
        return { label: t('navCalendar'), icon: <Calendar size={15} /> };
      case 'tasks':
        return { label: t('navTasks'), icon: <CheckSquare size={15} /> };
      case 'habits':
        return { label: t('navHabits'), icon: <Flame size={15} /> };
      case 'gym':
        return { label: t('navGym'), icon: <Dumbbell size={15} /> };
      case 'flashcards':
        return { label: t('navFlashcards'), icon: <Layers size={15} /> };
      case 'allPages':
        return { label: t('navAllPages'), icon: <FileText size={15} /> };
      case 'tags':
        return { label: t('navTags'), icon: <Hash size={15} /> };
      case 'graph':
        return { label: t('navGraph'), icon: <GitFork size={15} /> };
      case 'search':
        return { label: t('navSearch'), icon: <Search size={15} /> };
      case 'settings':
        return { label: t('navSettings'), icon: <Settings size={15} /> };
      case 'pages':
        return { label: t('layoutSetPanelPages'), icon: <FileText size={15} /> };
      case 'favorites':
        return { label: t('layoutSetPanelFavorites'), icon: <Star size={15} /> };
      case 'recent':
        return { label: t('layoutSetPanelRecent'), icon: <Clock size={15} /> };
      default:
        return { label: id, icon: <MoreHorizontal size={15} /> };
    }
  };

  if (!uiLayout) {
    return <div className="sheet-list" data-testid="settings-section-layout" />;
  }

  const maxBottom = uiLayout.maxBottomTabs || 5;
  const activeBottomCount = uiLayout.bottomNavTabs.length;
  const atBottomLimit = activeBottomCount >= maxBottom;
  const atBottomMin = activeBottomCount <= 1;

  // Build ordered rail entries (appending locked 'settings' at the end).
  const railEntries: ReorderItemEntry[] = [
    ...uiLayout.railItems.map((item, idx) => {
      const meta = labelAndIconFor(item.id);
      return {
        id: item.id,
        label: meta.label,
        icon: meta.icon,
        visible: item.visible,
        disableMoveDown: idx === uiLayout.railItems.length - 1,
      };
    }),
    {
      id: 'settings',
      label: t('navSettings'),
      icon: <Settings size={15} />,
      visible: true,
      locked: true,
      disableMove: true,
    },
  ];

  // Build ordered sidebar section entries.
  const panelEntries: ReorderItemEntry[] = uiLayout.sidebarSections.map((item) => {
    const meta = labelAndIconFor(item.id);
    return { id: item.id, label: meta.label, icon: meta.icon, visible: item.visible };
  });

  // Build ordered mobile bottom bar entries (active tabs first in order, then inactive).
  const bottomCandidates = getBottomNavCandidateIds({ extensions, platform });
  const orderedBottomIds = [
    ...uiLayout.bottomNavTabs.filter((id) => bottomCandidates.includes(id)),
    ...bottomCandidates.filter((id) => !uiLayout.bottomNavTabs.includes(id)),
  ];
  const bottomEntries: ReorderItemEntry[] = orderedBottomIds.map((id) => {
    const activeIdx = uiLayout.bottomNavTabs.indexOf(id);
    const active = activeIdx >= 0;
    const meta = labelAndIconFor(id);
    return {
      id,
      label: meta.label,
      icon: meta.icon,
      visible: active,
      disableToggle: (!active && atBottomLimit) || (active && atBottomMin),
      disableMove: !active,
      disableMoveDown: active && activeIdx === uiLayout.bottomNavTabs.length - 1,
    };
  });

  const moreLabelFor = (id: string): string => {
    const key = MORE_LABEL_KEYS[id];
    return key ? t(key) : humanizeLayoutId(id);
  };

  // Build More menu entries.
  const moreEntries: ReorderItemEntry[] = uiLayout.availableMoreIds.map((id) => ({
    id,
    label: moreLabelFor(id),
    icon: <MoreHorizontal size={15} />,
    visible: !uiLayout.moreHidden.includes(id),
  }));

  const handleMoveRail = (id: string, dir: 'up' | 'down') => {
    const idx = uiLayout.railItems.findIndex((x) => x.id === id);
    if (idx < 0) return;
    const next: LayoutItemDto[] = moveArrayItem(uiLayout.railItems, idx, dir);
    void persistPatch({ railItems: next });
  };

  const handleToggleRail = (id: string, visible: boolean) => {
    const next = uiLayout.railItems.map((x) => (x.id === id ? { ...x, visible } : x));
    void persistPatch({ railItems: next });
  };

  const handleMovePanel = (id: string, dir: 'up' | 'down') => {
    const idx = uiLayout.sidebarSections.findIndex((x) => x.id === id);
    if (idx < 0) return;
    void persistPatch({ sidebarSections: moveArrayItem(uiLayout.sidebarSections, idx, dir) });
  };

  const handleTogglePanel = (id: string, visible: boolean) => {
    const next = uiLayout.sidebarSections.map((x) => (x.id === id ? { ...x, visible } : x));
    void persistPatch({ sidebarSections: next });
  };

  const handleMoveBottom = (id: string, dir: 'up' | 'down') => {
    const activeIdx = uiLayout.bottomNavTabs.indexOf(id);
    if (activeIdx < 0) return;
    const next = moveArrayItem(uiLayout.bottomNavTabs, activeIdx, dir);
    void persistPatch({ bottomNavTabs: next });
  };

  const handleToggleBottom = (id: string, visible: boolean) => {
    if (visible) {
      if (uiLayout.bottomNavTabs.length >= maxBottom) return;
      void persistPatch({ bottomNavTabs: [...uiLayout.bottomNavTabs, id] });
    } else {
      if (uiLayout.bottomNavTabs.length <= 1) return;
      void persistPatch({
        bottomNavTabs: uiLayout.bottomNavTabs.filter((x) => x !== id),
      });
    }
  };

  const handleToggleMore = (id: string, visible: boolean) => {
    const nextHidden = visible
      ? uiLayout.moreHidden.filter((x) => x !== id)
      : Array.from(new Set([...uiLayout.moreHidden, id]));
    void persistPatch({ moreHidden: nextHidden });
  };

  const handleCopyDsl = () => {
    if (typeof navigator !== 'undefined' && navigator.clipboard) {
      void navigator.clipboard.writeText(uiLayout.dslText).catch(() => {});
    }
    pushToast({
      id: `layout-dsl-copy-${Date.now()}`,
      message: t('commonCopied'),
      tone: 'neutral',
    });
  };

  return (
    <div className="sheet-list" data-testid="settings-section-layout">
      <div className="sp-section-head">
        <h1 className="view-title settings-section-title">{t('settingsSectionLayout')}</h1>
        <SettingsSaveStatus
          status={saveStatus}
          testId="settings-layout-status"
          onRetry={() => {
            if (lastPatchRef.current) void persistPatch(lastPatchRef.current);
          }}
        />
      </div>
      <p className="settings-intro">{t('layoutSetIntro')}</p>

      <div className="sp-stack">
        {/* General */}
        <SettingsCard title={t('layoutSetGeneralTitle')}>
          <SettingsSwitchRow
            title={t('layoutSetSidebarHidden')}
            checked={uiLayout.sidebarHidden}
            testId="settings-layout-toggle-sidebarHidden"
            highlighted={isRowHighlighted?.('layout', 'layout-general')}
            onChange={(next) => void persistPatch({ sidebarHidden: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('layoutSetRailExpands')}
            checked={uiLayout.railExpands}
            testId="settings-layout-toggle-railExpands"
            onChange={(next) => void persistPatch({ railExpands: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('layoutSetTabBar')}
            checked={uiLayout.tabBar}
            testId="settings-layout-toggle-tabBar"
            onChange={(next) => void persistPatch({ tabBar: next })}
          />
          <div className="sheet-divider" />
          <SettingsSwitchRow
            title={t('layoutSetFollowsNotebook')}
            description={t('layoutSetFollowsNotebookDesc')}
            checked={uiLayout.layoutFollowsNotebook}
            testId="settings-layout-toggle-layoutFollowsNotebook"
            onChange={(next) => void persistPatch({ layoutFollowsNotebook: next })}
          />
        </SettingsCard>

        {uiLayout.layoutFollowsNotebook ? (
          <div className="sp-note">
            <Info size={16} aria-hidden="true" />
            <span>{t('layoutSetFollowsNote')}</span>
          </div>
        ) : null}

        {/* Navigation rail */}
        <SettingsCard title={t('layoutSetRailTitle')}>
          <ReorderList
            items={railEntries}
            ariaLabel={t('layoutSetRailTitle')}
            testIdPrefix="settings-layout-rail-item"
            onMove={handleMoveRail}
            onToggle={handleToggleRail}
          />
        </SettingsCard>

        {/* Sidebar sections */}
        <SettingsCard title={t('layoutSetPanelTitle')}>
          <ReorderList
            items={panelEntries}
            ariaLabel={t('layoutSetPanelTitle')}
            testIdPrefix="settings-layout-panel-item"
            onMove={handleMovePanel}
            onToggle={handleTogglePanel}
          />
        </SettingsCard>

        {/* Mobile bottom bar */}
        <SettingsCard
          title={t('layoutSetBottomTitle')}
          headerRight={
            <span
              className="sp-count"
              aria-live="polite"
              aria-label={t('layoutSetBottomCountAria', { count: activeBottomCount, max: maxBottom })}
              data-testid="settings-layout-bottom-count"
            >
              {t('layoutSetBottomCount', { count: activeBottomCount, max: maxBottom })}
            </span>
          }
        >
          <ReorderList
            items={bottomEntries}
            ariaLabel={t('layoutSetBottomTitle')}
            testIdPrefix="settings-layout-bottom-item"
            onMove={handleMoveBottom}
            onToggle={handleToggleBottom}
          />
          {atBottomLimit ? (
            <p className="sp-hint" data-testid="settings-layout-bottom-limit">
              {t('layoutSetBottomLimit', { max: maxBottom })}
            </p>
          ) : atBottomMin ? (
            <p className="sp-hint">{t('layoutSetBottomMin')}</p>
          ) : null}
        </SettingsCard>

        {/* More menu */}
        <SettingsCard title={t('layoutSetMoreTitle')}>
          <ReorderList
            items={moreEntries}
            ariaLabel={t('layoutSetMoreTitle')}
            testIdPrefix="settings-layout-more-item"
            onToggle={handleToggleMore}
          />
        </SettingsCard>

        {/* brulion-layout DSL preview */}
        <SettingsCard title={t('layoutSetDslTitle')}>
          <details className="sp-details">
            <summary className="sp-details__summary">
              <ChevronRight size={15} className="sp-details__chevron" aria-hidden="true" />
              <span>{t('layoutSetDslTitle')}</span>
            </summary>
            <div className="sp-details__body">
              <pre
                className="sp-code"
                tabIndex={0}
                aria-label={t('layoutSetDslAria')}
                data-testid="settings-layout-dsl-preview"
              >
                {uiLayout.dslText}
              </pre>
              <div>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  icon={<Copy size={13} />}
                  data-testid="settings-layout-dsl-copy"
                  onClick={handleCopyDsl}
                >
                  {t('layoutSetDslCopy')}
                </Button>
              </div>
            </div>
          </details>
        </SettingsCard>

        {/* Reset */}
        <div className="sheet-row sp-row">
          <div>
            <div className="settings-field-title">{t('layoutSetReset')}</div>
          </div>
          <div className="sp-row__control">
            {confirmReset ? (
              <InlineConfirm
                prompt={t('layoutSetResetConfirm')}
                confirmLabel={t('settingsConfirmReset')}
                testId="settings-layout-reset-confirm"
                onConfirm={() => {
                  setConfirmReset(false);
                  void resetUiLayout().then(() => {
                    pushToast({
                      id: `layout-reset-${Date.now()}`,
                      message: t('layoutSetResetDone'),
                      tone: 'neutral',
                    });
                  });
                }}
                onCancel={() => setConfirmReset(false)}
              />
            ) : (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="settings-layout-reset-btn"
                onClick={() => setConfirmReset(true)}
              >
                {t('layoutSetReset')}
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
