import { act, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { en } from '@/i18n/en';
import { aiLocalModelsStatus, saveAiConfig } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { SettingsAiLocalSection } from './SettingsAiLocalSection';

const settle = () => new Promise((r) => setTimeout(r, 0));

describe('SettingsAiLocalSection draft runtime path', () => {
  beforeEach(() => {
    useAppStore.setState({ platform: 'linux', language: 'en', toasts: [] });
  });

  afterEach(() => {
    delete window.__TAURI_INTERNALS__;
    delete (window as { __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown })
      .__TAURI_EVENT_PLUGIN_INTERNALS__;
  });

  it('passes picked draft llama-server path with Polish diacritics to ai_local_models_status and updates UI before and after Save', async () => {
    const pickedPath = '/home/janusz/Narzędzia/żółw/llama-server';
    let persistedRuntimePath = '';
    const statusCalls: Array<unknown> = [];
    let cbId = 1;

    const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'plugin:event|listen') return cbId++;
      if (cmd === 'plugin:dialog|open') {
        return pickedPath;
      }
      if (cmd === 'ai_save_config') {
        const cfg = (args?.config ?? {}) as { localRuntimePath?: string };
        persistedRuntimePath = (cfg.localRuntimePath ?? '').trim();
        return {
          provider: 'local',
          baseUrl: '',
          model: '',
          hasApiKey: false,
          systemPrompt: '',
          effectiveModel: 'qwen-3b',
          localModelId: 'qwen-3b',
          localContextTokens: 8192,
          localRuntimePath: persistedRuntimePath,
        };
      }
      if (cmd === 'ai_local_models_status') {
        statusCalls.push(args);
        const draft = typeof args?.runtimePath === 'string' ? args.runtimePath.trim() : '';
        const effective = draft || persistedRuntimePath;
        const available = effective === pickedPath;
        return {
          runtimeAvailable: available,
          runtimePath: available ? effective : null,
          runningModelId: null,
          activeModelId: 'qwen-3b',
          contextTokens: 8192,
          recommendedThreads: 4,
          projectorOverride: '',
          modelsDir: '/tmp/models/llm',
          models: [
            {
              id: 'qwen-3b',
              name: 'Qwen 3B',
              label: 'Qwen 3B',
              maker: 'Qwen',
              format: 'GGUF',
              own: false,
              sees: false,
              thinks: false,
              adapted: false,
              bytes: 2_000_000_000,
              receivedBytes: 2_000_000_000,
              installed: true,
              active: true,
              status: 'ready',
              percent: 100,
              license: 'Apache-2.0',
              trainedContext: 8192,
            },
          ],
        };
      }
      return undefined;
    });

    window.__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: vi.fn((p: string) => p),
      transformCallback: vi.fn(() => cbId++),
      unregisterCallback: vi.fn(),
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: vi.fn(),
    };

    function Harness() {
      const [activeModelId, setActiveModelId] = useState('qwen-3b');
      const [contextTokens, setContextTokens] = useState(8192);
      const [runtimePath, setRuntimePath] = useState('');

      const handleSave = async () => {
        const saved = await saveAiConfig({
          provider: 'local',
          baseUrl: '',
          model: '',
          systemPrompt: '',
          localModelId: activeModelId,
          localContextTokens: contextTokens,
          localRuntimePath: runtimePath.trim(),
        });
        setRuntimePath(saved.localRuntimePath ?? '');
      };

      return (
        <div>
          <SettingsAiLocalSection
            activeModelId={activeModelId}
            contextTokens={contextTokens}
            runtimePath={runtimePath}
            onSelectModel={setActiveModelId}
            onChangeContextTokens={setContextTokens}
            onChangeRuntimePath={setRuntimePath}
          />
          <button type="button" data-testid="save-ai" onClick={() => void handleSave()}>
            Save
          </button>
        </div>
      );
    }

    render(<Harness />);
    await act(settle);

    // Initially missing before picking llama-server.
    expect(screen.getByTestId('settings-ai-local-runtime')).toHaveAttribute(
      'data-state',
      'missing',
    );
    expect(screen.getByTestId('settings-ai-local-model-qwen-3b-select')).toBeDisabled();

    // Pick binary -> immediately passes draft runtimePath to ai_local_models_status BEFORE Save.
    fireEvent.click(screen.getByTestId('settings-ai-local-runtime-pick'));
    await act(settle);

    expect(statusCalls).toContainEqual({ runtimePath: pickedPath });
    expect(screen.getByTestId('settings-ai-local-runtime')).toHaveAttribute('data-state', 'ready');
    expect(screen.getByTestId('settings-ai-local-runtime-meta')).toHaveTextContent(
      en.aiLocalRuntimePath.replace('{path}', pickedPath),
    );
    expect(screen.getByTestId('settings-ai-local-model-qwen-3b-select')).not.toBeDisabled();

    // Save -> persisted config keeps runtime ready AFTER Save as well.
    fireEvent.click(screen.getByTestId('save-ai'));
    await act(settle);

    expect(persistedRuntimePath).toBe(pickedPath);
    expect(screen.getByTestId('settings-ai-local-runtime')).toHaveAttribute('data-state', 'ready');
    expect(screen.getByTestId('settings-ai-local-runtime-meta')).toHaveTextContent(
      en.aiLocalRuntimePath.replace('{path}', pickedPath),
    );
    expect(screen.getByTestId('settings-ai-local-model-qwen-3b-select')).not.toBeDisabled();
  });

  it('keeps aiLocalModelsStatus backward compatible when runtimePath is omitted, null, or blank, and preserves draft status after adding custom GGUF', async () => {
    const pickedPath = '/home/janusz/Narzędzia/żółw/llama-server';
    let cbId = 1;
    const statusArgs: Array<unknown> = [];

    const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'plugin:event|listen') return cbId++;
      if (cmd === 'plugin:dialog|open') {
        const opts = (args?.options ?? {}) as { filters?: Array<{ extensions?: string[] }> };
        if (opts.filters?.some((f) => f.extensions?.includes('gguf'))) {
          return '/home/janusz/Modele/żółć.gguf';
        }
        return pickedPath;
      }
      if (cmd === 'ai_local_model_add_custom') {
        // Backend returns status computed only from persisted config (empty),
        // so SettingsAiLocalSection must preserve the draft runtimePath via refresh().
        return {
          runtimeAvailable: false,
          runtimePath: null,
          runningModelId: null,
          activeModelId: 'custom-1',
          contextTokens: 8192,
          recommendedThreads: 4,
          projectorOverride: '',
          modelsDir: '/tmp/models/llm',
          models: [],
        };
      }
      if (cmd === 'ai_local_models_status') {
        statusArgs.push(args);
        const draft = typeof args?.runtimePath === 'string' ? args.runtimePath.trim() : '';
        return {
          runtimeAvailable: draft === pickedPath,
          runtimePath: draft === pickedPath ? pickedPath : null,
          runningModelId: null,
          activeModelId: '',
          contextTokens: 8192,
          recommendedThreads: 4,
          projectorOverride: '',
          modelsDir: '/tmp/models/llm',
          models: [],
        };
      }
      return undefined;
    });

    window.__TAURI_INTERNALS__ = {
      invoke,
      convertFileSrc: vi.fn((p: string) => p),
      transformCallback: vi.fn(() => cbId++),
      unregisterCallback: vi.fn(),
    };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: vi.fn(),
    };

    await aiLocalModelsStatus();
    await aiLocalModelsStatus(null);
    await aiLocalModelsStatus('   ');
    expect(statusArgs).toEqual([{}, {}, {}]);

    function Harness() {
      const [runtimePath, setRuntimePath] = useState('');
      return (
        <SettingsAiLocalSection
          activeModelId=""
          contextTokens={8192}
          runtimePath={runtimePath}
          onSelectModel={vi.fn()}
          onChangeContextTokens={vi.fn()}
          onChangeRuntimePath={setRuntimePath}
        />
      );
    }

    render(<Harness />);
    await act(settle);

    fireEvent.click(screen.getByTestId('settings-ai-local-runtime-pick'));
    await act(settle);
    expect(screen.getByTestId('settings-ai-local-runtime')).toHaveAttribute('data-state', 'ready');

    fireEvent.click(screen.getByTestId('settings-ai-local-custom-add'));
    await act(settle);
    expect(screen.getByTestId('settings-ai-local-runtime')).toHaveAttribute('data-state', 'ready');
    expect(screen.getByTestId('settings-ai-local-runtime-meta')).toHaveTextContent(
      en.aiLocalRuntimePath.replace('{path}', pickedPath),
    );
  });
});
