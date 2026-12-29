import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type ExtensionAppOverlayDto,
  type ExtensionRuntimeDto,
  type ExtensionSummary,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ShellEvent,
} from '@/rpc';
import { ShellExtensionApproval } from '@/shell/ShellExtensionApproval';
import { useAppStore } from '@/store/appStore';
import { ExtensionHostView } from '@/views/ExtensionHostView';

/**
 * The notebook's own extensions in the window, with a shell and a native VM the test plays:
 * "Run this version" (one request, the hash of what was shown), the Extensions page that follows
 * `app load` and `app unload`, running a command to its end, and late answers of a notebook that
 * was left.
 */

const PAGE = 'page:Rozszerzenia/Żółw.md';

function summary(over: Partial<ExtensionSummary> = {}): ExtensionSummary {
  return {
    id: PAGE,
    name: 'Żółw',
    description: 'Luau',
    builtIn: false,
    enabled: false,
    trusted: false,
    commands: [],
    ...over,
  };
}

function overlay(over: Partial<ExtensionAppOverlayDto> = {}): ExtensionAppOverlayDto {
  return {
    commands: [],
    contributions: [],
    destinations: [],
    inputRules: [],
    live: [],
    replaced: [],
    revision: 1,
    tagStyles: [],
    themeVars: {},
    viewReplacements: [],
    ...over,
  };
}

/** The shell: the mock's, with the notebook's extensions and approvals as the test sets them. */
class Shell {
  extensions: ExtensionSummary[] = [summary()];
  overlay = overlay();
  hash = 'a'.repeat(64);
  calls: Array<{ method: string; params: unknown }> = [];
  /** Answers held back until the test lets them go, by method. */
  held = new Map<string, Array<() => void>>();
  private listeners = new Set<(e: ShellEvent) => void>();
  private base = createMockTransport();

  emit(event: ShellEvent) {
    for (const listener of this.listeners) listener(event);
  }

  changed() {
    this.emit({ type: 'extensions.changed', revision: 1 });
  }

  count(method: string) {
    return this.calls.filter((c) => c.method === method).length;
  }

  transport(): RpcTransport {
    return {
      kind: 'tauri',
      call: async <M extends RpcMethodName>(
        method: M,
        params: RpcParams<M>,
      ): Promise<RpcResult<M>> => {
        this.calls.push({ method, params });
        const answer = await this.answer(method, params);
        const waiting = this.held.get(method);
        if (waiting) await new Promise<void>((go) => waiting.push(go));
        return answer as RpcResult<M>;
      },
      subscribe: (listener) => {
        this.listeners.add(listener);
        const off = this.base.subscribe(listener);
        return () => {
          this.listeners.delete(listener);
          off();
        };
      },
    };
  }

  private async answer(method: RpcMethodName, params: unknown): Promise<unknown> {
    if (method === 'extensions.list') {
      return { extensions: this.extensions.map((e) => ({ ...e })), overlay: this.overlay };
    }
    if (method === 'extensions.approvalReview') {
      return {
        id: PAGE,
        path: 'Rozszerzenia/Żółw.md',
        title: 'Żółw',
        hash: this.hash,
        before: false,
        builtin: '',
        added: 1,
        removed: 0,
        permissions: ['write'],
        newPermissions: ['write'],
        diffLines: [{ kind: 'add', newLine: 1, text: `kod ${this.hash[0]}` }],
        approved: false,
      };
    }
    if (method === 'extensions.approveVersion') {
      const p = params as RpcParams<'extensions.approveVersion'>;
      if (p.expectedHash !== this.hash) {
        return { outcome: 'changed', hash: this.hash, state: 'approval', message: 'zmienione' };
      }
      this.extensions = [summary({ trusted: true, enabled: p.enable === true })];
      return { outcome: 'ok', hash: this.hash, state: 'on', message: 'Zatwierdzono i włączono' };
    }
    return this.base.call(method, params as never);
  }
}

/** The app's native side: the VM's list and what `invoke` was asked. */
function installNative(
  vm: { extensions: ExtensionRuntimeDto[] },
  handler: (cmd: string, args: Record<string, unknown>) => unknown = () => undefined,
) {
  let id = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') return id++;
    if (cmd === 'ipc_report_ui_state') return undefined;
    if (cmd === 'ext_vm_list') {
      return { available: true, vmVersion: 'Luau', activeVaultPath: '/v', extensions: vm.extensions };
    }
    return handler(cmd, args);
  });
  window.__TAURI_INTERNALS__ = {
    invoke,
    convertFileSrc: vi.fn((p: string) => p),
    transformCallback: vi.fn(() => id++),
    unregisterCallback: vi.fn(),
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: vi.fn() };
  return {
    invoke,
    calls: (cmd: string) => invoke.mock.calls.filter(([name]) => name === cmd),
  };
}

function runtime(over: Partial<ExtensionRuntimeDto> = {}): ExtensionRuntimeDto {
  return {
    id: PAGE,
    name: 'Żółw',
    description: 'Luau',
    builtin: false,
    enabled: true,
    permissions: [],
    path: 'Rozszerzenia/Żółw.md',
    commands: [],
    views: [],
    errors: [],
    ...over,
  };
}

function toasts(): string[] {
  return useAppStore.getState().toasts.map((toast) => toast.message);
}

const PRISTINE = useAppStore.getState();

beforeEach(() => {
  window.localStorage.clear();
  window.localStorage.setItem('brulion.restrictedMode', 'false');
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  useAppStore.setState({ restrictedMode: false, language: 'pl' });
});

afterEach(() => {
  cleanup();
  useAppStore.getState().dispose();
  useAppStore.setState(PRISTINE, true);
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  window.localStorage.clear();
  vi.restoreAllMocks();
});

describe('Run this version', () => {
  function open(shell: Shell) {
    useAppStore.setState({ client: new BrulionClient(shell.transport()) });
    useAppStore.getState().openExtensionApproval(PAGE);
    render(<ShellExtensionApproval />);
  }

  it('approves and switches on in one request, with the hash of the version shown', async () => {
    installNative({ extensions: [runtime()] });
    const shell = new Shell();
    open(shell);
    await screen.findByText('kod a');
    fireEvent.click(screen.getByTestId('ext-approval-run'));

    await waitFor(() => expect(useAppStore.getState().extensionApprovalTarget).toBeNull());
    expect(shell.calls.filter((c) => c.method === 'extensions.approveVersion')).toEqual([
      {
        method: 'extensions.approveVersion',
        params: {
          id: PAGE,
          path: 'Rozszerzenia/Żółw.md',
          expectedHash: 'a'.repeat(64),
          enable: true,
        },
      },
    ]);
    expect(useAppStore.getState().extensions[0]).toMatchObject({ enabled: true, trusted: true });
    expect(toasts()).toContain('Zatwierdzono i włączono');
  });

  it('runs nothing when the file changed after it was shown, until the new version is', async () => {
    installNative({ extensions: [runtime()] });
    const shell = new Shell();
    open(shell);
    await screen.findByText('kod a');
    shell.hash = 'b'.repeat(64);
    fireEvent.click(screen.getByTestId('ext-approval-run'));

    await screen.findByTestId('ext-approval-stale');
    expect(shell.extensions[0]).toMatchObject({ enabled: false, trusted: false });
    expect(screen.getByTestId('ext-approval-run')).toBeDisabled();

    fireEvent.click(screen.getByTestId('ext-approval-refresh'));
    await screen.findByText('kod b');
    fireEvent.click(screen.getByTestId('ext-approval-run'));
    await waitFor(() => expect(shell.extensions[0]).toMatchObject({ enabled: true }));
  });

  it('says what went wrong when it was approved but not switched on, or does not load', async () => {
    const vm = { extensions: [runtime({ enabled: false, errors: ['Żółw:3: błąd składni'] })] };
    installNative(vm);
    const shell = new Shell();
    const transport = shell.transport();
    let first = true;
    useAppStore.setState({
      client: new BrulionClient({
        ...transport,
        call: async (method, params) => {
          if (method === 'extensions.approveVersion' && first) {
            first = false;
            return {
              outcome: 'not_enabled',
              hash: '',
              state: 'off',
              message: 'Zatwierdzono, ale nie udało się włączyć',
            } as never;
          }
          return transport.call(method, params);
        },
      }),
    });
    useAppStore.getState().openExtensionApproval(PAGE);
    render(<ShellExtensionApproval />);
    await screen.findByText('kod a');
    fireEvent.click(screen.getByTestId('ext-approval-run'));
    await screen.findByText('Zatwierdzono, ale nie udało się włączyć');
    expect(useAppStore.getState().extensionApprovalTarget).not.toBeNull();

    fireEvent.click(screen.getByTestId('ext-approval-run'));
    await waitFor(() =>
      expect(toasts()).toContain(
        'Włączono „Żółw”, ale kod się nie wczytuje: Żółw:3: błąd składni',
      ),
    );
  });

  it('offers no such button in the browser, where the notebook’s Luau does not run', async () => {
    const shell = new Shell();
    open(shell);
    await screen.findByText('kod a');
    expect(screen.getByTestId('ext-approval-not-here')).toBeInTheDocument();
    expect(screen.queryByTestId('ext-approval-run')).toBeNull();
  });
});

describe('the Extensions page and extensions loaded for this run', () => {
  it('shows one that is loaded while it is open, and lets it be taken out', async () => {
    const vm: { extensions: ExtensionRuntimeDto[] } = { extensions: [runtime({ enabled: false })] };
    const shell = new Shell();
    const native = installNative(vm, (cmd) => {
      if (cmd !== 'ext_vm_unload_live') return undefined;
      vm.extensions = [runtime({ enabled: false })];
      return true;
    });
    render(<App client={new BrulionClient(shell.transport())} />);
    await screen.findByTestId('journal-view');
    await act(() => useAppStore.getState().navigate({ destination: 'extensions' }));
    const view = await screen.findByTestId('extensions-view');
    await within(view).findByText('Żółw');

    const live = runtime({ id: 'nowe', name: 'Nowe', live: 'Claude', path: undefined });
    vm.extensions = [...vm.extensions, live];
    shell.overlay = overlay({ live: ['nowe'] });
    act(() => shell.changed());

    const row = await waitFor(() => {
      const found = view.querySelector<HTMLElement>('[data-extension-id="nowe"]');
      expect(found).not.toBeNull();
      return found!;
    });
    expect(within(row).getByText('Na żywo · Claude')).toBeInTheDocument();
    // Nothing to switch or approve: a way out instead.
    expect(within(row).queryByRole('switch')).toBeNull();
    expect(within(row).queryByTestId('ext-approve-btn-nowe')).toBeNull();
    fireEvent.click(within(row).getByTestId('ext-live-remove-nowe'));
    await waitFor(() => expect(view.querySelector('[data-extension-id="nowe"]')).toBeNull());
    expect(native.calls('ext_vm_unload_live')[0]?.[1]).toEqual({ id: 'nowe' });
    expect(toasts()).toContain('Usunięto „Nowe”');

    // `app load` and `app unload` from outside, once more.
    vm.extensions = [...vm.extensions, live];
    act(() => shell.changed());
    await waitFor(() => expect(view.querySelector('[data-extension-id="nowe"]')).not.toBeNull());
    vm.extensions = [runtime({ enabled: false })];
    act(() => shell.changed());
    await waitFor(() => expect(view.querySelector('[data-extension-id="nowe"]')).toBeNull());
  });

  it('shows the commands of live code in the place of a plugin, not the plugin’s', async () => {
    const id = 'wasm:Wtyczki/Żółw.md';
    installNative({
      extensions: [runtime({ id, live: 'Claude', commands: [{ id: 'nowe', label: 'Nowe na żywo' }] })],
    });
    const shell = new Shell();
    shell.extensions = [
      summary({
        id,
        enabled: true,
        trusted: true,
        commands: [{ id: 'stare', title: 'Polecenie wtyczki' }],
      }),
    ];
    render(<App client={new BrulionClient(shell.transport())} />);
    await screen.findByTestId('journal-view');
    await act(() => useAppStore.getState().navigate({ destination: 'extensions' }));
    const view = await screen.findByTestId('extensions-view');
    expect(await within(view).findByText('Nowe na żywo')).toBeInTheDocument();
    expect(within(view).queryByText('Polecenie wtyczki')).toBeNull();
  });

  it('says that Restricted mode hides what an extension offers', async () => {
    installNative({ extensions: [] });
    const shell = new Shell();
    shell.extensions = [summary({ enabled: true, trusted: true })];
    render(<App client={new BrulionClient(shell.transport())} />);
    await screen.findByTestId('journal-view');
    await act(() => useAppStore.getState().navigate({ destination: 'extensions' }));
    await screen.findByTestId('extensions-view');
    expect(screen.queryByTestId('extensions-restricted-hint')).toBeNull();
    act(() => useAppStore.getState().setRestrictedMode(true));
    expect(await screen.findByTestId('extensions-restricted-hint')).toBeInTheDocument();
  });
});

describe('App Lock', () => {
  /** The app's native side, whose VM refuses everything while the app is locked. */
  function lockable(vm: { extensions: ExtensionRuntimeDto[] }) {
    const state = { locked: false };
    const native = installNative(vm, (cmd) => {
      if (cmd !== 'ext_vm_render_view') return undefined;
      if (state.locked) throw new Error('locked: Application is locked.');
      return { extensionId: PAGE, viewId: 'main', root: { type: 'heading', text: 'Panel żółwia' } };
    });
    const answer = native.invoke.getMockImplementation()!;
    native.invoke.mockImplementation(async (cmd, args) => {
      if (state.locked && cmd === 'ext_vm_list') throw new Error('locked: Application is locked.');
      return answer(cmd, args);
    });
    const lock = (locked: boolean) => {
      state.locked = locked;
      act(() =>
        useAppStore.setState((s) => ({ lockStatus: { ...s.lockStatus, locked, pinConfigured: true } })),
      );
    };
    return { native, lock };
  }

  it('the page asks the VM nothing while locked, and for its list after the unlock', async () => {
    const vm = { extensions: [runtime({ commands: [{ id: 'a', label: 'Stare polecenie' }] })] };
    const { native, lock } = lockable(vm);
    const shell = new Shell();
    shell.extensions = [summary({ enabled: true, trusted: true })];
    render(<App client={new BrulionClient(shell.transport())} />);
    await screen.findByTestId('journal-view');
    await act(() => useAppStore.getState().navigate({ destination: 'extensions' }));
    const view = await screen.findByTestId('extensions-view');
    await within(view).findByText('Stare polecenie');

    lock(true);
    const asked = native.calls('ext_vm_list').length;
    vm.extensions = [runtime({ commands: [{ id: 'b', label: 'Nowe polecenie' }] })];
    const revision = useAppStore.getState().extensionsRevision;
    act(() => shell.changed());
    await waitFor(() => expect(useAppStore.getState().extensionsRevision).toBe(revision + 1));
    expect(native.calls('ext_vm_list')).toHaveLength(asked);
    expect(within(view).getByText('Stare polecenie')).toBeInTheDocument();

    lock(false);
    expect(await within(view).findByText('Nowe polecenie')).toBeInTheDocument();
  });

  it('a view that met the lock is drawn again after the unlock', async () => {
    const { lock } = lockable({ extensions: [runtime()] });
    render(<ExtensionHostView extensionId={PAGE} />);
    await screen.findByText('Panel żółwia');
    lock(true);
    // The system's theme changed meanwhile.
    act(() => useAppStore.setState((s) => ({ dark: !s.dark })));
    await screen.findByText(/Application is locked/);
    lock(false);
    expect(await screen.findByText('Panel żółwia')).toBeInTheDocument();
    expect(screen.queryByText(/Application is locked/)).toBeNull();
  });
});

describe('the VM follows the notebook’s Luau', () => {
  it('is asked once such an extension may run, not before and not in Restricted mode', async () => {
    const native = installNative({ extensions: [] });
    const shell = new Shell();
    render(<App client={new BrulionClient(shell.transport())} />);
    await screen.findByTestId('journal-view');
    await waitFor(() => expect(useAppStore.getState().extensions).toHaveLength(1));
    act(() => shell.changed());
    await waitFor(() => expect(shell.count('extensions.list')).toBeGreaterThan(1));
    expect(native.calls('ext_vm_list')).toHaveLength(0);

    act(() => useAppStore.getState().setRestrictedMode(true));
    shell.extensions = [summary({ enabled: true, trusted: true })];
    act(() => shell.changed());
    await waitFor(() => expect(useAppStore.getState().extensions[0]?.enabled).toBe(true));
    expect(native.calls('ext_vm_list')).toHaveLength(0);

    act(() => useAppStore.getState().setRestrictedMode(false));
    await waitFor(() => expect(native.calls('ext_vm_list')).toHaveLength(1));

    // Its code changed (approved anew): asked again; switched off: once more, to unload it.
    act(() => shell.changed());
    await waitFor(() => expect(native.calls('ext_vm_list')).toHaveLength(2));
    shell.extensions = [summary({ trusted: true })];
    act(() => shell.changed());
    await waitFor(() => expect(native.calls('ext_vm_list')).toHaveLength(3));
    act(() => shell.changed());
    await waitFor(() => expect(useAppStore.getState().extensions[0]?.enabled).toBe(false));
    expect(native.calls('ext_vm_list')).toHaveLength(3);
  });
});

describe('running a command', () => {
  function run(handler: Parameters<typeof installNative>[1]) {
    const native = installNative({ extensions: [] }, handler);
    const shell = new Shell();
    shell.extensions = [summary({ enabled: true, trusted: true })];
    useAppStore.setState({
      client: new BrulionClient(shell.transport()),
      extensions: shell.extensions,
      toasts: [],
    });
    return { native, shell };
  }
  const done = { ok: true, output: '', value: null, logs: [], mutatedPaths: [], elapsedMs: 1 };

  it('gives the VM the page on screen and shows the message with its tone', async () => {
    const { native, shell } = run(() => ({ ...done, toast: 'Zapisano', toastTone: 'warning' }));
    useAppStore.setState({
      activeDestination: 'page',
      activePage: { title: 'Żółta strona' } as never,
    });
    await useAppStore.getState().runExtensionCommand(PAGE, 'zapisz');
    expect(native.calls('ext_vm_run_command')[0]?.[1]).toEqual({
      extensionId: PAGE,
      commandId: 'zapisz',
      page: 'Żółta strona',
    });
    expect(useAppStore.getState().toasts).toMatchObject([
      { message: 'Zapisano', tone: 'warning' },
    ]);
    expect(shell.count('extensions.runCommand')).toBe(0);
  });

  it('shows the VM’s error, and does not ask the shell to report a success instead', async () => {
    const { shell } = run(() => ({ ...done, ok: false, error: 'no command x/y' }));
    await useAppStore.getState().runExtensionCommand(PAGE, 'nie-ma');
    expect(useAppStore.getState().toasts).toMatchObject([
      { message: 'no command x/y', tone: 'danger' },
    ]);
    expect(shell.count('extensions.runCommand')).toBe(0);
  });

  it('runs the command of an item its extension added in the VM too', async () => {
    const { native, shell } = run(() => ({ ...done, toast: 'Z paska' }));
    const button = {
      extension: PAGE,
      extensionTitle: 'Żółw',
      id: 'przycisk',
      slot: 'toolbar',
      label: 'Zapisz',
      icon: 'puzzle',
      title: 'Zapisz',
      actionKind: 'command',
      target: 'zapisz',
    };
    useAppStore.setState({ extensionOverlay: overlay({ contributions: [button] }) });
    await useAppStore.getState().activateExtensionContribution(button);
    expect(native.calls('ext_vm_run_command')[0]?.[1]).toMatchObject({
      extensionId: PAGE,
      commandId: 'zapisz',
    });
    expect(shell.count('extensions.activateContribution')).toBe(0);
    expect(toasts()).toEqual(['Z paska']);
  });

  it('runs the command of a built-in extension’s item in the VM, which has its habits', async () => {
    const { native, shell } = run(() => ({
      ...done,
      question: {
        serial: 3,
        kind: 'choose',
        extensionId: 'nawyki',
        extensionTitle: 'Nawyki',
        title: 'Co odhaczyć?',
        options: ['Picie wody'],
      },
    }));
    const [item] = (await useAppStore.getState().loadExtensionContributions()).filter(
      (known) => known.id === 'quick-checkin',
    );
    await useAppStore.getState().activateExtensionContribution(item!);
    expect(native.calls('ext_vm_run_command')[0]?.[1]).toMatchObject({
      extensionId: 'nawyki',
      commandId: 'tick',
    });
    expect(shell.count('extensions.activateContribution')).toBe(0);
    expect(useAppStore.getState().extensionQuestionNative?.nativeVm).toBe(true);
    expect(useAppStore.getState().extensionQuestion?.options).toEqual(['Picie wody']);
  });

  it('asks the shell for an item the shell itself carries out, and answers it once', async () => {
    const { native, shell } = run(() => done);
    const [item] = (await useAppStore.getState().loadExtensionContributions()).filter(
      (known) => known.id === 'quick-log-set',
    );
    await useAppStore.getState().activateExtensionContribution(item!);
    const asked = useAppStore.getState().extensionQuestion!;
    expect(asked.options).toEqual(['Przysiad ze sztangą']);

    const answer = useAppStore.getState().answerExtensionQuestion;
    await Promise.all([answer({ choice: asked.options[0]! }), answer({ choice: asked.options[0]! })]);
    expect(shell.count('extensions.answerQuestion')).toBe(1);
    expect(useAppStore.getState().extensionQuestion?.kind).toBe('form');
    await answer({ formValues: { weight: 105, reps: 3 } });
    expect(useAppStore.getState().extensionQuestion).toBeNull();
    expect(toasts()).toEqual(['Set logged: Przysiad ze sztangą 105 kg × 3']);
    expect(native.calls('ext_vm_answer_question')).toHaveLength(0);
  });

  it('answers a question of the shell while the VM still works on the answer to one of its own', async () => {
    let serial = 0;
    const answers: Array<(value: unknown) => void> = [];
    const { shell } = run((cmd) => {
      if (cmd === 'ext_vm_answer_question') return new Promise((resolve) => answers.push(resolve));
      const question = { serial, kind: 'ask', extensionId: PAGE, extensionTitle: 'Żółw', title: '?' };
      return { ...done, question };
    });
    const store = useAppStore.getState();
    const asked = () => useAppStore.getState().extensionQuestion;
    const [item] = (await store.loadExtensionContributions()).filter(
      (known) => known.id === 'quick-log-set',
    );
    // The VM and the shell each count their own questions: here both come to the same number.
    await store.activateExtensionContribution(item!);
    serial = asked()!.serial + 1;
    await store.answerExtensionQuestion({ cancelled: true });
    await store.runExtensionCommand(PAGE, 'pytaj');
    const answering = store.answerExtensionQuestion({ text: 'o żółwiach' });
    await waitFor(() => expect(asked()).toBeNull(), { timeout: 3000 });

    await store.activateExtensionContribution(item!);
    expect(asked()?.serial).toBe(serial);
    await store.answerExtensionQuestion({ choice: 'Przysiad ze sztangą' });
    expect(asked()?.kind).toBe('form');
    store.closeExtensionQuestion();
    await waitFor(() => expect(asked()).toBeNull());
    expect(shell.count('extensions.answerQuestion')).toBe(3);

    answers[0]!({ ...done, toast: 'Gotowe' });
    await answering;
    expect(toasts()).toEqual(['Gotowe']);
  });

  it('closes a question the shell does not wait for any more, and says that nothing was saved', async () => {
    const { shell } = run(() => done);
    const stale = {
      serial: 99,
      kind: 'choose',
      extensionId: 'silownia',
      extensionTitle: 'Siłownia',
      title: 'Wybierz ćwiczenie',
      details: '',
      placeholder: '',
      options: ['Przysiad ze sztangą'],
      fields: [],
    };
    useAppStore.getState().openExtensionQuestion(stale);
    await useAppStore.getState().answerExtensionQuestion({ choice: 'Przysiad ze sztangą' });
    expect(useAppStore.getState().extensionQuestion).toBeNull();
    expect(useAppStore.getState().toasts).toMatchObject([
      {
        message: 'This question is no longer waiting for an answer. Nothing was saved.',
        tone: 'danger',
      },
    ]);

    // Closing such a dialog is no news to anybody.
    useAppStore.setState({ toasts: [] });
    useAppStore.getState().openExtensionQuestion(stale);
    await useAppStore.getState().answerExtensionQuestion({ cancelled: true });
    expect(useAppStore.getState().extensionQuestion).toBeNull();
    expect(toasts()).toEqual([]);
    expect(shell.count('extensions.answerQuestion')).toBe(2);
  });

  it('says that it is working while the model takes its time, and goes when it has ended', async () => {
    let finish: (value: unknown) => void = () => undefined;
    run(() => new Promise((resolve) => (finish = resolve)));
    const running = useAppStore.getState().runExtensionCommand(PAGE, 'pytaj');
    await waitFor(() => expect(toasts()).toEqual(['„Żółw” wciąż pracuje…']), { timeout: 3000 });
    finish({ ...done, toast: 'Gotowe' });
    await running;
    expect(toasts()).toEqual(['Gotowe']);
  });

  it('takes one answer to a question, and closes it when the command goes on for long', async () => {
    const answers: Array<(value: unknown) => void> = [];
    const { native } = run((cmd) => {
      if (cmd === 'ext_vm_answer_question') return new Promise((resolve) => answers.push(resolve));
      return {
        ...done,
        question: {
          serial: 7,
          kind: 'ask',
          extensionId: PAGE,
          extensionTitle: 'Żółw',
          title: 'O czym?',
        },
      };
    });
    await useAppStore.getState().runExtensionCommand(PAGE, 'pytaj');
    expect(useAppStore.getState().extensionQuestion?.title).toBe('O czym?');
    const answering = useAppStore.getState().answerExtensionQuestion({ text: 'o żółwiach' });
    void useAppStore.getState().answerExtensionQuestion({ text: 'drugi raz' });
    await waitFor(() => expect(useAppStore.getState().extensionQuestion).toBeNull(), {
      timeout: 3000,
    });
    expect(toasts()).toEqual(['„Żółw” wciąż pracuje…']);
    answers[0]!({ ...done, toast: 'Żółwie są powolne' });
    await answering;
    expect(native.calls('ext_vm_answer_question')).toHaveLength(1);
    expect(toasts()).toEqual(['Żółwie są powolne']);
  });
});

describe('a late answer of another notebook', () => {
  const item = (label: string) => ({
    extension: PAGE,
    extensionTitle: 'Żółw',
    id: label,
    slot: 'toolbar',
    label,
    icon: 'puzzle',
    title: label,
  });

  it('brings neither its extensions nor their items into the notebook that is open now', async () => {
    const waiting: Array<{ method: string; answer: (value: unknown) => void }> = [];
    const transport = createMockTransport();
    const listeners = new Set<(e: ShellEvent) => void>();
    const client = new BrulionClient({
      kind: 'mock',
      call: ((method: RpcMethodName, params: never) => {
        if (method === 'extensions.contributions' || method === 'extensions.list') {
          return new Promise((resolve) =>
            waiting.push({ method, answer: resolve as (value: unknown) => void }),
          );
        }
        return transport.call(method, params);
      }) as RpcTransport['call'],
      subscribe: (listener) => {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
    });
    useAppStore.setState({ client, vaultPath: '/pierwszy' });
    const store = useAppStore.getState();
    const items = store.loadExtensionContributions();
    const list = store.loadExtensions();
    expect(waiting.map((w) => w.method)).toEqual(['extensions.contributions', 'extensions.list']);

    // Another notebook is opened, and its own answers come first.
    const opening = store.openVault('/drugi');
    await waitFor(() => expect(useAppStore.getState().vaultPath).not.toBe('/pierwszy'));
    const nowItems = useAppStore.getState().loadExtensionContributions();
    const nowList = useAppStore.getState().loadExtensions();
    for (const { method, answer } of waiting.slice(2)) {
      answer(
        method === 'extensions.list'
          ? { extensions: [summary({ id: 'page:drugi.md', name: 'Drugi' })], overlay: overlay() }
          : { revision: 2, items: [item('drugi')] },
      );
    }
    await nowItems;
    await nowList;
    expect(useAppStore.getState().extensionContributions.map((i) => i.label)).toEqual(['drugi']);

    waiting[0]!.answer({ revision: 1, items: [item('pierwszy')] });
    waiting[1]!.answer({ extensions: [summary({ name: 'Pierwszy' })], overlay: overlay() });
    await items;
    await list;
    expect(useAppStore.getState().extensionContributions.map((i) => i.label)).toEqual(['drugi']);
    expect(useAppStore.getState().extensions.map((e) => e.name)).toEqual(['Drugi']);

    for (const { method, answer } of waiting.slice(2)) {
      answer(method === 'extensions.list' ? { extensions: [] } : { revision: 3, items: [] });
    }
    await opening.catch(() => undefined);
  });
});
