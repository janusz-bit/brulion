import {
  Clock,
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
import {
  extVmApproveEphemeral,
  extVmList,
  extVmRejectEphemeral,
  isTauriRuntime,
  type ExtensionApprovalReviewResult,
  type PendingEphemeralApprovalDto,
} from '@/rpc';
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

function formatByteLen(bytes: number): string {
  const safe = Math.max(0, Math.round(bytes));
  if (safe < 1024) return `${safe} B`;
  return `${(safe / 1024).toFixed(1)} KB`;
}

function formatWasmSize(rows: DiffRow[]): string {
  let b64Chars = 0;
  for (const r of rows) {
    b64Chars += r.text.replace(/\s+/g, '').length;
  }
  const approxBytes = Math.max(0, Math.round((b64Chars * 3) / 4));
  return formatByteLen(approxBytes);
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

function EphemeralApprovalDialog({ pending }: { pending: PendingEphemeralApprovalDto }) {
  const { t, language } = useI18n();
  const closeExtensionApproval = useAppStore((s) => s.closeExtensionApproval);
  const openEphemeralPluginApproval = useAppStore((s) => s.openEphemeralPluginApproval);
  const loadExtensions = useAppStore((s) => s.loadExtensions);
  const pushToast = useAppStore((s) => s.pushToast);

  const [stale, setStale] = useState(false);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const cancelBtnRef = useRef<HTMLButtonElement | null>(null);

  useEffect(() => {
    setStale(false);
    setError(null);
    window.setTimeout(() => cancelBtnRef.current?.focus(), 20);
  }, [pending.id, pending.sha256]);

  const handleRefresh = async () => {
    setError(null);
    try {
      const list = await extVmList(language);
      const latest = (list.pendingEphemeral ?? []).find((item) => item.id === pending.id);
      if (latest) {
        setStale(false);
        openEphemeralPluginApproval(latest);
      } else {
        setError(t('extEphemeralNotFound'));
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleApprove = async () => {
    if (stale || running) return;
    setRunning(true);
    setError(null);
    try {
      const res = await extVmApproveEphemeral(pending.id, pending.sha256);
      if (res.outcome === 'changed') {
        setStale(true);
        return;
      }
      if (!res.ok || res.outcome !== 'ok') {
        setError(
          res.error ||
            res.message ||
            t('extEphemeralApproveFailed', { message: res.outcome }),
        );
        return;
      }
      await loadExtensions();
      pushToast({
        id: `ext-ephemeral-approve-${Date.now()}`,
        message: res.message || t('extEphemeralApprovedToast', { name: pending.title || pending.id }),
        tone: 'success',
      });
      closeExtensionApproval();
    } catch (err) {
      setError(
        t('extEphemeralApproveFailed', {
          message: err instanceof Error ? err.message : String(err),
        }),
      );
    } finally {
      setRunning(false);
    }
  };

  const handleReject = async () => {
    if (running) return;
    setRunning(true);
    setError(null);
    try {
      await extVmRejectEphemeral(pending.id);
      await loadExtensions();
      pushToast({
        id: `ext-ephemeral-reject-${Date.now()}`,
        message: t('extEphemeralRejectedToast', { name: pending.title || pending.id }),
        tone: 'neutral',
      });
      closeExtensionApproval();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setRunning(false);
    }
  };

  const surfaceCategories: Array<{ key: string; label: string; items: string[] }> = [
    {
      key: 'commands',
      label: t('extEphemeralCatCommands'),
      items: pending.commands.map((c) => (c.label && c.label !== c.id ? `${c.label} (${c.id})` : c.id)),
    },
    {
      key: 'views',
      label: t('extEphemeralCatViews'),
      items: pending.views.map((v) => (v.title && v.title !== v.id ? `${v.title} (${v.id})` : v.id)),
    },
    { key: 'slots', label: t('extEphemeralCatSlots'), items: pending.contributions },
    { key: 'decorators', label: t('extEphemeralCatDecorators'), items: pending.decorators },
    { key: 'toolsets', label: t('extEphemeralCatToolsets'), items: pending.toolsetIds },
    { key: 'seams', label: t('extEphemeralCatSeams'), items: pending.seamKeys },
    { key: 'middleware', label: t('extEphemeralCatMiddleware'), items: pending.middleware },
  ].filter((cat) => cat.items.length > 0);

  const shortSha = pending.sha256.slice(0, 12);

  return (
    <Modal
      open
      onClose={closeExtensionApproval}
      ariaLabel={t('extEphemeralAria')}
      role="alertdialog"
      className="m9b-approval"
    >
      <div
        data-testid="ext-approval"
        data-approval-kind="ephemeral"
        className="m9b-approval__inner"
      >
        <div className="b-modal-header">
          <div>
            <h2 className="m9b-dialog-title" data-tone="warn">
              <ShieldAlert size={20} />
              <span>{t('extEphemeralTitle', { name: pending.title || pending.id })}</span>
            </h2>
            <p className="m9b-dialog-sub">
              <code>{pending.id}</code>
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
          <div
            className="m9b-callout"
            data-kind="ephemeral"
            data-testid="ext-ephemeral-session-callout"
          >
            <Clock size={16} />
            <span>{t('extEphemeralSessionOnly')}</span>
          </div>

          {stale ? (
            <div
              id="ext-approval-stale-banner"
              className="m9b-banner"
              role="alert"
              data-testid="ext-approval-stale"
            >
              <TriangleAlert size={15} />
              <span className="m9b-banner__text">{t('extEphemeralStale')}</span>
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

          <div
            className="m9b-perms"
            style={{ flexWrap: 'wrap' }}
            data-testid="ext-ephemeral-meta"
          >
            {pending.who ? (
              <Badge kind="agent" data-testid="ext-ephemeral-who">
                {t('extensionsLiveFrom', { who: pending.who })}
              </Badge>
            ) : null}
            <Badge kind="neutral" data-testid="ext-ephemeral-lang">
              {pending.sourceLang}
            </Badge>
            <Badge kind="neutral" data-testid="ext-ephemeral-abi">
              {t('extAbiVersionBadge', { version: pending.abiVersion })}
            </Badge>
            <Badge kind="neutral" data-testid="ext-ephemeral-size">
              {formatByteLen(pending.byteLen)}
            </Badge>
            {shortSha ? (
              <Badge kind="neutral" data-testid="ext-ephemeral-sha">
                <code>{shortSha}</code>
              </Badge>
            ) : null}
          </div>

          <div className="m9b-perms" data-testid="ext-approval-perms">
            <span className="m9b-perms__label">{t('extReviewPerms')}</span>
            <div className="m9b-perms__list">
              {pending.permissions.length === 0 ? (
                <span className="sp-hint">{t('extReviewPermsNone')}</span>
              ) : (
                pending.permissions.map((perm) => (
                  <Badge
                    key={perm}
                    kind="warning"
                    data-testid={`ext-approval-perm-${perm}`}
                  >
                    <ShieldCheck size={12} />
                    <span>{perm}</span>
                  </Badge>
                ))
              )}
            </div>
          </div>

          <div className="m9b-perms" data-testid="ext-ephemeral-declared-caps">
            <span className="m9b-perms__label">{t('extEphemeralDeclaredCaps')}</span>
            <div className="m9b-perms__list">
              {pending.declaredCaps.length === 0 ? (
                <span className="sp-hint">{t('extEphemeralNone')}</span>
              ) : (
                pending.declaredCaps.map((cap) => (
                  <Badge
                    key={cap}
                    kind="neutral"
                    data-testid={`ext-ephemeral-cap-${cap}`}
                  >
                    {cap}
                  </Badge>
                ))
              )}
            </div>
          </div>
        </div>

        <div
          className="m9b-diff"
          role="region"
          aria-label={t('extEphemeralSummaryAria')}
          // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- scrollable region must be keyboard-reachable (WCAG 2.1.1)
          tabIndex={0}
          data-testid="ext-ephemeral-summary"
        >
          <div className="m9b-diff__head">
            <span>{t('extEphemeralSummaryHeading')}</span>
            <code>{pending.id}</code>
          </div>
          <div
            style={{
              display: 'flex',
              flexDirection: 'column',
              gap: 'var(--brulion-space-2)',
              padding: 'var(--brulion-space-3)',
            }}
          >
            {surfaceCategories.length === 0 ? (
              <span className="sp-hint">{t('extEphemeralSummaryEmpty')}</span>
            ) : (
              surfaceCategories.map((cat) => (
                <div
                  key={cat.key}
                  className="m9b-perms"
                  style={{ flexWrap: 'wrap' }}
                  data-testid={`ext-ephemeral-cat-${cat.key}`}
                >
                  <span className="m9b-perms__label">{cat.label}</span>
                  <div className="m9b-perms__list" style={{ flexWrap: 'wrap' }}>
                    {cat.items.map((item) => (
                      <Badge key={`${cat.key}-${item}`} kind="neutral">
                        {item}
                      </Badge>
                    ))}
                  </div>
                </div>
              ))
            )}
          </div>
        </div>

        {error ? (
          <div className="m9b-approval__info" style={{ paddingTop: 'var(--brulion-space-2)' }}>
            <div className="sp-inline-error" role="alert">
              <span>{error}</span>
            </div>
          </div>
        ) : null}

        <div className="m9b-modal-foot m9b-modal-foot--split">
          <span className="m9b-actions__spacer" />
          <Button
            ref={cancelBtnRef}
            variant="ghost"
            size="sm"
            disabled={running}
            onClick={() => void handleReject()}
            data-testid="ext-approval-cancel"
          >
            {t('extEphemeralReject')}
          </Button>
          <Button
            variant="primary"
            size="sm"
            disabled={stale || running}
            aria-describedby={stale ? 'ext-approval-stale-banner' : undefined}
            onClick={() => void handleApprove()}
            data-testid="ext-approval-run"
          >
            {running ? <Spinner size={14} /> : null}
            <span>{t('extEphemeralRun')}</span>
          </Button>
        </div>
      </div>
    </Modal>
  );
}

export function ShellExtensionApproval() {
  const target = useAppStore((s) => s.extensionApprovalTarget);
  if (!target) return null;
  if (target.kind === 'ephemeral') {
    return <EphemeralApprovalDialog pending={target.pending} />;
  }
  return <VaultExtensionApprovalDialog target={target} />;
}

function VaultExtensionApprovalDialog({
  target,
}: {
  target: { kind: 'vault'; extensionId: string; path?: string };
}) {
  const { t, tp, language } = useI18n();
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
    if (!client) return;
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
  }, [client, target.extensionId, target.path]);

  useEffect(() => {
    void loadReview();
    window.setTimeout(() => cancelBtnRef.current?.focus(), 20);
  }, [loadReview]);

  const handleRefresh = async () => {
    await loadReview();
    if (diffRef.current) {
      diffRef.current.scrollTop = 0;
      diffRef.current.focus();
    }
  };

  // Luau of the notebook needs the app's VM: the browser edition can show it, not run it.
  const runsHere = isTauriRuntime() || !isLuauOfNotebook(target.extensionId);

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
