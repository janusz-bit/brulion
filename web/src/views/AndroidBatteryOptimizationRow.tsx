import { ExternalLink } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isAndroidIgnoringBatteryOptimizations,
  openAndroidBatteryOptimizationSettings,
} from '@/rpc';

export interface AndroidBatteryOptimizationRowProps {
  isAndroid: boolean;
  highlighted?: boolean;
  testIdPrefix?: string;
}

/**
 * Android-only settings row showing live `PowerManager.isIgnoringBatteryOptimizations` status
 * and opening Android's battery-optimisation settings list without any restricted permission.
 * Refreshes automatically on window focus and visibility resume.
 */
export function AndroidBatteryOptimizationRow({
  isAndroid,
  highlighted = false,
  testIdPrefix = 'settings-reminders-battery',
}: AndroidBatteryOptimizationRowProps) {
  const { t } = useI18n();
  const [exempt, setExempt] = useState<boolean | null>(null);
  const [opening, setOpening] = useState(false);
  const requestSeqRef = useRef(0);
  const mountedRef = useRef(true);

  const refresh = useCallback(async () => {
    if (!isAndroid) return;
    const seq = ++requestSeqRef.current;
    try {
      const ignoring = await isAndroidIgnoringBatteryOptimizations();
      if (!mountedRef.current || seq !== requestSeqRef.current) return;
      setExempt(ignoring);
    } catch {
      if (!mountedRef.current || seq !== requestSeqRef.current) return;
      setExempt(false);
    }
  }, [isAndroid]);

  useEffect(() => {
    mountedRef.current = true;
    if (!isAndroid) {
      return () => {
        mountedRef.current = false;
      };
    }

    void refresh();

    if (typeof window === 'undefined') {
      return () => {
        mountedRef.current = false;
      };
    }

    const onFocus = () => {
      void refresh();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === 'visible') {
        void refresh();
      }
    };
    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => {
      mountedRef.current = false;
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onVisibilityChange);
    };
  }, [isAndroid, refresh]);

  if (!isAndroid) {
    return null;
  }

  const batteryState = exempt === null ? 'checking' : exempt ? 'exempt' : 'optimized';
  const desc =
    exempt === null
      ? t('settingsRemindersBatteryCheckingDesc')
      : exempt
        ? t('settingsRemindersBatteryExemptDesc')
        : t('settingsRemindersBatteryOptimizedDesc');
  const chipLabel =
    exempt === null
      ? t('settingsRemindersBatteryChecking')
      : exempt
        ? t('settingsRemindersBatteryExempt')
        : t('settingsRemindersBatteryOptimized');
  const chipKind = exempt === null ? 'neutral' : exempt ? 'done' : 'reminder';

  const handleOpen = async () => {
    setOpening(true);
    try {
      await openAndroidBatteryOptimizationSettings();
    } finally {
      if (mountedRef.current) {
        setOpening(false);
      }
    }
  };

  return (
    <div
      className={`sheet-row settings-row--stack-mobile ${highlighted ? 'settings-row--search-match' : ''}`.trim()}
      data-testid={testIdPrefix}
      data-battery-state={batteryState}
    >
      <div style={{ minWidth: 0 }}>
        <div className="settings-field-title">{t('settingsRemindersBatteryTitle')}</div>
        <div className="settings-field-desc">{desc}</div>
      </div>
      <div className="settings-perm-actions">
        <Chip
          kind={chipKind}
          data-testid={`${testIdPrefix}-status`}
          data-battery-state={batteryState}
        >
          {chipLabel}
        </Chip>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          className="sa-battery-btn"
          loading={opening}
          icon={!opening ? <ExternalLink size={14} /> : undefined}
          data-testid={`${testIdPrefix}-btn`}
          onClick={() => void handleOpen()}
        >
          {t('settingsRemindersBatteryOpenBtn')}
        </Button>
      </div>
    </div>
  );
}
