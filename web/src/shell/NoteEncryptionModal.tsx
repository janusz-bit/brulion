import { AlertCircle, Lock, ShieldAlert, Unlock, X } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Button, Modal, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export type NoteEncryptionModalMode = 'encrypt-note' | 'encrypt-inline' | 'decrypt-note';

export interface NoteEncryptionModalProps {
  open: boolean;
  mode: NoteEncryptionModalMode;
  pageId: string;
  pageTitle: string;
  isEncryptedNote: boolean;
  initialInlineText?: string;
  onClose: () => void;
}

export function NoteEncryptionModal({
  open,
  mode,
  pageId,
  pageTitle,
  isEncryptedNote,
  initialInlineText = '',
  onClose,
}: NoteEncryptionModalProps) {
  const { t } = useI18n();
  const encryptNote = useAppStore((s) => s.encryptNote);
  const decryptNotePermanently = useAppStore((s) => s.decryptNotePermanently);
  const encryptInlinePassage = useAppStore((s) => s.encryptInlinePassage);

  const [activeMode, setActiveMode] = useState<NoteEncryptionModalMode>(mode);
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [hint, setHint] = useState('');
  const [inlineText, setInlineText] = useState('');
  const [inlineHidden, setInlineHidden] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  // (A closed dialog stays mounted: the passwords and the text do not stay in it.)
  useEffect(() => {
    setActiveMode(mode);
    setPassword('');
    setConfirmPassword('');
    setHint('');
    setInlineText(open ? initialInlineText : '');
    setInlineHidden(true);
    setError(null);
    setSubmitting(false);
  }, [open, mode, pageId, initialInlineText]);

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (submitting) return;
    setError(null);

    if (!password) {
      setError(t('encInlinePasswordRequired'));
      return;
    }

    if (activeMode !== 'decrypt-note' && password !== confirmPassword) {
      setError(t('appLockMismatchError'));
      return;
    }

    setSubmitting(true);
    try {
      if (activeMode === 'encrypt-note') {
        const res = await encryptNote(pageId, password, hint);
        if (!res.ok) {
          setError(res.error ?? t('encModalEncryptTitle'));
          return;
        }
        onClose();
      } else if (activeMode === 'decrypt-note') {
        const res = await decryptNotePermanently(pageId, password);
        if (!res.ok) {
          setError(res.error ?? t('encModalDecryptNoteTitle'));
          return;
        }
        onClose();
      } else {
        if (!inlineText.trim()) {
          setError(t('encInlineTextPlaceholder'));
          return;
        }
        const res = await encryptInlinePassage({
          pageId,
          text: inlineText,
          password,
          hint: hint.trim() || undefined,
          hidden: inlineHidden,
        });
        if (!res?.ok) {
          setError(t('encModalEncryptTitle'));
          return;
        }
        onClose();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const title =
    activeMode === 'decrypt-note' ? t('encModalDecryptNoteTitle') : t('encModalEncryptTitle');

  return (
    <Modal open={open} onClose={onClose} ariaLabel={title} className="b-modal--note-encryption">
      <div className="enc-modal" data-testid="note-encryption-modal">
        <div className="applock-modal__header">
          <div className="applock-modal__heading">
            {activeMode === 'decrypt-note' ? (
              <ShieldAlert size={18} aria-hidden="true" />
            ) : (
              <Lock size={18} aria-hidden="true" />
            )}
            <div>
              <h2 className="applock-modal__title">{title}</h2>
              <p className="applock-modal__subtitle voice-meta">{pageTitle}</p>
            </div>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={onClose}
          />
        </div>

        {activeMode !== 'decrypt-note' && !isEncryptedNote ? (
          <SegmentedControl
            ariaLabel={title}
            value={activeMode}
            onChange={(next) => {
              setActiveMode(next);
              setError(null);
            }}
            options={[
              { value: 'encrypt-note', label: t('encModalEncryptNoteTab') },
              { value: 'encrypt-inline', label: t('encModalEncryptInlineTab') },
            ]}
          />
        ) : null}

        <p className="enc-modal__desc voice-meta">
          {activeMode === 'decrypt-note'
            ? t('encModalDecryptNoteDesc')
            : activeMode === 'encrypt-note'
              ? t('encModalEncryptNoteDesc')
              : t('encInlineHiddenLabel')}
        </p>

        {/* autoComplete="off": the WebView keeps no history of what is typed here (secrets). */}
        <form
          className="applock-form"
          autoComplete="off"
          onSubmit={(e) => void handleSubmit(e)}
        >
          {activeMode === 'encrypt-inline' ? (
            <label className="applock-field">
              <span className="applock-field__label">{t('encInlineTextLabel')}</span>
              <textarea
                className="b-field enc-modal__textarea"
                rows={3}
                placeholder={t('encInlineTextPlaceholder')}
                autoComplete="off"
                data-testid="enc-inline-text-input"
                value={inlineText}
                onChange={(e) => setInlineText(e.target.value)}
              />
            </label>
          ) : null}

          <label className="applock-field">
            <span className="applock-field__label">{t('encPasswordLabel')}</span>
            <input
              type="password"
              className="b-field"
              autoComplete={activeMode === 'decrypt-note' ? 'current-password' : 'new-password'}
              placeholder={t('encPasswordPlaceholder')}
              data-testid="enc-modal-password-input"
              value={password}
              onChange={(e) => {
                setPassword(e.target.value);
                if (error) setError(null);
              }}
            />
          </label>

          {activeMode !== 'decrypt-note' ? (
            <>
              <label className="applock-field">
                <span className="applock-field__label">{t('encPasswordConfirmLabel')}</span>
                <input
                  type="password"
                  className="b-field"
                  autoComplete="new-password"
                  data-testid="enc-modal-confirm-input"
                  value={confirmPassword}
                  onChange={(e) => {
                    setConfirmPassword(e.target.value);
                    if (error) setError(null);
                  }}
                />
              </label>

              <label className="applock-field">
                <span className="applock-field__label">{t('appLockHintLabel')}</span>
                <input
                  type="text"
                  className="b-field"
                  placeholder={t('appLockHintPlaceholder')}
                  autoComplete="off"
                  data-testid="enc-modal-hint-input"
                  value={hint}
                  onChange={(e) => setHint(e.target.value)}
                />
              </label>
            </>
          ) : null}

          {activeMode === 'encrypt-inline' ? (
            <label className="applock-checkbox">
              <input
                type="checkbox"
                checked={inlineHidden}
                data-testid="enc-inline-hidden-toggle"
                onChange={(e) => setInlineHidden(e.target.checked)}
              />
              <span>{t('encInlineHiddenLabel')}</span>
            </label>
          ) : null}

          {error ? (
            <div className="lock-form__error" role="alert" data-testid="enc-modal-error">
              <AlertCircle size={14} aria-hidden="true" />
              <span>{error}</span>
            </div>
          ) : null}

          <div className="applock-form__actions">
            <Button
              type="submit"
              variant={activeMode === 'decrypt-note' ? 'danger' : 'primary'}
              loading={submitting}
              icon={activeMode === 'decrypt-note' ? <Unlock size={14} /> : <Lock size={14} />}
              data-testid="enc-modal-submit-btn"
            >
              {activeMode === 'decrypt-note'
                ? t('encDecryptPermanentlyButton')
                : activeMode === 'encrypt-inline'
                  ? t('encInlineEncryptButton')
                  : t('encEncryptButton')}
            </Button>
            <Button type="button" variant="ghost" onClick={onClose}>
              {t('close')}
            </Button>
          </div>
        </form>
      </div>
    </Modal>
  );
}
