//! CalDAV event querying, occurrence expansion, alarm collection, and CRUD/RSVP mutations.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use brulion_caldav::calendarsync::{CalendarRunReport, CalendarSync};
use brulion_caldav::eventalarms::{AlarmQuery, EventAlarmLimits, event_notifications_of_store};
use brulion_caldav::eventchange::{
    EventIntent, EventMoment, EventPatch, EventTimes, IntentKind, add_to_outbox, event_fields,
    instance_from_text, instance_text, new_event_uid, planned_change, problem_text,
};
use brulion_caldav::events::{
    CalendarData, ParseLimits, Participant, Participation, append_calendar_data, normalized_color,
    occurrences, typed_address,
};
use brulion_caldav::files::StdFiles;
use brulion_caldav::rrule::ExpandLimits;
use brulion_caldav::store::{CalendarEntry, CalendarSettings, CalendarStore};
use brulion_caldav::taskmap::TodoContext;
use brulion_dates::{DateSpec, UiLocale};
use brulion_qurl::Url as QUrl;
use brulion_reminders::ScheduledNotification;
use brulion_sync::http::HttpTransport;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ZonedDateTime};

use crate::paths::{PersistedCalDavConfig, normalize_root_str, validate_root};
use crate::sync::{SyncEventLoop, build_http_client};

use super::caldav::{
    caldav_account_passwords, caldav_store_dir, format_caldav_error,
    sync_store_settings_from_config,
};
use super::dto::{
    CalDavCalendarSummaryDto, CalDavCreateEventArgs, CalDavDeleteEventArgs, CalDavEventListDto,
    CalDavEventMutationResultDto, CalDavRsvpEventArgs, CalDavUpdateEventArgs,
    CalendarParticipantDto, ExternalCalendarEventDto,
};
use super::http::QueuedReqwestHttpTransport;

/// Parses an ISO `"YYYY-MM-DD"` date string into [`jiff::civil::Date`].
pub fn parse_ymd_date(raw: &str) -> Result<Date, String> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 3 {
        return Err(format!("Invalid date '{trimmed}': expected YYYY-MM-DD"));
    }
    let year: i16 = parts[0]
        .parse()
        .map_err(|_| format!("Invalid year in date '{trimmed}'"))?;
    let month: i8 = parts[1]
        .parse()
        .map_err(|_| format!("Invalid month in date '{trimmed}'"))?;
    let day: i8 = parts[2]
        .parse()
        .map_err(|_| format!("Invalid day in date '{trimmed}'"))?;
    Date::new(year, month, day).map_err(|_| format!("Out-of-range date '{trimmed}'"))
}

/// Parses a `"HH:MM"` clock time string into [`jiff::civil::Time`].
pub fn parse_hm_time(raw: &str) -> Result<Time, String> {
    let trimmed = raw.trim();
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 2 {
        return Err(format!("Invalid time '{trimmed}': expected HH:MM"));
    }
    let hour: i8 = parts[0]
        .parse()
        .map_err(|_| format!("Invalid hour in time '{trimmed}'"))?;
    let minute: i8 = parts[1]
        .parse()
        .map_err(|_| format!("Invalid minute in time '{trimmed}'"))?;
    Time::new(hour, minute, 0, 0).map_err(|_| format!("Out-of-range time '{trimmed}'"))
}

pub(super) fn participation_to_str(status: Participation) -> &'static str {
    match status {
        Participation::NeedsAction => "needsAction",
        Participation::Accepted => "accepted",
        Participation::Declined => "declined",
        Participation::Tentative => "tentative",
        Participation::Delegated => "delegated",
    }
}

fn parse_participation(raw: &str) -> Result<Participation, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "accepted" | "accept" => Ok(Participation::Accepted),
        "tentative" | "maybe" => Ok(Participation::Tentative),
        "declined" | "decline" => Ok(Participation::Declined),
        other => Err(format!(
            "Unsupported RSVP status '{other}': expected accepted, tentative, or declined"
        )),
    }
}

fn participant_to_dto(p: &Participant) -> CalendarParticipantDto {
    CalendarParticipantDto {
        address: p.address.clone(),
        name: p.name.clone(),
        status: participation_to_str(p.status).to_owned(),
        role: p.role.clone(),
    }
}

fn add_one_day(date: Date) -> Option<Date> {
    date.checked_add(Span::new().try_days(1).ok()?).ok()
}

struct OccurrenceCollectContext<'a> {
    source_id: &'a str,
    calendar_name: &'a str,
    calendar_color: &'a str,
    read_only: bool,
    account_addresses: &'a [String],
    range: (Date, Date),
    tz: &'a TimeZone,
    limits: &'a ExpandLimits,
}

fn collect_occurrences(
    data: &CalendarData,
    ctx: &OccurrenceCollectContext<'_>,
    out: &mut Vec<ExternalCalendarEventDto>,
) {
    let (from, to) = ctx.range;
    let (occs, _truncated) = occurrences(data, from, to, ctx.tz, ctx.limits);
    for occ in occs {
        let Some(ev) = data.events.get(occ.event) else {
            continue;
        };
        let title = if ev.summary.trim().is_empty() {
            "(No title)".to_owned()
        } else {
            ev.summary.trim().to_owned()
        };
        let first_day = occ.start.date.max(from);
        let last_day = occ.last_day().min(to);
        let start_time = if occ.all_day {
            None
        } else {
            Some(format!(
                "{:02}:{:02}",
                occ.start.time.hour(),
                occ.start.time.minute()
            ))
        };
        let end_time = if occ.all_day {
            None
        } else {
            Some(format!(
                "{:02}:{:02}",
                occ.end.time.hour(),
                occ.end.time.minute()
            ))
        };

        let instance_str = occ.instance.as_ref().map(instance_text);
        let fields_opt = event_fields(data, &occ.uid, occ.instance.as_ref(), ctx.tz).ok();
        let recurrence_rule = fields_opt
            .as_ref()
            .map(|f| {
                if !f.edit.rule.is_empty() {
                    f.edit.rule.clone()
                } else {
                    f.rule_text.clone()
                }
            })
            .unwrap_or_else(|| ev.rrule_text.clone());
        let reminder_minutes = fields_opt
            .as_ref()
            .and_then(|f| (f.edit.reminder_minutes >= 0).then_some(f.edit.reminder_minutes));
        let event_end_date = Some(format!(
            "{:04}-{:02}-{:02}",
            occ.last_day().year(),
            occ.last_day().month(),
            occ.last_day().day()
        ));
        let color = {
            let ev_color = normalized_color(&ev.color);
            if !ev_color.is_empty() {
                ev_color
            } else {
                normalized_color(ctx.calendar_color)
            }
        };
        let organizer = if ev.organizer.address.is_empty() {
            None
        } else {
            Some(participant_to_dto(&ev.organizer))
        };
        let attendees: Vec<CalendarParticipantDto> =
            ev.attendees.iter().map(participant_to_dto).collect();
        let my_status = ev
            .attendees
            .iter()
            .find(|a| {
                ctx.account_addresses
                    .iter()
                    .any(|addr| addr.eq_ignore_ascii_case(&a.address))
            })
            .map(|a| participation_to_str(a.status).to_owned());
        let is_organizer = ev.organizer.address.is_empty()
            || ctx
                .account_addresses
                .iter()
                .any(|addr| addr.eq_ignore_ascii_case(&ev.organizer.address));

        let mut day = first_day;
        let mut steps = 0usize;
        while day <= last_day && steps < 366 {
            let date_str = format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day());
            let day_start = if day == occ.start.date {
                start_time.clone()
            } else {
                None
            };
            let day_end = if day == occ.last_day() {
                end_time.clone()
            } else {
                None
            };
            let id = format!(
                "{}:{}:{date_str}:{}",
                ctx.source_id,
                occ.uid,
                day_start.as_deref().unwrap_or("allday")
            );
            out.push(ExternalCalendarEventDto {
                id,
                title: title.clone(),
                date: date_str,
                start_time: day_start,
                end_time: day_end,
                all_day: occ.all_day || day != occ.start.date,
                calendar_name: ctx.calendar_name.to_owned(),
                location: ev.location.trim().to_owned(),
                description: ev.description.trim().to_owned(),
                calendar_id: ctx.source_id.to_owned(),
                uid: occ.uid.clone(),
                instance: instance_str.clone(),
                end_date: event_end_date.clone(),
                read_only: ctx.read_only,
                recurring: occ.recurring,
                recurrence_rule: recurrence_rule.clone(),
                reminder_minutes,
                color: color.clone(),
                organizer: organizer.clone(),
                attendees: attendees.clone(),
                my_status: my_status.clone(),
                is_organizer,
            });
            steps += 1;
            let Some(next) = add_one_day(day) else {
                break;
            };
            day = next;
        }
    }
}

/// Reads and expands cached CalDAV & ICS events (and calendar summaries) from `store_dir` within
/// `[from_date, to_date]` (inclusive).
pub fn list_caldav_events_from_store(
    store_dir: &Path,
    from_date: &str,
    to_date: &str,
    tz: &TimeZone,
) -> Result<CalDavEventListDto, String> {
    let from = parse_ymd_date(from_date)?;
    let to = parse_ymd_date(to_date)?;
    if from > to {
        return Ok(CalDavEventListDto {
            events: Vec::new(),
            calendars: Vec::new(),
        });
    }
    if !store_dir.exists() {
        return Ok(CalDavEventListDto {
            events: Vec::new(),
            calendars: Vec::new(),
        });
    }

    let folder = store_dir.to_string_lossy().into_owned();
    let store = CalendarStore::new(&folder, Rc::new(StdFiles));
    let settings = store.settings();
    let parse_limits = ParseLimits::default();
    let expand_limits = ExpandLimits::default();
    let mut events: Vec<ExternalCalendarEventDto> = Vec::new();
    let mut calendars: Vec<CalDavCalendarSummaryDto> = Vec::new();

    for cal in &settings.calendars {
        if !cal.visible || !cal.show_events {
            continue;
        }
        let acct = settings.account(&cal.account);
        let acct_label = acct
            .map(|a| a.name.trim())
            .filter(|n| !n.is_empty())
            .unwrap_or("CalDAV")
            .to_owned();
        let acct_addresses: Vec<String> = acct.map_or_else(Vec::new, |a| a.addresses.clone());
        let state = store.state(&cal.id);
        let mut data = CalendarData::default();
        for (href, res) in &state.resources {
            if res.kind == "VEVENT" || res.kind.is_empty() {
                append_calendar_data(&mut data, &res.data, href, &parse_limits);
            }
        }
        let cal_name = if !cal.name.trim().is_empty() {
            cal.name.trim().to_owned()
        } else if !data.name.trim().is_empty() {
            data.name.trim().to_owned()
        } else {
            "CalDAV".to_owned()
        };
        let cal_color = normalized_color(&cal.color);
        calendars.push(CalDavCalendarSummaryDto {
            id: cal.id.clone(),
            name: cal_name.clone(),
            account_id: cal.account.clone(),
            account_label: acct_label,
            read_only: cal.read_only,
            show_events: cal.show_events,
            alarms: cal.alarms,
            color: cal_color.clone(),
        });
        if state.resources.is_empty() {
            continue;
        }
        let ctx = OccurrenceCollectContext {
            source_id: &cal.id,
            calendar_name: &cal_name,
            calendar_color: &cal_color,
            read_only: cal.read_only,
            account_addresses: &acct_addresses,
            range: (from, to),
            tz,
            limits: &expand_limits,
        };
        collect_occurrences(&data, &ctx, &mut events);
    }

    for sub in &settings.subscriptions {
        if !sub.visible {
            continue;
        }
        let raw = store.feed_data(&sub.id);
        let mut data = CalendarData::default();
        if !raw.is_empty() {
            append_calendar_data(&mut data, &raw, "", &parse_limits);
        }
        let cal_name = if !sub.name.trim().is_empty() {
            sub.name.trim().to_owned()
        } else if !data.name.trim().is_empty() {
            data.name.trim().to_owned()
        } else {
            let host = QUrl::new(&sub.url).host();
            if host.is_empty() {
                "ICS".to_owned()
            } else {
                host
            }
        };
        let sub_color = normalized_color(&sub.color);
        calendars.push(CalDavCalendarSummaryDto {
            id: sub.id.clone(),
            name: cal_name.clone(),
            account_id: String::new(),
            account_label: "ICS".to_owned(),
            read_only: true,
            show_events: true,
            alarms: sub.alarms,
            color: sub_color.clone(),
        });
        if raw.is_empty() {
            continue;
        }
        let ctx = OccurrenceCollectContext {
            source_id: &sub.id,
            calendar_name: &cal_name,
            calendar_color: &sub_color,
            read_only: true,
            account_addresses: &[],
            range: (from, to),
            tz,
            limits: &expand_limits,
        };
        collect_occurrences(&data, &ctx, &mut events);
    }

    events.sort_by(|a, b| {
        a.date
            .cmp(&b.date)
            .then_with(|| b.all_day.cmp(&a.all_day))
            .then_with(|| {
                a.start_time
                    .as_deref()
                    .unwrap_or("")
                    .cmp(b.start_time.as_deref().unwrap_or(""))
            })
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    Ok(CalDavEventListDto { events, calendars })
}

/// Resolves the vault's `CalendarStore` directory by opening the vault metadata to obtain its
/// stable `vault_id`. Returns `None` when `vault_root` cannot be opened.
pub fn caldav_store_dir_for_vault(state_dir: Option<&Path>, vault_root: &str) -> Option<PathBuf> {
    let vault_path = validate_root(vault_root).ok()?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", fs, clock);
    vault.open().ok()?;
    Some(caldav_store_dir(state_dir, &vault_root_norm, vault.id()))
}

/// Collects upcoming `VALARM` notifications from every CalDAV calendar and ICS subscription with
/// alarms enabled in `store_dir` within `[from, to]` (inclusive).
pub fn collect_caldav_event_alarms(
    store_dir: &Path,
    from: &ZonedDateTime,
    to: &ZonedDateTime,
    tz: &TimeZone,
    locale: UiLocale,
) -> Vec<ScheduledNotification> {
    if !store_dir.exists() {
        return Vec::new();
    }
    let folder = store_dir.to_string_lossy().into_owned();
    let store = CalendarStore::new(&folder, Rc::new(StdFiles));
    let query = AlarmQuery {
        from,
        to,
        zone: tz,
        locale,
        limits: EventAlarmLimits::default(),
    };
    event_notifications_of_store(&store, &query)
}

/// Resolves an optional `calendar_id` against `settings` (falling back to the first writable
/// event calendar when `calendar_id` is empty: not read-only, its events shown, and not a
/// task-only collection — the checks `planned_change` makes of an explicit id).
pub(super) fn resolve_target_calendar<'a>(
    settings: &'a CalendarSettings,
    calendar_id: &str,
) -> Result<&'a CalendarEntry, String> {
    let trimmed = calendar_id.trim();
    if !trimmed.is_empty() {
        return settings
            .calendar(trimmed)
            .ok_or_else(|| format!("CalDAV calendar '{trimmed}' not found"));
    }
    settings
        .calendars
        .iter()
        .find(|c| {
            c.show_events
                && !c.read_only
                && (c.components.is_empty() || c.components.iter().any(|k| k == "VEVENT"))
        })
        .ok_or_else(|| "No writable CalDAV calendar is configured".to_owned())
}

/// Applies an [`EventIntent`] locally into `store` (optimistic resource update + outbox queue) and
/// returns `(resolved_calendar_id, uid)`.
pub fn apply_caldav_event_intent_in_store(
    store: &mut CalendarStore,
    mut intent: EventIntent,
    tz: &TimeZone,
    now: ZonedDateTime,
) -> Result<(String, String), String> {
    let settings = store.settings();
    let cal = resolve_target_calendar(&settings, &intent.calendar_id)?.clone();
    intent.calendar_id.clone_from(&cal.id);
    if intent.uid.trim().is_empty() {
        intent.uid = new_event_uid();
    }
    if intent.addresses.is_empty()
        && let Some(acct) = settings.account(&cal.account)
    {
        intent.addresses.clone_from(&acct.addresses);
    }
    let mut state = store.state(&cal.id);
    let ctx = TodoContext::new(now, Some(tz.clone()));
    let planned = planned_change(&cal, &state, &intent, &ctx)
        .map_err(|problem| problem_text(problem).to_owned())?;
    add_to_outbox(&mut state, planned.change);
    if !store.save_state(&cal.id, &state) {
        return Err("Could not save CalDAV calendar state".to_owned());
    }
    Ok((cal.id, intent.uid))
}

pub(super) fn build_create_intent(args: &CalDavCreateEventArgs) -> Result<EventIntent, String> {
    let start_date = parse_ymd_date(&args.date)?;
    let start_time = if args.all_day {
        None
    } else {
        match args.start_time.as_deref().map(str::trim) {
            Some(raw) if !raw.is_empty() => Some(parse_hm_time(raw)?),
            _ => Some(Time::new(9, 0, 0, 0).expect("valid default time")),
        }
    };
    let end_date_opt = match args.end_date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(parse_ymd_date(raw)?),
        _ => None,
    };
    let end_time_opt = if args.all_day {
        None
    } else {
        match args.end_time.as_deref().map(str::trim) {
            Some(raw) if !raw.is_empty() => Some(parse_hm_time(raw)?),
            _ => None,
        }
    };
    let end_moment = match (end_date_opt, end_time_opt) {
        (Some(d), t) => Some(EventMoment::Day(DateSpec::new(d, t))),
        (None, Some(t)) => Some(EventMoment::Time(t)),
        (None, None) => None,
    };
    let invitees: Vec<String> = args
        .invitees
        .iter()
        .map(|s| typed_address(s))
        .filter(|s| !s.is_empty())
        .collect();
    Ok(EventIntent {
        kind: IntentKind::Create,
        calendar_id: args.calendar_id.trim().to_owned(),
        uid: new_event_uid(),
        patch: EventPatch {
            title: Some(args.title.clone()),
            location: (!args.location.trim().is_empty()).then(|| args.location.clone()),
            description: (!args.description.trim().is_empty()).then(|| args.description.clone()),
            times: EventTimes {
                start: Some(EventMoment::Day(DateSpec::new(start_date, start_time))),
                end: end_moment,
                all_day: Some(args.all_day),
            },
            rule: (!args.recurrence_rule.trim().is_empty()).then(|| args.recurrence_rule.clone()),
            reminder_minutes: args.reminder_minutes,
            invitees: (!invitees.is_empty()).then_some(invitees),
        },
        ..EventIntent::default()
    })
}

pub(super) fn build_update_intent(args: &CalDavUpdateEventArgs) -> Result<EventIntent, String> {
    let instance = match args.instance.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(
            instance_from_text(raw)
                .ok_or_else(|| format!("Invalid recurrence instance key '{raw}'"))?,
        ),
        _ => None,
    };
    let start_date_opt = match args.date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(parse_ymd_date(raw)?),
        _ => None,
    };
    let start_time_opt = match args.start_time.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() && args.all_day != Some(true) => Some(parse_hm_time(raw)?),
        _ => None,
    };
    let start_moment = match (start_date_opt, start_time_opt) {
        (Some(d), t) => Some(EventMoment::Day(DateSpec::new(d, t))),
        (None, Some(t)) => Some(EventMoment::Time(t)),
        (None, None) => None,
    };
    let end_date_opt = match args.end_date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(parse_ymd_date(raw)?),
        _ => None,
    };
    let end_time_opt = match args.end_time.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() && args.all_day != Some(true) => Some(parse_hm_time(raw)?),
        _ => None,
    };
    let end_moment = match (end_date_opt, end_time_opt) {
        (Some(d), t) => Some(EventMoment::Day(DateSpec::new(d, t))),
        (None, Some(t)) => Some(EventMoment::Time(t)),
        (None, None) => None,
    };
    let invitees = args.invitees.as_ref().map(|list| {
        list.iter()
            .map(|s| typed_address(s))
            .filter(|s| !s.is_empty())
            .collect()
    });
    Ok(EventIntent {
        kind: IntentKind::Change,
        calendar_id: args.calendar_id.trim().to_owned(),
        uid: args.uid.trim().to_owned(),
        instance,
        patch: EventPatch {
            title: args.title.clone(),
            location: args.location.clone(),
            description: args.description.clone(),
            times: EventTimes {
                start: start_moment,
                end: end_moment,
                all_day: args.all_day,
            },
            rule: args.recurrence_rule.clone(),
            reminder_minutes: args.reminder_minutes,
            invitees,
        },
        ..EventIntent::default()
    })
}

pub(super) fn build_delete_intent(args: &CalDavDeleteEventArgs) -> Result<EventIntent, String> {
    let instance = match args.instance.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(
            instance_from_text(raw)
                .ok_or_else(|| format!("Invalid recurrence instance key '{raw}'"))?,
        ),
        _ => None,
    };
    Ok(EventIntent {
        kind: IntentKind::Delete,
        calendar_id: args.calendar_id.trim().to_owned(),
        uid: args.uid.trim().to_owned(),
        instance,
        ..EventIntent::default()
    })
}

pub(super) fn build_rsvp_intent(args: &CalDavRsvpEventArgs) -> Result<EventIntent, String> {
    let instance = match args.instance.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => Some(
            instance_from_text(raw)
                .ok_or_else(|| format!("Invalid recurrence instance key '{raw}'"))?,
        ),
        _ => None,
    };
    let answer = parse_participation(&args.status)?;
    Ok(EventIntent {
        kind: IntentKind::Answer,
        calendar_id: args.calendar_id.trim().to_owned(),
        uid: args.uid.trim().to_owned(),
        instance,
        answer: Some(answer),
        ..EventIntent::default()
    })
}

/// Applies a CalDAV event mutation to the vault's local `CalendarStore` outbox and immediately
/// pushes the target calendar to the server via [`CalendarSync::run_one`]. If the server is
/// unreachable offline, the change remains queued in the local outbox (`synced: false`).
pub fn mutate_caldav_event_blocking(
    vault_root: &str,
    cfg: &PersistedCalDavConfig,
    state_dir: Option<&Path>,
    intent: EventIntent,
) -> Result<CalDavEventMutationResultDto, String> {
    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", fs, clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open vault for CalDAV mutation: {e}"))?;
    let store_dir = caldav_store_dir(state_dir, &vault_root_norm, vault.id());
    let folder = store_dir.to_string_lossy().into_owned();
    let mut store = CalendarStore::new(&folder, Rc::new(StdFiles));
    let _ = sync_store_settings_from_config(&mut store, cfg)?;

    let tz = TimeZone::system();
    let now = ZonedDateTime::new(Timestamp::now(), tz.clone());
    let (calendar_id, uid) = apply_caldav_event_intent_in_store(&mut store, intent, &tz, now)?;

    // Attempt immediate push to the remote CalDAV server; keep queued locally if offline.
    let mut synced = false;
    let mut push_note = String::new();
    if let Ok(http_client) = build_http_client() {
        let store_rc = Rc::new(RefCell::new(store));
        let handle = Rc::new(tauri::async_runtime::handle());
        let lp = SyncEventLoop::new();
        let transport: Rc<dyn HttpTransport> = Rc::new(QueuedReqwestHttpTransport::new(
            http_client,
            handle,
            lp.post(),
            None,
        ));
        let sync = CalendarSync::new(Rc::clone(&store_rc), lp.post());
        sync.set_transports(Some(Rc::clone(&transport)), Some(transport));
        let passwords = caldav_account_passwords(cfg);
        sync.set_passwords(move |account_id| {
            passwords.get(account_id).cloned().unwrap_or_default()
        });
        sync.set_zone(Some(tz));
        sync.set_clock(Timestamp::now);

        let report_slot: Rc<RefCell<Option<CalendarRunReport>>> = Rc::new(RefCell::new(None));
        let report_sink = Rc::clone(&report_slot);
        sync.run_one(&calendar_id, move |report| {
            *report_sink.borrow_mut() = Some(report.clone());
        });
        lp.run_until(|| report_slot.borrow().is_some());
        if let Some(report) = report_slot.borrow_mut().take() {
            if report.failed.is_empty() && !report.error.is_error() {
                synced = true;
            } else if report.error.is_error() {
                push_note = format_caldav_error(&report.error);
            }
        }
    }

    let message = if synced {
        "Saved and synced with CalDAV server".to_owned()
    } else if push_note.is_empty() {
        "Saved locally — queued for next CalDAV sync".to_owned()
    } else {
        format!("Saved locally (queued for sync: {push_note})")
    };

    Ok(CalDavEventMutationResultDto {
        ok: true,
        synced,
        uid,
        calendar_id,
        message,
    })
}
