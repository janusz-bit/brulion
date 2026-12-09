import { CircleAlert, FolderOpen } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, SegmentedControl } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  pickVaultDirectory,
  type NoteMode,
  type VaultConfigDto,
  type VaultConfigPatch,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import {
  SettingsCard,
  SettingsSaveStatus,
  SettingsSwitchRow,
  type SaveStatusState,
} from './SettingsM7Primitives';

function validateDateFormat(kind: 'daily' | 'weekly' | 'monthly', raw: string): string | null {
  const fmt = raw.trim();
  if (!fmt) return fmt;
  // Strip single-quoted literal segments before checking tokens.
  const stripped = fmt.replace(/'[^']*'/g, '');
  const unknown = stripped.match(/[A-Za-z]+/g)?.find((tok) => {
    const allowed =
      kind === 'daily'
        ? /^(y{2,4}|M{1,4}|d{1,4})$/
        : kind === 'weekly'
          ? /^(y{2,4}|w{1,2}|W{1,2}|M{1,4})$/
          : /^(y{2,4}|M{1,4})$/;
    return !allowed.test(tok);
  });
  if (unknown) return unknown;
  if (kind === 'daily' && (!stripped.includes('y') || !stripped.includes('M') || !stripped.includes('d'))) {
    return fmt;
  }
  if (kind === 'weekly' && (!stripped.includes('y') || (!stripped.includes('w') && !stripped.includes('W')))) {
    return fmt;
  }
  if (kind === 'monthly' && (!stripped.includes('y') || !stripped.includes('M'))) {
    return fmt;
  }
  return null;
}

export function SettingsVaultStructure({
  highlighted = false,
}: {
  highlighted?: boolean;
}) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const nativeTauri = isTauriRuntime();

  const [config, setConfig] = useState<VaultConfigDto | null>(null);
  const [draft, setDraft] = useState<VaultConfigDto | null>(null);
  const [saveStatus, setSaveStatus] = useState<SaveStatusState>('idle');
  const [formatErrors, setFormatErrors] = useState<Record<string, string | null>>({});
  const lastPatchRef = useRef<VaultConfigPatch | null>(null);
  const savedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    if (!client || !vaultPath) return;
    let active = true;
    void client
      .call('vault.getConfig', {})
      .then((res) => {
        if (!active) return;
        setConfig(res);
        setDraft(res);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [client, vaultPath]);

  useEffect(() => {
    return () => {
      if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
    };
  }, []);

  const persistPatch = useCallback(
    async (patch: VaultConfigPatch) => {
      if (!client) return;
      lastPatchRef.current = patch;
      setSaveStatus('saving');
      if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
      try {
        const next = await client.call('vault.setConfig', patch);
        setConfig(next);
        setDraft(next);
        setSaveStatus('saved');
        savedTimerRef.current = setTimeout(() => setSaveStatus('idle'), 2000);
      } catch {
        setSaveStatus('error');
      }
    },
    [client],
  );

  if (!draft || !config) {
    return null;
  }

  const commitTextField = (key: keyof VaultConfigPatch, value: string, formatKind?: 'daily' | 'weekly' | 'monthly') => {
    if (formatKind) {
      const badToken = validateDateFormat(formatKind, value);
      setFormatErrors((prev) => ({ ...prev, [key]: badToken }));
      if (badToken !== null) {
        return;
      }
    }
    const prevVal = config[key as keyof VaultConfigDto];
    if (prevVal === value.trim()) return;
    void persistPatch({ [key]: value.trim() });
  };

  const renderPathRow = (
    key:
      | 'journalsFolder'
      | 'journalTemplate'
      | 'weeklyFolder'
      | 'weeklyTemplate'
      | 'monthlyFolder'
      | 'monthlyTemplate'
      | 'templatesFolder'
      | 'attachmentsFolder'
      | 'newPagesFolder',
    label: string,
    placeholder: string,
    allowBrowse = false,
  ) => (
    <div
      className={`sheet-row sp-row settings-row--stack-mobile ${
        highlighted ? 'settings-row--search-match' : ''
      }`.trim()}
    >
      <div>
        <div className="settings-field-title">{label}</div>
      </div>
      <div className="sp-row__control">
        <input
          type="text"
          className="b-field sp-field--path"
          placeholder={placeholder}
          aria-label={label}
          data-testid={`settings-vault-field-${key}`}
          value={draft[key]}
          onChange={(e) => setDraft({ ...draft, [key]: e.target.value })}
          onBlur={(e) => commitTextField(key, e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              commitTextField(key, e.currentTarget.value);
            }
          }}
        />
        {allowBrowse && nativeTauri ? (
          <Button
            type="button"
            variant="icon"
            size="sm"
            aria-label={t('vaultCfgFolderBrowse')}
            icon={<FolderOpen size={15} />}
            onClick={() => {
              void pickVaultDirectory({ defaultPath: vaultPath }).then((picked) => {
                if (picked) {
                  const rel = picked.startsWith(vaultPath)
                    ? picked.slice(vaultPath.length).replace(/^\/+/, '')
                    : picked;
                  setDraft({ ...draft, [key]: rel });
                  commitTextField(key, rel);
                }
              });
            }}
          />
        ) : null}
      </div>
    </div>
  );

  const renderFormatRow = (
    key: 'journalFileFormat' | 'weeklyFileFormat' | 'monthlyFileFormat',
    formatKind: 'daily' | 'weekly' | 'monthly',
    preview: string,
  ) => {
    const errToken = formatErrors[key] ?? null;
    const previewId = `vault-fmt-prev-${key}`;
    return (
      <div className="sheet-row sp-row settings-row--stack-mobile">
        <div>
          <div className="settings-field-title">{t('vaultCfgFileFormat')}</div>
          <div
            id={previewId}
            aria-live="polite"
            data-testid={`settings-vault-format-preview-${key}`}
            className={`sp-format-preview ${errToken !== null ? 'sp-format-preview--error' : ''}`.trim()}
          >
            {errToken !== null ? (
              <>
                <CircleAlert size={13} aria-hidden="true" />
                <span>{t('vaultCfgFormatInvalid', { token: errToken || draft[key] })}</span>
              </>
            ) : (
              <span>{t('vaultCfgFormatExample', { example: preview })}</span>
            )}
          </div>
        </div>
        <div className="sp-row__control">
          <input
            type="text"
            className="b-field sp-field--mono"
            aria-label={t('vaultCfgFileFormat')}
            aria-invalid={errToken !== null ? true : undefined}
            aria-describedby={previewId}
            data-testid={`settings-vault-field-${key}`}
            value={draft[key]}
            onChange={(e) => {
              const val = e.target.value;
              setDraft({ ...draft, [key]: val });
              setFormatErrors((prev) => ({
                ...prev,
                [key]: validateDateFormat(formatKind, val),
              }));
            }}
            onBlur={(e) => commitTextField(key, e.target.value, formatKind)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                commitTextField(key, e.currentTarget.value, formatKind);
              }
            }}
          />
        </div>
      </div>
    );
  };

  const weekdayOptions = [
    { value: 1, label: t('vaultCfgDayMon') },
    { value: 2, label: t('vaultCfgDayTue') },
    { value: 3, label: t('vaultCfgDayWed') },
    { value: 4, label: t('vaultCfgDayThu') },
    { value: 5, label: t('vaultCfgDayFri') },
    { value: 6, label: t('vaultCfgDaySat') },
    { value: 7, label: t('vaultCfgDaySun') },
  ];

  return (
    <div className="sp-stack">
      <div className="sp-section-head">
        <span className="sp-hint">{vaultPath}</span>
        <SettingsSaveStatus
          status={saveStatus}
          testId="settings-vault-config-status"
          onRetry={() => {
            if (lastPatchRef.current) void persistPatch(lastPatchRef.current);
          }}
        />
      </div>

      {/* 1. Daily journals */}
      <SettingsCard
        title={t('vaultCfgDailyTitle')}
        testId="settings-vault-structure-card"
        dataCard="daily"
      >
        {renderPathRow('journalsFolder', t('vaultCfgFolder'), t('vaultCfgFolderRoot'), true)}
        <div className="sheet-divider" />
        {renderFormatRow('journalFileFormat', 'daily', draft.journalPreview)}
        <div className="sheet-divider" />
        {renderPathRow('journalTemplate', t('vaultCfgTemplate'), t('vaultCfgTemplateNone'))}
      </SettingsCard>

      {/* 2. Periodic notes */}
      <SettingsCard
        title={t('vaultCfgPeriodicTitle')}
        testId="settings-vault-structure-card"
        dataCard="periodic"
      >
        <div className="sp-subgroup">
          <h3 className="sp-subgroup__title">{t('vaultCfgWeekly')}</h3>
          {renderPathRow('weeklyFolder', t('vaultCfgFolder'), t('vaultCfgFolderRoot'), true)}
          <div className="sheet-divider" />
          {renderFormatRow('weeklyFileFormat', 'weekly', draft.weeklyPreview)}
          <div className="sheet-divider" />
          {renderPathRow('weeklyTemplate', t('vaultCfgTemplate'), t('vaultCfgTemplateNone'))}
        </div>
        <div className="sheet-divider" />
        <div className="sp-subgroup">
          <h3 className="sp-subgroup__title">{t('vaultCfgMonthly')}</h3>
          {renderPathRow('monthlyFolder', t('vaultCfgFolder'), t('vaultCfgFolderRoot'), true)}
          <div className="sheet-divider" />
          {renderFormatRow('monthlyFileFormat', 'monthly', draft.monthlyPreview)}
          <div className="sheet-divider" />
          {renderPathRow('monthlyTemplate', t('vaultCfgTemplate'), t('vaultCfgTemplateNone'))}
        </div>
      </SettingsCard>

      {/* 3. Folders */}
      <SettingsCard
        title={t('vaultCfgFoldersTitle')}
        testId="settings-vault-structure-card"
        dataCard="folders"
      >
        {renderPathRow('templatesFolder', t('vaultCfgTemplatesFolder'), t('vaultCfgFolderRoot'), true)}
        <div className="sheet-divider" />
        {renderPathRow('attachmentsFolder', t('vaultCfgAttachmentsFolder'), t('vaultCfgFolderRoot'), true)}
        <div className="sheet-divider" />
        {renderPathRow('newPagesFolder', t('vaultCfgNewPagesFolder'), t('vaultCfgFolderRoot'), true)}
      </SettingsCard>

      {/* 4. Defaults */}
      <SettingsCard
        title={t('vaultCfgDefaultsTitle')}
        testId="settings-vault-structure-card"
        dataCard="defaults"
      >
        <div className="sheet-row sp-row settings-row--stack-mobile">
          <div>
            <div className="settings-field-title">{t('vaultCfgReminderTime')}</div>
            <div className="settings-field-desc">{t('vaultCfgReminderTimeDesc')}</div>
          </div>
          <div className="sp-row__control">
            <input
              type="time"
              className="b-field sp-field--mono"
              aria-label={t('vaultCfgReminderTime')}
              data-testid="settings-vault-field-defaultReminderTime"
              value={draft.defaultReminderTime}
              onChange={(e) => {
                setDraft({ ...draft, defaultReminderTime: e.target.value });
                if (/^\d{2}:\d{2}$/.test(e.target.value)) {
                  void persistPatch({ defaultReminderTime: e.target.value });
                }
              }}
            />
          </div>
        </div>

        <div className="sheet-divider" />

        <div className="sheet-row sp-row settings-row--stack-mobile">
          <div>
            <div className="settings-field-title">{t('vaultCfgWeekStart')}</div>
          </div>
          <div className="sp-row__control">
            <select
              className="b-field"
              aria-label={t('vaultCfgWeekStart')}
              data-testid="settings-vault-field-weekStartsOn"
              value={draft.weekStartsOn}
              onChange={(e) => {
                const next = Number(e.target.value);
                setDraft({ ...draft, weekStartsOn: next });
                void persistPatch({ weekStartsOn: next });
              }}
            >
              {weekdayOptions.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>
        </div>

        <div className="sheet-divider" />

        <div className="sheet-row sp-row settings-row--stack-mobile">
          <div>
            <div className="settings-field-title">{t('vaultCfgJournalMode')}</div>
          </div>
          <div className="sp-row__control">
            <SegmentedControl<NoteMode>
              role="radiogroup"
              ariaLabel={t('vaultCfgJournalMode')}
              testIdPrefix="settings-vault-field-journalMode"
              value={draft.journalMode}
              onChange={(next) => {
                setDraft({ ...draft, journalMode: next });
                void persistPatch({ journalMode: next });
              }}
              options={[
                { value: 'outline', label: t('vaultCfgModeOutline') },
                { value: 'document', label: t('vaultCfgModeDocument') },
              ]}
            />
          </div>
        </div>

        <div className="sheet-divider" />

        <div className="sheet-row sp-row settings-row--stack-mobile">
          <div>
            <div className="settings-field-title">{t('vaultCfgPageMode')}</div>
          </div>
          <div className="sp-row__control">
            <SegmentedControl<NoteMode>
              role="radiogroup"
              ariaLabel={t('vaultCfgPageMode')}
              testIdPrefix="settings-vault-field-pageMode"
              value={draft.pageMode}
              onChange={(next) => {
                setDraft({ ...draft, pageMode: next });
                void persistPatch({ pageMode: next });
              }}
              options={[
                { value: 'outline', label: t('vaultCfgModeOutline') },
                { value: 'document', label: t('vaultCfgModeDocument') },
              ]}
            />
          </div>
        </div>
      </SettingsCard>

      {/* 5. Compatibility */}
      <SettingsCard
        title={t('vaultCfgCompatTitle')}
        testId="settings-vault-structure-card"
        dataCard="compat"
      >
        <SettingsSwitchRow
          title={t('vaultCfgSaveObsidian')}
          description={t('vaultCfgSaveObsidianDesc')}
          checked={draft.saveObsidianSettings}
          testId="settings-vault-field-saveObsidianSettings"
          onChange={(next) => {
            setDraft({ ...draft, saveObsidianSettings: next });
            void persistPatch({ saveObsidianSettings: next });
          }}
        />
        <div className="sheet-divider" />
        <SettingsSwitchRow
          title={t('vaultCfgOutsideLinks')}
          description={t('vaultCfgOutsideLinksDesc')}
          checked={draft.followsOutsideLinks}
          testId="settings-vault-field-followsOutsideLinks"
          onChange={(next) => {
            setDraft({ ...draft, followsOutsideLinks: next });
            void persistPatch({ followsOutsideLinks: next });
          }}
        />
      </SettingsCard>
    </div>
  );
}
