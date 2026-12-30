import { FolderInput, FolderPlus, PencilLine, X } from 'lucide-react';
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { BrulionIcon, Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { TreeFolder } from '@/rpc';
import { useAppStore } from '@/store/appStore';

/** The id every backend resolves to the notebook's top level. */
const ROOT_FOLDER_ID = 'folder-pages';
const NEW_FOLDER_CHOICE = '__new-folder__';

interface FolderChoice {
  id: string;
  label: string;
}

/** The store reports a failed `folder.create` / `page.move` as a danger toast; show it inline too. */
function lastDangerToastMessage(): string | null {
  const toasts = useAppStore.getState().toasts;
  for (let i = toasts.length - 1; i >= 0; i -= 1) {
    const toast = toasts[i];
    if (toast && toast.tone === 'danger') return toast.message;
  }
  return null;
}

function systemFolderLabel(
  folder: TreeFolder | undefined,
  t: ReturnType<typeof useI18n>['t'],
): string | null {
  if (!folder) return null;
  if (folder.systemKind === 'journals') return t('folderJournals');
  if (folder.systemKind === 'templates') return t('folderTemplates');
  return folder.name;
}

export function FolderActionModal() {
  const { t } = useI18n();
  const folderModal = useAppStore((s) => s.folderModal);
  const setFolderModal = useAppStore((s) => s.setFolderModal);
  const tree = useAppStore((s) => s.tree);
  const activePage = useAppStore((s) => s.activePage);
  const createFolder = useAppStore((s) => s.createFolder);
  const renameFolder = useAppStore((s) => s.renameFolder);
  const moveFolder = useAppStore((s) => s.moveFolder);
  const movePage = useAppStore((s) => s.movePage);

  const [name, setName] = useState('');
  const [parentId, setParentId] = useState(ROOT_FOLDER_ID);
  const [targetId, setTargetId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const nameInputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);

  const mode = folderModal?.mode ?? null;
  const movePageId = folderModal?.mode === 'move-page' ? folderModal.pageId : null;
  const activeFolderId =
    folderModal?.mode === 'rename-folder' || folderModal?.mode === 'move-folder'
      ? folderModal.folderId
      : null;
  const activeFolderName =
    folderModal?.mode === 'rename-folder' || folderModal?.mode === 'move-folder'
      ? folderModal.folderName
      : '';
  const initialParentId =
    folderModal?.mode === 'create-folder' ? folderModal.parentFolderId : undefined;

  const isRootFolderId = (id: string | null | undefined): boolean =>
    !id || id === ROOT_FOLDER_ID || id === 'pages' || id === 'root';

  // Top level first, then every folder a page or folder can live in (journals and templates are
  // managed by their own features).
  const folderChoices = useMemo<FolderChoice[]>(() => {
    const folders = (tree?.folders ?? []).filter(
      (f) => f.systemKind !== 'journals' && f.systemKind !== 'templates',
    );
    const choices: FolderChoice[] = folders
      .filter((f) => !isRootFolderId(f.id))
      .map((f) => ({ id: f.id, label: f.name }));
    return [{ id: ROOT_FOLDER_ID, label: t('folderModalRoot') }, ...choices];
  }, [tree, t]);

  const movingFolderCurrentParent = useMemo(() => {
    if (mode !== 'move-folder' || !activeFolderId) return null;
    const norm = activeFolderName || activeFolderId;
    const slashIdx = norm.lastIndexOf('/');
    return slashIdx > 0 ? norm.slice(0, slashIdx) : ROOT_FOLDER_ID;
  }, [mode, activeFolderId, activeFolderName]);

  const moveFolderChoices = useMemo<FolderChoice[]>(() => {
    if (mode !== 'move-folder' || !activeFolderId) return folderChoices;
    const sourceNorm = (activeFolderName || activeFolderId).replace(/\\/g, '/').toLowerCase();
    const idNorm = activeFolderId.replace(/\\/g, '/').toLowerCase();
    return folderChoices.filter((choice) => {
      if (choice.id === ROOT_FOLDER_ID) return true;
      const cId = choice.id.replace(/\\/g, '/').toLowerCase();
      const cLabel = choice.label.replace(/\\/g, '/').toLowerCase();
      return (
        cId !== idNorm &&
        !cId.startsWith(`${idNorm}/`) &&
        cLabel !== sourceNorm &&
        !cLabel.startsWith(`${sourceNorm}/`)
      );
    });
  }, [mode, activeFolderId, activeFolderName, folderChoices]);

  const movingPage = useMemo(() => {
    if (!movePageId) return null;
    for (const folder of tree?.folders ?? []) {
      const found = folder.pages.find((p) => p.id === movePageId);
      if (found) {
        return {
          title: found.title,
          folderId: isRootFolderId(found.folderId) ? ROOT_FOLDER_ID : found.folderId,
        };
      }
    }
    if (activePage && activePage.id === movePageId) {
      return {
        title: activePage.title,
        folderId: isRootFolderId(activePage.folderId) ? ROOT_FOLDER_ID : activePage.folderId,
      };
    }
    return null;
  }, [movePageId, tree, activePage]);
  const currentFolderId =
    mode === 'move-folder' ? movingFolderCurrentParent : (movingPage?.folderId ?? null);

  useEffect(() => {
    if (!mode) return;
    if (mode === 'rename-folder') {
      const slashIdx = activeFolderName.lastIndexOf('/');
      setName(slashIdx >= 0 ? activeFolderName.slice(slashIdx + 1) : activeFolderName);
    } else {
      setName('');
    }
    setError(null);
    setBusy(false);
    setTargetId(null);
    setParentId(initialParentId ?? ROOT_FOLDER_ID);
    const rafId = requestAnimationFrame(() => {
      if (mode === 'create-folder' || mode === 'rename-folder') {
        nameInputRef.current?.focus();
        if (mode === 'rename-folder') {
          nameInputRef.current?.select();
        }
      } else {
        listRef.current
          ?.querySelector<HTMLElement>('[role="option"]:not([aria-disabled="true"])')
          ?.focus();
      }
    });
    return () => cancelAnimationFrame(rafId);
  }, [mode, movePageId, activeFolderId, activeFolderName, initialParentId]);

  // A parent passed by the caller that the list does not know (e.g. a system folder) still shows.
  const parentChoices = useMemo<FolderChoice[]>(() => {
    if (!initialParentId || folderChoices.some((c) => c.id === initialParentId)) {
      return folderChoices;
    }
    const known = tree?.folders.find((f) => f.id === initialParentId);
    return [...folderChoices, { id: initialParentId, label: systemFolderLabel(known, t) ?? initialParentId }];
  }, [folderChoices, initialParentId, tree, t]);

  if (!folderModal) return null;

  const close = () => {
    if (busy) return;
    setFolderModal(null);
  };

  const submitCreate = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const trimmed = name.trim();
    if (!trimmed) {
      setError(t('folderModalNameRequired'));
      nameInputRef.current?.focus();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const created = await createFolder(
        trimmed,
        parentId === ROOT_FOLDER_ID ? undefined : parentId,
      );
      if (created) {
        setFolderModal(null);
      } else {
        setError(lastDangerToastMessage() ?? t('folderModalCreateFailed'));
        nameInputRef.current?.focus();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : t('folderModalCreateFailed'));
      nameInputRef.current?.focus();
    } finally {
      setBusy(false);
    }
  };

  const submitRename = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || !activeFolderId) return;
    const trimmed = name.trim();
    if (!trimmed) {
      setError(t('folderModalNameRequired'));
      nameInputRef.current?.focus();
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const renamed = await renameFolder(activeFolderId, trimmed);
      if (renamed) {
        setFolderModal(null);
      } else {
        setError(lastDangerToastMessage() ?? t('folderModalRenameFailed'));
        nameInputRef.current?.focus();
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : t('folderModalRenameFailed'));
      nameInputRef.current?.focus();
    } finally {
      setBusy(false);
    }
  };

  const creatingNew = targetId === NEW_FOLDER_CHOICE;
  const canMove =
    targetId !== null &&
    targetId !== currentFolderId &&
    (!creatingNew || name.trim().length > 0);

  const runMove = async (chosenId: string | null) => {
    const isMovingFolder = mode === 'move-folder';
    const subjectId = isMovingFolder ? activeFolderId : movePageId;
    if (busy || !subjectId || !chosenId) return;
    const makeNew = chosenId === NEW_FOLDER_CHOICE;
    if (makeNew && !name.trim()) {
      setError(t('folderModalNameRequired'));
      nameInputRef.current?.focus();
      return;
    }
    if (chosenId === currentFolderId) return;
    setBusy(true);
    setError(null);
    try {
      let destination = chosenId;
      if (makeNew) {
        const created = await createFolder(name.trim());
        if (!created) {
          setError(lastDangerToastMessage() ?? t('folderModalCreateFailed'));
          nameInputRef.current?.focus();
          return;
        }
        destination = created.folderId;
      }
      const moved = isMovingFolder
        ? await moveFolder(subjectId, destination)
        : await movePage(subjectId, destination);
      if (moved) {
        setFolderModal(null);
      } else {
        setError(
          lastDangerToastMessage() ??
            (isMovingFolder ? t('folderModalMoveFailed') : t('moveModalFailed')),
        );
      }
    } catch (err) {
      setError(
        err instanceof Error
          ? err.message
          : isMovingFolder
            ? t('folderModalMoveFailed')
            : t('moveModalFailed'),
      );
    } finally {
      setBusy(false);
    }
  };

  const submitMove = (event: FormEvent) => {
    event.preventDefault();
    void runMove(targetId);
  };

  const moveListKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Enter') {
      // Enter on a folder picks it and moves at once; on "New folder" it goes to the name field.
      const choiceId = (event.target as HTMLElement).closest<HTMLElement>('[data-choice]')?.dataset
        .choice;
      if (!choiceId || choiceId === currentFolderId) return;
      event.preventDefault();
      setTargetId(choiceId);
      setError(null);
      if (choiceId === NEW_FOLDER_CHOICE) {
        requestAnimationFrame(() => nameInputRef.current?.focus());
      } else {
        void runMove(choiceId);
      }
      return;
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    const options = Array.from(
      listRef.current?.querySelectorAll<HTMLElement>(
        '[role="option"]:not([aria-disabled="true"])',
      ) ?? [],
    );
    if (options.length === 0) return;
    event.preventDefault();
    const index = options.indexOf(document.activeElement as HTMLElement);
    const delta = event.key === 'ArrowDown' ? 1 : -1;
    const next = options[(index + delta + options.length) % options.length];
    next?.focus();
  };

  if (folderModal.mode === 'create-folder') {
    return (
      <Modal open onClose={close} ariaLabel={t('folderModalCreateTitle')} className="b-modal--folder">
        <form
          className="folder-modal"
          data-testid="folder-create-modal"
          onSubmit={(event) => void submitCreate(event)}
          noValidate
        >
          <header className="modal-header">
            <div className="modal-header__title-group">
              <FolderPlus size={18} className="modal-header__icon" aria-hidden="true" />
              <h2 className="modal-header__title">{t('folderModalCreateTitle')}</h2>
            </div>
            <Button variant="icon" aria-label={t('close')} icon={<X size={16} />} onClick={close} />
          </header>

          <div className="folder-modal__body">
            <label className="folder-modal__field">
              <span className="folder-modal__label">{t('folderModalNameLabel')}</span>
              <input
                ref={nameInputRef}
                type="text"
                className="folder-modal__input"
                data-testid="folder-name-input"
                placeholder={t('folderModalNamePlaceholder')}
                value={name}
                autoComplete="off"
                spellCheck={false}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? 'folder-modal-error' : undefined}
                onChange={(e) => {
                  setName(e.target.value);
                  if (error) setError(null);
                }}
              />
            </label>

            <label className="folder-modal__field">
              <span className="folder-modal__label">{t('folderModalParentLabel')}</span>
              <select
                className="folder-modal__input folder-modal__select"
                data-testid="folder-parent-select"
                value={parentId}
                onChange={(e) => setParentId(e.target.value)}
              >
                {parentChoices.map((choice) => (
                  <option key={choice.id} value={choice.id}>
                    {choice.label}
                  </option>
                ))}
              </select>
            </label>

            {error ? (
              <div
                id="folder-modal-error"
                className="folder-modal__error"
                role="alert"
                data-testid="folder-modal-error"
              >
                {error}
              </div>
            ) : null}
          </div>

          <footer className="folder-modal__footer">
            <Button type="button" variant="ghost" onClick={close} data-testid="folder-modal-cancel">
              {t('cancel')}
            </Button>
            <Button
              type="submit"
              variant="primary"
              loading={busy}
              data-testid="folder-modal-submit"
            >
              {t('create')}
            </Button>
          </footer>
        </form>
      </Modal>
    );
  }

  if (folderModal.mode === 'rename-folder') {
    return (
      <Modal open onClose={close} ariaLabel={t('folderModalRenameTitle')} className="b-modal--folder">
        <form
          className="folder-modal"
          data-testid="folder-rename-modal"
          onSubmit={(event) => void submitRename(event)}
          noValidate
        >
          <header className="modal-header">
            <div className="modal-header__title-group">
              <PencilLine size={18} className="modal-header__icon" aria-hidden="true" />
              <h2 className="modal-header__title">{t('folderModalRenameTitle')}</h2>
            </div>
            <Button variant="icon" aria-label={t('close')} icon={<X size={16} />} onClick={close} />
          </header>

          <div className="folder-modal__body">
            <label className="folder-modal__field">
              <span className="folder-modal__label">{t('folderModalNameLabel')}</span>
              <input
                ref={nameInputRef}
                type="text"
                className="folder-modal__input"
                data-testid="folder-rename-input"
                placeholder={t('folderModalNamePlaceholder')}
                value={name}
                autoComplete="off"
                spellCheck={false}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? 'folder-modal-error' : undefined}
                onChange={(e) => {
                  setName(e.target.value);
                  if (error) setError(null);
                }}
              />
            </label>

            {error ? (
              <div
                id="folder-modal-error"
                className="folder-modal__error"
                role="alert"
                data-testid="folder-modal-error"
              >
                {error}
              </div>
            ) : null}
          </div>

          <footer className="folder-modal__footer">
            <Button type="button" variant="ghost" onClick={close} data-testid="folder-modal-cancel">
              {t('cancel')}
            </Button>
            <Button
              type="submit"
              variant="primary"
              loading={busy}
              data-testid="folder-modal-submit"
            >
              {t('folderModalRenameBtn')}
            </Button>
          </footer>
        </form>
      </Modal>
    );
  }

  const isMovingFolder = folderModal.mode === 'move-folder';
  const subjectTitle = isMovingFolder
    ? folderModal.folderName || folderModal.folderId
    : (movingPage?.title ?? folderModal.pageId);
  const visibleMoveChoices = isMovingFolder ? moveFolderChoices : folderChoices;

  return (
    <Modal
      open
      onClose={close}
      ariaLabel={isMovingFolder ? t('folderModalMoveTitle') : t('moveModalTitle')}
      className="b-modal--folder"
    >
      <form
        className="folder-modal"
        data-testid={isMovingFolder ? 'folder-move-modal' : 'page-move-modal'}
        onSubmit={submitMove}
        noValidate
      >
        <header className="modal-header">
          <div className="modal-header__title-group">
            <FolderInput size={18} className="modal-header__icon" aria-hidden="true" />
            <h2 className="modal-header__title">
              {isMovingFolder ? t('folderModalMoveTitle') : t('moveModalTitle')}
            </h2>
          </div>
          <Button variant="icon" aria-label={t('close')} icon={<X size={16} />} onClick={close} />
        </header>

        <div className="folder-modal__body">
          <div className="folder-modal__page" data-testid="page-move-subject">
            <BrulionIcon
              name={isMovingFolder ? 'folder' : 'file-text'}
              size={15}
              strokeWidth={1.85}
              style={{ flexShrink: 0 }}
            />
            <span className="folder-modal__page-title">{subjectTitle}</span>
          </div>

          <div className="folder-modal__label" id="page-move-list-label">
            {t('moveModalTargetLabel')}
          </div>
          <div
            tabIndex={-1}
            ref={listRef}
            className="folder-modal__list"
            role="listbox"
            aria-labelledby="page-move-list-label"
            data-testid="page-move-folder-list"
            onKeyDown={moveListKeyDown}
          >
            {visibleMoveChoices.map((choice) => {
              const isCurrent = choice.id === currentFolderId;
              const selected = targetId === choice.id;
              return (
                <button
                  key={choice.id}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  aria-disabled={isCurrent || undefined}
                  data-choice={choice.id}
                  data-testid={`page-move-target-${choice.id}`}
                  className={`folder-modal__option ${selected ? 'folder-modal__option--selected' : ''}`.trim()}
                  onClick={() => {
                    if (isCurrent) return;
                    setTargetId(choice.id);
                    setError(null);
                  }}
                >
                  <BrulionIcon
                    name={selected ? 'folder-open' : 'folder'}
                    size={15}
                    strokeWidth={1.85}
                    style={{ flexShrink: 0 }}
                  />
                  <span className="folder-modal__option-label">{choice.label}</span>
                  {isCurrent ? (
                    <span className="folder-modal__option-note">{t('moveModalCurrent')}</span>
                  ) : null}
                </button>
              );
            })}
            <button
              type="button"
              role="option"
              aria-selected={creatingNew}
              data-choice={NEW_FOLDER_CHOICE}
              data-testid="page-move-new-folder"
              className={`folder-modal__option ${creatingNew ? 'folder-modal__option--selected' : ''}`.trim()}
              onClick={() => {
                setTargetId(NEW_FOLDER_CHOICE);
                setError(null);
                requestAnimationFrame(() => nameInputRef.current?.focus());
              }}
            >
              <FolderPlus size={15} style={{ flexShrink: 0 }} aria-hidden="true" />
              <span className="folder-modal__option-label">{t('moveModalNewFolder')}</span>
            </button>
          </div>

          {creatingNew ? (
            <label className="folder-modal__field">
              <span className="folder-modal__label">{t('folderModalNameLabel')}</span>
              <input
                ref={nameInputRef}
                type="text"
                className="folder-modal__input"
                data-testid="folder-name-input"
                placeholder={t('folderModalNamePlaceholder')}
                value={name}
                autoComplete="off"
                spellCheck={false}
                aria-invalid={error ? true : undefined}
                onChange={(e) => {
                  setName(e.target.value);
                  if (error) setError(null);
                }}
              />
            </label>
          ) : null}

          {error ? (
            <div className="folder-modal__error" role="alert" data-testid="folder-modal-error">
              {error}
            </div>
          ) : null}
        </div>

        <footer className="folder-modal__footer">
          <Button type="button" variant="ghost" onClick={close} data-testid="folder-modal-cancel">
            {t('cancel')}
          </Button>
          <Button
            type="submit"
            variant="primary"
            loading={busy}
            disabled={!canMove}
            data-testid="folder-modal-submit"
          >
            {t('moveModalMoveBtn')}
          </Button>
        </footer>
      </form>
    </Modal>
  );
}
