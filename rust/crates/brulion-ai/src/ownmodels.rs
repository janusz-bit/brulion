//! `ownmodels.h` / `ownmodels.cpp`: models of the user's own on the device (Settings → AI → Add a
//! model file…): a GGUF file the user picked — on a computer used where it is, on Android copied
//! into the app's models folder — and optionally its vision projector (`mmproj-*.gguf`). What the
//! app keeps of one (the list in the models folder, `own-models.json`: the device's, never the
//! notebook's) and what makes a file one: its header read ([`crate::gguf`]), its chat format told
//! from it ([`crate::localfmt::detect_format`]), a file that is no model refused with the reason.

use brulion_qt::{clean_path, left, simplified};
use brulion_qtjson::{JsonFormat, Object, Value as Json, parse, qt_double, to_json};
use brulion_util::strings::utf16_len;
use sha1::{Digest, Sha1};

use crate::gguf::{GgufInfo, quantization_name, size_name};
use crate::local::{LocalFile, LocalModel};
use crate::localfmt::{detect_format, knows_format};

const PREFIX: &str = "own-";

/// The file the app keeps them in, in the models folder.
pub const OWN_MODELS_FILE: &str = "own-models.json";

/// A model of the user's own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnModel {
    /// "own-" and 12 hex digits of its file's path ([`own_model_id`]).
    pub id: String,
    /// What the settings call it: the user's, else its GGUF's general.name.
    pub name: String,
    /// The model's GGUF.
    pub path: String,
    /// Its vision projector's GGUF ("": it reads text only).
    pub projector: String,
    /// The app's own copy (Android: in the models folder, copied from the picked document): its
    /// files go when it is removed. A file used where it is never does.
    pub copied: bool,
    /// [`detect_format`]'s.
    pub format: String,
    /// The model's file.
    pub bytes: i64,
    pub projector_bytes: i64,
    pub parameters: i64,
    /// What it was trained to hold at once (0: not said).
    pub context_length: i32,
    pub architecture: String,
    /// "Q4_K_M"
    pub quantization: String,
    /// "4B"
    pub size_label: String,
    /// The memory it takes holding the app's context ([`crate::gguf::memory_needed`]; 0: not
    /// known).
    pub memory: i64,
}

/// Architectures of models that embed text or speech, not chat: no answers from them.
fn embedding_only(info: &GgufInfo) -> bool {
    const ARCHS: [&str; 11] = [
        "bert",
        "nomic-bert",
        "nomic-bert-moe",
        "jina-bert-v2",
        "jina-bert-v3",
        "t5encoder",
        "modern-bert",
        "neo-bert",
        "eurobert",
        "whisper",
        "wavtokenizer-dec",
    ];
    ARCHS.contains(&info.architecture.to_lowercase().as_str()) || info.r#type == "embedding"
}

/// `QDir::cleanPath(QFileInfo(path).absoluteFilePath())`.
fn absolute_clean(path: &str) -> String {
    let rooted = path.starts_with('/') || path.starts_with('\\') || {
        let b = path.as_bytes();
        b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
    };
    if rooted || path.is_empty() {
        return clean_path(path);
    }
    let cwd = std::env::current_dir()
        .map(|d| d.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    clean_path(&format!("{cwd}/{path}"))
}

/// `QFileInfo::fileName()`.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `QFileInfo::completeBaseName()`: the file's name without its last suffix.
fn complete_base_name(path: &str) -> &str {
    let name = file_name(path);
    name.rfind('.').map_or(name, |dot| &name[..dot])
}

/// The id of a model of the user's own at `path`: "own-" and the first 12 hex digits of its
/// path's SHA-1 — the same file is the same model.
pub fn own_model_id(path: &str) -> String {
    let hash = Sha1::digest(absolute_clean(path).as_bytes());
    let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    format!("{PREFIX}{}", &hex[..12])
}

pub fn is_own_model_id(id: &str) -> bool {
    if !id.starts_with(PREFIX) || utf16_len(id) != PREFIX.len() + 12 {
        return false;
    }
    id[PREFIX.len()..]
        .chars()
        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// Is `info` a vision projector (mmproj: architecture "clip" with a vision encoder)? `Err`: why
/// not.
pub fn is_projector(info: &GgufInfo) -> Result<(), String> {
    if !info.ok {
        return Err(info.error.clone());
    }
    if info.architecture != "clip" && info.r#type != "mmproj" {
        return Err(
            "not a vision projector (an mmproj-….gguf file): it is a model of its own".into(),
        );
    }
    if !info.vision_encoder {
        return Err(
            "a projector without a vision encoder (one for sound?): it sees no pictures".into(),
        );
    }
    Ok(())
}

/// The file at `path` (its header `info`) as a model of the user's own: its format, name, size …;
/// `Err` with the reason when it is no model the app can run — no GGUF, a LoRA adapter, a vision
/// projector, an embedding model, a chat format the app does not write. `name` "" is its
/// general.name (else its basename, else the file's name).
pub fn own_model_from(path: &str, info: &GgufInfo, name: &str) -> Result<OwnModel, String> {
    if !info.ok {
        return Err(info.error.clone());
    }
    if info.r#type == "adapter" {
        return Err("a LoRA adapter, not a model: it needs the model it was trained on".into());
    }
    if info.architecture == "clip" || info.r#type == "mmproj" {
        return Err(
            "a vision projector, not a model: add it with its model, under Pictures".into(),
        );
    }
    if info.architecture.is_empty() {
        return Err(
            "the file does not say which kind of model it is (general.architecture)".into(),
        );
    }
    if embedding_only(info) {
        return Err(format!(
            "a model that embeds text or sound ({}), not one that writes answers",
            info.architecture
        ));
    }
    if info.tensor_count == 0 {
        return Err("the file holds no weights".into());
    }
    let format = detect_format(&info.chat_template, &info.architecture, &info.tags);
    if format.is_empty() {
        return Err(if info.chat_template.is_empty() {
            "the file has no chat template, and its vocabulary is of no chat format Brulion writes"
        } else {
            "its chat format is none Brulion writes yet (ChatML, Llama 3, Gemma, Phi-3 and 4, Mistral, DeepSeek, LFM3)"
        }
        .into());
    }
    let mut named = simplified(name);
    if named.is_empty() {
        named = simplified(&info.name);
    }
    if named.is_empty() {
        named = simplified(&info.basename);
    }
    if named.is_empty() {
        named = complete_base_name(path).to_string();
    }
    Ok(OwnModel {
        id: own_model_id(path),
        path: absolute_clean(path),
        format,
        bytes: info.file_bytes,
        parameters: info.parameters,
        context_length: info.context_length.min(1 << 30) as i32,
        architecture: info.architecture.clone(),
        quantization: quantization_name(info),
        size_label: size_name(info),
        name: left(&named, 80).to_string(),
        ..OwnModel::default()
    })
}

fn local_file_url(path: &str) -> String {
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

/// As the models the app knows ([`LocalModel::own`], its file's path).
pub fn local_model_of(own: &OwnModel) -> LocalModel {
    let mut model = LocalModel {
        id: own.id.clone(),
        name: own.name.clone(),
        format: own.format.clone(),
        own: true,
        file: LocalFile {
            name: file_name(&own.path).into(),
            url: local_file_url(&own.path),
            sha256: String::new(),
            bytes: own.bytes,
            path: own.path.clone(),
        },
        ..LocalModel::default()
    };
    if !own.projector.is_empty() {
        model.projector = LocalFile {
            name: file_name(&own.projector).into(),
            url: local_file_url(&own.projector),
            sha256: String::new(),
            bytes: own.projector_bytes,
            path: own.projector.clone(),
        };
    }
    model.thinks = own.format.ends_with("+think");
    model.parameters = own.parameters;
    model.trained_context = own.context_length;
    model
}

/// The list as kept (JSON); entries without an id, a path or a format the app writes are left
/// out.
pub fn read_own_models(json: &[u8]) -> Vec<OwnModel> {
    let mut list: Vec<OwnModel> = Vec::new();
    let doc = parse(json).unwrap_or(Json::Undefined);
    for value in doc.get("models").to_array() {
        let o = &value;
        let mut m = OwnModel {
            id: o.get("id").to_qstring(),
            name: left(&simplified(&o.get("name").to_qstring()), 80).to_string(),
            path: o.get("path").to_qstring(),
            projector: o.get("projector").to_qstring(),
            copied: o.get("copied").to_bool(),
            format: o.get("format").to_qstring(),
            bytes: o.get("bytes").to_double() as i64,
            projector_bytes: o.get("projectorBytes").to_double() as i64,
            parameters: o.get("parameters").to_double() as i64,
            context_length: o.get("contextLength").to_int(),
            architecture: o.get("architecture").to_qstring(),
            quantization: o.get("quantization").to_qstring(),
            size_label: o.get("sizeLabel").to_qstring(),
            memory: o.get("memory").to_double() as i64,
        };
        if !is_own_model_id(&m.id) || m.path.is_empty() || !knows_format(&m.format) {
            continue;
        }
        if list.iter().any(|other| other.id == m.id) {
            continue;
        }
        if m.name.is_empty() {
            m.name = complete_base_name(&m.path).to_string();
        }
        list.push(m);
    }
    list
}

/// The list as kept (JSON).
pub fn write_own_models(models: &[OwnModel]) -> Vec<u8> {
    let list: Vec<Json> = models
        .iter()
        .map(|m| {
            let mut o = Object::new();
            o.insert("id", m.id.as_str());
            o.insert("name", m.name.as_str());
            o.insert("path", m.path.as_str());
            o.insert("format", m.format.as_str());
            o.insert("bytes", qt_double(m.bytes as f64));
            o.insert("parameters", qt_double(m.parameters as f64));
            o.insert("contextLength", m.context_length);
            o.insert("architecture", m.architecture.as_str());
            o.insert("quantization", m.quantization.as_str());
            o.insert("sizeLabel", m.size_label.as_str());
            o.insert("memory", qt_double(m.memory as f64));
            if !m.projector.is_empty() {
                o.insert("projector", m.projector.as_str());
                o.insert("projectorBytes", qt_double(m.projector_bytes as f64));
            }
            if m.copied {
                o.insert("copied", true);
            }
            Json::Object(o)
        })
        .collect();
    let mut doc = Object::new();
    doc.insert("version", 1);
    doc.insert("models", Json::Array(list));
    to_json(&Json::Object(doc), JsonFormat::Indented).into_bytes()
}
