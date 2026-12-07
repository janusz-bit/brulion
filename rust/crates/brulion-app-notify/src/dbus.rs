//! Linux D-Bus `org.freedesktop.Notifications` bus state machine (`dbusnotificationbus.h` /
//! `dbusnotificationbus.cpp`) behind the narrow [`DBusTransport`] host trait (R7).
//!
//! Tracks optimistic availability while `GetCapabilities` is in flight, marks the service
//! unavailable when a `Notify` call fails, and re-queries capabilities if a daemon later appears
//! and answers a `Notify` call.

use std::fmt;

use crate::desktop::{BusEvent, DesktopNotification, NotificationBus, NotifyOutcome};

/// Narrow host trait performing asynchronous D-Bus calls on `org.freedesktop.Notifications`.
pub trait DBusTransport {
    /// True when the D-Bus session bus is connected.
    fn is_connected(&self) -> bool;
    /// Sends `GetCapabilities`; the host delivers the result via
    /// [`DBusNotificationBus::on_capabilities_reply`].
    fn get_capabilities(&mut self, ticket: u64);
    /// Sends `Notify`; the host delivers the result via [`DBusNotificationBus::on_notify_reply`].
    fn notify(&mut self, ticket: u64, notification: &DesktopNotification);
    /// Sends `CloseNotification(id)`.
    fn close_notification(&mut self, id: u32);
}

/// Pure state machine of `DBusNotificationBus`.
pub struct DBusNotificationBus {
    transport: Box<dyn DBusTransport>,
    connected: bool,
    answered: bool,
    available: bool,
    capabilities: Vec<String>,
    next_cap_ticket: u64,
    events: Vec<BusEvent>,
}

impl fmt::Debug for DBusNotificationBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DBusNotificationBus")
            .field("connected", &self.connected)
            .field("answered", &self.answered)
            .field("available", &self.available)
            .field("capabilities", &self.capabilities)
            .finish_non_exhaustive()
    }
}

impl DBusNotificationBus {
    /// Connects to `transport`; if connected, immediately issues an initial `GetCapabilities`
    /// query.
    pub fn new(mut transport: Box<dyn DBusTransport>) -> Self {
        let connected = transport.is_connected();
        let mut next_cap_ticket = 0;
        if connected {
            next_cap_ticket = 1;
            transport.get_capabilities(next_cap_ticket);
        } else {
            log::info!(
                target: "brulion.notify.dbus",
                "No session bus: reminders go to the tray"
            );
        }
        Self {
            transport,
            connected,
            answered: false,
            available: false,
            capabilities: Vec::new(),
            next_cap_ticket,
            events: Vec::new(),
        }
    }

    /// Handles the reply to `GetCapabilities`.
    pub fn on_capabilities_reply(&mut self, reply: Result<Vec<String>, &str>) {
        self.answered = true;
        match reply {
            Ok(caps) => {
                self.available = true;
                self.capabilities = caps;
            }
            Err(error) => {
                self.available = false;
                log::info!(
                    target: "brulion.notify.dbus",
                    "No notification service: {error}"
                );
            }
        }
    }

    /// Handles the reply to an asynchronous `Notify` call and returns the [`BusEvent`] to feed
    /// into [`crate::desktop::DesktopNotifier::handle_bus_event`] (also queued in
    /// [`Self::take_events`]).
    pub fn on_notify_reply(&mut self, ticket: u64, reply: Result<u32, &str>) -> BusEvent {
        let event = match reply {
            Ok(id) => {
                if !self.available {
                    self.available = true;
                    self.query_capabilities();
                }
                BusEvent::NotifyReplied { ticket, id }
            }
            Err(error) => {
                log::warn!(target: "brulion.notify.dbus", "Notify failed: {error}");
                // A daemon may appear later (a panel started after Brulion): ask again next time.
                self.answered = true;
                self.available = false;
                BusEvent::NotifyReplied { ticket, id: 0 }
            }
        };
        self.events.push(event.clone());
        event
    }

    /// Forwards D-Bus `ActionInvoked(id, action_key)` into [`Self::take_events`].
    pub fn on_action_invoked(&mut self, id: u32, action: impl Into<String>) {
        self.events.push(BusEvent::ActionInvoked {
            id,
            action: action.into(),
        });
    }

    /// Forwards D-Bus `NotificationClosed(id, reason)` into [`Self::take_events`].
    pub fn on_notification_closed(&mut self, id: u32, reason: u32) {
        self.events
            .push(BusEvent::NotificationClosed { id, reason });
    }

    /// Forwards D-Bus `ActivationToken(id, token)` into [`Self::take_events`].
    pub fn on_activation_token(&mut self, id: u32, token: impl Into<String>) {
        self.events.push(BusEvent::ActivationTokenReceived {
            id,
            token: token.into(),
        });
    }

    /// Drains queued [`BusEvent`]s for [`crate::desktop::DesktopNotifier::handle_bus_event`].
    pub fn take_events(&mut self) -> Vec<BusEvent> {
        std::mem::take(&mut self.events)
    }

    fn query_capabilities(&mut self) {
        self.next_cap_ticket = self.next_cap_ticket.wrapping_add(1);
        if self.next_cap_ticket == 0 {
            self.next_cap_ticket = 1;
        }
        self.transport.get_capabilities(self.next_cap_ticket);
    }
}

impl NotificationBus for DBusNotificationBus {
    fn is_available(&self) -> bool {
        self.connected && (!self.answered || self.available)
    }

    fn capabilities(&self) -> Vec<String> {
        self.capabilities.clone()
    }

    fn notify(&mut self, ticket: u64, notification: &DesktopNotification) -> NotifyOutcome {
        if !self.connected {
            return NotifyOutcome::Immediate(0);
        }
        self.transport.notify(ticket, notification);
        NotifyOutcome::Pending
    }

    fn close(&mut self, id: u32) {
        if !self.connected || id == 0 {
            return;
        }
        self.transport.close_notification(id);
    }
}
