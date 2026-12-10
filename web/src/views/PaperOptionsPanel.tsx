import { Eye, EyeOff, Lock } from 'lucide-react';
import { useState } from 'react';
import { SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';

export type PaperSizeOption = 'a4' | 'letter' | 'legal' | 'a5';
export type PaperMarginOption = '15' | '20' | '25';

export interface PaperOptionsState {
  paperSize: PaperSizeOption;
  marginMm: number;
  includeToc: boolean;
  pageNumbers: boolean;
}

export const DEFAULT_PAPER_OPTIONS: PaperOptionsState = {
  paperSize: 'a4',
  marginMm: 20,
  includeToc: false,
  pageNumbers: true,
};

export interface PaperOptionsPanelProps {
  value: PaperOptionsState;
  onChange: (next: PaperOptionsState) => void;
  testIdPrefix: string;
  disabled?: boolean;
}

export function PaperOptionsPanel({
  value,
  onChange,
  testIdPrefix,
  disabled = false,
}: PaperOptionsPanelProps) {
  const { t } = useI18n();
  const marginStr: PaperMarginOption =
    value.marginMm <= 15 ? '15' : value.marginMm >= 25 ? '25' : '20';

  return (
    <div className="io-panel" data-testid={`${testIdPrefix}-panel`}>
      <div className="io-panel__head">
        <span>{t('settingsIoPaperTitle')}</span>
      </div>

      <div className="io-option-row">
        <span className="settings-sync-label">{t('settingsIoPaperSizeLabel')}</span>
        <SegmentedControl<PaperSizeOption>
          role="radiogroup"
          ariaLabel={t('settingsIoPaperSizeLabel')}
          data-testid={`${testIdPrefix}-size`}
          testIdPrefix={`${testIdPrefix}-size`}
          value={value.paperSize}
          onChange={(paperSize) => {
            if (!disabled) onChange({ ...value, paperSize });
          }}
          options={[
            { value: 'a4', label: 'A4', disabled },
            { value: 'letter', label: 'Letter', disabled },
            { value: 'legal', label: 'Legal', disabled },
            { value: 'a5', label: 'A5', disabled },
          ]}
        />
      </div>

      <div className="io-option-row">
        <span className="settings-sync-label">{t('settingsIoPaperMarginsLabel')}</span>
        <SegmentedControl<PaperMarginOption>
          role="radiogroup"
          ariaLabel={t('settingsIoPaperMarginsLabel')}
          data-testid={`${testIdPrefix}-margins`}
          testIdPrefix={`${testIdPrefix}-margins`}
          value={marginStr}
          onChange={(mm) => {
            if (!disabled) onChange({ ...value, marginMm: Number(mm) });
          }}
          options={[
            { value: '15', label: t('settingsIoPaperMarginValue', { mm: 15 }), disabled },
            { value: '20', label: t('settingsIoPaperMarginValue', { mm: 20 }), disabled },
            { value: '25', label: t('settingsIoPaperMarginValue', { mm: 25 }), disabled },
          ]}
        />
      </div>

      <div className="io-toggle-row">
        <span className="settings-field-title">{t('settingsIoPaperTocLabel')}</span>
        <button
          type="button"
          role="switch"
          aria-checked={value.includeToc}
          aria-label={t('settingsIoPaperTocLabel')}
          disabled={disabled}
          className={`b-switch${value.includeToc ? ' b-switch--on' : ''}`}
          data-testid={`${testIdPrefix}-toc-toggle`}
          onClick={() => onChange({ ...value, includeToc: !value.includeToc })}
        >
          <span className="b-switch__track" aria-hidden="true">
            <span className="b-switch__thumb" />
          </span>
        </button>
      </div>

      <div className="io-toggle-row">
        <span className="settings-field-title">{t('settingsIoPaperNumbersLabel')}</span>
        <button
          type="button"
          role="switch"
          aria-checked={value.pageNumbers}
          aria-label={t('settingsIoPaperNumbersLabel')}
          disabled={disabled}
          className={`b-switch${value.pageNumbers ? ' b-switch--on' : ''}`}
          data-testid={`${testIdPrefix}-numbers-toggle`}
          onClick={() => onChange({ ...value, pageNumbers: !value.pageNumbers })}
        >
          <span className="b-switch__track" aria-hidden="true">
            <span className="b-switch__thumb" />
          </span>
        </button>
      </div>
    </div>
  );
}

export interface ExportProtectBoxProps {
  enabled: boolean;
  password: string;
  hint: string;
  showPasswordError?: boolean;
  disabled?: boolean;
  testIdPrefix: string;
  onToggle: (next: boolean) => void;
  onPasswordChange: (next: string) => void;
  onHintChange: (next: string) => void;
  onPasswordBlur?: () => void;
}

export function ExportProtectBox({
  enabled,
  password,
  hint,
  showPasswordError = false,
  disabled = false,
  testIdPrefix,
  onToggle,
  onPasswordChange,
  onHintChange,
  onPasswordBlur,
}: ExportProtectBoxProps) {
  const { t } = useI18n();
  const [revealPassword, setRevealPassword] = useState(false);

  return (
    <div className="io-protect-box" data-testid={`${testIdPrefix}-protect-box`}>
      <div className="io-toggle-row">
        <div>
          <div className="settings-field-title settings-sync-e2e__heading">
            <Lock size={15} aria-hidden="true" />
            <span>{t('settingsIoExportProtectTitle')}</span>
          </div>
          <div className="settings-field-desc">{t('settingsIoExportProtectDesc')}</div>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={enabled}
          aria-label={t('settingsIoExportProtectTitle')}
          disabled={disabled}
          className={`b-switch${enabled ? ' b-switch--on' : ''}`}
          data-testid={`${testIdPrefix}-protect-toggle`}
          onClick={() => {
            onToggle(!enabled);
            if (enabled) {
              setRevealPassword(false);
            }
          }}
        >
          <span className="b-switch__track" aria-hidden="true">
            <span className="b-switch__thumb" />
          </span>
        </button>
      </div>

      {enabled ? (
        <div className="io-grid-2">
          <div className="settings-sync-field">
            <label className="settings-sync-label" htmlFor={`${testIdPrefix}-password`}>
              {t('settingsIoExportPasswordLabel')}
            </label>
            <div className="io-secret-wrap">
              <input
                id={`${testIdPrefix}-password`}
                type={revealPassword ? 'text' : 'password'}
                autoComplete="new-password"
                disabled={disabled}
                aria-invalid={showPasswordError ? 'true' : undefined}
                className="b-field"
                data-testid={`${testIdPrefix}-password-input`}
                value={password}
                onChange={(e) => onPasswordChange(e.target.value)}
                onBlur={onPasswordBlur}
              />
              <button
                type="button"
                className="b-btn b-btn--ghost b-btn--sm"
                aria-label={
                  revealPassword ? t('settingsIoHideSecret') : t('settingsIoShowSecret')
                }
                disabled={disabled}
                onClick={() => setRevealPassword((prev) => !prev)}
              >
                {revealPassword ? <EyeOff size={14} /> : <Eye size={14} />}
              </button>
            </div>
            {showPasswordError ? (
              <div className="b-field-error" role="alert">
                {t('settingsIoExportPasswordRequired')}
              </div>
            ) : null}
          </div>

          <label className="settings-sync-field" htmlFor={`${testIdPrefix}-hint`}>
            <span className="settings-sync-label">{t('settingsIoExportHintLabel')}</span>
            <input
              id={`${testIdPrefix}-hint`}
              type="text"
              disabled={disabled}
              className="b-field"
              data-testid={`${testIdPrefix}-hint-input`}
              value={hint}
              onChange={(e) => onHintChange(e.target.value)}
            />
          </label>
        </div>
      ) : null}
    </div>
  );
}
