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

import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { initPwaRuntime, initWebRuntime, installWasmAutoBoot, isTauriRuntime } from '@/rpc';
import { installNativeAppFeel } from '@/shell/nativeFeel';
import { App } from './App';

installNativeAppFeel();

const rootEl = document.getElementById('root');
if (!rootEl) {
  throw new Error('Missing #root element');
}

if (import.meta.env.VITE_ENABLE_WASM_AUTOBOOT === 'true') {
  installWasmAutoBoot();
}

if (!isTauriRuntime()) {
  initPwaRuntime();
}

void initWebRuntime().then((runtime) => {
  createRoot(rootEl).render(
    <StrictMode>
      <App client={runtime.client} />
    </StrictMode>,
  );
});
