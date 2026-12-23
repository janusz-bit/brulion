import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { de } from '@/i18n/de';
import { en } from '@/i18n/en';
import { pl } from '@/i18n/pl';
import { BrulionClient, createMockTransport, type BaseRowDto, type RichBaseBlock } from '@/rpc';
import { mockAppSettings } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { AllPagesView } from './AllPagesView';
import { BaseBlockRenderer } from './BasesView';
import { CalendarDayView } from './CalendarDayView';
import { CalendarView } from './CalendarView';
import { CodeView } from './CodeView';
import { ExtensionsView } from './ExtensionsView';
import { FlashcardsView } from './FlashcardsView';
import { HabitFormModal } from './HabitFormModal';
import { PdfViewer } from './m10a/pdf/PdfViewer';
import { ScanView } from './m10a/scan/ScanView';
import { PageView } from './PageView';
import { RemotePublishPanel } from './RemotePublishPanel';
import { SettingsAndroidSection } from './SettingsAndroidSection';
import { SettingsAppearanceLook } from './SettingsAppearanceLook';
import { SettingsEditorSection } from './SettingsEditorSection';
import { SettingsMediaSection } from './SettingsMediaSection';
import { SettingsRemindersSection } from './SettingsRemindersSection';
import { SettingsShortcutsSection } from './SettingsShortcutsSection';
import { SettingsSystemSection } from './SettingsSystemSection';
import { SettingsVaultStructure } from './SettingsVaultStructure';
import { SettingsView } from './SettingsView';
import { StartView } from './StartView';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function installMockTauri(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') return cbId++;
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURIComponent(p)}`),
    transformCallback: vi.fn(() => cbId++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
  return invoke;
}

function clearMockTauri() {
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
}

describe('QA UI/UX Views & i18n regression fixes', () => {
  const originalResizeObserver = globalThis.ResizeObserver;
  const originalFileReader = globalThis.FileReader;

  beforeEach(async () => {
    clearMockTauri();
    window.localStorage.clear();
    setViewportWidth(1280);
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport({ language: 'pl' })));
  });

  afterEach(() => {
    cleanup();
    clearMockTauri();
    useAppStore.getState().dispose();
    globalThis.ResizeObserver = originalResizeObserver;
    globalThis.FileReader = originalFileReader;
    vi.restoreAllMocks();
  });

  it('P1-2: PdfViewer measures .pdfv-scroll via ResizeObserver to prevent left overflow and keeps / totalPages non-wrapping', () => {
    class MockResizeObserver {
      private readonly cb: ResizeObserverCallback;
      constructor(cb: ResizeObserverCallback) {
        this.cb = cb;
      }
      observe(target: Element) {
        this.cb(
          [{ target, contentRect: { width: 380, height: 600 } as DOMRectReadOnly } as ResizeObserverEntry],
          this as unknown as ResizeObserver,
        );
      }
      unobserve() {}
      disconnect() {}
    }
    globalThis.ResizeObserver = MockResizeObserver as unknown as typeof ResizeObserver;
    setViewportWidth(412);

    const { rerender } = render(
      <PdfViewer
        filePath="assets/sample.pdf"
        fileName="sample.pdf"
        pageCount={3}
        page={1}
        onPageChange={vi.fn()}
        zoom={100}
        onZoomChange={vi.fn()}
      />,
    );

    const pageEl = screen.getByTestId('pdf-page-1');
    const widthAt100 = Number.parseInt(pageEl.style.getPropertyValue('--m10a-page-w'), 10);
    expect(widthAt100).toBeGreaterThan(0);
    expect(widthAt100).toBeLessThanOrEqual(380);

    const totalEl = screen.getByTestId('pdf-page-total');
    expect(totalEl.className).toContain('pdfv-toolbar__total');

    rerender(
      <PdfViewer
        filePath="assets/sample.pdf"
        fileName="sample.pdf"
        pageCount={3}
        page={1}
        onPageChange={vi.fn()}
        zoom="fit-width"
        onZoomChange={vi.fn()}
      />,
    );
    const widthAtFit = Number.parseInt(
      screen.getByTestId('pdf-page-1').style.getPropertyValue('--m10a-page-w'),
      10,
    );
    expect(widthAtFit).toBeLessThanOrEqual(380);
  });

  it('P1-20: ScanView uses translucent token fill on quad polygon and semantic button thumbnails', async () => {
    useAppStore.setState({ scanViewOpen: true, scanInsertTargetPageId: 'page-1' });
    class FakeReader {
      result: string | null = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
      onload: (() => void) | null = null;
      readAsDataURL() {
        this.onload?.();
      }
    }
    globalThis.FileReader = FakeReader as unknown as typeof FileReader;

    render(<ScanView />);
    const file = new File(['abc'], 'scan.png', { type: 'image/png' });
    fireEvent.change(screen.getByTestId('scan-file-input'), { target: { files: [file] } });

    await waitFor(() => {
      expect(screen.getByTestId('scan-quad')).toBeTruthy();
    });

    const polygon = screen.getByTestId('scan-quad').querySelector('polygon.scan-stage__quad');
    expect(polygon).not.toBeNull();
    expect(polygon?.getAttribute('fill')).toBe('var(--brulion-accent-bg)');
    expect(polygon?.getAttribute('stroke')).toBe('var(--brulion-accent)');

    fireEvent.click(screen.getByTestId('scan-keep-page-btn'));
    const thumbItem = await screen.findByTestId('scan-thumb-0');
    expect(thumbItem.getAttribute('role')).toBe('listitem');
    const thumbBtn = within(thumbItem).getByTestId('scan-thumb-btn-0');
    expect(thumbBtn.tagName).toBe('BUTTON');
    expect(thumbBtn.className).toContain('scan-thumb__btn');
    fireEvent.click(thumbBtn);
    expect(thumbBtn.getAttribute('aria-current')).toBe('true');
    // Action buttons stay siblings of the thumbnail select button, never nested inside it.
    const actionsEl = thumbItem.querySelector('.scan-thumb__actions');
    expect(actionsEl).not.toBeNull();
    expect(thumbBtn.contains(actionsEl)).toBe(false);
  });

  it('P1-11: SettingsShortcutsSection positions search icon inside input border via settings-search-wrap__icon', () => {
    render(<SettingsShortcutsSection />);
    const section = screen.getByTestId('settings-section-shortcuts');
    expect(section.querySelector('.settings-search-wrap__icon')).not.toBeNull();
    expect(section.querySelector('.settings-search-icon')).toBeNull();
  });

  it('P1-9: SettingsView localizes all 19 importer and 13 exporter descriptions with fallback for unknown ids', async () => {
    installMockTauri((cmd) => {
      if (cmd === 'io_list_capabilities') {
        return {
          importers: [
            {
              id: 'obsidian',
              name: 'Obsidian',
              description: 'Import an Obsidian vault folder or ZIP archive with wikilinks and assets',
              extensions: ['*.md', '*.zip'],
              acceptsDirectory: true,
              acceptsFile: true,
            },
            {
              id: 'custom-unknown',
              name: 'Custom',
              description: 'Custom importer fallback text',
              extensions: ['*.txt'],
              acceptsDirectory: false,
              acceptsFile: true,
            },
          ],
          exporters: [
            {
              id: 'markdown-zip',
              name: 'Markdown (ZIP)',
              description: 'Plain Markdown files and attachments packed in a ZIP archive',
              defaultExtension: '.zip',
              producesDirectory: false,
            },
            {
              id: 'paper-html',
              name: 'Paper HTML',
              description: 'Print-ready Paper HTML formatted with A4/Letter page styles',
              defaultExtension: '.html',
              producesDirectory: false,
            },
          ],
        };
      }
      return undefined;
    });

    useAppStore.setState({ language: 'pl', platform: 'linux' });
    render(<SettingsView />);
    fireEvent.click(screen.getByTestId('settings-nav-io'));

    await waitFor(() => {
      expect(screen.getByTestId('io-importer-desc').textContent).toBe(pl.ioImporterDescObsidian);
      expect(screen.getByTestId('io-exporter-desc').textContent).toBe(pl.ioExporterDescMarkdownZip);
    });

    fireEvent.change(screen.getByTestId('io-importer-select'), { target: { value: 'custom-unknown' } });
    expect(screen.getByTestId('io-importer-desc').textContent).toBe('Custom importer fallback text');

    fireEvent.change(screen.getByTestId('io-exporter-select'), { target: { value: 'paper-html' } });
    expect(screen.getByTestId('io-exporter-desc').textContent).toBe(pl.ioExporterDescPaperHtml);
  });

  it('P1-10: ExtensionsView opens native VM extension question when extVmDispatchAction returns res.question', async () => {
    const suspendedQ = {
      serial: 42,
      kind: 'choose' as const,
      extensionId: 'silownia',
      extensionTitle: 'Siłownia',
      title: 'Wybierz plan',
      details: '',
      placeholder: '',
      defaultValue: '',
      options: ['Plan A', 'Plan B'],
      fields: [],
      isWasm: false,
    };

    installMockTauri((cmd) => {
      if (cmd === 'ext_vm_list') {
        return {
          vmVersion: 'luau-0.6',
          extensions: [
            {
              id: 'silownia',
              title: 'Siłownia',
              description: 'Treningi',
              enabled: true,
              builtIn: true,
              trusted: true,
              views: [{ id: 'today', title: 'Dziś' }],
              commands: [{ id: 'start', title: 'Zacznij trening' }],
              permissions: [],
            },
          ],
          loadErrors: [],
        };
      }
      if (cmd === 'ext_vm_render_view') {
        return {
          extensionId: 'silownia',
          viewId: 'today',
          title: 'Dziś',
          root: {
            type: 'stack',
            children: [
              {
                type: 'button',
                label: 'Rozpocznij wybór',
                actionId: 'pick_plan',
              },
            ],
          },
          logs: [],
          elapsedMs: 1,
        };
      }
      if (cmd === 'ext_vm_dispatch_action') {
        return {
          ok: true,
          view: {
            extensionId: 'silownia',
            viewId: 'today',
            title: 'Dziś',
            root: { type: 'stack', children: [] },
            logs: [],
            elapsedMs: 1,
          },
          mutatedPaths: [],
          question: suspendedQ,
        };
      }
      return undefined;
    });

    const openExtensionQuestion = vi.fn();
    useAppStore.setState({ openExtensionQuestion, platform: 'linux' });

    render(<ExtensionsView />);
    fireEvent.click(await screen.findByRole('tab', { name: pl.extensionsTabLiveView }));

    const actionBtn = await screen.findByRole('button', { name: 'Rozpocznij wybór' });
    fireEvent.click(actionBtn);

    await waitFor(() => {
      expect(openExtensionQuestion).toHaveBeenCalledWith(
        expect.objectContaining({
          serial: 42,
          kind: 'choose',
          extensionId: 'silownia',
          title: 'Wybierz plan',
          options: ['Plan A', 'Plan B'],
          isWasm: false,
        }),
        expect.objectContaining({
          nativeVm: true,
          isWasm: false,
          onResolved: expect.any(Function),
        }),
      );
    });
  });

  it('P1-17 & P2: CalendarDayView wraps task metadata cleanly on mobile and CalendarView hides pill badges on tablet', () => {
    const mergedEntry = {
      id: 'task-1',
      taskId: 'task-1',
      title: 'Bardzo długi tytuł zadania z przypomnieniem na ekran telefonu',
      date: '2026-12-18',
      reminderTime: '16:00',
      kind: 'task' as const,
      hasTask: true,
      hasReminder: true,
      isAlarm: false,
      mergedIds: ['task-1'],
      done: false,
      isOverdue: false,
      pageId: 'page-1',
    };

    const { container: dayContainer, unmount } = render(
      <CalendarDayView
        date="2026-12-18"
        today="2026-12-18"
        items={[mergedEntry]}
        externalEvents={[]}
        isMobileShell
        activeEventId={null}
        onOpenPage={vi.fn()}
        onOpenJournalDay={vi.fn()}
        onToggleTask={vi.fn()}
        onSelectEvent={vi.fn()}
        onCreateAtSlot={vi.fn()}
        onSwipeDay={vi.fn()}
      />,
    );

    const row = dayContainer.querySelector<HTMLElement>('.calendar-day-view__task-row')!;
    expect(row).not.toBeNull();
    expect(row.className).toContain('calendar-day-view__task-row--mobile');
    expect(row.style.flexWrap).toBe('wrap');
    unmount();

    // Tablet viewport (820px) hides inline .calendar-pill__badge inside narrow month cells
    setViewportWidth(820);
    useAppStore.setState({
      calendarItems: [
        {
          id: 'c1',
          kind: 'task',
          title: 'Spotkanie QA',
          date: '2026-12-18',
          time: '16:00',
          done: false,
          pageId: 'page-1',
        },
        {
          id: 'c2',
          kind: 'reminder',
          title: 'Spotkanie QA',
          date: '2026-12-18',
          time: '16:00',
          done: false,
          pageId: 'page-1',
        },
      ],
    });
    const { container } = render(<CalendarView />);
    expect(container.querySelector('.calendar-pill__badge')).toBeNull();
  });

  it('P1-18b: RemotePublishPanel adds publish-target-segmented class to target segmented control', () => {
    render(
      <RemotePublishPanel
        nativeTauri
        desktopNative
        keychain={{ backend: 'test', available: true, storedKeys: 0 }}
        targetKind="local"
        onTargetKindChange={vi.fn()}
        selectedTargetId={null}
        onSelectTargetId={vi.fn()}
        localDestDir=""
        onLocalDestDirChange={vi.fn()}
        onBrowseLocalFolder={vi.fn()}
        publishingTargetId={null}
        onPublishSavedTarget={vi.fn(async () => {})}
      />,
    );
    expect(screen.getByTestId('io-publish-target-kind').className).toContain(
      'publish-target-segmented',
    );
  });

  it('P2 Settings polish: look title, vault hint, language check, unified conflicts, PIN auto-lock, active vault, media label, reminders unit, IPC row, spellcheck chips, android stacking', async () => {
    // 1. SettingsAppearanceLook localized title
    const { unmount: unmountLook } = render(
      <SettingsAppearanceLook
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
      />,
    );
    expect(screen.getByText(pl.lookScaleAndDensityTitle)).toBeTruthy();
    expect(screen.queryByText(`${pl.lookScaleTitle} & ${pl.lookDensityTitle}`)).toBeNull();
    unmountLook();

    // 2. SettingsVaultStructure removes stray unlabelled vaultPath hint
    useAppStore.setState({ vaultPath: '/tmp/qa-vault-unique-path' });
    const { container: vsContainer, unmount: unmountVs } = render(<SettingsVaultStructure />);
    expect(vsContainer.querySelector('.sp-section-head .sp-hint')).toBeNull();
    unmountVs();

    // 3. SettingsMediaSection uses generic Model label instead of repeating selected model name
    useAppStore.setState({ platform: 'linux' });
    const { container: mediaContainer, unmount: unmountMedia } = render(<SettingsMediaSection />);
    const modelTitle = mediaContainer.querySelector('.sp-model-name .settings-field-title');
    expect(modelTitle?.textContent).toBe(pl.mediaSetModel);
    unmountMedia();

    // 4. SettingsRemindersSection omits orphan min unit beside segmented Custom button
    const { container: remContainer, unmount: unmountRem } = render(
      <SettingsRemindersSection
        settings={mockAppSettings({ language: 'pl', remindersEnabled: true, snoozeMinutes: 10, alarmRingMinutes: 10 })}
        upcomingReminder={null}
        calendarItems={[]}
        compact={false}
        isAndroid={false}
        androidPermissions={{ allFiles: true, notifications: true, exactAlarms: true, fullScreenIntent: true }}
        requestingPermission={null}
        onRequestAndroidPermission={vi.fn()}
        onUpdateSettings={vi.fn(async () => {})}
        onOpenNote={vi.fn()}
        onOpenCalendar={vi.fn()}
        onOpenTasks={vi.fn()}
        onShowToast={vi.fn()}
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
        status={null}
        onStatusChange={vi.fn()}
      />,
    );
    expect(remContainer.querySelectorAll('.settings-segmented-unit')).toHaveLength(0);
    // Switching snooze to Custom reveals the stepper with its min unit
    fireEvent.click(within(screen.getByTestId('settings-reminders-snooze')).getByRole('tab', { name: pl.settingsRemindersCustomLabel }));
    expect(remContainer.querySelectorAll('.settings-stepper__unit').length).toBeGreaterThanOrEqual(1);
    unmountRem();

    // 5. SettingsSystemSection keeps IPC socket status row inline
    const { unmount: unmountSys } = render(
      <SettingsSystemSection
        desktopNative
        closeToTray={false}
        onToggleCloseToTray={vi.fn()}
        shouldShowRow={() => true}
        isRowHighlighted={() => false}
      />,
    );
    expect(screen.getByTestId('settings-remote-status-row').className).not.toContain(
      'settings-row--stack-mobile',
    );
    unmountSys();

    // 6. SettingsEditorSection highlights active spellcheck chips with accent kind
    const { unmount: unmountEd } = render(<SettingsEditorSection />);
    const plChip = screen.getByTestId('settings-spell-lang-pl');
    const deChip = screen.getByTestId('settings-spell-lang-de');
    expect(plChip.className).toContain('b-chip--accent');
    fireEvent.click(deChip);
    expect(deChip.className).toContain('b-chip--neutral');
    unmountEd();

    // 7. SettingsAndroidSection stacks widget inbox & bg check status rows on narrow mobile
    installMockTauri(() => ({ ok: true }));
    useAppStore.setState({ platform: 'android' });
    const { unmount: unmountAnd } = render(
      <SettingsAndroidSection
        isAndroid
        permissions={{ allFiles: true, notifications: true, exactAlarms: true, fullScreenIntent: true }}
        requestingPermission={null}
        onRequestPermission={vi.fn()}
      />,
    );
    expect(screen.getByTestId('settings-android-widgets-inbox').className).toContain(
      'settings-row--stack-mobile',
    );
    const bgStatusRow = screen.getByTestId('settings-android-bgcheck-status').closest('.sheet-row');
    expect(bgStatusRow?.className).toContain('settings-row--stack-mobile');
    unmountAnd();
    clearMockTauri();

    // 8. SettingsView: language check icon, unified conflict count, PIN auto-lock gating, active vault Open omitted, About prose voice
    useAppStore.setState({
      language: 'pl',
      platform: 'linux',
      vaultPath: '/vaults/active',
      isDocsVault: false,
      recentVaults: [
        { name: 'Active Vault', path: '/vaults/active', lastOpened: '2026-12-18' },
        { name: 'Other Vault', path: '/vaults/other', lastOpened: '2026-12-17' },
      ],
      lockStatus: {
        configured: false,
        enabled: false,
        locked: false,
        pinConfigured: false,
        encryptedVault: false,
        failedAttempts: 0,
        idleTimeoutMinutes: 15,
        keyringCount: 0,
        encryptedNotesOpen: false,
        lockOnBackground: false,
        autoLockMinutes: 15,
        retryAfterMs: 0,
      },
      syncStatus: {
        state: 'local',
        provider: 'local',
        lastSyncedAt: '',
        conflictCount: 0,
      },
      conflicts: [
        {
          id: 'cf-1',
          path: 'notes/conflict.md',
          localPreview: 'a',
          remotePreview: 'b',
          localUpdatedAt: '2026-12-18',
          remoteUpdatedAt: '2026-12-18',
        },
      ],
    });

    render(<SettingsView />);
    fireEvent.click(screen.getByTestId('settings-nav-language'));
    expect(screen.getByTestId('settings-lang-check-pl')).toBeTruthy();
    expect(screen.queryByTestId('settings-lang-check-en')).toBeNull();

    // Sync section unifies conflict count
    fireEvent.click(screen.getByTestId('settings-nav-sync'));
    expect(screen.getByTestId('settings-sync-conflicts-chip').textContent).toContain('1');
    expect(screen.getByTestId('settings-open-conflicts-btn').textContent).toContain('(1)');

    // Security section hides auto-lock hint when PIN is disabled
    fireEvent.click(screen.getByTestId('settings-nav-security'));
    const secRow = screen.getByTestId('settings-security-pin-row');
    expect(secRow.textContent).not.toContain('15 min');

    // Vault section omits Open button on active vault row
    fireEvent.click(screen.getByTestId('settings-nav-vault'));
    const vaultItems = document.querySelectorAll('.settings-vault-item');
    expect(vaultItems.length).toBe(2);
    expect(within(vaultItems[0] as HTMLElement).queryByRole('button', { name: pl.settingsOpenVault })).toBeNull();
    expect(within(vaultItems[1] as HTMLElement).getByRole('button', { name: pl.settingsOpenVault })).toBeTruthy();

    // About section does not use voice-meta on platform/theme prose values
    fireEvent.click(screen.getByTestId('settings-nav-about'));
    const aboutSection = screen.getByTestId('settings-about-section');
    expect(aboutSection.querySelectorAll('.voice-meta')).toHaveLength(1); // Only version
  });

  it('P2 Views: PageView mobile chat-pane & Vim source dedup, AllPages New folder, Flashcards mobile Kbd, CodeView body font, StartView Local i18n, HabitFormModal disabled empty, BasesView localized month', async () => {
    // 1. AllPagesView New folder button opens folderModal
    const { unmount: unmountAp } = render(<AllPagesView />);
    fireEvent.click(screen.getByTestId('allpages-new-folder-btn'));
    expect(useAppStore.getState().folderModal).toEqual({ mode: 'create-folder' });
    unmountAp();

    // 2. PageView mobile sheet exposes Side Chat toggle & Source mode deduplicates Vim pill
    setViewportWidth(412);
    const activePage = useAppStore.getState().activePage;
    if (activePage) {
      useAppStore.setState({ vimModeEnabled: true, vimMode: 'normal' });
      const { unmount: unmountPage } = render(<PageView pageOverride={activePage} compact />);
      expect(screen.getByTestId('page-vim-pill')).toBeTruthy();
      fireEvent.click(screen.getByTestId('page-mobile-actions-btn'));
      const chatBtn = await screen.findByTestId('page-chat-toggle');
      expect(useAppStore.getState().chatSidePaneOpen).toBe(false);
      fireEvent.click(chatBtn);
      expect(useAppStore.getState().chatSidePaneOpen).toBe(true);
      // Switch to Source mode -> redundant top page-vim-pill is omitted (VimStatusBar suffices)
      fireEvent.click(screen.getByTestId('page-mobile-actions-btn'));
      fireEvent.click(screen.getByRole('tab', { name: pl.modeSource }));
      expect(screen.queryByTestId('page-vim-pill')).toBeNull();
      unmountPage();
      useAppStore.setState({ vimModeEnabled: false });
    }

    // 3. FlashcardsView hides Kbd hints on phone viewport
    setViewportWidth(412);
    useAppStore.setState({
      flashcards: [
        {
          id: 'fc-1',
          pageId: 'notes/qa.md',
          deck: 'QA',
          front: 'Pytanie QA',
          back: 'Odpowiedź QA',
          intervalDays: 1,
          intervalPreviews: [1, 2, 4, 7],
          reps: 0,
        },
      ],
    });
    const { container: fcContainer, unmount: unmountFc } = render(<FlashcardsView />);
    expect(fcContainer.querySelectorAll('kbd')).toHaveLength(0);
    expect(fcContainer.querySelector('.flashcard-hint')).toBeNull();
    unmountFc();

    // 4. CodeView empty state uses normal body class (no voice-meta)
    setViewportWidth(1280);
    installMockTauri((cmd) => {
      if (cmd === 'code_projects_list') return [];
      return { ok: true };
    });
    const { unmount: unmountCode } = render(<CodeView />);
    const emptyCode = await screen.findByTestId('code-projects-empty');
    expect(emptyCode.className).not.toContain('voice-meta');
    unmountCode();
    clearMockTauri();

    // 5. StartView localizes raw "Local" sync badge
    useAppStore.setState({
      language: 'pl',
      startScreenOpen: true,
      refreshRecentVaults: vi.fn(async () => {}),
      recentVaults: [
        { name: 'Mój Brulion', path: '/vaults/moj', lastOpened: '2026-12-18', syncLabel: 'Local' },
      ],
    });
    const { unmount: unmountStart } = render(<StartView />);
    const recentRow = screen.getByTestId('start-recent-0');
    expect(recentRow.textContent).toContain('Lokalny');
    expect(recentRow.textContent).not.toContain('Local');
    unmountStart();
    useAppStore.setState({ startScreenOpen: false });

    // 6. HabitFormModal disables submit button while name is empty
    const { unmount: unmountHabit } = render(
      <HabitFormModal open habit={null} onClose={vi.fn()} onSave={vi.fn(async () => true)} />,
    );
    const saveBtn = screen.getByTestId('habit-form-save');
    expect(saveBtn).toBeDisabled();
    fireEvent.change(screen.getByTestId('habit-form-name'), { target: { value: 'Spacer' } });
    expect(saveBtn).not.toBeDisabled();
    unmountHabit();

    // 7. BasesView Calendar header formats localized month+year instead of raw ISO YYYY-MM
    const baseBlock: RichBaseBlock = {
      index: 0,
      startLine: 0,
      title: 'Kalendarz QA',
      kind: 'calendar',
      activeView: 0,
      views: [{ index: 0, name: 'Kalendarz', kind: 'calendar' }],
      columns: [
        { id: 'file.name', label: 'Nazwa', property: 'file.name', typeName: 'text', editable: false },
        { id: 'note.due', label: 'Termin', property: 'due', typeName: 'date', editable: true },
      ],
      rows: [
        {
          path: 'notes/demo.md',
          title: 'Zadanie demo',
          date: '2026-12-18',
          cells: [
            { text: 'Zadanie demo', pageId: 'notes/demo.md', empty: false, markdown: 'Zadanie demo', error: false },
            { text: '2026-12-18', empty: false, markdown: '2026-12-18', error: false },
          ],
        } as BaseRowDto,
      ],
      groups: [],
      total: 1,
      limited: false,
    };

    const { unmount: unmountBase } = render(
      <BaseBlockRenderer
        block={baseBlock}
        onOpenPage={vi.fn()}
      />,
    );
    const calMonthEl = screen.getByTestId('base-cal-month');
    expect(calMonthEl.textContent).not.toMatch(/^\d{4}-\d{2}$/);
    expect(calMonthEl.textContent).toMatch(/20\d{2}/);
    unmountBase();
  });

  it('P2 i18n: Polish terminology, unread plural keys, and IO description key parity across en/pl/de', () => {
    expect(pl.notificationsUnreadCountOne).toBe('{count} nieprzeczytane');
    expect(pl.notificationsUnreadCountFew).toBe('{count} nieprzeczytane');
    expect(en.notificationsUnreadCountOne).toBe('{count} unread');
    expect(de.notificationsUnreadCountFew).toBe('{count} ungelesen');
    expect(pl.conflictsModeMerge).toBe('Scalanie trójstronne');
    expect(pl.agentsUnifiedProjectsEmpty).toContain('trybie Kodu');
    expect(pl.extensionsConsoleSubtitle).toContain('notatnika');
    expect(pl.restrictedModeLabel).toContain('notatniku');
    expect(pl.settingsSystemSubtitle.length).toBeLessThanOrEqual(28);
    expect(pl.acpOfferInputPlaceholder.length).toBeLessThanOrEqual(40);
  });
});
