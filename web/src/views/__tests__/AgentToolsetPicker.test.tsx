import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { translate } from '@/i18n';
import { BrulionClient } from '@/rpc/client';
import type { PluginTranscriptEventDto, UiLanguage } from '@/rpc/protocol';
import { createMockTransport } from '@/rpc/transports/mock';
import { useAppStore } from '@/store/appStore';
import { AgentToolsetPicker, PluginTranscriptEvents } from '../AgentToolsetPicker';

describe('AgentToolsetPicker & PluginTranscriptEvents', () => {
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

  it('opens popover, switches thread preset, and toggles per-thread switchedTools via RPC', async () => {
    const client = await setupStore('en', false);
    const created = await client.call('agents.send', {
      message: 'Start workout review',
      mode: 'notes',
      notesAccess: true,
    });
    const threadId = created.thread.id;
    const callSpy = vi.spyOn(client, 'call');
    const onSelectPreset = vi.fn();
    const onToggleToolset = vi.fn();

    render(
      <AgentToolsetPicker
        threadId={threadId}
        projectId={created.thread.project}
        notesAccess={true}
        onSelectPreset={onSelectPreset}
        onToggleToolset={onToggleToolset}
      />,
    );

    const trigger = await screen.findByTestId('agent-toolset-picker-btn');
    fireEvent.click(trigger);

    const popover = await screen.findByTestId('agent-toolset-popover');
    expect(popover).toBeInTheDocument();

    // Select an agent preset
    const presetSelect = screen.getByTestId('agent-preset-select') as HTMLSelectElement;
    fireEvent.change(presetSelect, { target: { value: 'gym-coach' } });
    await waitFor(() => {
      expect(onSelectPreset).toHaveBeenCalledWith('gym-coach');
    });

    // Toggle per-thread toolset switch
    const toggle = await screen.findByTestId('agent-toolset-toggle-silownia:workouts');
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByTestId('agent-toolset-source-silownia:workouts').textContent).toBe(
      translate('en', 'pluginProfileSourceBuiltin'),
    );

    fireEvent.click(toggle);

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('plugins.toolsets.set', {
        scope: 'thread',
        scopeId: threadId,
        toolsetKey: 'silownia:workouts',
        enabled: false,
      });
      expect(onToggleToolset).toHaveBeenCalledWith('silownia:workouts', false);
    });

    await waitFor(() => {
      expect(screen.getByTestId('agent-toolset-toggle-silownia:workouts')).toHaveAttribute(
        'aria-checked',
        'false',
      );
      expect(screen.getByTestId('agent-toolset-source-silownia:workouts').textContent).toBe(
        translate('en', 'pluginProfileSourceThread'),
      );
    });

    // Reset thread override back to inherit
    const resetBtn = screen.getByTestId('agent-toolset-reset-silownia:workouts');
    fireEvent.click(resetBtn);
    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith('plugins.toolsets.set', {
        scope: 'thread',
        scopeId: threadId,
        toolsetKey: 'silownia:workouts',
      });
    });
  });

  it('displays veto banner and disables toolset switches when notesAccess is off', async () => {
    await setupStore('en', false);

    render(
      <AgentToolsetPicker
        notesAccess={false}
        onSelectPreset={vi.fn()}
        onToggleToolset={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('agent-toolset-picker-btn'));

    const vetoBanner = await screen.findByTestId('agent-toolset-veto-notes');
    expect(vetoBanner.textContent).toContain(translate('en', 'agentToolsetVetoNotesOff'));

    const sourceBadge = await screen.findByTestId('agent-toolset-source-silownia:workouts');
    expect(sourceBadge.textContent).toBe(translate('en', 'pluginProfileSourceVeto'));

    const vetoBadge = screen.getByTestId('agent-toolset-veto-silownia:workouts');
    expect(vetoBadge.textContent).toBe(translate('en', 'pluginProfileLockNotesAccess'));

    expect(screen.getByTestId('agent-toolset-toggle-silownia:workouts')).toBeDisabled();
  });

  it('displays restricted mode veto banner and forwards restrictedMode=true to plugins.profile.get', async () => {
    const client = await setupStore('en', true);
    const callSpy = vi.spyOn(client, 'call');

    render(
      <AgentToolsetPicker
        notesAccess={true}
        onSelectPreset={vi.fn()}
        onToggleToolset={vi.fn()}
      />,
    );

    fireEvent.click(await screen.findByTestId('agent-toolset-picker-btn'));

    await waitFor(() => {
      expect(callSpy).toHaveBeenCalledWith(
        'plugins.profile.get',
        expect.objectContaining({ restrictedMode: true, notesAccess: true }),
      );
    });
    const restrictedBanner = await screen.findByTestId('agent-toolset-veto-restricted');
    expect(restrictedBanner.textContent).toContain(translate('en', 'agentToolsetVetoRestricted'));
  });

  it('renders PluginTranscriptEvents accessible disclosure with plugin ID, stage, outcome badge, summary, and elapsed ms', async () => {
    await setupStore('pl', false);

    const { container: emptyContainer } = render(<PluginTranscriptEvents events={[]} />);
    expect(emptyContainer.firstChild).toBeNull();

    const events: PluginTranscriptEventDto[] = [
      {
        pluginId: 'straznik',
        generation: 2,
        stage: 'tools/pre-execute',
        outcome: 'denied',
        summary: 'Zablokowano zapis poza dozwolonym zakresem: ąćęłńóśźż.',
        toolName: 'page.write',
        elapsedMs: 14,
        timestampMs: 1700000000000,
      },
      {
        pluginId: 'asystent',
        generation: 1,
        stage: 'prompt-section',
        outcome: 'applied',
        summary: 'Dodano kontekst dziennika.',
        elapsedMs: 6,
        timestampMs: 1700000000050,
      },
    ];

    render(<PluginTranscriptEvents events={events} />);

    const disclosure = screen.getByTestId('plugin-transcript-events');
    expect(disclosure.tagName).toBe('DETAILS');
    expect(disclosure.textContent).toContain(
      translate('pl', 'pluginTranscriptEventsHeading', { count: 2 }),
    );
    expect(disclosure.textContent).toContain('straznik');
    expect(disclosure.textContent).toContain('tools/pre-execute · page.write');
    expect(disclosure.textContent).toContain(translate('pl', 'pluginTranscriptOutcomeDenied'));
    expect(disclosure.textContent).toContain('ąćęłńóśźż');
    expect(disclosure.textContent).toContain('14 ms');
    expect(disclosure.textContent).toContain('asystent');
    expect(disclosure.textContent).toContain(translate('pl', 'pluginTranscriptOutcomeApplied'));
  });

  it('maintains EN/PL/DE copy parity in AgentToolsetPicker and PluginTranscriptEvents', async () => {
    const sampleEvents: PluginTranscriptEventDto[] = [
      {
        pluginId: 'audit-plugin',
        generation: 1,
        stage: 'tools/post-execute',
        outcome: 'warning',
        summary: 'Output redacted.',
        elapsedMs: 9,
        timestampMs: 1700000000100,
      },
    ];

    for (const lang of ['en', 'pl', 'de'] as const) {
      await setupStore(lang, false);
      render(
        <>
          <AgentToolsetPicker
            notesAccess={true}
            onSelectPreset={vi.fn()}
            onToggleToolset={vi.fn()}
          />
          <PluginTranscriptEvents events={sampleEvents} />
        </>,
      );

      fireEvent.click(await screen.findByTestId('agent-toolset-picker-btn'));
      const popover = await screen.findByTestId('agent-toolset-popover');
      expect(popover.textContent).toContain(translate(lang, 'agentToolsetPresetLabel'));
      expect(popover.textContent).toContain(translate(lang, 'agentToolsetListHeading'));

      const eventsEl = screen.getByTestId('plugin-transcript-events');
      expect(eventsEl.textContent).toContain(
        translate(lang, 'pluginTranscriptEventsHeading', { count: 1 }),
      );
      expect(eventsEl.textContent).toContain(translate(lang, 'pluginTranscriptOutcomeWarning'));
      cleanup();
    }
  });
});
