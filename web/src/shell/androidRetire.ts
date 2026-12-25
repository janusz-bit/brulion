import { retireAndroidPage } from '@/rpc/nativeBridge';
import { flushActiveEdits } from './draftFlush';

type AndroidWindow = Window & { __BRULION_RETIRE_PAGE__?: () => void };

let isOver = false;
let noAnswersAnyMore = () => {};
const retired = new Promise<void>((resolve) => {
  noAnswersAnyMore = () => {
    isOver = true;
    resolve();
  };
});

/** Whether the page was retired: nothing it sends is answered to it any more. */
export const isRetired = (): boolean => isOver;

/**
 * `save`, taken as done once the page is retired: its answer goes to the new page, and a newer text
 * waiting in an editor's queue behind it would never be sent. That one is then made from the text
 * just sent.
 */
export function sentIsSaved<Args extends unknown[]>(
  save: (...args: Args) => Promise<void>,
): (...args: Args) => Promise<void> {
  return (...args) => Promise.race([save(...args), retired]);
}

/**
 * Android made the window anew (navigation mode, a new system palette) and loads the app in it
 * again; the plugin calls `__BRULION_RETIRE_PAGE__` in the page that was there before
 * (`BrulionAndroidPlugin.retire`) and ends it a second later. That page sends what is typed in it
 * and leaves the plugin to the new one.
 */
export function installAndroidRetire(): () => void {
  const win = window as AndroidWindow;
  const retire = () => {
    retireAndroidPage();
    noAnswersAnyMore();
    flushActiveEdits();
  };
  win.__BRULION_RETIRE_PAGE__ = retire;
  return () => {
    if (win.__BRULION_RETIRE_PAGE__ === retire) delete win.__BRULION_RETIRE_PAGE__;
  };
}
