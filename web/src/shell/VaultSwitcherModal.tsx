import { ArrowLeft, BookOpen, Check, FolderOpen, FolderPlus, Trash2, X } from 'lucide-react';
import { useEffect, useRef, useState, type FormEvent } from 'react';
import { Button, Chip, Kbd, Modal } from '@/components';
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

/** Where the browser build (WebAssembly, in-memory file system) keeps its notebooks. */
export const WEB_VAULT_BASE_PATH = '/brulion-notebooks';

export function deriveVaultParentDir(activeVaultPath: string, android = false, web = false): string {
  const fallback = android ? ANDROID_SHARED_VAULT_PATH : web ? WEB_VAULT_BASE_PATH : '~/Brulion';
  const normalized = activeVaultPath.trim().replaceAll('\\', '/').replace(/\/+$/, '');
  if (!normalized) {
    return fallback;
  }
  const lastSlash = normalized.lastIndexOf('/');
  if (lastSlash < 0) {
    return fallback;
  }
  if (lastSlash === 0) {
    return '/brulion-notebooks';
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
  web = false,
): string {
  if (!slug) {
    return '';
  }
  const base = deriveVaultParentDir(activeVaultPath, android, web);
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
  const isDocsVault = useAppStore((s) => s.isDocsVault);
  const openVault = useAppStore((s) => s.openVault);
  const createVault = useAppStore((s) => s.createVault);
  const deleteVault = useAppStore((s) => s.deleteVault);
  const openDocsVault = useAppStore((s) => s.openDocsVault);
  const toggleDocsVault = useAppStore((s) => s.toggleDocsVault);
  const setStartScreenOpen = useAppStore((s) => s.setStartScreenOpen);
  const pushToast = useAppStore((s) => s.pushToast);

  const desktopNative = isDesktopTauri(platform);
  const isAndroid = platform === 'android';
  const isWeb = platform === 'web';
  const normalizedVaultPath = vaultPath.trim().replace(/\/+$/, '');
  const showAndroidSharedAction =
    isAndroid && (isDocsVault || normalizedVaultPath !== ANDROID_SHARED_VAULT_PATH);

  const [newName, setNewName] = useState('');
  const [newPath, setNewPath] = useState('');
  const [pathManuallyEdited, setPathManuallyEdited] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [confirmDeletePath, setConfirmDeletePath] = useState<string | null>(null);
  const nameInputRef = useRef<HTMLInputElement>(null);
  const cancelDeleteBtnRef = useRef<HTMLButtonElement>(null);
  const prevConfirmDeleteRef = useRef<string | null>(null);
  const prevOpenRef = useRef(open);

  useEffect(() => {
    const prev = prevConfirmDeleteRef.current;
    prevConfirmDeleteRef.current = confirmDeletePath;
    if (confirmDeletePath) {
      cancelDeleteBtnRef.current?.focus();
    } else if (prev && open) {
      const btn = document.querySelector<HTMLElement>(
        `[data-testid="vault-delete-btn-${CSS.escape(prev)}"]`,
      );
      btn?.focus();
    }
  }, [confirmDeletePath, open]);

  useEffect(() => {
    const wasOpen = prevOpenRef.current;
    prevOpenRef.current = open;
    if (!open) return;
    if (!wasOpen) {
      setNewName('');
      setNewPath('');
      setPathManuallyEdited(false);
      setSubmitting(false);
      setConfirmDeletePath(null);
    }
    const rafId = requestAnimationFrame(() => nameInputRef.current?.focus());
    return () => cancelAnimationFrame(rafId);
  }, [open]);

  const basePathSource = (!isDocsVault ? vaultPath : '') || recentVaults[0]?.path || '';

  const handleNameChange = (value: string) => {
    setNewName(value);
    if (!pathManuallyEdited) {
      const slug = slugifyVaultName(value);
      setNewPath(buildSuggestedVaultPath(basePathSource, slug, isAndroid, isWeb));
    }
  };

  const handleSwitchVault = async (path: string, name: string) => {
    if (submitting) return;
    setSubmitting(true);
    try {
      if (!(await openVault(path))) return;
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
        if (!(await openVault(ANDROID_SHARED_VAULT_PATH))) return;
      } catch {
        if (!(await createVault('Brulion', ANDROID_SHARED_VAULT_PATH))) return;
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

  const handleDeleteVault = async (path: string, name: string, deleteFiles: boolean) => {
    if (submitting) return;
    setSubmitting(true);
    try {
      if (!(await deleteVault(path, deleteFiles))) return;
      setConfirmDeletePath(null);
      pushToast({
        id: `vault-delete-${Date.now()}`,
        message: deleteFiles
          ? t('vaultSwitcherDeletedFilesToast', { name })
          : t('vaultSwitcherRemovedToast', { name }),
        tone: 'neutral',
      });
    } catch (err) {
      pushToast({
        id: `vault-delete-error-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleOpenDocs = async () => {
    if (submitting) return;
    setSubmitting(true);
    try {
      if (isDocsVault) {
        await toggleDocsVault();
      } else {
        await openDocsVault();
      }
    } finally {
      setSubmitting(false);
    }
  };

  const handleCreateVault = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const cleanName = newName.trim();
    if (!cleanName || submitting) return;
    const slug = slugifyVaultName(cleanName) || 'notebook';
    const cleanPath = newPath.trim() || buildSuggestedVaultPath(basePathSource, slug, isAndroid, isWeb);

    setSubmitting(true);
    try {
      if (!(await createVault(cleanName, cleanPath))) return;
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
              <div
                className="vault-switcher__actions"
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  alignItems: 'center',
                  gap: 'var(--brulion-space-2)',
                  maxWidth: '100%',
                }}
              >
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-testid="vault-open-start-screen-btn"
                  disabled={submitting}
                  onClick={() => {
                    setOpen(false);
                    setStartScreenOpen(true, 'switch');
                  }}
                >
                  {t('paletteStartScreenOpen')}
                </Button>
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
            </div>
            <div className="vault-list" role="list">
              {recentVaults.length === 0 ? (
                <div className="vault-list__empty" data-testid="vault-list-empty">
                  {t('vaultSwitcherEmpty')}
                </div>
              ) : (
                recentVaults.map((vault) => {
                  const isActive = !isDocsVault && vault.path === vaultPath;
                  const confirming = confirmDeletePath === vault.path;
                  const displayPath =
                    isAndroid && isAndroidAppPrivatePath(vault.path)
                      ? t('vaultSwitcherAppPrivatePath')
                      : vault.path;
                  const localizedSyncLabel =
                    vault.syncLabel?.toLowerCase() === 'local'
                      ? t('vaultSwitcherLocalBadge')
                      : vault.syncLabel;
                  return (
                    <div key={vault.path} role="listitem" className="vault-row-wrap">
                      <div className="vault-row-line">
                        <button
                          type="button"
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
                        <button
                          type="button"
                          className={`vault-row__delete-btn ${confirming ? 'vault-row__delete-btn--active' : ''}`.trim()}
                          data-testid={`vault-delete-btn-${vault.path}`}
                          aria-label={t('vaultSwitcherDeleteAria', { name: vault.name })}
                          title={t('vaultSwitcherDeleteAria', { name: vault.name })}
                          aria-expanded={confirming}
                          disabled={submitting}
                          onClick={() =>
                            setConfirmDeletePath((prev) =>
                              prev === vault.path ? null : vault.path,
                            )
                          }
                        >
                          <Trash2 size={15} aria-hidden="true" />
                        </button>
                      </div>
                      {confirming ? (
                        <div
                          role="presentation"
                          onKeyDown={(e) => {
                            if (e.key === 'Escape') {
                              e.preventDefault();
                              e.stopPropagation();
                              setConfirmDeletePath(null);
                            }
                          }}
                        >
                          <div
                            className="vault-delete-confirm"
                            data-testid="vault-delete-confirm"
                            role="group"
                            aria-label={t('vaultSwitcherDeleteConfirmTitle', { name: vault.name })}
                          >
                            <div className="vault-delete-confirm__title">
                              {t('vaultSwitcherDeleteConfirmTitle', { name: vault.name })}
                            </div>
                            <p className="vault-delete-confirm__desc">
                              {isWeb
                                ? t('vaultSwitcherDeleteWebConfirmDesc')
                                : t('vaultSwitcherDeleteConfirmDesc')}
                            </p>
                            <div className="vault-delete-confirm__actions">
                              {!isWeb ? (
                                <Button
                                  type="button"
                                  variant="secondary"
                                  size="sm"
                                  data-testid="vault-remove-from-list-btn"
                                  disabled={submitting}
                                  onClick={() => void handleDeleteVault(vault.path, vault.name, false)}
                                >
                                  {t('vaultSwitcherRemoveFromListBtn')}
                                </Button>
                              ) : null}
                              <Button
                                type="button"
                                variant="danger"
                                size="sm"
                                data-testid="vault-delete-files-btn"
                                loading={submitting}
                                disabled={submitting}
                                icon={<Trash2 size={14} />}
                                onClick={() => void handleDeleteVault(vault.path, vault.name, true)}
                              >
                                {isWeb
                                  ? t('vaultSwitcherDeleteWebBtn')
                                  : t('vaultSwitcherDeleteFilesBtn')}
                              </Button>
                              <Button
                                ref={cancelDeleteBtnRef}
                                type="button"
                                variant="ghost"
                                size="sm"
                                data-testid="vault-delete-cancel-btn"
                                disabled={submitting}
                                onClick={() => setConfirmDeletePath(null)}
                              >
                                {t('cancel')}
                              </Button>
                            </div>
                          </div>
                        </div>
                      ) : null}
                    </div>
                  );
                })
              )}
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

          <section className="vault-modal__section" data-testid="vault-docs-section">
            <h3 className="vault-modal__section-title">{t('vaultSwitcherDocsHeading')}</h3>
            <div className={`vault-docs-card ${isDocsVault ? 'vault-docs-card--active' : ''}`.trim()}>
              <span className="vault-docs-card__icon" aria-hidden="true">
                <BookOpen size={18} />
              </span>
              <div className="vault-docs-card__info">
                <span className="vault-docs-card__title-line">
                  <span className="vault-docs-card__title">{t('vaultSwitcherDocsTitle')}</span>
                  {isDocsVault ? <Chip kind="accent">{t('vaultSwitcherActive')}</Chip> : null}
                </span>
                <span className="vault-docs-card__desc">{t('vaultSwitcherDocsDesc')}</span>
              </div>
              <div className="vault-docs-card__actions">
                <Kbd className="vault-docs-card__kbd">Ctrl+Shift+B</Kbd>
                <Button
                  type="button"
                  variant={isDocsVault ? 'primary' : 'secondary'}
                  size="sm"
                  data-testid="vault-open-docs-btn"
                  disabled={submitting}
                  icon={isDocsVault ? <ArrowLeft size={14} /> : <BookOpen size={14} />}
                  onClick={() => void handleOpenDocs()}
                >
                  {isDocsVault ? t('vaultSwitcherDocsBackBtn') : t('vaultSwitcherDocsOpenBtn')}
                </Button>
              </div>
            </div>
          </section>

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
                          : isWeb
                            ? t('vaultSwitcherWebPathPlaceholder')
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
