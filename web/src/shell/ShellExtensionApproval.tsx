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
import { extVmList, isTauriRuntime, type ExtensionApprovalReviewResult } from '@/rpc';
import { isLuauOfNotebook } from '@/shell/destinations';
import { useAppStore } from '@/store/appStore';

type DiffRow = ExtensionApprovalReviewResult['diffLines'][number];

type ApprovalPreviewEntry =
  | { kind: 'line'; row: DiffRow; key: string }
  | {
      kind: 'wasmBlock';
      id: string;
      headerRow?: DiffRow;
      footerRow?: DiffRow;
      bodyRows: DiffRow[];
      sizeLabel: string;
      lineCount: number;
    };

const WASM_FENCE_OPEN_RE = /^\s*(```|~~~)\s*wasm(?:\+[a-z0-9+_-]+)?(?:\s.*)?$/i;
const PURE_BASE64_LINE_RE = /^[A-Za-z0-9+/=]{40,}$/;

function formatWasmSize(rows: DiffRow[]): string {
  let b64Chars = 0;
  for (const r of rows) {
    b64Chars += r.text.replace(/\s+/g, '').length;
  }
  const approxBytes = Math.max(0, Math.round((b64Chars * 3) / 4));
  if (approxBytes < 1024) return `${approxBytes} B`;
  return `${(approxBytes / 1024).toFixed(1)} KB`;
}

export function buildApprovalPreviewEntries(lines: DiffRow[]): ApprovalPreviewEntry[] {
  const out: ApprovalPreviewEntry[] = [];
  let blockIdx = 0;
  let i = 0;

  while (i < lines.length) {
    const row = lines[i]!;
    const openMatch = WASM_FENCE_OPEN_RE.exec(row.text);
    if (openMatch) {
      const fence = openMatch[1]!;
      const closeRe = new RegExp(`^\\s*${fence}\\s*$`);
      const bodyRows: DiffRow[] = [];
      let j = i + 1;
      let footerRow: DiffRow | undefined;
      while (j < lines.length) {
        if (closeRe.test(lines[j]!.text)) {
          footerRow = lines[j];
          j += 1;
          break;
        }
        bodyRows.push(lines[j]!);
        j += 1;
      }
      if (bodyRows.length > 0) {
        out.push({
          kind: 'wasmBlock',
          id: `wasm-block-${blockIdx++}`,
          headerRow: row,
          footerRow,
          bodyRows,
          sizeLabel: formatWasmSize(bodyRows),
          lineCount: bodyRows.length,
        });
        i = j;
        continue;
      }
    }

    // Also collapse long unfenced base64 runs (e.g. when "Changes only" filters out the unchanged
    // opening ```wasm+gzip fence line).
    if (PURE_BASE64_LINE_RE.test(row.text.trim())) {
      let j = i;
      while (j < lines.length && PURE_BASE64_LINE_RE.test(lines[j]!.text.trim())) {
        j += 1;
      }
      if (j - i >= 8) {
        const bodyRows = lines.slice(i, j);
        out.push({
          kind: 'wasmBlock',
          id: `wasm-block-${blockIdx++}`,
          bodyRows,
          sizeLabel: formatWasmSize(bodyRows),
          lineCount: bodyRows.length,
        });
        i = j;
        continue;
      }
    }

    out.push({
      kind: 'line',
      row,
      key: `${i}-${row.oldLine ?? 0}-${row.newLine ?? 0}`,
    });
    i += 1;
  }

  return out;
}

export function ShellExtensionApproval() {
  const { t, tp, language } = useI18n();
  const target = useAppStore((s) => s.extensionApprovalTarget);
  const closeExtensionApproval = useAppStore((s) => s.closeExtensionApproval);
  const client = useAppStore((s) => s.client);
  const loadExtensions = useAppStore((s) => s.loadExtensions);
  const pushToast = useAppStore((s) => s.pushToast);

  const [review, setReview] = useState<ExtensionApprovalReviewResult | null>(null);
  const [stale, setStale] = useState(false);
  const [diffMode, setDiffMode] = useState<'changes' | 'whole'>('changes');
  const [expandedWasmBlocks, setExpandedWasmBlocks] = useState<Record<string, boolean>>({});
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const cancelBtnRef = useRef<HTMLButtonElement | null>(null);
  const diffRef = useRef<HTMLDivElement | null>(null);

  const loadReview = useCallback(async () => {
    if (!client || !target) return;
    setError(null);
    setReview(null);
    setExpandedWasmBlocks({});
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

  // Luau of the notebook needs the app's VM: the browser edition can show it, not run it.
  const runsHere = isTauriRuntime() || !isLuauOfNotebook(target?.extensionId ?? '');

  // One request approves the version shown and switches the extension on, so that nothing but
  // what was read here can start: its hash is compared with the files both times.
  const handleApprove = async () => {
    if (!client || !review || stale || running || !runsHere) return;
    setRunning(true);
    setError(null);
    try {
      const res = await client.call('extensions.approveVersion', {
        id: review.id,
        path: review.path,
        expectedHash: review.hash,
        enable: true,
      });
      if (res.outcome === 'changed') {
        setStale(true);
        return;
      }
      if (res.outcome !== 'ok') {
        // Not found, or approved and not switched on: which of the two, the message says.
        setError(res.message);
        await loadExtensions();
        return;
      }
      await loadExtensions();
      // On now — whether its code also starts, the VM says.
      const loadError = isTauriRuntime()
        ? (await extVmList(language)).extensions.find((ext) => ext.id === review.id)?.errors[0]
        : undefined;
      if (loadError) {
        pushToast({
          id: `ext-approve-${Date.now()}`,
          message: t('extReviewDoesNotLoad', { name: review.title, error: loadError }),
          tone: 'danger',
        });
      } else {
        pushToast({ id: `ext-approve-${Date.now()}`, message: res.message, tone: 'success' });
      }
      closeExtensionApproval();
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
    return changed.length > 0 ? changed : review.diffLines;
  }, [review, diffMode]);

  const previewEntries = useMemo(() => buildApprovalPreviewEntries(visibleLines), [visibleLines]);

  const renderDiffRow = (row: DiffRow, key: string) => {
    const isAdd = row.kind === 'add' && review?.before;
    const isDel = row.kind === 'remove';
    return (
      <div
        key={key}
        className={`m9b-diff__row ${isAdd ? 'm9b-diff__row--add' : isDel ? 'm9b-diff__row--del' : ''}`.trim()}
      >
        {review?.before ? (
          <span className="m9b-diff__no m9b-diff__no--old">{row.oldLine ?? ''}</span>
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
  };

  if (!target) return null;

  const summaryKind = review
    ? review.builtin
      ? 'replacesBuiltin'
      : review.before
        ? 'modified'
        : review.approvedCodeGone
          ? 'modifiedWhole'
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
        className="m9b-approval__inner"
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
                    : summaryKind === 'modifiedWhole'
                      ? t('extReviewModifiedWhole')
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

          {runsHere ? null : (
            <div className="m9b-callout" data-kind="new" role="note" data-testid="ext-approval-not-here">
              <FileCode2 size={16} />
              <span>{t('extLuauNotInBrowser')}</span>
            </div>
          )}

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
          // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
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
              {previewEntries.map((entry) => {
                if (entry.kind === 'line') {
                  return renderDiffRow(entry.row, entry.key);
                }
                const showRaw = Boolean(expandedWasmBlocks[entry.id]);
                return (
                  <div key={entry.id} className="m9b-diff__wasm-block">
                    {entry.headerRow ? renderDiffRow(entry.headerRow, `${entry.id}-hdr`) : null}
                    <div
                      className="m9b-diff__wasm-summary"
                      data-testid="ext-approval-wasm-summary"
                    >
                      <span className="m9b-diff__wasm-text">
                        {tp('extReviewWasmSummary', entry.lineCount, { size: entry.sizeLabel })}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        data-testid={`ext-approval-wasm-toggle-${entry.id}`}
                        onClick={() =>
                          setExpandedWasmBlocks((prev) => ({
                            ...prev,
                            [entry.id]: !prev[entry.id],
                          }))
                        }
                      >
                        {showRaw ? t('extReviewWasmHideRaw') : t('extReviewWasmShowRaw')}
                      </Button>
                    </div>
                    {showRaw
                      ? entry.bodyRows.map((bodyRow, bIdx) =>
                          renderDiffRow(
                            bodyRow,
                            `${entry.id}-body-${bIdx}-${bodyRow.oldLine ?? 0}-${bodyRow.newLine ?? 0}`,
                          ),
                        )
                      : null}
                    {entry.footerRow ? renderDiffRow(entry.footerRow, `${entry.id}-ftr`) : null}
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
          {runsHere ? (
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
          ) : null}
        </div>
      </div>
    </Modal>
  );
}
