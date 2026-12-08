import { Check, FolderOpen, FolderPlus, X } from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button, Chip, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  ANDROID_SHARED_VAULT_PATH,
  isDesktopTauri,
  normalizeRpcError,
  pickVaultDirectory,
} from '@/rpc';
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

function isAndroidAppPrivatePath(path: string): boolean {
  const normalized = path.trim().replaceAll('\\', '/');
  return normalized.startsWith('/data/user/') || normalized.startsWith('/data/data/');
}

export function deriveVaultParentDir(activeVaultPath: string, android = false): string {
  const fallback = android ? ANDROID_SHARED_VAULT_PATH : '~/Brulion';
  const normalized = activeVaultPath.trim().replaceAll('\\', '/').replace(/\/+$/, '');
  if (!normalized) {
    return fallback;
  }
  const lastSlash = normalized.lastIndexOf('/');
  if (lastSlash < 0) {
    return fallback;
  }
  if (lastSlash === 0) {
    return '/';
  }
  const parent = normalized.slice(0, lastSlash);
  if (!parent || parent === '~') {
    return fallback;
  }
  return parent;
}

export function buildSuggestedVaultPath(
  activeVaultPath: string,
  slug: string,
  android = false,
): string {
  if (!slug) {
    return '';
  }
  const base = deriveVaultParentDir(activeVaultPath, android);
  return base === '/' ? `/${slug}` : `${base}/${slug}`;
}

function basenameOfPath(path: string): string {
  const trimmed = path.trim().replace(/[\\/]+$/, '');
  const segments = trimmed.split(/[\\/]/).filter(Boolean);
  return segments[segments.length - 1] ?? path;
}

export function VaultSwitcherModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.vaultSwitcherOpen);
  const setOpen = useAppStore((s) => s.setVaultSwitcherOpen);
  const platform = useAppStore((s) => s.platform);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const recentVaults = useAppStore((s) => s.recentVaults);
  const openVault = useAppStore((s) => s.openVault);
  const createVault = useAppStore((s) => s.createVault);
  const pushToast = useAppStore((s) => s.pushToast);

  const desktopNative = isDesktopTauri(platform);
  const isAndroid = platform === 'android';
  const normalizedVaultPath = vaultPath.trim().replace(/\/+$/, '');
  const showAndroidSharedAction =
    isAndroid && normalizedVaultPath !== ANDROID_SHARED_VAULT_PATH;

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

  const basePathSource = vaultPath || recentVaults[0]?.path || '';

  const handleNameChange = (value: string) => {
    setNewName(value);
    if (!pathManuallyEdited) {
      const slug = slugifyVaultName(value);
      setNewPath(buildSuggestedVaultPath(basePathSource, slug, isAndroid));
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
    } catch (err) {
      pushToast({
        id: `vault-open-error-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleOpenFolder = async () => {
    if (submitting) return;
    const picked = await pickVaultDirectory({
      defaultPath: vaultPath || undefined,
      title: t('vaultSwitcherOpenFolder'),
    });
    if (!picked) return;
    await handleSwitchVault(picked, basenameOfPath(picked));
  };

  const handleBrowseCreatePath = async () => {
    if (submitting) return;
    const picked = await pickVaultDirectory({
      defaultPath: newPath.trim() || vaultPath || undefined,
      title: t('vaultSwitcherBrowse'),
    });
    if (!picked) return;
    setPathManuallyEdited(true);
    setNewPath(picked);
  };

  const handleOpenAndroidShared = async () => {
    if (submitting) return;
    setSubmitting(true);
    try {
      try {
        await openVault(ANDROID_SHARED_VAULT_PATH);
      } catch {
        await createVault('Brulion', ANDROID_SHARED_VAULT_PATH);
      }
      pushToast({
        id: `vault-open-${Date.now()}`,
        message: t('vaultSwitcherSwitchedToast', { name: 'Brulion' }),
        tone: 'success',
      });
    } catch (err) {
      pushToast({
        id: `vault-open-error-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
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
    const cleanPath = newPath.trim() || buildSuggestedVaultPath(basePathSource, slug, isAndroid);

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
    } catch (err) {
      pushToast({
        id: `vault-create-error-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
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
            <div className="vault-modal__section-header">
              <h3 className="vault-modal__section-title">{t('vaultSwitcherRecentHeading')}</h3>
              {desktopNative ? (
                <Button
                  variant="secondary"
                  size="sm"
                  data-testid="vault-open-folder-btn"
                  disabled={submitting}
                  icon={<FolderOpen size={14} />}
                  onClick={() => void handleOpenFolder()}
                >
                  {t('vaultSwitcherOpenFolder')}
                </Button>
              ) : null}
            </div>
            <div className="vault-list" role="list">
              {recentVaults.map((vault) => {
                const isActive = vault.path === vaultPath;
                const displayPath =
                  isAndroid && isAndroidAppPrivatePath(vault.path)
                    ? t('vaultSwitcherAppPrivatePath')
                    : vault.path;
                const localizedSyncLabel =
                  vault.syncLabel?.toLowerCase() === 'local'
                    ? t('vaultSwitcherLocalBadge')
                    : vault.syncLabel;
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
                      <span className="vault-row__path voice-meta" title={vault.path}>
                        {displayPath}
                      </span>
                    </span>
                    <span className="vault-row__meta">
                      {localizedSyncLabel ? (
                        <Chip kind="neutral">{localizedSyncLabel}</Chip>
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
            {showAndroidSharedAction ? (
              <div className="vault-android-shared" data-testid="vault-android-shared">
                <div className="vault-android-shared__info">
                  <span className="vault-android-shared__title">
                    {t('vaultSwitcherAndroidSharedTitle')}
                  </span>
                  <span className="vault-android-shared__desc voice-meta">
                    {ANDROID_SHARED_VAULT_PATH}
                  </span>
                  <span className="vault-android-shared__hint">
                    {t('vaultSwitcherAndroidSharedDesc')}
                  </span>
                </div>
                <Button
                  variant="secondary"
                  size="sm"
                  data-testid="vault-android-shared-btn"
                  disabled={submitting}
                  icon={<FolderOpen size={14} />}
                  onClick={() => void handleOpenAndroidShared()}
                >
                  {t('vaultSwitcherAndroidSharedBtn')}
                </Button>
              </div>
            ) : null}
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
                <div className="vault-create-form__field">
                  <label htmlFor="vault-create-path-input" className="vault-create-form__label">
                    {t('vaultSwitcherPathLabel')}
                  </label>
                  <div className="vault-create-form__path-row">
                    <input
                      id="vault-create-path-input"
                      type="text"
                      className="b-field voice-meta"
                      aria-label={t('vaultSwitcherPathLabel')}
                      placeholder={
                        isAndroid
                          ? t('vaultSwitcherAndroidPathPlaceholder')
                          : t('vaultSwitcherPathPlaceholder')
                      }
                      value={newPath}
                      onChange={(e) => {
                        setPathManuallyEdited(true);
                        setNewPath(e.target.value);
                      }}
                    />
                    {desktopNative ? (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-testid="vault-browse-path-btn"
                        disabled={submitting}
                        onClick={() => void handleBrowseCreatePath()}
                      >
                        {t('vaultSwitcherBrowse')}
                      </Button>
                    ) : null}
                  </div>
                </div>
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
