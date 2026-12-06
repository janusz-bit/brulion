//! A model of the user's own (`tst_ai_gguf.cpp`): a GGUF file's header read from crafted bytes —
//! a well-formed model, a Polish name, its vocabulary's tags, a projector, an adapter —,
//! malformed and truncated files refused with a reason (never a crash or a large allocation:
//! counts and lengths beyond the file), the memory a model needs and the device's, and the list
//! of own models as the app keeps it.

mod common;

use brulion_ai::gguf::{
    GgufInfo, MAX_TEMPLATE_BYTES, mem_total_from, memory_needed, quantization_name, read_gguf,
    read_gguf_file, size_name,
};
use brulion_ai::local::is_small;
use brulion_ai::ownmodels::{
    OwnModel, is_own_model_id, is_projector, local_model_of, own_model_from, own_model_id,
    read_own_models, write_own_models,
};
use common::TempDir;
use common::gguf_writer::{Gguf, number};
use std::io::Cursor;

fn read(bytes: &[u8]) -> GgufInfo {
    read_gguf(&mut Cursor::new(bytes.to_vec()), bytes.len() as i64)
}

const QWEN_TEMPLATE: &str = "{%- if tools %}<|im_start|>system\n# Tools … <tool_call> …{%- endif %}\
{{- '<|im_start|>' + message.role }}{{- '<think>\\n' }}\
{%- if enable_thinking is defined and enable_thinking is false %}";

/// A Qwen3 4B as its GGUF has it (the counts small).
fn qwen() -> Gguf {
    let mut g = Gguf::new();
    g.text("general.architecture", "qwen3");
    g.text("general.type", "model");
    g.text("general.name", "Qwen3 4B");
    g.text("general.size_label", "4B");
    g.text("general.license", "apache-2.0");
    g.u32("general.file_type", 15);
    g.u32("qwen3.context_length", 32768);
    g.u32("qwen3.block_count", 36);
    g.u32("qwen3.embedding_length", 2560);
    g.u32("qwen3.attention.head_count", 32);
    g.u32("qwen3.attention.head_count_kv", 8);
    g.u32("qwen3.attention.key_length", 128);
    g.u32("qwen3.attention.value_length", 128);
    g.strings(
        "tokenizer.ggml.tokens",
        &[
            "!",
            "hello",
            "<|im_start|>",
            "<|im_end|>",
            "<tool_call>",
            "</tool_call>",
            "<think>",
            "</think>",
            "<|endoftext|>",
        ],
    );
    g.i32s("tokenizer.ggml.token_type", &[1, 1, 3, 3, 4, 4, 4, 4, 3]);
    g.text("tokenizer.chat_template", QWEN_TEMPLATE);
    g.tensor("token_embd.weight", &[2560, 151_936], 12, 0);
    g.tensor("blk.0.attn_norm.weight", &[2560], 0, 1024);
    g
}

#[test]
fn a_models_header() {
    let g = qwen();
    let bytes = g.bytes();
    let info = read(&bytes);
    assert!(info.ok, "{}", info.error);
    assert_eq!(info.version, 3);
    assert_eq!(info.architecture, "qwen3");
    assert_eq!(info.r#type, "model");
    assert_eq!(info.name, "Qwen3 4B");
    assert_eq!(info.license, "apache-2.0");
    assert_eq!(info.file_type, 15);
    assert_eq!(info.context_length, 32768);
    assert_eq!(info.block_count, 36);
    assert_eq!(info.embedding_length, 2560);
    assert_eq!(info.head_count, 32);
    assert_eq!(info.kv_heads, 8 * 36);
    assert_eq!(info.key_length, 128);
    assert_eq!(info.vocabulary_size, 9);
    assert_eq!(
        info.tags,
        [
            "<|im_start|>",
            "<|im_end|>",
            "<tool_call>",
            "</tool_call>",
            "<think>",
            "</think>"
        ]
    );
    assert_eq!(info.chat_template, QWEN_TEMPLATE);
    assert_eq!(info.tensor_count, 2);
    assert_eq!(info.parameters, 2560 * 151_936 + 2560);
    assert_eq!(info.file_bytes, bytes.len() as i64);
    assert_eq!(quantization_name(&info), "Q4_K_M");
    assert_eq!(size_name(&info), "4B");
    // The context's cells: 36 layers × 8 heads × (128 + 128) × 2 bytes a token.
    assert_eq!(
        memory_needed(&info, 16384),
        bytes.len() as i64 + 36 * 8 * 256 * 2 * 16384 + 300 * 1024 * 1024
    );
}

#[test]
fn names_are_the_files_own() {
    // A Polish model's name as its maker wrote it; no size label: the parameters counted.
    let mut g = Gguf::new();
    g.text("general.architecture", "llama");
    g.text("general.name", "Bielik — polski model, zażółć gęślą jaźń");
    g.text(
        "tokenizer.chat_template",
        "<|im_start|>{{ message['role'] }}",
    );
    g.tensor("token_embd.weight", &[1000, 1500], 2, 0);
    let info = read(&g.bytes());
    assert!(info.ok, "{}", info.error);
    assert_eq!(info.name, "Bielik — polski model, zażółć gęślą jaźń");
    assert_eq!(info.file_type, -1);
    assert_eq!(quantization_name(&info), "Q4_0"); // (the type most of it is in)
    assert_eq!(size_name(&info), "2M");
    // Head counts given per layer (a hybrid model: 0 where a layer has no attention).
    let mut hybrid = Gguf::new();
    hybrid.text("general.architecture", "lfm3");
    hybrid.u32("lfm3.block_count", 4);
    hybrid.u32("lfm3.embedding_length", 2048);
    hybrid.i32s("lfm3.attention.head_count", &[32, 32, 32, 32]);
    hybrid.i32s("lfm3.attention.head_count_kv", &[0, 8, 0, 8]);
    hybrid.tensor("token_embd.weight", &[2048, 65536], 2, 0);
    let lfm = read(&hybrid.bytes());
    assert!(lfm.ok, "{}", lfm.error);
    assert_eq!(lfm.kv_heads, 16);
    assert_eq!(lfm.head_count, 32);
    assert_eq!(
        memory_needed(&lfm, 1000),
        lfm.file_bytes + 16 * (64 + 64) * 2 * 1000 + 300 * 1024 * 1024
    );
}

#[test]
fn malformed_files_are_refused() {
    let good = qwen();
    let mut rows: Vec<(&str, Vec<u8>, &str)> = Vec::new();
    rows.push(("empty", Vec::new(), "not a GGUF"));
    rows.push(("another file", b"PK\x03\x04 a zip".to_vec(), "not a GGUF"));
    rows.push(("magic only", b"GGUF".to_vec(), "ends early"));
    let mut v1 = good.clone();
    v1.version = 1;
    rows.push(("version 1", v1.bytes(), "first version"));
    let mut v9 = good.clone();
    v9.version = 9;
    rows.push(("version 9", v9.bytes(), "unknown version"));
    let mut big = good.clone();
    big.version = 0x0300_0000;
    rows.push(("big-endian", big.bytes(), "big-endian"));
    rows.push((
        "huge tensor count",
        good.bytes_with(4096, Some(1 << 40), None),
        "claims more",
    ));
    rows.push((
        "huge entry count",
        good.bytes_with(4096, None, Some(1 << 33)),
        "claims more",
    ));
    rows.push((
        "more entries than there are",
        good.bytes_with(0, None, Some(40)),
        "",
    ));

    let mut long_text = Gguf::new();
    let mut value = vec![0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00];
    value.extend_from_slice(b"abc");
    long_text.raw("general.name", 8, &value);
    rows.push(("a text past the end", long_text.bytes_of(16), "runs past"));
    let mut long_list = Gguf::new();
    long_list.raw(
        "tokenizer.ggml.tokens",
        9,
        &[
            0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0x00,
        ],
    );
    rows.push(("a list past the end", long_list.bytes_of(16), "runs past"));
    let mut numbers = Gguf::new();
    numbers.raw(
        "x.scores",
        9,
        &[
            0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0x00,
        ],
    );
    rows.push(("numbers past the end", numbers.bytes_of(16), "runs past"));
    let mut unknown = Gguf::new();
    unknown.raw("general.weird", 13, &[0u8; 8]);
    rows.push(("an unknown type", unknown.bytes(), "unknown type"));
    let mut deep = Gguf::new();
    let mut nested = Vec::new();
    for _ in 0..6 {
        number(&mut nested, 9, 4);
        number(&mut nested, 1, 8);
    }
    nested.extend_from_slice(&[0u8; 64]);
    deep.raw("general.nested", 9, &nested);
    rows.push(("lists nested deep", deep.bytes(), "too deeply"));
    let mut dims = good.clone();
    dims.tensor("blk.1.weird", &[2, 2, 2, 2, 2], 0, 0);
    rows.push(("five dimensions", dims.bytes(), "5 dimensions"));
    let mut zero = good.clone();
    zero.tensor("blk.1.empty", &[0, 16], 0, 0);
    rows.push(("a dimension of 0", zero.bytes(), "impossible size"));
    let mut overflow = good.clone();
    overflow.tensor("blk.1.huge", &[1 << 40, 1 << 40], 0, 0);
    rows.push(("too many elements", overflow.bytes(), "impossible size"));
    let mut beyond = good.clone();
    beyond.tensor("blk.1.far", &[16], 0, 1 << 40);
    rows.push(("a tensor past the end", beyond.bytes(), "past its end"));

    for (name, bytes, error) in rows {
        let info = read(&bytes);
        assert!(!info.ok, "{name}");
        assert!(!info.error.is_empty(), "{name}: a reason");
        assert!(info.error.contains(error), "{name}: {}", info.error);
    }
}

#[test]
fn every_cut_off_header_is_refused() {
    // A download that broke off, a copy cut short: every length short of the header fails with a
    // reason.
    let g = qwen();
    let bytes = g.bytes_of(64);
    let mut n = 0;
    while n < g.header_size() {
        let info = read(&bytes[..n]);
        assert!(!info.ok, "{n} bytes read as a model");
        assert!(!info.error.is_empty());
        n += 7;
    }
}

#[test]
fn long_texts_are_skipped() {
    // A chat template of more than a megabyte (no model has one): not kept, the rest read on.
    let mut g = Gguf::new();
    g.text("general.architecture", "qwen3");
    g.text_bytes(
        "tokenizer.chat_template",
        &vec![b'x'; MAX_TEMPLATE_BYTES as usize + 10],
    );
    g.text("general.name", "Po szablonie");
    g.tensor("token_embd.weight", &[16], 0, 0);
    let info = read(&g.bytes());
    assert!(info.ok, "{}", info.error);
    assert!(info.chat_template.is_empty());
    assert_eq!(info.name, "Po szablonie");
}

#[test]
fn a_file_on_disk() {
    let dir = TempDir::new("gguf-disk");
    let path = dir.join("Mój model ąę.gguf");
    std::fs::write(&path, qwen().bytes()).unwrap();
    let info = read_gguf_file(&path);
    assert!(info.ok, "{}", info.error);
    assert_eq!(
        info.file_bytes,
        std::fs::metadata(&path).unwrap().len() as i64
    );
    let none = read_gguf_file(&dir.join("brak.gguf"));
    assert!(!none.ok);
    assert_eq!(none.error, "there is no such file");
}

#[test]
fn a_file_as_a_model_of_the_users_own() {
    let info = read(&qwen().bytes());
    let path = "/home/ja/Modele/Qwen3-4B-Q4_K_M.gguf";
    let own = own_model_from(path, &info, "").expect("a model");
    assert!(is_own_model_id(&own.id));
    assert_eq!(own.id, own_model_id(path));
    assert_eq!(own.name, "Qwen3 4B");
    assert_eq!(own.format, "chatml+think");
    assert_eq!(own.quantization, "Q4_K_M");
    assert_eq!(own.size_label, "4B");
    assert_eq!(own.context_length, 32768);
    assert_eq!(own.parameters, info.parameters);
    // A name of the user's own goes before the file's.
    assert_eq!(
        own_model_from("/m.gguf", &info, "  Mój   Qwen ")
            .unwrap()
            .name,
        "Mój Qwen"
    );

    let model = local_model_of(&own);
    assert!(model.own);
    assert_eq!(model.file.path, path);
    assert_eq!(model.file.name, "Qwen3-4B-Q4_K_M.gguf");
    assert!(model.thinks);
    assert!(!model.trained);
    assert!(!model.sees());
    assert!(is_small(&model)); // (4 billion parameters)
    assert_eq!(model.trained_context, 32768);
}

#[test]
fn files_that_are_no_model_of_their_own() {
    let mut rows: Vec<(&str, Vec<u8>, &str)> = Vec::new();
    let mut adapter = Gguf::new();
    adapter.text("general.architecture", "lfm3");
    adapter.text("general.type", "adapter");
    adapter.tensor("blk.0.attn_q.weight.lora_a", &[16, 2048], 1, 0);
    rows.push(("an adapter", adapter.bytes(), "LoRA adapter"));
    let mut projector = Gguf::new();
    projector.text("general.architecture", "clip");
    projector.flag("clip.has_vision_encoder", true);
    projector.tensor("v.patch_embd.weight", &[14, 14, 3, 1024], 1, 0);
    rows.push(("a projector", projector.bytes(), "vision projector"));
    let mut embedding = Gguf::new();
    embedding.text("general.architecture", "bert");
    embedding.tensor("token_embd.weight", &[384, 30000], 1, 0);
    rows.push(("an embedding model", embedding.bytes(), "embeds"));
    let mut nameless = Gguf::new();
    nameless.text("general.name", "Bez architektury");
    nameless.tensor("token_embd.weight", &[16], 0, 0);
    rows.push(("no architecture", nameless.bytes(), "which kind"));
    let mut empty = Gguf::new();
    empty.text("general.architecture", "llama");
    empty.text(
        "tokenizer.chat_template",
        "<|start_header_id|><|end_header_id|>",
    );
    rows.push(("no weights", empty.bytes(), "no weights"));
    let mut gemma4 = Gguf::new();
    gemma4.text("general.architecture", "gemma4");
    gemma4.text("tokenizer.chat_template", "{{ '<|turn>' + role }}");
    gemma4.tensor("token_embd.weight", &[16], 0, 0);
    rows.push((
        "a format not written",
        gemma4.bytes(),
        "none Brulion writes",
    ));
    let mut plain = Gguf::new();
    plain.text("general.architecture", "gpt2");
    plain.strings("tokenizer.ggml.tokens", &["a", "b"]);
    plain.tensor("token_embd.weight", &[16], 0, 0);
    rows.push(("no template, no tags", plain.bytes(), "no chat template"));
    rows.push(("no GGUF", b"hello".to_vec(), "not a GGUF"));
    for (name, bytes, error) in rows {
        let why = own_model_from("/m.gguf", &read(&bytes), "").expect_err(name);
        assert!(why.contains(error), "{name}: {why}");
    }
}

#[test]
fn a_vocabulary_tells_the_format() {
    // No template: ChatML's tags in its vocabulary.
    let mut g = Gguf::new();
    g.text("general.architecture", "qwen2");
    g.strings(
        "tokenizer.ggml.tokens",
        &["a", "<|im_start|>", "<|im_end|>"],
    );
    g.tensor("token_embd.weight", &[16], 0, 0);
    let own = own_model_from("/m.gguf", &read(&g.bytes()), "").expect("a model");
    assert_eq!(own.format, "chatml");
}

#[test]
fn a_projector() {
    let mut projector = Gguf::new();
    projector.text("general.architecture", "clip");
    projector.flag("clip.has_vision_encoder", true);
    projector.tensor("v.patch_embd.weight", &[14, 14, 3, 1024], 1, 0);
    assert_eq!(is_projector(&read(&projector.bytes())), Ok(()));
    let mut sound = Gguf::new();
    sound.text("general.architecture", "clip");
    sound.flag("clip.has_vision_encoder", false);
    sound.tensor("a.conv1d.weight", &[16], 1, 0);
    let why = is_projector(&read(&sound.bytes())).unwrap_err();
    assert!(why.contains("no pictures"), "{why}");
    let why = is_projector(&read(&qwen().bytes())).unwrap_err();
    assert!(why.contains("model of its own"), "{why}");
}

#[test]
fn the_list_of_own_models() {
    let a = OwnModel {
        id: own_model_id("/home/ja/Modele/żółw.gguf"),
        name: "Żółw 3B".into(),
        path: "/home/ja/Modele/żółw.gguf".into(),
        format: "llama3".into(),
        bytes: 2_100_000_000,
        parameters: 3_200_000_000,
        context_length: 131_072,
        architecture: "llama".into(),
        quantization: "Q4_K_M".into(),
        size_label: "3B".into(),
        memory: 3_900_000_000,
        ..OwnModel::default()
    };
    let b = OwnModel {
        id: own_model_id("/data/models/own/gemma.gguf"),
        name: "Gemma z obrazkami".into(),
        path: "/data/models/own/gemma.gguf".into(),
        projector: "/data/models/own/mmproj-gemma.gguf".into(),
        projector_bytes: 800_000_000,
        copied: true,
        format: "gemma".into(),
        ..a.clone()
    };
    let list = vec![a, b.clone()];
    assert_eq!(read_own_models(&write_own_models(&list)), list);

    let seeing = local_model_of(&b);
    assert!(seeing.sees());
    assert_eq!(seeing.projector.path, b.projector);
    assert_eq!(seeing.files().len(), 2);

    // What another version (or a hand) left there: kept only when it is one.
    let json = r#"{"version": 1, "models": [
        {"id": "own-0123456789ab", "name": "Dobry", "path": "/m/dobry.gguf", "format": "chatml"},
        {"id": "own-0123456789ab", "name": "Ten sam znowu", "path": "/m/inny.gguf", "format": "chatml"},
        {"id": "lfm3-1.7b", "name": "Nie własny", "path": "/m/x.gguf", "format": "lfm3"},
        {"id": "own-ffffffffffff", "name": "Bez ścieżki", "format": "chatml"},
        {"id": "own-aaaaaaaaaaaa", "name": "Nieznany format", "path": "/m/y.gguf", "format": "gemma4"},
        {"id": "own-bbbbbbbbbbbb", "path": "/m/bez nazwy.gguf", "format": "phi3"},
        "nie obiekt", 42]}"#;
    let read = read_own_models(json.as_bytes());
    assert_eq!(read.len(), 2);
    assert_eq!(read[0].name, "Dobry");
    assert_eq!(read[1].name, "bez nazwy"); // (its file's name)
    assert!(read_own_models(b"nie JSON {").is_empty());
    assert!(read_own_models(b"").is_empty());
}

#[test]
fn ids() {
    assert!(is_own_model_id("own-0123456789ab"));
    assert!(!is_own_model_id("own-0123456789AB"));
    assert!(!is_own_model_id("own-0123"));
    assert!(!is_own_model_id("lfm3-1.7b"));
    assert!(!is_own_model_id(""));
    assert_eq!(own_model_id("/a/b.gguf"), own_model_id("/a/./b.gguf"));
    assert_ne!(own_model_id("/a/b.gguf"), own_model_id("/a/c.gguf"));
}

#[test]
fn the_devices_memory() {
    let rows: [(&str, &[u8], i64); 6] = [
        (
            "a Raspberry Pi",
            b"MemTotal:        3775512 kB\nMemFree:          338000 kB\n",
            3_775_512 * 1024,
        ),
        (
            "later in the file",
            b"MemFree: 1 kB\nMemTotal: 16 MB\n",
            16 * 1024 * 1024,
        ),
        ("none", b"MemFree: 1 kB\n", 0),
        ("not a number", "MemTotal: dużo kB\n".as_bytes(), 0),
        ("an unknown unit", b"MemTotal: 5 GB\n", 0),
        ("empty", b"", 0),
    ];
    for (name, meminfo, bytes) in rows {
        assert_eq!(mem_total_from(meminfo), bytes, "{name}");
    }
}

#[test]
fn the_type_most_of_the_parameters_are_in_wins_the_lowest_on_a_tie() {
    // The C++ walks a hash: of two types with as many elements it takes either. Here the lowest.
    let mut g = Gguf::new();
    g.text("general.architecture", "llama");
    g.tensor("a", &[100], 8, 0);
    g.tensor("b", &[100], 2, 0);
    g.tensor("c", &[50], 0, 0);
    let info = read(&g.bytes());
    assert!(info.ok, "{}", info.error);
    assert_eq!(info.common_tensor_type, 2);
    assert_eq!(quantization_name(&info), "Q4_0");
}
