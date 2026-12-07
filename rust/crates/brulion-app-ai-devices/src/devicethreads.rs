//! `devicethreads.{h,cpp}`: flat device + thread list model (`DeviceThreads`) and active-threads
//! filter (`ActiveThreads`).

use std::cmp::Ordering;

use brulion_acp::isotime::parse_iso_ms;
use brulion_acp::{DeviceKind, RemoteChat, RemoteChatPartner, Scope, Scopes, device_kind_name};

/// One device and its live/recent threads as shown in the Devices sheet (`brulion::shell::DeviceSnapshot`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSnapshot {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub this_device: bool,
    /// `"online"`, `"asleep"`, `"offline"`, or `"notPaired"`.
    pub connection: String,
    /// UTC milliseconds since epoch (`None`: unknown / never).
    pub last_seen: Option<i64>,
    /// UTC milliseconds since epoch (`None`: unknown / never).
    pub last_active: Option<i64>,
    pub scopes: Scopes,
    pub chats: Vec<RemoteChat>,
    pub agents: Vec<RemoteChatPartner>,
}

impl Default for DeviceSnapshot {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: DeviceKind::Computer,
            this_device: false,
            connection: String::new(),
            last_seen: None,
            last_active: None,
            scopes: Scopes::ALL,
            chats: Vec::new(),
            agents: Vec::new(),
        }
    }
}

/// Index into a `Vec<DeviceSnapshot>`: `chat = None` is the device header row; `Some(i)` is its
/// `i`-th thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceRow {
    pub device: usize,
    pub chat: Option<usize>,
}

/// Row kind in [`DeviceThreadsRow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Device,
    Thread,
}

impl RowKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RowKind::Device => "device",
            RowKind::Thread => "thread",
        }
    }
}

/// Flattened row data matching `DeviceThreads::roleNames()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceThreadsRow {
    pub row_kind: RowKind,
    pub device_id: String,
    pub device_name: String,
    pub device_kind: String,
    pub this_device: bool,
    pub connection: String,
    pub last_seen: Option<i64>,
    pub can_steer: bool,
    pub can_start: bool,
    pub running: i32,
    pub waiting: i32,
    pub agents: Vec<RemoteChatPartner>,
    pub path: String,
    pub title: String,
    pub thread_kind: String,
    pub project: String,
    pub branch: String,
    pub state: String,
    pub waiting_for_you: bool,
    pub status: String,
    pub changed_files: i32,
    pub updated: Option<i64>,
    pub agent_name: String,
}

/// Events emitted by [`DeviceThreads`] (the C++ signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceThreadsEvent {
    ModelReset,
    CountsChanged,
    OpenRequested {
        device_id: String,
        path: String,
    },
    PairRequested {
        device_id: String,
    },
    StartRequested {
        device_id: String,
        partner: String,
        text: String,
    },
}

fn ended_at(c: &RemoteChat) -> Option<i64> {
    parse_iso_ms(&c.ended)
}

fn state_of(c: &RemoteChat) -> String {
    if c.state == "idle" {
        "ended".to_owned()
    } else {
        c.state.clone()
    }
}

fn status_of(c: &RemoteChat) -> String {
    if c.state == "asking" && !c.question.is_empty() {
        return c.question.clone();
    }
    if c.state == "failed" && !c.failure.is_empty() {
        return c.failure.clone();
    }
    c.status.clone()
}

fn device_cmp(a: &DeviceSnapshot, b: &DeviceSnapshot) -> Ordering {
    if a.this_device != b.this_device {
        return if a.this_device {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    let a_paired = a.connection != "notPaired";
    let b_paired = b.connection != "notPaired";
    if a_paired != b_paired {
        return if a_paired {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    // Newest last_active first (Some > None).
    b.last_active.cmp(&a.last_active)
}

fn chat_cmp(a: &RemoteChat, b: &RemoteChat) -> Ordering {
    if a.active() != b.active() {
        return if a.active() {
            Ordering::Less
        } else {
            Ordering::Greater
        };
    }
    if !a.active() {
        return ended_at(b).cmp(&ended_at(a));
    }
    Ordering::Equal
}

fn running_of(d: &DeviceSnapshot) -> i32 {
    d.chats
        .iter()
        .filter(|c| c.state == "running" || c.state == "queued")
        .count() as i32
}

fn waiting_of(d: &DeviceSnapshot) -> i32 {
    d.chats.iter().filter(|c| c.state == "asking").count() as i32
}

/// Orders devices (this device first, paired by `last_active` desc, unpaired last) and their
/// threads (active as listed, then ended newest first) into flat [`DeviceRow`] entries.
pub fn device_rows(devices: &[DeviceSnapshot]) -> Vec<DeviceRow> {
    let mut order: Vec<usize> = (0..devices.len()).collect();
    order.sort_by(|&a, &b| device_cmp(&devices[a], &devices[b]));
    let mut rows = Vec::new();
    for d in order {
        rows.push(DeviceRow {
            device: d,
            chat: None,
        });
        let chats = &devices[d].chats;
        let mut threads: Vec<usize> = (0..chats.len()).collect();
        threads.sort_by(|&a, &b| chat_cmp(&chats[a], &chats[b]));
        for c in threads {
            rows.push(DeviceRow {
                device: d,
                chat: Some(c),
            });
        }
    }
    rows
}

/// Flat list model of devices and their threads (`brulion::shell::DeviceThreads`).
#[derive(Debug, Default)]
pub struct DeviceThreads {
    devices: Vec<DeviceSnapshot>,
    rows: Vec<DeviceRow>,
    running: i32,
    waiting: i32,
    others: i32,
    elsewhere_running: i32,
    elsewhere_waiting: i32,
    events: Vec<DeviceThreadsEvent>,
}

impl DeviceThreads {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_devices(&mut self, devices: Vec<DeviceSnapshot>) {
        if devices == self.devices {
            return;
        }
        self.devices = devices;
        self.rows = device_rows(&self.devices);
        self.events.push(DeviceThreadsEvent::ModelReset);

        let mut running = 0;
        let mut waiting = 0;
        let mut others = 0;
        let mut elsewhere_running = 0;
        let mut elsewhere_waiting = 0;
        for d in &self.devices {
            let r = running_of(d);
            let w = waiting_of(d);
            running += r;
            waiting += w;
            if !d.this_device {
                others += 1;
                elsewhere_running += r;
                elsewhere_waiting += w;
            }
        }
        if running != self.running
            || waiting != self.waiting
            || others != self.others
            || elsewhere_running != self.elsewhere_running
            || elsewhere_waiting != self.elsewhere_waiting
        {
            self.running = running;
            self.waiting = waiting;
            self.others = others;
            self.elsewhere_running = elsewhere_running;
            self.elsewhere_waiting = elsewhere_waiting;
            self.events.push(DeviceThreadsEvent::CountsChanged);
        }
    }

    pub fn devices(&self) -> &[DeviceSnapshot] {
        &self.devices
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn running_count(&self) -> i32 {
        self.running
    }

    pub fn waiting_count(&self) -> i32 {
        self.waiting
    }

    pub fn other_devices(&self) -> i32 {
        self.others
    }

    pub fn elsewhere_running(&self) -> i32 {
        self.elsewhere_running
    }

    pub fn elsewhere_waiting(&self) -> i32 {
        self.elsewhere_waiting
    }

    pub fn take_events(&mut self) -> Vec<DeviceThreadsEvent> {
        std::mem::take(&mut self.events)
    }

    /// Reads the formatted row at `index` (`None` if out of bounds).
    pub fn row(&self, index: usize) -> Option<DeviceThreadsRow> {
        let entry = self.rows.get(index)?;
        let d = self.devices.get(entry.device)?;
        let empty = RemoteChat::default();
        let (row_kind, c) = match entry.chat {
            None => (RowKind::Device, &empty),
            Some(ci) => (RowKind::Thread, d.chats.get(ci).unwrap_or(&empty)),
        };
        Some(DeviceThreadsRow {
            row_kind,
            device_id: d.id.clone(),
            device_name: d.name.clone(),
            device_kind: device_kind_name(d.kind).to_owned(),
            this_device: d.this_device,
            connection: d.connection.clone(),
            last_seen: d.last_seen,
            can_steer: d.this_device || d.scopes.contains(Scope::Steer),
            can_start: d.this_device || d.scopes.contains(Scope::Start),
            running: running_of(d),
            waiting: waiting_of(d),
            agents: d.agents.clone(),
            path: c.path.clone(),
            title: c.name.clone(),
            thread_kind: if c.project.is_empty() {
                "chat".to_owned()
            } else {
                "code".to_owned()
            },
            project: c.project.clone(),
            branch: c.branch.clone(),
            state: state_of(c),
            waiting_for_you: c.state == "asking",
            status: status_of(c),
            changed_files: c.changed,
            updated: if c.active() { d.last_seen } else { ended_at(c) },
            agent_name: c.partner_name.clone(),
        })
    }

    /// Requests opening a thread row (ignored for device rows or out-of-bounds indices).
    pub fn open(&mut self, row: usize) {
        let Some(entry) = self.rows.get(row) else {
            return;
        };
        let Some(ci) = entry.chat else {
            return;
        };
        let d = &self.devices[entry.device];
        let c = &d.chats[ci];
        self.events.push(DeviceThreadsEvent::OpenRequested {
            device_id: d.id.clone(),
            path: c.path.clone(),
        });
    }

    /// Requests starting a new thread on another paired online/asleep device that allows `Start`
    /// and advertises `partner`.
    pub fn start(&mut self, row: usize, partner: &str, text: &str) {
        let trimmed = text.trim();
        let Some(entry) = self.rows.get(row) else {
            return;
        };
        if trimmed.is_empty() {
            return;
        }
        let d = &self.devices[entry.device];
        let known = d.agents.iter().any(|a| a.id == partner);
        if d.this_device
            || !known
            || !d.scopes.contains(Scope::Start)
            || (d.connection != "online" && d.connection != "asleep")
        {
            return;
        }
        self.events.push(DeviceThreadsEvent::StartRequested {
            device_id: d.id.clone(),
            partner: partner.to_owned(),
            text: trimmed.to_owned(),
        });
    }

    /// Requests pairing an unpaired device row.
    pub fn pair(&mut self, row: usize) {
        let Some(entry) = self.rows.get(row) else {
            return;
        };
        let d = &self.devices[entry.device];
        if d.connection == "notPaired" {
            self.events.push(DeviceThreadsEvent::PairRequested {
                device_id: d.id.clone(),
            });
        }
    }
}

/// Active-threads filter over [`DeviceThreads`] (`brulion::shell::ActiveThreads`).
#[derive(Debug, Default, Clone, Copy)]
pub struct ActiveThreads;

impl ActiveThreads {
    /// Returns true if `row` is an active thread (`running`, `queued`, or `asking`).
    pub fn accepts(row: &DeviceThreadsRow) -> bool {
        row.row_kind == RowKind::Thread
            && matches!(row.state.as_str(), "running" | "queued" | "asking")
    }

    /// All source row indices accepted by the filter, in order.
    pub fn accepted_indices(model: &DeviceThreads) -> Vec<usize> {
        (0..model.row_count())
            .filter(|&i| model.row(i).is_some_and(|r| Self::accepts(&r)))
            .collect()
    }

    /// All accepted rows from `model`, in order.
    pub fn rows(model: &DeviceThreads) -> Vec<DeviceThreadsRow> {
        (0..model.row_count())
            .filter_map(|i| model.row(i))
            .filter(Self::accepts)
            .collect()
    }
}
