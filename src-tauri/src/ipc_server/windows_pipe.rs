//! Named-pipe control transport bridge ([`PipeControlCore`]) and Windows server
//! ([`WindowsPipeControl`]).
//!
//! [`PipeControlCore`] is platform-independent so the `ControlServer` event/action bridge,
//! write-before-close ordering, and backpressure accounting are unit-tested on Linux as well as
//! Windows. On Windows, [`WindowsPipeControl`] pairs it with a dedicated `tokio` `current_thread`
//! runtime serving `ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true)`
//! (`PipeMode::Byte`, zero `unsafe`).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_ipc::protocol::ControlRequest;
use brulion_ipc::server::{ConnId, ControlReply, ControlServer, ServerAction};
use brulion_qtjson::{Object as QtObject, Value as QtValue};

/// Maximum simultaneous named-pipe client connections accepted at once.
pub(crate) const MAX_CONNECTIONS: usize = 64;
/// Maximum unread bytes buffered in flight per connection before the reader yields.
pub(crate) const MAX_INFLIGHT_BYTES: usize = 2 * 1024 * 1024;
/// Maximum queued outgoing bytes per slow reader before dropping the connection.
pub(crate) const MAX_PENDING_OUT: usize = 4 * 1024 * 1024;
/// Read buffer chunk size per pipe read.
pub(crate) const READ_CHUNK: usize = 8 * 1024;

/// Events pushed from the Windows named-pipe I/O worker to the `ControlPump` thread.
#[derive(Debug)]
pub(crate) enum PipeWorkerEvent {
    Connected {
        conn_id: ConnId,
    },
    Received {
        conn_id: ConnId,
        bytes: Vec<u8>,
        in_flight: Option<Arc<AtomicUsize>>,
    },
    Disconnected {
        conn_id: ConnId,
    },
}

/// Commands pushed from the `ControlPump` thread to the Windows named-pipe I/O worker.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PipeWorkerCmd {
    Write { conn_id: ConnId, bytes: Vec<u8> },
    Close { conn_id: ConnId },
}

/// Platform-independent bridge between pipe worker events/commands and `brulion-ipc`'s
/// [`ControlServer`] state machine.
pub(crate) struct PipeControlCore {
    server: ControlServer,
}

impl PipeControlCore {
    pub(crate) fn new() -> Self {
        let mut server = ControlServer::new();
        server.set_has_handler(true);
        server.set_open(true);
        Self { server }
    }

    fn carry_out(
        &mut self,
        out_cmds: &mut Vec<PipeWorkerCmd>,
    ) -> Vec<(Box<ControlRequest>, ControlReply)> {
        let mut requests = Vec::new();
        for action in self.server.take_actions() {
            match action {
                ServerAction::Write { conn, bytes } => {
                    out_cmds.push(PipeWorkerCmd::Write {
                        conn_id: conn,
                        bytes,
                    });
                }
                ServerAction::Close { conn } => {
                    out_cmds.push(PipeWorkerCmd::Close { conn_id: conn });
                }
                ServerAction::Request { request, reply } => {
                    requests.push((request, reply));
                }
                ServerAction::Refused { .. } => {}
            }
        }
        requests
    }

    pub(crate) fn drain_events<I>(
        &mut self,
        events: I,
        out_cmds: &mut Vec<PipeWorkerCmd>,
    ) -> Vec<(Box<ControlRequest>, ControlReply)>
    where
        I: IntoIterator<Item = PipeWorkerEvent>,
    {
        let mut requests = Vec::new();
        for event in events {
            match event {
                PipeWorkerEvent::Connected { conn_id } => {
                    self.server.accept(conn_id, 0, 0);
                }
                PipeWorkerEvent::Received {
                    conn_id,
                    bytes,
                    in_flight,
                } => {
                    let len = bytes.len();
                    self.server.receive(conn_id, &bytes);
                    if let Some(counter) = in_flight {
                        counter.fetch_sub(len, Ordering::AcqRel);
                    }
                }
                PipeWorkerEvent::Disconnected { conn_id } => {
                    self.server.disconnect(conn_id);
                }
            }
            requests.extend(self.carry_out(out_cmds));
        }
        requests
    }

    pub(crate) fn answer_ok(
        &mut self,
        reply: &ControlReply,
        result: &QtValue,
        out_cmds: &mut Vec<PipeWorkerCmd>,
    ) -> bool {
        let sent = self.server.answer_ok(reply, result);
        let _ = self.carry_out(out_cmds);
        sent
    }

    pub(crate) fn answer_fail(
        &mut self,
        reply: &ControlReply,
        code: &str,
        message: &str,
        details: &QtObject,
        out_cmds: &mut Vec<PipeWorkerCmd>,
    ) -> bool {
        let sent = self.server.answer_fail(reply, code, message, details);
        let _ = self.carry_out(out_cmds);
        sent
    }

    pub(crate) fn is_connected(&self, reply: &ControlReply) -> bool {
        self.server.is_connected(reply)
    }

    pub(crate) fn close_all(&mut self) {
        self.server.close_all();
        let _ = self.server.take_actions();
    }
}

#[cfg(windows)]
mod win {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc as std_mpsc;
    use std::time::Duration;

    use brulion_ipc::protocol::ControlRequest;
    use brulion_ipc::server::{ConnId, ControlReply};
    use brulion_qtjson::{Object as QtObject, Value as QtValue};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::{PipeMode, ServerOptions};
    use tokio::sync::{mpsc as tokio_mpsc, oneshot};

    use super::{
        MAX_CONNECTIONS, MAX_INFLIGHT_BYTES, MAX_PENDING_OUT, PipeControlCore, PipeWorkerCmd,
        PipeWorkerEvent, READ_CHUNK,
    };
    use crate::ipc_server::{ControlTransport, IpcShared};

    const PEER_WRITE_QUEUE_CAP: usize = 128;

    enum PeerWriteCmd {
        Write(Vec<u8>),
        Close,
    }

    struct PeerHandle {
        write_tx: tokio_mpsc::Sender<PeerWriteCmd>,
        pending_out: Arc<AtomicUsize>,
        task: tokio::task::JoinHandle<()>,
    }

    struct ActivePipeWorker {
        cmd_tx: tokio_mpsc::UnboundedSender<PipeWorkerCmd>,
        evt_rx: std_mpsc::Receiver<PipeWorkerEvent>,
        shutdown_tx: Option<oneshot::Sender<()>>,
        join: Option<std::thread::JoinHandle<()>>,
    }

    /// Main remote-control transport on Windows (`\\.\pipe\brulion-<hash>-control`),
    /// listening while remote control is enabled (`Settings` or `--remote-control`).
    pub(crate) struct WindowsPipeControl {
        pipe_name: String,
        core: PipeControlCore,
        error: String,
        active: Option<ActivePipeWorker>,
    }

    impl WindowsPipeControl {
        pub(crate) fn new(control_key: String) -> Self {
            Self {
                pipe_name: brulion_ipc::windows_transport::pipe_path_for_key(&control_key),
                core: PipeControlCore::new(),
                error: String::new(),
                active: None,
            }
        }

        fn forward_cmds(&self, cmds: Vec<PipeWorkerCmd>) {
            let Some(active) = &self.active else {
                return;
            };
            for cmd in cmds {
                let _ = active.cmd_tx.send(cmd);
            }
        }
    }

    impl Drop for WindowsPipeControl {
        fn drop(&mut self) {
            self.close();
        }
    }

    impl ControlTransport for WindowsPipeControl {
        fn wanted(&self, shared: &IpcShared) -> bool {
            shared.enabled.load(Ordering::Relaxed)
        }

        fn is_main(&self) -> bool {
            true
        }

        fn issues_grants(&self) -> bool {
            false
        }

        fn listen(&mut self) -> bool {
            self.close();
            if self.pipe_name.is_empty() {
                self.error = "Empty Windows named pipe path".to_owned();
                return false;
            }

            let pipe_name = self.pipe_name.clone();
            let (cmd_tx, mut cmd_rx) = tokio_mpsc::unbounded_channel::<PipeWorkerCmd>();
            let (evt_tx, evt_rx) = std_mpsc::channel::<PipeWorkerEvent>();
            let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
            let (ready_tx, ready_rx) = std_mpsc::channel::<Result<(), String>>();

            let spawned = std::thread::Builder::new()
                .name("brulion-win-pipe".to_owned())
                .spawn(move || {
                    let rt = match tokio::runtime::Builder::new_current_thread()
                        .enable_io()
                        .enable_time()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(e) => {
                            let _ = ready_tx.send(Err(format!("tokio runtime: {e}")));
                            return;
                        }
                    };

                    rt.block_on(async move {
                        // Bind the first pipe instance synchronously before signalling ready,
                        // preventing pipe squatting (`first_pipe_instance(true)`) and blocking
                        // remote SMB clients (`reject_remote_clients(true)`).
                        let mut current_server = match ServerOptions::new()
                            .first_pipe_instance(true)
                            .reject_remote_clients(true)
                            .pipe_mode(PipeMode::Byte)
                            .create(&pipe_name)
                        {
                            Ok(srv) => srv,
                            Err(e) => {
                                let _ = ready_tx.send(Err(e.to_string()));
                                return;
                            }
                        };
                        let _ = ready_tx.send(Ok(()));

                        let mut peers: BTreeMap<ConnId, PeerHandle> = BTreeMap::new();
                        let mut next_conn_id: ConnId = 1;
                        let (peer_done_tx, mut peer_done_rx) =
                            tokio_mpsc::unbounded_channel::<ConnId>();

                        loop {
                            tokio::select! {
                                _ = &mut shutdown_rx => {
                                    break;
                                }
                                accept_res = current_server.connect() => {
                                    let accepted_ok = accept_res.is_ok();
                                    let next = ServerOptions::new()
                                        .first_pipe_instance(false)
                                        .reject_remote_clients(true)
                                        .pipe_mode(PipeMode::Byte)
                                        .create(&pipe_name);
                                    let accepted = match next {
                                        Ok(replacement) => {
                                            std::mem::replace(&mut current_server, replacement)
                                        }
                                        Err(_) => {
                                            break;
                                        }
                                    };
                                    if !accepted_ok {
                                        drop(accepted);
                                        continue;
                                    }
                                    if peers.len() >= MAX_CONNECTIONS {
                                        drop(accepted);
                                        continue;
                                    }

                                    let conn_id = next_conn_id;
                                    next_conn_id = next_conn_id.wrapping_add(1).max(1);
                                    if evt_tx.send(PipeWorkerEvent::Connected { conn_id }).is_err() {
                                        drop(accepted);
                                        break;
                                    }

                                    let (write_tx, mut write_rx) =
                                        tokio_mpsc::channel::<PeerWriteCmd>(PEER_WRITE_QUEUE_CAP);
                                    let pending_out = Arc::new(AtomicUsize::new(0));
                                    let pending_out_task = Arc::clone(&pending_out);
                                    let in_flight = Arc::new(AtomicUsize::new(0));
                                    let evt_tx_task = evt_tx.clone();
                                    let done_tx_task = peer_done_tx.clone();

                                    let task = tokio::spawn(async move {
                                        let (mut reader, mut writer) = tokio::io::split(accepted);
                                        let mut read_buf = [0u8; READ_CHUNK];
                                        loop {
                                            let paused = in_flight.load(Ordering::Acquire)
                                                >= MAX_INFLIGHT_BYTES;
                                            tokio::select! {
                                                read_res = async {
                                                    if paused {
                                                        tokio::time::sleep(Duration::from_millis(5)).await;
                                                        None
                                                    } else {
                                                        Some(reader.read(&mut read_buf).await)
                                                    }
                                                } => {
                                                    match read_res {
                                                        None => {}
                                                        Some(Ok(0)) => break,
                                                        Some(Ok(n)) => {
                                                            in_flight.fetch_add(n, Ordering::AcqRel);
                                                            if evt_tx_task.send(PipeWorkerEvent::Received {
                                                                conn_id,
                                                                bytes: read_buf[..n].to_vec(),
                                                                in_flight: Some(Arc::clone(&in_flight)),
                                                            }).is_err() {
                                                                break;
                                                            }
                                                        }
                                                        Some(Err(_)) => break,
                                                    }
                                                }
                                                cmd = write_rx.recv() => {
                                                    match cmd {
                                                        Some(PeerWriteCmd::Write(bytes)) => {
                                                            pending_out_task.fetch_sub(
                                                                bytes.len(),
                                                                Ordering::AcqRel,
                                                            );
                                                            if writer.write_all(&bytes).await.is_err()
                                                                || writer.flush().await.is_err()
                                                            {
                                                                break;
                                                            }
                                                        }
                                                        Some(PeerWriteCmd::Close) | None => {
                                                            let _ = writer.flush().await;
                                                            break;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        let _ = evt_tx_task
                                            .send(PipeWorkerEvent::Disconnected { conn_id });
                                        let _ = done_tx_task.send(conn_id);
                                    });

                                    peers.insert(
                                        conn_id,
                                        PeerHandle {
                                            write_tx,
                                            pending_out,
                                            task,
                                        },
                                    );
                                }
                                cmd = cmd_rx.recv() => {
                                    let Some(cmd) = cmd else {
                                        break;
                                    };
                                    match cmd {
                                        PipeWorkerCmd::Write { conn_id, bytes } => {
                                            if let Some(peer) = peers.get(&conn_id) {
                                                let len = bytes.len();
                                                let queued = peer.pending_out.load(Ordering::Acquire);
                                                let fits = queued.saturating_add(len) <= MAX_PENDING_OUT
                                                    || queued == 0;
                                                if fits {
                                                    peer.pending_out.fetch_add(len, Ordering::AcqRel);
                                                    if peer
                                                        .write_tx
                                                        .try_send(PeerWriteCmd::Write(bytes))
                                                        .is_err()
                                                    {
                                                        peer.pending_out
                                                            .fetch_sub(len, Ordering::AcqRel);
                                                        if let Some(dropped) = peers.remove(&conn_id) {
                                                            dropped.task.abort();
                                                            let _ = evt_tx.send(
                                                                PipeWorkerEvent::Disconnected { conn_id },
                                                            );
                                                        }
                                                    }
                                                } else if let Some(dropped) = peers.remove(&conn_id) {
                                                    dropped.task.abort();
                                                    let _ = evt_tx.send(
                                                        PipeWorkerEvent::Disconnected { conn_id },
                                                    );
                                                }
                                            }
                                        }
                                        PipeWorkerCmd::Close { conn_id } => {
                                            if let Some(peer) = peers.get(&conn_id)
                                                && peer.write_tx.try_send(PeerWriteCmd::Close).is_err()
                                                && let Some(dropped) = peers.remove(&conn_id)
                                            {
                                                dropped.task.abort();
                                                let _ = evt_tx.send(
                                                    PipeWorkerEvent::Disconnected { conn_id },
                                                );
                                            }
                                        }
                                    }
                                }
                                done = peer_done_rx.recv() => {
                                    if let Some(done_id) = done {
                                        peers.remove(&done_id);
                                    }
                                }
                            }
                        }

                        // Drop the listening instance and abort/await every peer task so zero
                        // OS named-pipe handles remain open when `close()` returns.
                        drop(current_server);
                        for peer in peers.into_values() {
                            peer.task.abort();
                            let _ = peer.task.await;
                        }
                    });
                });

            let join = match spawned {
                Ok(j) => j,
                Err(e) => {
                    self.error = format!("named pipe thread {}: {e}", self.pipe_name);
                    return false;
                }
            };

            match ready_rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Ok(())) => {
                    self.error.clear();
                    self.active = Some(ActivePipeWorker {
                        cmd_tx,
                        evt_rx,
                        shutdown_tx: Some(shutdown_tx),
                        join: Some(join),
                    });
                    true
                }
                Ok(Err(msg)) => {
                    let _ = join.join();
                    self.error = format!("named pipe {}: {msg}", self.pipe_name);
                    false
                }
                Err(_) => {
                    let _ = shutdown_tx.send(());
                    let _ = join.join();
                    self.error =
                        format!("named pipe {}: timed out starting listener", self.pipe_name);
                    false
                }
            }
        }

        fn close(&mut self) {
            if let Some(mut active) = self.active.take() {
                if let Some(tx) = active.shutdown_tx.take() {
                    let _ = tx.send(());
                }
                drop(active.cmd_tx);
                if let Some(join) = active.join.take() {
                    let _ = join.join();
                }
            }
            self.core.close_all();
        }

        fn address(&self) -> String {
            self.pipe_name.clone()
        }

        fn error(&self) -> String {
            self.error.clone()
        }

        fn poll(&mut self) -> Vec<(Box<ControlRequest>, ControlReply)> {
            let events: Vec<PipeWorkerEvent> = match &self.active {
                Some(active) => active.evt_rx.try_iter().collect(),
                None => return Vec::new(),
            };
            if events.is_empty() {
                return Vec::new();
            }
            let mut cmds = Vec::new();
            let requests = self.core.drain_events(events, &mut cmds);
            self.forward_cmds(cmds);
            requests
        }

        fn answer_ok(&mut self, reply: &ControlReply, result: &QtValue) -> bool {
            let mut cmds = Vec::new();
            let sent = self.core.answer_ok(reply, result, &mut cmds);
            self.forward_cmds(cmds);
            sent
        }

        fn answer_fail(
            &mut self,
            reply: &ControlReply,
            code: &str,
            message: &str,
            details: &QtObject,
        ) -> bool {
            let mut cmds = Vec::new();
            let sent = self
                .core
                .answer_fail(reply, code, message, details, &mut cmds);
            self.forward_cmds(cmds);
            sent
        }

        fn is_connected(&self, reply: &ControlReply) -> bool {
            self.core.is_connected(reply)
        }
    }
}

#[cfg(windows)]
pub(crate) use win::WindowsPipeControl;
