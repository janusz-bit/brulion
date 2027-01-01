//! ACP session OS worker thread: prompt block construction, queue/steer dispatch, local stdio
//! and remote stream turn loops, reconnect and lost-turn settlement.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use brulion_acp::{
    Block, Client, LineSink, McpServer, TurnInput,
    remote::{End, RemoteTurnState, StreamEvent},
};
use brulion_host::Clock;
use brulion_qtjson::Value as QtValue;
use tauri::Runtime;

use super::dto::{AcpEventDto, AcpMessageDto};
use super::session::{
    AcpPromptPicture, SessionMsg, SessionThreadCtx, TurnTracker, UnsentPrompt,
    choose_permission_option, emit_and_buffer_event, handle_client_events, let_go_of_unsent,
    make_status_event, set_aside_unsent,
};
use super::{
    HostClock, REMOTE_FLUSH_LIMIT, TURN_WAIT_SECONDS, bump_chat_live_revision, current_utc_ms,
    next_id, truncate_str,
};
use crate::acp_delivery::{Offer, Ticket};
use crate::acp_remote_stream::{LinkFailure, RemoteAgentTarget, RemoteLink};

/// Most files a message's @-mentions hand to the agent as links (docs/CODE-FILES.md).
const MAX_MENTIONED_FILES: usize = 10;

/// Links to the files of a code thread's `folder` the prompt names with "@": the text keeps the
/// "@path" itself.
pub(super) fn mentioned_file_blocks(folder: &str, prompt: &str) -> Vec<Block> {
    crate::code_mode::mentioned_project_files(Path::new(folder), prompt, MAX_MENTIONED_FILES)
        .into_iter()
        .filter_map(|relative| {
            let uri = crate::remote_threads::notebook_file_uri(Some(folder), &relative);
            let name = relative.rsplit('/').next().unwrap_or(&relative);
            (!uri.is_empty()).then(|| Block::link(&uri, name, ""))
        })
        .collect()
}

/// A prompt's blocks: its text, then its pictures.
fn prompt_blocks(prompt: &str, pictures: &[AcpPromptPicture]) -> Vec<Block> {
    let mut blocks = vec![Block::text_block(prompt)];
    blocks.extend(
        pictures
            .iter()
            .map(|p| Block::image(&p.data, &p.mime_type, &p.uri, &p.name)),
    );
    blocks
}

fn build_turn_config(
    initial_config: &BTreeMap<String, String>,
    mode: Option<&str>,
) -> BTreeMap<String, QtValue> {
    let mut config = BTreeMap::new();
    for (k, v) in initial_config {
        let key = k.trim();
        let val = v.trim();
        if !key.is_empty() && !val.is_empty() {
            config.insert(key.to_owned(), QtValue::from(val));
        }
    }
    if let Some(m) = mode.map(str::trim).filter(|m| !m.is_empty()) {
        config.insert("mode".to_owned(), QtValue::from(m));
    }
    config
}

pub(super) fn apply_bool_config(
    config: &mut BTreeMap<String, QtValue>,
    bool_config: &BTreeMap<String, bool>,
) {
    for (k, v) in bool_config {
        let key = k.trim();
        if !key.is_empty() && !config.contains_key(key) {
            config.insert(key.to_owned(), QtValue::Bool(*v));
        }
    }
}

pub(super) fn build_open_turn_input(
    working_dir: &str,
    mcp_servers: &[McpServer],
    resume_acp_session_id: Option<&str>,
    initial_config: &BTreeMap<String, String>,
) -> TurnInput {
    let resume = resume_acp_session_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_owned();
    TurnInput {
        cwd: working_dir.to_owned(),
        mcp_servers: mcp_servers.to_vec(),
        resume,
        config: build_turn_config(initial_config, None),
        ..TurnInput::default()
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_prompt_turn_input(
    working_dir: &str,
    mcp_servers: &[McpServer],
    session_already_open: bool,
    session_resumed: bool,
    resume_acp_session_id: Option<&str>,
    first_prompt_context: Option<&str>,
    initial_config: &BTreeMap<String, String>,
    turn_id: &str,
    prompt: &str,
    pictures: &[AcpPromptPicture],
    mentions: Vec<Block>,
    mode: Option<&str>,
) -> TurnInput {
    let mut blocks = prompt_blocks(prompt, pictures);
    blocks.extend(mentions);
    let prefix = first_prompt_context
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let first_prompt = match prefix {
        Some(ctx_prefix) => {
            let mut out = Vec::with_capacity(blocks.len() + 1);
            out.push(Block::text_block(ctx_prefix));
            out.extend(blocks.iter().cloned());
            out
        }
        None => blocks.clone(),
    };
    // When `client.open()` already finished establishing a fresh (non-resumed) session,
    // `brulion_acp::Client::send_prompt` sends `input.prompt` rather than `input.first_prompt`
    // because `t.fresh` was cleared when the `open_only` turn ended. Include the handoff context
    // in `prompt` in that case so it is delivered exactly once on the first user turn.
    let prompt_for_wire = if session_already_open && !session_resumed && prefix.is_some() {
        first_prompt.clone()
    } else {
        blocks
    };
    let resume = if session_already_open {
        String::new()
    } else {
        resume_acp_session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("")
            .to_owned()
    };
    TurnInput {
        cwd: working_dir.to_owned(),
        mcp_servers: mcp_servers.to_vec(),
        first_prompt,
        prompt: prompt_for_wire,
        resume,
        config: build_turn_config(initial_config, mode),
        turn_id: turn_id.to_owned(),
        ..TurnInput::default()
    }
}

/// Hands the turn's message to the client; false when a turn runs in the session already.
fn start_prompt_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    turn_id: &str,
    prompt: &str,
    pictures: &[AcpPromptPicture],
    mode: Option<&str>,
) -> bool {
    let session_already_open = !client.session_id(&ctx.session_id).is_empty();
    // A project's thread of this computer: a paired device's files are not here, and a thread of
    // the notes has no project folder.
    let in_project = {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        !guard.project.is_empty()
    };
    let mut mentions = if in_project && ctx.remote.is_none() {
        mentioned_file_blocks(&ctx.working_dir, prompt)
    } else {
        Vec::new()
    };
    // Stage 4: collect untrusted-fenced `prompt-sections` + `agent/pre-step` extra_contexts
    // (purely advisory blocks; NEVER modifies or drops the user's prompt or security scope).
    let plugin_context_blocks = super::plugin_hooks::collect_acp_turn_plugin_context(
        ctx,
        tracker,
        turn_id,
        prompt,
        mode.unwrap_or("notes"),
    );
    for block_md in plugin_context_blocks {
        mentions.push(Block::text_block(&block_md));
    }
    let mut input = build_prompt_turn_input(
        &ctx.working_dir,
        &ctx.mcp_servers,
        session_already_open,
        ctx.session_resumed,
        ctx.resume_acp_session_id.as_deref(),
        ctx.first_prompt_context.as_deref(),
        &ctx.initial_config,
        turn_id,
        prompt,
        pictures,
        mentions,
        mode,
    );
    apply_bool_config(&mut input.config, &ctx.initial_bool_config);
    input.session_meta = ctx.session_meta.clone();
    if !client.prompt(&ctx.session_id, input) {
        return false;
    }
    // Consume one-shot handoff context and initial config only once accepted.
    ctx.first_prompt_context = None;
    ctx.initial_config.clear();
    ctx.initial_bool_config.clear();
    true
}

#[allow(clippy::too_many_arguments)]
fn dispatch_prompt_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    turn_id: String,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    mode: Option<String>,
    ticket: Option<Ticket>,
) -> Result<(), String> {
    if let Some(link) = tracker
        .link
        .as_ref()
        .filter(|_| !client.running(&ctx.session_id))
    {
        // (Before the client: it may write the message at once.)
        link.expect_prompt();
    }
    if start_prompt_turn(
        ctx,
        client,
        tracker,
        &turn_id,
        &prompt,
        &pictures,
        mode.as_deref(),
    ) {
        begin_turn(ctx, tracker, turn_id, prompt, pictures, mode, ticket);
        Ok(())
    } else {
        Err("A turn is already in progress in this ACP session".to_owned())
    }
}

/// Dispatches a bounded `agent/turn-stopping` follow-up prompt on the same turn (strictly capped
/// at `MAX_TURN_CONTINUATIONS = 2` by the caller).
pub(super) fn dispatch_continuation_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    follow_up_prompt: String,
) -> bool {
    let turn_id = tracker.turn_id.clone().unwrap_or_else(|| next_id("turn"));
    let session_already_open = !client.session_id(&ctx.session_id).is_empty();
    let mut input = build_prompt_turn_input(
        &ctx.working_dir,
        &ctx.mcp_servers,
        session_already_open,
        ctx.session_resumed,
        ctx.resume_acp_session_id.as_deref(),
        None,
        &ctx.initial_config,
        &turn_id,
        &follow_up_prompt,
        &[],
        Vec::new(),
        None,
    );
    input.session_meta = ctx.session_meta.clone();
    client.prompt(&ctx.session_id, input)
}

/// Enqueues `prompt` onto the session's queue while a turn is already active.
fn enqueue_session_prompt<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    ticket: Option<Ticket>,
) -> Result<(), String> {
    {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if guard.queued_prompts.len() >= 20 {
            return Err("Too many queued messages".to_owned());
        }
        guard.queued_prompts.push_back(prompt.clone());
    }
    ctx.keep_queued_pictures(&prompt, pictures);
    ctx.keep_queued_ticket(&prompt, ticket);
    bump_chat_live_revision();
    Ok(())
}

/// Atomically pops `prompt` from the front of `queued_prompts` and appends it to `messages` under
/// the same snapshot lock so app exit (`end_conversation`) never observes a gap where `prompt` is
/// in neither place. Returns `false` if `end_conversation` already drained the queue into
/// `messages` (preventing duplicates).
fn begin_turn_from_queue<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    tracker: &mut TurnTracker,
    turn_id: String,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    ticket: Option<Ticket>,
) -> bool {
    let message_id = next_id("acp_msg");
    {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if guard.conversation_ended
            || guard.queued_prompts.front().map(String::as_str) != Some(prompt.as_str())
        {
            return false;
        }
        guard.queued_prompts.pop_front();
        guard.status = "working".to_owned();
        guard.error = None;
        guard.ended_at_ms = None;
        guard.push_message(AcpMessageDto {
            id: message_id.clone(),
            role: "user".to_owned(),
            text: prompt.clone(),
            thoughts: None,
            status: Some("done".to_owned()),
            turn_id: Some(turn_id.clone()),
            timestamp_ms: current_utc_ms(),
        });
    }
    ctx.unsent_prompt = tracker.link.is_some().then(|| UnsentPrompt {
        turn_id: turn_id.clone(),
        message_id,
        prompt,
        pictures,
        mode: None,
        ticket,
        is_second_try: false,
        line: 0,
    });
    tracker.turn_id = Some(turn_id.clone());
    tracker.assistant_msg_id = Some(next_id("acp_msg"));
    tracker.prev_text.clear();
    let event = make_status_event(&ctx.session_id, "working", None, Some(turn_id));
    emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
    true
}

/// Peeks the next queued prompt, dispatches it to the agent, and only removes it from
/// `queued_prompts` in the same lock acquisition that appends it to `messages`.
pub(super) fn dispatch_next_queued_prompt<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    unhold: bool,
) -> Result<bool, String> {
    let next_prompt = {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if unhold {
            guard.queue_held = false;
        }
        if guard.queue_held || guard.conversation_ended || client.running(&ctx.session_id) {
            return Ok(false);
        }
        guard.queued_prompts.front().cloned()
    };
    let Some(next_prompt) = next_prompt else {
        return Ok(false);
    };
    let next_turn = next_id("turn");
    let pictures = ctx.peek_queued_pictures(&next_prompt);
    if let Some(link) = tracker
        .link
        .as_ref()
        .filter(|_| !client.running(&ctx.session_id))
    {
        link.expect_prompt();
    }
    {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if guard.conversation_ended
            || guard.queued_prompts.front().map(String::as_str) != Some(next_prompt.as_str())
        {
            if let Some(link) = tracker.link.as_ref() {
                link.forget_prompt();
            }
            return Ok(false);
        }
    }
    if !start_prompt_turn(
        ctx,
        client,
        tracker,
        &next_turn,
        &next_prompt,
        &pictures,
        None,
    ) {
        if let Some(link) = tracker.link.as_ref() {
            link.forget_prompt();
        }
        return Err("A turn is already in progress in this ACP session".to_owned());
    }
    let pictures = ctx.take_queued_pictures(&next_prompt);
    let ticket = ctx.take_queued_ticket(&next_prompt);
    Ok(begin_turn_from_queue(
        ctx,
        tracker,
        next_turn,
        next_prompt,
        pictures,
        ticket,
    ))
}

/// The turn of `prompt` runs from now on, or is about to: the conversation has the message.
fn begin_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    tracker: &mut TurnTracker,
    turn_id: String,
    prompt: String,
    pictures: Vec<AcpPromptPicture>,
    mode: Option<String>,
    ticket: Option<Ticket>,
) {
    let message_id = next_id("acp_msg");
    ctx.unsent_prompt = tracker.link.is_some().then(|| UnsentPrompt {
        turn_id: turn_id.clone(),
        message_id: message_id.clone(),
        prompt: prompt.clone(),
        pictures,
        mode,
        ticket,
        is_second_try: false,
        line: 0,
    });
    tracker.turn_id = Some(turn_id.clone());
    tracker.assistant_msg_id = Some(next_id("acp_msg"));
    tracker.prev_text.clear();
    {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.status = "working".to_owned();
        guard.error = None;
        guard.ended_at_ms = None;
        guard.push_message(AcpMessageDto {
            id: message_id,
            role: "user".to_owned(),
            text: prompt,
            thoughts: None,
            status: Some("done".to_owned()),
            turn_id: Some(turn_id.clone()),
            timestamp_ms: current_utc_ms(),
        });
    }
    let event = make_status_event(&ctx.session_id, "working", None, Some(turn_id));
    emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
}

/// The client of the session, its session being made: its lines go to the program, or through
/// `link` to the paired computer.
fn open_session_client<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    link: Option<&Rc<RemoteLink>>,
) -> Client {
    let sink: LineSink = if let Some(link) = link {
        let link = Rc::clone(link);
        Box::new(move |bytes: &[u8]| link.write(bytes))
    } else {
        let writer = Arc::clone(&ctx.stdin_writer);
        Box::new(move |bytes: &[u8]| {
            let mut guard = writer.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(stdin) = guard.as_mut()
                && let Err(err) = stdin.write_all(bytes).and_then(|()| stdin.flush())
            {
                log::warn!("Local ACP stdin write failed: {err}");
            }
        })
    };

    let mut client = Client::new(sink, env!("CARGO_PKG_VERSION"));
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(HostClock::new());
    client.set_clock(clock);

    let mut open_input = build_open_turn_input(
        &ctx.working_dir,
        &ctx.mcp_servers,
        ctx.resume_acp_session_id.as_deref(),
        &ctx.initial_config,
    );
    apply_bool_config(&mut open_input.config, &ctx.initial_bool_config);
    open_input.session_meta = ctx.session_meta.clone();
    client.open(&ctx.session_id, open_input);
    client
}

fn open_remote_link<R: Runtime>(
    ctx: &SessionThreadCtx<R>,
    target: &RemoteAgentTarget,
) -> Result<Rc<RemoteLink>, String> {
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(HostClock::new());
    let answers = Arc::clone(&ctx.http_answers);
    RemoteLink::open(target.clone(), answers, clock).map(Rc::new)
}

/// The messages whose turns were stopped before the computer had them, now that `link` is over: those
/// that did not leave go back, for `reason`. Answers what is left for the thread to say
/// ([`tell_untold`]).
fn settle_stopped<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    link: &RemoteLink,
    reason: &str,
) -> Vec<Offer> {
    let mut untold = Vec::new();
    for stopped in std::mem::take(&mut ctx.stopped_unsent) {
        if link.has_taken(stopped.line) {
            continue;
        }
        if link.may_have_line(stopped.line) {
            untold.push(Offer {
                session_id: ctx.session_id.clone(),
                message_id: stopped.message_id,
                reason: LinkFailure::Doubtful.text(link.target()),
            });
        } else {
            untold.extend(ctx.give_back_or_tell(stopped.ticket, stopped.message_id, reason));
        }
    }
    untold
}

/// The prompts that wait in the queue join the conversation, and are offered back to their windows.
/// Answers as [`settle_stopped`].
fn give_back_waiting<R: Runtime>(ctx: &mut SessionThreadCtx<R>, reason: &str) -> Vec<Offer> {
    let waiting = {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.end_unfinished_answer();
        guard.keep_waiting_prompts();
        std::mem::take(&mut guard.kept_prompts)
    };
    let mut untold = Vec::new();
    for (message_id, prompt) in waiting {
        let ticket = ctx.take_queued_ticket(&prompt);
        untold.extend(ctx.give_back_or_tell(ticket, message_id, reason));
    }
    untold
}

/// No window waits for these messages: they stay in the thread, which says why they were not sent.
fn tell_untold<R: Runtime>(ctx: &SessionThreadCtx<R>, untold: &[Offer]) {
    for offer in untold {
        crate::remote_threads::tell_why_unsent(&ctx.app, offer);
    }
}

/// The session is over, for `reason`: what was being written stays as it stands, a turn that runs
/// fails, and the thread gets it all.
fn end_session<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    mut reason: String,
) {
    // What did not leave this device does not hear that it may have arrived.
    let mut for_waiting = reason.clone();
    let mut untold = Vec::new();
    let is_remote = tracker.link.is_some();
    if let Some(link) = tracker.link.clone() {
        if link.may_have_arrived() && ctx.unsent_prompt.take().is_some() {
            // (Sent again it might be done twice: the thread keeps it, and says so.)
            link.forget_prompt();
            reason = LinkFailure::Doubtful.text(link.target());
        }
        let is_about_one = [LinkFailure::Doubtful, LinkFailure::AnswerLost]
            .iter()
            .any(|failure| failure.text(link.target()) == reason);
        if is_about_one {
            for_waiting = LinkFailure::connection_lost().text(link.target());
        }
        // (What waits in it goes nowhere any more.)
        link.stop();
        untold = settle_stopped(ctx, &link, &for_waiting);
    }
    if let Some(unsent) = ctx
        .unsent_prompt
        .take_if(|_| !client.running(&ctx.session_id))
    {
        // (No turn of the client's tells of it below.)
        untold.extend(ctx.give_back_or_tell(unsent.ticket, unsent.message_id, &for_waiting));
    }
    let waiting = give_back_waiting(ctx, &for_waiting);
    if is_remote {
        untold.extend(waiting);
    }
    client.closed(&reason);
    handle_client_events(ctx, client, tracker);
    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
    if guard.status != "stopped" && guard.status != "error" {
        guard.status = "stopped".to_owned();
    }
    guard.pending_approvals.clear();
    drop(guard);
    // (The session is forgotten by its thread, before its follower would look again.)
    crate::remote_threads::keep_ended_acp_session(&ctx.app, &ctx.session_id);
    tell_untold(ctx, &untold);
    if let Some(reply) = ctx.startup_tx.take() {
        let _ = reply.send(Err(reason));
    }
}

/// The computer gave up the stream while nothing was said in it (it was started again, the phone
/// slept for long, another thread took its agent), which this side learns from the message it sends:
/// the message goes through a new stream, into the same session of the agent. False: it cannot.
fn reconnect_with_prompt<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) -> bool {
    let acp_session_id = {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.acp_session_id.clone()
    };
    let Some(target) = ctx.remote.clone() else {
        return false;
    };
    let may_try = |unsent: &mut UnsentPrompt| !unsent.is_second_try && !acp_session_id.is_empty();
    let Some(unsent) = ctx.unsent_prompt.take_if(may_try) else {
        return false;
    };
    let link = match open_remote_link(ctx, &target) {
        Ok(link) => link,
        Err(err) => {
            log::warn!("{err}");
            ctx.unsent_prompt = Some(unsent);
            return false;
        }
    };
    if let Some(old) = tracker.link.clone() {
        let untold = settle_stopped(ctx, &old, &LinkFailure::Stopped.text(old.target()));
        tell_untold(ctx, &untold);
    }
    ctx.resume_acp_session_id = Some(acp_session_id);
    ctx.first_prompt_context =
        crate::remote_threads::handoff_before_prompt(&ctx.app, &ctx.session_id, &unsent.prompt);
    ctx.session_resumed = false;
    *client = open_session_client(ctx, Some(&link));
    link.expect_prompt();
    tracker.link = Some(link);
    let is_started = start_prompt_turn(
        ctx,
        client,
        tracker,
        &unsent.turn_id,
        &unsent.prompt,
        &unsent.pictures,
        unsent.mode.as_deref(),
    );
    ctx.unsent_prompt = Some(UnsentPrompt {
        is_second_try: true,
        ..unsent
    });
    is_started
}

/// The computer ended the stream in a turn (another thread here took its agent), or while it may have
/// had the message already, its word of it lost: it is asked for the turn, which goes on there. `None`: it knows of none, and the message may go again.
fn ask_for_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    link: &RemoteLink,
    turn_id: &str,
    why: End,
) -> Option<LostTurn> {
    let acp_session_id = {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.acp_session_id.clone()
    };
    let mut failing_since: Option<Instant> = None;
    let mut is_there = false;
    let limit = Duration::from_millis(link.target().unsent_limit_ms);
    loop {
        let asked_at = Instant::now();
        let answer = Rc::new(RefCell::new(None));
        let heard = Rc::clone(&answer);
        // (First whether it is there, then for its end.)
        let wait = if is_there && failing_since.is_none() {
            TURN_WAIT_SECONDS
        } else {
            0
        };
        link.ask_turn(&acp_session_id, wait, move |turn| {
            *heard.borrow_mut() = Some(turn);
        });
        let mut is_stopped = false;
        let turn = loop {
            if let Some(turn) = answer.borrow_mut().take() {
                break turn;
            }
            match ctx.rx.recv() {
                Ok(SessionMsg::Http(answer)) => link.answered(answer),
                Ok(SessionMsg::Cancel { reply }) => {
                    let _ = reply.send(Ok(()));
                    is_stopped = true;
                }
                Ok(SessionMsg::Stop { reply }) => {
                    let _ = reply.send(());
                    is_stopped = true;
                }
                Ok(
                    SessionMsg::QueuePrompt {
                        prompt,
                        pictures,
                        ticket,
                        reply,
                    }
                    | SessionMsg::Prompt {
                        prompt,
                        pictures,
                        ticket,
                        reply,
                        ..
                    },
                ) => {
                    ctx.line_up(prompt, pictures, ticket, false);
                    let _ = reply.send(Ok(true));
                }
                Ok(SessionMsg::SteerPrompt {
                    prompt,
                    pictures,
                    ticket,
                    reply,
                }) => {
                    ctx.line_up(prompt, pictures, ticket, true);
                    let _ = reply.send(Ok(true));
                    link.cancel_turn(&acp_session_id);
                    return Some(LostTurn::Overtaken);
                }
                Ok(
                    SessionMsg::SetOption { reply, .. }
                    | SessionMsg::PermissionResponse { reply, .. },
                ) => {
                    let lost = LinkFailure::connection_lost().text(link.target());
                    let _ = reply.send(Err(lost));
                }
                Ok(SessionMsg::ResumeQueue { reply }) => {
                    let _ = reply.send(Ok(false));
                }
                Ok(
                    SessionMsg::StdoutBytes(_)
                    | SessionMsg::StdoutEof(_)
                    | SessionMsg::StderrLine(_),
                ) => {}
                Err(_) => is_stopped = true,
            }
            if is_stopped {
                link.cancel_turn(&acp_session_id);
                return Some(LostTurn::Stopped);
            }
        };
        match turn {
            Ok(Some(turn)) if turn.id == turn_id => {
                // (It is there: its window waits no longer.)
                link.forget_prompt();
                ctx.unsent_prompt = None;
                is_there = true;
                match turn.state {
                    RemoteTurnState::Running if !turn.asking => {
                        failing_since = None;
                        if asked_at.elapsed() < Duration::from_secs(1) {
                            // (One that answers without waiting is not asked at full speed.)
                            thread::sleep(Duration::from_millis(500));
                        }
                    }
                    RemoteTurnState::Done => return Some(LostTurn::Answered(turn.text)),
                    RemoteTurnState::Failed => return Some(LostTurn::Failed),
                    RemoteTurnState::Running => return Some(LostTurn::Unheard),
                }
            }
            Ok(_) if is_there => return Some(LostTurn::Unheard),
            // (Started again, it has forgotten what it did.)
            Ok(_) if why == End::Gone && link.may_have_arrived() => return Some(LostTurn::Unknown),
            Ok(_) => return None,
            Err(()) => {
                let since = *failing_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= limit {
                    return Some(if is_there {
                        LostTurn::Unheard
                    } else {
                        LostTurn::Unknown
                    });
                }
                thread::sleep(Duration::from_millis(500));
            }
        }
    }
}

/// What a paired computer tells of a turn whose stream is gone.
enum LostTurn {
    Answered(String),
    /// It ended without one: the agent's end tells why.
    Failed,
    /// It ran, or runs; its answer is not to be had from here.
    Unheard,
    Stopped,
    /// Another message took its place.
    Overtaken,
    /// The computer cannot be asked, or started again and does not remember.
    Unknown,
}

/// What [`settle_lost_turn`] made of the session.
#[derive(PartialEq, Eq)]
enum Settled {
    /// The computer has no such turn, or it failed.
    No,
    /// The session is over.
    Over,
    /// The next message in line goes through a stream of its own.
    GoesOn,
}

/// The turn may go on at the computer: its message does not go again, and the thread gets its answer or
/// says what is known.
fn settle_lost_turn<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
    link: &RemoteLink,
    why: End,
) -> Settled {
    let Some(turn_id) = tracker.turn_id.clone() else {
        return Settled::No;
    };
    let Some(turn) = ask_for_turn(ctx, link, &turn_id, why) else {
        return Settled::No;
    };
    let failure = match turn {
        LostTurn::Failed => return Settled::No,
        LostTurn::Unknown => LinkFailure::Doubtful,
        LostTurn::Unheard => LinkFailure::AnswerLost,
        // (What waits behind it hears why it does not go.)
        LostTurn::Stopped | LostTurn::Overtaken | LostTurn::Answered(_) => {
            LinkFailure::connection_lost()
        }
    };
    if !matches!(turn, LostTurn::Unknown) {
        // (Those stopped before it are settled as the link ends.)
        link.forget_prompt();
        ctx.unsent_prompt = None;
    }
    let is_over = !matches!(turn, LostTurn::Unheard | LostTurn::Unknown);
    if matches!(turn, LostTurn::Stopped) {
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.queue_held = !guard.queued_prompts.is_empty();
    }
    if is_over {
        client.cancel(&ctx.session_id);
        let text = match turn {
            LostTurn::Answered(text) => text,
            _ => String::new(),
        };
        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        guard.status = "ready".to_owned();
        guard.ended_at_ms = Some(current_utc_ms());
        let answer_id = tracker.assistant_msg_id.clone();
        let answer_id = answer_id.unwrap_or_else(|| next_id("acp_msg"));
        if let Some(begun) = guard.messages.iter_mut().find(|m| m.id == answer_id) {
            if !text.trim().is_empty() {
                begun.text.clone_from(&text);
            }
            begun.status = Some("done".to_owned());
        } else if !text.trim().is_empty() {
            guard.push_message(AcpMessageDto {
                id: answer_id,
                role: "assistant".to_owned(),
                text: text.clone(),
                thoughts: None,
                status: Some("done".to_owned()),
                turn_id: Some(turn_id.clone()),
                timestamp_ms: current_utc_ms(),
            });
        }
        drop(guard);
        let mut event = make_status_event(&ctx.session_id, "ready", None, Some(turn_id));
        event.kind = "done".to_owned();
        event.text = Some(text);
        emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
        tracker.reset();
    }
    if is_over && go_on_with_queue(ctx, client, tracker) {
        return Settled::GoesOn;
    }
    end_session(ctx, client, tracker, failure.text(link.target()));
    Settled::Over
}

/// The turn whose stream was gone is over: the next message in line goes through a new one. False:
/// none waits, or it is held.
fn go_on_with_queue<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) -> bool {
    let next = {
        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
        if guard.queue_held || guard.conversation_ended {
            return false;
        }
        guard.queued_prompts.front().cloned()
    };
    let Some(prompt) = next else {
        return false;
    };
    let pictures = ctx.take_queued_pictures(&prompt);
    let ticket = ctx.take_queued_ticket(&prompt);
    if !begin_turn_from_queue(ctx, tracker, next_id("turn"), prompt, pictures, ticket) {
        return false;
    }
    // (One that cannot go is given back as its session ends.)
    reconnect_with_prompt(ctx, client, tracker)
}

/// Hears what came from the paired computer. False: the session is over.
fn follow_remote_link<R: Runtime>(
    ctx: &mut SessionThreadCtx<R>,
    client: &mut Client,
    tracker: &mut TurnTracker,
) -> bool {
    let Some(link) = tracker.link.clone() else {
        return true;
    };
    for event in link.poll() {
        if tracker.end_reason.is_some() {
            break;
        }
        match event {
            StreamEvent::Started { root } => {
                let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                if guard.working_dir.is_empty() {
                    guard.working_dir = root;
                }
            }
            StreamEvent::Received { bytes } => {
                client.received(&bytes);
                handle_client_events(ctx, client, tracker);
            }
            StreamEvent::Ended { why, detail, code } => {
                if matches!(why, End::Gone | End::AgentEnded) {
                    let may_run_there = if link.is_prompt_unsent() {
                        link.may_have_arrived()
                    } else {
                        client.running(&ctx.session_id)
                    };
                    if may_run_there {
                        match settle_lost_turn(ctx, client, tracker, &link, why) {
                            Settled::No => {}
                            Settled::Over => return false,
                            Settled::GoesOn => return true,
                        }
                    }
                    if link.is_prompt_unsent() && reconnect_with_prompt(ctx, client, tracker) {
                        return true;
                    }
                }
                let failure = LinkFailure::Ended { why, detail, code };
                end_session(ctx, client, tracker, failure.text(link.target()));
                return false;
            }
        }
    }
    if let Some(detail) = tracker.end_reason.take() {
        let failure = LinkFailure::Ended {
            why: End::AgentEnded,
            detail,
            code: String::new(),
        };
        end_session(ctx, client, tracker, failure.text(link.target()));
        return false;
    }
    if link.take_delivered() {
        let_go_of_unsent(ctx, tracker);
    } else if let Some(failure) = link.overdue() {
        end_session(ctx, client, tracker, failure.text(link.target()));
        return false;
    }
    true
}

/// What was written last (that a turn is stopped) still goes to the paired computer, for a moment.
fn flush_remote_link<R: Runtime>(ctx: &SessionThreadCtx<R>, link: &RemoteLink) {
    let until = Instant::now() + REMOTE_FLUSH_LIMIT;
    loop {
        link.poll();
        let left = until.saturating_duration_since(Instant::now());
        if link.is_flushed() || left.is_zero() {
            return;
        }
        let sleep = Duration::from_millis(link.sleep_ms(100)).min(left);
        match ctx.rx.recv_timeout(sleep) {
            Ok(SessionMsg::Http(answer)) => link.answered(answer),
            // (Whoever asks anything of a session that ends hears that it does.)
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

pub(super) fn run_session_thread<R: Runtime>(mut ctx: SessionThreadCtx<R>) {
    let mut tracker = TurnTracker::new();
    if let Some(target) = ctx.remote.clone() {
        match open_remote_link(&ctx, &target) {
            Ok(link) => tracker.link = Some(link),
            Err(err) => {
                if let Some(reply) = ctx.startup_tx.take() {
                    let _ = reply.send(Err(err));
                }
                return;
            }
        }
    }
    let mut client = open_session_client(&ctx, tracker.link.as_ref());

    loop {
        if !follow_remote_link(&mut ctx, &mut client, &mut tracker) {
            break;
        }
        let sleep = tracker.link.as_ref().map_or(250, |link| link.sleep_ms(250));
        match ctx.rx.recv_timeout(Duration::from_millis(sleep)) {
            Ok(SessionMsg::Http(answer)) => {
                if let Some(link) = &tracker.link {
                    link.answered(answer);
                }
            }
            Ok(SessionMsg::StdoutBytes(bytes)) => {
                client.received(&bytes);
                handle_client_events(&mut ctx, &mut client, &mut tracker);
            }
            Ok(SessionMsg::StdoutEof(reason)) => {
                end_session(&mut ctx, &mut client, &mut tracker, reason);
                break;
            }
            Ok(SessionMsg::StderrLine(line)) => {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.last_stderr = Some(truncate_str(trimmed, 400));
                }
            }
            Ok(SessionMsg::Prompt {
                turn_id,
                prompt,
                pictures,
                mode,
                ticket,
                reply,
            }) => {
                // If another turn (such as the next queued prompt right after turn-end) is already
                // running by the time this message arrives, join the queue instead of rejecting.
                let res = if client.running(&ctx.session_id) {
                    enqueue_session_prompt(&mut ctx, prompt, pictures, ticket).map(|()| true)
                } else {
                    let r = dispatch_prompt_turn(
                        &mut ctx,
                        &mut client,
                        &mut tracker,
                        turn_id,
                        prompt,
                        pictures,
                        mode,
                        ticket,
                    );
                    if r.is_ok() {
                        handle_client_events(&mut ctx, &mut client, &mut tracker);
                    }
                    r.map(|()| false)
                };
                let _ = reply.send(res);
            }
            Ok(SessionMsg::QueuePrompt {
                prompt,
                pictures,
                ticket,
                reply,
            }) => {
                if !client.running(&ctx.session_id) {
                    let turn_id = next_id("turn");
                    let res = dispatch_prompt_turn(
                        &mut ctx,
                        &mut client,
                        &mut tracker,
                        turn_id,
                        prompt,
                        pictures,
                        None,
                        ticket,
                    );
                    if res.is_ok() {
                        handle_client_events(&mut ctx, &mut client, &mut tracker);
                    }
                    let _ = reply.send(res.map(|()| false));
                } else {
                    let res =
                        enqueue_session_prompt(&mut ctx, prompt, pictures, ticket).map(|()| true);
                    let _ = reply.send(res);
                }
            }
            Ok(SessionMsg::SteerPrompt {
                prompt,
                pictures,
                ticket,
                reply,
            }) => {
                if client.running(&ctx.session_id) {
                    client.cancel(&ctx.session_id);
                    let untold = set_aside_unsent(&mut ctx, &tracker);
                    tracker.reset();
                    {
                        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        guard.end_unfinished_answer();
                        guard.pending_approvals.clear();
                        guard.queue_held = false;
                    }
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                    tell_untold(&ctx, untold.as_slice());
                }
                let turn_id = next_id("turn");
                let res = if !client.running(&ctx.session_id) {
                    let r = dispatch_prompt_turn(
                        &mut ctx,
                        &mut client,
                        &mut tracker,
                        turn_id,
                        prompt,
                        pictures,
                        None,
                        ticket,
                    );
                    if r.is_ok() {
                        handle_client_events(&mut ctx, &mut client, &mut tracker);
                    }
                    r.map(|()| false)
                } else {
                    {
                        let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        guard.queued_prompts.push_front(prompt.clone());
                        guard.queue_held = false;
                    }
                    ctx.keep_queued_pictures(&prompt, pictures);
                    ctx.keep_queued_ticket(&prompt, ticket);
                    bump_chat_live_revision();
                    Ok(true)
                };
                let _ = reply.send(res);
            }
            Ok(SessionMsg::ResumeQueue { reply }) => {
                let res = dispatch_next_queued_prompt(&mut ctx, &mut client, &mut tracker, true);
                bump_chat_live_revision();
                if matches!(res, Ok(true)) {
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                }
                let _ = reply.send(res);
            }
            Ok(SessionMsg::SetOption {
                option_id,
                value,
                reply,
            }) => {
                let is_bool = {
                    let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .session_info
                        .as_ref()
                        .and_then(|info| info.options.iter().find(|o| o.id == option_id))
                        .is_some_and(|o| o.boolean)
                };
                let qt_val = if is_bool {
                    QtValue::Bool(value.eq_ignore_ascii_case("true"))
                } else {
                    QtValue::from(value.as_str())
                };
                if client.set_option(&ctx.session_id, &option_id, qt_val) {
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                    bump_chat_live_revision();
                    let _ = reply.send(Ok(()));
                } else {
                    let _ = reply.send(Err(format!(
                        "ACP session rejected option '{option_id}' = '{value}'"
                    )));
                }
            }
            Ok(SessionMsg::PermissionResponse {
                request_id,
                approved,
                option_id,
                reply,
            }) => {
                let found = {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(pos) = guard
                        .pending_approvals
                        .iter()
                        .position(|p| p.request_id == request_id)
                    {
                        let approval = guard.pending_approvals.remove(pos);
                        let next_status = if guard.pending_approvals.is_empty() {
                            if guard.status == "waiting_approval" {
                                guard.status = "working".to_owned();
                            }
                            guard.status.clone()
                        } else {
                            "waiting_approval".to_owned()
                        };
                        Some((approval, next_status))
                    } else {
                        None
                    }
                };
                if let Some((approval, next_status)) = found {
                    let chosen =
                        choose_permission_option(&approval, approved, option_id.as_deref());
                    let resolved_event = AcpEventDto {
                        session_id: ctx.session_id.clone(),
                        kind: "toolApprovalResolved".to_owned(),
                        turn_id: tracker.turn_id.clone(),
                        text: None,
                        delta: None,
                        thoughts: None,
                        status: Some(next_status),
                        message: Some(if approved {
                            format!("Approved: {}", approval.title)
                        } else {
                            format!("Rejected: {}", approval.title)
                        }),
                        stop_reason: None,
                        error: None,
                        approval: Some(approval),
                        session_info: None,
                        activity: None,
                        plugin_event: None,
                        timestamp_ms: current_utc_ms(),
                    };
                    emit_and_buffer_event(&ctx.app, &ctx.snapshot, resolved_event);
                    client.answer(&ctx.session_id, &chosen);
                    handle_client_events(&mut ctx, &mut client, &mut tracker);
                    let _ = reply.send(Ok(()));
                } else {
                    let _ = reply.send(Err(format!(
                        "No pending permission request with id '{request_id}'"
                    )));
                }
            }
            Ok(SessionMsg::Cancel { reply }) => {
                client.cancel(&ctx.session_id);
                let untold = set_aside_unsent(&mut ctx, &tracker);
                tracker.reset();
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.status == "working" || guard.status == "waiting_approval" {
                        guard.status = "ready".to_owned();
                    }
                    guard.end_unfinished_answer();
                    guard.ended_at_ms = Some(current_utc_ms());
                    guard.pending_approvals.clear();
                    if !guard.queued_prompts.is_empty() {
                        guard.queue_held = true;
                    }
                }
                handle_client_events(&mut ctx, &mut client, &mut tracker);
                tell_untold(&ctx, untold.as_slice());
                let event = make_status_event(
                    &ctx.session_id,
                    "ready",
                    Some("ACP turn cancelled".to_owned()),
                    None,
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                let _ = reply.send(Ok(()));
            }
            Ok(SessionMsg::Stop { reply }) => {
                if client.running(&ctx.session_id) {
                    client.cancel(&ctx.session_id);
                }
                client.close(&ctx.session_id);
                if let Some(link) = tracker.link.clone() {
                    flush_remote_link(&ctx, &link);
                    if !link.is_flushed() {
                        // (That the turn is stopped waits behind lines whose answer is late.)
                        let guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                        link.cancel_turn(&guard.acp_session_id);
                    }
                    let reason = LinkFailure::Stopped.text(link.target());
                    if let Some(mut unsent) = ctx.unsent_prompt.take() {
                        // (`i64::MAX`: it was not written into the stream.)
                        unsent.line = link.prompt_line().unwrap_or(i64::MAX);
                        ctx.stopped_unsent.push(unsent);
                    }
                    let mut untold = settle_stopped(&mut ctx, &link, &reason);
                    untold.extend(give_back_waiting(&mut ctx, &reason));
                    tell_untold(&ctx, &untold);
                } else {
                    thread::sleep(Duration::from_millis(40));
                }
                {
                    let mut stdin_guard =
                        ctx.stdin_writer.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = stdin_guard.take();
                }
                {
                    let mut child_guard = ctx.child.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(mut child) = child_guard.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
                {
                    let mut guard = ctx.snapshot.lock().unwrap_or_else(|e| e.into_inner());
                    guard.status = "stopped".to_owned();
                    guard.pending_approvals.clear();
                }
                let event = make_status_event(
                    &ctx.session_id,
                    "stopped",
                    Some("ACP session stopped".to_owned()),
                    None,
                );
                emit_and_buffer_event(&ctx.app, &ctx.snapshot, event);
                let _ = reply.send(());
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                client.run_timers();
                handle_client_events(&mut ctx, &mut client, &mut tracker);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    // Prune dead/EOF session from the live registry so it does not leak or report active.
    {
        let mut sessions = ctx.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.remove(&ctx.session_id);
    }

    // Ensure child process / remote stream is terminated and reaped when worker exits.
    if let Some(link) = &tracker.link {
        link.stop();
    }
    let mut child_guard = ctx.child.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut child) = child_guard.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}
