import { Play, Puzzle, ShieldAlert, ShieldCheck } from 'lucide-react';
import { useState } from 'react';
import { Button, Chip, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

type ExtensionFilter = 'all' | 'enabled' | 'builtIn';

export function ExtensionsView() {
  const { t } = useI18n();
  const extensions = useAppStore((s) => s.extensions);
  const toggleExtension = useAppStore((s) => s.toggleExtension);
  const runExtensionCommand = useAppStore((s) => s.runExtensionCommand);

  const [filter, setFilter] = useState<ExtensionFilter>('all');

  const enabledCount = extensions.filter((ext) => ext.enabled).length;
  const visible = extensions.filter((ext) => {
    if (filter === 'enabled') return ext.enabled;
    if (filter === 'builtIn') return ext.builtIn;
    return true;
  });

  return (
    <div className="view-container" data-testid="extensions-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">{t('navExtensions')}</h1>
          <p className="view-subtitle">{t('extensionsSubtitle')}</p>
        </div>
        <span className="voice-meta view-count-summary">
          {t('extensionsCountSummary', { enabled: enabledCount, total: extensions.length })}
        </span>
      </header>

      <div className="filter-row" role="group" aria-label={t('navExtensions')}>
        <Chip kind="neutral" active={filter === 'all'} onClick={() => setFilter('all')}>
          {t('extensionsFilterAll')}
        </Chip>
        <Chip kind="neutral" active={filter === 'enabled'} onClick={() => setFilter('enabled')}>
          {t('extensionsFilterEnabled')}
        </Chip>
        <Chip kind="neutral" active={filter === 'builtIn'} onClick={() => setFilter('builtIn')}>
          {t('extensionsFilterBuiltIn')}
        </Chip>
      </div>

      {visible.length === 0 ? (
        <EmptyState message={t('extensionsEmpty')} />
      ) : (
        <div className="sheet-list">
          {visible.map((ext, index) => (
            <div key={ext.id} data-extension-id={ext.id}>
              {index > 0 ? <div className="sheet-divider" /> : null}
              <div className="extension-row">
                <div className="extension-row__top">
                  <div className="extension-row__info">
                    <div className="extension-row__title-line">
                      <Puzzle size={17} className="extension-row__icon" aria-hidden="true" />
                      <span className="extension-row__name">{ext.name}</span>
                      <Chip kind="neutral">
                        {ext.builtIn ? t('extensionsBuiltIn') : t('extensionsNotebook')}
                      </Chip>
                      <Chip
                        kind={ext.trusted ? 'done' : 'reminder'}
                        icon={
                          ext.trusted ? (
                            <ShieldCheck size={12} />
                          ) : (
                            <ShieldAlert size={12} />
                          )
                        }
                      >
                        {ext.trusted ? t('extensionsTrusted') : t('extensionsUntrusted')}
                      </Chip>
                    </div>
                    <p className="extension-row__desc">{ext.description}</p>
                  </div>

                  <button
                    type="button"
                    role="switch"
                    aria-checked={ext.enabled}
                    aria-label={t('extensionsToggleAria', { name: ext.name })}
                    className={`b-switch ${ext.enabled ? 'b-switch--on' : ''}`.trim()}
                    onClick={() => void toggleExtension(ext.id, !ext.enabled)}
                  >
                    <span className="b-switch__track" aria-hidden="true">
                      <span className="b-switch__thumb" />
                    </span>
                    <span className="b-switch__label">
                      {ext.enabled ? t('extensionsEnabledLabel') : t('extensionsDisabledLabel')}
                    </span>
                  </button>
                </div>

                {ext.commands.length > 0 ? (
                  <div className="extension-row__commands">
                    <span className="extension-row__commands-label">
                      {t('extensionsCommandsHeading')}
                    </span>
                    <div className="extension-row__command-list">
                      {ext.commands.map((cmd) => (
                        <Button
                          key={cmd.id}
                          variant="secondary"
                          size="sm"
                          disabled={!ext.enabled}
                          icon={<Play size={12} />}
                          onClick={() => void runExtensionCommand(ext.id, cmd.id)}
                        >
                          {cmd.title}
                        </Button>
                      ))}
                    </div>
                  </div>
                ) : null}
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
