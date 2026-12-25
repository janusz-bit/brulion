import { useEffect, useState } from 'react';
import { diagLogEvent, extVmReportWindow, subscribeViewWanted } from '@/rpc/nativeBridge';
import type { WindowRouteDto } from '@/rpc/nativeBridge';
import type { DestinationKind } from '@/rpc/protocol';
import { useAppStore } from '@/store/appStore';

/** The names extensions know views by where they are not the app's own (docs/EXTENSIONS.md "Hooks"). */
const VIEW_NAMES: Partial<Record<DestinationKind, string>> = {
  journal: 'journals',
  agents: 'chat',
  projects: 'code',
};

/** What the main window shows, as an extension hears of it. A page's title is not in it. */
function shownRoute(state: ReturnType<typeof useAppStore.getState>): WindowRouteDto {
  const destination = state.activeDestination;
  const route: WindowRouteDto = { view: VIEW_NAMES[destination] ?? destination };
  if (destination === 'page' && state.activePageId) {
    route.path = state.activePageId;
  } else if (destination === 'calendar') {
    route.date = state.selectedCalendarDate;
  } else if (destination === 'extension') {
    route.extension = state.activeExtensionId ?? '';
    route.name = state.activeExtensionViewId ?? '';
  } else if (state.activeFilePath) {
    route.path = state.activeFilePath;
  }
  return route;
}

function report(restricted: boolean, route: WindowRouteDto | null, onAsked: (n: number) => void) {
  extVmReportWindow(restricted, route).then(onAsked, (error: unknown) => {
    void diagLogEvent('app', 'warning', `extensions do not hear of the window: ${String(error)}`);
  });
}

/**
 * Tells the app what the reactions of extensions (`brulion.on`) need of the main window:
 * whether Restricted Mode lets them run, and, only while one asks, which view is on screen.
 */
export function useExtensionReactions(ready: boolean): void {
  const restricted = useAppStore((s) => s.restrictedMode);
  const locked = useAppStore((s) => s.lockStatus.locked);
  const [asked, setAsked] = useState(0);

  useEffect(() => (ready ? subscribeViewWanted(setAsked) : undefined), [ready]);
  useEffect(() => {
    if (ready) report(restricted, null, setAsked);
  }, [ready, restricted]);

  // (As text: a change of anything else in the store is none of the view.)
  const shown = useAppStore((s) =>
    asked > 0 && !locked ? JSON.stringify(shownRoute(s)) : '',
  );
  useEffect(() => {
    if (ready && asked > 0 && shown) {
      report(restricted, JSON.parse(shown) as WindowRouteDto, setAsked);
    }
  }, [ready, asked, restricted, shown]);
}
