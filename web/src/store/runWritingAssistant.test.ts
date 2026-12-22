import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AiWritingArgs, AiWritingResultDto } from '@/rpc';

const nativeRun = vi.fn<(args: AiWritingArgs) => Promise<AiWritingResultDto>>();
let tauri = true;
let wasm = false;

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    isTauriRuntime: () => tauri,
    isWasmRuntime: () => wasm,
    // Under the desktop app the command is the native one (mocked); elsewhere the real bridge runs.
    aiWritingRun: (args: AiWritingArgs) => (tauri ? nativeRun(args) : actual.aiWritingRun(args)),
  };
});

// A setup file may have loaded the store already: load it again against the mocks.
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
    nativeRun.mockReset();
    nativeRun.mockResolvedValue(done);
    tauri = true;
    wasm = false;
  });

  it('hands the preset, the target language and the instruction to the native command as they are', async () => {
    await useAppStore.getState().runWritingAssistant({
      action: 'rewrite',
      text: 'Zażółć gęślą jaźń.',
      preset: 'translate',
      targetLanguage: 'German',
      instruction: 'Użyj oficjalnego rejestru',
    });
    expect(nativeRun).toHaveBeenCalledTimes(1);
    expect(nativeRun.mock.calls[0]![0]).toEqual({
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
    expect(nativeRun.mock.calls[0]![0].instruction).toBeUndefined();
  });

  it('claims nothing where neither the desktop app nor the browser edition runs', async () => {
    tauri = false;
    wasm = false;
    useAppStore.setState({
      aiConfig: {
        provider: 'openai',
        model: 'gpt-4o-mini',
        effectiveModel: 'gpt-4o-mini',
        baseUrl: '',
        hasApiKey: true,
        systemPrompt: '',
      },
    });
    for (const payload of [
      { action: 'rewrite' as const, text: 'tekst', preset: 'translate', targetLanguage: 'German' },
      { action: 'continue' as const, text: 'tekst' },
      { action: 'summarize' as const, text: 'tekst. Drugie zdanie.' },
    ]) {
      const res = await useAppStore.getState().runWritingAssistant(payload);
      expect(res).toMatchObject({ ok: false, result: '', diff: [], model: '' });
      expect(res.error).toMatch(/not available here/i);
    }
    expect(nativeRun).not.toHaveBeenCalled();
  });
});
