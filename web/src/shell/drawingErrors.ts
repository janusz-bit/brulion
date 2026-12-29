import type { TranslationKey } from '@/i18n';
import { normalizeRpcError } from '@/rpc';

type Translate = (key: TranslationKey, params?: Record<string, string | number>) => string;

/** Why a drawing file was not opened, by the shell's code (`read_drawing_at` in `editor_extras.rs`). */
const READ_REASONS: Partial<Record<string, TranslationKey>> = {
  drawing_damaged: 'drawingReasonDamaged',
  drawing_too_large: 'drawingReasonTooLarge',
  not_a_drawing: 'drawingReasonNoDrawing',
  not_found: 'drawingReasonMissing',
  // The only thing asked for is the path, and it is not one the board opens.
  invalid_params: 'drawingReasonOutside',
};

/** The codes that say: the shell found this file in the notebook and could not read it. */
const FILE_IS_THERE: ReadonlySet<string> = new Set([
  'drawing_damaged',
  'drawing_too_large',
  'not_a_drawing',
  'io_error',
]);

export function isDrawingFileThere(code: string | undefined): boolean {
  return code !== undefined && FILE_IS_THERE.has(code);
}

/** The reason to show for a drawing that was not opened; one without a text of its own as sent. */
export function drawingReadReason(t: Translate, code: string | undefined, message: string): string {
  return t(READ_REASONS[code ?? ''] ?? 'drawingReasonOther', { error: message });
}

/** Why an Excalidraw import failed, by the shell's code (`import_excalidraw_drawing`). */
const IMPORT_REASONS: Partial<Record<string, TranslationKey>> = {
  ...READ_REASONS,
  other_vault: 'drawingReasonNotebook',
};

/**
 * The reason to show for an Excalidraw file that was not imported. An import both reads the source
 * and writes the target SVG, so errors without a dedicated code (such as write `io_error`) show
 * the shell's message directly instead of claiming the file could not be read.
 */
export function drawingImportReason(
  t: Translate,
  code: string | undefined,
  message: string,
): string {
  const reason = IMPORT_REASONS[code ?? ''];
  return reason ? t(reason) : message;
}

/** Why a drawing was not saved, by the shell's code (`save_drawing_scene`). */
const SAVE_REASONS: Partial<Record<string, TranslationKey>> = {
  conflict: 'drawingReasonChanged',
  exists: 'drawingReasonExists',
  drawing_unreadable: 'drawingReasonNameTaken',
  drawing_read_only: 'drawingReasonReadOnly',
  drawing_misplaced: 'drawingReasonMisplaced',
  drawing_too_large: 'drawingReasonTooLarge',
  drawing_base_unknown: 'drawingReasonBaseGone',
  other_vault: 'drawingReasonNotebook',
};

/** The shell no longer has the version a drawing was made from: the next save goes without it. */
export function isDrawingBaseGone(err: unknown): boolean {
  return normalizeRpcError(err).code === 'drawing_base_unknown';
}

/** The message for a drawing that was not saved. */
export function drawingSaveError(t: Translate, err: unknown): string {
  const { code, message } = normalizeRpcError(err);
  const reason = SAVE_REASONS[code ?? ''];
  return t('drawingSaveFailed', { error: reason ? t(reason) : message });
}
