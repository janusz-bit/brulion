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

const requireWasm = import.meta.env.VITE_ENABLE_WASM_AUTOBOOT === 'true' && !isTauriRuntime();

void initWebRuntime({ requireWasm })
  .then((runtime) => {
    createRoot(rootEl).render(
      <StrictMode>
        <App client={runtime.client} />
      </StrictMode>,
    );
  })
  .catch((err) => {
    const msg = err instanceof Error ? err.message : String(err);
    const card = document.createElement('div');
    card.style.cssText =
      'max-width:460px;margin:15vh auto;padding:24px;border-radius:12px;background:var(--brulion-bg-elevated);color:var(--brulion-fg);font-family:var(--brulion-font-ui);';
    const heading = document.createElement('h1');
    heading.style.cssText = 'margin:0 0 8px;font-size:18px;font-weight:600;';
    heading.textContent = 'Brulion';
    const body = document.createElement('p');
    body.style.cssText = 'margin:0 0 16px;font-size:14px;color:var(--brulion-fg-muted);';
    body.textContent = msg;
    const retry = document.createElement('button');
    retry.type = 'button';
    retry.style.cssText =
      'padding:8px 14px;border-radius:8px;border:0;background:var(--brulion-accent-solid);color:var(--brulion-accent-on);cursor:pointer;font-weight:500;';
    const browserLang = (navigator.language || 'en').toLowerCase();
    retry.textContent = browserLang.startsWith('pl')
      ? 'Odśwież'
      : browserLang.startsWith('de')
        ? 'Neu laden'
        : 'Reload';
    retry.addEventListener('click', () => window.location.reload());
    card.append(heading, body, retry);
    rootEl.replaceChildren(card);
  });
