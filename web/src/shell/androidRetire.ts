import { retireAndroidPage } from '@/rpc/nativeBridge';
import { flushActiveEdits } from './draftFlush';

type AndroidWindow = Window & {
  __BRULION_RETIRE_PAGE__?: () => void;
  __BRULION_ANDROID_AUTOMATION__?: { pageSaved?: () => void };
};

/**
 * Android made the window anew (font size, display size, navigation mode) and loads the app in it
 * again; the plugin calls `__BRULION_RETIRE_PAGE__` in the page that was there before
 * (`BrulionAndroidPlugin.retire`). That page saves what is typed in it, leaves the window alone and
 * says when it is done, and the plugin ends it.
 */
export function installAndroidRetire(): () => void {
  const win = window as AndroidWindow;
  const retire = () => {
    retireAndroidPage();
    void Promise.allSettled(flushActiveEdits()).then(() => {
      win.__BRULION_ANDROID_AUTOMATION__?.pageSaved?.();
    });
  };
  win.__BRULION_RETIRE_PAGE__ = retire;
  return () => {
    if (win.__BRULION_RETIRE_PAGE__ === retire) delete win.__BRULION_RETIRE_PAGE__;
  };
}
