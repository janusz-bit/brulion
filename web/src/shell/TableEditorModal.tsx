import { Plus, Table2, Trash2, X } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useDialogText } from './dialogText';
import { clearTableDraft, getTableDraft, setTableDraft } from './sessionDrafts';

export interface TableEditorModalProps {
  open: boolean;
  /**
   * The page the table is for. What is typed waits for it as a draft when the editor goes without
   * having been closed: over a locked note, or with its page.
   */
  page?: { id: string; encrypted?: boolean };
  onInsert: (markdownTable: string) => void;
  onClose: () => void;
}

function defaultColumnPrefix(language: UiLanguage): string {
  if (language === 'pl') return 'Kolumna';
  if (language === 'de') return 'Spalte';
  return 'Column';
}

const emptyRows = (): string[][] => [
  ['', '', ''],
  ['', '', ''],
];

function tableMarkdown(headers: string[], rows: string[][]): string {
  const cleanCell = (v: string) => v.replace(/\|/g, '\\|').trim();
  const headLine = `| ${headers.map(cleanCell).join(' | ')} |`;
  const sepLine = `| ${headers.map(() => '---').join(' | ')} |`;
  const bodyLines = rows.map((r) => `| ${r.map(cleanCell).join(' | ')} |`);
  return [headLine, sepLine, ...bodyLines].join('\n');
}

export function TableEditorModal({ open, page, onInsert, onClose }: TableEditorModalProps) {
  const { t, language } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const pageId = page?.id;
  const buildDefaultHeaders = useCallback(() => {
    const prefix = defaultColumnPrefix(language);
    return [`${prefix} 1`, `${prefix} 2`, `${prefix} 3`];
  }, [language]);

  const [headers, setHeaders] = useState<string[]>(() => buildDefaultHeaders());
  const [rows, setRows] = useState<string[][]>(emptyRows);

  // (A closed editor holds nothing: it may be closed because its note was locked.)
  useEffect(() => {
    const kept = open ? getTableDraft(vaultPath, pageId) : null;
    setHeaders(kept?.headers ?? buildDefaultHeaders());
    setRows(kept?.rows ?? emptyRows());
  }, [open, buildDefaultHeaders, vaultPath, pageId]);

  const change = (nextHeaders: string[], nextRows: string[][]) => {
    setHeaders(nextHeaders);
    setRows(nextRows);
    if (!page) return;
    // Columns and rows alone are no work: a table that is empty again is no draft.
    const prefix = `${defaultColumnPrefix(language)} `;
    const isDefault = (header: string) =>
      header.startsWith(prefix) && /^\d+$/.test(header.slice(prefix.length));
    const isTyped =
      nextRows.flat().some((cell) => cell.trim()) ||
      nextHeaders.some((header) => header.trim() && !isDefault(header));
    if (!isTyped) {
      clearTableDraft(vaultPath, page.id);
      return;
    }
    const draft = { headers: nextHeaders, rows: nextRows, secret: Boolean(page.encrypted) };
    setTableDraft(vaultPath, page.id, draft);
  };

  // (Its note may be locked, and this not be drawn again yet: nobody copies the text from then on.)
  const isPutAside = useDialogText(() => {
    const draft = open ? getTableDraft(vaultPath, pageId) : null;
    return draft && !draft.hidden ? [tableMarkdown(headers, rows)] : [];
  });

  const close = () => {
    if (pageId) clearTableDraft(vaultPath, pageId);
    onClose();
  };

  const addColumn = () =>
    change(
      [...headers, `${defaultColumnPrefix(language)} ${headers.length + 1}`],
      rows.map((r) => [...r, '']),
    );

  const removeColumn = (colIdx: number) => {
    if (headers.length <= 1) return;
    change(
      headers.filter((_, i) => i !== colIdx),
      rows.map((r) => r.filter((_, i) => i !== colIdx)),
    );
  };

  const addRow = () => change(headers, [...rows, headers.map(() => '')]);

  const removeRow = (rowIdx: number) => {
    if (rows.length <= 1) return;
    change(
      headers,
      rows.filter((_, i) => i !== rowIdx),
    );
  };

  const handleInsert = () => {
    onInsert(tableMarkdown(headers, rows));
    close();
  };

  return (
    <Modal open={open && !isPutAside} onClose={close} ariaLabel={t('tableEditorTitle')}>
      <div className="applock-modal obsidian-modal-stack" data-testid="table-editor-modal">
        <div className="applock-modal__header">
          <div className="applock-modal__heading">
            <Table2 size={18} aria-hidden="true" />
            <h2 className="applock-modal__title">{t('tableEditorTitle')}</h2>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={close}
          />
        </div>

        <div className="obsidian-inline-row">
          <Button variant="secondary" size="sm" icon={<Plus size={13} />} onClick={addColumn}>
            {t('tableAddCol')}
          </Button>
          <Button variant="secondary" size="sm" icon={<Plus size={13} />} onClick={addRow}>
            {t('tableAddRow')}
          </Button>
        </div>

        <div className="base-table-wrap">
          <table className="base-table">
            <thead>
              <tr>
                {headers.map((h, ci) => (
                  <th key={ci}>
                    <div className="obsidian-inline-row">
                      <input
                        type="text"
                        className="base-table__input"
                        aria-label={t('tableEditorColumnAria', { n: ci + 1 })}
                        value={h}
                        onChange={(e) =>
                          change(
                            headers.map((x, i) => (i === ci ? e.target.value : x)),
                            rows,
                          )
                        }
                      />
                      {headers.length > 1 ? (
                        <button
                          type="button"
                          className="shell-tab__pin"
                          aria-label={t('delete')}
                          onClick={() => removeColumn(ci)}
                        >
                          <Trash2 size={12} />
                        </button>
                      ) : null}
                    </div>
                  </th>
                ))}
                <th aria-label={t('tableEditorRowActionsHeader')} />
              </tr>
            </thead>
            <tbody>
              {rows.map((r, ri) => (
                <tr key={ri}>
                  {r.map((cell, ci) => (
                    <td key={ci}>
                      <input
                        type="text"
                        className="base-table__input"
                        aria-label={t('tableEditorCellAria', { row: ri + 1, col: ci + 1 })}
                        value={cell}
                        onChange={(e) =>
                          change(
                            headers,
                            rows.map((row, rj) =>
                              rj === ri
                                ? row.map((val, cj) => (cj === ci ? e.target.value : val))
                                : row,
                            ),
                          )
                        }
                      />
                    </td>
                  ))}
                  <td>
                    {rows.length > 1 ? (
                      <button
                        type="button"
                        className="shell-tab__pin"
                        aria-label={t('delete')}
                        onClick={() => removeRow(ri)}
                      >
                        <Trash2 size={12} />
                      </button>
                    ) : null}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>

        <Button variant="primary" size="sm" onClick={handleInsert}>
          {t('tableInsertBtn')}
        </Button>
      </div>
    </Modal>
  );
}
