import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import {
  BrulionClient,
  createMockTransport,
  type PlatformKind,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
  type ScheduleRuleDto,
  type WebhookRuleDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

function createSpyPlatformTransport(platform: PlatformKind): RpcTransport {
  const base = createMockTransport();
  return {
    kind: platform === 'web' ? 'mock' : 'tauri',
    async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
      const res = await base.call(method, params);
      if (method === 'app.bootstrap') {
        return {
          ...(res as RpcResult<'app.bootstrap'>),
          platform,
        } as RpcResult<M>;
      }
      return res;
    },
    subscribe(listener) {
      return base.subscribe(listener);
    },
  };
}

function installMockTauriInvoke(
  handler: (cmd: string, args: Record<string, unknown>) => unknown,
) {
  let cbId = 1;
  const invoke = vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
    if (cmd === 'plugin:event|listen') {
      return cbId++;
    }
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

async function openSettingsAutomationSection() {
  await screen.findByTestId('journal-view');
  fireEvent.click(
    within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
  );
  const settings = await screen.findByTestId('settings-view');
  fireEvent.click(within(settings).getByTestId('settings-nav-automation'));
  return within(settings).findByTestId('settings-automation-section');
}

beforeEach(() => {
  window.localStorage.clear();
  setViewportWidth(1280);
});

afterEach(() => {
  useAppStore.getState().dispose();
  delete window.__TAURI_INTERNALS__;
  delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
    .__TAURI_EVENT_PLUGIN_INTERNALS__;
  vi.restoreAllMocks();
});

describe('Wave 11B: Scheduled AI Conversations & Webhook Automation UI', () => {
  it('creates, runs, checks due, toggles, and deletes scheduled AI rules in Settings → AI', async () => {
    let rules: ScheduleRuleDto[] = [];

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'ai_get_config':
          return {
            provider: 'anthropic',
            baseUrl: '',
            model: 'claude-sonnet-4-5',
            hasApiKey: true,
            systemPrompt: '',
            effectiveModel: 'claude-sonnet-4-5',
          };
        case 'schedule_list':
          return { rules, dueCount: rules.filter((r) => r.isDue).length };
        case 'schedule_save': {
          const input = args.rule as Record<string, unknown>;
          const id = typeof input.id === 'string' && input.id ? input.id : 'sched_1';
          const saved: ScheduleRuleDto = {
            id,
            name: String(input.name ?? ''),
            enabled: input.enabled !== false,
            prompt: String(input.prompt ?? ''),
            kind: (input.kind as ScheduleRuleDto['kind']) ?? 'daily',
            hour: Number(input.hour ?? 9),
            minute: Number(input.minute ?? 0),
            weekday: Number(input.weekday ?? 1),
            dayOfMonth: Number(input.dayOfMonth ?? 1),
            intervalMinutes: Number(input.intervalMinutes ?? 60),
            targetMode: (input.targetMode as ScheduleRuleDto['targetMode']) ?? 'journal',
            targetPageTitle: String(input.targetPageTitle ?? ''),
            nextRunAt: '2026-12-08 08:15',
            isDue: true,
            lastRunAt: '',
            lastStatus: '',
            lastError: '',
          };
          const idx = rules.findIndex((r) => r.id === id);
          if (idx >= 0) {
            rules = rules.map((r) => (r.id === id ? saved : r));
          } else {
            rules = [...rules, saved];
          }
          return saved;
        }
        case 'schedule_run_now': {
          rules = rules.map((r) =>
            r.id === args.id
              ? { ...r, isDue: false, lastRunAt: '2026-12-08 08:16', lastStatus: 'ok' }
              : r,
          );
          return {
            ok: true,
            outputPagePath: 'journals/2026-12-08.md',
            replyPreview: 'Morning plan ready.',
            message: 'Saved scheduled AI response to journals/2026-12-08.md',
          };
        }
        case 'schedule_check_due':
          return { dueIds: rules.filter((r) => r.isDue).map((r) => r.id), rules };
        case 'schedule_delete':
          rules = rules.filter((r) => r.id !== args.id);
          return { ok: true };
        case 'webhook_list':
          return {
            listenerEnabled: false,
            listenerRunning: false,
            listenPort: 39481,
            baseUrl: 'http://127.0.0.1:39481',
            hooks: [],
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const automationSection = await openSettingsAutomationSection();

    const schedCard = await within(automationSection).findByTestId('settings-schedules-card');
    expect(within(schedCard).getByTestId('schedules-empty')).toBeInTheDocument();

    fireEvent.click(within(schedCard).getByTestId('schedule-add-btn'));
    const form = await within(schedCard).findByTestId('schedule-form');
    fireEvent.change(within(form).getByTestId('schedule-name-input'), {
      target: { value: 'Poranny przegląd' },
    });
    fireEvent.change(within(form).getByTestId('schedule-prompt-input'), {
      target: { value: 'Podsumuj otwarte zadania' },
    });
    fireEvent.change(within(form).getByTestId('schedule-time-input'), {
      target: { value: '08:15' },
    });
    fireEvent.click(within(form).getByTestId('schedule-save-btn'));

    const row = await within(schedCard).findByTestId('schedule-row-sched_1');
    expect(row).toHaveTextContent('Poranny przegląd');
    expect(row).toHaveTextContent('2026-12-08 08:15');

    fireEvent.click(within(schedCard).getByTestId('schedule-check-due-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('schedule_check_due', {}, undefined);
    });

    fireEvent.click(within(row).getByTestId('schedule-run-sched_1'));
    const runResult = await within(schedCard).findByTestId('schedule-run-result');
    expect(runResult).toHaveTextContent('journals/2026-12-08.md');
    expect(runResult).toHaveTextContent('Morning plan ready.');
    expect(invoke).toHaveBeenCalledWith('schedule_run_now', { id: 'sched_1' }, undefined);

    fireEvent.click(within(row).getByTestId('schedule-toggle-sched_1'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'schedule_save',
        expect.objectContaining({
          rule: expect.objectContaining({ id: 'sched_1', enabled: false }),
        }),
        undefined,
      );
    });

    fireEvent.click(within(row).getByTestId('schedule-delete-sched_1'));
    await within(schedCard).findByTestId('schedules-empty');
    expect(invoke).toHaveBeenCalledWith('schedule_delete', { id: 'sched_1' }, undefined);
  });

  it('manages loopback webhook listener, reveals one-time URL, rotates token, and tests payloads', async () => {
    let listenerRunning = false;
    let listenPort = 39481;
    let hooks: WebhookRuleDto[] = [];
    const rawToken1 = 'AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-abcde';
    const rawToken2 = 'ZyXwVuTsRqPoNmLkJiHgFeDcBa9876543210_-zyxwv';

    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'ai_get_config':
          return {
            provider: 'none',
            baseUrl: '',
            model: '',
            hasApiKey: false,
            systemPrompt: '',
            effectiveModel: '',
          };
        case 'schedule_list':
          return { rules: [], dueCount: 0 };
        case 'webhook_list':
          return {
            listenerEnabled: listenerRunning,
            listenerRunning,
            listenPort,
            baseUrl: `http://127.0.0.1:${listenPort}`,
            hooks,
          };
        case 'webhook_set_listener':
          listenerRunning = Boolean(args.enabled);
          listenPort = Number(args.port ?? listenPort);
          return {
            listenerEnabled: listenerRunning,
            listenerRunning,
            listenPort,
            baseUrl: `http://127.0.0.1:${listenPort}`,
            hooks,
          };
        case 'webhook_save': {
          const input = args.input as Record<string, unknown>;
          const isRotate = Boolean(input.rotateToken);
          const token = isRotate ? rawToken2 : rawToken1;
          const masked = `${token.slice(0, 4)}…`;
          const rule: WebhookRuleDto = {
            id: 'wh_1',
            name: String(input.name ?? ''),
            enabled: input.enabled !== false,
            maskedToken: masked,
            endpointPreview: `http://127.0.0.1:${listenPort}/hooks/${masked}`,
            prompt: String(input.prompt ?? ''),
            targetMode: (input.targetMode as WebhookRuleDto['targetMode']) ?? 'journal',
            targetPageTitle: String(input.targetPageTitle ?? ''),
            minIntervalSeconds: Number(input.minIntervalSeconds ?? 60),
            lastTriggeredAt: '',
            triggerCount: 0,
            lastStatus: '',
          };
          hooks = [rule];
          return {
            rule,
            createdToken: token,
            endpointUrl: `http://127.0.0.1:${listenPort}/hooks/${token}`,
          };
        }
        case 'webhook_test_trigger': {
          hooks = hooks.map((h) =>
            h.id === args.id
              ? { ...h, triggerCount: h.triggerCount + 1, lastTriggeredAt: '2026-12-08 14:00' }
              : h,
          );
          return {
            ok: true,
            statusCode: 200,
            outputPagePath: 'Webhook Inbox.md',
            bodyKind: 'json',
            preview: 'Captured event',
            message: 'Webhook processed and saved to Webhook Inbox.md',
          };
        }
        case 'webhook_delete':
          hooks = hooks.filter((h) => h.id !== args.id);
          return { ok: true };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const automationSection = await openSettingsAutomationSection();
    const whCard = await within(automationSection).findByTestId('settings-webhooks-card');

    // Start loopback listener on custom port
    fireEvent.change(within(whCard).getByTestId('webhook-port-input'), {
      target: { value: '39512' },
    });
    fireEvent.click(within(whCard).getByTestId('webhook-listener-toggle-btn'));
    await waitFor(() => {
      expect(within(whCard).getByTestId('webhook-listener-badge')).toHaveTextContent('Nasłuchuje');
    });
    expect(invoke).toHaveBeenCalledWith(
      'webhook_set_listener',
      { enabled: true, port: 39512 },
      undefined,
    );

    // Create webhook -> one-time raw URL shown in banner, masked preview in list
    fireEvent.change(within(whCard).getByTestId('webhook-name-input'), {
      target: { value: 'CI Hook' },
    });
    fireEvent.click(within(whCard).getByTestId('webhook-create-btn'));

    const createdUrl = await within(whCard).findByTestId('webhook-created-url');
    expect(createdUrl).toHaveTextContent(`http://127.0.0.1:39512/hooks/${rawToken1}`);

    const whRow = await within(whCard).findByTestId('webhook-row-wh_1');
    const preview = within(whRow).getByTestId('webhook-endpoint-preview-wh_1');
    expect(preview).toHaveTextContent('http://127.0.0.1:39512/hooks/AbCd…');
    expect(preview.textContent).not.toContain(rawToken1);

    // Trigger in-process test payload
    fireEvent.click(within(whRow).getByTestId('webhook-test-toggle-wh_1'));
    const testPanel = await within(whRow).findByTestId('webhook-test-panel');
    fireEvent.change(within(testPanel).getByTestId('webhook-test-payload-input'), {
      target: { value: '{"build":99}' },
    });
    fireEvent.click(within(testPanel).getByTestId('webhook-test-send-btn'));

    const testResult = await within(testPanel).findByTestId('webhook-test-result');
    expect(testResult).toHaveTextContent('HTTP 200');
    expect(testResult).toHaveTextContent('Webhook Inbox.md');
    expect(invoke).toHaveBeenCalledWith(
      'webhook_test_trigger',
      { id: 'wh_1', payload: '{"build":99}', contentType: 'application/json' },
      undefined,
    );

    // Rotate token -> banner reveals new token
    fireEvent.click(within(whRow).getByTestId('webhook-rotate-wh_1'));
    await waitFor(() => {
      expect(within(whCard).getByTestId('webhook-created-url')).toHaveTextContent(
        `http://127.0.0.1:39512/hooks/${rawToken2}`,
      );
    });

    // Delete webhook
    fireEvent.click(within(whRow).getByTestId('webhook-delete-wh_1'));
    await within(whCard).findByTestId('webhooks-empty');
  });

  it('shows compact Automations strip in AgentsView with 1-click run and Settings → AI jump', async () => {
    const invoke = installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'ai_get_config':
          return {
            provider: 'openai',
            baseUrl: '',
            model: 'gpt-4o-mini',
            hasApiKey: true,
            systemPrompt: '',
            effectiveModel: 'gpt-4o-mini',
          };
        case 'schedule_list':
          return {
            rules: [
              {
                id: 'sched_quick',
                name: 'Daily Digest',
                enabled: true,
                prompt: 'Digest notes',
                kind: 'daily',
                hour: 9,
                minute: 0,
                weekday: 1,
                dayOfMonth: 1,
                intervalMinutes: 60,
                targetMode: 'journal',
                targetPageTitle: '',
                nextRunAt: '2026-12-08 09:00',
                isDue: true,
                lastRunAt: '',
                lastStatus: '',
                lastError: '',
              },
            ],
            dueCount: 1,
          };
        case 'schedule_run_now':
          return {
            ok: true,
            outputPagePath: 'journals/2026-12-08.md',
            replyPreview: 'Done.',
            message: 'Saved scheduled AI response to journals/2026-12-08.md',
          };
        case 'webhook_list':
          return {
            listenerEnabled: true,
            listenerRunning: true,
            listenPort: 39481,
            baseUrl: 'http://127.0.0.1:39481',
            hooks: [],
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Agenci' }),
    );
    const agents = await screen.findByTestId('agents-view');
    const strip = await within(agents).findByTestId('agents-automations-strip');

    await waitFor(() => {
      expect(strip).toHaveTextContent('Harmonogramy: 1');
      expect(strip).toHaveTextContent('127.0.0.1:39481');
    });

    fireEvent.click(within(strip).getByTestId('agents-quick-run-schedule-btn'));
    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith('schedule_run_now', { id: 'sched_quick' }, undefined);
    });

    fireEvent.click(within(strip).getByTestId('agents-manage-automations-btn'));
    const settings = await screen.findByTestId('settings-view');
    const automationSection = await within(settings).findByTestId('settings-automation-section');
    await within(automationSection).findByTestId('settings-schedules-card');
    await within(automationSection).findByTestId('settings-webhooks-card');
  });

  it('renders Schedules and Webhooks only in Settings → Automation and excludes them from Settings → AI', async () => {
    installMockTauriInvoke((cmd) => {
      switch (cmd) {
        case 'ai_get_config':
          return {
            provider: 'anthropic',
            baseUrl: '',
            model: 'claude-sonnet-4-5',
            hasApiKey: true,
            systemPrompt: '',
            effectiveModel: 'claude-sonnet-4-5',
          };
        case 'schedule_list':
          return { rules: [], dueCount: 0 };
        case 'webhook_list':
          return {
            listenerEnabled: false,
            listenerRunning: false,
            listenPort: 39481,
            baseUrl: 'http://127.0.0.1:39481',
            hooks: [],
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Ustawienia' }),
    );
    const settings = await screen.findByTestId('settings-view');

    // AI section must NOT render Automation schedules/webhooks cards
    fireEvent.click(within(settings).getByTestId('settings-nav-ai'));
    const aiSection = await within(settings).findByTestId('settings-ai-section');
    expect(within(aiSection).queryByTestId('settings-schedules-card')).not.toBeInTheDocument();
    expect(within(aiSection).queryByTestId('settings-webhooks-card')).not.toBeInTheDocument();

    // Automation section renders them cleanly
    fireEvent.click(within(settings).getByTestId('settings-nav-automation'));
    const automationSection = await within(settings).findByTestId('settings-automation-section');
    expect(await within(automationSection).findByTestId('settings-schedules-card')).toBeInTheDocument();
    expect(await within(automationSection).findByTestId('settings-webhooks-card')).toBeInTheDocument();
  });

  it('blocks saving VaultRulesCard rules with empty or whitespace-only actionTarget for target-requiring actions', async () => {
    let savedRules: Array<Record<string, unknown>> = [];
    const invoke = installMockTauriInvoke((cmd, args) => {
      switch (cmd) {
        case 'ai_get_config':
          return {
            provider: 'none',
            baseUrl: '',
            model: '',
            hasApiKey: false,
            systemPrompt: '',
            effectiveModel: '',
          };
        case 'schedule_list':
          return { rules: [], dueCount: 0 };
        case 'webhook_list':
          return {
            listenerEnabled: false,
            listenerRunning: false,
            listenPort: 39481,
            baseUrl: 'http://127.0.0.1:39481',
            hooks: [],
          };
        case 'automation_rules_list':
          return {
            rules: savedRules,
            backgroundLoopActive: true,
            lastScheduleCheckAt: '',
          };
        case 'automation_rules_save': {
          const rule = args.rule as Record<string, unknown>;
          const dto = {
            id: 'rule_1',
            name: String(rule.name ?? ''),
            enabled: rule.enabled !== false,
            trigger: rule.trigger ?? 'task_completed',
            filterFolder: String(rule.filterFolder ?? ''),
            filterTag: String(rule.filterTag ?? ''),
            filterContains: String(rule.filterContains ?? ''),
            action: rule.action ?? 'append_to_page',
            actionTarget: String(rule.actionTarget ?? ''),
            actionPayload: String(rule.actionPayload ?? ''),
            cooldownSeconds: Number(rule.cooldownSeconds ?? 10),
            runCount: 0,
            lastTriggeredAt: '',
            lastStatus: '',
            lastError: '',
          };
          savedRules = [dto];
          return dto;
        }
        case 'automation_uri_status':
          return { policy: 'ask', hasKey: false, key: '', vaultPath: '/vault' };
        case 'hook_server_status':
          return {
            enabled: false,
            running: false,
            port: 39482,
            baseUrl: 'http://127.0.0.1:39482',
            hasToken: false,
            maskedToken: '',
            log: [],
          };
        default:
          return undefined;
      }
    });

    const client = new BrulionClient(createSpyPlatformTransport('linux'));
    render(<App client={client} />);
    const automationSection = await openSettingsAutomationSection();

    // Seed an extension command so run_extension_command has selectable commands as well
    useAppStore.setState((state) => ({
      extensions: [
        ...state.extensions,
        {
          id: 'silownia',
          name: 'Siłownia',
          description: '',
          builtIn: true,
          enabled: true,
          trusted: true,
          views: [],
          commands: [{ id: 'log', title: 'Dodaj serię' }],
        },
      ],
    }));

    const rulesCard = await within(automationSection).findByTestId('vault-rules-card');
    fireEvent.click(within(rulesCard).getByTestId('vault-rules-new-btn'));
    const form = await within(rulesCard).findByTestId('vault-rule-form');

    fireEvent.change(within(form).getByTestId('vault-rule-name'), {
      target: { value: 'Reguła żółć' },
    });

    // All three target-requiring actions must block empty or whitespace targets even when actionPayload defaults non-empty
    for (const action of ['append_to_page', 'add_tag', 'run_extension_command'] as const) {
      fireEvent.change(within(form).getByTestId('vault-rule-action'), {
        target: { value: action },
      });

      const saveBtn = within(form).getByTestId('vault-rule-save');
      expect(saveBtn).toBeDisabled();
      fireEvent.submit(form);
      expect(invoke).not.toHaveBeenCalledWith(
        'automation_rules_save',
        expect.anything(),
        undefined,
      );

      if (action !== 'run_extension_command') {
        fireEvent.change(within(form).getByTestId('vault-rule-target'), {
          target: { value: '   \t  ' },
        });
        expect(saveBtn).toBeDisabled();
        fireEvent.submit(form);
        expect(invoke).not.toHaveBeenCalledWith(
          'automation_rules_save',
          expect.anything(),
          undefined,
        );
      }
    }

    // Providing a valid Polish target enables saving and submits trimmed target
    fireEvent.change(within(form).getByTestId('vault-rule-action'), {
      target: { value: 'append_to_page' },
    });
    fireEvent.change(within(form).getByTestId('vault-rule-target'), {
      target: { value: '  Notatki/Żółć  ' },
    });

    const saveBtn = within(form).getByTestId('vault-rule-save');
    expect(saveBtn).not.toBeDisabled();
    fireEvent.click(saveBtn);

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith(
        'automation_rules_save',
        {
          rule: expect.objectContaining({
            name: 'Reguła żółć',
            action: 'append_to_page',
            actionTarget: 'Notatki/Żółć',
          }),
        },
        undefined,
      );
    });
  });
});
