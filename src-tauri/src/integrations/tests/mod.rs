//! Unit tests for the native integrations module.

use std::path::PathBuf;
use std::rc::Rc;

use brulion_caldav::eventchange::EventMoment;
use brulion_caldav::files::StdFiles;
use brulion_caldav::store::{Account, CalendarEntry, CalendarSettings, CalendarStore};
use brulion_dates::DateSpec;
use brulion_host::{Http, HttpCallback, HttpRequest, RequestId};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::Callback;
use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use super::dto::{CalDavCreateEventArgs, CalDavUpdateEventArgs};

mod caldav_events;
mod caldav_sync;
mod config_and_dto;
mod github;
mod origin_binding;
mod syncthing;

const POLISH: &str = "Zażółć gęślą jaźń — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";

struct DummyHttp;

impl Http for DummyHttp {
    fn send(&self, _request: HttpRequest, _done: HttpCallback) -> RequestId {
        RequestId(1)
    }

    fn cancel(&self, _id: RequestId) {}
}

struct MockSyncthingTransport {
    vault_path: String,
}

impl HttpTransport for MockSyncthingTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let resp = if request.url.contains("/rest/config/folders") {
            let body = serde_json::json!([
                {
                    "id": "brulion-notes",
                    "label": "Brulion Notes",
                    "path": self.vault_path,
                    "paused": false
                }
            ])
            .to_string()
            .into_bytes();
            TransportResponse {
                status: 200,
                body,
                ..TransportResponse::default()
            }
        } else if request.url.contains("/rest/system/connections") {
            let body = serde_json::json!({
                "connections": {
                    "DEV-1": { "connected": true },
                    "DEV-2": { "connected": false },
                    "DEV-3": { "connected": true }
                }
            })
            .to_string()
            .into_bytes();
            TransportResponse {
                status: 200,
                body,
                ..TransportResponse::default()
            }
        } else if request.url.contains("/rest/db/status") {
            let body = serde_json::json!({
                "state": "syncing",
                "needFiles": 3,
                "globalFiles": 42,
                "needBytes": 2500,
                "globalBytes": 10000,
                "errors": 0,
                "pullErrors": 0
            })
            .to_string()
            .into_bytes();
            TransportResponse {
                status: 200,
                body,
                ..TransportResponse::default()
            }
        } else {
            TransportResponse {
                status: 404,
                ..TransportResponse::default()
            }
        };
        done(resp);
    }
}

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone")
}

fn ts(text: &str) -> Timestamp {
    text.parse().expect("RFC 3339 timestamp")
}

fn zoned(y: i16, m: i8, d: i8, h: i8, min: i8, tz: &TimeZone) -> ZonedDateTime {
    jiff::civil::date(y, m, d)
        .at(h, min, 0, 0)
        .to_zoned_datetime(tz.clone())
        .expect("zoned time")
}

fn event_entry(id: &str, account: &str) -> CalendarEntry {
    CalendarEntry {
        id: id.to_owned(),
        account: account.to_owned(),
        url: format!("https://dav.example.org/cal/jan/{id}/"),
        name: id.to_owned(),
        show_events: true,
        alarms: true,
        visible: true,
        ..CalendarEntry::default()
    }
}

fn account(id: &str, addresses: &[&str]) -> Account {
    Account {
        id: id.to_owned(),
        server: "https://dav.example.org".to_owned(),
        user: "jan".to_owned(),
        name: "Konto główne".to_owned(),
        addresses: addresses.iter().map(|a| (*a).to_owned()).collect(),
        ..Account::default()
    }
}

fn settings_of(calendars: Vec<CalendarEntry>, accounts: Vec<Account>) -> CalendarSettings {
    CalendarSettings {
        accounts,
        calendars,
        subscriptions: Vec::new(),
    }
}

fn temp_store(settings: &CalendarSettings) -> (tempfile::TempDir, PathBuf, CalendarStore) {
    let dir = tempfile::tempdir().expect("temp dir");
    let store_dir = dir.path().join("calendars").join("vault-ąę");
    let folder = store_dir.to_string_lossy().into_owned();
    let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));
    assert!(store.save_settings(settings));
    (dir, store_dir, store)
}

fn create_args(date: &str, title: &str) -> CalDavCreateEventArgs {
    CalDavCreateEventArgs {
        calendar_id: String::new(),
        title: title.to_owned(),
        date: date.to_owned(),
        end_date: None,
        all_day: false,
        start_time: None,
        end_time: None,
        location: String::new(),
        description: String::new(),
        recurrence_rule: String::new(),
        reminder_minutes: None,
        invitees: Vec::new(),
    }
}

fn update_args(uid: &str) -> CalDavUpdateEventArgs {
    CalDavUpdateEventArgs {
        calendar_id: "c-events".to_owned(),
        uid: uid.to_owned(),
        instance: None,
        title: None,
        date: None,
        end_date: None,
        all_day: None,
        start_time: None,
        end_time: None,
        location: None,
        description: None,
        recurrence_rule: None,
        reminder_minutes: None,
        invitees: None,
    }
}

fn day(y: i16, m: i8, d: i8, time: Option<(i8, i8)>) -> EventMoment {
    EventMoment::Day(DateSpec::new(
        jiff::civil::date(y, m, d),
        time.map(|(h, min)| Time::new(h, min, 0, 0).unwrap()),
    ))
}

fn now_utc() -> ZonedDateTime {
    ZonedDateTime::new(ts("2026-03-01T12:00:00Z"), TimeZone::UTC)
}
