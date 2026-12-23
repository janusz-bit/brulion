import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { Modal } from '@/components';
import {
  BrulionClient,
  createMockTransport,
  extVmDispatchAction,
  type DrawingElementDto,
  type DrawingSceneDto,
  type RpcTransport,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { DrawingStylePanel } from '@/views/m10a/ink/InkControls';
import { AndroidShareSheet } from './AndroidShareSheet';
import { AppLockModal } from './AppLockModal';
import { BlockMenu } from './BlockMenu';
import { CommandPalette } from './CommandPalette';
import { DrawingBoardModal } from './DrawingBoardModal';
import { GlobalReplaceModal } from './GlobalReplaceModal';
import { Inspector } from './Inspector';
import { NotificationCenterPopover } from './NotificationCenterPopover';
import { ImageLightbox } from './OfmBlocks';
import { getQaCoverageSnapshot, resetQaCoverage } from './qaCoverage';
import { QuickCaptureModal } from './QuickCaptureWindow';
import { ShellExtensionQuestion } from './ShellExtensionQuestion';
import { ShellMacroDialog } from './ShellMacroDialog';
import { ShortcutsModal } from './ShortcutsModal';
import { SlashMenu } from './SlashMenu';
import { StatusBar } from './StatusBar';
import { SyncDeletionGuardModal } from './SyncDeletionGuardModal';
import { TabStrip } from './TabStrip';
import { ThemePagesModal } from './ThemePagesModal';
import { TrayCalendarBody } from './TrayCalendarPopup';
import { VaultSwitcherModal } from './VaultSwitcherModal';

const PRISTINE = useAppStore.getState();

function setViewport(width: number, height: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  Object.defineProperty(window, 'innerHeight', {
    writable: true,
    configurable: true,
    value: height,
  });
  fireEvent(window, new Event('resize'));
}

beforeEach(() => {
  window.localStorage.clear();
  setViewport(1280, 800);
  resetQaCoverage();
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

describe('QA UI/UX Shell & Modal Regression Fixes', () => {
  it('P1-1: DrawingBoardModal normalizes 5..100 opacity on load and converts 0..1 to 5..100 integer on save', async () => {
    const savedCalls: Array<{ elements: DrawingElementDto[] }> = [];
    const readDrawing = vi.fn(
      async (): Promise<DrawingSceneDto> => ({
        path: 'assets/loaded.svg',
        width: 800,
        height: 480,
        darkBacking: false,
        elements: [
          {
            id: 'r1',
            kind: 'rect',
            x: 10,
            y: 10,
            width: 80,
            height: 40,
            points: [],
            strokeColor: '#ff7a66',
            strokeWidth: 3,
            opacity: 50,
          },
          {
            id: 'r2',
            kind: 'rect',
            x: 120,
            y: 10,
            width: 60,
            height: 40,
            points: [],
            strokeColor: '#111111',
            strokeWidth: 2,
            opacity: 100,
          },
        ],
        hash: 'loaded',
      }),
    );
    const saveDrawing = vi.fn(async (params: { elements: DrawingElementDto[]; path?: string }) => {
      savedCalls.push({ elements: params.elements });
      return { path: params.path ?? 'assets/loaded.svg', elementCount: params.elements.length, sizeBytes: 128, hash: 'saved' };
    });

    useAppStore.setState({
      client: {
        call: vi.fn(async () => ({ items: [] })),
        dispose: vi.fn(),
        onAny: vi.fn(() => () => {}),
      } as never,
      drawingBoardOpen: true,
      activeDrawingPath: 'assets/loaded.svg',
      readDrawing: readDrawing as never,
      saveDrawing: saveDrawing as never,
    });

    render(<DrawingBoardModal />);

    await waitFor(() => {
      const r1 = screen.getByTestId('drawing-svg-canvas').querySelector('[data-element-id="r1"]');
      expect(r1?.getAttribute('opacity')).toBe('0.5');
    });
    const r2 = screen.getByTestId('drawing-svg-canvas').querySelector('[data-element-id="r2"]');
    expect(r2?.getAttribute('opacity')).toBe('1');

    fireEvent.click(screen.getByTestId('drawing-save-btn'));
    await waitFor(() => expect(savedCalls).toHaveLength(1));
    expect(savedCalls[0]!.elements[0]!.opacity).toBe(50);
    expect(savedCalls[0]!.elements[1]!.opacity).toBe(100);
  });

  it('P1-1: InkControls opacity slider displays clean percentages for both 0..1 and 5..100 values', () => {
    const onStyleChange = vi.fn();
    const { rerender } = render(
      <DrawingStylePanel
        style={{ strokeColor: '#000', fillColor: null, strokeWidth: 3, dash: 'solid', opacity: 0.5 }}
        onStyleChange={onStyleChange}
        stylus={{ detected: false, pressure: 0.5, pressureEnabled: true, stylusOnly: false }}
        onStylusChange={vi.fn()}
        collapsed={false}
        openMobile={true}
      />,
    );
    expect(screen.getByTestId('drawing-opacity-slider')).toHaveValue('50');
    expect(screen.getByText('50%')).toBeInTheDocument();

    rerender(
      <DrawingStylePanel
        style={{ strokeColor: '#000', fillColor: null, strokeWidth: 3, dash: 'solid', opacity: 75 }}
        onStyleChange={onStyleChange}
        stylus={{ detected: false, pressure: 0.5, pressureEnabled: true, stylusOnly: false }}
        onStylusChange={vi.fn()}
        collapsed={false}
        openMobile={true}
      />,
    );
    expect(screen.getByTestId('drawing-opacity-slider')).toHaveValue('75');
    expect(screen.getByText('75%')).toBeInTheDocument();
  });

  it('P1-14: DrawingBoardModal starts with style panel collapsed on phone and open on desktop', () => {
    setViewport(412, 915);
    useAppStore.setState({
      client: { call: vi.fn(async () => ({ items: [] })), dispose: vi.fn() } as never,
      drawingBoardOpen: true,
      activeDrawingPath: null,
    });
    render(<DrawingBoardModal />);
    expect(screen.getByTestId('drawing-style-panel')).toHaveAttribute('data-collapsed', 'true');

    cleanup();
    setViewport(1280, 800);
    render(<DrawingBoardModal />);
    expect(screen.getByTestId('drawing-style-panel')).not.toHaveAttribute('data-collapsed');
  });

  it('P1-3: appStore keeps settings.vimMode and vimModeEnabled synchronized across settings.changed, updateSettings, and toggleVimMode', async () => {
    const base = createMockTransport({ language: 'pl' });
    const listeners = new Set<(event: unknown) => void>();
    const transport: RpcTransport = {
      kind: 'mock',
      call: (method, params) => base.call(method, params),
      subscribe(listener) {
        listeners.add(listener as (event: unknown) => void);
        const unsub = base.subscribe(listener);
        return () => {
          listeners.delete(listener as (event: unknown) => void);
          unsub();
        };
      },
    };
    const client = new BrulionClient(transport);
    await useAppStore.getState().bootstrap(client);
    expect(useAppStore.getState().vimModeEnabled).toBe(false);

    // 1. updateSettings({ vimMode: true }) updates vimModeEnabled
    await useAppStore.getState().updateSettings({ vimMode: true });
    expect(useAppStore.getState().settings?.vimMode).toBe(true);
    expect(useAppStore.getState().vimModeEnabled).toBe(true);

    // 2. settings.changed event (e.g. from IPC `app set vimMode false`) updates vimModeEnabled
    const currentSettings = useAppStore.getState().settings!;
    act(() => {
      for (const listener of listeners) {
        listener({ type: 'settings.changed', settings: { ...currentSettings, vimMode: false } });
      }
    });
    expect(useAppStore.getState().vimModeEnabled).toBe(false);
    expect(useAppStore.getState().settings?.vimMode).toBe(false);

    // 3. toggleVimMode() updates both vimModeEnabled and settings.vimMode and persists via settings.set
    await useAppStore.getState().toggleVimMode(true);
    expect(useAppStore.getState().vimModeEnabled).toBe(true);
    expect(useAppStore.getState().settings?.vimMode).toBe(true);
    const persisted = await client.call('settings.get', {});
    expect(persisted.vimMode).toBe(true);
  });

  it('P1-4: Modal portals its .b-modal-backdrop directly into document.body', () => {
    const { container } = render(
      <div className="shell-sheet" data-testid="fake-sheet">
        <Modal open onClose={vi.fn()} ariaLabel="Portal test">
          <div data-testid="portal-body">Inside modal</div>
        </Modal>
      </div>,
    );
    const fakeSheet = container.querySelector('[data-testid="fake-sheet"]')!;
    const backdrop = document.body.querySelector('.b-modal-backdrop');
    expect(backdrop).not.toBeNull();
    expect(backdrop?.parentElement).toBe(document.body);
    expect(fakeSheet.contains(backdrop)).toBe(false);
  });

  it('P1-10: native VM extension-question normalizes fields, chains follow-up questions, and resolves via ext_vm_answer_question', async () => {
    const invokes: Array<{ cmd: string; args: unknown }> = [];
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (cmd: string, args: unknown) => {
        invokes.push({ cmd, args });
        if (cmd === 'ext_vm_dispatch_action') {
          return {
            ok: true,
            view: {
              extensionId: 'silownia',
              viewId: 'main',
              title: 'Siłownia',
              root: { type: 'text', text: '' },
              logs: [],
              elapsedMs: 1,
            },
            mutatedPaths: [],
            question: {
              serial: 42,
              kind: 'choose',
              extensionId: 'silownia',
              extensionTitle: 'Siłownia',
              title: 'Wybierz plan',
              options: ['FBW A', 'FBW B'],
              isWasm: false,
            },
          };
        }
        if (cmd === 'ext_vm_answer_question') {
          const payload = args as { callId: number; answer?: unknown };
          if (payload.callId === 42) {
            return {
              ok: true,
              output: '',
              value: null,
              logs: [],
              mutatedPaths: [],
              elapsedMs: 1,
              question: {
                serial: 43,
                kind: 'ask',
                extensionId: 'silownia',
                extensionTitle: 'Siłownia',
                title: 'Nazwa sesji',
                defaultValue: 'Trening #1',
                isWasm: false,
              },
            };
          }
          return {
            ok: true,
            output: 'done',
            value: payload.answer,
            logs: [],
            toast: 'Rozpoczęto trening',
            mutatedPaths: ['Silownia/log.md'],
            elapsedMs: 2,
          };
        }
        return {};
      }),
    };

    const actionRes = await extVmDispatchAction({ extensionId: 'silownia', actionId: 'start' });
    expect(actionRes.question?.serial).toBe(42);
    expect(actionRes.question?.options).toEqual(['FBW A', 'FBW B']);

    const onResolved = vi.fn();
    const pushToast = vi.fn();
    useAppStore.setState({ pushToast });
    useAppStore.getState().openExtensionQuestion(actionRes.question!, {
      nativeVm: true,
      isWasm: Boolean(actionRes.question!.isWasm),
      onResolved,
    });

    render(<ShellExtensionQuestion />);
    expect(screen.getByTestId('ext-question')).toHaveAttribute('data-kind', 'choose');
    fireEvent.click(screen.getByTestId('ext-question-option-1'));

    await waitFor(() => {
      expect(screen.getByTestId('ext-question')).toHaveAttribute('data-kind', 'ask');
    });
    expect(screen.getByTestId('ext-question-input')).toHaveValue('Trening #1');

    fireEvent.click(screen.getByTestId('ext-question-ok'));
    await waitFor(() => {
      expect(useAppStore.getState().extensionQuestion).toBeNull();
    });
    expect(onResolved).toHaveBeenCalledTimes(1);
    expect(pushToast).toHaveBeenCalledWith(
      expect.objectContaining({ message: 'Rozpoczęto trening', tone: 'success' }),
    );
    expect(invokes.filter((i) => i.cmd === 'ext_vm_answer_question')).toHaveLength(2);
  });

  it('P1-12: AppLockModal disables Lock Now and Save when PIN is not configured and empty, while allowing policy updates when PIN is configured', () => {
    useAppStore.setState({
      appLockModalOpen: true,
      loadLockStatus: vi.fn(async () => undefined) as never,
      lockStatus: {
        enabled: false,
        configured: false,
        pinConfigured: false,
        encryptedVault: false,
        locked: false,
        idleTimeoutMinutes: 0,
        autoLockMinutes: 0,
        lockOnBackground: false,
        keyringCount: 0,
        encryptedNotesOpen: false,
        failedAttempts: 0,
        retryAfterMs: 0,
      },
    });
    const { rerender } = render(<AppLockModal />);
    expect(screen.getByTestId('applock-lock-now-btn')).toBeDisabled();
    expect(screen.getByTestId('applock-save-btn')).toBeDisabled();

    fireEvent.change(screen.getByTestId('applock-new-input'), { target: { value: '1234' } });
    expect(screen.getByTestId('applock-save-btn')).toBeDisabled();
    fireEvent.change(screen.getByTestId('applock-confirm-input'), { target: { value: '1234' } });
    expect(screen.getByTestId('applock-save-btn')).not.toBeDisabled();

    // When PIN IS configured, Lock Now & Save (for timeout/background edits) are enabled
    act(() => {
      useAppStore.setState({
        lockStatus: {
          ...useAppStore.getState().lockStatus,
          enabled: true,
          pinConfigured: true,
        },
      });
    });
    fireEvent.change(screen.getByTestId('applock-new-input'), { target: { value: '' } });
    fireEvent.change(screen.getByTestId('applock-confirm-input'), { target: { value: '' } });
    rerender(<AppLockModal />);
    expect(screen.getByTestId('applock-lock-now-btn')).not.toBeDisabled();
    expect(screen.getByTestId('applock-save-btn')).not.toBeDisabled();
  });

  it('P1-13: Tablet (820x1024) hides the tablet rail on Settings and Agents and offers a back bar to leave Settings', async () => {
    setViewport(820, 1024);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();

    // Navigate to Settings -> rail hides, back bar appears
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'settings' });
    });
    await screen.findByTestId('settings-view', {}, { timeout: 10_000 });
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    const backBtn = screen.getByTestId('tablet-settings-back-btn');
    expect(backBtn).toBeInTheDocument();

    // Clicking back returns to Journal and restores tablet rail
    fireEvent.click(backBtn);
    await screen.findByTestId('journal-view', {}, { timeout: 10_000 });
    expect(screen.getByTestId('desktop-rail')).toBeInTheDocument();

    // Navigate to Agents -> rail hides to avoid dual nav columns
    await act(async () => {
      await useAppStore.getState().navigate({ destination: 'agents' });
    });
    await screen.findByTestId('agents-view', {}, { timeout: 10_000 });
    expect(screen.queryByTestId('desktop-rail')).not.toBeInTheDocument();
    expect(screen.getByTestId('agents-destination-switcher')).toBeInTheDocument();
  });

  it('P1-18a: VaultSwitcherModal header actions container allows flex-wrap on narrow sheets', () => {
    useAppStore.setState({
      vaultSwitcherOpen: true,
      recentVaults: [],
      vaultPath: '/vault',
    });
    render(<VaultSwitcherModal />);
    const actionsEl = document.body.querySelector<HTMLElement>('.vault-switcher__actions');
    expect(actionsEl).not.toBeNull();
    expect(actionsEl?.style.flexWrap).toBe('wrap');
  });

  it('P2: TabStrip suppresses active highlight and disables sidebar/inspector toggles on Settings and Agents', () => {
    useAppStore.setState({
      language: 'en',
      sidebarOpen: true,
      inspectorOpen: true,
      activeDestination: 'journal',
      tabs: [{ id: 't1', title: 'Journal', target: { destination: 'journal' }, pinned: false }],
      activeTabId: 't1',
    });
    const { rerender } = render(<TabStrip />);
    const sidebarBtn = () => screen.getByRole('button', { name: 'Toggle sidebar' });
    const inspectorBtn = () => screen.getByRole('button', { name: 'Toggle inspector' });
    expect(sidebarBtn()).toHaveAttribute('aria-pressed', 'true');
    expect(inspectorBtn()).toHaveAttribute('aria-pressed', 'true');
    expect(sidebarBtn()).not.toBeDisabled();

    act(() => useAppStore.setState({ activeDestination: 'settings' }));
    rerender(<TabStrip />);
    expect(sidebarBtn()).toHaveAttribute('aria-pressed', 'false');
    expect(inspectorBtn()).toHaveAttribute('aria-pressed', 'false');
    expect(sidebarBtn()).toBeDisabled();
    expect(inspectorBtn()).toBeDisabled();

    act(() => useAppStore.setState({ activeDestination: 'agents' }));
    rerender(<TabStrip />);
    expect(sidebarBtn()).toHaveAttribute('aria-pressed', 'true');
    expect(sidebarBtn()).not.toBeDisabled();
    expect(inspectorBtn()).toHaveAttribute('aria-pressed', 'false');
    expect(inspectorBtn()).toBeDisabled();

    act(() => useAppStore.setState({ activeDestination: 'projects' }));
    rerender(<TabStrip />);
    expect(sidebarBtn()).not.toBeDisabled();
    expect(inspectorBtn()).toBeDisabled();
  });

  it('P2: CommandPalette merges duplicate section headers and exposes Side Chat Pane command', () => {
    const toggleChatSidePane = vi.fn();
    useAppStore.setState({
      language: 'pl',
      paletteOpen: true,
      commands: [
        { id: 'go-journal', title: 'Dziennik', group: 'goTo' },
        { id: 'new-page', title: 'Nowa strona', group: 'create' },
        { id: 'go-web-viewer', title: 'Przeglądarka', group: 'goTo' },
      ],
      recentCommandIds: [],
      toggleChatSidePane,
    });
    render(<CommandPalette />);

    const labels = Array.from(document.body.querySelectorAll('.palette-group-label')).map(
      (el) => el.textContent,
    );
    expect(new Set(labels).size).toBe(labels.length);
    expect(labels.filter((l) => l === 'Przejdź do')).toHaveLength(1);

    const input = screen.getByRole('textbox');
    fireEvent.change(input, { target: { value: 'czat boczny' } });
    const chatBtn = screen.getByTestId('cmd-toggle-chat-pane');
    expect(chatBtn).toHaveTextContent('Ctrl+Alt+C');
    fireEvent.click(chatBtn);
    expect(toggleChatSidePane).toHaveBeenCalledTimes(1);
  });

  it('P2: GlobalReplaceModal hides desktop Kbd hints on phone and exposes accessible Aa/.* labels', () => {
    setViewport(412, 915);
    useAppStore.setState({ language: 'pl', globalReplaceOpen: true });
    render(<GlobalReplaceModal />);
    const modal = screen.getByTestId('global-replace-modal');
    expect(within(modal).queryByText('Ctrl+Shift+H')).not.toBeInTheDocument();
    expect(within(modal).queryByText('Esc')).not.toBeInTheDocument();

    const caseBtn = within(modal).getByTestId('replace-toggle-case');
    const regexBtn = within(modal).getByTestId('replace-toggle-regex');
    expect(caseBtn.getAttribute('aria-label')).toBeTruthy();
    expect(caseBtn.getAttribute('title')).toBeTruthy();
    expect(regexBtn.getAttribute('aria-label')).toBeTruthy();
    expect(regexBtn.getAttribute('title')).toBeTruthy();

    cleanup();
    setViewport(1280, 800);
    render(<GlobalReplaceModal />);
    expect(within(screen.getByTestId('global-replace-modal')).getByText('Ctrl+Shift+H')).toBeInTheDocument();
  });

  it('P2: NotificationCenterPopover uses Polish one/few/many plural forms cleanly', () => {
    useAppStore.setState({
      language: 'pl',
      notificationsOpen: true,
      notificationsUnreadCount: 4,
      notifications: [],
      loadNotifications: vi.fn(async () => undefined) as never,
    });
    const { rerender } = render(<NotificationCenterPopover />);
    expect(screen.getByTestId('notif-unread-badge')).toHaveTextContent('4 nieprzeczytane');

    act(() => useAppStore.setState({ notificationsUnreadCount: 1 }));
    rerender(<NotificationCenterPopover />);
    expect(screen.getByTestId('notif-unread-badge')).toHaveTextContent('1 nieprzeczytane');

    act(() => useAppStore.setState({ notificationsUnreadCount: 5 }));
    rerender(<NotificationCenterPopover />);
    expect(screen.getByTestId('notif-unread-badge')).toHaveTextContent('5 nieprzeczytanych');
  });

  it('P2: ThemePagesModal keeps close button in non-wrapping header row on mobile', () => {
    setViewport(412, 915);
    useAppStore.setState({ themePagesModalOpen: true, themePages: [], activeThemePath: null });
    render(<ThemePagesModal />);
    const modal = screen.getByTestId('theme-pages-modal');
    const head = modal.querySelector<HTMLElement>('.theme-pages-modal__head')!;
    expect(head.style.flexWrap).toBe('nowrap');
    expect(within(head).queryByTestId('theme-reset-btn')).not.toBeInTheDocument();
    expect(within(modal).getByTestId('theme-reset-btn')).toBeInTheDocument();
  });

  it('P2: ShellMacroDialog shows built-in trigger verbatim and hides back button on list pane', () => {
    useAppStore.setState({
      language: 'pl',
      macroDialog: { mode: 'manage' },
      userMacros: [
        {
          id: 'builtin-today',
          name: 'Dzisiejsza data',
          trigger: 'today',
          description: 'Wstawia dzisiejszą datę',
          body: '{{date}}',
          builtIn: true,
          updatedAtMs: 0,
        },
      ],
    });
    render(<ShellMacroDialog />);
    expect(screen.getByTestId('macro-dialog')).toHaveAttribute('data-pane', 'list');
    expect(screen.queryByTestId('macro-back')).not.toBeInTheDocument();
    expect(screen.getByTestId('macro-trigger')).toHaveTextContent('{{today}}');

    fireEvent.click(screen.getByTestId('macro-item-builtin-today'));
    expect(screen.getByTestId('macro-dialog')).toHaveAttribute('data-pane', 'editor');
    expect(screen.getByTestId('macro-back')).toBeInTheDocument();
    expect(screen.getByTestId('macro-trigger')).toHaveTextContent('{{today}}');
  });

  it('P2: AndroidShareSheet swipe-to-close ignores downward drags inside a scrolled body', () => {
    const onClose = vi.fn();
    render(
      <AndroidShareSheet
        mode="review"
        payload={{ text: 'Shared note text', files: [] }}
        todayLabel="2026-12-18"
        onSave={vi.fn()}
        onClose={onClose}
      />,
    );
    const sheet = screen.getByTestId('android-share-sheet');
    const body = sheet.querySelector<HTMLElement>('.as-sheet__body')!;
    Object.defineProperty(body, 'scrollTop', { writable: true, configurable: true, value: 80 });

    fireEvent.touchStart(body, { touches: [{ clientY: 100 }] });
    fireEvent.touchEnd(body, { changedTouches: [{ clientY: 240 }] });
    expect(onClose).not.toHaveBeenCalled();

    // When scrolled back to top (scrollTop === 0), swipe-to-close works cleanly
    body.scrollTop = 0;
    fireEvent.touchStart(body, { touches: [{ clientY: 100 }] });
    fireEvent.touchEnd(body, { changedTouches: [{ clientY: 240 }] });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('P2: SlashMenu and BlockMenu flip upward when opened near the bottom viewport edge', () => {
    setViewport(1200, 800);
    const { container } = render(
      <div data-testid="slash-anchor">
        <SlashMenu
          trigger={{ kind: 'slash', start: 0, end: 1, query: '' }}
          options={[
            { id: 'h1', label: 'Heading 1', kind: 'slash', action: 'heading1', insertText: '# ' },
            { id: 'todo', label: 'Task', kind: 'slash', action: 'todo', insertText: '- [ ] ' },
          ]}
          selectedIndex={0}
          datePickerOpen={false}
          onHighlight={vi.fn()}
          onSelect={vi.fn()}
          onOpenDatePicker={vi.fn()}
          onCloseDatePicker={vi.fn()}
          onInsertDateToken={vi.fn()}
        />
      </div>,
    );
    const anchor = container.querySelector<HTMLElement>('[data-testid="slash-anchor"]')!;
    vi.spyOn(anchor, 'getBoundingClientRect').mockReturnValue({
      top: 710,
      bottom: 740,
      left: 80,
      right: 400,
      width: 320,
      height: 30,
      x: 80,
      y: 710,
      toJSON: () => ({}),
    });
    fireEvent(window, new Event('resize'));
    const slashPopup = screen.getByTestId('editor-autocomplete');
    expect(slashPopup).toHaveAttribute('data-placement', 'above');
    expect(slashPopup.style.bottom).toBe('calc(100% + 6px)');

    render(
      <BlockMenu
        open
        anchor={{ x: 200, y: 740 }}
        blockPreview="Sample block"
        hasExplicitId={false}
        isHeading={false}
        selectedCount={1}
        canMoveUp
        canMoveDown
        canIndent
        canOutdent
        onAction={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    const blockMenu = screen.getByTestId('block-menu');
    expect(blockMenu).toHaveAttribute('data-placement', 'above');
    const topPx = Number.parseFloat(blockMenu.style.top || '0');
    const maxHeightPx = Number.parseFloat(blockMenu.style.maxHeight || '0');
    expect(topPx + maxHeightPx).toBeLessThanOrEqual(800 - 36);
    expect(screen.getByTestId('block-menu-copy-ref').getAttribute('title')).toBeTruthy();
  });

  it('P2: ImageLightbox records media-fullscreen in QA coverage overlays', () => {
    render(
      <ImageLightbox
        images={[{ src: 'data:image/svg+xml,<svg/>', alt: 'Diagram' }]}
        initialIndex={0}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByTestId('ofm-image-lightbox')).toBeInTheDocument();
    expect(getQaCoverageSnapshot().overlays).toContain('media-fullscreen');
  });

  it('P2: Inspector hides desktop Shift+Click hint on phone Stack tab', () => {
    setViewport(412, 915);
    useAppStore.setState({ inspectorTab: 'stack', stackedPages: [] });
    render(<Inspector />);
    expect(document.querySelector('.inspector-stack__hint')).toBeNull();

    cleanup();
    setViewport(1280, 800);
    render(<Inspector />);
    expect(document.querySelector('.inspector-stack__hint')).not.toBeNull();
  });

  it('P2: SyncDeletionGuardModal passes filtered.length to settingsSyncGuardShown', () => {
    useAppStore.setState({
      language: 'en',
      syncDeletionGuardOpen: true,
      syncPendingDeletions: [
        { path: 'Alpha.md', direction: 'local' },
        { path: 'Beta.md', direction: 'remote' },
      ],
    });
    render(<SyncDeletionGuardModal />);
    fireEvent.change(screen.getByTestId('sync-guard-filter-input'), { target: { value: 'Alpha' } });
    expect(screen.getByTestId('sync-guard-shown-count')).toHaveTextContent('Showing 1 of 1');
  });

  it('P2: ShortcutsModal removes stray header Kbd ? and merges duplicate help rows', () => {
    useAppStore.setState({ language: 'en', shortcutsOpen: true });
    render(<ShortcutsModal />);
    const modal = screen.getByTestId('shortcuts-modal');
    const header = modal.querySelector('.modal-header')!;
    expect(header.querySelector('kbd')).toBeNull();
    const helpRows = within(modal).getAllByText('Toggle keyboard shortcuts');
    expect(helpRows).toHaveLength(1);
  });

  it('P2: StatusBar keeps local device indicator visible alongside conflict count', () => {
    useAppStore.setState({
      language: 'pl',
      syncStatus: { state: 'local', provider: 'Local', lastSyncedAt: '12:00', conflictCount: 1 },
      conflicts: [
        {
          id: 'c1',
          path: 'p1.sync-conflict.md',
          localUpdatedAt: '12:00',
          remoteUpdatedAt: '12:00',
          localPreview: 'a',
          remotePreview: 'b',
        },
      ],
    });
    render(<StatusBar />);
    const cluster = screen.getByTestId('statusbar-sync-cluster');
    const syncBtn = within(cluster).getByTestId('statusbar-sync-btn');
    const conflictsBtn = within(cluster).getByTestId('statusbar-conflicts-btn');
    expect(syncBtn).toHaveTextContent('To urządzenie');
    expect(conflictsBtn).toHaveTextContent('1 konflikt');
    expect(syncBtn.nextElementSibling).toBe(conflictsBtn);
  });

  it('P2: QuickCaptureModal compact header keeps close button on top row and TrayCalendarBody includes capture submit button', () => {
    useAppStore.setState({
      quickCaptureOpen: true,
      quickCaptureInitialText: '',
      closeQuickCapture: vi.fn(),
    });
    render(<QuickCaptureModal compact />);
    const capture = screen.getByTestId('quick-capture');
    const head = capture.querySelector<HTMLElement>('.capture__head')!;
    expect(head.style.flexWrap).toBe('wrap');
    expect(within(head).getByTestId('capture-target-journal')).toBeInTheDocument();

    cleanup();
    useAppStore.setState({
      ready: true,
      calendarToday: '2026-12-18',
      calendarItems: [],
      taskSections: [],
      syncStatus: { state: 'local', provider: 'Local', lastSyncedAt: '', conflictCount: 0 },
    });
    render(<TrayCalendarBody host="modal" onClose={vi.fn()} />);
    expect(screen.getByTestId('tray-capture-submit')).toBeDisabled();
    fireEvent.change(screen.getByTestId('tray-capture-input'), { target: { value: 'Kupić mleko' } });
    expect(screen.getByTestId('tray-capture-submit')).not.toBeDisabled();
  });
});
