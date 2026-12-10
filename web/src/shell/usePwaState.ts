import { useEffect, useState } from 'react';
import {
  getPwaState,
  getWebNotificationPermission,
  subscribePwaState,
  type PwaState,
} from '@/rpc';

/**
 * Shared reactive hook for PWA install/cache/update/offline state and
 * browser notification permission (shared by ShellPwaBanner, StatusBar,
 * BrowserPwaSettingsCard, and SettingsRemindersSection).
 */
export function usePwaState(): PwaState {
  const [state, setState] = useState<PwaState>(() => getPwaState());

  useEffect(() => {
    const unsub = subscribePwaState(setState);
    const syncPermission = () => {
      getWebNotificationPermission();
    };
    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        syncPermission();
      }
    };
    if (typeof window !== 'undefined') {
      window.addEventListener('focus', syncPermission);
    }
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', onVisibility);
    }
    return () => {
      unsub();
      if (typeof window !== 'undefined') {
        window.removeEventListener('focus', syncPermission);
      }
      if (typeof document !== 'undefined') {
        document.removeEventListener('visibilitychange', onVisibility);
      }
    };
  }, []);

  return state;
}
