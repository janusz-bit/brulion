import { RpcCallError } from '../../client';

export const mockHash = (src: string): string => {
  let h = 2166136261;
  for (let i = 0; i < src.length; i += 1) {
    h ^= src.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return `mock-${(h >>> 0).toString(16).padStart(8, '0')}`;
};
// Mirrors `extensions_m9b.rs`: the rows are what each built-in plugin's manifest declares
// (`settings`), the only keys its `brulion.setting` reads; other extensions are refused.
export type MockSettingRow = {
  key: string;
  kind: 'heading' | 'toggle' | 'number' | 'text' | 'choice';
  label: string;
  description: string;
  placeholder: string;
  unit: string;
  value: unknown;
  defaultValue: unknown;
  min?: number;
  max?: number;
  step?: number;
  choices: Array<{ value: string; label: string }>;
};
export const mockSettingsCid = (extId: string) =>
  extId === 'ext-gym' || extId === 'gym'
    ? 'silownia'
    : extId === 'ext-habits'
      ? 'nawyki'
      : extId === 'ext-flashcards'
        ? 'fiszki'
        : extId === 'ext-assistant'
          ? 'asystent'
          : extId;
export const mockDeclaredSettings = (cid: string): { title: string; rows: MockSettingRow[] } => {
  if (cid === 'silownia') {
    return {
      title: 'Gym',
      rows: [
        { key: 'rest', kind: 'number', label: 'Rest between sets', description: 'When neither the exercise, the workout nor the plan gives one in a rest:: property.', placeholder: '', unit: 's', value: 120, defaultValue: 120, step: 15, choices: [] },
        { key: 'unit', kind: 'choice', label: 'Weight unit', description: 'Body weight and volume in this unit; the weight of a line that names no unit too.', placeholder: '', unit: '', value: 'kg', defaultValue: 'kg', choices: [{ value: 'kg', label: 'kg' }, { value: 'lb', label: 'lb' }] },
      ],
    };
  }
  if (cid === 'asystent') {
    return {
      title: 'AI assistant',
      rows: [
        { key: 'fewerTools', kind: 'toggle', label: 'Fewer tools for small models', description: '', placeholder: '', unit: '', value: false, defaultValue: false, choices: [] },
      ],
    };
  }
  if (cid === 'nawyki') return { title: 'Habits', rows: [] };
  if (cid === 'fiszki') return { title: 'Flashcards', rows: [] };
  throw new RpcCallError(
    `Only the built-in extensions’ settings can be changed here, not those of “${cid}”.`,
    'unsupported',
  );
};
