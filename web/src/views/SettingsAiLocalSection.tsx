import { Check, CircleAlert, ExternalLink } from 'lucide-react';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import { Badge, Button, Chip, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  aiLocalModelAddCustom,
  aiLocalModelDelete,
  aiLocalModelDownload,
  aiLocalModelPause,
  aiLocalModelSetProjector,
  aiLocalModelsStatus,
  aiLocalStopServer,
  DEFAULT_LOCAL_LLM_STATUS,
  isTauriRuntime,
  openExternalUrl,
  pickLocalFile,
  subscribeLocalModelProgress,
  type LocalLlmModelDto,
  type LocalLlmStatusDto,
  type LocalModelProgressDto,
} from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { useLatestWins } from '@/utils/latestWins';
import { InlineConfirm, SettingsCard } from './SettingsM7Primitives';

type ContextOption = '4096' | '8192' | '16384' | '32768';

function formatBytesHuman(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${Math.round(bytes / 1024 ** 2)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

function normalizeContextOption(tokens: number): ContextOption {
  if (tokens >= 32768) return '32768';
  if (tokens >= 16384) return '16384';
  if (tokens <= 4096) return '4096';
  return '8192';
}

export interface SettingsAiLocalSectionProps {
  activeModelId: string;
  contextTokens: number;
  runtimePath: string;
  onSelectModel: (modelId: string) => void;
  onChangeContextTokens: (tokens: number) => void;
  onChangeRuntimePath: (path: string) => void;
  /** Optional Android quick-switch callback to jump straight to a cloud/OpenAI provider. */
  onSwitchProvider?: (provider: 'anthropic' | 'openai') => void;
  /** Optional Android quick-jump callback to scroll to the Connect to computer card. */
  onConnectComputer?: () => void;
}

export function SettingsAiLocalSection({
  activeModelId,
  contextTokens,
  runtimePath,
  onSelectModel,
  onChangeContextTokens,
  onChangeRuntimePath,
  onSwitchProvider,
  onConnectComputer,
}: SettingsAiLocalSectionProps) {
  const { t, tp } = useI18n();
  const isAndroid = useAppStore((s) => s.platform === 'android');
  const runtimeDescId = useId();
  const [status, setStatus] = useState<LocalLlmStatusDto>(DEFAULT_LOCAL_LLM_STATUS);
  const [progressByModel, setProgressByModel] = useState<Record<string, LocalModelProgressDto>>({});
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [inspectingCustom, setInspectingCustom] = useState(false);
  const [customError, setCustomError] = useState<string | null>(null);
  const [runtimeError, setRuntimeError] = useState<string | null>(null);
  const [unloading, setUnloading] = useState(false);
  const native = isTauriRuntime() && !isAndroid;
  const radioRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());
  const refreshes = useLatestWins();

  const refresh = useCallback(async () => {
    if (isAndroid) return;
    const ticket = refreshes.begin();
    try {
      const next = await aiLocalModelsStatus(runtimePath);
      if (!ticket.isCurrent()) return;
      setStatus(next);
      setRuntimeError(null);
    } catch (err) {
      if (!ticket.isCurrent()) return;
      setRuntimeError(err instanceof Error ? err.message : String(err));
    }
  }, [isAndroid, refreshes, runtimePath]);

  useEffect(() => {
    if (isAndroid) return;
    void refresh();
  }, [isAndroid, refresh, runtimePath, activeModelId, contextTokens]);

  useEffect(() => {
    if (isAndroid) return;
    const unsub = subscribeLocalModelProgress((ev) => {
      if (ev.kind !== 'llm') return;
      setProgressByModel((prev) => ({ ...prev, [ev.modelId]: ev }));
      if (ev.status === 'ready' || ev.status === 'paused' || ev.status === 'error') {
        void refresh();
      }
    });
    return unsub;
  }, [isAndroid, refresh]);

  const curatedModels = status.models.filter((m) => !m.own);
  const customModels = status.models.filter((m) => m.own);
  const effectiveActiveId = activeModelId || status.activeModelId;
  const runningModel = status.runningModelId
    ? status.models.find((m) => m.id === status.runningModelId)
    : undefined;

  const runtimeState: 'ready' | 'starting' | 'running' | 'missing' | 'error' = !status.runtimeAvailable
    ? 'missing'
    : runningModel
      ? 'running'
      : 'ready';

  const runtimeTitle = (() => {
    switch (runtimeState) {
      case 'missing':
        return t('aiLocalRuntimeMissing');
      case 'running':
        return t('aiLocalRuntimeRunning', {
          model: runningModel?.name || status.runningModelId || '',
        });
      default:
        return t('aiLocalRuntimeReady');
    }
  })();

  const handlePickBinary = async () => {
    if (!native) return;
    setRuntimeError(null);
    try {
      const picked = await pickLocalFile({ title: t('aiLocalRuntimePick') });
      if (picked) {
        onChangeRuntimePath(picked);
      }
    } catch (err) {
      setRuntimeError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleUnload = async () => {
    setUnloading(true);
    setRuntimeError(null);
    try {
      await aiLocalStopServer();
      await refresh();
    } catch (err) {
      setRuntimeError(err instanceof Error ? err.message : String(err));
    } finally {
      setUnloading(false);
    }
  };

  const handleDownload = async (modelId: string) => {
    if (!native) return;
    setProgressByModel((prev) => ({
      ...prev,
      [modelId]: {
        kind: 'llm',
        modelId,
        status: 'downloading',
        receivedBytes: prev[modelId]?.receivedBytes ?? 0,
        totalBytes: prev[modelId]?.totalBytes ?? 0,
        percent: prev[modelId]?.percent ?? 0,
      },
    }));
    try {
      const res = await aiLocalModelDownload(modelId);
      setProgressByModel((prev) => ({ ...prev, [modelId]: res }));
      await refresh();
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setProgressByModel((prev) => ({
        ...prev,
        [modelId]: {
          kind: 'llm',
          modelId,
          status: 'error',
          receivedBytes: prev[modelId]?.receivedBytes ?? 0,
          totalBytes: prev[modelId]?.totalBytes ?? 0,
          percent: prev[modelId]?.percent ?? 0,
          error: message,
        },
      }));
    }
  };

  const handlePause = async (modelId: string) => {
    try {
      await aiLocalModelPause(modelId);
      await refresh();
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setProgressByModel((prev) => ({
        ...prev,
        [modelId]: {
          kind: 'llm',
          modelId,
          status: 'error',
          receivedBytes: prev[modelId]?.receivedBytes ?? 0,
          totalBytes: prev[modelId]?.totalBytes ?? 0,
          percent: prev[modelId]?.percent ?? 0,
          error: message,
        },
      }));
    }
  };

  const handleDelete = async (modelId: string) => {
    try {
      const next = await aiLocalModelDelete(modelId);
      setStatus(next);
      setConfirmDeleteId(null);
      if (effectiveActiveId === modelId) {
        onSelectModel('');
      }
      if (runtimePath.trim()) {
        await refresh();
      }
    } catch (err) {
      setCustomError(err instanceof Error ? err.message : String(err));
      setConfirmDeleteId(null);
    }
  };

  const handleAddCustom = async () => {
    if (!native) return;
    setCustomError(null);
    try {
      const picked = await pickLocalFile({
        title: t('aiLocalCustomAdd'),
        extensions: ['gguf'],
        filterName: 'GGUF',
      });
      if (!picked) return;
      setInspectingCustom(true);
      const next = await aiLocalModelAddCustom(picked);
      setStatus(next);
      if (runtimePath.trim()) {
        await refresh();
      }
    } catch (err) {
      setCustomError(err instanceof Error ? err.message : t('aiLocalCustomInvalid'));
    } finally {
      setInspectingCustom(false);
    }
  };

  const handleAttachProjector = async (modelId: string) => {
    if (!native) return;
    setCustomError(null);
    try {
      const picked = await pickLocalFile({
        title: t('aiLocalAttachProjector'),
        extensions: ['gguf'],
        filterName: 'GGUF Projector',
      });
      if (!picked) return;
      const next = await aiLocalModelSetProjector(modelId, picked);
      setStatus(next);
      if (runtimePath.trim()) {
        await refresh();
      }
    } catch (err) {
      setCustomError(err instanceof Error ? err.message : t('aiLocalProjectorMismatch'));
    }
  };

  const handleDetachProjector = async (modelId: string) => {
    try {
      const next = await aiLocalModelSetProjector(modelId, null);
      setStatus(next);
      if (runtimePath.trim()) {
        await refresh();
      }
    } catch (err) {
      setCustomError(err instanceof Error ? err.message : String(err));
    }
  };

  const resolveModelState = (m: LocalLlmModelDto) => {
    const live = progressByModel[m.id];
    const raw = live?.status || m.status;
    if (raw === 'error') return 'failed';
    if (raw === 'downloading' || raw === 'paused' || raw === 'verifying' || raw === 'ready') {
      return raw;
    }
    return m.installed ? 'ready' : 'missing';
  };

  const readyCuratedIds = curatedModels
    .filter((m) => resolveModelState(m) === 'ready')
    .map((m) => m.id);

  const handleRadioKeyDown = (event: React.KeyboardEvent, id: string) => {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    const idx = readyCuratedIds.indexOf(id);
    if (idx < 0 || readyCuratedIds.length < 2) return;
    event.preventDefault();
    const delta = event.key === 'ArrowDown' ? 1 : -1;
    const nextId =
      readyCuratedIds[(idx + delta + readyCuratedIds.length) % readyCuratedIds.length]!;
    onSelectModel(nextId);
    radioRefs.current.get(nextId)?.focus();
  };

  if (isAndroid) {
    return (
      <div className="ai-local" data-testid="settings-ai-local">
        <div
          className="sp-hint"
          role="status"
          data-testid="settings-ai-local-android-unavailable"
        >
          {t('aiLocalAndroidUnavailable')}
        </div>
        {onSwitchProvider || onConnectComputer ? (
          <div
            className="ai-local-android-actions"
            data-testid="settings-ai-local-android-actions"
          >
            {onSwitchProvider ? (
              <>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid="settings-ai-local-use-anthropic"
                  onClick={() => onSwitchProvider('anthropic')}
                >
                  {t('settingsAiProviderAnthropicShort')}
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid="settings-ai-local-use-openai"
                  onClick={() => onSwitchProvider('openai')}
                >
                  {t('settingsAiLocalUseOpenaiBtn')}
                </Button>
              </>
            ) : null}
            {onConnectComputer ? (
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="settings-ai-local-connect-computer"
                onClick={onConnectComputer}
              >
                {t('acpConnectComputerBtn')}
              </Button>
            ) : null}
          </div>
        ) : null}
      </div>
    );
  }

  return (
    <div className="ai-local" data-testid="settings-ai-local">
      <p className="settings-intro">{t('aiLocalIntro')}</p>

      {/* Runtime status strip */}
      <div
        className="ai-runtime"
        data-testid="settings-ai-local-runtime"
        data-state={runtimeState}
        role="status"
        aria-live="polite"
      >
        <span className="asm-dot ai-runtime__dot" data-state={runtimeState} aria-hidden="true" />
        <div className="ai-runtime__main">
          <div id={runtimeDescId} className="ai-runtime__title">
            {runtimeTitle}
          </div>
          <div className="ai-runtime__meta" data-testid="settings-ai-local-runtime-meta">
            {t('aiLocalRuntimeDevice', {
              device: t('aiLocalRuntimeDeviceCpu'),
              threads: tp('countThreads', status.recommendedThreads || 4),
            })}
            {status.runtimePath ? ` · ${t('aiLocalRuntimePath', { path: status.runtimePath })}` : ''}
          </div>
        </div>
        <div className="ai-runtime__actions">
          {runtimeState === 'missing' ? (
            <>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                disabled={!native}
                data-testid="settings-ai-local-runtime-pick"
                onClick={() => void handlePickBinary()}
              >
                {t('aiLocalRuntimePick')}
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="settings-ai-local-runtime-guide"
                onClick={() =>
                  void openExternalUrl('https://github.com/ggml-org/llama.cpp').catch((err) => {
                    setRuntimeError(err instanceof Error ? err.message : String(err));
                  })
                }
              >
                <ExternalLink size={13} aria-hidden="true" />
                <span>{t('aiLocalRuntimeGuide')}</span>
              </Button>
            </>
          ) : null}
          {runtimeState === 'running' ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={unloading}
              data-testid="settings-ai-local-runtime-unload"
              onClick={() => void handleUnload()}
            >
              {t('aiLocalRuntimeUnload')}
            </Button>
          ) : null}
          {runtimeState === 'ready' ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={!native}
              data-testid="settings-ai-local-runtime-pick"
              onClick={() => void handlePickBinary()}
            >
              {t('aiLocalRuntimePick')}
            </Button>
          ) : null}
        </div>
        <div className="ai-runtime__ctx">
          <div>
            <div>{t('aiLocalContext')}</div>
            <div className="settings-field-desc">{t('aiLocalContextHint')}</div>
          </div>
          <SegmentedControl<ContextOption>
            ariaLabel={t('aiLocalContext')}
            testIdPrefix="settings-ai-local-ctx"
            value={normalizeContextOption(contextTokens || status.contextTokens || 8192)}
            onChange={(next) => onChangeContextTokens(Number.parseInt(next, 10))}
            options={[
              { value: '4096', label: t('aiLocalContextOption', { size: 4 }) },
              { value: '8192', label: t('aiLocalContextOption', { size: 8 }) },
              { value: '16384', label: t('aiLocalContextOption', { size: 16 }) },
              { value: '32768', label: t('aiLocalContextOption', { size: 32 }) },
            ]}
          />
        </div>
      </div>

      {runtimeError ? (
        <div
          className="sp-inline-error"
          role="alert"
          data-testid="settings-ai-local-runtime-error"
        >
          <CircleAlert size={13} aria-hidden="true" />
          <span>{runtimeError}</span>
        </div>
      ) : null}

      {/* Curated GGUF catalog */}
      <SettingsCard
        title={t('aiLocalCatalogTitle')}
        description={t('aiLocalCatalogDesc')}
        testId="settings-ai-local-catalog"
      >
        <div role="radiogroup" aria-label={t('aiLocalCatalogTitle')}>
          {curatedModels.map((m, idx) => {
            const mState = resolveModelState(m);
            const live = progressByModel[m.id];
            const pct = live?.percent ?? m.percent;
            const received = live?.receivedBytes ?? m.receivedBytes;
            const total = live?.totalBytes || m.bytes;
            const errMsg = live?.error ?? m.error;
            const isReady = mState === 'ready';
            const isActive = effectiveActiveId === m.id;
            const canSelect = isReady && status.runtimeAvailable;
            const isConfirming = confirmDeleteId === m.id;
            const progressText = t('mediaSetProgress', {
              done: formatBytesHuman(received),
              total: formatBytesHuman(total),
            });

            return (
              <div
                role="presentation"
                key={m.id}
                className="ai-model"
                data-testid={`settings-ai-local-model-${m.id}`}
                data-state={mState}
                data-active={isActive ? 'true' : 'false'}
                onClick={() => {
                  if (canSelect) onSelectModel(m.id);
                }}
              >
                <button
                  ref={(el) => {
                    if (el) radioRefs.current.set(m.id, el);
                    else radioRefs.current.delete(m.id);
                  }}
                  type="button"
                  role="radio"
                  className="ai-model__radio"
                  aria-checked={isActive}
                  aria-disabled={!canSelect || undefined}
                  aria-label={t('aiLocalSelectAria', { name: m.name })}
                  aria-describedby={!status.runtimeAvailable ? runtimeDescId : undefined}
                  disabled={!canSelect}
                  data-testid={`settings-ai-local-model-${m.id}-select`}
                  onClick={(e) => {
                    e.stopPropagation();
                    if (canSelect) onSelectModel(m.id);
                  }}
                  onKeyDown={(e) => handleRadioKeyDown(e, m.id)}
                />

                <div className="ai-model__main">
                  <div className="ai-model__name">
                    <span>{m.name}</span>
                    {m.sees ? <Badge kind="agent">{t('aiLocalBadgeVision')}</Badge> : null}
                    {idx === 0 ? (
                      <Badge kind="neutral">{t('aiLocalBadgeRecommended')}</Badge>
                    ) : null}
                    {isActive && isReady ? (
                      <Badge kind="accent">{t('aiLocalBadgeActive')}</Badge>
                    ) : null}
                  </div>
                  <div className="ai-model__meta">
                    <span>
                      {t('aiLocalModelMeta', {
                        size: formatBytesHuman(m.bytes),
                        quant: m.quantization || m.format || 'GGUF',
                      })}
                    </span>
                    {m.license ? (
                      <Chip
                        kind="neutral"
                        data-testid={`settings-ai-local-model-${m.id}-license`}
                      >
                        {t('aiLocalLicense', { name: m.license })}
                      </Chip>
                    ) : null}
                  </div>
                  {m.sees ? (
                    <div className="ai-model__sub">
                      {t('aiLocalIncludesProjector', { size: 'mmproj' })}
                    </div>
                  ) : null}
                  {isReady ? (
                    <div
                      className="ai-model__verify"
                      data-testid={`settings-ai-local-model-${m.id}-verified`}
                    >
                      <Check size={13} aria-hidden="true" />
                      <span>{t('mediaSetVerified')}</span>
                    </div>
                  ) : null}
                </div>

                <div role="presentation" className="ai-model__actions" onClick={(e) => e.stopPropagation()}>
                  {mState === 'missing' || mState === 'failed' ? (
                    <Button
                      type="button"
                      variant="secondary"
                      size="sm"
                      disabled={!native}
                      data-testid={`settings-ai-local-model-${m.id}-download`}
                      onClick={() => void handleDownload(m.id)}
                    >
                      {t('mediaSetDownload')}
                    </Button>
                  ) : null}
                  {mState === 'downloading' ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid={`settings-ai-local-model-${m.id}-pause`}
                      onClick={() => void handlePause(m.id)}
                    >
                      {t('mediaSetPause')}
                    </Button>
                  ) : null}
                  {mState === 'paused' ? (
                    <>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-testid={`settings-ai-local-model-${m.id}-resume`}
                        onClick={() => void handleDownload(m.id)}
                      >
                        {t('mediaSetResume')}
                      </Button>
                      {!isConfirming ? (
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          data-testid={`settings-ai-local-model-${m.id}-delete`}
                          onClick={() => setConfirmDeleteId(m.id)}
                        >
                          {t('delete')}
                        </Button>
                      ) : null}
                    </>
                  ) : null}
                  {isReady && !isConfirming ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid={`settings-ai-local-model-${m.id}-delete`}
                      onClick={() => setConfirmDeleteId(m.id)}
                    >
                      {t('delete')}
                    </Button>
                  ) : null}
                  {isConfirming ? (
                    <InlineConfirm
                      prompt={t('mediaSetDeleteConfirm', { name: m.name })}
                      confirmLabel={t('delete')}
                      testId={`settings-ai-local-model-${m.id}-delete-confirm`}
                      onConfirm={() => void handleDelete(m.id)}
                      onCancel={() => setConfirmDeleteId(null)}
                    />
                  ) : null}
                </div>

                {mState === 'downloading' || mState === 'paused' || mState === 'verifying' ? (
                  <div className="ai-model__progress">
                    <div
                      className="sp-progress"
                      role="progressbar"
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={pct}
                      aria-valuetext={
                        mState === 'verifying' ? t('mediaSetStatusVerifying') : progressText
                      }
                      data-testid={`settings-ai-local-model-${m.id}-progress`}
                    >
                      <div className="sp-progress__bar" style={{ width: `${pct}%` }} />
                    </div>
                    <span className="sp-progress__meta">
                      {mState === 'verifying' ? t('mediaSetStatusVerifying') : progressText}
                    </span>
                  </div>
                ) : null}

                {mState === 'failed' && errMsg ? (
                  <div
                    className="ai-model__progress sp-inline-error"
                    role="alert"
                    data-testid={`settings-ai-local-model-${m.id}-error`}
                  >
                    <CircleAlert size={13} aria-hidden="true" />
                    <span>{errMsg}</span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      onClick={() => void handleDownload(m.id)}
                    >
                      {t('commonRetry')}
                    </Button>
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      </SettingsCard>

      {/* Custom GGUF models */}
      <SettingsCard
        title={t('aiLocalCustomTitle')}
        description={t('aiLocalCustomDesc')}
        testId="settings-ai-local-custom"
      >
        {customModels.length === 0 && !inspectingCustom ? (
          <p className="sp-hint" data-testid="settings-ai-local-custom-empty">
            {t('aiLocalCustomEmpty')}
          </p>
        ) : null}

        {customModels.map((m) => {
          const isActive = effectiveActiveId === m.id;
          const isConfirming = confirmDeleteId === m.id;
          return (
            <div
              key={m.id}
              className="ai-custom"
              data-testid={`settings-ai-local-custom-${m.id}`}
            >
              <div className="ai-custom__head">
                <button
                  type="button"
                  role="radio"
                  className="ai-model__radio"
                  aria-checked={isActive}
                  aria-label={t('aiLocalSelectAria', { name: m.name })}
                  disabled={!status.runtimeAvailable}
                  onClick={() => onSelectModel(m.id)}
                />
                <span className="ai-custom__file">{m.filePath || m.name}</span>
                {!isConfirming ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    data-testid={`settings-ai-local-custom-${m.id}-remove`}
                    onClick={() => setConfirmDeleteId(m.id)}
                  >
                    {t('aiLocalCustomRemove')}
                  </Button>
                ) : (
                  <InlineConfirm
                    prompt={t('aiLocalCustomRemoveConfirm', { name: m.name })}
                    confirmLabel={t('aiLocalCustomRemove')}
                    onConfirm={() => void handleDelete(m.id)}
                    onCancel={() => setConfirmDeleteId(null)}
                  />
                )}
              </div>

              <dl
                className="ai-gguf-meta"
                data-testid={`settings-ai-local-custom-${m.id}-meta`}
              >
                <div>
                  <dt>{t('aiLocalMetaArch')}</dt>
                  <dd>{m.architecture || t('aiLocalMetaUnknown')}</dd>
                </div>
                <div>
                  <dt>{t('aiLocalMetaParams')}</dt>
                  <dd>{m.sizeLabel || t('aiLocalMetaUnknown')}</dd>
                </div>
                <div>
                  <dt>{t('aiLocalMetaQuant')}</dt>
                  <dd>{m.quantization || t('aiLocalMetaUnknown')}</dd>
                </div>
                <div>
                  <dt>{t('aiLocalMetaContext')}</dt>
                  <dd>
                    {m.trainedContext > 0
                      ? m.trainedContext.toLocaleString()
                      : t('aiLocalMetaUnknown')}
                  </dd>
                </div>
                <div>
                  <dt>{t('aiLocalMetaChatFormat')}</dt>
                  <dd>{m.format || t('aiLocalMetaUnknown')}</dd>
                </div>
                <div>
                  <dt>{t('aiLocalMetaProjector')}</dt>
                  <dd>{m.projectorPath || '—'}</dd>
                </div>
              </dl>

              <div className="ai-custom__projector">
                {m.projectorPath ? (
                  <>
                    <span className="asm-mono">{m.projectorPath}</span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      data-testid={`settings-ai-local-custom-${m.id}-detach-mmproj`}
                      onClick={() => void handleDetachProjector(m.id)}
                    >
                      {t('aiLocalDetachProjector')}
                    </Button>
                  </>
                ) : (
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={!native}
                    data-testid={`settings-ai-local-custom-${m.id}-attach-mmproj`}
                    onClick={() => void handleAttachProjector(m.id)}
                  >
                    {t('aiLocalAttachProjector')}
                  </Button>
                )}
              </div>
            </div>
          );
        })}

        {inspectingCustom ? (
          <div
            className="acp-target-status"
            role="status"
            data-testid="settings-ai-local-custom-inspecting"
          >
            <Spinner size={14} />
            <span>{t('aiLocalCustomInspecting')}</span>
          </div>
        ) : null}

        {customError ? (
          <div
            className="sp-inline-error"
            role="alert"
            data-testid="settings-ai-local-custom-error"
          >
            <CircleAlert size={13} aria-hidden="true" />
            <span>{customError}</span>
          </div>
        ) : null}

        <div>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={!native || inspectingCustom}
            data-testid="settings-ai-local-custom-add"
            onClick={() => void handleAddCustom()}
          >
            {t('aiLocalCustomAdd')}
          </Button>
        </div>
      </SettingsCard>
    </div>
  );
}
