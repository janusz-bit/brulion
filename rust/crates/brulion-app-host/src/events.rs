//! Transport-agnostic event sink for delivering [`brulion_app_shell::ShellEvent`] and named host
//! events to any UI shell (Tauri WebView, SwiftUI, Jetpack Compose, GTK4, WinUI 3, C ABI / Blood).

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_app_shell::ShellEvent;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Canonical channel name used for serialized [`ShellEvent`] payloads across Tauri and native hosts.
pub const SHELL_EVENT_CHANNEL: &str = "brulion:event";

/// Default upper bound on buffered events when a consumer polls lazily.
pub const DEFAULT_MAX_BUFFERED_EVENTS: usize = 4096;

/// Unified host event delivered from backend subsystems to the active UI shell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HostEvent {
    /// A typed event emitted by [`brulion_app_shell::AppShell`].
    Shell {
        /// Serialized [`ShellEvent`] payload (boxed to keep [`HostEvent`] compact).
        event: Box<ShellEvent>,
    },
    /// A named host-level event (e.g. sync progress, AI stream chunk, ACP event, deep link).
    Named {
        /// Stable channel identifier (e.g. `"brulion:sync-progress"`).
        channel: String,
        /// JSON payload for the channel.
        payload: Value,
    },
}

impl HostEvent {
    /// Wraps a typed [`ShellEvent`].
    pub fn shell(event: ShellEvent) -> Self {
        Self::Shell {
            event: Box::new(event),
        }
    }

    /// Wraps a named channel event with an arbitrary JSON payload.
    pub fn named(channel: impl Into<String>, payload: Value) -> Self {
        Self::Named {
            channel: channel.into(),
            payload,
        }
    }

    /// Returns the logical channel name of this event.
    pub fn channel(&self) -> &str {
        match self {
            Self::Shell { .. } => SHELL_EVENT_CHANNEL,
            Self::Named { channel, .. } => channel.as_str(),
        }
    }

    /// Returns the payload serialized as a [`serde_json::Value`].
    pub fn payload_value(&self) -> Result<Value, serde_json::Error> {
        match self {
            Self::Shell { event } => serde_json::to_value(event.as_ref()),
            Self::Named { payload, .. } => Ok(payload.clone()),
        }
    }

    /// Returns the inner [`ShellEvent`] when this event is a shell event.
    pub fn as_shell(&self) -> Option<&ShellEvent> {
        match self {
            Self::Shell { event } => Some(event.as_ref()),
            Self::Named { .. } => None,
        }
    }
}

/// Sink implemented by each platform shell (Tauri, SwiftUI, Jetpack Compose, GTK4, WinUI 3, FFI)
/// to receive asynchronous notifications from backend services without coupling backend logic to
/// any UI framework.
pub trait HostEventSink: Send + Sync + fmt::Debug {
    /// Delivers one event to the active UI shell. Implementations must be thread-safe and must
    /// never panic.
    fn emit(&self, event: HostEvent);

    /// Convenience helper for emitting a typed [`ShellEvent`].
    fn emit_shell(&self, event: ShellEvent) {
        self.emit(HostEvent::shell(event));
    }

    /// Convenience helper for emitting a named host channel event.
    fn emit_named(&self, channel: &str, payload: Value) {
        self.emit(HostEvent::named(channel, payload));
    }
}

/// Event sink that drops all events (useful for CLI/headless callers and unit tests).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopEventSink;

impl HostEventSink for NoopEventSink {
    fn emit(&self, _event: HostEvent) {}
}

/// Thread-safe bounded ring-buffer event sink for poll-based native shells, C ABI clients, and
/// unit tests. When the buffer reaches `max_buffered`, the oldest event is dropped and counted in
/// [`BufferedEventSink::dropped_count`].
#[derive(Debug)]
pub struct BufferedEventSink {
    max_buffered: usize,
    queue: Mutex<VecDeque<HostEvent>>,
    dropped: AtomicU64,
}

impl BufferedEventSink {
    /// Creates a sink with [`DEFAULT_MAX_BUFFERED_EVENTS`] capacity.
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_MAX_BUFFERED_EVENTS)
    }

    /// Creates a sink bounded to at least 1 event.
    pub fn with_capacity(max_buffered: usize) -> Self {
        let cap = max_buffered.max(1);
        Self {
            max_buffered: cap,
            queue: Mutex::new(VecDeque::with_capacity(cap.min(64))),
            dropped: AtomicU64::new(0),
        }
    }

    /// Drains all currently queued events in FIFO order.
    pub fn drain(&self) -> Vec<HostEvent> {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }

    /// Drains all currently queued events and returns only the [`ShellEvent`] payloads.
    pub fn drain_shell_events(&self) -> Vec<ShellEvent> {
        self.drain()
            .into_iter()
            .filter_map(|ev| match ev {
                HostEvent::Shell { event } => Some(*event),
                HostEvent::Named { .. } => None,
            })
            .collect()
    }

    /// Returns the number of events currently waiting in the queue.
    pub fn len(&self) -> usize {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Returns `true` when no events are queued.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Total number of oldest events evicted because the buffer reached its capacity.
    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

impl Default for BufferedEventSink {
    fn default() -> Self {
        Self::new()
    }
}

impl HostEventSink for BufferedEventSink {
    fn emit(&self, event: HostEvent) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= self.max_buffered {
            q.pop_front();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        q.push_back(event);
    }
}

/// Event sink backed by a thread-safe closure (convenient for FFI push callbacks and platform
/// main-thread dispatchers).
pub struct CallbackEventSink<F>
where
    F: Fn(HostEvent) + Send + Sync,
{
    callback: F,
}

impl<F> CallbackEventSink<F>
where
    F: Fn(HostEvent) + Send + Sync,
{
    /// Creates a sink that forwards every event to `callback`.
    pub fn new(callback: F) -> Self {
        Self { callback }
    }
}

impl<F> fmt::Debug for CallbackEventSink<F>
where
    F: Fn(HostEvent) + Send + Sync,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallbackEventSink").finish_non_exhaustive()
    }
}

impl<F> HostEventSink for CallbackEventSink<F>
where
    F: Fn(HostEvent) + Send + Sync,
{
    fn emit(&self, event: HostEvent) {
        (self.callback)(event);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use brulion_app_shell::VaultChangeReason;
    use serde_json::json;

    use super::*;

    #[test]
    fn buffered_sink_preserves_fifo_order_and_bounds_capacity() {
        let sink = BufferedEventSink::with_capacity(2);
        sink.emit_named("ch.1", json!({"n": 1}));
        sink.emit_shell(ShellEvent::VaultChanged {
            vault_path: "/notatki/zażółć".to_owned(),
            reason: VaultChangeReason::Pages,
        });
        sink.emit_named("ch.3", json!({"n": 3}));

        assert_eq!(sink.dropped_count(), 1);
        assert_eq!(sink.len(), 2);

        let drained = sink.drain();
        assert_eq!(drained.len(), 2);
        assert_eq!(drained[0].channel(), SHELL_EVENT_CHANNEL);
        assert!(drained[0].as_shell().is_some());
        assert_eq!(drained[1].channel(), "ch.3");
        assert_eq!(drained[1].payload_value().unwrap(), json!({"n": 3}));
        assert!(sink.is_empty());
    }

    #[test]
    fn callback_sink_forwards_events() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen);
        let sink = CallbackEventSink::new(move |ev| {
            seen_clone.lock().unwrap().push(ev.channel().to_owned());
        });
        sink.emit_named("brulion:sync-progress", json!({"phase": "upload"}));
        assert_eq!(*seen.lock().unwrap(), vec!["brulion:sync-progress"]);
    }
}
