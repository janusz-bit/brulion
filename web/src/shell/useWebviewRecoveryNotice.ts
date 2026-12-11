import { useEffect } from 'react';
import { useI18n } from '@/i18n/useI18n';
import { takeWebviewRecoveryNotice } from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';

/**
 * Says so when this page is here because the app loaded it again after its process had ended
 * (a crash, or the WebView taking back memory): what was being typed at that moment is gone, and
 * a view that jumped back to its start needs a reason. The toast stays until it is dismissed.
 */
export function useWebviewRecoveryNotice(ready: boolean): void {
  const pushToast = useAppStore((s) => s.pushToast);
  const { t } = useI18n();
  useEffect(() => {
    if (!ready) {
      return;
    }
    // The app gives the notice once, so nothing here may drop it: no "still mounted" check
    // (React's development double mount would lose it), and a second ask hears nothing.
    void takeWebviewRecoveryNotice().then((notice) => {
      if (!notice) {
        return;
      }
      pushToast({
        id: 'webview-recovered',
        message: t(notice.reason === 'memory' ? 'webviewRecoveredMemoryToast' : 'webviewRecoveredToast'),
        tone: 'warning',
        durationMs: 0,
      });
    });
  }, [ready, pushToast, t]);
}
