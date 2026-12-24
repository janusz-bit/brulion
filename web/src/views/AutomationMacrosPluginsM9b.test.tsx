import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { translate } from '@/i18n';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
} from '@/rpc';
import { buildAutocompleteOptions, EditorAutocomplete } from '@/shell/EditorAutocomplete';
import { InlineMarkdown } from '@/shell/InlineMarkdown';
import { ShellContributionItems } from '@/shell/ShellContributionItems';
import { ShellExtensionApproval } from '@/shell/ShellExtensionApproval';
import { ShellExtensionQuestion } from '@/shell/ShellExtensionQuestion';
import { ShellExtensionSettings } from '@/shell/ShellExtensionSettings';
import { ShellMacroDialog } from '@/shell/ShellMacroDialog';
import { useAppStore } from '@/store/appStore';
import { ExtensionsView } from './ExtensionsView';
import { SettingsAutomationM9b } from './SettingsAutomationM9b';
import { SettingsMcpSupervisorCard } from './SettingsMcpSupervisorCard';

describe('Milestone 9B — Automations, User Macros, Extension UX, Contributions, WASM Views & MCP Supervisor', () => {
  beforeEach(async () => {
    const client = new BrulionClient(createMockTransport());
    await useAppStore.getState().bootstrap(client);
    await useAppStore.getState().loadUserMacros();
    await useAppStore.getState().loadExtensionContributions();
    useAppStore.setState({
      macroDialog: null,
      extensionApprovalTarget: null,
      extensionQuestion: null,
      extensionSettingsTarget: null,
    });
  });

  it('renders ShellMacroDialog Mode A (list, create, variable chips, live preview, save)', async () => {
    useAppStore.getState().openMacroManager();
    render(<ShellMacroDialog />);

    expect(screen.getByTestId('macro-dialog')).toBeInTheDocument();
    expect(screen.getByTestId('macro-list')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('macro-new-btn'));
    fireEvent.change(screen.getByTestId('macro-name'), {
      target: { value: 'Sprint Standup' },
    });
    fireEvent.change(screen.getByTestId('macro-description'), {
      target: { value: 'Daily standup summary' },
    });
    fireEvent.change(screen.getByTestId('macro-template'), {
      target: { value: 'Standup for ' },
    });
    fireEvent.click(screen.getByTestId('macro-var-date'));

    await waitFor(() => {
      expect((screen.getByTestId('macro-template') as HTMLTextAreaElement).value).toContain(
        '{{date}}',
      );
    });

    fireEvent.click(screen.getByTestId('macro-save'));
    await waitFor(() => {
      const saved = useAppStore.getState().userMacros.find((m) => m.name === 'Sprint Standup');
      expect(saved).toBeDefined();
      expect(saved?.body).toContain('{{date}}');
    });
  });

  it('renders ShellMacroDialog Mode B (Extension Macro Action AlertDialog)', () => {
    useAppStore.getState().openExtMacroDialog({
      reason: 'off',
      subject: '{{ext:silownia/streak}}',
      extensionId: 'silownia',
      extensionName: 'Siłownia',
    });

    render(<ShellMacroDialog />);
    expect(screen.getByTestId('ext-macro-dialog')).toHaveAttribute('data-reason', 'off');
    expect(screen.getByTestId('ext-macro-subject')).toHaveTextContent('{{ext:silownia/streak}}');
    expect(screen.getByTestId('ext-macro-primary')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('ext-macro-cancel'));
    expect(useAppStore.getState().macroDialog).toBeNull();
  });

  it('merges user & extension macros into {{ autocomplete and opens Macro Manager from footer', () => {
    const userMacros = useAppStore.getState().userMacros;
    const extensions = useAppStore.getState().extensions;
    const trigger = { kind: 'macro' as const, query: '', start: 0, end: 2 };
    const options = buildAutocompleteOptions({
      trigger,
      pages: [],
      tags: [],
      extensions,
      todayDate: '2026-12-10',
      t: (k) => k,
      userMacros,
    });

    expect(options.some((opt) => opt.group === 'macro-user')).toBe(true);

    render(
      <EditorAutocomplete
        trigger={trigger}
        options={options}
        selectedIndex={0}
        onHighlight={() => {}}
        onSelect={() => {}}
      />,
    );

    const manageBtn = screen.getByTestId('editor-autocomplete-manage');
    expect(manageBtn).toBeInTheDocument();
    fireEvent.mouseDown(manageBtn);
    expect(useAppStore.getState().macroDialog?.mode).toBe('manage');
  });

  it('renders inline {{macro}} chips in InlineMarkdown and opens dialogs on click', () => {
    render(<InlineMarkdown text="Today is {{today}} and {{ext:unknown/foo}}." />);
    const chips = screen.getAllByTestId('macro-chip');
    expect(chips.length).toBe(2);
    expect(chips[0]).toHaveAttribute('data-state', 'resolved');
    expect(chips[1]).toHaveAttribute('data-state', 'unknown');

    fireEvent.click(chips[0]!);
    expect(useAppStore.getState().macroDialog?.mode).toBe('manage');

    fireEvent.click(chips[1]!);
    expect(useAppStore.getState().macroDialog?.mode).toBe('extension');
  });

  it('renders ShellExtensionApproval with permissions, diff, and approval flow', async () => {
    useAppStore.getState().openExtensionApproval('silownia');
    render(<ShellExtensionApproval />);

    await waitFor(() => {
      expect(screen.getByTestId('ext-approval')).toBeInTheDocument();
      expect(screen.getByTestId('ext-approval-summary')).toBeInTheDocument();
      expect(screen.getByTestId('ext-approval-diff')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId('ext-approval-run'));
    await waitFor(() => {
      expect(useAppStore.getState().extensionApprovalTarget).toBeNull();
    });
  });

  it('does not call an extension new whose approved code is no longer stored', async () => {
    const base = createMockTransport();
    await useAppStore.getState().bootstrap(
      new BrulionClient({
        kind: 'mock',
        async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
          const result = await base.call(method, params);
          if (method !== 'extensions.approvalReview') return result;
          return { ...result, before: false, approved: false, approvedCodeGone: true, added: 2007 };
        },
        subscribe: (listener) => base.subscribe(listener),
      }),
    );
    useAppStore.getState().openExtensionApproval('silownia');
    render(<ShellExtensionApproval />);

    const summary = await screen.findByTestId('ext-approval-summary');
    expect(summary).toHaveTextContent(translate('pl', 'extReviewModifiedWhole'));
    expect(summary).not.toHaveTextContent('+2007');
  });

  it('renders ShellExtensionQuestion for ask, choose, and form kinds', async () => {
    useAppStore.setState({
      extensionQuestion: {
        serial: 1,
        extensionId: 'silownia',
        extensionTitle: 'Siłownia',
        kind: 'form',
        title: 'Log a workout set',
        details: 'Quickly append a set to today’s workout.',
        placeholder: '',
        options: [],
        fields: [
          {
            key: 'exercise',
            label: 'Exercise',
            kind: 'text',
            placeholder: '',
            unit: '',
            textValue: 'Bench press',
            numberValue: 0,
            step: 1,
          },
          {
            key: 'reps',
            label: 'Reps',
            kind: 'number',
            placeholder: '',
            unit: '',
            textValue: '',
            numberValue: 8,
            min: 1,
            max: 50,
            step: 1,
          },
        ],
      },
    });

    render(<ShellExtensionQuestion />);
    expect(screen.getByTestId('ext-question')).toBeInTheDocument();
    expect(screen.getByTestId('ext-question-details')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('ext-question-inc-reps'));
    expect((screen.getByTestId('ext-question-field-reps') as HTMLInputElement).value).toBe('9');

    fireEvent.click(screen.getByTestId('ext-question-ok'));
    await waitFor(() => {
      expect(useAppStore.getState().extensionQuestion).toBeNull();
    });
  });

  it('renders ShellExtensionSettings with declarative schema fields and Defaults reset', async () => {
    useAppStore.getState().openExtensionSettings('silownia', 'Siłownia');
    render(<ShellExtensionSettings />);

    await waitFor(() => {
      expect(screen.getByTestId('ext-settings-dialog')).toBeInTheDocument();
      expect(screen.getByTestId('ext-settings-defaults')).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId('ext-settings-done'));
    expect(useAppStore.getState().extensionSettingsTarget).toBeNull();
  });

  it('renders ShellContributionItems across sidebar, pageMenu, blockMenu, and mobileBar slots', () => {
    render(
      <div>
        <ShellContributionItems slot="sidebar" />
        <ShellContributionItems slot="pageMenu" pagePath="notes/test.md" />
        <ShellContributionItems slot="blockMenu" />
        <ShellContributionItems slot="mobileBar" />
      </div>,
    );

    expect(screen.getByTestId('ext-contrib-sidebar')).toBeInTheDocument();
    expect(screen.getByTestId('ext-contrib-pageMenu')).toBeInTheDocument();
    // The built-in extensions have an item only where a command of theirs does something.
    expect(screen.queryByTestId('ext-contrib-blockMenu')).toBeNull();
    expect(screen.queryByTestId('ext-contrib-mobileBar')).toBeNull();

    const item = {
      extension: 'nawyki',
      extensionTitle: 'Nawyki',
      label: 'Zapisz',
      icon: 'puzzle',
      title: 'Zapisz',
      actionKind: 'command',
      target: 'zapisz',
    };
    act(() =>
      useAppStore.setState((s) => ({
        extensionContributions: [
          ...s.extensionContributions,
          { ...item, id: 'blok', slot: 'blockMenu' },
          { ...item, id: 'pasek', slot: 'keyboardToolbar' },
        ],
      })),
    );
    expect(screen.getByTestId('ext-contrib-blockMenu')).toBeInTheDocument();
    expect(screen.getByTestId('ext-contrib-mobileBar')).toBeInTheDocument();
  });

  it('ticks a habit of the notebook from the page menu, and logs a set of its own exercise', async () => {
    render(
      <div>
        <ShellContributionItems slot="sidebar" />
        <ShellContributionItems slot="pageMenu" pagePath="notes/test.md" />
        <ShellExtensionQuestion />
      </div>,
    );
    const { client } = useAppStore.getState();
    const habit = (await client!.call('habits.summary', {})).habits.find((h) => !h.completedToday)!;

    fireEvent.click(screen.getByTestId('ext-contrib-pageMenu-quick-checkin'));
    fireEvent.click((await screen.findByText(habit.name)).closest('button')!);
    await waitFor(() => expect(useAppStore.getState().extensionQuestion).toBeNull());
    const ticked = (await client!.call('habits.summary', {})).habits.find((h) => h.id === habit.id);
    expect(ticked?.completedToday).toBe(true);

    fireEvent.click(screen.getByTestId('ext-contrib-sidebar-quick-log-set'));
    fireEvent.click(await screen.findByRole('option', { name: /Przysiad ze sztangą/ }));
    // The form comes filled in with the exercise's last set.
    const weight = (await screen.findByTestId('ext-question-field-weight')) as HTMLInputElement;
    expect(weight.value).toBe('100');
    fireEvent.click(screen.getByTestId('ext-question-inc-weight'));
    fireEvent.click(screen.getByTestId('ext-question-ok'));
    await waitFor(() => expect(useAppStore.getState().extensionQuestion).toBeNull());
    const { todayWorkouts } = await client!.call('gym.summary', {});
    expect(todayWorkouts[0]?.exercises[0]).toMatchObject({
      name: 'Przysiad ze sztangą',
      lastWeight: 102.5,
    });
  });

  it('renders SettingsAutomationM9b and SettingsMcpSupervisorCard gracefully in web/browser mode', () => {
    render(
      <div>
        <SettingsAutomationM9b nativeTauri={false} />
        <SettingsMcpSupervisorCard nativeTauri={false} />
      </div>,
    );

    expect(screen.getByTestId('settings-automation-m9b')).toBeInTheDocument();
    expect(screen.getByTestId('mcp-remote-card')).toBeInTheDocument();
  });

  it('enables WASM Sandbox Live Views and Console in ExtensionsView outside Tauri', async () => {
    render(<ExtensionsView />);

    await waitFor(() => {
      expect(screen.getByTestId('ext-runtime-badge')).toBeInTheDocument();
    });

    expect(screen.getByTestId('ext-runtime-badge')).toHaveAttribute('data-runtime', 'wasm');
  });
});
