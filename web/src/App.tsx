import { useEffect, useMemo, useState } from 'react';
import { isAnyLanguageLoaded, isLanguageLoaded, loadLanguage, rememberLanguage } from '@/i18n';
import { useDictionariesRevision } from '@/i18n/useI18n';
import type { BrulionClient, WasmSnapshotPersistence } from '@/rpc';
import { AppShell } from '@/shell/AppShell';
import { BootFrame } from '@/shell/BootFrame';
import { reportInteractive } from '@/shell/startupTiming';
import { PageWindowShell } from '@/shell/PageWindowShell';
import { QuickCaptureWindow } from '@/shell/QuickCaptureWindow';
import { TrayCalendarWindow } from '@/shell/TrayCalendarPopup';
import { WasmPersistenceGate } from '@/shell/WasmPersistenceGate';
import { useAppStore, type WindowTie } from '@/store/appStore';

/** By the `window` parameter of its address; the main window has none. */
const WINDOW_TIES: Readonly<Record<string, WindowTie>> = {
  page: 'stays',
  'quick-capture': 'follows',
  'tray-calendar': 'follows',
};

export interface AppProps {
  client?: BrulionClient;
  /** The browser build's snapshot persistence; `null` in the desktop and Android apps. */
  persistence?: WasmSnapshotPersistence | null;
  windowKindOverride?: string | null;
  windowPageIdOverride?: string | null;
  windowInitialTextOverride?: string;
}

export function App({
  client,
  persistence,
  windowKindOverride,
  windowPageIdOverride,
  windowInitialTextOverride,
}: AppProps) {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const language = useAppStore((s) => s.language);
  const flowResetEpoch = useAppStore((s) => s.flowResetEpoch);
  // An app that starts locked stays at its lock screen: that is shown in its language too.
  const settled = useAppStore((s) => s.ready || s.error !== null || s.lockStatus.locked);
  const [initialLanguageReady, setInitialLanguageReady] = useState(
    () => settled && isLanguageLoaded(language),
  );
  useDictionariesRevision();

  // Once the notebook's language is known, its dictionary is loaded before the app is shown
  // (the boot preloaded the language of the last run, so usually it is there already).
  useEffect(() => {
    if (!settled) return;
    rememberLanguage(language);
    if (!isLanguageLoaded(language)) {
      void loadLanguage(language).catch(() => {});
    }
  }, [settled, language]);

  const currentLanguageLoaded = isLanguageLoaded(language);
  const hasInitialLanguage = initialLanguageReady || (settled && currentLanguageLoaded);

  useEffect(() => {
    if (settled && currentLanguageLoaded && !initialLanguageReady) {
      setInitialLanguageReady(true);
    }
  }, [settled, currentLanguageLoaded, initialLanguageReady]);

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
    return { kind, pageId, text, locked: params.get('locked') === '1' };
  }, [windowKindOverride, windowPageIdOverride, windowInitialTextOverride]);

  const { kind } = windowParams;
  useEffect(() => {
    useAppStore.setState({ windowTie: WINDOW_TIES[kind ?? ''] ?? 'leads' });
    void bootstrap(client);
  }, [bootstrap, client, kind]);

  // Nothing translated may show before a dictionary is loaded, nor the app before its initial
  // notebook language is ready. Once shown, switching languages loads the new dictionary in place
  // so the shell stays mounted and view state (e.g. the open Settings section) is preserved.
  const dictionaryReady = settled
    ? hasInitialLanguage && isAnyLanguageLoaded()
    : isAnyLanguageLoaded();
  const interactive = settled && dictionaryReady;
  useEffect(() => {
    if (interactive) reportInteractive();
  }, [interactive]);
  if (!dictionaryReady) {
    return <BootFrame />;
  }

  if (windowParams.kind === 'quick-capture') {
    return <QuickCaptureWindow initialText={windowParams.text} startsLocked={windowParams.locked} />;
  }
  if (windowParams.kind === 'tray-calendar') {
    return <TrayCalendarWindow />;
  }
  if (windowParams.kind === 'page' && windowParams.pageId) {
    return <PageWindowShell initialPageId={windowParams.pageId} />;
  }

  return (
    <>
      <AppShell key={flowResetEpoch} />
      {persistence ? <WasmPersistenceGate persistence={persistence} /> : null}
    </>
  );
}

export default App;
