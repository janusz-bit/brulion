import { StrictMode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { detectInitialLanguage, loadLanguage } from '@/i18n';
import type { WebRuntime } from '@/rpc';
import { BootFrame } from '@/shell/BootFrame';
import { markStartup } from '@/shell/startupTiming';
import { App } from './App';

export interface StartAppOptions {
  /** Creates the RPC runtime (Tauri IPC, the browser's WebAssembly shell or the mock). */
  initRuntime: () => Promise<Pick<WebRuntime, 'client'> & Partial<Pick<WebRuntime, 'persistence'>>>;
  /** Mounts the root (tests pass their own). */
  createRootFn?: (el: HTMLElement) => Root;
}

/**
 * Starts the app in `rootEl`: the boot frame is rendered at once, the dictionary of the last
 * run's language is fetched while the runtime starts (the WebAssembly shell takes a while), and
 * `App` replaces the frame as soon as the runtime is there. A runtime that cannot start shows a
 * card with the reason and a reload button.
 */
export function startApp(rootEl: HTMLElement, options: StartAppOptions): Promise<void> {
  markStartup('boot');
  void loadLanguage(detectInitialLanguage()).catch(() => {});
  const root = (options.createRootFn ?? createRoot)(rootEl);
  root.render(
    <StrictMode>
      <BootFrame />
    </StrictMode>,
  );
  return options.initRuntime().then(
    (runtime) => {
      markStartup('runtime');
      root.render(
        <StrictMode>
          <App client={runtime.client} persistence={runtime.persistence ?? null} />
        </StrictMode>,
      );
    },
    (err: unknown) => {
      root.unmount();
      showStartupError(rootEl, err);
    },
  );
}

function showStartupError(rootEl: HTMLElement, err: unknown): void {
  const msg = err instanceof Error ? err.message : String(err);
  const card = document.createElement('div');
  card.dataset.testid = 'boot-error';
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
}
