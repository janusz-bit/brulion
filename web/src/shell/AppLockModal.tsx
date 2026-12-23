import { AlertCircle, CheckCircle2, KeyRound, Lock, Shield, ShieldOff, X } from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Badge, Button, Chip, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

const IDLE_TIMEOUT_OPTIONS = [0, 1, 5, 15, 30] as const;

export function AppLockModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.appLockModalOpen);
  const setOpen = useAppStore((s) => s.setAppLockModalOpen);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const configureAppLock = useAppStore((s) => s.configureAppLock);
  const lockVault = useAppStore((s) => s.lockVault);
  const lockEncryptedNote = useAppStore((s) => s.lockEncryptedNote);
  const loadLockStatus = useAppStore((s) => s.loadLockStatus);
  const pushToast = useAppStore((s) => s.pushToast);

  const [currentSecret, setCurrentSecret] = useState('');
  const [newSecret, setNewSecret] = useState('');
  const [confirmSecret, setConfirmSecret] = useState('');
  const [hint, setHint] = useState(lockStatus.hint ?? '');
  const [idleMinutes, setIdleMinutes] = useState<number>(
    lockStatus.idleTimeoutMinutes ?? lockStatus.autoLockMinutes ?? 0,
  );
  const [lockOnBackground, setLockOnBackground] = useState<boolean>(
    Boolean(lockStatus.lockOnBackground),
  );
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const prevOpenRef = useRef(open);
  const dirtyRef = useRef(false);

  useEffect(() => {
    const wasOpen = prevOpenRef.current;
    prevOpenRef.current = open;
    if (!open) return;
    void loadLockStatus().catch(() => {});
    if (!wasOpen) {
      dirtyRef.current = false;
      setCurrentSecret('');
      setNewSecret('');
      setConfirmSecret('');
      setError(null);
    }
  }, [open, loadLockStatus]);

  useEffect(() => {
    if (!open || dirtyRef.current) return;
    setHint(lockStatus.hint ?? '');
    setIdleMinutes(lockStatus.idleTimeoutMinutes ?? lockStatus.autoLockMinutes ?? 0);
    setLockOnBackground(Boolean(lockStatus.lockOnBackground));
  }, [open, lockStatus.hint, lockStatus.idleTimeoutMinutes, lockStatus.autoLockMinutes, lockStatus.lockOnBackground]);

  const handleSave = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (saving) return;
    setError(null);

    const wantsNewSecret = newSecret.length > 0 || confirmSecret.length > 0;
    if (wantsNewSecret) {
      if (newSecret.length < 4) {
        setError(t('appLockTooShortError'));
        return;
      }
      if (newSecret !== confirmSecret) {
        setError(t('appLockMismatchError'));
        return;
      }
    }

    setSaving(true);
    try {
      const res = await configureAppLock({
        ...(lockStatus.pinConfigured && wantsNewSecret
          ? { currentPassphrase: currentSecret }
          : {}),
        ...(wantsNewSecret ? { newPassphrase: newSecret } : {}),
        idleTimeoutMinutes: idleMinutes,
        lockOnBackground,
        hint,
      });
      if (!res.ok) {
        setError(res.error ?? t('appLockTitle'));
        return;
      }
      dirtyRef.current = false;
      setCurrentSecret('');
      setNewSecret('');
      setConfirmSecret('');
      pushToast({
        id: `applock-saved-${Date.now()}`,
        message: t('appLockSavedToast'),
        tone: 'success',
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleRemovePin = async () => {
    if (saving) return;
    setError(null);
    setSaving(true);
    try {
      const res = await configureAppLock({
        currentPassphrase: currentSecret,
        removePin: true,
        idleTimeoutMinutes: 0,
        lockOnBackground: false,
      });
      if (!res.ok) {
        setError(res.error ?? t('appLockTitle'));
        return;
      }
      dirtyRef.current = false;
      setCurrentSecret('');
      setNewSecret('');
      setConfirmSecret('');
      setHint('');
      setIdleMinutes(0);
      setLockOnBackground(false);
      pushToast({
        id: `applock-removed-${Date.now()}`,
        message: t('appLockRemovedToast'),
        tone: 'neutral',
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleClearKeyring = async () => {
    try {
      await lockEncryptedNote();
      pushToast({
        id: `keyring-cleared-${Date.now()}`,
        message: t('appLockKeyringClearedToast'),
        tone: 'neutral',
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('appLockTitle')}
      className="b-modal--applock"
    >
      <div className="applock-modal" data-testid="applock-modal">
        <div className="applock-modal__header">
          <div className="applock-modal__heading">
            <Shield size={18} aria-hidden="true" />
            <div>
              <h2 className="applock-modal__title">{t('appLockTitle')}</h2>
              <p className="applock-modal__subtitle voice-meta">{t('appLockSubtitle')}</p>
            </div>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={() => setOpen(false)}
          />
        </div>

        <div className="applock-modal__status">
          <Chip
            kind={lockStatus.pinConfigured ? 'accent' : 'neutral'}
            icon={lockStatus.pinConfigured ? <CheckCircle2 size={13} /> : <Lock size={13} />}
          >
            {lockStatus.pinConfigured ? t('appLockStatusActive') : t('appLockStatusInactive')}
          </Chip>
          <Button
            variant="secondary"
            size="sm"
            icon={<Lock size={13} />}
            disabled={!lockStatus.pinConfigured || saving}
            data-testid="applock-lock-now-btn"
            onClick={() =>
              void lockVault().catch((err) => {
                setError(err instanceof Error ? err.message : String(err));
              })
            }
          >
            {t('appLockLockNowButton')}
          </Button>
        </div>

        {lockStatus.fileProblem ? (
          <div className="lock-form__error" role="alert" data-testid="applock-file-problem">
            <AlertCircle size={14} aria-hidden="true" />
            <span>{lockStatus.fileProblem}</span>
          </div>
        ) : null}

        <form className="applock-form" onSubmit={(e) => void handleSave(e)}>
          {lockStatus.pinConfigured ? (
            <label className="applock-field">
              <span className="applock-field__label">{t('appLockCurrentLabel')}</span>
              <input
                type="password"
                className="b-field"
                autoComplete="current-password"
                data-testid="applock-current-input"
                value={currentSecret}
                onChange={(e) => {
                  dirtyRef.current = true;
                  setCurrentSecret(e.target.value);
                  if (error) setError(null);
                }}
              />
            </label>
          ) : null}

          <div className="applock-form__grid">
            <label className="applock-field">
              <span className="applock-field__label">{t('appLockNewLabel')}</span>
              <input
                type="password"
                className="b-field"
                autoComplete="new-password"
                data-testid="applock-new-input"
                value={newSecret}
                onChange={(e) => {
                  dirtyRef.current = true;
                  setNewSecret(e.target.value);
                  if (error) setError(null);
                }}
              />
            </label>

            <label className="applock-field">
              <span className="applock-field__label">{t('appLockConfirmLabel')}</span>
              <input
                type="password"
                className="b-field"
                autoComplete="new-password"
                data-testid="applock-confirm-input"
                value={confirmSecret}
                onChange={(e) => {
                  dirtyRef.current = true;
                  setConfirmSecret(e.target.value);
                  if (error) setError(null);
                }}
              />
            </label>
          </div>

          <label className="applock-field">
            <span className="applock-field__label">{t('appLockHintLabel')}</span>
            <input
              type="text"
              className="b-field"
              placeholder={t('appLockHintPlaceholder')}
              data-testid="applock-hint-input"
              value={hint}
              onChange={(e) => {
                dirtyRef.current = true;
                setHint(e.target.value);
              }}
            />
          </label>

          <div className="applock-policy">
            <label className="applock-field">
              <span className="applock-field__label">{t('appLockIdleLabel')}</span>
              <select
                className="b-field"
                data-testid="applock-idle-select"
                value={String(idleMinutes)}
                onChange={(e) => {
                  dirtyRef.current = true;
                  setIdleMinutes(Number(e.target.value));
                }}
              >
                {IDLE_TIMEOUT_OPTIONS.map((mins) => (
                  <option key={mins} value={String(mins)}>
                    {mins === 0 ? t('appLockIdleNever') : t('appLockIdleMinutes', { minutes: mins })}
                  </option>
                ))}
              </select>
            </label>

            <label className="applock-checkbox">
              <input
                type="checkbox"
                data-testid="applock-bg-toggle"
                checked={lockOnBackground}
                onChange={(e) => {
                  dirtyRef.current = true;
                  setLockOnBackground(e.target.checked);
                }}
              />
              <span>{t('appLockBackgroundLabel')}</span>
            </label>
          </div>

          {error ? (
            <div className="lock-form__error" role="alert" data-testid="applock-error">
              <AlertCircle size={14} aria-hidden="true" />
              <span>{error}</span>
            </div>
          ) : null}

          <div className="applock-form__actions">
            {(() => {
              const wantsPinChange = newSecret.length > 0 || confirmSecret.length > 0;
              const missingRequiredPin = !lockStatus.pinConfigured
                ? newSecret.trim().length === 0 || confirmSecret.trim().length === 0
                : wantsPinChange &&
                  (currentSecret.trim().length === 0 ||
                    newSecret.trim().length === 0 ||
                    confirmSecret.trim().length === 0);
              return (
                <Button
                  type="submit"
                  variant="primary"
                  loading={saving}
                  disabled={saving || missingRequiredPin}
                  data-testid="applock-save-btn"
                >
                  {t('appLockSaveButton')}
                </Button>
              );
            })()}

            {lockStatus.pinConfigured ? (
              <Button
                type="button"
                variant="danger"
                disabled={saving}
                icon={<ShieldOff size={14} />}
                data-testid="applock-remove-btn"
                onClick={() => void handleRemovePin()}
              >
                {t('appLockRemoveButton')}
              </Button>
            ) : null}
          </div>
        </form>

        <div className="applock-keyring">
          <div className="applock-keyring__meta">
            <KeyRound size={15} aria-hidden="true" />
            <div>
              <div className="applock-keyring__title">{t('appLockKeyringSection')}</div>
              <div className="voice-meta" data-testid="applock-keyring-count">
                {t('appLockKeyringCount', { count: lockStatus.keyringCount })}
              </div>
            </div>
            <Badge kind={lockStatus.keyringCount > 0 ? 'accent' : 'neutral'}>
              {lockStatus.keyringCount}
            </Badge>
          </div>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={lockStatus.keyringCount === 0}
            data-testid="applock-clear-keyring-btn"
            onClick={() => void handleClearKeyring()}
          >
            {t('appLockClearKeyringButton')}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
