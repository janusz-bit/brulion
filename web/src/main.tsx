import './styles/fonts.css';
import './styles/tokens.css';
import './styles/app.css';
import './styles/nocny2-clean.css';
import './styles/views-polish.css';
import './styles/desktop-platform.css';
import './styles/productivity-suite.css';
import './styles/sync-backups-merge.css';
import './styles/io-publish-qr-clipper.css';
import './styles/pdf-gym-polish.css';
import './styles/agents-unified.css';
import './styles/editor-outliner.css';
import './styles/rich-blocks-views.css';
import './styles/settings-parity.css';
import './styles/android-mobile.css';
import './styles/android-platform.css';
import './styles/ai-speech-media.css';
import './styles/automation-macros-plugins.css';
import './styles/views-parity-m10a.css';
import './styles/pwa-web-m10b.css';
import './styles/components.css';

import { initPwaRuntime, initWebRuntime, installWasmAutoBoot, isTauriRuntime } from '@/rpc';
import { hasWebKitGtkOverlayScrollbars, installCoveredScrollbars } from '@/shell/coveredScrollbars';
import { revealDesktopWindowAfterFirstPaint } from '@/shell/desktopFirstPaint';
import { prepareFlowHarnessBoot, readFlowHarnessBootConfig } from '@/shell/flowHarness';
import { installJsErrorLog } from '@/shell/jsErrorLog';
import { installNativeAppFeel } from '@/shell/nativeFeel';
import { finalizeFlowHarnessBoot } from '@/store/appStore';
import { hydrateCachedStartupTheme } from '@/styles/theme';
import { startApp } from './boot';

// Capture uncaught JS errors and unhandled rejections from the earliest possible point in memory.
installJsErrorLog();
installNativeAppFeel();
if (hasWebKitGtkOverlayScrollbars()) installCoveredScrollbars();
hydrateCachedStartupTheme();

const flowHarnessConfig = readFlowHarnessBootConfig();
if (flowHarnessConfig) {
  prepareFlowHarnessBoot(flowHarnessConfig);
}

const rootEl = document.getElementById('root');
if (!rootEl) {
  throw new Error('Missing #root element');
}

if (import.meta.env.VITE_ENABLE_WASM_AUTOBOOT === 'true') {
  installWasmAutoBoot();
}

if (!isTauriRuntime() && !flowHarnessConfig) {
  initPwaRuntime();
}

const requireWasm = import.meta.env.VITE_ENABLE_WASM_AUTOBOOT === 'true' && !isTauriRuntime();

// The boot frame paints at once in the active theme; the app replaces it when the runtime is up.
void startApp(rootEl, {
  initRuntime: async () => {
    const runtime = await initWebRuntime(
      flowHarnessConfig
        ? { requireWasm, persistence: { harnessBypass: true }, tabs: null }
        : { requireWasm },
    );
    if (flowHarnessConfig) {
      finalizeFlowHarnessBoot(flowHarnessConfig);
    }
    return runtime;
  },
});
void revealDesktopWindowAfterFirstPaint();
