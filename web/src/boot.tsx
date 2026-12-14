import { StrictMode } from 'react';
import { createRoot, type Root, type RootOptions } from 'react-dom/client';
import { detectInitialLanguage, loadLanguage } from '@/i18n';
import type { WebRuntime } from '@/rpc';
import { BootFrame } from '@/shell/BootFrame';
import { renderErrorRootOptions } from '@/shell/renderErrors';
import { RootErrorBoundary } from '@/shell/RootErrorBoundary';
import { markStartup } from '@/shell/startupTiming';
import { App } from './App';

export interface StartAppOptions {
  /** Creates the RPC runtime (Tauri IPC, the browser's WebAssembly shell or the mock). */
  initRuntime: () => Promise<Pick<WebRuntime, 'client'> & Partial<Pick<WebRuntime, 'persistence'>>>;
  /**
   * Mounts the root (tests pass their own). `options` carries the hooks that log render errors
   * (`onCaughtError`, `onUncaughtError`).
   */
  createRootFn?: (el: HTMLElement, options: RootOptions) => Root;
}

/**
 * Starts the app in `rootEl`: the boot frame is rendered at once, the dictionary of the last
 * run's language is fetched while the runtime starts (the WebAssembly shell takes a while), and
 * `App` replaces the frame as soon as the runtime is there. A runtime that cannot start shows a
 * card with the reason and a reload button.
 *
 * An error thrown while the app renders is contained (docs/TAURI.md "When a view fails to
 * render"): `RootErrorBoundary` shows the recovery screen for what no nearer boundary caught,
 * and the root's own hooks write caught and uncaught errors into the event log. Should even the
 * recovery screen fail, React empties the root — then the same plain card as for a runtime that
 * cannot start is put there, so the window is never left blank.
 */
export function startApp(rootEl: HTMLElement, options: StartAppOptions): Promise<void> {
  markStartup('boot');
  void loadLanguage(detectInitialLanguage()).catch(() => {});
  let root: Root | null = null;
  const rootOptions = renderErrorRootOptions({
    onFatal: (err) => {
      // Not from inside React's own commit: once it is done with the tree it removed.
      setTimeout(() => {
        try {
          root?.unmount();
        } catch {
          // Already unmounted.
        }
        showStartupError(rootEl, err);
      }, 0);
    },
  });
  const mounted = (options.createRootFn ?? createRoot)(rootEl, rootOptions);
  root = mounted;
  mounted.render(
    <StrictMode>
      <BootFrame />
    </StrictMode>,
  );
  return options.initRuntime().then(
    (runtime) => {
      markStartup('runtime');
      mounted.render(
        <StrictMode>
          <RootErrorBoundary>
            <App client={runtime.client} persistence={runtime.persistence ?? null} />
          </RootErrorBoundary>
        </StrictMode>,
      );
    },
    (err: unknown) => {
      mounted.unmount();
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
