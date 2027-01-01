import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BrulionClient,
  createMockTransport,
  type ExtensionContributionDto,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';
import { contributionPageName, useAppStore } from '@/store/appStore';
import { rightClick, setViewport } from '@/test/contextMenuUtils';
import { AndroidShareSheet } from './AndroidShareSheet';
import { BlockMenu } from './BlockMenu';
import { buildAutocompleteOptions } from './EditorAutocomplete';
import { MobileChrome } from './MobileChrome';
import { resetOverlayStackForTests } from './overlayStack';
import { PageTree } from './PageTree';
import {
  contributionIconName,
  editedBlockContext,
  ExtensionSlot,
  selectSlotItems,
} from './ShellContributionItems';
import { TabStrip } from './TabStrip';

const calls: { method: string; params: unknown }[] = [];

function recordingTransport(): RpcTransport {
  const base = createMockTransport({ language: 'en' });
  return {
    kind: 'mock',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      calls.push({ method, params });
      return base.call(method, params);
    },
    subscribe: (listener) => base.subscribe(listener),
  };
}

function activations(): Record<string, unknown>[] {
  return calls
    .filter((c) => c.method === 'extensions.activateContribution')
    .map((c) => c.params as Record<string, unknown>);
}

/** An item of a notebook extension (`page:Ext.md`), switched on and approved. */
function item(
  slot: string,
  id: string,
  extra: Partial<ExtensionContributionDto> = {},
): ExtensionContributionDto {
  return {
    extension: 'page:Ext.md',
    extensionTitle: 'Ext',
    id,
    slot,
    label: `Item ${id}`,
    icon: 'calendar-check',
    title: '',
    actionKind: 'command',
    target: id,
    ...extra,
  };
}

async function boot(contributions: ExtensionContributionDto[]) {
  await act(async () => {
    await useAppStore.getState().bootstrap(new BrulionClient(recordingTransport()));
  });
  act(() => {
    useAppStore.setState((s) => ({
      restrictedMode: false,
      extensions: [
        ...s.extensions.filter((e) => e.id !== 'page:Ext.md'),
        {
          id: 'page:Ext.md',
          name: 'Ext',
          description: '',
          enabled: true,
          builtIn: false,
          trusted: true,
          commands: [],
        },
      ],
      extensionContributions: contributions,
    }));
  });
}

describe('extensions’ items of the UI', () => {
  beforeEach(() => {
    window.localStorage.clear();
    calls.length = 0;
    resetOverlayStackForTests();
    setViewport(1280, 900);
  });
  afterEach(() => {
    cleanup();
    resetOverlayStackForTests();
    useAppStore.getState().dispose();
    vi.restoreAllMocks();
  });

  describe('icons and limits', () => {
    it('draws any of the app’s icons asked for, and a puzzle piece for anything else', () => {
      for (const name of ['calendar-check', 'calendar-range', 'dumbbell', 'flame', 'sparkles']) {
        expect(contributionIconName(name)).toBe(name);
      }
      for (const name of ['', 'no-such-icon', 'toString', 'constructor', '__proto__', undefined]) {
        expect(contributionIconName(name)).toBe('puzzle');
      }
      // No item: the place shows nothing.
      const { container } = render(<ExtensionSlot slot="statusbar" />);
      expect(container).toBeEmptyDOMElement();
    });

    it('keeps each place within its limits, in the order asked for', () => {
      const extensions = [
        { id: 'page:A.md', name: 'A', description: '', enabled: true, builtIn: false, trusted: true, commands: [] },
        { id: 'page:B.md', name: 'B', description: '', enabled: true, builtIn: false, trusted: true, commands: [] },
        { id: 'page:Off.md', name: 'Off', description: '', enabled: false, builtIn: false, trusted: true, commands: [] },
      ];
      const many = (slot: string, ext: string, count: number) =>
        Array.from({ length: count }, (_, i) => item(slot, `${ext}-${i}`, { extension: `page:${ext}.md` }));
      const pick = (slot: Parameters<typeof selectSlotItems>[1], list: ExtensionContributionDto[]) =>
        selectSlotItems(list, slot, { extensions, restrictedMode: false });

      expect(pick('bottomNav', [...many('bottomNav', 'A', 3), ...many('bottomNav', 'B', 3)])).toHaveLength(2);
      const keyboard = pick('keyboardToolbar', [
        ...many('keyboardToolbar', 'A', 6),
        ...many('keyboardToolbar', 'B', 6),
      ]);
      expect(keyboard.filter((i) => i.extension === 'page:A.md')).toHaveLength(4);
      expect(keyboard).toHaveLength(8);
      expect(pick('share', [...many('share', 'A', 9), ...many('share', 'B', 9)])).toHaveLength(8);
      expect(pick('pageMenu', many('pageMenu', 'A', 20))).toHaveLength(16);
      expect(pick('tabMenu', many('tabMenu', 'Off', 2))).toHaveLength(0);
      expect(
        selectSlotItems(many('tabMenu', 'A', 2), 'tabMenu', { extensions, restrictedMode: true }),
      ).toHaveLength(0);
      const ordered = pick('toolbar', [
        item('toolbar', 'late', { extension: 'page:A.md', order: 5 }),
        item('toolbar', 'first', { extension: 'page:B.md', order: 1 }),
      ]);
      expect(ordered.map((i) => i.id)).toEqual(['first', 'late']);
    });
  });

  describe('toolbar and tab menu (wide windows)', () => {
    it('shows a top bar button with its icon and runs it; none without items', async () => {
      await boot([]);
      const { rerender } = render(<TabStrip />);
      expect(screen.queryByTestId('ext-contrib-toolbar')).toBeNull();

      act(() => useAppStore.setState({ extensionContributions: [item('toolbar', 'week')] }));
      rerender(<TabStrip />);
      const button = screen.getByTestId('ext-contrib-toolbar-week');
      expect(button).toHaveAttribute('title', 'Item week');
      expect(button.querySelector('svg')).not.toBeNull();
      fireEvent.click(button);
      await waitFor(() => expect(activations()).toHaveLength(1));
      expect(activations()[0]).toMatchObject({ extension: 'page:Ext.md', id: 'week', slot: 'toolbar' });
    });

    it('puts what does not fit in the top bar into its More menu', async () => {
      await boot(Array.from({ length: 6 }, (_, i) => item('toolbar', `t${i}`)));
      render(<TabStrip />);
      expect(screen.getByTestId('ext-contrib-toolbar-t3')).toBeInTheDocument();
      expect(screen.queryByTestId('ext-contrib-toolbar-t4')).toBeNull();
      fireEvent.click(screen.getByTestId('ext-contrib-toolbar-more'));
      fireEvent.click(await screen.findByTestId('ext-contrib-toolbar-menu-ext-page:Ext.md-t5'));
      await waitFor(() => expect(activations()).toHaveLength(1));
      expect(activations()[0]).toMatchObject({ id: 't5' });
    });

    it('offers a tab’s menu items, a command getting the tab’s page or none', async () => {
      await boot([item('tabMenu', 'tabcmd')]);
      const page = useAppStore.getState().tree?.folders.flatMap((f) => f.pages)[0];
      expect(page).toBeDefined();
      await act(async () => {
        await useAppStore.getState().navigate({ destination: 'page', pageId: page!.id }, { newTab: true });
        await useAppStore.getState().navigate({ destination: 'tasks' }, { newTab: true });
      });
      render(<TabStrip />);
      const tabs = within(screen.getByRole('tablist')).getAllByRole('tab');
      const pageTab = tabs.find((t) => t.textContent?.includes(page!.title))!;
      rightClick(pageTab);
      fireEvent.click(screen.getByTestId('tab-ctx-ext-page:Ext.md-tabcmd'));
      await waitFor(() => expect(activations()).toHaveLength(1));
      expect(activations()[0]).toMatchObject({ slot: 'tabMenu', pagePath: page!.id });

      const tasksTab = within(screen.getByRole('tablist'))
        .getAllByRole('tab')
        .find((t) => t.getAttribute('aria-selected') === 'true')!;
      rightClick(tasksTab);
      fireEvent.click(screen.getByTestId('tab-ctx-ext-page:Ext.md-tabcmd'));
      await waitFor(() => expect(activations()).toHaveLength(2));
      // A tab that shows no page: no page is sent, so `ctx.page` is "".
      expect(activations()[1]).not.toHaveProperty('pagePath');
    });
  });

  describe('folder tree menu', () => {
    it('gives a folder’s and a page’s row to the command', async () => {
      await boot([item('folderMenu', 'rowcmd')]);
      render(<PageTree />);
      const folder = useAppStore
        .getState()
        .tree!.folders.find((f) => f.systemKind === 'templates')!;
      const folderRow = document.querySelector<HTMLElement>(
        `[data-folder-id="${folder.id}"] [aria-expanded]`,
      )!;
      fireEvent.contextMenu(folderRow, { clientX: 40, clientY: 100 });
      fireEvent.click(await screen.findByTestId('pagetree-ctx-ext-page:Ext.md-rowcmd'));
      await waitFor(() => expect(activations()).toHaveLength(1));
      expect(activations()[0]).toMatchObject({ slot: 'folderMenu', path: folder.id, folder: true });

      const page = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!;
      const pageRow = within(screen.getByTestId('page-tree'))
        .getAllByRole('button')
        .filter((el) => el.classList.contains('shell-tree__row') && el.textContent?.includes(page.title))
        .at(-1)!;
      fireEvent.contextMenu(pageRow, { clientX: 40, clientY: 200 });
      fireEvent.click(await screen.findByTestId('pagetree-ctx-ext-page:Ext.md-rowcmd'));
      await waitFor(() => expect(activations()).toHaveLength(2));
      expect(activations()[1]).toMatchObject({ slot: 'folderMenu', path: page.id, folder: false });
    });
  });

  describe('phone width', () => {
    beforeEach(() => setViewport(412, 915));

    it('adds at most 2 buttons to the bottom navigation, after its views, and the top bar’s items to More', async () => {
      await boot([
        item('bottomNav', 'n1', { actionKind: 'view', target: 'main', icon: 'dumbbell' }),
        item('bottomNav', 'n2'),
        item('bottomNav', 'n3'),
        item('toolbar', 'week'),
      ]);
      render(<MobileChrome title="Brulion" />);
      const pill = screen.getByTestId('mobile-pill');
      const buttons = within(pill).getAllByRole('button');
      expect(buttons.at(-1)).toHaveAttribute('data-testid', 'ext-contrib-bottomNav-n2');
      expect(within(pill).queryByTestId('ext-contrib-bottomNav-n3')).toBeNull();

      act(() =>
        useAppStore.setState({
          activeDestination: 'extension',
          activeExtensionId: 'page:Ext.md',
          activeExtensionViewId: 'main',
        }),
      );
      expect(screen.getByTestId('ext-contrib-bottomNav-n1')).toHaveAttribute('aria-current', 'page');

      fireEvent.click(screen.getByTestId('mobile-overflow-btn'));
      const menu = screen.getByTestId('mobile-overflow-menu');
      expect(within(menu).getByTestId('ext-contrib-toolbar-week')).toHaveTextContent('Item week');
    });

    it('shows fewer buttons when the phone is too narrow for all at 48 px', async () => {
      setViewport(300, 700);
      await boot([item('bottomNav', 'n1'), item('bottomNav', 'n2')]);
      render(<MobileChrome title="Brulion" />);
      // (300 − 32) / 48 = 5 buttons: the 4 views and one of the extensions'.
      expect(screen.getByTestId('ext-contrib-bottomNav-n1')).toBeInTheDocument();
      expect(screen.queryByTestId('ext-contrib-bottomNav-n2')).toBeNull();
    });
  });

  describe('editor places', () => {
    it('runs a block menu item on that block', async () => {
      await boot([item('blockMenu', 'blk')]);
      render(
        <BlockMenu
          open
          anchor={{ x: 10, y: 10 }}
          blockPreview="- a"
          hasExplicitId={false}
          isHeading={false}
          selectedCount={1}
          canMoveUp={false}
          canMoveDown={false}
          canIndent={false}
          canOutdent={false}
          onAction={() => {}}
          onClose={() => {}}
          pagePath="Projekty/Dom.md"
          line={4}
        />,
      );
      fireEvent.click(screen.getByTestId('ext-contrib-blockMenu-blk'));
      await waitFor(() => expect(activations()).toHaveLength(1));
      expect(activations()[0]).toMatchObject({ slot: 'blockMenu', pagePath: 'Projekty/Dom.md', line: 4 });
    });

    it('lists the `/` entries by their label: an insert writes its Markdown, a command runs', () => {
      const options = buildAutocompleteOptions({
        trigger: { kind: 'slash', query: 'meet', start: 0, end: 5 },
        pages: [],
        tags: [],
        extensions: [],
        todayDate: '2026-12-29',
        t: (key) => key,
        slashItems: [
          item('slash', 'meeting', {
            label: 'Meeting notes',
            actionKind: 'insert',
            target: '## Meeting\n- Who:',
          }),
          item('slash', 'meet-cmd', { label: 'Meeting summary' }),
          item('slash', 'other', { label: 'Weekly' }),
        ],
      });
      const insert = options.find((o) => o.id === 'slash-contrib-page:Ext.md-meeting');
      expect(insert).toMatchObject({ insertText: '## Meeting\n- Who:', label: 'Meeting notes' });
      expect(insert?.action).toBeUndefined();
      const command = options.find((o) => o.id === 'slash-contrib-page:Ext.md-meet-cmd');
      expect(command).toMatchObject({ action: 'contribution' });
      expect(command?.contribution?.id).toBe('meet-cmd');
      expect(options.some((o) => o.id === 'slash-contrib-page:Ext.md-other')).toBe(false);
    });

    it('gives the keyboard’s toolbar the edited block and what is selected in it', async () => {
      const host = document.createElement('div');
      host.innerHTML =
        '<div data-outliner-page="journals/2026-12-29.md"><div data-block-id="b1" data-block-line="3">' +
        '<textarea data-block-input="b1">- zażółć gęślą</textarea></div></div>';
      document.body.append(host);
      const field = host.querySelector('textarea')!;
      field.setSelectionRange(2, 8);
      expect(editedBlockContext(field)).toEqual({
        pagePath: 'journals/2026-12-29.md',
        line: 3,
        selection: 'zażółć',
      });
      field.setSelectionRange(1, 1);
      expect(editedBlockContext(field)).toEqual({ pagePath: 'journals/2026-12-29.md', line: 3 });
      host.remove();
      expect(editedBlockContext(null)).toEqual({});

      await boot([item('keyboardToolbar', 'kb', { icon: 'sparkles' })]);
      render(
        <ExtensionSlot
          slot="mobileBar"
          pagePath="Dom.md"
          getContext={() => ({ pagePath: 'Dom.md', line: 2, selection: 'gęś' })}
        />,
      );
      const button = screen.getByTestId('ext-contrib-mobileBar-kb');
      expect(button.getAttribute('aria-label')).toContain('Item kb');
      expect(button.textContent).toBe('');
      fireEvent.focus(button);
      expect(await screen.findByRole('tooltip')).toHaveTextContent('Item kb');
      fireEvent.click(button);
      await waitFor(() => expect(activations()).toHaveLength(1));
      expect(activations()[0]).toMatchObject({ pagePath: 'Dom.md', line: 2, selection: 'gęś' });
    });
  });

  describe('share dialogs', () => {
    it('lets an extension take what is shared: the dialog closes and saves nothing', async () => {
      await boot([item('share', 'clip', { label: 'Send to Ext' })]);
      const onSave = vi.fn();
      const onClose = vi.fn();
      render(
        <AndroidShareSheet
          mode="review"
          payload={{ subject: 'Artykuł', text: 'Zażółć gęślą jaźń https://example.org/a' }}
          todayLabel="Tuesday"
          onSave={onSave}
          onClose={onClose}
        />,
      );
      fireEvent.click(screen.getByTestId('ext-contrib-share-clip'));
      await waitFor(() => expect(onClose).toHaveBeenCalled());
      expect(onSave).not.toHaveBeenCalled();
      expect(activations()[0]).toMatchObject({
        slot: 'share',
        shared: { text: 'Zażółć gęślą jaźń https://example.org/a', title: 'Artykuł', incoming: true },
      });
    });

    it('shows no actions when no extension adds one', async () => {
      await boot([]);
      render(
        <AndroidShareSheet
          mode="review"
          payload={{ text: 'x' }}
          todayLabel="Tuesday"
          onSave={() => {}}
          onClose={() => {}}
        />,
      );
      expect(screen.queryByTestId('ext-contrib-share')).toBeNull();
    });
  });

  describe('what reaches the command', () => {
    it('names the page a command runs on', () => {
      expect(contributionPageName('folderMenu', { path: 'Projekty/Dom', folder: true })).toBe('');
      expect(contributionPageName('folderMenu', { path: 'Projekty/Plan.md', folder: false })).toBe('Plan');
      expect(contributionPageName('folderMenu', { path: 'a/zdjęcie.png', folder: false })).toBe('');
      expect(contributionPageName('tabMenu', { pagePath: '' })).toBe('');
      expect(contributionPageName('pageMenu', { pagePath: 'Dom/Żółw.md' })).toBe('Żółw');
      expect(contributionPageName('toolbar', undefined)).toBeUndefined();
    });

    it('sends the page on screen for an item that has no page of its own', async () => {
      await boot([item('statusbar', 'st')]);
      const page = useAppStore.getState().tree!.folders.flatMap((f) => f.pages)[0]!;
      await act(async () => {
        await useAppStore.getState().openPage(page.id);
      });
      render(<ExtensionSlot slot="statusbar" />);
      fireEvent.click(screen.getByTestId('ext-contrib-statusbar-st'));
      await waitFor(() => expect(activations()).toHaveLength(1));
      expect(activations()[0]).toMatchObject({ pagePath: page.id });
    });

    it('runs a palette command for a `run` item instead of asking the shell', async () => {
      await boot([item('toolbar', 'go', { actionKind: 'run', target: 'show-shortcuts' })]);
      render(<ExtensionSlot slot="toolbar" />);
      fireEvent.click(screen.getByTestId('ext-contrib-toolbar-go'));
      await waitFor(() => expect(useAppStore.getState().shortcutsOpen).toBe(true));
      expect(activations()).toHaveLength(0);
    });
  });

  describe('Stage 3 declarative list slots & DOM isolation attributes', () => {
    it.each([
      ['page.header', 4, 12],
      ['page.footer', 4, 12],
      ['agents.composer.controls', 2, 6],
      ['agents.composer.below', 2, 4],
    ] as const)(
      'renders %s with data-slot/data-plugin/data-plugin-gen, enforces (%d/%d) caps, and respects Restricted Mode',
      async (slot, perExtCap, totalCap) => {
        const extensions = [
          { id: 'page:A.md', name: 'A', description: '', enabled: true, builtIn: false, trusted: true, commands: [] },
          { id: 'page:B.md', name: 'B', description: '', enabled: true, builtIn: false, trusted: true, commands: [] },
          { id: 'page:C.md', name: 'C', description: '', enabled: true, builtIn: false, trusted: true, commands: [] },
          { id: 'page:D.md', name: 'D', description: '', enabled: true, builtIn: false, trusted: true, commands: [] },
        ];
        const flood = ['A', 'B', 'C', 'D'].flatMap((extName) =>
          Array.from({ length: perExtCap + 2 }, (_, idx) =>
            item(slot, `${extName}-${idx}`, { extension: `page:${extName}.md` }),
          ),
        );
        const picked = selectSlotItems(flood, slot, { extensions, restrictedMode: false });
        expect(picked).toHaveLength(totalCap);
        expect(picked.filter((i) => i.extension === 'page:A.md')).toHaveLength(perExtCap);
        expect(selectSlotItems(flood, slot, { extensions, restrictedMode: true })).toHaveLength(0);

        await boot([
          item(slot, 'act1', {
            label: 'Akcja żółw',
            ...({ generation: 9 } as Partial<ExtensionContributionDto>),
          }),
        ]);
        const { unmount } = render(<ExtensionSlot slot={slot} pagePath="Notatka.md" />);
        const container = screen.getByTestId(`ext-contrib-${slot}`);
        expect(container).toHaveAttribute('data-slot', slot);
        const btn = screen.getByTestId(`ext-contrib-${slot}-act1`);
        expect(btn).toHaveAttribute('data-slot', slot);
        expect(btn).toHaveAttribute('data-plugin', 'page:Ext.md');
        expect(btn).toHaveAttribute('data-plugin-gen', '9');

        fireEvent.click(btn);
        await waitFor(() => expect(activations()).toHaveLength(1));
        expect(activations()[0]).toMatchObject({ slot, id: 'act1', pagePath: 'Notatka.md' });
        unmount();
      },
    );
  });
});
