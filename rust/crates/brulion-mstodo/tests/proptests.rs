//! Property tests: whatever Microsoft answers, the sign-in and the download end in one event or
//! wait for the host, never panic, and never put the token into a message.

mod common;

use brulion_mstodo::{
    DeviceCodeLogin, DownloadEvent, LoginEvent, TodoDownload, describe_auth_error,
    normalized_authority, normalized_client_id, validate_authority, validate_client_id,
};
use common::*;
use proptest::prelude::*;

proptest! {
    #[test]
    fn inputs_are_validated_without_panics(client in "\\PC{0,50}", authority in "\\PC{0,300}") {
        let _ = validate_client_id(&client);
        let _ = validate_authority(&authority);
        // Normalizing an authority is idempotent, and does not change whether it is valid.
        let _ = normalized_client_id(&client);
        let a = normalized_authority(&authority);
        prop_assert!(!a.is_empty());
        prop_assert_eq!(normalized_authority(&a), a.clone());
        prop_assert_eq!(validate_authority(&a).is_empty(), validate_authority(&authority).is_empty());
    }

    #[test]
    fn errors_are_explained_without_leaking(
        error in "[a-z_]{0,20}",
        description in "\\PC{0,200}",
        codes in prop::collection::vec(any::<i32>(), 0..3),
        notes in any::<bool>(),
    ) {
        let scope = if notes { "Notes.Read" } else { "Tasks.Read" };
        let e = describe_auth_error(&error, &description, &codes, scope);
        prop_assert!(!e.code.is_empty());
        prop_assert!(!e.message.is_empty());
        prop_assert!(e.message.chars().count() < 1200);
    }

    #[test]
    fn a_sign_in_against_any_answers_never_panics(
        script in prop::collection::vec(
            prop_oneof![
                Just("authorization_pending".to_owned()),
                Just("slow_down".to_owned()),
                Just("authorization_declined".to_owned()),
                Just("expired_token".to_owned()),
                Just("network".to_owned()),
                Just("AADSTS7000218".to_owned()),
                Just("AADSTS65001".to_owned()),
                "[a-z_]{1,12}",
            ],
            0..12,
        ),
        expires_in in -10i64..5000,
        interval in -10i64..100,
    ) {
        let ms = FakeMicrosoft::new();
        ms.with(|m| {
            m.poll_script = script.into_iter().collect();
            m.expires_in = expires_in;
            m.interval = interval;
        });
        let http = ms.http();
        let clock = clock();
        let mut login = DeviceCodeLogin::new(clock.clone());
        login.set_time_unit_ms(1);
        login.start(&ms.client_id(), "consumers");
        let events = drive_login(&mut login, &http, &clock);
        // One end, at the most (the code may expire first); and the token only in SignedIn.
        let ends = events
            .iter()
            .filter(|e| matches!(e, LoginEvent::SignedIn { .. } | LoginEvent::Failed { .. }))
            .count();
        prop_assert_eq!(ends, 1, "{:?}", events);
        prop_assert!(!login.active());
        for e in &events {
            if let LoginEvent::Failed { message, .. } = e {
                prop_assert!(!message.contains(&ms.access_token()));
            }
        }
    }

    #[test]
    fn a_download_of_any_shape_ends(
        lists in 0usize..4,
        tasks_per_list in 0usize..6,
        list_page in 1usize..4,
        task_page in 1usize..4,
        ignore_expand in any::<bool>(),
        refuse_expand in any::<bool>(),
        throttle in 0i32..4,
        max_tasks in 1i32..12,
    ) {
        let ms = FakeMicrosoft::new();
        ms.with(|m| {
            for l in 0..lists {
                let id = format!("L{l}");
                m.lists.push(obj(vec![("id", s(&id)), ("displayName", s(&format!("Lista {l}")))]));
                let tasks = (0..tasks_per_list)
                    .map(|t| obj(vec![("id", s(&format!("{id}-T{t}"))), ("title", s(&format!("Zadanie {t}"))),
                                       ("hasAttachments", brulion_qtjson::Value::Bool(t % 2 == 0))]))
                    .collect();
                m.tasks.insert(id, tasks);
            }
            m.list_page_size = list_page;
            m.task_page_size = task_page;
            m.ignore_expand = ignore_expand;
            m.refuse_expand = refuse_expand;
            m.throttle = throttle;
        });
        let http = ms.http();
        let mut d = TodoDownload::new(clock());
        d.set_time_unit_ms(1);
        d.set_limits(brulion_mstodo::DownloadLimits { max_tasks, ..Default::default() });
        d.start(&ms.access_token());
        let events = drive_download(&mut d, &http);
        let ends: Vec<&DownloadEvent> = events
            .iter()
            .filter(|e| matches!(e, DownloadEvent::Finished { .. } | DownloadEvent::Failed { .. }))
            .collect();
        prop_assert_eq!(ends.len(), 1, "{:?}", ends);
        prop_assert!(!d.active());
        if let DownloadEvent::Finished { bundle, .. } = ends[0] {
            let value = brulion_qtjson::parse(bundle).unwrap();
            let got: usize = value
                .get("lists")
                .items()
                .iter()
                .map(|l| l.get("tasks").items().len())
                .sum();
            // The lists are collected page by page like the tasks (download.cpp): the paging
            // stops once `max_tasks` items are in, so only whole pages of lists come.
            let max = max_tasks as usize;
            let seen = lists.min(max.div_ceil(list_page) * list_page);
            prop_assert_eq!(got, (seen * tasks_per_list).min(max));
            prop_assert_eq!(value.get("lists").items().len(), seen);
        } else {
            prop_assert!(false, "{:?}", ends[0]);
        }
    }
}
