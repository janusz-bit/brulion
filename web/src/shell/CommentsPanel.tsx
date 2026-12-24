import {
  CheckCircle2,
  CornerDownRight,
  MessageSquare,
  Reply,
  RotateCcw,
  Send,
  Trash2,
  X,
} from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Badge, Button, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import type { EditorBlock } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { markdownToPreviewText } from './plainText';
import { draftSave } from './draftFlush';
import {
  clearPageCommentDraft,
  getPageCommentDraft,
  hasNonEmptyCommentDraft,
  type PageCommentDraft,
  setPageCommentDraft,
} from './sessionDrafts';

/** The block a comment being written is about: by its `^id`, or by the editor's id until it has one. */
interface CommentTarget {
  editorBlockId: string | null;
  blockId: string | null;
}

/**
 * A block as the panel names it: its words on one line. A block the page does not show (folded
 * away, or gone from the note) is named by its `^id`.
 */
function blockLabel(
  blocks: readonly EditorBlock[],
  target: CommentTarget,
  untitled: string,
): string {
  const block = blocks.find(
    (b) =>
      (target.blockId !== null && b.blockId === target.blockId) ||
      (target.editorBlockId !== null && b.id === target.editorBlockId),
  );
  if (!block) return target.blockId ? `^${target.blockId}` : untitled;
  const words = markdownToPreviewText(block.text).replace(/\s+/g, ' ').trim();
  return words || untitled;
}

/** How long a block brought into view stays marked (as a block moved in the outline). */
const REVEAL_MARK_MS = 1500;

/**
 * Brings a block of the open page into view in the main pane: Reading mode's element for it, or
 * the outline's row. In the outline a block with a known line goes through the outline's own
 * jump, which also unfolds its parents and leaves a zoom that hides it.
 */
function revealBlock(pageId: string, block: EditorBlock) {
  const root = document.querySelector<HTMLElement>('[data-testid="page-view"]');
  if (!root) return;
  const id = CSS.escape(block.id);
  const reading = root.querySelector<HTMLElement>(`[data-reading-block="${id}"]`);
  if (reading) {
    reading.scrollIntoView?.({ block: 'center', behavior: 'smooth' });
    reading.classList.add('reading-block--revealed');
    window.setTimeout(() => reading.classList.remove('reading-block--revealed'), REVEAL_MARK_MS);
    return;
  }
  // Reading mode without the block's own element (a rich block): nothing to scroll to.
  if (root.querySelector('[data-testid="page-reading-view"]')) return;
  if (!root.querySelector('[data-block-id]')) return;
  if (typeof block.line === 'number' && Number.isFinite(block.line)) {
    useAppStore.setState({ pendingJumpLine: { pageId, line: block.line } });
    return;
  }
  root
    .querySelector<HTMLElement>(`[data-block-id="${id}"]`)
    ?.scrollIntoView?.({ block: 'center', behavior: 'smooth' });
}

export function CommentsPanel() {
  const { t } = useI18n();
  const vaultPath = useAppStore((s) => s.vaultPath);
  const lockStatus = useAppStore((s) => s.lockStatus);
  const activePage = useAppStore((s) => s.activePage);
  const activePageEncryption = useAppStore((s) => s.activePageEncryption);
  const commentsData = useAppStore((s) => s.activePageComments);
  const addPageComment = useAppStore((s) => s.addPageComment);
  const resolvePageComment = useAppStore((s) => s.resolvePageComment);
  const deletePageComment = useAppStore((s) => s.deletePageComment);
  const pendingCommentQuote = useAppStore((s) => s.pendingCommentQuote);
  const setPendingCommentQuote = useAppStore((s) => s.setPendingCommentQuote);
  const pendingCommentBlock = useAppStore((s) => s.pendingCommentBlock);
  const setPendingCommentBlock = useAppStore((s) => s.setPendingCommentBlock);
  const commentsBlockFilter = useAppStore((s) => s.commentsBlockFilter);
  const setCommentsBlockFilter = useAppStore((s) => s.setCommentsBlockFilter);
  const runEditorCommand = useAppStore((s) => s.runEditorCommand);
  const mobileInspectorOpen = useAppStore((s) => s.mobileInspectorOpen);
  const setMobileInspectorOpen = useAppStore((s) => s.setMobileInspectorOpen);
  const pushToast = useAppStore((s) => s.pushToast);

  const activePageId = activePage?.id ?? null;
  const pageDraftKey = `${vaultPath}\u0000${activePageId ?? ''}`;
  const initialDraft = getPageCommentDraft(vaultPath, activePageId);

  const [shownPageKey, setShownPageKey] = useState(pageDraftKey);
  const [authorDraft, setAuthorDraft] = useState(() => initialDraft?.author ?? '');
  const [quoteDraft, setQuoteDraft] = useState(() => initialDraft?.quote ?? '');
  const [bodyDraft, setBodyDraft] = useState(() => initialDraft?.body ?? '');
  const [submitting, setSubmitting] = useState(false);

  const [replyingToId, setReplyingToId] = useState<string | null>(
    () => initialDraft?.replyingToId ?? null,
  );
  const [replyBodyDraft, setReplyBodyDraft] = useState(() => initialDraft?.replyBody ?? '');
  const [replySubmitting, setReplySubmitting] = useState(false);

  // The block the text was selected in ("Comment on selection"), until the comment is sent.
  const [selectionTarget, setSelectionTarget] = useState<CommentTarget | null>(
    () => initialDraft?.selectionTarget ?? null,
  );
  // "Comment on the whole page instead", said while one block's comments are shown.
  const [filterTargetDismissed, setFilterTargetDismissed] = useState(
    () => initialDraft?.filterTargetDismissed ?? false,
  );
  const [draftRestored, setDraftRestored] = useState(() => hasNonEmptyCommentDraft(initialDraft));

  // The filter is one page's: another page shows all of its comments.
  const activeFilter =
    commentsBlockFilter && commentsBlockFilter.pageId === activePageId ? commentsBlockFilter : null;
  const filterBlockId = activeFilter?.blockId ?? null;
  const [shownFilterBlockId, setShownFilterBlockId] = useState<string | null>(filterBlockId);

  const hasEncryptedSpans = Boolean(
    activePageId &&
      activePageEncryption &&
      activePageEncryption.pageId === activePageId &&
      activePageEncryption.inlineSpans.length > 0,
  );
  // Decrypted secret content is present only when an encrypted note is currently unlocked or when
  // inline encrypted spans have actually been unlocked (R5: a note with a never-unlocked passage
  // keeps its comment draft normally; only the step from unlocked to locked drops a draft).
  const isUnlockedSecretNow = Boolean(
    !lockStatus.locked &&
      ((activePage?.encrypted && activePage.unlocked !== false) ||
        (hasEncryptedSpans &&
          (activePageEncryption?.isUnlocked ||
            activePageEncryption?.inlineSpans.some((s) => s.decryptedText !== undefined)))),
  );
  const [wasUnlockedSecret, setWasUnlockedSecret] = useState(isUnlockedSecretNow);
  const [touchedUnlockedSecret, setTouchedUnlockedSecret] = useState(() =>
    Boolean(initialDraft?.touchedUnlockedSecret || isUnlockedSecretNow),
  );

  const showDraft = (draft: PageCommentDraft | null) => {
    setAuthorDraft(draft?.author ?? '');
    setQuoteDraft(draft?.quote ?? '');
    setBodyDraft(draft?.body ?? '');
    setReplyingToId(draft?.replyingToId ?? null);
    setReplyBodyDraft(draft?.replyBody ?? '');
    setSelectionTarget(draft?.selectionTarget ?? null);
    setFilterTargetDismissed(draft?.filterTargetDismissed ?? false);
    setDraftRestored(hasNonEmptyCommentDraft(draft));
  };
  if (shownPageKey !== pageDraftKey) {
    const saved = getPageCommentDraft(vaultPath, activePageId);
    setShownPageKey(pageDraftKey);
    setShownFilterBlockId(filterBlockId);
    setWasUnlockedSecret(isUnlockedSecretNow);
    setTouchedUnlockedSecret(Boolean(saved?.touchedUnlockedSecret || isUnlockedSecretNow));
    showDraft(saved);
  } else {
    if (shownFilterBlockId !== filterBlockId) {
      setShownFilterBlockId(filterBlockId);
      setFilterTargetDismissed(false);
    }
    if (isUnlockedSecretNow && !touchedUnlockedSecret) {
      setTouchedUnlockedSecret(true);
    }
    if (isUnlockedSecretNow && !wasUnlockedSecret) {
      setWasUnlockedSecret(true);
      // What was written before the note's time was over is there again.
      const kept = getPageCommentDraft(vaultPath, activePageId);
      if (kept?.touchedUnlockedSecret) showDraft(kept);
    } else if (!isUnlockedSecretNow && wasUnlockedSecret) {
      // From unlocked secret content to locked: nothing written about it stays on the screen. (The
      // store hides or drops the draft, `hideSecretDrafts`.)
      setWasUnlockedSecret(false);
      setTouchedUnlockedSecret(false);
      showDraft(null);
    }
  }

  useEffect(() => {
    if (!activePageId) return;
    setPageCommentDraft(vaultPath, activePageId, {
      author: authorDraft,
      quote: quoteDraft,
      body: bodyDraft,
      selectionTarget,
      filterTargetDismissed,
      replyingToId,
      replyBody: replyBodyDraft,
      touchedUnlockedSecret: Boolean(touchedUnlockedSecret || isUnlockedSecretNow),
    });
  }, [
    vaultPath,
    activePageId,
    touchedUnlockedSecret,
    isUnlockedSecretNow,
    authorDraft,
    quoteDraft,
    bodyDraft,
    selectionTarget,
    filterTargetDismissed,
    replyingToId,
    replyBodyDraft,
  ]);

  // "Comment on selection": the quote, and the block it was selected in when the outline or
  // Reading mode named one (the source view names none; the block menu's "Comment on block" names
  // the block with no quote). Another block's comments shown until then give way to all, so the
  // new comment is in the list once it is sent.
  useEffect(() => {
    if (pendingCommentQuote === null && pendingCommentBlock === null) return;
    if (pendingCommentQuote !== null) setQuoteDraft(pendingCommentQuote);
    const block =
      pendingCommentBlock && pendingCommentBlock.pageId === activePageId
        ? pendingCommentBlock
        : null;
    setSelectionTarget(
      block ? { editorBlockId: block.editorBlockId, blockId: block.blockId } : null,
    );
    if (filterBlockId !== null && (!block || block.blockId !== filterBlockId)) {
      setCommentsBlockFilter(null);
    }
    setPendingCommentQuote(null);
    setPendingCommentBlock(null);
  }, [
    pendingCommentQuote,
    pendingCommentBlock,
    activePageId,
    filterBlockId,
    setPendingCommentQuote,
    setPendingCommentBlock,
    setCommentsBlockFilter,
  ]);

  if (!activePage) {
    return (
      <div className="inspector-section comments-panel" data-testid="comments-panel">
        <EmptyState message={t('commentsNoActivePage')} />
      </div>
    );
  }

  const pageThreads =
    commentsData && commentsData.pageId === activePage.id ? commentsData.threads : [];
  const threads = activeFilter
    ? pageThreads.filter((thread) => thread.root.blockId === activeFilter.blockId)
    : pageThreads;
  const openCount = threads.filter((thread) => !thread.resolved).length;
  const totalCount = threads.length;

  const untitledBlock = t('commentsBlockUntitled');
  const labelOf = (target: CommentTarget) => blockLabel(activePage.blocks, target, untitledBlock);

  // What a new comment is about: the block of the selection, else the block whose comments are
  // shown, else the page.
  const target: CommentTarget | null =
    selectionTarget ??
    (activeFilter && !filterTargetDismissed
      ? { editorBlockId: null, blockId: activeFilter.blockId }
      : null);

  /**
   * A block's name was pressed: the note shows the block, the panel its threads alone. On a phone
   * the sheet covers the note, so it closes; the filter stays for when it is opened again.
   */
  const goToBlock = (blockId: string, filter: boolean) => {
    if (filter) setCommentsBlockFilter({ pageId: activePage.id, blockId });
    if (mobileInspectorOpen) setMobileInspectorOpen(false);
    const block = activePage.blocks.find((b) => b.blockId === blockId);
    if (block) revealBlock(activePage.id, block);
  };

  const clearTarget = () => {
    setSelectionTarget(null);
    setFilterTargetDismissed(true);
  };

  /** The `^id` the comment's file names: the block's own, or one written into the note now. */
  const resolveTargetBlockId = async (): Promise<string | null | undefined> => {
    if (!target) return null;
    if (target.blockId) return target.blockId;
    if (!target.editorBlockId) return null;
    const res = await runEditorCommand(activePage.id, {
      type: 'ensureBlockId',
      blockId: target.editorBlockId,
    }).catch(() => null);
    // `undefined`: the block is gone; the comment is not quietly moved to the page.
    return res?.blocks.find((b) => b.id === target.editorBlockId)?.blockId ?? undefined;
  };

  const handleAddRootComment = async (event: FormEvent) => {
    event.preventDefault();
    const body = bodyDraft.trim();
    if (!body || submitting) return;
    setSubmitting(true);
    try {
      const blockId = await resolveTargetBlockId();
      if (blockId === undefined) {
        pushToast({
          id: `comment-block-gone-${Date.now()}`,
          message: t('commentsBlockGone'),
          tone: 'danger',
        });
        return;
      }
      await addPageComment({
        pageId: activePage.id,
        body,
        ...(authorDraft.trim() ? { author: authorDraft.trim() } : {}),
        ...(quoteDraft.trim() ? { quote: quoteDraft.trim() } : {}),
        ...(blockId ? { blockId } : {}),
      });
      setBodyDraft('');
      setQuoteDraft('');
      setSelectionTarget(null);
      setDraftRestored(false);
      setPageCommentDraft(vaultPath, activePage.id, {
        author: authorDraft,
        quote: '',
        body: '',
        selectionTarget: null,
        filterTargetDismissed,
        replyingToId,
        replyBody: replyBodyDraft,
      });
    } catch (err) {
      pushToast({
        id: `comment-add-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleAddReply = async (
    event: FormEvent,
    parentId: string,
    blockId: string | null | undefined,
  ) => {
    event.preventDefault();
    const body = replyBodyDraft.trim();
    if (!body || replySubmitting) return;
    setReplySubmitting(true);
    try {
      await addPageComment({
        pageId: activePage.id,
        body,
        parentId,
        ...(authorDraft.trim() ? { author: authorDraft.trim() } : {}),
        // An answer is about the block its thread is about.
        ...(blockId ? { blockId } : {}),
      });
      setReplyBodyDraft('');
      setReplyingToId(null);
      if (!bodyDraft.trim() && !quoteDraft.trim()) {
        setDraftRestored(false);
      }
      setPageCommentDraft(vaultPath, activePage.id, {
        author: authorDraft,
        quote: quoteDraft,
        body: bodyDraft,
        selectionTarget,
        filterTargetDismissed,
        replyingToId: null,
        replyBody: '',
      });
    } catch (err) {
      pushToast({
        id: `comment-reply-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    } finally {
      setReplySubmitting(false);
    }
  };

  const handleResolveComment = async (commentId: string, resolved: boolean) => {
    try {
      await resolvePageComment(activePage.id, commentId, resolved);
    } catch (err) {
      pushToast({
        id: `comment-resolve-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  const handleDeleteComment = async (commentId: string) => {
    try {
      await deletePageComment(activePage.id, commentId);
    } catch (err) {
      pushToast({
        id: `comment-delete-err-${Date.now()}`,
        message: err instanceof Error ? err.message : String(err),
        tone: 'danger',
      });
    }
  };

  return (
    <div className="inspector-section comments-panel" data-testid="comments-panel">
      <div className="inspector-section__head">
        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
          <MessageSquare size={14} aria-hidden="true" />
          <span>{t('commentsTitle')}</span>
        </span>
        <Badge kind={openCount > 0 ? 'accent' : 'neutral'} data-testid="comments-count">
          {openCount}/{totalCount}
        </Badge>
      </div>

      {activeFilter ? (
        <div className="comments-panel__filter" data-testid="comments-block-filter">
          <span className="comments-panel__filter-text">
            <span className="comments-panel__filter-kind">{t('commentsBlockFilterLabel')}</span>
            <button
              type="button"
              className="comments-panel__block-name comments-panel__block-link"
              data-testid="comments-block-filter-label"
              aria-label={t('commentsGoToBlockAria', {
                block: labelOf({ editorBlockId: null, blockId: activeFilter.blockId }),
              })}
              title={labelOf({ editorBlockId: null, blockId: activeFilter.blockId })}
              onClick={() => goToBlock(activeFilter.blockId, false)}
            >
              {labelOf({ editorBlockId: null, blockId: activeFilter.blockId })}
            </button>
          </span>
          <button
            type="button"
            className="comment-action-btn comments-panel__filter-clear"
            data-testid="comments-filter-clear"
            onClick={() => setCommentsBlockFilter(null)}
          >
            {t('commentsShowAll')}
          </button>
        </div>
      ) : null}

      <form
        className="comments-panel__composer"
        data-testid="comment-add-form"
        onSubmit={(e) => draftSave(handleAddRootComment(e))}
      >
        {draftRestored && (bodyDraft.trim() || quoteDraft.trim() || replyBodyDraft.trim()) ? (
          <div className="capture__draft-bar" data-testid="comment-draft-restored">
            <span>{t('captureDraftRestored')}</span>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              data-testid="comment-draft-clear"
              onClick={() => {
                setAuthorDraft('');
                setQuoteDraft('');
                setBodyDraft('');
                setReplyingToId(null);
                setReplyBodyDraft('');
                setSelectionTarget(null);
                setDraftRestored(false);
                clearPageCommentDraft(vaultPath, activePage.id);
              }}
            >
              {t('captureDraftClear')}
            </Button>
          </div>
        ) : null}
        <input
          type="text"
          className="b-field comments-panel__input"
          data-testid="comment-author-input"
          aria-label={t('commentsAuthorPlaceholder')}
          placeholder={t('commentsAuthorPlaceholder')}
          value={authorDraft}
          onChange={(e) => setAuthorDraft(e.target.value)}
        />
        <input
          type="text"
          className="b-field comments-panel__input"
          data-testid="comment-quote-input"
          aria-label={t('commentsQuotePlaceholder')}
          placeholder={t('commentsQuotePlaceholder')}
          value={quoteDraft}
          onChange={(e) => setQuoteDraft(e.target.value)}
        />
        {target ? (
          <div className="comments-panel__target" data-testid="comment-target-block">
            <CornerDownRight size={13} aria-hidden="true" />
            <span className="comments-panel__filter-kind">{t('commentsOnBlock')}</span>
            <span
              className="comments-panel__block-name"
              data-testid="comment-target-block-label"
              title={labelOf(target)}
            >
              {labelOf(target)}
            </span>
            <button
              type="button"
              className="comment-action-btn comments-panel__target-clear"
              data-testid="comment-target-clear"
              aria-label={t('commentsTargetClear')}
              title={t('commentsTargetClear')}
              onClick={clearTarget}
            >
              <X size={13} aria-hidden="true" />
            </button>
          </div>
        ) : null}
        <textarea
          rows={2}
          className="b-field comments-panel__textarea"
          data-testid="comment-body-input"
          aria-label={target ? t('commentsBlockBodyPlaceholder') : t('commentsBodyPlaceholder')}
          placeholder={target ? t('commentsBlockBodyPlaceholder') : t('commentsBodyPlaceholder')}
          value={bodyDraft}
          onChange={(e) => setBodyDraft(e.target.value)}
        />
        <div className="comments-panel__composer-actions">
          <Button
            type="submit"
            variant="primary"
            size="sm"
            loading={submitting}
            disabled={!bodyDraft.trim()}
            icon={<Send size={13} />}
            data-testid="comment-submit-btn"
          >
            {t('commentsAddButton')}
          </Button>
        </div>
      </form>

      {threads.length === 0 ? (
        <EmptyState message={activeFilter ? t('commentsBlockEmpty') : t('commentsEmpty')} />
      ) : (
        <div className="comments-panel__list">
          {threads.map((thread) => {
            const root = thread.root;
            const isReplying = replyingToId === root.id;
            const rootBlockId = root.blockId ?? null;
            const rootBlockLabel = rootBlockId
              ? labelOf({ editorBlockId: null, blockId: rootBlockId })
              : '';
            return (
              <div
                key={root.id}
                className={`comment-thread ${root.resolved ? 'comment-thread--resolved' : ''}`.trim()}
                data-testid={`comment-thread-${root.id}`}
              >
                <div className="comment-card">
                  <div className="comment-card__meta">
                    <span className="comment-card__author">{root.author}</span>
                    <span className="voice-meta comment-card__time">
                      {root.createdAt.slice(0, 16).replace('T', ' ')}
                    </span>
                    {root.resolved ? (
                      <Badge kind="accent">{t('commentsResolvedBadge')}</Badge>
                    ) : null}
                  </div>

                  {/* Under one block's filter every thread is that block's: the filter names it. */}
                  {rootBlockId && !activeFilter ? (
                    <button
                      type="button"
                      className="comment-card__block"
                      data-testid={`comment-block-${root.id}`}
                      aria-label={t('commentsBlockLabelAria', { block: rootBlockLabel })}
                      title={rootBlockLabel}
                      onClick={() => goToBlock(rootBlockId, true)}
                    >
                      <CornerDownRight size={13} aria-hidden="true" />
                      <span className="comments-panel__block-name">{rootBlockLabel}</span>
                    </button>
                  ) : null}

                  {root.quote ? (
                    <blockquote className="comment-card__quote">{root.quote}</blockquote>
                  ) : null}

                  <p className="comment-card__body">{root.body}</p>

                  <div className="comment-card__actions">
                    <button
                      type="button"
                      className="comment-action-btn"
                      data-testid={`comment-reply-toggle-${root.id}`}
                      onClick={() => {
                        setReplyingToId(isReplying ? null : root.id);
                        setReplyBodyDraft('');
                      }}
                    >
                      <Reply size={12} aria-hidden="true" />
                      <span>{t('commentsReplyButton')}</span>
                    </button>
                    <button
                      type="button"
                      className="comment-action-btn"
                      data-testid={`comment-resolve-${root.id}`}
                      onClick={() => void handleResolveComment(root.id, !root.resolved)}
                    >
                      {root.resolved ? (
                        <RotateCcw size={12} aria-hidden="true" />
                      ) : (
                        <CheckCircle2 size={12} aria-hidden="true" />
                      )}
                      <span>
                        {root.resolved ? t('commentsReopenButton') : t('commentsResolveButton')}
                      </span>
                    </button>
                    <button
                      type="button"
                      className="comment-action-btn comment-action-btn--danger"
                      data-testid={`comment-delete-${root.id}`}
                      aria-label={t('commentsDeleteAria')}
                      onClick={() => void handleDeleteComment(root.id)}
                    >
                      <Trash2 size={12} aria-hidden="true" />
                    </button>
                  </div>
                </div>

                {thread.replies.length > 0 ? (
                  <div className="comment-thread__replies">
                    {thread.replies.map((reply) => (
                      <div
                        key={reply.id}
                        className="comment-card comment-card--reply"
                        data-testid={`comment-reply-${reply.id}`}
                      >
                        <div className="comment-card__meta">
                          <span className="comment-card__author">{reply.author}</span>
                          <span className="voice-meta comment-card__time">
                            {reply.createdAt.slice(0, 16).replace('T', ' ')}
                          </span>
                          <button
                            type="button"
                            className="comment-action-btn comment-action-btn--danger"
                            data-testid={`comment-delete-${reply.id}`}
                            aria-label={t('commentsDeleteAria')}
                            onClick={() => void handleDeleteComment(reply.id)}
                          >
                            <Trash2 size={11} aria-hidden="true" />
                          </button>
                        </div>
                        <p className="comment-card__body">{reply.body}</p>
                      </div>
                    ))}
                  </div>
                ) : null}

                {isReplying ? (
                  <form
                    className="comment-reply-form"
                    data-testid={`comment-reply-form-${root.id}`}
                    onSubmit={(e) => draftSave(handleAddReply(e, root.id, rootBlockId))}
                  >
                    <input
                      type="text"
                      className="b-field comments-panel__input"
                      data-testid={`comment-reply-input-${root.id}`}
                      placeholder={t('commentsReplyPlaceholder')}
                      aria-label={t('commentsReplyPlaceholder')}
                      value={replyBodyDraft}
                      // oxlint-disable-next-line jsx-a11y/no-autofocus -- an inline editor the user has just opened: focus moves into it (WAI-ARIA APG)
                      autoFocus
                      onChange={(e) => setReplyBodyDraft(e.target.value)}
                    />
                    <Button
                      type="submit"
                      variant="primary"
                      size="sm"
                      loading={replySubmitting}
                      disabled={!replyBodyDraft.trim()}
                      data-testid={`comment-reply-submit-${root.id}`}
                    >
                      {t('commentsReplySend')}
                    </Button>
                  </form>
                ) : null}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
