//! `devicedirectory.{h,cpp}`: device discovery, polling, persistence, and snapshot assembly
//! (`DeviceDirectory`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_acp::isotime::{iso_ms, parse_iso_ms};
use brulion_acp::{
    DeviceKind, ONLINE_MS, RemoteChat, RemoteChatPartner, RemoteDevice, RemoteDevices,
    connection_name, connection_of, device_address, device_kind_name, device_of,
    fetch_remote_devices, fetch_remote_info, host_address_of, normalize_remote_base, same_host,
};
use brulion_host::{Clock, Http};
use brulion_qtjson::{JsonFormat, Object, Value, parse as parse_json, to_json};
use brulion_qurl::Url;

use crate::computerchats::{Chat as HostChat, Computer};
use crate::devicethreads::{ActiveThreads, DeviceSnapshot, DeviceThreads, DeviceThreadsRow};

/// Polling interval for `GET devices` while active (`DeviceDirectory::ListIntervalMs`).
pub const LIST_INTERVAL_MS: u64 = 30_000;
/// Backoff for an older host returning 404 (`DeviceDirectory::RetryOldMs`).
pub const RETRY_OLD_MS: i64 = 10 * 60 * 1000;

/// One paired host (`DeviceDirectory::Host`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DirectoryHost {
    pub url: String,
    pub token: String,
    pub name: String,
    /// True when this host is this device's own local server (not listed separately).
    pub own: bool,
}

/// One unpaired host offer (`DeviceDirectory::Offer`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Offer {
    pub url: String,
    pub name: String,
}

/// Last known state heard from a paired host (`DeviceDirectory::Heard`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Heard {
    pub reached: bool,
    pub devices: bool,
    pub app_runs: bool,
    pub heard_at: Option<i64>,
    pub list: RemoteDevices,
    pub chats: HashMap<String, Vec<RemoteChat>>,
}

/// Events emitted by [`DeviceDirectory`] (the C++ signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceDirectoryEvent {
    RelayedChanged,
}

pub type LocalChatsFn = Rc<dyn Fn() -> Vec<RemoteChat>>;
pub type HostChatsFn = Rc<dyn Fn() -> Vec<HostChat>>;
pub type HostAgentsFn = Rc<dyn Fn(&str) -> Vec<RemoteChatPartner>>;
pub type LoadStorageFn = Rc<dyn Fn() -> Vec<u8>>;
pub type SaveStorageFn = Rc<dyn Fn(&[u8])>;

fn same_address(url: &str, host: &str, device: &str) -> bool {
    let given = Url::new(url);
    device_of(&given) == device
        && normalize_remote_base(&host_address_of(&given).to_display_string())
            == normalize_remote_base(host)
}

fn chats_of(host_chats: &[HostChat], host: &str, device: &str) -> Vec<RemoteChat> {
    host_chats
        .iter()
        .filter(|c| same_address(&c.url, host, device))
        .map(|c| c.row.clone())
        .collect()
}

fn relays(list: &RemoteDevices, d: &RemoteDevice) -> bool {
    d.id != "host" && d.id != list.you
}

fn relayed_snapshot(
    url: &str,
    d: &RemoteDevice,
    chats: Vec<RemoteChat>,
    now_ms: i64,
) -> DeviceSnapshot {
    DeviceSnapshot {
        id: format!("{url}#{}", d.id),
        name: d.name.clone(),
        kind: d.kind,
        this_device: false,
        connection: connection_name(connection_of(d.last_seen, d.active, now_ms)).to_owned(),
        last_seen: d.last_seen,
        last_active: d.last_active,
        scopes: d.scopes,
        chats,
        agents: Vec::new(),
    }
}

fn host_snapshot(h: &DirectoryHost, heard: &Heard, host_chats: &[HostChat]) -> DeviceSnapshot {
    let mut last_active = heard.heard_at;
    for d in &heard.list.devices {
        if d.id == "host" && d.last_active.is_some() {
            last_active = d.last_active;
        }
    }
    let connection = if !heard.reached {
        "offline"
    } else if heard.app_runs || !heard.devices {
        "online"
    } else {
        "appClosed"
    };
    DeviceSnapshot {
        id: format!("{}#host", h.url),
        name: h.name.clone(),
        kind: DeviceKind::Computer,
        this_device: false,
        connection: connection.to_owned(),
        last_seen: heard.heard_at,
        last_active,
        scopes: brulion_acp::Scopes::ALL,
        chats: chats_of(host_chats, &h.url, ""),
        agents: Vec::new(),
    }
}

fn heard_to_json(h: &Heard, chats: &HashMap<String, Vec<RemoteChat>>) -> Object {
    let mut by_device = Object::new();
    for (dev_id, list) in chats {
        let arr: Vec<Value> = list.iter().map(|c| Value::Object(c.to_json())).collect();
        by_device.insert(dev_id.as_str(), Value::Array(arr));
    }
    let mut o = Object::new();
    let heard_at = h.heard_at.map(iso_ms).unwrap_or_default();
    o.insert("heardAt", heard_at.as_str());
    o.insert("appRuns", h.app_runs);
    o.insert("list", h.list.to_json());
    o.insert("chats", by_device);
    o
}

fn heard_from_json(o: &Object) -> Heard {
    let mut h = Heard {
        reached: false,
        devices: true,
        app_runs: o.value("appRuns").to_bool(),
        heard_at: parse_iso_ms(&o.value("heardAt").to_qstring()),
        list: RemoteDevices::from_json(&o.value("list").to_object()),
        chats: HashMap::new(),
    };
    let chats = o.value("chats").to_object();
    for (key, value) in chats.iter() {
        let mut list = Vec::new();
        if let Some(arr) = value.as_array() {
            for item in arr {
                if let Some(c) = RemoteChat::from_json(&item.to_object()) {
                    list.push(c);
                }
            }
        }
        h.chats.insert(key.as_str().to_owned(), list);
    }
    h
}

/// Resolves a snapshot device id (`"<url>#host"` or `"<url>#<dev>"`) to its HTTP/relay address
/// (`DeviceDirectory::addressOf`).
pub fn address_of(device_id: &str) -> String {
    let Some(at) = device_id.rfind('#') else {
        return String::new();
    };
    if at == 0 {
        return String::new();
    }
    let url = &device_id[..at];
    let device = &device_id[at + 1..];
    if device == "host" {
        return url.to_owned();
    }
    if device.is_empty() || device == "offer" {
        return String::new();
    }
    device_address(&Url::new(url), device).to_display_string()
}

/// Pure snapshot assembly (`DeviceDirectory::snapshots`).
pub fn snapshots(
    self_device: DeviceSnapshot,
    hosts: &[DirectoryHost],
    heard: &HashMap<String, Heard>,
    host_chats: &[HostChat],
    offers: &[Offer],
    now_ms: i64,
    agents: &HashMap<String, Vec<RemoteChatPartner>>,
) -> Vec<DeviceSnapshot> {
    let mut out = vec![self_device];
    let mut relayed: Vec<DeviceSnapshot> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();

    for h in hosts {
        let hd = heard.get(&h.url).cloned().unwrap_or_default();
        if !h.own {
            let mut snap = host_snapshot(h, &hd, host_chats);
            snap.agents = agents.get(&h.url).cloned().unwrap_or_default();
            out.push(snap);
        }
        for d in &hd.list.devices {
            if !relays(&hd.list, d) {
                continue;
            }
            let key = format!("{}/{}", device_kind_name(d.kind), d.name);
            let followed = chats_of(host_chats, &h.url, &d.id);
            let chats = if followed.is_empty() {
                hd.chats.get(&d.id).cloned().unwrap_or_default()
            } else {
                followed
            };
            let mut s = relayed_snapshot(&h.url, d, chats, now_ms);
            let dev_addr = device_address(&Url::new(&h.url), &d.id).to_display_string();
            s.agents = agents.get(&dev_addr).cloned().unwrap_or_default();
            if let Some(&at) = by_name.get(&key) {
                if s.last_seen > relayed[at].last_seen {
                    relayed[at] = s;
                }
            } else {
                by_name.insert(key, relayed.len());
                relayed.push(s);
            }
        }
    }
    out.extend(relayed);

    for o in offers {
        if hosts.iter().any(|h| same_host(&h.url, &o.url)) {
            continue;
        }
        out.push(DeviceSnapshot {
            id: format!("{}#offer", o.url),
            name: o.name.clone(),
            connection: "notPaired".to_owned(),
            ..DeviceSnapshot::default()
        });
    }
    out
}

struct State {
    http: Rc<dyn Http>,
    clock: Arc<dyn Clock>,
    hosts: Vec<DirectoryHost>,
    offers: Vec<Offer>,
    tailnet_offers: Vec<Offer>,
    tailnet_asked: HashSet<String>,
    heard: HashMap<String, Heard>,
    old_until: HashMap<String, i64>,
    known: HashMap<String, Heard>,
    known_loaded: bool,
    relayed: Vec<Computer>,
    name: String,
    kind: DeviceKind,
    active: bool,
    sample: bool,
    local_chats: Option<LocalChatsFn>,
    host_chats: Option<HostChatsFn>,
    host_agents: Option<HostAgentsFn>,
    load: Option<LoadStorageFn>,
    save: Option<SaveStorageFn>,
    poll_at_ms: Option<u64>,
    threads: DeviceThreads,
    events: Vec<DeviceDirectoryEvent>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("hosts", &self.hosts.len())
            .field("offers", &self.offers.len())
            .field("active", &self.active)
            .field("sample", &self.sample)
            .finish_non_exhaustive()
    }
}

impl State {
    fn relayed_list(&self) -> Vec<Computer> {
        let mut out = Vec::new();
        for h in &self.hosts {
            let Some(heard) = self.heard.get(&h.url) else {
                continue;
            };
            for d in &heard.list.devices {
                if relays(&heard.list, d) {
                    out.push(Computer {
                        url: device_address(&Url::new(&h.url), &d.id).to_display_string(),
                        token: h.token.clone(),
                        host: d.name.clone(),
                    });
                }
            }
        }
        out
    }

    fn load_known(&mut self) {
        if self.known_loaded {
            return;
        }
        let Some(load) = &self.load else {
            return;
        };
        let json = load();
        if json.is_empty() {
            return;
        }
        self.known_loaded = true;
        if let Ok(Value::Object(all)) = parse_json(&json) {
            for (k, v) in all.iter() {
                self.known
                    .insert(k.as_str().to_owned(), heard_from_json(&v.to_object()));
            }
        }
    }

    fn adopt_known(&mut self) {
        self.load_known();
        let mut adopted = false;
        for h in &self.hosts {
            if !self.heard.contains_key(&h.url)
                && let Some(k) = self.known.get(&h.url)
            {
                self.heard.insert(h.url.clone(), k.clone());
                adopted = true;
            }
        }
        if !adopted {
            return;
        }
        self.sync_relayed();
    }

    fn sync_relayed(&mut self) {
        let now = self.relayed_list();
        if now != self.relayed {
            self.relayed = now;
            self.events.push(DeviceDirectoryEvent::RelayedChanged);
        }
    }

    fn save_known(&self) {
        let Some(save) = &self.save else {
            return;
        };
        if self.sample {
            return;
        }
        let followed = self.host_chats.as_ref().map(|f| f()).unwrap_or_default();
        let mut all = Object::new();
        for h in &self.hosts {
            let Some(heard) = self.heard.get(&h.url) else {
                continue;
            };
            if !heard.devices || heard.heard_at.is_none() {
                continue;
            }
            let mut chats = HashMap::new();
            for d in &heard.list.devices {
                if !relays(&heard.list, d) {
                    continue;
                }
                let its = chats_of(&followed, &h.url, &d.id);
                let chosen = if its.is_empty() {
                    heard.chats.get(&d.id).cloned().unwrap_or_default()
                } else {
                    its
                };
                chats.insert(d.id.clone(), chosen);
            }
            all.insert(h.url.as_str(), heard_to_json(heard, &chats));
        }
        let bytes = to_json(&Value::Object(all), JsonFormat::Compact);
        save(bytes.as_bytes());
    }

    fn refresh(&mut self) {
        self.adopt_known();
        let now_ms = self.clock.now_utc_ms();
        let self_device = DeviceSnapshot {
            id: "this".to_owned(),
            name: self.name.clone(),
            kind: self.kind,
            this_device: true,
            connection: String::new(),
            last_seen: Some(now_ms),
            last_active: Some(now_ms),
            scopes: brulion_acp::Scopes::ALL,
            chats: self.local_chats.as_ref().map(|f| f()).unwrap_or_default(),
            agents: Vec::new(),
        };
        let mut offers = self.offers.clone();
        for o in &self.tailnet_offers {
            if !offers.iter().any(|x| same_host(&x.url, &o.url)) {
                offers.push(o.clone());
            }
        }
        let mut agents = HashMap::new();
        if let Some(host_agents) = &self.host_agents {
            for h in &self.hosts {
                agents.insert(h.url.clone(), host_agents(&h.url));
            }
            for c in self.relayed_list() {
                agents.insert(c.url.clone(), host_agents(&c.url));
            }
        }
        let host_chats = self.host_chats.as_ref().map(|f| f()).unwrap_or_default();
        let snaps = snapshots(
            self_device,
            &self.hosts,
            &self.heard,
            &host_chats,
            &offers,
            now_ms,
            &agents,
        );
        self.threads.set_devices(snaps);
    }
}

/// Device directory controller (`brulion::shell::DeviceDirectory`).
#[derive(Debug)]
pub struct DeviceDirectory {
    state: Rc<RefCell<State>>,
}

impl DeviceDirectory {
    pub fn new(http: Rc<dyn Http>, clock: Arc<dyn Clock>) -> Self {
        Self {
            state: Rc::new(RefCell::new(State {
                http,
                clock,
                hosts: Vec::new(),
                offers: Vec::new(),
                tailnet_offers: Vec::new(),
                tailnet_asked: HashSet::new(),
                heard: HashMap::new(),
                old_until: HashMap::new(),
                known: HashMap::new(),
                known_loaded: false,
                relayed: Vec::new(),
                name: String::new(),
                kind: DeviceKind::Computer,
                active: false,
                sample: false,
                local_chats: None,
                host_chats: None,
                host_agents: None,
                load: None,
                save: None,
                poll_at_ms: None,
                threads: DeviceThreads::new(),
                events: Vec::new(),
            })),
        }
    }

    pub fn set_hosts(&mut self, hosts: Vec<DirectoryHost>) {
        let to_ask: Vec<DirectoryHost> = {
            let mut s = self.state.borrow_mut();
            if s.hosts == hosts || s.sample {
                return;
            }
            s.hosts = hosts;
            let urls: HashSet<String> = s.hosts.iter().map(|h| h.url.clone()).collect();
            s.heard.retain(|k, _| urls.contains(k));
            s.adopt_known();
            s.refresh();
            if s.active {
                s.hosts.clone()
            } else {
                Vec::new()
            }
        };
        for h in to_ask {
            Self::ask_devices(&self.state, &h);
        }
    }

    pub fn set_offers(&mut self, offers: Vec<Offer>) {
        let mut s = self.state.borrow_mut();
        if s.offers == offers || s.sample {
            return;
        }
        s.offers = offers;
        s.refresh();
    }

    pub fn set_tailnet_peers(&mut self, peers: Vec<Offer>) {
        let to_probe: Vec<(Rc<dyn Http>, Offer)> = {
            let mut s = self.state.borrow_mut();
            if s.sample {
                return;
            }
            let mut list = Vec::new();
            for peer in peers {
                if s.tailnet_asked.contains(&peer.url)
                    || s.hosts.iter().any(|h| same_host(&h.url, &peer.url))
                {
                    continue;
                }
                s.tailnet_asked.insert(peer.url.clone());
                list.push((Rc::clone(&s.http), peer));
            }
            list
        };
        for (http, peer) in to_probe {
            let weak = Rc::downgrade(&self.state);
            let url = Url::new(&peer.url);
            fetch_remote_info(
                &*http,
                &url,
                "",
                Box::new(move |_, err| {
                    let Some(state_rc) = weak.upgrade() else {
                        return;
                    };
                    if err.status == 401 && err.code == "unauthorized" {
                        let mut s = state_rc.borrow_mut();
                        s.tailnet_offers.push(peer);
                        s.refresh();
                    }
                }),
            );
        }
    }

    pub fn set_this_device(&mut self, name: &str, kind: DeviceKind) {
        let mut s = self.state.borrow_mut();
        s.name = name.to_owned();
        s.kind = kind;
        s.refresh();
    }

    pub fn set_local_chats(&mut self, local_chats: Option<LocalChatsFn>) {
        self.state.borrow_mut().local_chats = local_chats;
    }

    pub fn set_host_chats(&mut self, host_chats: Option<HostChatsFn>) {
        self.state.borrow_mut().host_chats = host_chats;
    }

    pub fn set_host_agents(&mut self, host_agents: Option<HostAgentsFn>) {
        self.state.borrow_mut().host_agents = host_agents;
    }

    pub fn set_storage(&mut self, load: Option<LoadStorageFn>, save: Option<SaveStorageFn>) {
        let mut s = self.state.borrow_mut();
        s.load = load;
        s.save = save;
        s.known_loaded = false;
    }

    pub fn reload(&mut self) {
        let mut s = self.state.borrow_mut();
        s.known_loaded = false;
        s.known.clear();
    }

    pub fn save_known(&self) {
        self.state.borrow().save_known();
    }

    pub fn set_heard(&mut self, url: &str, heard: Heard) {
        self.state.borrow_mut().heard.insert(url.to_owned(), heard);
    }

    pub fn set_active(&mut self, active: bool) {
        let to_ask: Vec<DirectoryHost> = {
            let mut s = self.state.borrow_mut();
            if s.active == active {
                return;
            }
            s.active = active;
            if !active {
                s.poll_at_ms = None;
                return;
            }
            let now = s.clock.monotonic_ms();
            s.poll_at_ms = Some(now.saturating_add(LIST_INTERVAL_MS));
            s.hosts.clone()
        };
        for h in to_ask {
            Self::ask_devices(&self.state, &h);
        }
    }

    pub fn refresh(&mut self) {
        self.state.borrow_mut().refresh();
    }

    pub fn next_timer_ms(&self) -> Option<u64> {
        self.state.borrow().poll_at_ms
    }

    pub fn run_timers(&mut self) {
        let now = self.state.borrow().clock.monotonic_ms();
        let to_ask: Vec<DirectoryHost> = {
            let mut s = self.state.borrow_mut();
            if !s.active {
                return;
            }
            let Some(at) = s.poll_at_ms else {
                return;
            };
            if now < at {
                return;
            }
            s.poll_at_ms = Some(now.saturating_add(LIST_INTERVAL_MS));
            s.hosts.clone()
        };
        for h in to_ask {
            Self::ask_devices(&self.state, &h);
        }
    }

    pub fn take_events(&mut self) -> Vec<DeviceDirectoryEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    pub fn relayed(&self) -> Vec<Computer> {
        self.state.borrow().relayed_list()
    }

    pub fn another_in_use(&self, mine_utc_ms: Option<i64>) -> bool {
        let s = self.state.borrow();
        let now = s.clock.now_utc_ms();
        for h in s.heard.values() {
            for d in &h.list.devices {
                if let Some(last) = d.last_active
                    && mine_utc_ms.is_none_or(|m| last > m)
                    && now.saturating_sub(last) <= ONLINE_MS
                {
                    return true;
                }
            }
        }
        false
    }

    /// Reads the [`DeviceThreads`] model via a closure.
    pub fn with_threads<R>(&self, f: impl FnOnce(&DeviceThreads) -> R) -> R {
        f(&self.state.borrow().threads)
    }

    /// Mutates the [`DeviceThreads`] model via a closure (e.g. `open`/`start`/`pair`/`take_events`).
    pub fn with_threads_mut<R>(&mut self, f: impl FnOnce(&mut DeviceThreads) -> R) -> R {
        f(&mut self.state.borrow_mut().threads)
    }

    /// Returns the currently active thread rows (equivalent to `ActiveThreads`).
    pub fn active_threads(&self) -> Vec<DeviceThreadsRow> {
        ActiveThreads::rows(&self.state.borrow().threads)
    }

    /// Populates the directory with sample devices and threads for preview/screenshots (`showSample`).
    pub fn show_sample(&mut self, now_utc_ms: i64) {
        let nixos = "http://nixos.example:8790";
        self.state.borrow_mut().sample = false;
        self.set_hosts(vec![DirectoryHost {
            url: nixos.to_owned(),
            token: String::new(),
            name: "nixos".to_owned(),
            own: false,
        }]);
        let make_chat = |name: &str, state: &str, project: &str| RemoteChat {
            path: format!("AI/{name}.md"),
            name: name.to_owned(),
            state: state.to_owned(),
            project: project.to_owned(),
            ..RemoteChat::default()
        };
        let host = RemoteDevice {
            id: "host".to_owned(),
            app: true,
            ..RemoteDevice::default()
        };
        let phone = RemoteDevice {
            id: "dev_phone".to_owned(),
            name: "Pixel".to_owned(),
            kind: DeviceKind::Phone,
            last_seen: Some(now_utc_ms - 30_000),
            last_active: Some(now_utc_ms - 30_000),
            ..RemoteDevice::default()
        };
        let browser = RemoteDevice {
            id: "dev_browser".to_owned(),
            name: "Chrome".to_owned(),
            kind: DeviceKind::Browser,
            last_seen: Some(now_utc_ms - 3 * 24 * 60 * 60 * 1000),
            ..RemoteDevice::default()
        };
        let mut chats = HashMap::new();
        chats.insert(
            phone.id.clone(),
            vec![make_chat("Przypomnienie o fakturze", "asking", "")],
        );
        let heard = Heard {
            reached: true,
            devices: true,
            app_runs: true,
            heard_at: Some(now_utc_ms),
            list: RemoteDevices {
                devices: vec![host, phone, browser],
                you: String::new(),
            },
            chats,
        };
        let mut s = self.state.borrow_mut();
        s.sample = true;
        s.heard.insert(nixos.to_owned(), heard);
        let nixos_owned = nixos.to_owned();
        s.host_chats = Some(Rc::new(move || {
            vec![HostChat {
                row: RemoteChat {
                    path: "AI/Popraw testy.md".to_owned(),
                    name: "Popraw testy".to_owned(),
                    state: "running".to_owned(),
                    project: "sklep".to_owned(),
                    ..RemoteChat::default()
                },
                url: nixos_owned.clone(),
                host: "nixos".to_owned(),
            }]
        }));
        s.offers = vec![Offer {
            url: "http://stary.example:8790".to_owned(),
            name: "stary".to_owned(),
        }];
        s.refresh();
    }

    fn ask_devices(state_rc: &Rc<RefCell<State>>, host: &DirectoryHost) {
        let http = {
            let s = state_rc.borrow();
            if s.sample {
                return;
            }
            if let Some(&until) = s.old_until.get(&host.url)
                && until > s.clock.now_utc_ms()
            {
                return;
            }
            Rc::clone(&s.http)
        };
        let weak: Weak<RefCell<State>> = Rc::downgrade(state_rc);
        let host_cb = host.clone();
        let base = Url::new(&host.url);
        fetch_remote_devices(
            &*http,
            &base,
            &host.token,
            Box::new(move |devices, err| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                let mut s = state_rc.borrow_mut();
                if !s.hosts.contains(&host_cb) {
                    return;
                }
                let now_utc = s.clock.now_utc_ms();
                if err.status == 404 {
                    s.old_until
                        .insert(host_cb.url.clone(), now_utc.saturating_add(RETRY_OLD_MS));
                    let h = s.heard.entry(host_cb.url.clone()).or_default();
                    h.reached = true;
                    h.devices = false;
                } else if err.failed() {
                    let h = s.heard.entry(host_cb.url.clone()).or_default();
                    h.reached = false;
                } else {
                    let app_runs = devices
                        .devices
                        .iter()
                        .find(|d| d.id == "host")
                        .is_some_and(|d| d.app);
                    let h = s.heard.entry(host_cb.url.clone()).or_default();
                    h.reached = true;
                    h.devices = true;
                    h.heard_at = Some(now_utc);
                    h.list = devices;
                    h.app_runs = app_runs;
                    s.save_known();
                }
                s.sync_relayed();
                s.refresh();
            }),
        );
    }
}
