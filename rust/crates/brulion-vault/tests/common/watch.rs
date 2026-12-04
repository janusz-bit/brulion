//! The event loop of the C++ tests (QTRY_*, qWait) over the vault's events: the watcher's
//! events delivered, the timers fired, the finished async writes merged; and the writer thread.

use std::sync::Arc;

use brulion_vault::{MemWatchHandle, Timer, Vault, VaultEvent, WriteOutcome};

use super::Fixture;

impl Fixture {
    /// rename(2) that replaces an existing target, as editors and Syncthing do.
    pub fn replace_behind(&self, from: &str, to: &str) -> bool {
        use brulion_vault::VaultFs;
        self.fs.replace(&self.abs(from), &self.abs(to)) == brulion_vault::Replaced::Done
    }
    /// Creates a file as a plain program does (no explicit modification time), folders included.
    pub fn create_plain(&self, rel: &str, bytes: impl AsRef<[u8]>) -> bool {
        let abs = self.abs(rel);
        self.fs.mkdir_p(&brulion_vault::util::parent_dir(&abs))
            && self.fs.write_file(&abs, bytes.as_ref(), None)
    }
    /// Rewrites an existing file in place (VS Code, nano, scripts): only a watch of the file
    /// itself sees it.
    pub fn rewrite_in_place(&self, rel: &str, bytes: impl AsRef<[u8]>) -> bool {
        self.fs.rewrite_in_place(&self.abs(rel), bytes.as_ref())
    }
    /// Another program writes `bytes` over the file and puts its exact time back.
    pub fn rewrite_keeping_stamp(&self, rel: &str, bytes: impl AsRef<[u8]>) -> bool {
        self.fs
            .rewrite_keeping_stamp(&self.abs(rel), bytes.as_ref())
    }

    fn handle(&self) -> Option<MemWatchHandle> {
        self.watch_handle.lock().unwrap().clone()
    }

    /// Delivers the watcher's events to the vault and fires the timers it asked for (the batch,
    /// the wait for writes), merges the writes that finished — until nothing is left.
    pub fn settle(&mut self) {
        for _ in 0..64 {
            let mut busy = false;
            if let Some(v) = self.vault.as_mut() {
                v.merge_finished_writes();
            }
            if let Some(handle) = self.handle() {
                let events = handle.take_events();
                busy |= !events.is_empty();
                // (A stopped watcher reports nothing: its events are lost.)
                if let Some(v) = self.vault.as_mut().filter(|v| v.is_watching()) {
                    for (path, is_dir) in events {
                        v.on_watcher_event(&path, is_dir);
                    }
                }
            }
            if self.vault.is_some() {
                busy |= self.fire_timers();
            }
            if !busy {
                return;
            }
        }
    }

    /// Delivers the watcher's events to the vault without firing its timers (the events queued,
    /// the batch still waiting).
    pub fn deliver(&mut self) {
        if let Some(handle) = self.handle() {
            let events = handle.take_events();
            if let Some(v) = self.vault.as_mut().filter(|v| v.is_watching()) {
                for (path, is_dir) in events {
                    v.on_watcher_event(&path, is_dir);
                }
            }
        }
    }

    /// Lets `ms` pass on the file system's clock, then [`Self::settle`] (qWait).
    pub fn wait(&mut self, ms: i64) {
        self.fs.advance_ns(ms * 1_000_000);
        self.settle();
    }

    /// Drops the watcher's events not delivered yet (they were lost: a stopped watcher).
    pub fn drop_watch_events(&self) {
        if let Some(handle) = self.handle() {
            handle.take_events();
        }
    }

    /// Fires the single-shot timers the vault started since the last call (the batch; the wait
    /// for writes in flight, after its 2 s on the file system's clock). True when one fired.
    pub fn fire_timers(&mut self) -> bool {
        self.pump();
        let mut batch = false;
        let mut write_wait = false;
        for e in &self.events {
            match e {
                VaultEvent::StartTimer {
                    timer: Timer::Batch,
                    ..
                } => batch = true,
                VaultEvent::StopTimer {
                    timer: Timer::Batch,
                } => batch = false,
                VaultEvent::StartTimer {
                    timer: Timer::WriteWait,
                    ..
                } => write_wait = true,
                VaultEvent::StopTimer {
                    timer: Timer::WriteWait,
                } => write_wait = false,
                _ => {}
            }
        }
        self.events.retain(|e| match e {
            VaultEvent::StartTimer { timer, .. } | VaultEvent::StopTimer { timer } => {
                *timer == Timer::Rescan
            }
            _ => true,
        });
        if batch {
            self.v().on_timer(Timer::Batch);
        } else if write_wait {
            self.fs.advance_ns(2_000_000_000);
            self.v().on_timer(Timer::WriteWait);
        }
        self.pump();
        batch || write_wait
    }

    /// Whether the vault keeps a repeating rescan timer now (the last Rescan start or stop).
    pub fn rescan_timer(&mut self) -> Option<i32> {
        self.pump();
        let mut ms = None;
        for e in &self.events {
            match e {
                VaultEvent::StartTimer {
                    timer: Timer::Rescan,
                    ms: m,
                } => ms = Some(*m),
                VaultEvent::StopTimer {
                    timer: Timer::Rescan,
                } => ms = None,
                _ => {}
            }
        }
        ms
    }

    /// The vault's watched paths relative to the root ("" = the root itself).
    pub fn watched_rel(&mut self) -> Vec<String> {
        let root = self.root();
        self.v()
            .watched_paths()
            .into_iter()
            .map(|abs| {
                if abs == root {
                    String::new()
                } else {
                    abs[root.len() + 1..].to_string()
                }
            })
            .collect()
    }

    /// The outcome of the async write `ticket`, once its `WriteDone` was reported.
    pub fn outcome(&mut self, ticket: u64) -> Option<WriteOutcome> {
        self.pump();
        self.events.iter().find_map(|e| match e {
            VaultEvent::WriteDone {
                ticket: t, outcome, ..
            } if *t == ticket => Some(*outcome),
            _ => None,
        })
    }

    /// `WriteDone` of `ticket` came before the `Changed` that reports its write.
    pub fn done_before_change(&mut self, ticket: u64) -> bool {
        self.pump();
        let done = self
            .events
            .iter()
            .position(|e| matches!(e, VaultEvent::WriteDone { ticket: t, .. } if *t == ticket));
        let changed = self
            .events
            .iter()
            .position(|e| matches!(e, VaultEvent::Changed { ticket: t, .. } if *t == ticket));
        matches!((done, changed), (Some(d), Some(c)) if d < c)
    }

    /// Waits (really, up to 10 s) for the async write `ticket` to be reported, settling meanwhile
    /// (QTRY_VERIFY(result->done)).
    pub fn wait_done(&mut self, ticket: u64) -> Option<WriteOutcome> {
        let start = std::time::Instant::now();
        loop {
            self.settle();
            if let Some(outcome) = self.outcome(ticket) {
                return Some(outcome);
            }
            if start.elapsed() > std::time::Duration::from_secs(10) {
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

type Job = Box<dyn FnOnce() + Send>;

/// The writer of a test: one thread, as the app's, or none (inline, WebAssembly).
pub struct Writer {
    sender: Option<std::sync::mpsc::Sender<Job>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Writer {
    /// A writer thread.
    pub fn new() -> Self {
        Self::gated(None)
    }

    /// A writer thread whose every job first waits for a message of `gate`.
    pub fn gated(gate: Option<std::sync::mpsc::Receiver<()>>) -> Self {
        let (sender, receiver) = std::sync::mpsc::channel::<Job>();
        let thread = std::thread::spawn(move || {
            while let Ok(job) = receiver.recv() {
                if let Some(gate) = &gate {
                    let _ = gate.recv();
                }
                job();
            }
        });
        Self {
            sender: Some(sender),
            thread: Some(thread),
        }
    }

    /// Makes `vault` run its async writes here (`threaded`) or at once on its own thread.
    pub fn attach(&self, vault: &mut Vault, threaded: bool) {
        if threaded {
            let sender = self.sender.clone().expect("a writer");
            vault.set_write_executor(
                Some(Box::new(move |job| {
                    let _ = sender.send(job);
                })),
                Some(Arc::new(|| {})),
            );
        } else {
            vault.set_write_executor(None, None);
        }
    }
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // (The thread ends once the vaults that use it are gone too: they hold its sender.)
        self.sender = None;
        self.thread = None;
    }
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer").finish_non_exhaustive()
    }
}
