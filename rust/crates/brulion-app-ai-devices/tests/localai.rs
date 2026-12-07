use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use brulion_ai::ai::{Image, LocalBackend, Message, Reply, Request, Settings, text_message};
use brulion_ai::local::{LocalFile, LocalModel};
use brulion_ai::localfiles::FileTransport;
use brulion_ai::localrunner::Options as RunnerOptions;
use brulion_app_ai_devices::localai::{
    LocalAi, LocalAiEvent, LocalAiOptions, image_tokens_for, safe_name,
};
use brulion_app_ai_devices::testing::{
    FakeFileTransport, FakeLocalRunner, recording_opener, temp_test_dir, write_test_chat_gguf,
    write_test_projector_gguf,
};
use brulion_host::testing::FixedClock;
use brulion_qurl::Url;
use jiff::civil::DateTime;
use sha2::{Digest, Sha256};

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let digest = h.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn tiny_model(
    id: &str,
    name: &str,
    file_bytes: &[u8],
    projector_bytes: Option<&[u8]>,
) -> LocalModel {
    let mut m = LocalModel {
        id: id.to_owned(),
        name: name.to_owned(),
        label: name.to_owned(),
        maker: "Brulion".to_owned(),
        format: "chatml".to_owned(),
        file: LocalFile {
            name: format!("{id}.gguf"),
            url: format!("https://example.test/{id}.gguf"),
            bytes: file_bytes.len() as i64,
            sha256: sha256_hex(file_bytes),
            path: String::new(),
        },
        ..LocalModel::default()
    };
    if let Some(proj) = projector_bytes {
        m.projector = LocalFile {
            name: format!("{id}-mmproj.gguf"),
            url: format!("https://example.test/{id}-mmproj.gguf"),
            bytes: proj.len() as i64,
            sha256: sha256_hex(proj),
            path: String::new(),
        };
    }
    m
}

#[test]
fn pure_helpers_image_tokens_and_safe_name() {
    assert_eq!(image_tokens_for(16384), 1024);
    assert_eq!(image_tokens_for(4096), 512);
    assert_eq!(image_tokens_for(1024), 256);

    assert_eq!(safe_name("żółw model.gguf"), "___w_model.gguf");
    assert_eq!(safe_name("bez-rozszerzenia"), "bez-rozszerzenia.gguf");
    assert!(safe_name(&"a".repeat(200)).len() <= 120);
}

#[test]
fn download_answer_picture_fallback_idle_close_and_remove() {
    let dir = temp_test_dir("localai-main");
    let text_bytes = b"tiny-text-model-payload";
    let vision_bytes = b"tiny-vision-model-payload";
    let proj_bytes = b"tiny-projector-payload";
    let m_text = tiny_model("text-1b", "Text 1B", text_bytes, None);
    let m_vision = tiny_model("vision-2b", "Vision 2B", vision_bytes, Some(proj_bytes));

    let opened = Arc::new(Mutex::new(Vec::<RunnerOptions>::new()));
    let transport = Rc::new(FakeFileTransport::new());
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        1_795_435_200_000,
    ));

    let local = LocalAi::new(
        LocalAiOptions {
            folder: dir.to_string_lossy().into_owned(),
            state_folder: dir.join("states").to_string_lossy().into_owned(),
            models: vec![m_text, m_vision],
            open: Some(recording_opener(Arc::clone(&opened), "Odpowiedź z łąki")),
            idle_ms: 5_000,
            former_default: "vision-2b".to_owned(),
            memory: 0,
            ..LocalAiOptions::default()
        },
        Rc::clone(&transport) as Rc<dyn FileTransport>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock + Send + Sync>,
    );

    assert!(local.available());
    assert_eq!(local.chosen(), "text-1b");
    assert!(!local.has("text-1b"));
    assert_eq!(local.picture_model(), "Vision 2B");
    assert!(!local.picture_model_here());
    assert_eq!(local.kept_choice(), "");

    // Download vision model (2 files: weights + projector).
    local.download("vision-2b");
    assert!(local.downloading());
    assert!(local.downloading_other());
    assert!(local.working());
    assert!(local.notice().title.contains("Vision 2B"));

    let id1 = transport.last_id().expect("weights transfer");
    local.on_download_data(id1, 200, vision_bytes);
    local.on_download_finished(id1, 200, None);
    while local.check_pending() {
        local.step_download_check();
    }
    let id2 = transport.last_id().expect("projector transfer");
    local.on_download_data(id2, 200, proj_bytes);
    local.on_download_finished(id2, 200, None);
    while local.check_pending() {
        local.step_download_check();
    }

    assert!(local.has("vision-2b"));
    assert!(local.picture_model_here());
    // Former default is present while new default is not -> kept_choice keeps it.
    assert_eq!(local.kept_choice(), "vision-2b");

    // Download text model too.
    local.download("text-1b");
    let id3 = transport.last_id().expect("text transfer");
    local.on_download_data(id3, 200, text_bytes);
    local.on_download_finished(id3, 200, None);
    while local.check_pending() {
        local.step_download_check();
    }
    assert!(local.has("text-1b"));
    assert_eq!(local.kept_choice(), "");

    // Text request uses text-1b; image request automatically falls back to vision-2b!
    let settings = Settings {
        provider: "local".to_owned(),
        model: "text-1b".to_owned(),
        ..Settings::default()
    };

    let req = Request {
        messages: vec![text_message("user", "Cześć")],
        ..Request::default()
    };
    let got = Rc::new(RefCell::new(None::<Reply>));
    let got_cb = Rc::clone(&got);
    local.send(
        &settings,
        &req,
        Box::new(move |r| *got_cb.borrow_mut() = Some(r.clone())),
        None,
        Arc::new(AtomicBool::new(false)),
    );
    assert!(local.busy());
    assert!(local.notice().title.contains("answering"));
    local.drain_work();
    assert!(!local.busy());
    let reply = got.borrow().clone().expect("reply");
    assert!(reply.ok);
    assert_eq!(reply.text, "Odpowiedź z łąki");
    assert!(local.runner_open());

    // Picture request falls back to vision-2b with projector_path populated.
    let img_msg = Message {
        role: "user".to_owned(),
        content: "Co jest na zdjęciu?".to_owned(),
        images: vec![Image {
            media_type: "image/png".to_owned(),
            data: vec![1, 2, 3, 4],
        }],
        ..Message::default()
    };
    let img_req = Request {
        messages: vec![img_msg],
        ..Request::default()
    };
    let got2 = Rc::new(RefCell::new(None::<Reply>));
    let got2_cb = Rc::clone(&got2);
    local.send(
        &settings,
        &img_req,
        Box::new(move |r| *got2_cb.borrow_mut() = Some(r.clone())),
        None,
        Arc::new(AtomicBool::new(false)),
    );
    local.drain_work();
    assert!(got2.borrow().as_ref().expect("img reply").ok);
    {
        let opens = opened.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(opens.len(), 2);
        assert!(opens[0].projector_path.is_empty());
        assert!(!opens[1].projector_path.is_empty());
    }

    // Idle timeout closes open runner.
    clock.advance(6_000);
    local.run_timers();
    assert!(!local.runner_open());

    // Remove deletes model files.
    local.remove("text-1b");
    local.drain_work();
    assert!(!local.has("text-1b"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn own_gguf_model_add_copy_projector_rename_memory_limit_and_remove() {
    let dir = temp_test_dir("localai-own");
    let src_model = dir.join("source").join("moje-ai.gguf");
    let src_proj = dir.join("source").join("moje-mmproj.gguf");
    write_test_chat_gguf(&src_model, "Moje Żółte AI", "qwen2", 8192, 4096);
    write_test_projector_gguf(&src_proj, 1024);

    let transport = Rc::new(FakeFileTransport::new());
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        1_795_435_200_000,
    ));
    let dropped_flag = Arc::new(AtomicBool::new(false));
    let dropped_cb = Arc::clone(&dropped_flag);
    let opener: brulion_app_ai_devices::localai::Opener = Arc::new(move |opts| {
        let mut r = FakeLocalRunner::new("OK", !opts.projector_path.is_empty());
        r.dropped = Some(Arc::clone(&dropped_cb));
        Ok(Box::new(r))
    });

    let local = LocalAi::new(
        LocalAiOptions {
            folder: dir.join("models").to_string_lossy().into_owned(),
            open: Some(opener),
            probe: Some(Arc::new(|_| Ok(()))),
            copy_files: true,
            memory: 64 * 1024 * 1024 * 1024, // 64 GB
            ..LocalAiOptions::default()
        },
        Rc::clone(&transport) as Rc<dyn FileTransport>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock + Send + Sync>,
    );

    local.add_model_file(&Url::new(&format!(
        "file://{}",
        src_model.to_string_lossy()
    )));
    assert!(local.adding());
    assert!(local.working());
    local.drain_work();
    assert!(!local.adding());
    assert_eq!(local.add_error(), "");

    let own_list = local.own_models_list();
    assert_eq!(own_list.len(), 1);
    let own_id = own_list[0].id.clone();
    assert_eq!(own_list[0].name, "Moje Żółte AI");
    assert!(!own_list[0].sees);
    assert!(own_list[0].here);

    local.set_chosen(&own_id);
    assert!(local.model_own());
    assert!(local.model_details().contains("context 8192"));

    // Rename own model.
    local.rename_model("  Nowa  Nazwa  ");
    assert_eq!(local.model_name(), "Nowa Nazwa");

    // Add vision projector to chosen own model.
    local.add_projector(&Url::new(&format!("file://{}", src_proj.to_string_lossy())));
    local.drain_work();
    assert_eq!(local.add_error(), "");
    assert!(local.model_sees());
    assert!(!local.model_projector().is_empty());

    // Remove projector.
    local.remove_projector();
    local.drain_work();
    assert!(!local.model_sees());

    // Remove own model deletes copied file and emits OwnModelRemoved.
    let copied_path = local.model_path();
    let _ = local.take_events();
    local.remove(&own_id);
    local.drain_work();
    assert!(local.own_models_list().is_empty());
    assert!(!std::path::Path::new(&copied_path).exists());
    assert!(
        local
            .take_events()
            .contains(&LocalAiEvent::OwnModelRemoved(own_id))
    );

    // Memory limit refusal on a tiny-RAM device (10 MB).
    let tiny_ram = LocalAi::new(
        LocalAiOptions {
            folder: dir.join("models2").to_string_lossy().into_owned(),
            open: Some(Arc::new(|_| {
                Ok(Box::new(FakeLocalRunner::new("ok", false)))
            })),
            probe: Some(Arc::new(|_| Ok(()))),
            memory: 10 * 1024 * 1024,
            ..LocalAiOptions::default()
        },
        Rc::clone(&transport) as Rc<dyn FileTransport>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock + Send + Sync>,
    );
    tiny_ram.add_model_file(&Url::new(&format!(
        "file://{}",
        src_model.to_string_lossy()
    )));
    tiny_ram.drain_work();
    assert!(tiny_ram.add_error().contains("too much for it"));
    assert!(tiny_ram.own_models_list().is_empty());

    let _ = std::fs::remove_dir_all(&dir);
    let _ = dropped_flag.load(Ordering::SeqCst);
}
