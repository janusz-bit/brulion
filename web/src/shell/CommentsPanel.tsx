import { CheckCircle2, MessageSquare, Reply, RotateCcw, Send, Trash2 } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';
import { Badge, Button, EmptyState } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

export function CommentsPanel() {
  const { t } = useI18n();
  const activePage = useAppStore((s) => s.activePage);
  const commentsData = useAppStore((s) => s.activePageComments);
  const addPageComment = useAppStore((s) => s.addPageComment);
  const resolvePageComment = useAppStore((s) => s.resolvePageComment);
  const deletePageComment = useAppStore((s) => s.deletePageComment);
  const pendingCommentQuote = useAppStore((s) => s.pendingCommentQuote);
  const setPendingCommentQuote = useAppStore((s) => s.setPendingCommentQuote);
  const pushToast = useAppStore((s) => s.pushToast);

  const [authorDraft, setAuthorDraft] = useState('');
  const [quoteDraft, setQuoteDraft] = useState('');
  const [bodyDraft, setBodyDraft] = useState('');
  const [submitting, setSubmitting] = useState(false);

  const [replyingToId, setReplyingToId] = useState<string | null>(null);
  const [replyBodyDraft, setReplyBodyDraft] = useState('');
  const [replySubmitting, setReplySubmitting] = useState(false);

  useEffect(() => {
    setBodyDraft('');
    setQuoteDraft('');
    setReplyingToId(null);
    setReplyBodyDraft('');
  }, [activePage?.id]);

  useEffect(() => {
    if (!pendingCommentQuote) return;
    setQuoteDraft(pendingCommentQuote);
    setPendingCommentQuote(null);
  }, [pendingCommentQuote, setPendingCommentQuote]);

  if (!activePage) {
    return (
      <div className="inspector-section comments-panel" data-testid="comments-panel">
        <EmptyState message={t('commentsNoActivePage')} />
      </div>
    );
  }

  const threads =
    commentsData && commentsData.pageId === activePage.id ? commentsData.threads : [];
  const openCount =
    commentsData && commentsData.pageId === activePage.id ? commentsData.openCount : 0;
  const totalCount = threads.length;

  const handleAddRootComment = async (event: FormEvent) => {
    event.preventDefault();
    const body = bodyDraft.trim();
    if (!body || submitting) return;
    setSubmitting(true);
    try {
      await addPageComment({
        pageId: activePage.id,
        body,
        ...(authorDraft.trim() ? { author: authorDraft.trim() } : {}),
        ...(quoteDraft.trim() ? { quote: quoteDraft.trim() } : {}),
      });
      setBodyDraft('');
      setQuoteDraft('');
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

  const handleAddReply = async (event: FormEvent, parentId: string) => {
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
      });
      setReplyBodyDraft('');
      setReplyingToId(null);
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
        <Badge kind={openCount > 0 ? 'accent' : 'neutral'}>
          {openCount}/{totalCount}
        </Badge>
      </div>

      <form
        className="comments-panel__composer"
        data-testid="comment-add-form"
        onSubmit={(e) => void handleAddRootComment(e)}
      >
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
        <textarea
          rows={2}
          className="b-field comments-panel__textarea"
          data-testid="comment-body-input"
          aria-label={t('commentsBodyPlaceholder')}
          placeholder={t('commentsBodyPlaceholder')}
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
        <EmptyState message={t('commentsEmpty')} />
      ) : (
        <div className="comments-panel__list">
          {threads.map((thread) => {
            const root = thread.root;
            const isReplying = replyingToId === root.id;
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
                    onSubmit={(e) => void handleAddReply(e, root.id)}
                  >
                    <input
                      type="text"
                      className="b-field comments-panel__input"
                      data-testid={`comment-reply-input-${root.id}`}
                      placeholder={t('commentsReplyPlaceholder')}
                      aria-label={t('commentsReplyPlaceholder')}
                      value={replyBodyDraft}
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
