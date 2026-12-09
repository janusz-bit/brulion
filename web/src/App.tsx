import { useEffect, useMemo } from 'react';
import type { BrulionClient } from '@/rpc';
import { AppShell } from '@/shell/AppShell';
import { PageWindowShell } from '@/shell/PageWindowShell';
import { QuickCaptureWindow } from '@/shell/QuickCaptureWindow';
import { TrayCalendarWindow } from '@/shell/TrayCalendarPopup';
import { useAppStore } from '@/store/appStore';

export interface AppProps {
  client?: BrulionClient;
  windowKindOverride?: string | null;
  windowPageIdOverride?: string | null;
  windowInitialTextOverride?: string;
}

export function App({
  client,
  windowKindOverride,
  windowPageIdOverride,
  windowInitialTextOverride,
}: AppProps) {
  const bootstrap = useAppStore((s) => s.bootstrap);

  useEffect(() => {
    void bootstrap(client);
  }, [bootstrap, client]);

  const windowParams = useMemo(() => {
    const search = typeof window !== 'undefined' ? window.location.search : '';
    const params = new URLSearchParams(search);
    const kind = windowKindOverride !== undefined ? windowKindOverride : params.get('window');
    const pageId =
      windowPageIdOverride !== undefined ? windowPageIdOverride : params.get('pageId');
    const text =
      windowInitialTextOverride !== undefined
        ? windowInitialTextOverride
        : (params.get('text') ?? '');
    return { kind, pageId, text };
  }, [windowKindOverride, windowPageIdOverride, windowInitialTextOverride]);

  if (windowParams.kind === 'quick-capture') {
    return <QuickCaptureWindow initialText={windowParams.text} />;
  }
  if (windowParams.kind === 'tray-calendar') {
    return <TrayCalendarWindow />;
  }
  if (windowParams.kind === 'page' && windowParams.pageId) {
    return <PageWindowShell initialPageId={windowParams.pageId} />;
  }

  return <AppShell />;
}

export default App;
