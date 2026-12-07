#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_ai::{LocalFile, LocalModel};
use brulion_host::testing::FixedClock;
use sha2::{Digest, Sha256};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "brulion-app-media-{tag}-{}-{seq}-{nanos:x}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    pub fn path(&self) -> String {
        self.0.to_str().expect("utf8 path").to_owned()
    }

    pub fn file_path(&self, rel: &str) -> String {
        format!("{}/{rel}", self.path())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn fixed_clock() -> Arc<FixedClock> {
    let dt = jiff::civil::date(2026, 11, 20).at(18, 30, 0, 0);
    Arc::new(FixedClock::new(dt, 1_795_113_000_000))
}

/// Builds a fake Whisper [`LocalModel`], optionally writing its file and `.downloaded` marker into
/// `folder` (mirrors `fakeModel` in `tst_media_transcriber.cpp`).
pub fn fake_model(folder: &str, id: &str, bytes: &[u8], here: bool) -> LocalModel {
    let sha = brulion_qt::to_hex(&Sha256::digest(bytes));
    let model = LocalModel {
        id: id.to_owned(),
        name: format!("Whisper {id}"),
        label: id.to_owned(),
        maker: "OpenAI".to_owned(),
        format: "whisper".to_owned(),
        file: LocalFile {
            name: format!("ggml-{id}.bin"),
            url: format!("http://127.0.0.1:1/{id}"),
            sha256: sha,
            bytes: bytes.len() as i64,
            path: String::new(),
        },
        license: "MIT".to_owned(),
        ..LocalModel::default()
    };
    if here {
        std::fs::create_dir_all(folder).expect("create model dir");
        std::fs::write(format!("{folder}/{}", model.file.name), bytes).expect("write model");
        std::fs::write(format!("{folder}/{id}.downloaded"), b"").expect("write marker");
    }
    model
}
