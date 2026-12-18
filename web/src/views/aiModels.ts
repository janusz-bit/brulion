/**
 * Shared curated AI model catalog for Settings -> AI and Agents model picker.
 *
 * Each entry pairs a stable human-readable `label` (used in the Agents picker UI)
 * with the real provider API `modelId` sent to `ai_save_config` and `agents.send`.
 */
export type ModelProviderGroup = 'anthropic' | 'openai' | 'google' | 'ollama' | 'local' | 'acp';

export interface CuratedAiModel {
  /** Real API model identifier sent to providers (Anthropic, OpenAI, OpenRouter, Ollama). */
  modelId: string;
  /** Short display label shown in pickers and preset chips. */
  label: string;
  provider: ModelProviderGroup;
}

export const CURATED_AI_MODELS: readonly CuratedAiModel[] = [
  { modelId: 'claude-opus-4-6', label: 'Claude Opus', provider: 'anthropic' },
  { modelId: 'claude-sonnet-4-5', label: 'Claude Sonnet', provider: 'anthropic' },
  { modelId: 'claude-haiku-4-5', label: 'Claude Haiku', provider: 'anthropic' },
  { modelId: 'gpt-5', label: 'GPT-5', provider: 'openai' },
  { modelId: 'gpt-5-mini', label: 'GPT-5 mini', provider: 'openai' },
  { modelId: 'o3', label: 'o3', provider: 'openai' },
  { modelId: 'gemini-2.5-pro', label: 'Gemini Pro', provider: 'google' },
  { modelId: 'gemini-2.5-flash', label: 'Gemini Flash', provider: 'google' },
  { modelId: 'llama3.1', label: 'llama3.1', provider: 'ollama' },
  { modelId: 'qwen2.5-coder', label: 'qwen2.5-coder', provider: 'ollama' },
];

/**
 * Curated quick-pick presets shown in Settings -> AI for Anthropic or OpenAI-compatible
 * (OpenAI, OpenRouter, Ollama) providers.
 */
export function presetsForSettingsProvider(
  provider: 'anthropic' | 'openai',
): readonly CuratedAiModel[] {
  if (provider === 'anthropic') {
    return CURATED_AI_MODELS.filter((entry) => entry.provider === 'anthropic');
  }
  return CURATED_AI_MODELS.filter(
    (entry) => entry.provider === 'openai' || entry.provider === 'ollama',
  );
}

/** Finds a curated model entry matching either its display label or API modelId. */
export function findCuratedAiModel(labelOrId: string): CuratedAiModel | undefined {
  const needle = labelOrId.trim().toLowerCase();
  if (!needle) return undefined;
  return CURATED_AI_MODELS.find(
    (entry) => entry.modelId.toLowerCase() === needle || entry.label.toLowerCase() === needle,
  );
}

/** Resolves a display label (e.g. `'GPT-5 mini'`) to its real API modelId (`'gpt-5-mini'`). */
export function resolveAiModelId(labelOrId: string): string {
  const trimmed = labelOrId.trim();
  if (!trimmed) return '';
  return findCuratedAiModel(trimmed)?.modelId ?? trimmed;
}
