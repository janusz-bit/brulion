import { AlertCircle, Clock, Eye, EyeOff, Lock, ShieldCheck, Unlock } from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button, Chip } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export function LockScreenOverlay() {
  const { t } = useI18n();
  const lockStatus = useAppStore((s) => s.lockStatus);
  const vaultName = useAppStore((s) => s.vaultName);
  const unlockVault = useAppStore((s) => s.unlockVault);

  const [passphrase, setPassphrase] = useState('');
  const [showPassphrase, setShowPassphrase] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [remainingMs, setRemainingMs] = useState<number>(lockStatus.retryAfterMs ?? 0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (lockStatus.locked) {
      setPassphrase('');
      setError(null);
      setShowPassphrase(false);
      setRemainingMs(lockStatus.retryAfterMs ?? 0);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [lockStatus.locked]);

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

  if (!lockStatus.locked) {
    return null;
  }

  const cooldownSecs = Math.ceil(remainingMs / 1000);
  const inCooldown = cooldownSecs > 0;
  const requiresSecret = lockStatus.pinConfigured;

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
    <div
      className="lock-overlay"
      role="dialog"
      aria-modal="true"
      aria-label={t('lockTitle')}
      data-testid="lock-screen-overlay"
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
            {requiresSecret ? t('lockSubtitle', { vault: vaultName }) : t('lockNoPinSubtitle')}
          </p>
        </div>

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
            variant="primary"
            className="lock-form__submit"
            loading={submitting}
            disabled={inCooldown}
            icon={<Unlock size={15} />}
          >
            {t('lockUnlockButton')}
          </Button>
        </form>

        {lockStatus.hint ? (
          <p className="lock-card__hint voice-meta" data-testid="lock-custom-hint">
            {t('lockHintPrefix', { hint: lockStatus.hint })}
          </p>
        ) : (
          <p className="lock-card__hint voice-meta" data-testid="lock-demo-hint">
            {t('lockDemoHint')}
          </p>
        )}
      </div>
    </div>
  );
}
