import { translate, type TranslationKey } from '@/i18n';
import { normalizeRpcError, type UiLanguage } from '@/rpc';

const REASONS: Partial<Record<string, TranslationKey>> = {
  canvas_unreadable: 'canvasReasonDamaged',
  canvas_too_large: 'canvasReasonTooLarge',
  other_vault: 'canvasReasonNotebook',
};

/** Why a board was not opened or not saved, by the shell's code (`workspace_tools.rs`). */
export function canvasRefusal(language: UiLanguage, err: unknown): string {
  const { code, message } = normalizeRpcError(err);
  const reason = REASONS[code ?? ''];
  return reason ? translate(language, reason) : message;
}
