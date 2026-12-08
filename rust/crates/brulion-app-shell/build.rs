//! Compresses the in-app documentation notebooks (`docs/guide/{en,pl,de}/**/*.md`) into
//! raw-DEFLATE binary packs in `OUT_DIR` so every build (Tauri desktop, Android, and browser
//! WebAssembly) ships the complete offline guide in ~660 KiB instead of ~2 MiB raw Markdown.

use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::DeflateEncoder;

const LANGUAGES: &[&str] = &["en", "pl", "de"];

fn collect_markdown_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    println!("cargo:rerun-if-changed={}", dir.display());
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut sorted_entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    sorted_entries.sort();

    for path in sorted_entries {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            collect_markdown_files(root, &path, out);
        } else if meta.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md") {
            println!("cargo:rerun-if-changed={}", path.display());
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_str = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((rel_str, path));
            }
        }
    }
}

fn pack_language(guide_root: &Path, out_dir: &Path, lang: &str) {
    let lang_dir = guide_root.join(lang);
    let mut files = Vec::new();
    if lang_dir.is_dir() {
        collect_markdown_files(&lang_dir, &lang_dir, &mut files);
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    let count = u32::try_from(files.len()).expect("guide page count fits u32");
    encoder
        .write_all(&count.to_le_bytes())
        .expect("encode count");

    for (rel_path, abs_path) in files {
        let content = fs::read(&abs_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", abs_path.display()));
        let path_bytes = rel_path.as_bytes();
        let path_len = u32::try_from(path_bytes.len()).expect("path len fits u32");
        let content_len = u32::try_from(content.len()).expect("content len fits u32");

        encoder
            .write_all(&path_len.to_le_bytes())
            .expect("encode path len");
        encoder.write_all(path_bytes).expect("encode path");
        encoder
            .write_all(&content_len.to_le_bytes())
            .expect("encode content len");
        encoder.write_all(&content).expect("encode content");
    }

    let compressed = encoder.finish().expect("finish deflate stream");
    let out_path = out_dir.join(format!("guide_{lang}.deflate"));
    fs::write(&out_path, compressed)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", out_path.display()));
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let guide_root = manifest_dir.join("../../../docs/guide");

    println!("cargo:rerun-if-changed={}", guide_root.display());
    for lang in LANGUAGES {
        pack_language(&guide_root, &out_dir, lang);
    }
}
