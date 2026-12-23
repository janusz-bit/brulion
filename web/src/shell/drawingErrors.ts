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

/** The message for a drawing that was not saved, or whose note link was not added. */
export function drawingSaveError(t: Translate, err: unknown): string {
  const { code, message, conflict } = normalizeRpcError(err);
  if (code === 'conflict') {
    if (conflict) {
      return t('drawingSaveEmbedConflict', { page: conflict.pageId });
    }
    return t('drawingSaveFailed', { error: t('drawingReasonChanged') });
  }
  const error =
    code === 'drawing_unreadable'
      ? t('drawingReasonNameTaken')
      : code === 'drawing_too_large'
        ? t('drawingReasonTooLarge')
        : message;
  return t('drawingSaveFailed', { error });
}
