import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AiWritingArgs, AiWritingResultDto } from '@/rpc';

const aiWritingRun = vi.fn<(args: AiWritingArgs) => Promise<AiWritingResultDto>>();
let tauri = true;

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    isTauriRuntime: () => tauri,
    aiWritingRun: (args: AiWritingArgs) => aiWritingRun(args),
  };
});

// A setup file may have loaded the store already: load it again against the mocked `@/rpc`.
vi.resetModules();
const { useAppStore } = await import('./appStore');

const done: AiWritingResultDto = {
  ok: true,
  configured: true,
  result: 'x',
  diff: [],
  model: 'm',
};

describe('runWritingAssistant', () => {
  beforeEach(() => {
    aiWritingRun.mockReset();
    aiWritingRun.mockResolvedValue(done);
    tauri = true;
  });

  it('hands the preset, the target language and the instruction to the native command as they are', async () => {
    await useAppStore.getState().runWritingAssistant({
      action: 'rewrite',
      text: 'Zażółć gęślą jaźń.',
      preset: 'translate',
      targetLanguage: 'German',
      instruction: 'Użyj oficjalnego rejestru',
    });
    expect(aiWritingRun).toHaveBeenCalledTimes(1);
    expect(aiWritingRun.mock.calls[0]![0]).toEqual({
      action: 'rewrite',
      text: 'Zażółć gęślą jaźń.',
      preset: 'translate',
      targetLanguage: 'German',
      instruction: 'Użyj oficjalnego rejestru',
    });
  });

  it('does not build an English instruction of its own for a translation', async () => {
    await useAppStore.getState().runWritingAssistant({
      action: 'rewrite',
      text: 'tekst',
      preset: 'translate',
      targetLanguage: 'German',
    });
    expect(aiWritingRun.mock.calls[0]![0].instruction).toBeUndefined();
  });

  describe('in the browser, where there is no native command', () => {
    beforeEach(() => {
      tauri = false;
      useAppStore.setState({
        aiConfig: {
          provider: 'openai',
          model: 'gpt-4o-mini',
          effectiveModel: 'gpt-4o-mini',
          baseUrl: '',
          hasApiKey: true,
          systemPrompt: '',
        },
        client: null,
      });
    });

    it('shows the translation and the instruction together', async () => {
      const res = await useAppStore.getState().runWritingAssistant({
        action: 'rewrite',
        text: 'Zażółć gęślą jaźń.',
        preset: 'translate',
        targetLanguage: 'German',
        instruction: 'oficjalnie',
      });
      expect(aiWritingRun).not.toHaveBeenCalled();
      expect(res.result).toBe('[German] Zażółć gęślą jaźń. (oficjalnie)');
    });

    it('keeps an instruction alone and a preset alone as before', async () => {
      const own = await useAppStore.getState().runWritingAssistant({
        action: 'rewrite',
        text: 'tekst',
        instruction: 'krócej',
      });
      expect(own.result).toBe('tekst (krócej)');
      const preset = await useAppStore.getState().runWritingAssistant({
        action: 'rewrite',
        text: 'jeden dwa trzy cztery pięć sześć',
        preset: 'shorter',
      });
      expect(preset.result).toBe('jeden dwa trzy cztery');
    });
  });
});
