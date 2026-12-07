import { Check, FolderOpen, FolderPlus, X } from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button, Chip, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

function slugifyVaultName(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replaceAll('ł', 'l')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '');
}

export function VaultSwitcherModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.vaultSwitcherOpen);
  const setOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const recentVaults = useAppStore((s) => s.recentVaults);
  const openVault = useAppStore((s) => s.openVault);
  const createVault = useAppStore((s) => s.createVault);
  const pushToast = useAppStore((s) => s.pushToast);

  const [newName, setNewName] = useState('');
  const [newPath, setNewPath] = useState('');
  const [pathManuallyEdited, setPathManuallyEdited] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const nameInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setNewName('');
    setNewPath('');
    setPathManuallyEdited(false);
    setSubmitting(false);
    const rafId = requestAnimationFrame(() => nameInputRef.current?.focus());
    return () => cancelAnimationFrame(rafId);
  }, [open]);

  const handleNameChange = (value: string) => {
    setNewName(value);
    if (!pathManuallyEdited) {
      const slug = slugifyVaultName(value);
      setNewPath(slug ? `~/Brulion/${slug}` : '');
    }
  };

  const handleSwitchVault = async (path: string, name: string) => {
    if (submitting) return;
    setSubmitting(true);
    try {
      await openVault(path);
      pushToast({
        id: `vault-open-${Date.now()}`,
        message: t('vaultSwitcherSwitchedToast', { name }),
        tone: 'success',
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleCreateVault = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const cleanName = newName.trim();
    if (!cleanName || submitting) return;
    const slug = slugifyVaultName(cleanName) || 'notebook';
    const cleanPath = newPath.trim() || `~/Brulion/${slug}`;

    setSubmitting(true);
    try {
      await createVault(cleanName, cleanPath);
      pushToast({
        id: `vault-create-${Date.now()}`,
        message: t('vaultSwitcherCreatedToast', { name: cleanName }),
        tone: 'success',
      });
      setNewName('');
      setNewPath('');
      setPathManuallyEdited(false);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('vaultSwitcherTitle')}
      className="b-modal--vault"
    >
      <div className="vault-modal" data-testid="vault-switcher-modal">
        <header className="modal-header">
          <div className="modal-header__title-group">
            <FolderOpen size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">{t('vaultSwitcherTitle')}</h2>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            onClick={() => setOpen(false)}
          />
        </header>

        <div className="vault-modal__body">
          <section className="vault-modal__section">
            <h3 className="vault-modal__section-title">{t('vaultSwitcherRecentHeading')}</h3>
            <div className="vault-list" role="list">
              {recentVaults.map((vault) => {
                const isActive = vault.path === vaultPath;
                return (
                  <button
                    key={vault.path}
                    type="button"
                    role="listitem"
                    className={`vault-row ${isActive ? 'vault-row--active' : ''}`.trim()}
                    data-testid={`vault-row-${vault.path}`}
                    disabled={submitting}
                    onClick={() => void handleSwitchVault(vault.path, vault.name)}
                  >
                    <span className="shell-rail__avatar" aria-hidden="true" />
                    <span className="vault-row__main">
                      <span className="vault-row__name-line">
                        <span className="vault-row__name">{vault.name}</span>
                        {isActive ? (
                          <Chip kind="accent">{t('vaultSwitcherActive')}</Chip>
                        ) : null}
                      </span>
                      <span className="vault-row__path voice-meta">{vault.path}</span>
                    </span>
                    <span className="vault-row__meta">
                      {vault.syncLabel ? (
                        <Chip kind="neutral">{vault.syncLabel}</Chip>
                      ) : null}
                      <span className="vault-row__time voice-meta">{vault.lastOpened}</span>
                      {isActive ? (
                        <Check size={15} className="vault-row__check" aria-hidden="true" />
                      ) : null}
                    </span>
                  </button>
                );
              })}
            </div>
          </section>

          <div className="sheet-divider" />

          <section className="vault-modal__section">
            <h3 className="vault-modal__section-title">{t('vaultSwitcherCreateHeading')}</h3>
            <form
              className="vault-create-form"
              data-testid="vault-create-form"
              onSubmit={(e) => void handleCreateVault(e)}
            >
              <div className="vault-create-form__fields">
                <label className="vault-create-form__field">
                  <span className="vault-create-form__label">{t('vaultSwitcherNameLabel')}</span>
                  <input
                    ref={nameInputRef}
                    type="text"
                    className="b-field"
                    aria-label={t('vaultSwitcherNameLabel')}
                    placeholder={t('vaultSwitcherNamePlaceholder')}
                    value={newName}
                    onChange={(e) => handleNameChange(e.target.value)}
                  />
                </label>
                <label className="vault-create-form__field">
                  <span className="vault-create-form__label">{t('vaultSwitcherPathLabel')}</span>
                  <input
                    type="text"
                    className="b-field voice-meta"
                    aria-label={t('vaultSwitcherPathLabel')}
                    placeholder={t('vaultSwitcherPathPlaceholder')}
                    value={newPath}
                    onChange={(e) => {
                      setPathManuallyEdited(true);
                      setNewPath(e.target.value);
                    }}
                  />
                </label>
              </div>

              <div className="vault-create-form__actions">
                <Button
                  type="submit"
                  variant="primary"
                  loading={submitting}
                  disabled={!newName.trim() || submitting}
                  icon={<FolderPlus size={15} />}
                >
                  {t('vaultSwitcherCreateButton')}
                </Button>
              </div>
            </form>
          </section>
        </div>
      </div>
    </Modal>
  );
}
