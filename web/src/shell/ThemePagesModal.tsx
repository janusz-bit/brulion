import { AlertTriangle, Check, Palette, RotateCcw, X } from 'lucide-react';
import { Badge, Button, EmptyState, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

const SWATCH_KEYS = [
  '--brulion-bg',
  '--brulion-bg-pane',
  '--brulion-bg-canvas',
  '--brulion-bg-surface',
  '--brulion-accent',
  '--brulion-fg',
];

export function ThemePagesModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.themePagesModalOpen);
  const setOpen = useAppStore((s) => s.setThemePagesModalOpen);
  const themePages = useAppStore((s) => s.themePages);
  const activeThemePath = useAppStore((s) => s.activeThemePath);
  const applyThemePage = useAppStore((s) => s.applyThemePage);

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('themePagesTitle')}
      className="b-modal--wide"
    >
      <div className="theme-pages-modal" data-testid="theme-pages-modal">
        <div className="theme-pages-modal__head">
          <div className="theme-pages-modal__title-wrap">
            <Palette size={18} style={{ color: 'var(--brulion-accent)' }} aria-hidden="true" />
            <div>
              <h2 className="theme-pages-modal__title">{t('themePagesTitle')}</h2>
              <p className="theme-pages-modal__subtitle">{t('themePagesSubtitle')}</p>
            </div>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 'var(--brulion-space-2)' }}>
            <Button
              type="button"
              variant="secondary"
              size="sm"
              icon={<RotateCcw size={13} />}
              disabled={!activeThemePath}
              data-testid="theme-reset-btn"
              onClick={() => void applyThemePage()}
            >
              {t('themePagesResetButton')}
            </Button>
            <Button
              type="button"
              variant="icon"
              aria-label={t('close')}
              icon={<X size={16} />}
              onClick={() => setOpen(false)}
            />
          </div>
        </div>

        <div className="theme-pages-modal__body">
          {themePages.length === 0 ? (
            <EmptyState message={t('themePagesEmpty')} />
          ) : (
            <div className="theme-pages-list">
              {themePages.map((tp, index) => {
                const isActive = activeThemePath === tp.path;
                const swatches = SWATCH_KEYS.map((k) => tp.cssVariables[k]).filter(
                  (v): v is string => Boolean(v),
                );
                const fallbackSwatches =
                  swatches.length > 0
                    ? swatches
                    : Object.values(tp.cssVariables).slice(0, 5);
                return (
                  <div
                    key={tp.path}
                    className={`theme-page-card ${isActive ? 'theme-page-card--active' : ''}`.trim()}
                    data-testid={`theme-page-card-${index}`}
                  >
                    <div className="theme-page-card__info">
                      <div className="theme-page-card__name-row">
                        <strong>{tp.name}</strong>
                        <Badge kind="neutral">
                          {t('themePagesTokensCount', { count: tp.tokenCount })}
                        </Badge>
                        {isActive ? (
                          <Badge kind="accent">
                            <span data-testid="theme-active-badge">{t('themePagesActiveBadge')}</span>
                          </Badge>
                        ) : null}
                      </div>
                      <div className="theme-page-card__path voice-meta">{tp.path}</div>
                      {tp.description ? (
                        <p className="theme-page-card__desc">{tp.description}</p>
                      ) : null}
                      {fallbackSwatches.length > 0 ? (
                        <div className="theme-page-card__swatches" aria-hidden="true">
                          {fallbackSwatches.map((color, sIdx) => (
                            <span
                              key={`${tp.path}-swatch-${sIdx}`}
                              className="theme-page-card__swatch"
                              style={{ background: color }}
                            />
                          ))}
                        </div>
                      ) : null}
                      {tp.issues.length > 0 ? (
                        <div className="theme-page-card__issues">
                          <AlertTriangle size={13} aria-hidden="true" />
                          <span>{tp.issues.join(' · ')}</span>
                        </div>
                      ) : null}
                    </div>

                    <div className="theme-page-card__actions">
                      <Button
                        type="button"
                        variant={isActive ? 'secondary' : 'primary'}
                        size="sm"
                        icon={isActive ? <Check size={13} /> : <Palette size={13} />}
                        data-testid={`theme-apply-btn-${index}`}
                        onClick={() => void applyThemePage(tp.path)}
                      >
                        {isActive ? t('themePagesAppliedButton') : t('themePagesApplyButton')}
                      </Button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </Modal>
  );
}
