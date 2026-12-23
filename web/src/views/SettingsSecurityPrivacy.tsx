import { TriangleAlert } from 'lucide-react';
import { useState } from 'react';
import { Button, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ScreenSecurityMode } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { PrivacyPolicyModal } from './SettingsM7Dialogs';
import { SettingsCard, SettingsSwitchRow } from './SettingsM7Primitives';

type FlagSecureUiValue = 'off' | 'locked' | 'always';

function toUiCapture(mode?: ScreenSecurityMode): FlagSecureUiValue {
  if (mode === 'always') return 'always';
  if (mode === 'whileLocked') return 'locked';
  return 'off';
}

function fromUiCapture(val: FlagSecureUiValue): ScreenSecurityMode {
  if (val === 'always') return 'always';
  if (val === 'locked') return 'whileLocked';
  return 'off';
}

export function SettingsSecurityPrivacy({
  highlighted = false,
}: {
  highlighted?: boolean;
}) {
  const { t } = useI18n();
  const platform = useAppStore((s) => s.platform);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const settings = useAppStore((s) => s.settings);
  const updateSettings = useAppStore((s) => s.updateSettings);

  const [policyOpen, setPolicyOpen] = useState(false);

  const isAndroid = platform === 'android';
  const hasPin = Boolean(lockStatus?.pinConfigured || lockStatus?.configured);
  const biometricUnlock = settings?.biometricUnlock ?? false;
  const screenSecurity = toUiCapture(settings?.screenSecurity);
  const backgroundLockMinutes = settings?.backgroundLockMinutes ?? 0;
  const encTimeout = settings?.encryptionKeyTimeoutMinutes ?? 5;
  const encTimeoutValue = encTimeout < 0 ? 'never' : String(encTimeout);

  return (
    <>
      <SettingsCard title={t('privacyCardTitle')}>
        {isAndroid ? (
          <>
            <SettingsSwitchRow
              title={t('privacyBiometric')}
              description={hasPin ? t('privacyBiometricDesc') : t('privacyBiometricNeedsPin')}
              checked={biometricUnlock}
              disabled={!hasPin}
              testId="settings-security-biometric"
              highlighted={highlighted}
              onChange={(next) => void updateSettings({ biometricUnlock: next })}
            />
            <div className="sheet-divider" />
            <div className="sheet-row sp-row settings-row--stack-mobile">
              <div>
                <div className="settings-field-title">{t('privacyCapture')}</div>
                <div className="settings-field-desc">{t('privacyCaptureDesc')}</div>
              </div>
              <div className="sp-row__control">
                <SegmentedControl<FlagSecureUiValue>
                  role="radiogroup"
                  ariaLabel={t('privacyCapture')}
                  testIdPrefix="settings-security-flag-secure"
                  value={screenSecurity}
                  onChange={(next) => void updateSettings({ screenSecurity: fromUiCapture(next) })}
                  options={[
                    { value: 'off', label: t('privacyCaptureOff') },
                    { value: 'locked', label: t('privacyCaptureLocked') },
                    { value: 'always', label: t('privacyCaptureAlways') },
                  ]}
                />
              </div>
            </div>
            <div className="sheet-divider" />
          </>
        ) : null}

        <div className="sheet-row sp-row settings-row--stack-mobile">
          <div>
            <div className="settings-field-title">{t('privacyBgDelay')}</div>
            {!hasPin ? (
              <div className="settings-field-desc">{t('privacyBiometricNeedsPin')}</div>
            ) : null}
          </div>
          <div className="sp-row__control">
            <select
              className="b-field"
              aria-label={t('privacyBgDelay')}
              disabled={!hasPin}
              data-testid="settings-security-bg-delay"
              value={String(backgroundLockMinutes)}
              onChange={(e) =>
                void updateSettings({ backgroundLockMinutes: Number(e.target.value) })
              }
            >
              <option value="0">{t('privacyDelayNow')}</option>
              <option value="1">{t('privacyDelayMinutes', { minutes: 1 })}</option>
              <option value="5">{t('privacyDelayMinutes', { minutes: 5 })}</option>
              <option value="15">{t('privacyDelayMinutes', { minutes: 15 })}</option>
              <option value="60">{t('privacyDelayHour')}</option>
            </select>
          </div>
        </div>

        <div className="sheet-divider" />

        <div className="sheet-row sp-row settings-row--stack-mobile">
          <div>
            <div className="settings-field-title">{t('privacyEncTimeout')}</div>
            <div className="settings-field-desc">{t('privacyEncTimeoutDesc')}</div>
            {encTimeoutValue === 'never' ? (
              <div className="sp-warn-note" role="status">
                <TriangleAlert size={14} aria-hidden="true" />
                <span>{t('privacyEncNeverWarn')}</span>
              </div>
            ) : null}
          </div>
          <div className="sp-row__control">
            <select
              className="b-field"
              aria-label={t('privacyEncTimeout')}
              data-testid="settings-security-enc-timeout"
              value={encTimeoutValue}
              onChange={(e) => {
                const raw = e.target.value;
                void updateSettings({
                  encryptionKeyTimeoutMinutes: raw === 'never' ? -1 : Number(raw),
                });
              }}
            >
              <option value="0">{t('privacyEncEveryTime')}</option>
              <option value="1">{t('privacyDelayMinutes', { minutes: 1 })}</option>
              <option value="5">{t('privacyDelayMinutes', { minutes: 5 })}</option>
              <option value="15">{t('privacyDelayMinutes', { minutes: 15 })}</option>
              <option value="60">{t('privacyDelayHour')}</option>
              <option value="never">{t('appLockIdleNever')}</option>
            </select>
          </div>
        </div>

        <div className="sheet-divider" />

        <div className="sheet-row sp-row">
          <div>
            <div className="settings-field-title">{t('privacyPolicyRow')}</div>
            <div className="settings-field-desc">{t('privacyPolicyRowDesc')}</div>
          </div>
          <div className="sp-row__control">
            <Button
              type="button"
              variant="secondary"
              size="sm"
              aria-haspopup="dialog"
              data-testid="settings-privacy-policy-btn"
              onClick={() => setPolicyOpen(true)}
            >
              {t('privacyPolicyRead')}
            </Button>
          </div>
        </div>
      </SettingsCard>

      <PrivacyPolicyModal open={policyOpen} onClose={() => setPolicyOpen(false)} />
    </>
  );
}
