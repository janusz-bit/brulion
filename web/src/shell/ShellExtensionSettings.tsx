import { Minus, Plus, Settings2, X } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { Button, EmptyState, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ExtensionSettingRowDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  InlineConfirm,
  SettingsSaveStatus,
  SettingsSwitchRow,
  type SaveStatusState,
} from '@/views/SettingsM7Primitives';

export function ExtensionSettingsFields({
  rows,
  onChange,
  onButton,
}: {
  rows: ExtensionSettingRowDto[];
  onChange: (key: string, value: unknown) => void;
  onButton?: (key: string) => void;
}) {
  const { t, tp } = useI18n();
  const knownKinds = new Set(['heading', 'toggle', 'number', 'text', 'choice', 'button']);
  let skipped = 0;

  return (
    <div>
      {rows.map((row) => {
        if (!knownKinds.has(row.kind)) {
          skipped += 1;
          return null;
        }
        if (row.kind === 'heading') {
          return (
            <h3
              key={row.key}
              className="sp-subgroup__title m9b-ext-settings__heading"
              data-testid={`ext-setting-${row.key}`}
            >
              {row.label}
            </h3>
          );
        }
        if (row.kind === 'toggle') {
          return (
            <SettingsSwitchRow
              key={row.key}
              title={row.label}
              description={row.description}
              checked={Boolean(row.value)}
              onChange={(next) => onChange(row.key, next)}
              testId={`ext-setting-${row.key}`}
            />
          );
        }
        if (row.kind === 'number') {
          const numVal = Number(row.value ?? row.defaultValue ?? 0);
          const step = row.step ?? 1;
          const stepBy = (delta: number) => {
            let next = Math.round((numVal + delta) * 1000) / 1000;
            if (row.min !== undefined) next = Math.max(row.min, next);
            if (row.max !== undefined) next = Math.min(row.max, next);
            onChange(row.key, next);
          };
          return (
            <div key={row.key} className="sheet-row sp-row">
              <div>
                <div className="settings-field-title">{row.label}</div>
                {row.description ? (
                  <div className="settings-field-desc">{row.description}</div>
                ) : null}
              </div>
              <div className="m9b-stepper">
                <button
                  type="button"
                  className="m9b-stepper__btn"
                  aria-label={t('extQuestionDecrease', { label: row.label })}
                  onClick={() => stepBy(-step)}
                >
                  <Minus size={14} />
                </button>
                <input
                  className="b-field m9b-stepper__input"
                  type="text"
                  inputMode="decimal"
                  role="spinbutton"
                  aria-label={row.label}
                  aria-valuemin={row.min}
                  aria-valuemax={row.max}
                  aria-valuenow={numVal}
                  value={String(numVal)}
                  onChange={(e) => {
                    const parsed = Number.parseFloat(e.target.value.replace(',', '.'));
                    if (!Number.isNaN(parsed)) onChange(row.key, parsed);
                  }}
                  data-testid={`ext-setting-${row.key}`}
                />
                {row.unit ? <span className="m9b-stepper__unit">{row.unit}</span> : null}
                <button
                  type="button"
                  className="m9b-stepper__btn"
                  aria-label={t('extQuestionIncrease', { label: row.label })}
                  onClick={() => stepBy(step)}
                >
                  <Plus size={14} />
                </button>
              </div>
            </div>
          );
        }
        if (row.kind === 'text') {
          return (
            <div key={row.key} className="m9b-ext-settings__text">
              <div className="settings-field-title">{row.label}</div>
              {row.description ? (
                <div className="settings-field-desc">{row.description}</div>
              ) : null}
              <input
                className="b-field"
                type="text"
                value={String(row.value ?? '')}
                placeholder={row.placeholder}
                onChange={(e) => onChange(row.key, e.target.value)}
                data-testid={`ext-setting-${row.key}`}
              />
            </div>
          );
        }
        if (row.kind === 'choice') {
          const strVal = String(row.value ?? '');
          return (
            <div key={row.key} className="sheet-row sp-row">
              <div>
                <div className="settings-field-title">{row.label}</div>
                {row.description ? (
                  <div className="settings-field-desc">{row.description}</div>
                ) : null}
              </div>
              {row.choices.length <= 3 ? (
                <SegmentedControl
                  value={strVal}
                  onChange={(v) => onChange(row.key, v)}
                  ariaLabel={row.label}
                  testIdPrefix={`ext-setting-${row.key}`}
                  options={row.choices}
                />
              ) : (
                <select
                  className="b-field"
                  value={strVal}
                  onChange={(e) => onChange(row.key, e.target.value)}
                  data-testid={`ext-setting-${row.key}`}
                >
                  {row.choices.map((c) => (
                    <option key={c.value} value={c.value}>
                      {c.label}
                    </option>
                  ))}
                </select>
              )}
            </div>
          );
        }
        return (
          <div key={row.key} className="sheet-row sp-row">
            <div>
              <div className="settings-field-title">{row.label}</div>
              {row.description ? (
                <div className="settings-field-desc">{row.description}</div>
              ) : null}
            </div>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => onButton?.(row.key)}
              data-testid={`ext-setting-${row.key}`}
            >
              {row.placeholder || row.label}
            </Button>
          </div>
        );
      })}
      {skipped > 0 ? <p className="sp-hint">{tp('extPrefsSkipped', skipped)}</p> : null}
    </div>
  );
}

function errorText(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function ShellExtensionSettings() {
  const { t } = useI18n();
  const target = useAppStore((s) => s.extensionSettingsTarget);
  const closeExtensionSettings = useAppStore((s) => s.closeExtensionSettings);
  const client = useAppStore((s) => s.client);

  const [title, setTitle] = useState('');
  const [rows, setRows] = useState<ExtensionSettingRowDto[] | null>(null);
  const [saveStatus, setSaveStatus] = useState<SaveStatusState>('idle');
  const [confirmReset, setConfirmReset] = useState(false);
  // What the backend refused (a value that does not fit, settings it cannot serve), in its words.
  const [error, setError] = useState<string | null>(null);

  const loadSettings = useCallback(async () => {
    if (!client || !target) return;
    setRows(null);
    setConfirmReset(false);
    setSaveStatus('idle');
    setError(null);
    try {
      const res = await client.call('extensions.getSettings', {
        extensionId: target.extensionId,
      });
      setTitle(target.extensionName || res.title || target.extensionId);
      setRows(res.rows);
    } catch (err) {
      setTitle(target.extensionName || target.extensionId);
      setError(errorText(err));
      setRows([]);
    }
  }, [client, target]);

  useEffect(() => {
    if (!target) return;
    void loadSettings();
  }, [target, loadSettings]);

  if (!target) return null;

  // A refused value is not kept: the rows go back to what is stored. Should they not load, both
  // reasons stay shown.
  const reloadRows = async (refusal: string) => {
    if (!client) return;
    try {
      const res = await client.call('extensions.getSettings', {
        extensionId: target.extensionId,
      });
      setRows(res.rows);
    } catch (err) {
      setError(`${refusal} ${errorText(err)}`);
    }
  };

  const handleChange = async (key: string, value: unknown) => {
    if (!client) return;
    setRows((prev) =>
      prev ? prev.map((r) => (r.key === key ? { ...r, value } : r)) : prev,
    );
    setSaveStatus('saving');
    try {
      const res = await client.call('extensions.setSetting', {
        extensionId: target.extensionId,
        key,
        value,
      });
      setRows(res.rows);
      setError(null);
      setSaveStatus('saved');
    } catch (err) {
      const refusal = errorText(err);
      setError(refusal);
      setSaveStatus('error');
      await reloadRows(refusal);
    }
  };

  const handleReset = async () => {
    if (!client) return;
    setSaveStatus('saving');
    try {
      const res = await client.call('extensions.resetSettings', {
        extensionId: target.extensionId,
      });
      setRows(res.rows);
      setConfirmReset(false);
      setError(null);
      setSaveStatus('saved');
    } catch (err) {
      setError(errorText(err));
      setSaveStatus('error');
    }
  };

  const displayName = title || target.extensionName || target.extensionId;

  return (
    <Modal
      open
      onClose={closeExtensionSettings}
      ariaLabel={t('extPrefsTitle', { name: displayName })}
      className="m9b-ext-settings"
    >
      <div data-testid="ext-settings-dialog">
        <div className="b-modal-header">
          <div className="m9b-head-controls">
            <Settings2 size={18} />
            <h2 className="b-modal-title">
              {t('extPrefsTitle', { name: displayName })}
            </h2>
          </div>
          <div className="m9b-head-controls">
            <SettingsSaveStatus status={saveStatus} />
            <Button
              variant="icon"
              size="sm"
              aria-label={t('extPrefsDone')}
              onClick={closeExtensionSettings}
            >
              <X size={16} />
            </Button>
          </div>
        </div>

        <div className="m9b-ext-settings__body">
          {error ? (
            <p className="b-field-error" role="alert" data-testid="ext-settings-error">
              {error}
            </p>
          ) : null}
          {rows === null ? (
            <div className="m9b-diff__loading">
              <Spinner size={18} />
            </div>
          ) : rows.length === 0 ? (
            error ? null : (
              <div data-testid="ext-settings-empty">
                <EmptyState message={t('extPrefsEmpty')} />
              </div>
            )
          ) : (
            <ExtensionSettingsFields
              rows={rows}
              onChange={(key, value) => void handleChange(key, value)}
            />
          )}
        </div>

        <div className="m9b-modal-foot">
          {rows && rows.length > 0 ? (
            confirmReset ? (
              <InlineConfirm
                prompt={t('extPrefsDefaultsConfirm', { name: displayName })}
                confirmLabel={t('extPrefsDefaultsBtn')}
                onConfirm={() => void handleReset()}
                onCancel={() => setConfirmReset(false)}
              />
            ) : (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setConfirmReset(true)}
                data-testid="ext-settings-defaults"
              >
                {t('extPrefsDefaults')}
              </Button>
            )
          ) : null}
          <span className="m9b-actions__spacer" />
          <Button
            variant="secondary"
            size="sm"
            onClick={closeExtensionSettings}
            data-testid="ext-settings-done"
          >
            {t('extPrefsDone')}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
