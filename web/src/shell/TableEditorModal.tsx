import { Plus, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';

export interface TableEditorModalProps {
  open: boolean;
  onInsert: (markdownTable: string) => void;
  onClose: () => void;
}

export function TableEditorModal({ open, onInsert, onClose }: TableEditorModalProps) {
  const { t } = useI18n();
  const [headers, setHeaders] = useState<string[]>(['Column 1', 'Column 2', 'Column 3']);
  const [rows, setRows] = useState<string[][]>([
    ['', '', ''],
    ['', '', ''],
  ]);

  const addColumn = () => {
    setHeaders((prev) => [...prev, `Column ${prev.length + 1}`]);
    setRows((prev) => prev.map((r) => [...r, '']));
  };

  const removeColumn = (colIdx: number) => {
    if (headers.length <= 1) return;
    setHeaders((prev) => prev.filter((_, i) => i !== colIdx));
    setRows((prev) => prev.map((r) => r.filter((_, i) => i !== colIdx)));
  };

  const addRow = () => {
    setRows((prev) => [...prev, headers.map(() => '')]);
  };

  const removeRow = (rowIdx: number) => {
    if (rows.length <= 1) return;
    setRows((prev) => prev.filter((_, i) => i !== rowIdx));
  };

  const handleInsert = () => {
    const cleanCell = (v: string) => v.replace(/\|/g, '\\|').trim();
    const headLine = `| ${headers.map(cleanCell).join(' | ')} |`;
    const sepLine = `| ${headers.map(() => '---').join(' | ')} |`;
    const bodyLines = rows.map((r) => `| ${r.map(cleanCell).join(' | ')} |`);
    onInsert([headLine, sepLine, ...bodyLines].join('\n'));
    onClose();
  };

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('tableEditorTitle')}>
      <div className="obsidian-modal-stack" data-testid="table-editor-modal">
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
                        value={h}
                        onChange={(e) =>
                          setHeaders((prev) => prev.map((x, i) => (i === ci ? e.target.value : x)))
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
                <th />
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
                        value={cell}
                        onChange={(e) =>
                          setRows((prev) =>
                            prev.map((row, rj) =>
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
