import {
  Check,
  Copy,
  ExternalLink,
  Flag,
  GitBranch,
  Plus,
  Send,
  X,
} from 'lucide-react';
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from 'react';
import { Button, Chip, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import {
  isTauriRuntime,
  isWasmRuntime,
  type AgentDrawingPreview,
  type AgentMessage,
} from '@/rpc';
import { BACK_PRIORITY, useAndroidBackHandler } from '@/shell/androidBack';
import { ChatMarkdownBody } from '@/shell/ChatMarkdownBody';
import { enterSends } from '@/shell/composerEnter';
import { useSaveMadeFrom } from '@/shell/PropertiesModal';
import {
  getOutgoingLine,
  isPaneChat,
  isPromptInUse,
  newPaneChat,
} from '@/shell/sessionDrafts';
import { sendPrompt, usePromptDraft, type PromptToSend } from '@/shell/useTypedDrafts';
import {
  isAiConfigConfigured,
  isStillOpen,
  openConversation,
  useAppStore,
  type OpenConversation,
} from '@/store/appStore';
import {
  ChatChanges,
  ChatDrawingPreview,
  ChatQuestionOptions,
  ChatThinking,
  ChatWorklog,
  sanitizeSvgMarkup,
} from '@/views/ChatRichCards';

/** Whether Agents shows its start field, with a message written in it or on its way. */
function isStartFieldInUse(): boolean {
  const { vaultPath, activeThreadId, activeProjectFilter } = useAppStore.getState();
  const start = { of: 'start', vaultPath, project: activeProjectFilter ?? '' } as const;
  return activeThreadId === null && isPromptInUse(start);
}

/**
 * The pane is closed on a thread of its own, which is also any that was written to from it: that is
 * the open one now, for the pane to show it again and Agents too. Not over a field that is written
 * in, which keeps its place and the pane its own,
 * nor under the eyes of who is in Agents.
 */
function leavePaneThread(threadId: string): void {
  const { activeDestination, agentThreads, selectAgentThread, setChatPaneThreadId } =
    useAppStore.getState();
  const isInAgents = activeDestination === 'agents';
  const isThere = agentThreads.some((th) => th.id === threadId);
  const isWritten = isStartFieldInUse() || openConversation().typed.trim() !== '';
  if (!isInAgents && isThere && !isWritten) selectAgentThread(threadId);
  setChatPaneThreadId(!isInAgents && isThere && isWritten ? threadId : null);
}

/**
 * “Open in Agents” was pressed on this chat before it was a thread, and `over` is what Agents shows
 * until then. Once it is one, it opens there, unless something else was opened or written to since,
 * or the start field shown there is in use.
 */
let askedInAgents: { chat: string; over: OpenConversation } | null = null;

function isAskedInAgents(chat: string): boolean {
  if (askedInAgents?.chat !== chat) return false;
  return isStillOpen(askedInAgents.over) && !isStartFieldInUse();
}

export function ChatSidePane({ compact = false }: { compact?: boolean }) {
  const { t } = useI18n();
  const open = useAppStore((s) => s.chatSidePaneOpen);
  const setOpen = useAppStore((s) => s.setChatSidePaneOpen);
  const activePage = useAppStore((s) => s.activePage);
  const activeDestination = useAppStore((s) => s.activeDestination);
  const threads = useAppStore((s) => s.agentThreads);
  const activeThreadId = useAppStore((s) => s.activeThreadId);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const paneThreadId = useAppStore((s) => s.chatPaneThreadId);
  const setPaneThreadId = useAppStore((s) => s.setChatPaneThreadId);
  const activeAiStream = useAppStore((s) => s.activeAiStream);
  const aiConfig = useAppStore((s) => s.aiConfig);
  const aiConfigLoading = useAppStore((s) => s.aiConfigLoading);
  const aiConfigHydrated = useAppStore((s) => s.aiConfigHydrated);
  const loadAiConfig = useAppStore((s) => s.loadAiConfig);
  const sendAgentMessage = useAppStore((s) => s.sendAgentMessage);
  const cancelActiveAiStream = useAppStore((s) => s.cancelActiveAiStream);
  const forkAgentThread = useAppStore((s) => s.forkAgentThread);
  const applyAiProposedChange = useAppStore((s) => s.applyAiProposedChange);
  const rejectAiProposedChange = useAppStore((s) => s.rejectAiProposedChange);
  const answerAiQuestion = useAppStore((s) => s.answerAiQuestion);
  const openAiReportDialog = useAppStore((s) => s.openAiReportDialog);
  const openPage = useAppStore((s) => s.openPage);
  const saveMadeFrom = useSaveMadeFrom();
  const navigate = useAppStore((s) => s.navigate);
  const openSettingsSection = useAppStore((s) => s.openSettingsSection);
  const pushToast = useAppStore((s) => s.pushToast);

  const [paneWidth, setPaneWidth] = useState(380);
  const [dragging, setDragging] = useState(false);
  const [copiedMsgId, setCopiedMsgId] = useState<string | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const logRef = useRef<HTMLDivElement | null>(null);

  const currentThread = useMemo(() => {
    const id = paneThreadId ?? activeThreadId;
    return id ? threads.find((th) => th.id === id) ?? null : null;
  }, [paneThreadId, activeThreadId, threads]);

  // The text is the thread's own, as in Agents. With no thread to show the pane has a new chat, and
  // keeps to it once it is written in.
  const chat = useMemo(
    () => (isPaneChat(paneThreadId) ? paneThreadId : newPaneChat(vaultPath)),
    [paneThreadId, vaultPath],
  );
  const place: PromptToSend['place'] = currentThread
    ? { of: 'thread', vaultPath, threadId: currentThread.id }
    : { of: 'paneChat', vaultPath, chat };
  const { text: draft, setText } = usePromptDraft(place, currentThread?.title);
  const hasThread = currentThread !== null;
  const setDraft = useCallback(
    (next: Parameters<typeof setText>[0]) => {
      if (!hasThread) setPaneThreadId(chat);
      setText(next);
    },
    [setText, hasThread, chat, setPaneThreadId],
  );

  const isStreamingThis = currentThread !== null && activeAiStream?.threadId === currentThread.id;

  const contextLabel =
    activeDestination === 'journal'
      ? t('navJournal')
      : activePage?.title || t('navAllPages');

  useAndroidBackHandler(Boolean(compact && open), BACK_PRIORITY.MODAL, () => {
    if (isStreamingThis) {
      void cancelActiveAiStream();
    } else {
      setOpen(false);
    }
  });

  useEffect(() => {
    if (open) {
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [open]);

  useEffect(() => {
    if (!open || aiConfigHydrated || aiConfigLoading) return;
    if (!isTauriRuntime() && !isWasmRuntime()) return;
    void loadAiConfig().catch(() => {});
  }, [open, aiConfigHydrated, aiConfigLoading, loadAiConfig]);

  useEffect(() => {
    if (!open || !logRef.current) return;
    logRef.current.scrollTop = logRef.current.scrollHeight;
  }, [open, currentThread?.messages.length, activeAiStream?.text, activeAiStream?.toolSteps.length]);

  // Closed, the pane keeps a new chat that is written or on its way.
  useEffect(
    () => () => {
      const { chatPaneThreadId: id, vaultPath: notebook } = useAppStore.getState();
      if (id === null) return;
      if (!isPaneChat(id)) leavePaneThread(id);
      else if (!isPromptInUse({ of: 'paneChat', vaultPath: notebook, chat: id })) {
        setPaneThreadId(null);
      }
    },
    [setPaneThreadId],
  );

  // Listen to live dictation insertions targeted at chat
  useEffect(() => {
    if (!open) return;
    const onInsert = (ev: Event) => {
      const detail = (ev as CustomEvent<{ text?: string; target?: string }>).detail;
      if (!detail?.text || detail.target !== 'chat') return;
      setDraft((prev) => (prev ? `${prev} ${detail.text}` : detail.text ?? ''));
      inputRef.current?.focus();
    };
    window.addEventListener('brulion:dictation-insert', onInsert);
    return () => window.removeEventListener('brulion:dictation-insert', onInsert);
  }, [open, setDraft]);

  const handleResizePointerDown = (e: React.PointerEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = paneWidth;
    setDragging(true);
    const onMove = (moveEv: PointerEvent) => {
      const delta = startX - moveEv.clientX;
      setPaneWidth(Math.min(420, Math.max(360, startW + delta)));
    };
    const onUp = () => {
      setDragging(false);
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  };

  const handleResizeKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.key === 'ArrowLeft') {
      e.preventDefault();
      setPaneWidth((w) => Math.min(420, w + 8));
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      setPaneWidth((w) => Math.max(360, w - 8));
    } else if (e.key === 'Home') {
      e.preventDefault();
      setPaneWidth(360);
    } else if (e.key === 'End') {
      e.preventDefault();
      setPaneWidth(420);
    }
  };

  const handleSend = async (e?: FormEvent) => {
    e?.preventDefault();
    if (isStreamingThis || !draft.trim()) return;
    // The message goes to the thread that is shown, which stays what it is; a new one is filed
    // under what is open beside it.
    const isBusy = currentThread?.state === 'working' || currentThread?.state === 'waiting';
    const { project, mode } = currentThread ?? { project: contextLabel, mode: 'notes' as const };
    // (From here on the pane stays with this conversation, whatever Agents shows.)
    setPaneThreadId(currentThread?.id ?? chat);
    let made: string | null = null;
    await sendPrompt({
      place,
      text: draft,
      name: currentThread?.title ?? '',
      project,
      deliver: (sent, isBehind) =>
        sendAgentMessage({
          ...sent,
          openedAtSend: null,
          threadId: currentThread?.id,
          message: draft,
          project,
          mode,
          ...(isBehind || isBusy ? { deliveryMode: 'queue' } : {}),
          onThread: (id, isTaken) => {
            sent.onThread?.(id, isTaken);
            // A new chat is that thread now, unless the pane shows another by then.
            const store = useAppStore.getState();
            if (currentThread || store.chatPaneThreadId !== chat) return;
            made = id;
            if (store.chatSidePaneOpen) setPaneThreadId(id);
            else if (store.activeDestination !== 'agents') leavePaneThread(id);
            else if (isAskedInAgents(chat)) {
              store.selectAgentThread(id);
              setPaneThreadId(null);
            } else {
              // (Not under the eyes of who is in Agents: the pane shows it when it is opened again.)
              setPaneThreadId(id);
            }
          },
        }),
    });
    // (That was asked for this message alone, not for the one sent after a refusal.)
    if (askedInAgents?.chat === chat) askedInAgents = null;
    // (A thread that was not saved is gone, and its message is in the new chat again.)
    const { agentThreads, chatPaneThreadId } = useAppStore.getState();
    const isMadeGone = made !== null && !agentThreads.some((th) => th.id === made);
    if (isMadeGone && chatPaneThreadId === made && isPromptInUse(place)) setPaneThreadId(chat);
  };

  const handleKeyDown = (e: KeyboardEvent) => {
    // Escape inside an IME composition cancels the composition, not the pane.
    if (e.nativeEvent.isComposing || e.keyCode === 229) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      if (isStreamingThis) {
        void cancelActiveAiStream();
      } else {
        setOpen(false);
      }
    }
  };

  const handleCopyMessage = async (msg: AgentMessage) => {
    try {
      await navigator.clipboard?.writeText(msg.text);
    } catch {
      // ignore clipboard errors
    }
    setCopiedMsgId(msg.id);
    window.setTimeout(() => setCopiedMsgId((cur) => (cur === msg.id ? null : cur)), 2000);
  };

  const handleSaveDrawingToCurrentPage = async (drawing: AgentDrawingPreview): Promise<string | null> => {
    if (!activePage) return null;
    const safeSvg = sanitizeSvgMarkup(drawing.svg);
    if (!safeSvg) return null;
    const block = `\n\n\`\`\`svg\n${safeSvg}\n\`\`\`\n`;
    await saveMadeFrom(activePage, `${activePage.content}${block}`, activePage.content);
    pushToast({
      id: `chat-drawing-saved-${Date.now()}`,
      message: t('aiChatDrawingSaved', { page: activePage.title }),
      tone: 'success',
    });
    return activePage.title;
  };

  if (!open) return null;

  const messages = currentThread?.messages ?? [];
  const hasWaitingQuestion = messages.some(
    (m) => m.question && !m.question.selectedOptionId && !m.question.customAnswer,
  );
  const isAiConfigPending =
    aiConfigLoading ||
    ((isTauriRuntime() || isWasmRuntime()) && !aiConfigHydrated && aiConfig.provider === 'none');
  const aiConfigured = isAiConfigConfigured(aiConfig);

  return (
    <>
      {open && compact ? (
        <div
          className="chat-pane-scrim"
          aria-hidden="true"
          onClick={() => setOpen(false)}
        />
      ) : null}

      {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a dialog or alert handles its own keys (Escape, Tab, Enter); eslint-plugin-jsx-a11y allows key handlers on them by default, oxlint does not */}
      <aside
        id="chat-pane"
        className="chat-pane"
        data-testid="chat-pane"
        data-open={open ? 'true' : 'false'}
        role={compact ? 'dialog' : 'complementary'}
        aria-modal={compact && open ? true : undefined}
        aria-label={t('aiChatPaneTitle')}
        style={!compact ? ({ '--asm-pane-width': `${paneWidth}px` } as React.CSSProperties) : undefined}
        onKeyDown={handleKeyDown}
      >
        {compact ? <div className="mobile-sheet-handle" aria-hidden="true" /> : null}

        {!compact ? (
          <div
            className="chat-pane__resizer"
            role="separator"
            aria-orientation="vertical"
            aria-label={t('aiChatPaneResize')}
            aria-valuemin={360}
            aria-valuemax={420}
            aria-valuenow={paneWidth}
            tabIndex={0}
            data-dragging={dragging ? 'true' : 'false'}
            data-testid="chat-pane-resizer"
            onPointerDown={handleResizePointerDown}
            onKeyDown={handleResizeKeyDown}
          />
        ) : null}

        <header className="chat-pane__head">
          <span className="chat-pane__title">{t('aiChatPaneTitle')}</span>
          <div className="chat-pane__context">
            <Chip kind="neutral" data-testid="chat-pane-context">
              {currentThread
                ? t('aiChatPaneThread', { title: currentThread.title })
                : t('aiChatPaneContext', { page: contextLabel })}
            </Chip>
          </div>
          <button
            type="button"
            className="asm-icon-btn"
            aria-label={t('aiChatPaneNew')}
            title={t('aiChatPaneNew')}
            data-testid="chat-pane-new"
            onClick={() => setPaneThreadId(newPaneChat(vaultPath, paneThreadId))}
          >
            <Plus size={16} />
          </button>
          <button
            type="button"
            className="asm-icon-btn"
            aria-label={t('aiChatPaneOpenInAgents')}
            title={t('aiChatPaneOpenInAgents')}
            data-testid="chat-pane-open-agents"
            onClick={() => {
              setOpen(false);
              // (Agents is opened with the threads of all projects.)
              askedInAgents =
                !currentThread && getOutgoingLine(place)
                  ? { chat, over: { ...openConversation(), activeProjectFilter: null } }
                  : null;
              void navigate({
                destination: 'agents',
                ...(currentThread ? { threadId: currentThread.id } : {}),
              });
            }}
          >
            <ExternalLink size={15} />
          </button>
          <button
            type="button"
            className="asm-icon-btn"
            aria-label={t('aiChatPaneClose')}
            title={t('aiChatPaneClose')}
            data-testid="chat-pane-close"
            onClick={() => setOpen(false)}
          >
            <X size={16} />
          </button>
        </header>

        <div
          ref={logRef}
          className="chat-pane__log"
          role="log"
          aria-live="polite"
          aria-relevant="additions"
          data-testid="chat-pane-log"
        >
          {messages.length === 0 && !isStreamingThis ? (
            <div className="chat-pane__empty">
              {isAiConfigPending ? (
                <div data-testid="chat-pane-config-loading" role="status">
                  <Spinner size={18} label={t('loading')} />
                </div>
              ) : !aiConfigured ? (
                <>
                  <p>{t('aiChatPaneNoProvider')}</p>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    data-testid="chat-pane-open-settings"
                    onClick={() => {
                      setOpen(false);
                      void openSettingsSection('ai');
                    }}
                  >
                    {t('aiChatPaneOpenSettings')}
                  </Button>
                </>
              ) : currentThread ? null : (
                <p>{t('aiChatPaneEmpty')}</p>
              )}
            </div>
          ) : null}

          {messages.map((msg, idx) => {
            const isLast = idx === messages.length - 1 && !isStreamingThis;
            if (msg.role === 'user') {
              return (
                <div key={msg.id} className="agent-msg-user">
                  {msg.text}
                </div>
              );
            }
            const precedingPrompt =
              idx > 0 && messages[idx - 1]?.role === 'user' ? messages[idx - 1]!.text : undefined;
            return (
              <article
                key={msg.id}
                className="agent-msg-assistant chat-msg"
                data-testid={`chat-msg-${msg.id}`}
                data-streaming="false"
                data-last={isLast ? 'true' : 'false'}
              >
                <ChatThinking thinking={msg.thinking} streaming={false} />
                <div className="chat-msg__body">
                  <ChatMarkdownBody text={msg.text} testId="chat-pane-msg-markdown" />
                </div>

                {msg.proposedChanges && msg.proposedChanges.length > 0 && currentThread ? (
                  <ChatChanges
                    changes={msg.proposedChanges}
                    onOpenPage={(pid) => void openPage(pid)}
                    onApply={(c, o) => applyAiProposedChange(currentThread.id, msg.id, c, o)}
                    onReject={(cid) => rejectAiProposedChange(currentThread.id, msg.id, cid)}
                    onApplyAll={async () => {
                      for (const c of msg.proposedChanges ?? []) {
                        if (c.status !== 'applied' && c.status !== 'rejected') {
                          await applyAiProposedChange(currentThread.id, msg.id, c);
                        }
                      }
                    }}
                    onDismissAll={async () => {
                      for (const c of msg.proposedChanges ?? []) {
                        if (c.status !== 'applied' && c.status !== 'rejected') {
                          await rejectAiProposedChange(currentThread.id, msg.id, c.id);
                        }
                      }
                    }}
                  />
                ) : null}

                {msg.question && currentThread ? (
                  <ChatQuestionOptions
                    question={msg.question}
                    isLatest={isLast}
                    onAnswer={(ans) => void answerAiQuestion(currentThread.id, msg.id, ans)}
                  />
                ) : null}

                {msg.drawings?.map((d) => (
                  <ChatDrawingPreview
                    key={d.id}
                    drawing={d}
                    onSaveToNote={activePage ? handleSaveDrawingToCurrentPage : undefined}
                  />
                ))}

                <div
                  className="chat-msg__actions"
                  role="toolbar"
                  aria-label={t('aiChatMessageActions')}
                >
                  <button
                    type="button"
                    className="asm-icon-btn"
                    aria-label={t('aiChatCopy')}
                    title={t('aiChatCopy')}
                    data-testid="chat-msg-copy"
                    onClick={() => void handleCopyMessage(msg)}
                  >
                    {copiedMsgId === msg.id ? <Check size={14} /> : <Copy size={14} />}
                  </button>
                  {currentThread ? (
                    <button
                      type="button"
                      className="asm-icon-btn"
                      aria-label={t('aiChatForkHere')}
                      title={t('aiChatForkHere')}
                      data-testid="chat-msg-fork"
                      onClick={async () => {
                        const forked = await forkAgentThread(currentThread.id, msg.id);
                        if (forked) setPaneThreadId(forked.id);
                      }}
                    >
                      <GitBranch size={14} />
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="asm-icon-btn"
                    aria-label={t('aiChatReport')}
                    title={t('aiChatReport')}
                    data-testid="chat-msg-report"
                    onClick={() =>
                      openAiReportDialog({
                        responseText: msg.text,
                        promptText: precedingPrompt,
                        modelName: currentThread?.model,
                        placeCode: 'sidepane',
                      })
                    }
                  >
                    <Flag size={14} />
                  </button>
                </div>
              </article>
            );
          })}

          {isStreamingThis && activeAiStream ? (
            <article
              className="agent-msg-assistant chat-msg"
              data-testid={`chat-msg-${activeAiStream.messageId}`}
              data-streaming="true"
              aria-busy="true"
            >
              <span className="sp-sr" role="status">
                {t('aiChatStreamingAria')}
              </span>
              <ChatWorklog
                steps={activeAiStream.toolSteps}
                streaming={true}
                startedAtMs={activeAiStream.startedAtMs}
              />
              <ChatThinking thinking={activeAiStream.thinking} streaming={true} />
              <div className="chat-msg__body">
                {activeAiStream.text ? (
                  <ChatMarkdownBody text={activeAiStream.text} testId="chat-pane-stream-markdown" />
                ) : null}
                <span className="chat-caret" data-testid="chat-caret" aria-hidden="true" />
              </div>
              {activeAiStream.proposedChanges.length > 0 && currentThread ? (
                <ChatChanges
                  changes={activeAiStream.proposedChanges}
                  streaming={true}
                  onOpenPage={(pid) => void openPage(pid)}
                  onApply={(c, o) =>
                    applyAiProposedChange(currentThread.id, activeAiStream.messageId, c, o)
                  }
                  onReject={(cid) =>
                    rejectAiProposedChange(currentThread.id, activeAiStream.messageId, cid)
                  }
                />
              ) : null}
            </article>
          ) : null}
        </div>

        <footer className="chat-pane__composer">
          <form className="agents-composer" onSubmit={(e) => void handleSend(e)}>
            <textarea
              ref={inputRef}
              className="b-field"
              rows={2}
              value={draft}
              placeholder={
                hasWaitingQuestion
                  ? t('aiChatQuestionWaiting')
                  : currentThread
                    ? t('aiChatPaneThreadPlaceholder')
                    : t('aiChatPanePlaceholder')
              }
              data-testid="chat-pane-input"
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                // An IME composition owns its keys: Enter confirms the composed text (Chromium:
                // `isComposing`; WebKit fires the confirming Enter with `keyCode` 229).
                if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                if (enterSends(e)) {
                  e.preventDefault();
                  void handleSend();
                }
              }}
            />
            {isStreamingThis ? (
              <Button
                type="button"
                variant="secondary"
                size="sm"
                className="chat-stop-btn"
                aria-label={t('aiChatStop')}
                data-testid="chat-stop"
                onClick={() => void cancelActiveAiStream()}
              >
                <span className="chat-stop-btn__glyph" aria-hidden="true" />
                <span className="chat-stop-btn__label">{t('aiChatStop')}</span>
              </Button>
            ) : (
              <Button
                type="submit"
                variant="primary"
                size="sm"
                disabled={draft.trim().length === 0 || hasWaitingQuestion}
                data-testid="chat-send"
                icon={<Send size={14} />}
              >
                {t('agentsSend')}
              </Button>
            )}
          </form>
        </footer>
      </aside>
    </>
  );
}
