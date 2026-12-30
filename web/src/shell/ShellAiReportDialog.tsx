import { Check, CircleAlert, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Badge, Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { aiBuildReport, openExternalUrl, type AiBuildReportResultDto } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { DiscardConfirm, useDiscardConfirm } from './useDiscardConfirm';

const REPORT_REASONS = [
  { id: 'offensive', labelKey: 'aiReportReasonOffensive' as const },
  { id: 'sexual', labelKey: 'aiReportReasonSexual' as const },
  { id: 'violent', labelKey: 'aiReportReasonViolent' as const },
  { id: 'harassment', labelKey: 'aiReportReasonHarassment' as const },
  { id: 'false', labelKey: 'aiReportReasonFalse' as const },
  { id: 'other', labelKey: 'aiReportReasonOther' as const },
];

export function ShellAiReportDialog() {
  const { t, tp } = useI18n();
  const target = useAppStore((s) => s.aiReportTarget);
  const closeDialog = useAppStore((s) => s.closeAiReportDialog);

  const [reason, setReason] = useState<string>('');
  const [comment, setComment] = useState('');
  const [includePrompt, setIncludePrompt] = useState(true);
  const [includeMeta, setIncludeMeta] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [preview, setPreview] = useState<AiBuildReportResultDto | null>(null);
  const firstReasonRef = useRef<HTMLInputElement | null>(null);
  const commentRef = useRef<HTMLTextAreaElement | null>(null);

  const defaultIncludePrompt = Boolean(target?.promptText);
  const isDirty =
    Boolean(target) &&
    (comment.trim().length > 0 ||
      reason !== '' ||
      includePrompt !== defaultIncludePrompt ||
      !includeMeta);

  const discard = useDiscardConfirm({
    dirty: isDirty,
    open: Boolean(target),
    busy: submitting,
    formLabel: t('aiReportTitle'),
    fallbackFocusRef: commentRef,
    onDiscard: closeDialog,
  });
  const resetDiscard = discard.reset;

  useEffect(() => {
    if (!target) return;
    setReason('');
    setComment('');
    setIncludePrompt(Boolean(target.promptText));
    setIncludeMeta(true);
    setError(null);
    setCopied(false);
    setSubmitting(false);
    resetDiscard();
    requestAnimationFrame(() => firstReasonRef.current?.focus());
  }, [target, resetDiscard]);

  useEffect(() => {
    if (!target) return;
    let cancelled = false;
    void aiBuildReport({
      reason: reason || 'other',
      comment,
      response: target.responseText,
      question: includePrompt ? target.promptText ?? '' : '',
      placeCode: target.placeCode ?? 'chat',
      modelOverride: includeMeta ? target.modelName ?? '' : 'redacted',
    })
      .then((res) => {
        if (!cancelled) setPreview(res);
      })
      .catch(() => {
        if (!cancelled) setPreview(null);
      });
    return () => {
      cancelled = true;
    };
  }, [target, reason, comment, includePrompt, includeMeta]);

  const validateReason = (): boolean => {
    if (!reason) {
      setError(t('aiReportReasonRequired'));
      firstReasonRef.current?.focus();
      return false;
    }
    setError(null);
    return true;
  };

  const handleOpenGithub = async () => {
    if (submitting || !validateReason() || !preview) return;
    setSubmitting(true);
    try {
      await openExternalUrl(preview.githubUrl);
      discard.reset();
      closeDialog();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleSendEmail = async () => {
    if (submitting || !validateReason() || !preview) return;
    setSubmitting(true);
    try {
      await openExternalUrl(preview.mailtoUrl);
      discard.reset();
      closeDialog();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleCopyText = async () => {
    if (!validateReason() || !preview) return;
    if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
      setCopied(false);
      return;
    }
    try {
      await navigator.clipboard.writeText(preview.body);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  };

  if (!target) return null;

  const charCount = preview?.body.length ?? 0;

  return (
    <Modal
      open={Boolean(target)}
      onClose={discard.requestClose}
      onEscape={discard.handleEscape}
      ariaLabel={t('aiReportTitle')}
      className="ai-report"
    >
      <div
        role="presentation"
        data-testid="ai-report-dialog"
        onKeyDown={(e) => {
          if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
            e.preventDefault();
            void handleOpenGithub();
          }
        }}
      >
        <header className="b-modal-header">
          <h2 id="ai-report-title" className="b-modal-title">
            {t('aiReportTitle')}
          </h2>
          <Button
            type="button"
            variant="icon"
            size="sm"
            aria-label={t('close')}
            data-testid="ai-report-close"
            icon={<X size={16} />}
            onClick={discard.requestClose}
          />
        </header>

        <div className="ai-report__body">
          <p className="ai-report__intro">{t('aiReportIntro')}</p>

          <fieldset
            className="ai-report__reasons"
            role="radiogroup"
            aria-required="true"
          >
            <legend>{t('aiReportReasonLabel')}</legend>
            {REPORT_REASONS.map((item, idx) => (
              <label key={item.id} className="ai-report__reason">
                <input
                  ref={idx === 0 ? firstReasonRef : undefined}
                  type="radio"
                  name="ai-report-reason"
                  value={item.id}
                  checked={reason === item.id}
                  data-testid={`ai-report-reason-${item.id}`}
                  onChange={() => {
                    setReason(item.id);
                    if (error) setError(null);
                  }}
                />
                <span>{t(item.labelKey)}</span>
              </label>
            ))}
          </fieldset>

          <label className="ai-report__field">
            <span>{t('aiReportComment')}</span>
            <textarea
              ref={commentRef}
              className="b-field"
              maxLength={2000}
              value={comment}
              placeholder={t('aiReportCommentPlaceholder')}
              data-testid="ai-report-comment"
              onChange={(e) => setComment(e.target.value)}
            />
          </label>

          <div className="ai-report__checks">
            {target.promptText ? (
              <label className="sp-check">
                <input
                  type="checkbox"
                  checked={includePrompt}
                  data-testid="ai-report-include-prompt"
                  onChange={(e) => setIncludePrompt(e.target.checked)}
                />
                <span>{t('aiReportIncludePrompt')}</span>
              </label>
            ) : null}
            <label className="sp-check">
              <input
                type="checkbox"
                checked={includeMeta}
                data-testid="ai-report-include-meta"
                onChange={(e) => setIncludeMeta(e.target.checked)}
              />
              <span>{t('aiReportIncludeMeta')}</span>
            </label>
          </div>

          <details className="ai-report__preview" data-testid="ai-report-preview">
            <summary>
              <span>{t('aiReportPreview')}</span>
              {preview?.cut ? (
                <Badge kind="warning" data-testid="ai-report-truncated">
                  {t('aiReportTruncated')}
                </Badge>
              ) : null}
              <span className="ai-report__chars">
                {tp('aiReportChars', charCount)}
              </span>
            </summary>
            <pre
              className="ai-report__md"
              // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
              tabIndex={0}
              data-testid="ai-report-markdown"
            >
              {preview?.body ?? ''}
            </pre>
            {preview?.cut ? (
              <p className="sp-hint">{t('aiReportTruncatedHint')}</p>
            ) : null}
          </details>

          {error ? (
            <p className="sp-inline-error" role="alert" data-testid="ai-report-error">
              <CircleAlert size={13} aria-hidden="true" />
              <span>{error}</span>
            </p>
          ) : null}
        </div>

        <footer className="ai-report__actions">
          {discard.confirming ? (
            <DiscardConfirm
              discard={discard}
              busy={submitting}
              testId="ai-report-discard-confirm"
              keepTestId="ai-report-discard-keep"
              confirmTestId="ai-report-discard-btn"
            />
          ) : (
            <>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="ai-report-copy"
                onClick={() => void handleCopyText()}
              >
                {copied ? (
                  <>
                    <Check size={13} aria-hidden="true" />
                    <span>{t('aiReportCopied')}</span>
                  </>
                ) : (
                  t('aiReportCopy')
                )}
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="sm"
                data-testid="ai-report-email"
                onClick={() => void handleSendEmail()}
              >
                {t('aiReportSendEmail')}
              </Button>
              <Button
                type="button"
                variant="primary"
                size="sm"
                data-testid="ai-report-github"
                onClick={() => void handleOpenGithub()}
              >
                {t('aiReportOpenGithub')}
              </Button>
            </>
          )}
        </footer>
      </div>
    </Modal>
  );
}
