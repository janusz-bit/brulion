import { describe, expect, it } from 'vitest';
import { translate, type TranslationKey } from '@/i18n';
import { RpcCallError, type UiLanguage } from '@/rpc';
import {
  drawingImportReason,
  drawingReadReason,
  drawingSaveError,
  isDrawingBaseGone,
  isDrawingFileThere,
} from './drawingErrors';

const tFor = (lang: UiLanguage) => (key: TranslationKey, params?: Record<string, string | number>) =>
  translate(lang, key, params);

describe('drawingErrors', () => {
  it.each<[UiLanguage, string]>([
    ['en', 'The file could not be read'],
    ['pl', 'Nie udało się odczytać pliku'],
    ['de', 'Die Datei konnte nicht gelesen werden'],
  ])('drawingImportReason does not report write io_error as a read failure (%s)', (lang, readPrefix) => {
    const t = tFor(lang);
    const writeErr = 'assets/Szkic żółć.svg was not written: ENOSPC';
    expect(drawingImportReason(t, 'io_error', writeErr)).toBe(writeErr);
    expect(drawingImportReason(t, 'io_error', writeErr)).not.toContain(readPrefix);

    // Known read/source error codes still produce localized reasons.
    expect(drawingImportReason(t, 'drawing_damaged', 'damaged')).toBe(t('drawingReasonDamaged'));
    expect(drawingImportReason(t, 'drawing_too_large', 'too large')).toBe(t('drawingReasonTooLarge'));
    expect(drawingImportReason(t, 'not_a_drawing', 'no scene')).toBe(t('drawingReasonNoDrawing'));
    expect(drawingImportReason(t, 'not_found', 'missing')).toBe(t('drawingReasonMissing'));
    expect(drawingImportReason(t, 'other_vault', 'other')).toBe(t('drawingReasonNotebook'));

    // Read errors on drawing.read still use the localized read-failure prefix.
    expect(drawingReadReason(t, 'io_error', 'EACCES: Szkic żółć.excalidraw.md')).toContain(
      readPrefix,
    );
  });

  it('recognizes files on disk and gone bases', () => {
    expect(isDrawingFileThere('drawing_damaged')).toBe(true);
    expect(isDrawingFileThere('drawing_too_large')).toBe(true);
    expect(isDrawingFileThere('not_a_drawing')).toBe(true);
    expect(isDrawingFileThere('io_error')).toBe(true);
    expect(isDrawingFileThere('not_found')).toBe(false);
    expect(isDrawingFileThere('invalid_params')).toBe(false);
    expect(isDrawingFileThere(undefined)).toBe(false);

    expect(isDrawingBaseGone(new RpcCallError('gone', 'drawing_base_unknown'))).toBe(true);
    expect(isDrawingBaseGone(new RpcCallError('conflict', 'conflict'))).toBe(false);
    expect(drawingSaveError(tFor('en'), new RpcCallError('ENOSPC', 'io_error'))).toBe(
      'Could not save the drawing: ENOSPC',
    );
  });
});
