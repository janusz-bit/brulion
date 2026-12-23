import {
  Check,
  ChevronRight,
  CircleAlert,
  CircleX,
  FilePen,
  FileText,
  Maximize2,
  RefreshCw,
  Search,
  Sparkles,
  Terminal,
  Wrench,
  X,
} from 'lucide-react';
import { useCallback, useEffect, useId, useMemo, useRef, useState, type FormEvent } from 'react';
import { Badge, Button, Kbd, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  normalizeRpcError,
  type AgentDrawingPreview,
  type AgentProposedChange,
  type AgentQuestionCard,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { useAppStore, type ActiveAiToolStep } from '@/store/appStore';

export interface DiffLine {
  kind: 'ctx' | 'add' | 'del';
  sign: '+' | '−' | ' ';
  text: string;
}

export function computeSimpleDiff(before: string, after: string): DiffLine[] {
  const a = before ? before.split('\n') : [];
  const b = after ? after.split('\n') : [];
  const out: DiffLine[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length && a[i] === b[j]) {
    out.push({ kind: 'ctx', sign: ' ', text: a[i]! });
    i += 1;
    j += 1;
  }
  let aEnd = a.length - 1;
  let bEnd = b.length - 1;
  const tail: DiffLine[] = [];
  while (aEnd >= i && bEnd >= j && a[aEnd] === b[bEnd]) {
    tail.unshift({ kind: 'ctx', sign: ' ', text: a[aEnd]! });
    aEnd -= 1;
    bEnd -= 1;
  }
  for (let k = i; k <= aEnd; k += 1) {
    out.push({ kind: 'del', sign: '−', text: a[k]! });
  }
  for (let k = j; k <= bEnd; k += 1) {
    out.push({ kind: 'add', sign: '+', text: b[k]! });
  }
  return [...out, ...tail];
}

const SAFE_SVG_TAGS = new Set([
  'svg',
  'g',
  'path',
  'rect',
  'circle',
  'ellipse',
  'line',
  'polyline',
  'polygon',
  'text',
  'tspan',
  'defs',
  'lineargradient',
  'radialgradient',
  'stop',
  'clippath',
  'mask',
  'pattern',
  'marker',
  'title',
  'desc',
  'symbol',
]);

const URL_ATTR_NAMES = new Set(['href', 'xlink:href', 'src', 'action', 'formaction']);

function isSafeSvgHref(value: string): boolean {
  const trimmed = value.trim();
  // Allow only same-document SVG fragment references (#id) — never external URLs or scripts.
  return /^#[A-Za-z_][\w:.-]*$/.test(trimmed);
}

function isSafeSvgStyle(value: string): boolean {
  const lower = value.toLowerCase();
  if (
    lower.includes('javascript:') ||
    lower.includes('vbscript:') ||
    lower.includes('data:') ||
    lower.includes('expression(') ||
    lower.includes('@import') ||
    /url\s*\(\s*['"]?\s*(?!#)/i.test(value)
  ) {
    return false;
  }
  return true;
}

const SVG_NS = 'http://www.w3.org/2000/svg';
const XLINK_NS = 'http://www.w3.org/1999/xlink';

function sanitizeSvgNode(node: Element): void {
  // Walk every child node, not only `children`: processing instructions, comments and CDATA
  // sections are not elements, and the HTML parser that later reads this markup would end a
  // `<?x … ?>` or `<!--> … -->` at its first `>` and turn the rest into live HTML.
  for (const child of Array.from(node.childNodes)) {
    if (child.nodeType === Node.TEXT_NODE) {
      continue;
    }
    if (child.nodeType === Node.CDATA_SECTION_NODE) {
      // Keep CDATA's characters as plain text, which the serializer escapes (`<` → `&lt;`).
      const doc = node.ownerDocument;
      child.replaceWith(doc.createTextNode(child.textContent ?? ''));
      continue;
    }
    if (child.nodeType !== Node.ELEMENT_NODE) {
      child.remove();
      continue;
    }
    sanitizeSvgElement(child as Element);
  }
}

function sanitizeSvgElement(child: Element): void {
  const tag = child.localName.toLowerCase();
  if (!SAFE_SVG_TAGS.has(tag)) {
    child.remove();
    return;
  }
  for (const attr of Array.from(child.attributes)) {
    const name = attr.name.toLowerCase();
    const val = attr.value;
    if (name.startsWith('on')) {
      child.removeAttribute(attr.name);
      continue;
    }
    if (URL_ATTR_NAMES.has(name)) {
      if (!isSafeSvgHref(val)) {
        child.removeAttribute(attr.name);
      }
      continue;
    }
    if (name === 'style' && !isSafeSvgStyle(val)) {
      child.removeAttribute(attr.name);
      continue;
    }
    if (/javascript\s*:|vbscript\s*:|data\s*:/i.test(val)) {
      child.removeAttribute(attr.name);
    }
  }
  sanitizeSvgNode(child);
}

export function sanitizeSvgMarkup(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed.toLowerCase().startsWith('<svg')) {
    return '';
  }
  if (typeof DOMParser === 'undefined' || typeof XMLSerializer === 'undefined') {
    return '';
  }
  try {
    const parser = new DOMParser();
    const doc = parser.parseFromString(trimmed, 'image/svg+xml');
    if (doc.getElementsByTagName('parsererror').length > 0) {
      return '';
    }
    const root = doc.documentElement;
    if (!root || root.localName.toLowerCase() !== 'svg') {
      return '';
    }
    for (const attr of Array.from(root.attributes)) {
      const name = attr.name.toLowerCase();
      const val = attr.value;
      if (name.startsWith('on')) {
        root.removeAttribute(attr.name);
      } else if (URL_ATTR_NAMES.has(name) && !isSafeSvgHref(val)) {
        root.removeAttribute(attr.name);
      } else if (name === 'style' && !isSafeSvgStyle(val)) {
        root.removeAttribute(attr.name);
      } else if (/javascript\s*:|vbscript\s*:|data\s*:/i.test(val)) {
        root.removeAttribute(attr.name);
      }
    }
    sanitizeSvgNode(root);
    const serialized = new XMLSerializer().serializeToString(root);
    // Text and attribute values are escaped, so markup that still holds a processing
    // instruction, a comment or a CDATA section was not cleaned: refuse it.
    if (/<\?|<!/.test(serialized)) {
      return '';
    }
    return serialized;
  } catch {
    return '';
  }
}

function buildSvgDomNode(source: Node, doc: Document): Node | null {
  if (source.nodeType === Node.TEXT_NODE || source.nodeType === Node.CDATA_SECTION_NODE) {
    return doc.createTextNode(source.textContent ?? '');
  }
  if (source.nodeType !== Node.ELEMENT_NODE) {
    return null;
  }
  const el = source as Element;
  const tag = el.localName.toLowerCase();
  if (!SAFE_SVG_TAGS.has(tag)) {
    return null;
  }
  // Always the SVG namespace (also for drawings without `xmlns`), so nothing here can become an
  // HTML element.
  const out = doc.createElementNS(SVG_NS, el.localName);
  for (const attr of Array.from(el.attributes)) {
    if (attr.name.toLowerCase().startsWith('on')) continue;
    if (attr.namespaceURI === null) {
      out.setAttribute(attr.name, attr.value);
    } else if (attr.namespaceURI === XLINK_NS && attr.localName === 'href') {
      out.setAttributeNS(XLINK_NS, 'xlink:href', attr.value);
    }
  }
  for (const child of Array.from(el.childNodes)) {
    const built = buildSvgDomNode(child, doc);
    if (built) out.appendChild(built);
  }
  return out;
}

/**
 * Builds live SVG DOM nodes from `raw` after `sanitizeSvgMarkup`, without ever handing markup to
 * the HTML parser (`innerHTML`). Returns `null` when nothing safe is left.
 */
export function buildSafeSvgElement(raw: string, doc: Document = document): Element | null {
  const clean = sanitizeSvgMarkup(raw);
  if (!clean) return null;
  try {
    const parsed = new DOMParser().parseFromString(clean, 'image/svg+xml');
    if (parsed.getElementsByTagName('parsererror').length > 0) return null;
    const built = buildSvgDomNode(parsed.documentElement, doc);
    return built instanceof Element ? built : null;
  } catch {
    return null;
  }
}

/** A ref callback that shows the sanitized SVG `raw` as the element's only child. */
export function useSafeSvgMount(raw: string): (host: HTMLElement | null) => void {
  return useCallback(
    (host: HTMLElement | null) => {
      if (!host) return;
      const svg = buildSafeSvgElement(raw, host.ownerDocument);
      if (svg) {
        host.replaceChildren(svg);
      } else {
        host.replaceChildren();
      }
    },
    [raw],
  );
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return (
    tag === 'INPUT' ||
    tag === 'TEXTAREA' ||
    tag === 'SELECT' ||
    target.isContentEditable
  );
}

function inferWorklogIcon(summary: string) {
  const lower = summary.toLowerCase();
  if (/\b(run|exec|bash|shell|cargo|npm|git|pytest|test|terminal|cmd|command)\b/.test(lower)) {
    return Terminal;
  }
  if (/\b(search|grep|find|rg|glob|lookup|query|scan)\b/.test(lower)) {
    return Search;
  }
  if (/\b(edit|write|patch|create|update|modify|save|delete|remove|rename)\b/.test(lower)) {
    return FilePen;
  }
  if (/\b(read|open|view|inspect|list|cat|file|note|page)\b/.test(lower)) {
    return FileText;
  }
  return Wrench;
}

export function ChatWorklog({
  steps,
  streaming,
  startedAtMs,
}: {
  steps: ActiveAiToolStep[];
  streaming: boolean;
  startedAtMs: number;
}) {
  const { t, tp } = useI18n();
  if (steps.length === 0) return null;
  const lastMs = steps.reduce(
    (max, s) => Math.max(max, s.finishedAtMs ?? Date.now()),
    startedAtMs,
  );
  const durSec = Math.max(0.1, (lastMs - startedAtMs) / 1000).toFixed(1);
  const activeStep = steps.find((s) => s.status === 'running') ?? steps[steps.length - 1];
  const SummaryIcon = activeStep ? inferWorklogIcon(activeStep.summary) : Wrench;

  return (
    <details
      className="chat-worklog t3-worklog"
      open={streaming}
      data-testid="chat-worklog"
      data-streaming={streaming ? 'true' : 'false'}
    >
      <summary className="t3-worklog__summary">
        <span className="t3-worklog__lead-icon" aria-hidden="true">
          {streaming ? <Spinner size={12} /> : <SummaryIcon size={13} />}
        </span>
        <span className="t3-worklog__label">
          {t('aiChatWorklog')} ·{' '}
          {tp('aiChatWorklogSummary', steps.length, { duration: `${durSec} s` })}
        </span>
        <ChevronRight size={12} className="chat-worklog__chevron" aria-hidden="true" />
      </summary>
      <ol className="t3-worklog__list">
        {steps.map((step, idx) => {
          const stepSec = Math.max(
            0.1,
            ((step.finishedAtMs ?? Date.now()) - step.startedAtMs) / 1000,
          ).toFixed(1);
          const StepIcon = inferWorklogIcon(step.summary);
          return (
            <li
              key={step.id}
              className="chat-tool t3-worklog__row"
              data-testid={`chat-tool-${idx}`}
              data-status={step.status}
            >
              <span className="chat-tool__icon" aria-hidden="true">
                {step.status === 'running' ? (
                  <Spinner size={12} />
                ) : step.status === 'failed' ? (
                  <CircleX size={13} />
                ) : (
                  <StepIcon size={13} />
                )}
              </span>
              <span className="chat-tool__label">{step.summary}</span>
              <span className="chat-tool__time">{stepSec} s</span>
            </li>
          );
        })}
      </ol>
    </details>
  );
}

/**
 * T3 Code quiet WorkLog row for persisted `msg.workLog` strings (e.g. "Read 4 files · edited 2 files · 12s").
 */
export function ChatWorklogSummary({ workLog }: { workLog?: string }) {
  if (!workLog || workLog.trim().length === 0) return null;
  const rawLines = workLog
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean);
  const segments =
    rawLines.length > 1
      ? rawLines
      : rawLines[0]!
          .split(/\s+·\s+/)
          .map((part) => part.trim())
          .filter(Boolean);

  const durationPattern = /^\d+(?:\.\d+)?\s*(?:ms|s|m|min|sec)$/i;
  const trailingDuration =
    segments.length > 1 && durationPattern.test(segments[segments.length - 1]!)
      ? segments[segments.length - 1]!
      : null;
  const actionSteps = trailingDuration ? segments.slice(0, -1) : segments;
  const headline = actionSteps.join(' · ') || workLog.trim();
  const LeadIcon = inferWorklogIcon(actionSteps[0] ?? headline);

  if (actionSteps.length <= 1) {
    return (
      <div className="t3-worklog t3-worklog--inline" data-testid="chat-worklog-summary">
        <div className="t3-worklog__summary t3-worklog__summary--static">
          <span className="t3-worklog__lead-icon" aria-hidden="true">
            <LeadIcon size={13} />
          </span>
          <span className="t3-worklog__label">{headline}</span>
          {trailingDuration ? <span className="chat-tool__time">{trailingDuration}</span> : null}
        </div>
      </div>
    );
  }

  return (
    <details className="chat-worklog t3-worklog" data-testid="chat-worklog-summary">
      <summary className="t3-worklog__summary">
        <span className="t3-worklog__lead-icon" aria-hidden="true">
          <LeadIcon size={13} />
        </span>
        <span className="t3-worklog__label">{headline}</span>
        {trailingDuration ? <span className="chat-tool__time">{trailingDuration}</span> : null}
        <ChevronRight size={12} className="chat-worklog__chevron" aria-hidden="true" />
      </summary>
      <ol className="t3-worklog__list">
        {actionSteps.map((step, idx) => {
          const StepIcon = inferWorklogIcon(step);
          return (
            <li key={`${idx}-${step}`} className="chat-tool t3-worklog__row" data-status="done">
              <span className="chat-tool__icon" aria-hidden="true">
                <StepIcon size={13} />
              </span>
              <span className="chat-tool__label">{step}</span>
              <span className="chat-tool__time" aria-hidden="true">
                <Check size={11} />
              </span>
            </li>
          );
        })}
      </ol>
    </details>
  );
}

export function ChatThinking({
  thinking,
  streaming,
  durationSec,
}: {
  thinking?: string;
  streaming: boolean;
  durationSec?: number;
}) {
  const { t } = useI18n();
  if (!thinking || thinking.trim().length === 0) return null;
  return (
    <details
      className="chat-thinking t3-thinking"
      open={streaming}
      data-testid="chat-thinking"
      data-streaming={streaming ? 'true' : 'false'}
    >
      <summary className="t3-worklog__summary">
        <span className="t3-worklog__lead-icon" aria-hidden="true">
          {streaming ? (
            <span className="chat-thinking__live" />
          ) : (
            <Sparkles size={13} />
          )}
        </span>
        <span className="t3-worklog__label">
          {streaming
            ? t('aiChatThinking')
            : t('aiChatThought', { duration: `${Math.max(1, Math.round(durationSec ?? 1))} s` })}
        </span>
        <ChevronRight size={12} className="chat-thinking__chevron" aria-hidden="true" />
      </summary>
      <div className="chat-thinking__body">{thinking}</div>
    </details>
  );
}

export function ChatChanges({
  changes,
  streaming = false,
  onOpenPage,
  onApply,
  onReject,
  onApplyAll,
  onDismissAll,
}: {
  changes: AgentProposedChange[];
  streaming?: boolean;
  onOpenPage: (pageId: string) => void;
  /** `options.baseContent`: apply over the note as it is now (after a conflict). */
  onApply: (
    change: AgentProposedChange,
    options?: { baseContent?: string },
  ) => Promise<boolean> | void;
  onReject: (changeId: string) => Promise<void> | void;
  onApplyAll?: () => Promise<void> | void;
  onDismissAll?: () => Promise<void> | void;
}) {
  const { t, tp } = useI18n();
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
  const [applyingIds, setApplyingIds] = useState<Record<string, boolean>>({});
  const [failedIds, setFailedIds] = useState<Record<string, boolean>>({});
  // The note of a proposal changed after it was made: its current text (set by the store when
  // an apply was refused).
  const conflicts = useAppStore((s) => s.aiChangeConflicts);
  const refreshConflict = useAppStore((s) => s.refreshAiChangeConflict);

  if (changes.length === 0) return null;

  const pendingChanges = changes.filter((c) => c.status !== 'applied' && c.status !== 'rejected');
  const appliedCount = changes.filter((c) => c.status === 'applied').length;
  const rejectedCount = changes.filter((c) => c.status === 'rejected').length;

  const handleApplyOne = async (change: AgentProposedChange, baseContent?: string) => {
    setApplyingIds((prev) => ({ ...prev, [change.id]: true }));
    setFailedIds((prev) => ({ ...prev, [change.id]: false }));
    try {
      const ok = await onApply(change, baseContent !== undefined ? { baseContent } : undefined);
      if (ok === false && !(change.id in useAppStore.getState().aiChangeConflicts)) {
        setFailedIds((prev) => ({ ...prev, [change.id]: true }));
      }
    } finally {
      setApplyingIds((prev) => ({ ...prev, [change.id]: false }));
    }
  };

  return (
    <section
      className="chat-changes"
      data-testid="chat-changes"
      aria-label={t('aiChatChangesTitle')}
    >
      <header className="chat-changes__bar">
        <div>
          <span>{t('aiChatChangesTitle')}</span>
          <span className="chat-changes__count">
            {tp('aiChatChangesCount', changes.length)}
          </span>
        </div>
        {pendingChanges.length > 0 ? (
          <div className="chat-changes__bar-actions">
            {onDismissAll ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                data-testid="chat-changes-dismiss-all"
                onClick={() => void onDismissAll()}
              >
                {t('aiChatChangesDismissAll')}
              </Button>
            ) : null}
            {onApplyAll ? (
              <Button
                type="button"
                variant={streaming ? 'primary' : 'secondary'}
                size="sm"
                data-testid="chat-changes-apply-all"
                onClick={() => void onApplyAll()}
              >
                {t('aiChatChangesApplyAll')}
              </Button>
            ) : null}
          </div>
        ) : (
          <span className="chat-changes__count" data-testid="chat-changes-summary">
            {t('aiChatChangesSummary', { applied: appliedCount, rejected: rejectedCount })}
          </span>
        )}
      </header>

      {changes.map((change, idx) => {
        const isApplying = Boolean(applyingIds[change.id]);
        const isSettled = change.status === 'applied' || change.status === 'rejected';
        const currentContent = isSettled ? undefined : conflicts[change.id];
        const hasConflict = currentContent !== undefined;
        const hasFailed = !hasConflict && Boolean(failedIds[change.id]);
        const state = isApplying
          ? 'applying'
          : hasConflict || hasFailed
            ? 'conflict'
            : change.status === 'applied'
              ? 'applied'
              : change.status === 'rejected'
                ? 'rejected'
                : 'pending';
        // After a conflict the diff is made again against the note as it is now: what applying
        // the proposal would really change.
        const diffLines = computeSimpleDiff(currentContent ?? change.before, change.after);
        const added = hasConflict
          ? diffLines.filter((l) => l.kind === 'add').length
          : change.addedLines;
        const removed = hasConflict
          ? diffLines.filter((l) => l.kind === 'del').length
          : change.removedLines;
        const expanded = Boolean(expandedIds[change.id]);
        const visibleLines = expanded ? diffLines : diffLines.slice(0, 16);
        const hiddenCount = Math.max(0, diffLines.length - visibleLines.length);

        return (
          <article
            key={change.id}
            className="chat-change"
            data-testid={`chat-change-${idx}`}
            data-state={state}
            data-conflict={hasConflict ? 'true' : undefined}
          >
            <header className="chat-change__head">
              <button
                type="button"
                className="chat-change__title"
                aria-label={t('aiChatChangesOpenPage', { page: change.title || change.pageId })}
                data-testid={`chat-change-${idx}-open`}
                onClick={() => onOpenPage(change.pageId)}
              >
                <FileText size={14} aria-hidden="true" />
                <span>{change.title || change.pageId}</span>
              </button>
              {change.action === 'create' ? (
                <Badge kind="neutral">{t('aiChatChangesNewPage')}</Badge>
              ) : null}
              <span
                className="chat-change__stat"
                aria-label={t('aiChatChangesStatAria', { added, removed })}
              >
                <span data-kind="add">+{added}</span>
                <span data-kind="del">−{removed}</span>
              </span>
              <div className="chat-change__actions">
                {state === 'pending' || state === 'conflict' || state === 'applying' ? (
                  <>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={isApplying}
                      data-testid={`chat-change-${idx}-reject`}
                      onClick={() => void onReject(change.id)}
                    >
                      {t('aiChatChangesReject')}
                    </Button>
                    {hasConflict ? null : (
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={isApplying}
                        data-testid={`chat-change-${idx}-apply`}
                        onClick={() => void handleApplyOne(change)}
                      >
                        {t('aiChatChangesApply')}
                      </Button>
                    )}
                  </>
                ) : null}
                {state === 'applied' ? (
                  <Badge kind="success">{t('aiChatChangesApplied')}</Badge>
                ) : null}
                {state === 'rejected' ? (
                  <Badge kind="neutral">{t('aiChatChangesRejected')}</Badge>
                ) : null}
              </div>
            </header>

            {visibleLines.length > 0 ? (
              // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- a scrollable region has to be reachable by keyboard so it can be scrolled (WCAG 2.1.1); WebKit does not focus scrollers by itself
              <pre className="chat-diff" role="group" tabIndex={0}>
                {visibleLines.map((line, lIdx) => (
                  <div
                    key={`${change.id}-l-${lIdx}`}
                    className="chat-diff__line"
                    data-kind={line.kind}
                    data-sign={line.sign}
                  >
                    <span>{line.text}</span>
                  </div>
                ))}
              </pre>
            ) : null}

            {hiddenCount > 0 ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="chat-change__more"
                data-testid={`chat-change-${idx}-more`}
                onClick={() => setExpandedIds((prev) => ({ ...prev, [change.id]: true }))}
              >
                {tp('aiChatChangesShowMore', hiddenCount)}
              </Button>
            ) : null}

            {hasConflict ? (
              <div
                className="chat-change__conflict"
                role="alert"
                data-testid={`chat-change-${idx}-conflict`}
              >
                <div className="chat-change__conflict-text">
                  <CircleAlert size={14} aria-hidden="true" />
                  <div>
                    <strong>{t('aiChatChangesConflict')}</strong>
                    <span>{t('aiChatChangesConflictDiff')}</span>
                  </div>
                </div>
                <div className="chat-change__conflict-actions">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    disabled={isApplying}
                    data-testid={`chat-change-${idx}-refresh`}
                    onClick={() => void refreshConflict(change)}
                  >
                    <RefreshCw size={13} aria-hidden="true" />
                    {t('aiChatChangesRefresh')}
                  </Button>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    disabled={isApplying}
                    data-testid={`chat-change-${idx}-apply-current`}
                    onClick={() => void handleApplyOne(change, currentContent)}
                  >
                    {t('aiChatChangesApplyToCurrent')}
                  </Button>
                </div>
              </div>
            ) : null}

            {hasFailed ? (
              <div className="sp-inline-error" role="alert">
                <CircleAlert size={13} aria-hidden="true" />
                <span>{t('aiChatChangesApplyFailed')}</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => void handleApplyOne(change)}
                >
                  {t('commonRetry')}
                </Button>
              </div>
            ) : null}
          </article>
        );
      })}
    </section>
  );
}

export function ChatQuestionOptions({
  question,
  isLatest = true,
  onAnswer,
}: {
  question: AgentQuestionCard;
  isLatest?: boolean;
  onAnswer: (answer: { optionId?: string; customAnswer?: string; displayLabel: string }) => void;
}) {
  const { t } = useI18n();
  const promptId = useId();
  const [customDraft, setCustomDraft] = useState('');

  const answeredLabel = useMemo(() => {
    if (question.customAnswer) return question.customAnswer;
    if (question.selectedOptionId) {
      const opt = question.options.find((o) => o.id === question.selectedOptionId);
      return opt?.label ?? question.selectedOptionId;
    }
    return null;
  }, [question]);

  const isAnswered = Boolean(answeredLabel);

  useEffect(() => {
    if (isAnswered || !isLatest || question.options.length === 0) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey) return;
      if (isEditableTarget(event.target)) return;
      const num = Number.parseInt(event.key, 10);
      if (num >= 1 && num <= Math.min(9, question.options.length)) {
        const chosen = question.options[num - 1];
        if (chosen) {
          event.preventDefault();
          onAnswer({ optionId: chosen.id, displayLabel: chosen.label });
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [isAnswered, isLatest, question.options, onAnswer]);

  const handleCustomSubmit = (e: FormEvent) => {
    e.preventDefault();
    const trimmed = customDraft.trim();
    if (!trimmed) return;
    onAnswer({ customAnswer: trimmed, displayLabel: trimmed });
    setCustomDraft('');
  };

  return (
    <section
      className="chat-question"
      data-testid="chat-question"
      role="group"
      aria-labelledby={promptId}
      data-state={isAnswered ? 'answered' : 'open'}
    >
      <p id={promptId} className="chat-question__prompt">
        {question.prompt}
      </p>

      {isAnswered ? (
        <p className="chat-question__answer" data-testid="chat-question-answer">
          <Check size={14} aria-hidden="true" />
          <span>{t('aiChatQuestionAnswered', { answer: answeredLabel ?? '' })}</span>
        </p>
      ) : (
        <>
          <div
            className="chat-question__options"
            role="radiogroup"
            aria-labelledby={promptId}
          >
            {question.options.map((opt, idx) => (
              <button
                key={opt.id}
                type="button"
                role="radio"
                aria-checked={question.selectedOptionId === opt.id}
                className="chat-question__opt"
                data-testid={`chat-question-opt-${idx}`}
                onClick={() => onAnswer({ optionId: opt.id, displayLabel: opt.label })}
              >
                <Kbd>{String(idx + 1)}</Kbd>
                <span className="chat-question__opt-label">{opt.label}</span>
                {opt.description ? (
                  <span className="chat-question__opt-desc">{opt.description}</span>
                ) : null}
              </button>
            ))}
          </div>

          {question.allowCustom ? (
            <form className="chat-question__custom" onSubmit={handleCustomSubmit}>
              <input
                type="text"
                className="b-field"
                value={customDraft}
                onChange={(e) => setCustomDraft(e.target.value)}
                placeholder={t('aiChatQuestionCustomPlaceholder')}
                aria-label={t('aiChatQuestionCustom')}
                data-testid="chat-question-custom-input"
              />
              <Button
                type="submit"
                variant="secondary"
                size="sm"
                disabled={customDraft.trim().length === 0}
                data-testid="chat-question-custom-send"
              >
                {t('aiChatQuestionSend')}
              </Button>
            </form>
          ) : null}

          {question.options.length > 0 ? (
            <p className="chat-question__hint">
              {t('aiChatQuestionKeysHint', { count: Math.min(9, question.options.length) })}
            </p>
          ) : null}
        </>
      )}
    </section>
  );
}

export function ChatDrawingPreview({
  drawing,
  onSaveToNote,
}: {
  drawing: AgentDrawingPreview;
  onSaveToNote?: (drawing: AgentDrawingPreview) => Promise<string | null> | void;
}) {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const [expanded, setExpanded] = useState(false);
  const [savedPage, setSavedPage] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const lightboxRef = useRef<HTMLDivElement | null>(null);

  const safeSvg = useMemo(() => sanitizeSvgMarkup(drawing.svg), [drawing.svg]);
  const mountSvg = useSafeSvgMount(safeSvg);

  useAndroidBackHandler(expanded, BACK_PRIORITY.MODAL, () => {
    setExpanded(false);
  });

  useEffect(() => {
    if (!expanded) return;
    lightboxRef.current?.focus();
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        setExpanded(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [expanded]);

  if (!safeSvg) return null;

  const caption = drawing.caption || drawing.title || t('aiChatDrawingUntitled');

  const handleSave = async () => {
    if (!onSaveToNote || saving) return;
    setSaving(true);
    try {
      const target = await onSaveToNote(drawing);
      if (target) setSavedPage(target);
    } catch (err) {
      pushToast({
        id: `drawing-save-failed-${Date.now()}`,
        message: normalizeRpcError(err).message,
        tone: 'danger',
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <>
      <figure className="chat-drawing" data-testid="chat-drawing">
        <button
          type="button"
          className="chat-drawing__frame"
          aria-label={t('aiChatDrawingAria', { caption })}
          data-testid="chat-drawing-open"
          onClick={() => setExpanded(true)}
          ref={mountSvg}
        />
        <figcaption className="chat-drawing__foot">
          <span className="chat-drawing__caption">{caption}</span>
          <div className="chat-drawing__actions">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="chat-drawing-expand"
              onClick={() => setExpanded(true)}
            >
              <Maximize2 size={13} aria-hidden="true" />
              <span>{t('aiChatDrawingExpand')}</span>
            </Button>
            {savedPage ? (
              <span className="chat-drawing__saved" data-testid="chat-drawing-saved">
                <Check size={13} aria-hidden="true" />
                <span>{t('aiChatDrawingSaved', { page: savedPage })}</span>
              </span>
            ) : onSaveToNote ? (
              <Button
                type="button"
                variant="secondary"
                size="sm"
                disabled={saving}
                data-testid="chat-drawing-save"
                onClick={() => void handleSave()}
              >
                {t('aiChatDrawingSave')}
              </Button>
            ) : null}
          </div>
        </figcaption>
      </figure>

      {expanded ? (
        // oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not
        <div
          ref={lightboxRef}
          tabIndex={-1}
          className="ofm-lightbox"
          role="dialog"
          aria-modal="true"
          aria-label={t('aiChatDrawingAria', { caption })}
          onClick={() => setExpanded(false)}
          onKeyDown={(e) => {
            if (e.key === 'Escape') {
              e.stopPropagation();
              setExpanded(false);
            }
          }}
        >
          <div role="presentation" className="ofm-lightbox__inner" onClick={(e) => e.stopPropagation()}>
            <Button
              type="button"
              variant="icon"
              size="sm"
              aria-label={t('close')}
              onClick={() => setExpanded(false)}
              icon={<X size={16} />}
            />
            <div className="chat-drawing__frame" ref={mountSvg} />
          </div>
        </div>
      ) : null}
    </>
  );
}
