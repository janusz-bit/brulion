import { ChevronLeft, ChevronRight, QrCode, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Badge, Button, EmptyState, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export interface PageQrModalProps {
  open: boolean;
  pageId: string;
  pageTitle: string;
  onClose: () => void;
}

const QUIET_ZONE_MODULES = 4;

export function PageQrModal({ open, pageId, pageTitle, onClose }: PageQrModalProps) {
  const { t } = useI18n();
  const qr = useAppStore((s) => s.pageQr);
  const loadPageQr = useAppStore((s) => s.loadPageQr);
  const clearPageQr = useAppStore((s) => s.clearPageQr);

  const [partIdx, setPartIdx] = useState(0);

  useEffect(() => {
    if (!open) {
      clearPageQr();
      setPartIdx(0);
      return;
    }
    setPartIdx(0);
    void loadPageQr(pageId);
  }, [open, pageId, loadPageQr, clearPageQr]);

  const activeQr = qr && qr.pageId === pageId ? qr : null;
  const activePart = activeQr?.parts[partIdx] ?? activeQr?.parts[0] ?? null;

  const darkModules: Array<{ x: number; y: number }> = [];
  if (activePart) {
    for (let y = 0; y < activePart.rows.length; y += 1) {
      const row = activePart.rows[y] ?? '';
      for (let x = 0; x < row.length; x += 1) {
        if (row[x] === '1') {
          darkModules.push({ x, y });
        }
      }
    }
  }

  const totalSide = activePart ? activePart.size + QUIET_ZONE_MODULES * 2 : 0;

  return (
    <Modal
      open={open}
      onClose={onClose}
      ariaLabel={t('lifecycleQrTitle')}
      className="lifecycle-modal lifecycle-modal--compact"
    >
      <div className="lifecycle-modal__header" data-testid="page-qr-modal">
        <div className="lifecycle-modal__heading">
          <QrCode size={18} aria-hidden="true" />
          <h2>{t('lifecycleQrTitle')}</h2>
        </div>
        <Button
          variant="icon"
          aria-label={t('close')}
          onClick={onClose}
          icon={<X size={16} />}
        />
      </div>

      <div className="lifecycle-modal__body qr-modal-body">
        <div className="qr-modal__title">{activeQr?.title ?? pageTitle}</div>

        {activeQr?.truncated ? (
          <div className="qr-modal__warning" role="status">
            <Badge kind="danger">{t('lifecycleQrTruncatedWarning')}</Badge>
          </div>
        ) : null}

        {!activePart ? (
          <EmptyState message={t('lifecycleQrEmpty')} />
        ) : (
          <>
            <div className="qr-frame" data-testid="qr-svg-frame">
              <svg
                className="qr-svg"
                data-testid="qr-code-svg"
                viewBox={`0 0 ${totalSide} ${totalSide}`}
                role="img"
                aria-label={`${activeQr?.title ?? pageTitle} (${activePart.index}/${activePart.total})`}
                shapeRendering="crispEdges"
              >
                <rect
                  x={0}
                  y={0}
                  width={totalSide}
                  height={totalSide}
                  fill="var(--brulion-preview-light-bg)"
                />
                {darkModules.map((mod) => (
                  <rect
                    key={`${mod.x}-${mod.y}`}
                    x={mod.x + QUIET_ZONE_MODULES}
                    y={mod.y + QUIET_ZONE_MODULES}
                    width={1}
                    height={1}
                    fill="var(--brulion-preview-dark-bg)"
                  />
                ))}
              </svg>
            </div>

            <div className="qr-modal__meta voice-meta">
              {t('lifecycleQrModuleInfo', { size: activePart.size })}
            </div>

            {activeQr && activeQr.parts.length > 1 ? (
              <div className="qr-pagination" data-testid="qr-pagination">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={partIdx === 0}
                  icon={<ChevronLeft size={14} />}
                  data-testid="qr-prev-btn"
                  onClick={() => setPartIdx((prev) => Math.max(0, prev - 1))}
                >
                  {t('lifecycleQrPrevPart')}
                </Button>
                <span className="voice-meta" data-testid="qr-part-counter">
                  {t('lifecycleQrPartCounter', {
                    index: activePart.index,
                    total: activePart.total,
                  })}
                </span>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={partIdx >= activeQr.parts.length - 1}
                  icon={<ChevronRight size={14} />}
                  data-testid="qr-next-btn"
                  onClick={() =>
                    setPartIdx((prev) => Math.min(activeQr.parts.length - 1, prev + 1))
                  }
                >
                  {t('lifecycleQrNextPart')}
                </Button>
              </div>
            ) : null}
          </>
        )}
      </div>
    </Modal>
  );
}
