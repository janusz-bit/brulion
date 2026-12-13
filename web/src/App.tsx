import { useEffect, useMemo } from 'react';
import { isAnyLanguageLoaded, isLanguageLoaded, loadLanguage, rememberLanguage } from '@/i18n';
import { useDictionariesRevision } from '@/i18n/useI18n';
import type { BrulionClient } from '@/rpc';
import { AppShell } from '@/shell/AppShell';
import { BootFrame } from '@/shell/BootFrame';
import { reportInteractive } from '@/shell/startupTiming';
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
  const language = useAppStore((s) => s.language);
  const settled = useAppStore((s) => s.ready || s.error !== null);
  useDictionariesRevision();

  useEffect(() => {
    void bootstrap(client);
  }, [bootstrap, client]);

  // Once the notebook's language is known, its dictionary is loaded before the app is shown
  // (the boot preloaded the language of the last run, so usually it is there already).
  useEffect(() => {
    if (!settled) return;
    rememberLanguage(language);
    if (!isLanguageLoaded(language)) {
      void loadLanguage(language).catch(() => {});
    }
  }, [settled, language]);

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

  // Nothing translated may show before a dictionary is loaded, nor the app before its own.
  const dictionaryReady = settled ? isLanguageLoaded(language) : isAnyLanguageLoaded();
  const interactive = settled && dictionaryReady;
  useEffect(() => {
    if (interactive) reportInteractive();
  }, [interactive]);
  if (!dictionaryReady) {
    return <BootFrame />;
  }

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
