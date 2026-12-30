import {
  ArrowLeft,
  CircleAlert,
  CircleHelp,
  Copy,
  Plus,
  Power,
  ShieldQuestion,
  Trash2,
  X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, EmptyState, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { UserMacroEntry } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { InlineConfirm } from '@/views/SettingsM7Primitives';
import { ReadAgainButton } from './ReadAgainButton';
import { DiscardConfirm, useDiscardConfirm } from './useDiscardConfirm';

const TEMPLATE_VARS: Array<{ token: string; key: 'date' | 'time' | 'title' | 'arg1' | 'args' | 'selection' }> = [
  { token: '{{date}}', key: 'date' },
  { token: '{{time}}', key: 'time' },
  { token: '{{title}}', key: 'title' },
  { token: '{{arg1}}', key: 'arg1' },
  { token: '{{args}}', key: 'args' },
  { token: '{{selection}}', key: 'selection' },
];

const DIACRITIC_MAP: Record<string, string> = {
  ą: 'a',
  ć: 'c',
  ę: 'e',
  ł: 'l',
  ń: 'n',
  ó: 'o',
  ś: 's',
  ź: 'z',
  ż: 'z',
  ä: 'a',
  ö: 'o',
  ü: 'u',
  ß: 'ss',
};

function slugifyTrigger(name: string): string {
  const transliterated = name
    .trim()
    .toLowerCase()
    .replace(/[ąćęłńóśźżäöüß]/g, (ch) => DIACRITIC_MAP[ch] ?? ch)
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');
  return transliterated
    .replace(/[^a-z0-9_-]+/g, '-')
    .replace(/^-+|-+$/g, '');
}

function renderSamplePreview(template: string, pageTitle: string): string {
  const now = new Date();
  const dateStr = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
  const timeStr = `${String(now.getHours()).padStart(2, '0')}:${String(now.getMinutes()).padStart(2, '0')}`;
  return template
    .replaceAll('{{date}}', dateStr)
    .replaceAll('{{time}}', timeStr)
    .replaceAll('{{title}}', pageTitle || 'Project Notes')
    .replaceAll('{{arg1}}', 'Weekly sync')
    .replaceAll('{{args}}', 'Weekly sync')
    .replaceAll('{{selection}}', 'selected text');
}

export function ShellMacroDialog({
  onInsertIntoNote,
}: {
  onInsertIntoNote?: (macroText: string) => void;
}) {
  const { t } = useI18n();
  const dialog = useAppStore((s) => s.macroDialog);
  const closeMacroDialog = useAppStore((s) => s.closeMacroDialog);
  const userMacros = useAppStore((s) => s.userMacros);
  const macrosFileProblem = useAppStore((s) => s.macrosFileProblem);
  const loadUserMacros = useAppStore((s) => s.loadUserMacros);
  const saveUserMacro = useAppStore((s) => s.saveUserMacro);
  const deleteUserMacro = useAppStore((s) => s.deleteUserMacro);
  const activePage = useAppStore((s) => s.activePage);
  const navigate = useAppStore((s) => s.navigate);
  const toggleExtension = useAppStore((s) => s.toggleExtension);
  const openExtensionApproval = useAppStore((s) => s.openExtensionApproval);
  const pushToast = useAppStore((s) => s.pushToast);

  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState<UserMacroEntry | null>(null);
  const [creatingNew, setCreatingNew] = useState(false);
  const [mobilePane, setMobilePane] = useState<'list' | 'editor'>('list');
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [body, setBody] = useState('');
  const [saving, setSaving] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const templateRef = useRef<HTMLTextAreaElement | null>(null);
  const cancelActionRef = useRef<HTMLButtonElement | null>(null);
  const titleRef = useRef<HTMLHeadingElement | null>(null);

  const isManage = dialog?.mode === 'manage';
  const isExt = dialog?.mode === 'extension';

  // Initialize dialog form only when a new manage dialog opens (never reset an active draft when userMacros updates).
  useEffect(() => {
    if (!dialog || dialog.mode !== 'manage') return;
    setQuery(dialog.initialQuery ?? '');
    setConfirmDelete(false);
    const current = useAppStore.getState().userMacros;
    const initial =
      (dialog.initialMacroId
        ? current.find((m) => m.id === dialog.initialMacroId || m.trigger === dialog.initialMacroId)
        : null) ?? current[0] ?? null;
    if (initial) {
      setSelected(initial);
      setCreatingNew(false);
      setName(initial.name);
      setDescription(initial.description);
      setBody(initial.body);
      setMobilePane(dialog.initialMacroId ? 'editor' : 'list');
    } else {
      setSelected(null);
      setCreatingNew(false);
      setName('');
      setDescription('');
      setBody('');
      setMobilePane('list');
    }
  }, [dialog]);

  useEffect(() => {
    if (isExt && dialog.reason === 'approve') {
      window.setTimeout(() => cancelActionRef.current?.focus(), 20);
    }
  }, [isExt, dialog]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return userMacros;
    return userMacros.filter(
      (m) =>
        m.name.toLowerCase().includes(q) ||
        m.trigger.toLowerCase().includes(q) ||
        m.description.toLowerCase().includes(q),
    );
  }, [query, userMacros]);

  const customMacros = useMemo(() => filtered.filter((m) => !m.builtIn), [filtered]);
  const builtInMacros = useMemo(() => filtered.filter((m) => m.builtIn), [filtered]);

  // The one that is open stays as it was last read, with what was typed into it, when a list read
  // meanwhile does not have it: of a damaged file only the built-in macros are listed.
  const selectedMacro: UserMacroEntry | null = useMemo(
    () => (creatingNew ? null : (userMacros.find((m) => m.id === selected?.id) ?? selected)),
    [creatingNew, selected, userMacros],
  );

  // A built-in macro cannot be edited, so its fields are the macro itself: they follow the list
  // when its text changes (the engine names the built-ins in the interface language, and the list
  // is loaded again after a change of the language).
  useEffect(() => {
    if (!selectedMacro?.builtIn) return;
    setName(selectedMacro.name);
    setDescription(selectedMacro.description);
    setBody(selectedMacro.body);
  }, [selectedMacro]);

  const isReadOnly = Boolean(selectedMacro?.builtIn);
  const computedTrigger = slugifyTrigger(name);
  const displayedTrigger = isReadOnly ? (selectedMacro?.trigger ?? '') : computedTrigger;
  const triggerConflict = useMemo(() => {
    if (isReadOnly || !computedTrigger) return false;
    return userMacros.some(
      (m) => m.trigger === computedTrigger && m.id !== selectedMacro?.id,
    );
  }, [isReadOnly, computedTrigger, userMacros, selectedMacro?.id]);

  const isDirty = useMemo(() => {
    if (isReadOnly) return false;
    if (creatingNew) return name.trim().length > 0 || body.trim().length > 0;
    if (!selectedMacro) return false;
    return (
      name !== selectedMacro.name ||
      description !== selectedMacro.description ||
      body !== selectedMacro.body
    );
  }, [isReadOnly, creatingNew, selectedMacro, name, description, body]);

  const discard = useDiscardConfirm({
    dirty: isDirty,
    open: Boolean(dialog && dialog.mode === 'manage'),
    busy: saving,
    formLabel: t('userMacroDialogTitle'),
    fallbackFocusRef: templateRef,
    onDiscard: closeMacroDialog,
  });

  const selectMacro = (m: UserMacroEntry) => {
    setSelected(m);
    setCreatingNew(false);
    setName(m.name);
    setDescription(m.description);
    setBody(m.body);
    setConfirmDelete(false);
    discard.reset();
    setMobilePane('editor');
  };

  const startNew = (seed?: { name: string; description: string; body: string }) => {
    setSelected(null);
    setCreatingNew(true);
    setName(seed?.name ?? '');
    setDescription(seed?.description ?? '');
    setBody(seed?.body ?? '');
    setConfirmDelete(false);
    discard.reset();
    setMobilePane('editor');
  };

  const insertVarToken = (token: string) => {
    if (isReadOnly) return;
    const el = templateRef.current;
    if (!el) {
      setBody((prev) => `${prev}${token}`);
      return;
    }
    const start = el.selectionStart ?? body.length;
    const end = el.selectionEnd ?? body.length;
    const next = `${body.slice(0, start)}${token}${body.slice(end)}`;
    setBody(next);
    window.requestAnimationFrame(() => {
      el.focus();
      const pos = start + token.length;
      el.setSelectionRange(pos, pos);
    });
  };

  const handleSave = async () => {
    if (isReadOnly || !name.trim() || !body.trim() || triggerConflict) return;
    setSaving(true);
    try {
      const saved = await saveUserMacro({
        ...(selectedMacro ? { id: selectedMacro.id } : {}),
        name: name.trim(),
        trigger: computedTrigger,
        description: description.trim(),
        body,
      });
      if (saved) {
        setSelected(saved);
        setCreatingNew(false);
        pushToast({ id: `macro-save-${Date.now()}`, message: t('userMacroSaved'), tone: 'success' });
      }
    } catch (err) {
      pushToast({
        id: `macro-save-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
      // The refusal may be about the file: the window then says so for longer than the toast.
      void loadUserMacros();
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (!selectedMacro || selectedMacro.builtIn) return;
    try {
      // (One that is open here and was deleted on another device meanwhile is gone as well.)
      await deleteUserMacro(selectedMacro.id);
      setConfirmDelete(false);
      setSelected(null);
      setCreatingNew(false);
      setMobilePane('list');
    } catch (err) {
      pushToast({
        id: `macro-delete-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
      void loadUserMacros();
    }
  };

  const requestCloseManage = discard.requestClose;

  const handleInsert = () => {
    const trig = selectedMacro?.trigger || computedTrigger;
    if (!trig) return;
    const snippet = `{{${trig}}}`;
    if (onInsertIntoNote) {
      onInsertIntoNote(snippet);
    } else if (navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(snippet);
      pushToast({ id: `macro-copy-${Date.now()}`, message: t('commonCopied'), tone: 'success' });
    }
    closeMacroDialog();
  };

  const varTitle = (key: 'date' | 'time' | 'title' | 'arg1' | 'args' | 'selection') => {
    switch (key) {
      case 'date':
        return t('userMacroVarDate');
      case 'time':
        return t('userMacroVarTime');
      case 'title':
        return t('userMacroVarTitle');
      case 'arg1':
        return t('userMacroVarArg1');
      case 'args':
        return t('userMacroVarArgs');
      case 'selection':
        return t('userMacroVarSelection');
    }
  };

  if (!dialog) return null;

  // ---- Mode B: Extension Macro Action Dialog ----
  if (isExt) {
    const extName = dialog.extensionName || dialog.extensionId || dialog.subject;
    const icon =
      dialog.reason === 'approve' ? (
        <ShieldQuestion size={20} />
      ) : dialog.reason === 'off' ? (
        <Power size={20} />
      ) : dialog.reason === 'error' ? (
        <CircleAlert size={20} />
      ) : (
        <CircleHelp size={20} />
      );
    const tone =
      dialog.reason === 'approve'
        ? 'warn'
        : dialog.reason === 'error'
          ? 'danger'
          : undefined;
    const title =
      dialog.reason === 'approve'
        ? t('extMacroApproveTitle')
        : dialog.reason === 'off'
          ? t('extMacroOffTitle')
          : dialog.reason === 'error'
            ? t('extMacroErrorTitle')
            : t('extMacroUnknownTitle');
    const message =
      dialog.reason === 'approve'
        ? t('extMacroApproveMsg', { name: extName })
        : dialog.reason === 'off'
          ? t('extMacroOffMsg', { name: extName })
          : dialog.reason === 'error'
            ? t('extMacroErrorMsg', { name: extName })
            : t('extMacroUnknownMsg');
    const primaryLabel =
      dialog.reason === 'approve'
        ? t('extMacroRun')
        : dialog.reason === 'off'
          ? t('extMacroSwitchOn')
          : dialog.reason === 'error'
            ? t('extMacroOpenCode')
            : t('extMacroOpenExtensions');
    const primaryVariant =
      dialog.reason === 'approve' || dialog.reason === 'off' ? 'primary' : 'secondary';
    const canViewCode = Boolean(dialog.extensionId && (dialog.reason === 'approve' || dialog.reason === 'off'));

    const handlePrimary = () => {
      const extId = dialog.extensionId;
      const extPath = dialog.extensionPath;
      closeMacroDialog();
      if (dialog.reason === 'approve' && extId) {
        openExtensionApproval(extId, extPath);
      } else if (dialog.reason === 'off' && extId) {
        void toggleExtension(extId, true);
      } else {
        void navigate({ destination: 'extensions' });
      }
    };

    const handleViewCode = () => {
      const extId = dialog.extensionId;
      const extPath = dialog.extensionPath;
      closeMacroDialog();
      if (extId) {
        openExtensionApproval(extId, extPath);
      } else {
        void navigate({ destination: 'extensions' });
      }
    };

    return (
      <Modal
        open
        onClose={closeMacroDialog}
        ariaLabel={title}
        role="alertdialog"
        className="m9b-macro-action"
      >
        <div data-testid="ext-macro-dialog" data-reason={dialog.reason}>
          <div className="b-modal-header">
            <h2 className="m9b-dialog-title" data-tone={tone}>
              {icon}
              <span>{title}</span>
            </h2>
            <Button
              variant="icon"
              size="sm"
              aria-label={t('commonCancel')}
              onClick={closeMacroDialog}
            >
              <X size={16} />
            </Button>
          </div>
          <div className="m9b-dialog-body">
            <span className="m9b-trigger" data-testid="ext-macro-subject">
              {dialog.subject}
            </span>
            <p className="m9b-dialog-message">{message}</p>
            {dialog.reason === 'error' && dialog.errorText ? (
              <pre className="sp-code">{dialog.errorText}</pre>
            ) : null}
          </div>
          <div className="m9b-modal-foot">
            {canViewCode ? (
              <Button
                variant="ghost"
                size="sm"
                onClick={handleViewCode}
                data-testid="ext-macro-view-code"
              >
                {t('extMacroViewCode')}
              </Button>
            ) : null}
            <span className="m9b-actions__spacer" />
            <Button
              ref={cancelActionRef}
              variant="ghost"
              size="sm"
              onClick={closeMacroDialog}
              data-testid="ext-macro-cancel"
            >
              {t('commonCancel')}
            </Button>
            <Button
              variant={primaryVariant}
              size="sm"
              onClick={handlePrimary}
              data-testid="ext-macro-primary"
            >
              {primaryLabel}
            </Button>
          </div>
        </div>
      </Modal>
    );
  }

  // ---- Mode A: User Macros Manager ----
  if (!isManage) return null;

  return (
    <Modal
      open
      onClose={requestCloseManage}
      onEscape={discard.handleEscape}
      ariaLabel={t('userMacroDialogTitle')}
      className="m9b-macros"
    >
      <div
        role="presentation"
        className="m9b-macros"
        data-pane={mobilePane}
        data-testid="macro-dialog"
        style={{ display: 'flex', flexDirection: 'column', height: '100%' }}
        onKeyDown={(e) => {
          if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 's') {
            e.preventDefault();
            void handleSave();
          } else if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && activePage) {
            e.preventDefault();
            handleInsert();
          }
        }}
      >
        <div className="b-modal-header">
          <div className="m9b-head-controls">
            {mobilePane === 'editor' ? (
              <Button
                variant="ghost"
                size="sm"
                className="m9b-macros__back"
                onClick={() => setMobilePane('list')}
                data-testid="macro-back"
              >
                <ArrowLeft size={14} />
                <span>{t('userMacroBack')}</span>
              </Button>
            ) : null}
            <h2 ref={titleRef} className="b-modal-title" tabIndex={-1}>
              {t('userMacroDialogTitle')}
            </h2>
          </div>
          <Button
            variant="icon"
            size="sm"
            aria-label={t('commonCancel')}
            onClick={requestCloseManage}
          >
            <X size={16} />
          </Button>
        </div>

        {/* Above both panes: a phone shows one of them at a time. */}
        {macrosFileProblem ? (
          <div className="sp-inline-error m9b-macros__problem" role="alert" data-testid="macro-file-problem">
            <span>{macrosFileProblem}</span>
            <ReadAgainButton
              read={loadUserMacros}
              isUnread={() => useAppStore.getState().macrosFileProblem !== null}
              focusWhenRead={titleRef}
              testId="macro-file-retry-btn"
            />
          </div>
        ) : null}

        <div className="m9b-macros__body">
          <div className="m9b-macros__side">
            <input
              className="b-field"
              type="search"
              value={query}
              placeholder={t('userMacroSearch')}
              aria-label={t('userMacroSearch')}
              onChange={(e) => setQuery(e.target.value)}
              data-testid="macro-search"
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() => startNew()}
              data-testid="macro-new-btn"
            >
              <Plus size={14} />
              <span>{t('userMacroNew')}</span>
            </Button>

            <div
              className="m9b-macros__list"
              role="listbox"
              aria-label={t('userMacroDialogTitle')}
              data-testid="macro-list"
            >
              {customMacros.length > 0 ? (
                <>
                  <div className="m9b-macros__group">{t('userMacroGroupMine')}</div>
                  {customMacros.map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      role="option"
                      aria-selected={!creatingNew && selected?.id === m.id}
                      className="m9b-macro-item"
                      onClick={() => selectMacro(m)}
                      data-testid={`macro-item-${m.id}`}
                    >
                      <span className="m9b-macro-item__name">{`{{${m.trigger}}}`}</span>
                    </button>
                  ))}
                </>
              ) : null}

              {builtInMacros.length > 0 ? (
                <>
                  <div className="m9b-macros__group">{t('userMacroGroupBuiltIn')}</div>
                  {builtInMacros.map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      role="option"
                      aria-selected={!creatingNew && selected?.id === m.id}
                      className="m9b-macro-item"
                      onClick={() => selectMacro(m)}
                      data-testid={`macro-item-${m.id}`}
                    >
                      <span className="m9b-macro-item__name">{`{{${m.trigger}}}`}</span>
                      <Badge kind="neutral">{t('userMacroBuiltInBadge')}</Badge>
                    </button>
                  ))}
                </>
              ) : null}

              {filtered.length === 0 ? (
                <p className="sp-hint">{t('userMacroNoMatch')}</p>
              ) : null}
            </div>
          </div>

          <div className="m9b-macros__editor">
            {!creatingNew && !selectedMacro ? (
              // Of a file that cannot be read nobody knows whether it has macros.
              macrosFileProblem ? null : (
                <EmptyState
                  message={t('userMacroEmpty')}
                  action={
                    <Button variant="secondary" size="sm" onClick={() => startNew()}>
                      <Plus size={14} />
                      <span>{t('userMacroNew')}</span>
                    </Button>
                  }
                />
              )
            ) : (
              <>
                {isReadOnly ? <p className="sp-hint">{t('userMacroReadOnly')}</p> : null}

                <div className="m9b-field">
                  <label className="m9b-field__label">{t('userMacroFieldName')}</label>
                  <input
                    className="b-field"
                    type="text"
                    readOnly={isReadOnly}
                    value={name}
                    placeholder={t('userMacroFieldNamePlaceholder')}
                    onChange={(e) => setName(e.target.value)}
                    data-testid="macro-name"
                  />
                </div>

                <div className="m9b-field">
                  <span className="m9b-field__label">{t('userMacroFieldTrigger')}</span>
                  <span className="m9b-trigger" data-testid="macro-trigger">
                    {displayedTrigger ? `{{${displayedTrigger}}}` : '{{…}}'}
                  </span>
                  {triggerConflict ? (
                    <span className="sp-inline-error">{t('userMacroTriggerTaken')}</span>
                  ) : null}
                </div>

                <div className="m9b-field">
                  <label className="m9b-field__label">{t('userMacroFieldDescription')}</label>
                  <input
                    className="b-field"
                    type="text"
                    readOnly={isReadOnly}
                    value={description}
                    onChange={(e) => setDescription(e.target.value)}
                    data-testid="macro-description"
                  />
                </div>

                <div className="m9b-field">
                  <label className="m9b-field__label">{t('userMacroFieldTemplate')}</label>
                  <textarea
                    ref={templateRef}
                    className="b-field m9b-template"
                    readOnly={isReadOnly}
                    spellCheck={false}
                    value={body}
                    onChange={(e) => setBody(e.target.value)}
                    data-testid="macro-template"
                  />
                  {!isReadOnly ? (
                    <div
                      className="m9b-vars"
                      role="group"
                      aria-label={t('userMacroVarsAria')}
                    >
                      {TEMPLATE_VARS.map((v) => (
                        <button
                          key={v.key}
                          type="button"
                          className="m9b-var"
                          title={varTitle(v.key)}
                          onClick={() => insertVarToken(v.token)}
                          data-testid={`macro-var-${v.key}`}
                        >
                          {v.token}
                        </button>
                      ))}
                    </div>
                  ) : null}
                </div>

                <div className="m9b-field">
                  <span className="m9b-field__label">{t('userMacroPreview')}</span>
                  <div
                    className="m9b-preview"
                    aria-live="polite"
                    data-testid="macro-preview"
                  >
                    {renderSamplePreview(body, activePage?.title ?? '') || '—'}
                  </div>
                  <span className="sp-hint">
                    {t('userMacroPreviewHint', { sample: 'Weekly sync' })}
                  </span>
                </div>
              </>
            )}
          </div>
        </div>

        <div className="m9b-modal-foot">
          {discard.confirming ? (
            <DiscardConfirm
              discard={discard}
              busy={saving}
              testId="macro-discard-confirm"
              confirmTestId="macro-discard-btn"
              keepTestId="macro-discard-keep"
            />
          ) : confirmDelete && selectedMacro ? (
            <InlineConfirm
              prompt={t('userMacroDeleteConfirm', { name: selectedMacro.name })}
              confirmLabel={t('userMacroDelete')}
              onConfirm={() => void handleDelete()}
              onCancel={() => setConfirmDelete(false)}
            />
          ) : (
            <>
              {isReadOnly && selectedMacro ? (
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    startNew({
                      name: `${selectedMacro.name} (copy)`,
                      description: selectedMacro.description,
                      body: selectedMacro.body,
                    })
                  }
                  data-testid="macro-duplicate"
                >
                  <Copy size={13} />
                  <span>{t('userMacroDuplicate')}</span>
                </Button>
              ) : selectedMacro && !selectedMacro.builtIn ? (
                <Button
                  variant="danger"
                  size="sm"
                  onClick={() => setConfirmDelete(true)}
                  data-testid="macro-delete"
                >
                  <Trash2 size={13} />
                  <span>{t('userMacroDelete')}</span>
                </Button>
              ) : null}

              <span className="m9b-actions__spacer" />

              <Button
                variant="secondary"
                size="sm"
                disabled={(!selectedMacro && !computedTrigger) || (!activePage && !onInsertIntoNote)}
                title={!activePage && !onInsertIntoNote ? t('userMacroInsertNoNote') : undefined}
                onClick={handleInsert}
                data-testid="macro-insert"
              >
                {t('userMacroInsert')}
              </Button>

              {!isReadOnly ? (
                <Button
                  variant="primary"
                  size="sm"
                  disabled={!isDirty || !name.trim() || !body.trim() || triggerConflict || saving}
                  onClick={() => void handleSave()}
                  data-testid="macro-save"
                >
                  {t('commonSave')}
                </Button>
              ) : null}
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
