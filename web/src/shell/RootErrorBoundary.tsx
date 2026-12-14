import { AlertTriangle } from 'lucide-react';
import { useEffect, useState, useSyncExternalStore, type ReactNode } from 'react';
import {
  detectInitialLanguage,
  dictionariesRevision,
  isAnyLanguageLoaded,
  loadLanguage,
  subscribeDictionaries,
  translate,
  type TranslationKey,
} from '@/i18n';
import { isTauriRuntime, subscribeIpcUiRequest, type UiLanguage } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { settleWithin } from './draftFlush';
import { ErrorBoundary, useCopyErrorDetails, type ErrorFallbackProps } from './ErrorBoundary';
import { handleIpcUiRequest } from './ipcUiRequests';
import { errorSummary } from './renderErrors';

type RecoveryKey = Extract<
  TranslationKey,
  | 'renderErrorRootTitle'
  | 'renderErrorRootBody'
  | 'renderErrorReload'
  | 'renderErrorCopyDetails'
  | 'renderErrorCopied'
  | 'renderErrorDetailsLabel'
>;

/**
 * The recovery screen's words for the moment no dictionary is loaded (the app failed before its
 * language arrived, or the dictionary's chunk cannot be fetched): the same texts as
 * `web/src/i18n/{en,pl,de}.ts`, which are used whenever one is there.
 */
export const RECOVERY_BUILT_IN_TEXTS: Record<UiLanguage, Record<RecoveryKey, string>> = {
  en: {
    renderErrorRootTitle: 'Brulion ran into an error',
    renderErrorRootBody:
      'The window could not be shown. Your notes are saved on disk — reload to carry on.',
    renderErrorReload: 'Reload',
    renderErrorCopyDetails: 'Copy details',
    renderErrorCopied: 'Copied',
    renderErrorDetailsLabel: 'Error details',
  },
  pl: {
    renderErrorRootTitle: 'Brulion napotkał błąd',
    renderErrorRootBody:
      'Nie udało się pokazać okna. Notatki są zapisane na dysku — odśwież, aby pracować dalej.',
    renderErrorReload: 'Odśwież',
    renderErrorCopyDetails: 'Kopiuj szczegóły',
    renderErrorCopied: 'Skopiowano',
    renderErrorDetailsLabel: 'Szczegóły błędu',
  },
  de: {
    renderErrorRootTitle: 'Brulion ist auf einen Fehler gestoßen',
    renderErrorRootBody:
      'Das Fenster konnte nicht angezeigt werden. Deine Notizen sind auf der Festplatte gespeichert – lade neu, um weiterzuarbeiten.',
    renderErrorReload: 'Neu laden',
    renderErrorCopyDetails: 'Details kopieren',
    renderErrorCopied: 'Kopiert',
    renderErrorDetailsLabel: 'Fehlerdetails',
  },
};

/** The notebook's language once the app knows it, else the one it would have started in. */
function recoveryLanguage(): UiLanguage {
  try {
    const state = useAppStore.getState();
    if (state.ready) return state.language;
  } catch {
    // The store is what failed.
  }
  return detectInitialLanguage();
}

export interface RootRecoveryScreenProps extends ErrorFallbackProps {
  /** Loads the page again (tests pass their own). */
  onReload?: (() => void) | undefined;
}

/**
 * What the window shows when the app itself failed to render: what happened, "Reload" and "Copy
 * details" (DESIGN.md: the true-black ground, one coral action, crimson for the error's mark).
 * It stands on as little of the app as it can — no shell, no view, the store only read — and
 * keeps answering the remote control, so a test or an agent driving the app can see the screen
 * and press its buttons.
 */
export function RootRecoveryScreen({
  where,
  error,
  componentStack,
  pendingSaves,
  onReload,
}: RootRecoveryScreenProps) {
  useSyncExternalStore(subscribeDictionaries, dictionariesRevision, dictionariesRevision);
  const language = recoveryLanguage();
  const [reloading, setReloading] = useState(false);
  const { state, details, copy } = useCopyErrorDetails({ where, error, componentStack });

  useEffect(() => {
    if (!isAnyLanguageLoaded()) {
      void loadLanguage(language).catch(() => {});
    }
  }, [language]);

  // The shell's own subscription went with the shell.
  useEffect(() => {
    if (!isTauriRuntime()) return;
    return subscribeIpcUiRequest(handleIpcUiRequest);
  }, []);

  const t = (key: RecoveryKey) =>
    isAnyLanguageLoaded() ? translate(language, key) : RECOVERY_BUILT_IN_TEXTS[language][key];

  const reload = () => {
    if (reloading) return;
    setReloading(true);
    // What was being typed is on its way to the notebook: it gets a moment to arrive.
    void settleWithin(pendingSaves, 1_000).then(() => {
      if (onReload) onReload();
      else window.location.reload();
    });
  };

  return (
    <div className="recovery-screen" role="alert" data-testid="recovery-screen" lang={language}>
      <div className="recovery-screen__card">
        <h1 className="recovery-screen__title">
          <AlertTriangle size={20} className="recovery-screen__mark" aria-hidden="true" />
          <span>{t('renderErrorRootTitle')}</span>
        </h1>
        <p className="recovery-screen__body">{t('renderErrorRootBody')}</p>
        <p className="recovery-screen__message" data-testid="recovery-message">
          {errorSummary(error)}
        </p>
        <div className="recovery-screen__actions">
          <button
            type="button"
            className="b-btn b-btn--primary"
            data-testid="recovery-reload"
            disabled={reloading}
            onClick={reload}
          >
            {t('renderErrorReload')}
          </button>
          <button
            type="button"
            className="b-btn b-btn--secondary"
            data-testid="recovery-copy"
            onClick={copy}
          >
            {state === 'copied' ? t('renderErrorCopied') : t('renderErrorCopyDetails')}
          </button>
        </div>
        {state === 'shown' ? (
          <textarea
            className="render-error__details"
            data-testid="recovery-details"
            aria-label={t('renderErrorDetailsLabel')}
            readOnly
            rows={8}
            value={details}
            onFocus={(event) => event.currentTarget.select()}
          />
        ) : null}
      </div>
    </div>
  );
}

export interface RootErrorBoundaryProps {
  onReload?: (() => void) | undefined;
  children?: ReactNode;
}

/** The boundary around the whole app: a failure nothing nearer caught shows the recovery screen. */
export function RootErrorBoundary({ onReload, children }: RootErrorBoundaryProps) {
  return (
    <ErrorBoundary
      scope="root"
      fallback={(failure) => <RootRecoveryScreen {...failure} onReload={onReload} />}
    >
      {children}
    </ErrorBoundary>
  );
}
