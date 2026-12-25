import {
  AlertCircle,
  Clock,
  Eye,
  EyeOff,
  Fingerprint,
  Lock,
  ShieldCheck,
  Trash2,
  Unlock,
} from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type FormEvent } from 'react';
import { Button, Chip } from '@/components';
import { trapTab } from '@/components/Modal';
import { useI18n } from '@/i18n/useI18n';
import { authenticateAndroidBiometric, isAndroidDeviceSecure } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { flushActiveEdits, settleWithin } from './draftFlush';
import { useNoNativeFullscreen } from './nativeFullscreen';
import { useOverlay } from './overlayStack';
import { useUnsavedSources } from './sourceSaves';

type BiometricState =
  | 'idle'
  | 'prompting'
  | 'cancelled'
  | 'failed'
  | 'lockout'
  | 'lockout_permanent'
  | 'unavailable'
  | 'success';

/** Runs `takeFocus`; the field behind the lock that loses the focus by it does not hear of that. */
function withoutBlur(takeFocus: () => void): void {
  const hush = (event: Event) => event.stopPropagation();
  window.addEventListener('blur', hush, true);
  window.addEventListener('focusout', hush, true);
  try {
    takeFocus();
  } finally {
    window.removeEventListener('blur', hush, true);
    window.removeEventListener('focusout', hush, true);
  }
}

/** The app is open again: `field`, left when the lock came (`withoutBlur`), hears of it now. */
async function tellLeft(field: Element): Promise<void> {
  // What the editors hold is saved first: the blur finds nothing to save a second time.
  await settleWithin(flushActiveEdits(), 1000);
  if (useAppStore.getState().lockStatus.locked || document.activeElement === field) return;
  field.dispatchEvent(new FocusEvent('blur'));
  field.dispatchEvent(new FocusEvent('focusout', { bubbles: true }));
}

export function LockScreenOverlay() {
  const { t } = useI18n();
  const lockStatus = useAppStore((s) => s.lockStatus);
  const client = useAppStore((s) => s.client);
  const vaultName = useAppStore((s) => s.vaultName);
  const platform = useAppStore((s) => s.platform);
  const settings = useAppStore((s) => s.settings);
  const unlockVault = useAppStore((s) => s.unlockVault);
  // The app or the window was to close, and holds a text that cannot be saved.
  const isAskedAboutText = useUnsavedSources((s) => s.asked !== null);

  const [passphrase, setPassphrase] = useState('');
  const [showPassphrase, setShowPassphrase] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [remainingMs, setRemainingMs] = useState<number>(lockStatus.retryAfterMs ?? 0);

  const [deviceSecure, setDeviceSecure] = useState(false);
  const [bioState, setBioState] = useState<BiometricState>('idle');

  const inputRef = useRef<HTMLInputElement>(null);
  const bioBtnRef = useRef<HTMLButtonElement>(null);
  const overlayRef = useRef<HTMLDivElement>(null);
  const prevLockedRef = useRef<boolean>(false);
  const autoPromptedRef = useRef<boolean>(false);
  const inFlightRef = useRef<boolean>(false);

  const bioAvailable =
    platform === 'android' &&
    settings?.biometricUnlock === true &&
    deviceSecure === true &&
    lockStatus.pinConfigured === true;

  // Query Android keyguard/biometric readiness when lock activates on Android.
  useEffect(() => {
    if (!lockStatus.locked || platform !== 'android' || !settings?.biometricUnlock) {
      setDeviceSecure(false);
      return;
    }
    let active = true;
    void isAndroidDeviceSecure().then((secure) => {
      if (active) setDeviceSecure(secure);
    });
    return () => {
      active = false;
    };
  }, [lockStatus.locked, platform, settings?.biometricUnlock]);

  // Reset per-lock-episode state ONLY when locked transitions false -> true.
  useEffect(() => {
    const wasLocked = prevLockedRef.current;
    prevLockedRef.current = lockStatus.locked;
    if (lockStatus.locked && !wasLocked) {
      autoPromptedRef.current = false;
      inFlightRef.current = false;
      setPassphrase('');
      setError(null);
      setShowPassphrase(false);
      setBioState('idle');
      setRemainingMs(lockStatus.retryAfterMs ?? 0);
    } else if (!lockStatus.locked) {
      autoPromptedRef.current = false;
      inFlightRef.current = false;
      setBioState('idle');
    }
  }, [lockStatus.locked, lockStatus.retryAfterMs]);

  // A blocking overlay like any other: what asks `hasBlockingOverlay()` holds back. Esc does
  // nothing here and nothing behind.
  useOverlay(lockStatus.locked, {
    blocking: true,
    onEscape: () => true,
    onTab: (event) => trapTab(event, overlayRef.current),
  });
  useNoNativeFullscreen(lockStatus.locked);

  // Biometric button when available (prevents IME popping under system prompt), else PIN input,
  // also once the prompt was cancelled or failed. While that one is disabled (a prompt is up, a
  // cooldown) the focus only stays on the overlay.
  const promptAheadRef = useRef(true);
  promptAheadRef.current = bioState === 'idle' || bioState === 'prompting';
  const placeFocus = () => {
    const field = (promptAheadRef.current ? bioBtnRef.current : null) ?? inputRef.current;
    if (field && !field.disabled) field.focus();
    else if (!overlayRef.current?.contains(document.activeElement)) overlayRef.current?.focus();
  };

  // The lock holds the keyboard from the frame it is drawn in: a field behind it that takes the
  // focus — a view that has loaded, an answer of the shell, a page in an iframe, Tab — gives it
  // back before a key can reach it, and does not hear that it had it. Not one of those places has
  // to know about the lock. Nor has the field that was typed into when the lock came: a field saves
  // what is typed when it is left, which the locked shell refuses, so it hears of it after the
  // unlock.
  useLayoutEffect(() => {
    if (!lockStatus.locked) return;
    const takeBack = (event?: Event) => {
      if (overlayRef.current?.contains(document.activeElement)) return;
      event?.stopPropagation();
      withoutBlur(placeFocus);
    };
    const left = document.activeElement;
    // (The overlay itself first: the field comes a frame later, when it is known which one.)
    withoutBlur(() => overlayRef.current?.focus());
    document.addEventListener('focusin', takeBack, true);
    // (An iframe that takes the focus only tells the window that it lost it.)
    window.addEventListener('blur', takeBack);
    // (While something is in the browser's full screen, nothing outside it can have the focus. This
    // event goes on to the others who listen.)
    const afterFullscreen = () => takeBack();
    document.addEventListener('fullscreenchange', afterFullscreen);
    return () => {
      document.removeEventListener('focusin', takeBack, true);
      window.removeEventListener('blur', takeBack);
      document.removeEventListener('fullscreenchange', afterFullscreen);
      if (left && !useAppStore.getState().lockStatus.locked) void tellLeft(left);
    };
  }, [lockStatus.locked]);

  // The place changes when the biometric state does, and when the PIN is told of: of a notebook that
  // opens locked it is known only a moment after the lock.
  useEffect(() => {
    if (!lockStatus.locked) return;
    const raf = requestAnimationFrame(placeFocus);
    return () => cancelAnimationFrame(raf);
  }, [lockStatus.locked, lockStatus.pinConfigured, bioAvailable, bioState]);

  useEffect(() => {
    if (lockStatus.locked && (lockStatus.retryAfterMs ?? 0) > 0) {
      setRemainingMs(lockStatus.retryAfterMs);
    }
  }, [lockStatus.locked, lockStatus.retryAfterMs]);

  const hasCooldown = remainingMs > 0;
  useEffect(() => {
    if (!lockStatus.locked || !hasCooldown) return;
    const timer = window.setInterval(() => {
      setRemainingMs((prev) => Math.max(0, prev - 1000));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [lockStatus.locked, hasCooldown]);

  const runBiometricPrompt = useCallback(async () => {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    setBioState('prompting');
    setError(null);
    try {
      const result = await authenticateAndroidBiometric({
        title: t('lockBioPromptTitle'),
        subtitle: t('lockBioPromptSubtitle'),
        cancelLabel: t('cancel'),
      });
      if (result.ok) {
        const unlocked = await unlockVault('', { biometricVerified: true });
        if (unlocked.unlocked) {
          setBioState('success');
          setPassphrase('');
          setRemainingMs(0);
          return;
        }
        setBioState('failed');
        setError(unlocked.error ?? unlocked.message ?? t('lockBioFailed'));
        requestAnimationFrame(() => inputRef.current?.focus());
        return;
      }
      const code = result.code ?? (result.error ? 'failed' : 'cancelled');
      if (code === 'cancelled') {
        setBioState('cancelled');
      } else if (code === 'lockout') {
        setBioState('lockout');
      } else if (code === 'lockout_permanent') {
        setBioState('lockout_permanent');
      } else if (code === 'unavailable') {
        setBioState('unavailable');
      } else {
        setBioState('failed');
      }
      requestAnimationFrame(() => inputRef.current?.focus());
    } finally {
      inFlightRef.current = false;
    }
  }, [t, unlockVault]);

  // Single-shot auto-prompt per lock episode (never loops on cancel/fail/lockout/StrictMode/visibility).
  useEffect(() => {
    if (!lockStatus.locked || !bioAvailable || remainingMs > 0) return;
    if (autoPromptedRef.current || inFlightRef.current) return;

    const triggerOnce = () => {
      if (autoPromptedRef.current || inFlightRef.current) return;
      if (document.visibilityState !== 'visible') return;
      autoPromptedRef.current = true;
      void runBiometricPrompt();
    };

    if (document.visibilityState === 'visible') {
      const raf = requestAnimationFrame(triggerOnce);
      return () => cancelAnimationFrame(raf);
    }

    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        triggerOnce();
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, [lockStatus.locked, bioAvailable, remainingMs, runBiometricPrompt]);

  if (!lockStatus.locked) {
    return null;
  }

  const cooldownSecs = Math.ceil(remainingMs / 1000);
  const inCooldown = cooldownSecs > 0;
  const requiresSecret = lockStatus.pinConfigured;
  const showBiometricControls = bioAvailable && bioState !== 'unavailable';
  const biometricDisabled =
    bioState === 'prompting' || bioState === 'lockout' || bioState === 'lockout_permanent';

  const bioStatusMessage =
    bioState === 'prompting'
      ? t('lockBioPrompting')
      : bioState === 'cancelled'
        ? t('lockBioCancelled')
        : bioState === 'failed'
          ? t('lockBioFailed')
          : bioState === 'lockout'
            ? t('lockBioLockout')
            : bioState === 'lockout_permanent'
              ? t('lockBioLockoutPermanent')
              : bioState === 'unavailable'
                ? t('lockBioUnavailable')
                : '';

  const bioStatusIsAlert =
    bioState === 'failed' || bioState === 'lockout' || bioState === 'lockout_permanent';

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (submitting || inCooldown) return;
    setSubmitting(true);
    setError(null);
    try {
      const res = await unlockVault(requiresSecret ? passphrase : '');
      if (!res.unlocked) {
        setError(res.error ?? res.message ?? t('lockTitle'));
        if (res.retryAfterMs > 0) {
          setRemainingMs(res.retryAfterMs);
        }
        requestAnimationFrame(() => inputRef.current?.focus());
      } else {
        setPassphrase('');
        setRemainingMs(0);
      }
    } finally {
      setSubmitting(false);
    }
  };

  return (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog handles its own keys
    <div
      ref={overlayRef}
      tabIndex={-1}
      className="lock-overlay"
      role="dialog"
      aria-modal="true"
      aria-label={t('lockTitle')}
      data-testid="lock-screen-overlay"
      onKeyDown={(event) => {
        // A view behind the lock that listens on the window for its shortcut hears none. Escape
        // and Tab are the overlay stack's, which keeps them for the lock.
        if (event.key === 'Escape' || event.key === 'Tab') return;
        event.stopPropagation();
        // The WebView's own Find would search the note behind the lock.
        const mod = event.ctrlKey || event.metaKey;
        if (event.key === 'F3' || (mod && /^[fg]$/i.test(event.key))) event.preventDefault();
      }}
    >
      <div className="lock-card">
        <div className="lock-card__brand">
          <span className="lock-card__emblem" aria-hidden="true">
            <Lock size={22} strokeWidth={1.75} />
          </span>
          {lockStatus.encryptedVault ? (
            <Chip kind="accent" icon={<ShieldCheck size={13} />}>
              {t('lockEncryptedBadge')}
            </Chip>
          ) : null}
        </div>

        <div className="lock-card__copy">
          <h1 className="lock-card__title">{t('lockTitle')}</h1>
          <p className="lock-card__subtitle">
            {showBiometricControls
              ? t('lockBioSubtitle', { vault: vaultName })
              : requiresSecret
                ? t('lockSubtitle', { vault: vaultName })
                : t('lockNoPinSubtitle')}
          </p>
        </div>

        {showBiometricControls ? (
          <div className="lock-bio">
            <Button
              ref={bioBtnRef}
              type="button"
              variant="primary"
              className="lock-bio__btn"
              loading={bioState === 'prompting'}
              disabled={biometricDisabled}
              aria-busy={bioState === 'prompting' || undefined}
              icon={<Fingerprint size={18} aria-hidden="true" />}
              data-testid="lock-biometric-btn"
              onClick={() => void runBiometricPrompt()}
            >
              {t('lockBioButton')}
            </Button>

            <p
              className="lock-bio__status"
              data-testid="lock-biometric-status"
              data-state={bioState}
              role={bioStatusIsAlert ? 'alert' : 'status'}
              aria-live={bioStatusIsAlert ? 'assertive' : 'polite'}
            >
              {bioStatusIsAlert ? <AlertCircle size={14} aria-hidden="true" /> : null}
              <span>{bioStatusMessage}</span>
            </p>

            <div
              className="lock-bio__divider"
              role="separator"
              data-testid="lock-biometric-divider"
            >
              <span>{t('lockBioOrPin')}</span>
            </div>
          </div>
        ) : bioState === 'unavailable' ? (
          <p
            className="lock-bio__status"
            data-testid="lock-biometric-status"
            data-state="unavailable"
            role="status"
            aria-live="polite"
          >
            <span>{t('lockBioUnavailable')}</span>
          </p>
        ) : null}

        <form className="lock-form" onSubmit={(e) => void handleSubmit(e)}>
          {requiresSecret ? (
            <div className="lock-form__input-wrap">
              <input
                ref={inputRef}
                type={showPassphrase ? 'text' : 'password'}
                className={`b-field lock-form__input ${error ? 'lock-form__input--error' : ''}`.trim()}
                aria-label={t('lockPassphraseLabel')}
                placeholder={t('lockPassphrasePlaceholder')}
                autoComplete="current-password"
                disabled={inCooldown}
                value={passphrase}
                onChange={(e) => {
                  setPassphrase(e.target.value);
                  if (error) setError(null);
                }}
              />
              <Button
                variant="icon"
                className="lock-form__eye"
                aria-label={showPassphrase ? t('lockHidePassphrase') : t('lockShowPassphrase')}
                icon={showPassphrase ? <EyeOff size={16} /> : <Eye size={16} />}
                onClick={() => setShowPassphrase((v) => !v)}
              />
            </div>
          ) : null}

          {inCooldown ? (
            <div className="lock-form__cooldown" role="status" data-testid="lock-cooldown">
              <Clock size={14} aria-hidden="true" />
              <span>{t('lockRetryCountdown', { seconds: cooldownSecs })}</span>
            </div>
          ) : null}

          {error && !inCooldown ? (
            <div className="lock-form__error" role="alert" data-testid="lock-error">
              <AlertCircle size={14} aria-hidden="true" />
              <span>{error}</span>
            </div>
          ) : null}

          {lockStatus.failedAttempts > 0 ? (
            <p className="voice-meta lock-form__attempts" data-testid="lock-failed-attempts">
              {t('lockFailedAttemptsLabel', { count: lockStatus.failedAttempts })}
            </p>
          ) : null}

          <Button
            type="submit"
            variant={showBiometricControls ? 'secondary' : 'primary'}
            className="lock-form__submit"
            loading={submitting}
            disabled={inCooldown}
            icon={<Unlock size={15} />}
          >
            {t('lockUnlockButton')}
          </Button>
        </form>

        {isAskedAboutText ? (
          <div className="lock-form" role="alert" data-testid="lock-unsaved-text">
            <div className="lock-form__cooldown">
              <AlertCircle size={14} aria-hidden="true" />
              <span>{t('lockUnsavedText')}</span>
            </div>
            <Button
              type="button"
              variant="danger"
              icon={<Trash2 size={15} />}
              data-testid="lock-unsaved-text-discard"
              onClick={() => useUnsavedSources.getState().answer(true)}
            >
              {t('lockUnsavedTextDiscard')}
            </Button>
          </div>
        ) : null}

        {lockStatus.hint ? (
          <p className="lock-card__hint voice-meta" data-testid="lock-custom-hint">
            {t('lockHintPrefix', { hint: lockStatus.hint })}
          </p>
        ) : client?.transportKind === 'mock' ? (
          <p className="lock-card__hint voice-meta" data-testid="lock-demo-hint">
            {t('lockDemoHint')}
          </p>
        ) : null}
      </div>
    </div>
  );
}
