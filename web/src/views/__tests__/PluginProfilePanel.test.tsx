import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { translate } from '@/i18n';
import { BrulionClient } from '@/rpc/client';
import type { ResolvedPluginProfileDto, UiLanguage } from '@/rpc/protocol';
import { createMockTransport } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { ExtensionsView } from '../ExtensionsView';
import { PluginProfilePanel } from '../PluginProfilePanel';

function buildFixtureProfile(overrides: Partial<ResolvedPluginProfileDto> = {}): ResolvedPluginProfileDto {
  return {
    layers: [
      {
        layer: 'builtin',
        label: 'Built-in defaults',
        pluginOverrides: { silownia: true, nawyki: true },
        toolsetOverrides: { 'silownia:workouts': true },
        presetIds: ['notes-writer', 'researcher'],
        warnings: [],
      },
      {
        layer: 'notebook',
        label: 'Notebook profile',
        sourcePath: '.brulion/profile.toml',
        pluginOverrides: { 'vault-helper': true },
        toolsetOverrides: { 'vault-helper:search': true },
        presetIds: ['vault-study'],
        warnings: [
          '.brulion/profile.toml line 4: key `approved` is forbidden in synced notebook profiles',
        ],
      },
      {
        layer: 'device',
        label: 'Device overrides',
        pluginOverrides: {},
        toolsetOverrides: {},
        presetIds: [],
        warnings: [],
      },
      {
        layer: 'session',
        label: 'Session & thread overrides',
        pluginOverrides: {},
        toolsetOverrides: {},
        presetIds: [],
        warnings: [],
      },
    ],
    effectivePlugins: [
      {
        id: 'silownia',
        name: 'Siłownia',
        enabled: true,
        builtIn: true,
        approved: true,
        source: 'builtin',
      },
      {
        id: 'vault-helper',
        name: 'Pomocnik notatnika',
        enabled: false,
        builtIn: false,
        approved: false,
        source: 'veto',
        lockedReason: 'unapproved',
      },
    ],
    effectiveToolsets: [
      {
        key: 'silownia:workouts',
        pluginId: 'silownia',
        toolsetId: 'workouts',
        label: 'Workouts',
        enabled: true,
        source: 'builtin',
        tools: [
          {
            name: 'list_workouts',
            description: 'List workouts',
            mutates: false,
            inputSchema: { type: 'object', properties: {} },
          },
          {
            name: 'log_set',
            description: 'Log set',
            mutates: true,
            inputSchema: { type: 'object', properties: {} },
          },
        ],
      },
    ],
    presets: [
      {
        id: 'notes-writer',
        label: 'Notes writer',
        description: 'Writing notes.',
        mode: 'notes',
        notesAccess: true,
        source: 'builtin',
      },
    ],
    seams: [
      {
        pluginId: 'asystent',
        pluginName: 'Asystent',
        generation: 1,
        seam: 'prompt-sections',
        key: 'vault-context',
        label: 'Vault context',
        enabled: true,
      },
    ],
    middleware: [
      {
        stage: 'tools/pre-execute',
        pluginId: 'guard-a',
        pluginName: 'Guard A',
        generation: 1,
        priority: 100,
        active: true,
        capped: false,
      },
      {
        stage: 'tools/pre-execute',
        pluginId: 'guard-overflow',
        pluginName: 'Guard Overflow',
        generation: 1,
        priority: 1,
        active: false,
        capped: true,
      },
    ],
    warnings: [
      '.brulion/profile.toml line 4: key `approved` is forbidden in synced notebook profiles',
    ],
    ...overrides,
  };
}

describe('PluginProfilePanel', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  async function setupStore(language: UiLanguage = 'en', restrictedMode = false) {
    const client = new BrulionClient(createMockTransport({ language }));
    await act(async () => {
      await useAppStore.getState().bootstrap(client);
      useAppStore.setState({ language, restrictedMode });
    });
    return client;
  }

  it('renders all 4 declarative layers, warnings for rejected notebook approval keys, seams, and middleware chains', async () => {
    const client = await setupStore('en', false);
    const fixture = buildFixtureProfile();
    const callSpy = vi.spyOn(client, 'call').mockImplementation(async (method, params) => {
      if (method === 'plugins.profile.get') {
        return fixture as never;
      }
      return (client as unknown as { transport: { call: (m: string, p: unknown) => Promise<unknown> } }).transport.call(
        method,
        params,
      ) as never;
    });

    render(<PluginProfilePanel />);

    await waitFor(() => {
      expect(screen.getByTestId('plugin-profile-layer-builtin')).toBeInTheDocument();
    });
    expect(screen.getByTestId('plugin-profile-layer-notebook')).toBeInTheDocument();
    expect(screen.getByTestId('plugin-profile-layer-device')).toBeInTheDocument();
    expect(screen.getByTestId('plugin-profile-layer-session')).toBeInTheDocument();

    const warnings = screen.getByTestId('plugin-profile-warnings');
    expect(warnings.textContent).toContain('approved');
    expect(warnings.textContent).toContain(translate('en', 'pluginProfileWarningsHint'));

    expect(screen.getByTestId('plugin-profile-seams').textContent).toContain('Vault context');
    expect(screen.getByTestId('plugin-profile-seams').textContent).toContain('prompt-sections');
    expect(screen.getByTestId('plugin-profile-middleware').textContent).toContain('Guard A');
    expect(screen.getByTestId('plugin-profile-middleware').textContent).toContain(
      translate('en', 'pluginProfileMiddlewareCapped'),
    );

    // Unapproved vault plugin switch is disabled (hard security veto)
    expect(screen.getByTestId('plugin-profile-plugin-switch-vault-helper')).toBeDisabled();
    expect(callSpy).toHaveBeenCalledWith(
      'plugins.profile.get',
      expect.objectContaining({ restrictedMode: false }),
    );
  });

  it('passes restrictedMode to plugins.profile.get and displays restricted mode banner', async () => {
    const client = await setupStore('en', true);
    const callSpy = vi.spyOn(client, 'call');

    render(<PluginProfilePanel />);

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'plugins.profile.get',
        expect.objectContaining({ restrictedMode: true }),
      );
    });
    const banner = screen.getByTestId('plugin-profile-restricted-banner');
    expect(banner.textContent).toContain(translate('en', 'pluginProfileRestrictedNotice'));
  });

  it('updates device plugin and toolset overrides via RPC and supports resetting back to inherit', async () => {
    const client = await setupStore('en', false);
    const callSpy = vi.spyOn(client, 'call');

    render(<PluginProfilePanel />);

    const pluginSwitch = await screen.findByTestId('plugin-profile-plugin-switch-silownia');
    expect(pluginSwitch).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(pluginSwitch);

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'plugins.profile.setDeviceOverride',
        expect.objectContaining({
          plugins: { silownia: false },
          scope: expect.objectContaining({ restrictedMode: false }),
        }),
      );
    });
    await waitFor(() => {
      expect(screen.getByTestId('plugin-profile-plugin-switch-silownia')).toHaveAttribute(
        'aria-checked',
        'false',
      );
    });

    const resetBtn = await screen.findByTestId('plugin-profile-plugin-reset-silownia');
    fireEvent.click(resetBtn);

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'plugins.profile.setDeviceOverride',
        expect.objectContaining({
          plugins: { silownia: null },
        }),
      );
    });
    await waitFor(() => {
      expect(screen.getByTestId('plugin-profile-plugin-switch-silownia')).toHaveAttribute(
        'aria-checked',
        'true',
      );
    });

    // Now toggle toolset override via plugins.toolsets.set
    const toolsetSwitch = await screen.findByTestId('plugin-profile-toolset-switch-silownia:workouts');
    expect(toolsetSwitch).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toolsetSwitch);

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('plugins.toolsets.set', {
        scope: 'global',
        toolsetKey: 'silownia:workouts',
        enabled: false,
      });
    });
    await waitFor(() => {
      expect(screen.getByTestId('plugin-profile-toolset-switch-silownia:workouts')).toHaveAttribute(
        'aria-checked',
        'false',
      );
    });
  });

  it('mounts inside ExtensionsView under the Profile tab with EN/PL/DE parity', async () => {
    for (const lang of ['en', 'pl', 'de'] as const) {
      await setupStore(lang, false);
      render(<ExtensionsView />);

      const profileTab = screen.getByTestId('extensions-tab-profile');
      expect(profileTab.textContent).toContain(translate(lang, 'extensionsTabProfile'));

      fireEvent.click(profileTab);

      const panel = await screen.findByTestId('plugin-profile-panel');
      expect(panel.textContent).toContain(translate(lang, 'pluginProfileTitle'));
      expect(panel.textContent).toContain(translate(lang, 'pluginProfileLayersHeading'));
      cleanup();
    }
  });
});
