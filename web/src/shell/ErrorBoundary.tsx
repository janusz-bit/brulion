import { AlertTriangle } from 'lucide-react';
import { Component, useEffect, useRef, useState, type ErrorInfo, type ReactNode } from 'react';
import { Button } from '@/components/Button';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { flushActiveEdits } from './draftFlush';
import { errorSummary, formatRenderErrorDetails, recordRenderError } from './renderErrors';
import { RenderFaultProbe } from './renderFaults';

/**
 * Containing an error thrown while React renders (docs/TAURI.md "When a view fails to render").
 *
 * Without a boundary React 19 answers such an error by removing the whole tree: a blank window.
 * A boundary keeps the failure where it happened — its content is replaced by `fallback`, the
 * rest of the window goes on — and when it catches one it
 *
 * 1. has every block editor save what is typed and not handed over yet (`flushActiveEdits`),
 *    also the editors of the very content being replaced: their listeners are still there when
 *    `componentDidCatch` runs;
 * 2. writes the error into the event log (`recordRenderError`).
 *
 * "Try again" (`retry`) renders the content anew; a change of `resetKey` does the same (the user
 * went elsewhere: what failed there may work here).
 */

export interface ErrorFallbackProps {
  /** Where it failed, as the log names it (`view:tasks`). */
  where: string;
  error: unknown;
  componentStack: string | null;
  /** Renders the failed content again. */
  retry: () => void;
  /** The saves started when the error was caught (`flushActiveEdits`). */
  pendingSaves: Promise<unknown>[];
}

export interface ErrorBoundaryProps {
  /** The kind of place: `view`, `inspector`, `overlay`, `root`… */
  scope: string;
  /** Which one of that kind (`tasks`, `shortcuts`); the log says `scope:name`. */
  name?: string | undefined;
  /** A change of it renders the content again after a failure. */
  resetKey?: unknown;
  fallback: (props: ErrorFallbackProps) => ReactNode;
  children?: ReactNode;
}

interface ErrorBoundaryState {
  failure: { error: unknown } | null;
  componentStack: string | null;
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  override state: ErrorBoundaryState = { failure: null, componentStack: null };

  private pendingSaves: Promise<unknown>[] = [];

  static getDerivedStateFromError(error: unknown): Partial<ErrorBoundaryState> {
    return { failure: { error }, componentStack: null };
  }

  /** The boundary's name in the log; the root's `onCaughtError` reads it off the instance. */
  get logScope(): string {
    return this.props.name ? `${this.props.scope}:${this.props.name}` : this.props.scope;
  }

  override componentDidCatch(error: unknown, info: ErrorInfo): void {
    this.pendingSaves = flushActiveEdits();
    recordRenderError(this.logScope, error, info.componentStack, 'caught');
    this.setState({ componentStack: info.componentStack ?? null });
  }

  override componentDidUpdate(prev: ErrorBoundaryProps): void {
    if (this.state.failure && !Object.is(prev.resetKey, this.props.resetKey)) {
      this.retry();
    }
  }

  retry = (): void => {
    this.pendingSaves = [];
    this.setState({ failure: null, componentStack: null });
  };

  override render(): ReactNode {
    const { failure, componentStack } = this.state;
    if (failure) {
      return this.props.fallback({
        where: this.logScope,
        error: failure.error,
        componentStack,
        retry: this.retry,
        pendingSaves: this.pendingSaves,
      });
    }
    return (
      <>
        <RenderFaultProbe scope={this.props.scope} name={this.props.name} />
        {this.props.children}
      </>
    );
  }
}

/** What a bug report needs beside the error: the app, the system, the view. Nothing of the notes. */
export function renderErrorContext(): string[] {
  const lines: string[] = [];
  try {
    const state = useAppStore.getState();
    const version = state.desktopSettings?.appVersion;
    if (version) lines.push(`Version: ${version}`);
    if (state.platform) lines.push(`Platform: ${state.platform}`);
    if (state.ready) lines.push(`View: ${state.activeDestination}`);
  } catch {
    // The store is what failed: the report goes without it.
  }
  if (typeof navigator !== 'undefined' && navigator.userAgent) {
    lines.push(`User agent: ${navigator.userAgent}`);
  }
  return lines;
}

export type CopyState = 'idle' | 'copied' | 'shown';

/**
 * "Copy details": the report goes to the clipboard and the button says so for a moment. Where
 * the clipboard refuses (a WebView without the permission), the report is shown to be selected
 * by hand instead (`state === 'shown'`).
 */
export function useCopyErrorDetails(input: {
  where: string;
  error: unknown;
  componentStack: string | null;
}): { state: CopyState; details: string; copy: () => void } {
  const [state, setState] = useState<CopyState>('idle');
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const inputRef = useRef(input);
  inputRef.current = input;
  const [details, setDetails] = useState('');

  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );

  const copy = () => {
    const current = inputRef.current;
    const text = formatRenderErrorDetails({
      scope: current.where,
      error: current.error,
      componentStack: current.componentStack,
      context: renderErrorContext(),
    });
    setDetails(text);
    const shown = () => setState('shown');
    let written: Promise<void> | undefined;
    try {
      written = navigator.clipboard?.writeText(text);
    } catch {
      written = undefined;
    }
    if (!written) {
      shown();
      return;
    }
    written.then(() => {
      setState('copied');
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setState('idle'), 2_000);
    }, shown);
  };

  return { state, details, copy };
}

export interface ErrorPanelProps extends ErrorFallbackProps {
  /** `view`: centred in a view's sheet. `panel`: a narrow side panel. `dialog`: inside a dialog. */
  layout?: 'view' | 'panel' | 'dialog';
  /** The one line of what happened; by default the layout's own. */
  title?: string;
  /** Closes what failed (a dialog). */
  onClose?: (() => void) | undefined;
  /** Another way out, beside "Try again" (the built-in view an extension's view replaced). */
  action?: { label: string; onClick: () => void; testId?: string } | undefined;
}

/**
 * The inline error of a view, a side panel or a dialog: the crimson mark, one line of what
 * happened, the error itself in small mono, and "Try again" — the rest of the window is as it
 * was (DESIGN.md: error is crimson text with its icon; one line, one action, no illustration).
 */
export function ErrorPanel({
  where,
  error,
  componentStack,
  retry,
  layout = 'view',
  title,
  onClose,
  action,
}: ErrorPanelProps) {
  const { t } = useI18n();
  const { state, details, copy } = useCopyErrorDetails({ where, error, componentStack });
  const heading =
    title ??
    (layout === 'panel'
      ? t('renderErrorPanelTitle')
      : layout === 'dialog'
        ? t('renderErrorDialogTitle')
        : t('renderErrorViewTitle'));
  return (
    <div
      className={`render-error render-error--${layout}`}
      role="alert"
      data-testid="render-error"
      data-error-scope={where}
    >
      <p className="render-error__title">
        <AlertTriangle size={16} className="render-error__mark" aria-hidden="true" />
        <span>{heading}</span>
      </p>
      <p className="render-error__hint">{t('renderErrorViewBody')}</p>
      <p className="render-error__message" data-testid="render-error-message">
        {errorSummary(error)}
      </p>
      <div className="render-error__actions">
        <Button
          variant="secondary"
          size={layout === 'view' ? 'md' : 'sm'}
          data-testid="render-error-retry"
          onClick={retry}
        >
          {t('renderErrorTryAgain')}
        </Button>
        {action ? (
          <Button
            variant="secondary"
            size={layout === 'view' ? 'md' : 'sm'}
            data-testid={action.testId ?? 'render-error-action'}
            onClick={action.onClick}
          >
            {action.label}
          </Button>
        ) : null}
        {onClose ? (
          <Button
            variant="secondary"
            size={layout === 'view' ? 'md' : 'sm'}
            data-testid="render-error-close"
            onClick={onClose}
          >
            {t('close')}
          </Button>
        ) : null}
        <Button
          variant="ghost"
          size={layout === 'view' ? 'md' : 'sm'}
          data-testid="render-error-copy"
          onClick={copy}
        >
          {state === 'copied' ? t('renderErrorCopied') : t('renderErrorCopyDetails')}
        </Button>
      </div>
      {state === 'shown' ? (
        <textarea
          className="render-error__details"
          data-testid="render-error-details"
          aria-label={t('renderErrorDetailsLabel')}
          readOnly
          rows={6}
          value={details}
          onFocus={(event) => event.currentTarget.select()}
        />
      ) : null}
    </div>
  );
}

export interface ViewErrorBoundaryProps {
  scope: string;
  name?: string | undefined;
  resetKey?: unknown;
  layout?: 'view' | 'panel' | 'dialog';
  title?: string;
  onClose?: (() => void) | undefined;
  action?: ErrorPanelProps['action'];
  /**
   * The class of the element the failed content stood in (a side panel's `<aside>`): the error
   * is shown in a frame of that class, so the window's columns stay where they were.
   */
  frame?: string;
  children?: ReactNode;
}

/** A boundary whose failure is the inline `ErrorPanel`: views, side panels, a dialog's content. */
export function ViewErrorBoundary({
  scope,
  name,
  resetKey,
  layout = 'view',
  title,
  onClose,
  action,
  frame,
  children,
}: ViewErrorBoundaryProps) {
  return (
    <ErrorBoundary
      scope={scope}
      name={name}
      resetKey={resetKey}
      fallback={(failure) => {
        const panel = (
          <ErrorPanel
            {...failure}
            layout={layout}
            {...(title !== undefined ? { title } : {})}
            onClose={onClose}
            action={action}
          />
        );
        return frame ? <div className={frame}>{panel}</div> : panel;
      }}
    >
      {children}
    </ErrorBoundary>
  );
}
