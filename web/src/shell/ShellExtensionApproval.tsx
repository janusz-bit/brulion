import {
  FileCode2,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  TriangleAlert,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Badge, Button, Modal, SegmentedControl, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { ExtensionApprovalReviewResult } from '@/rpc';
import { useAppStore } from '@/store/appStore';

export function ShellExtensionApproval() {
  const { t } = useI18n();
  const target = useAppStore((s) => s.extensionApprovalTarget);
  const closeExtensionApproval = useAppStore((s) => s.closeExtensionApproval);
  const client = useAppStore((s) => s.client);
  const loadExtensions = useAppStore((s) => s.loadExtensions);
  const pushToast = useAppStore((s) => s.pushToast);

  const [review, setReview] = useState<ExtensionApprovalReviewResult | null>(null);
  const [stale, setStale] = useState(false);
  const [diffMode, setDiffMode] = useState<'changes' | 'whole'>('changes');
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const cancelBtnRef = useRef<HTMLButtonElement | null>(null);
  const diffRef = useRef<HTMLDivElement | null>(null);

  const loadReview = useCallback(async () => {
    if (!client || !target) return;
    setError(null);
    setReview(null);
    try {
      const res = await client.call('extensions.approvalReview', {
        id: target.extensionId,
        ...(target.path ? { path: target.path } : {}),
      });
      setReview(res);
      setStale(false);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [client, target]);

  useEffect(() => {
    if (!target) return;
    void loadReview();
    window.setTimeout(() => cancelBtnRef.current?.focus(), 20);
  }, [target, loadReview]);

  const handleRefresh = async () => {
    await loadReview();
    if (diffRef.current) {
      diffRef.current.scrollTop = 0;
      diffRef.current.focus();
    }
  };

  const handleApprove = async () => {
    if (!client || !review || stale || running) return;
    setRunning(true);
    setError(null);
    try {
      const res = await client.call('extensions.approveVersion', {
        id: review.id,
        path: review.path,
        expectedHash: review.hash,
      });
      if (res.outcome === 'changed') {
        setStale(true);
        return;
      }
      if (res.outcome === 'ok') {
        pushToast({ id: `ext-approve-${Date.now()}`, message: res.message, tone: 'success' });
        await loadExtensions();
        closeExtensionApproval();
      } else {
        setError(res.message);
      }
    } catch (err) {
      setError(t('extReviewFailed', { message: err instanceof Error ? err.message : String(err) }));
    } finally {
      setRunning(false);
    }
  };

  const visibleLines = useMemo(() => {
    if (!review) return [];
    if (diffMode === 'whole' || !review.before) return review.diffLines;
    const changed = review.diffLines.filter((l) => l.kind !== 'context');
    return changed.length > 0 ? review.diffLines : review.diffLines;
  }, [review, diffMode]);

  if (!target) return null;

  const summaryKind = review
    ? review.builtin
      ? 'replacesBuiltin'
      : review.before
        ? 'modified'
        : 'new'
    : 'new';

  return (
    <Modal
      open
      onClose={closeExtensionApproval}
      ariaLabel={t('extReviewAria')}
      role="alertdialog"
      className="m9b-approval"
    >
      <div
        data-testid="ext-approval"
        style={{ display: 'flex', flexDirection: 'column', height: '100%' }}
      >
        <div className="b-modal-header">
          <div>
            <h2 className="m9b-dialog-title" data-tone="warn">
              <ShieldAlert size={20} />
              <span>{t('extReviewTitle', { name: review?.title ?? target.extensionId })}</span>
            </h2>
            <p className="m9b-dialog-sub">
              <code>{review?.path ?? target.path ?? target.extensionId}</code>
            </p>
          </div>
          <Button
            variant="icon"
            size="sm"
            aria-label={t('commonCancel')}
            onClick={closeExtensionApproval}
          >
            <X size={16} />
          </Button>
        </div>

        <div className="m9b-approval__info">
          {review ? (
            <div
              className="m9b-callout"
              data-kind={summaryKind}
              data-testid="ext-approval-summary"
            >
              {summaryKind === 'replacesBuiltin' ? (
                <TriangleAlert size={16} />
              ) : (
                <FileCode2 size={16} />
              )}
              <span>
                {summaryKind === 'replacesBuiltin'
                  ? t('extReviewReplaces', { name: review.builtin })
                  : summaryKind === 'modified'
                    ? t('extReviewModified')
                    : t('extReviewNew')}
              </span>
              {summaryKind === 'modified' ? (
                <>
                  <span className="m9b-callout__stat m9b-callout__stat--add">
                    +{review.added}
                  </span>
                  <span className="m9b-callout__stat m9b-callout__stat--del">
                    −{review.removed}
                  </span>
                </>
              ) : null}
            </div>
          ) : null}

          {stale ? (
            <div
              id="ext-approval-stale-banner"
              className="m9b-banner"
              role="alert"
              data-testid="ext-approval-stale"
            >
              <TriangleAlert size={15} />
              <span className="m9b-banner__text">{t('extReviewStale')}</span>
              <Button
                variant="secondary"
                size="sm"
                onClick={() => void handleRefresh()}
                data-testid="ext-approval-refresh"
              >
                <RefreshCw size={13} />
                <span>{t('extReviewShowNew')}</span>
              </Button>
            </div>
          ) : null}

          <div className="m9b-perms" data-testid="ext-approval-perms">
            <span className="m9b-perms__label">{t('extReviewPerms')}</span>
            <div className="m9b-perms__list">
              {!review || review.permissions.length === 0 ? (
                <span className="sp-hint">{t('extReviewPermsNone')}</span>
              ) : (
                review.permissions.map((perm) => {
                  const isNew = review.newPermissions.includes(perm);
                  return (
                    <Badge
                      key={perm}
                      kind={isNew ? 'warning' : 'neutral'}
                      data-testid={`ext-approval-perm-${perm}`}
                    >
                      <ShieldCheck size={12} />
                      <span>
                        {perm}
                        {isNew ? ` · ${t('extReviewPermNew')}` : ''}
                      </span>
                    </Badge>
                  );
                })
              )}
            </div>
          </div>
        </div>

        <div
          ref={diffRef}
          className="m9b-diff"
          role="region"
          aria-label={t('extReviewDiffAria')}
          data-single={review && !review.before ? 'true' : 'false'}
          tabIndex={0}
          data-testid="ext-approval-diff"
        >
          <div className="m9b-diff__head">
            <span>{review?.path ?? target.extensionId}</span>
            <SegmentedControl
              value={diffMode}
              onChange={(v) => setDiffMode(v as 'changes' | 'whole')}
              ariaLabel={t('extReviewDiffAria')}
              testIdPrefix="ext-approval-diff-mode"
              options={[
                { value: 'changes', label: t('extReviewDiffChanges') },
                { value: 'whole', label: t('extReviewDiffWhole') },
              ]}
            />
          </div>

          {!review && !error ? (
            <div className="m9b-diff__loading">
              <Spinner size={18} />
              <span>{t('extReviewLoading')}</span>
            </div>
          ) : (
            <div className="m9b-diff__rows">
              {visibleLines.map((row, idx) => {
                const isAdd = row.kind === 'add' && review?.before;
                const isDel = row.kind === 'remove';
                return (
                  <div
                    key={`${idx}-${row.oldLine ?? 0}-${row.newLine ?? 0}`}
                    className={`m9b-diff__row ${isAdd ? 'm9b-diff__row--add' : isDel ? 'm9b-diff__row--del' : ''}`.trim()}
                  >
                    {review?.before ? (
                      <span className="m9b-diff__no m9b-diff__no--old">
                        {row.oldLine ?? ''}
                      </span>
                    ) : null}
                    <span className="m9b-diff__no">{row.newLine ?? ''}</span>
                    <span
                      className="m9b-diff__sign"
                      aria-label={
                        isAdd
                          ? t('extReviewLineAdded')
                          : isDel
                            ? t('extReviewLineRemoved')
                            : undefined
                      }
                    >
                      {isAdd ? '+' : isDel ? '−' : ' '}
                    </span>
                    <span className="m9b-diff__code">{row.text}</span>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {error ? (
          <div className="m9b-approval__info" style={{ paddingTop: 8 }}>
            <div className="sp-inline-error">
              <span>{error}</span>
              <Button variant="ghost" size="sm" onClick={() => void loadReview()}>
                {t('commonRetry')}
              </Button>
            </div>
          </div>
        ) : null}

        <div className="m9b-modal-foot m9b-modal-foot--split">
          <span className="m9b-actions__spacer" />
          <Button
            ref={cancelBtnRef}
            variant="ghost"
            size="sm"
            onClick={closeExtensionApproval}
            data-testid="ext-approval-cancel"
          >
            {t('commonCancel')}
          </Button>
          <Button
            variant="primary"
            size="sm"
            disabled={!review || stale || running}
            aria-describedby={stale ? 'ext-approval-stale-banner' : undefined}
            onClick={() => void handleApprove()}
            data-testid="ext-approval-run"
          >
            {running ? <Spinner size={14} /> : null}
            <span>{t('extReviewRun')}</span>
          </Button>
        </div>
      </div>
    </Modal>
  );
}
