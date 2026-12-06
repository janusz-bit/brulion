//! `models.h`/`models.cpp`: the embedding models the app downloads for search by meaning.
//!
//! A model is a [`brulion_ai::LocalModel`] of the format "e5" (only `file` set: a GGUF converted
//! by `scripts/semantic/convert_e5_gguf.py`, docs/SEMANTIC.md "The model file"): the app downloads
//! and removes it with `brulion_ai::localfiles::LocalModelFiles`, as it does the language and
//! speech models, in a folder of its own (`<app data>/models/semantic`).

use std::sync::OnceLock;

use brulion_ai::{LocalFile, LocalModel};

use crate::calibration::Vector;
use crate::e5mean::E5_SMALL_QUERY_MEAN;

// Brulion's conversion of intfloat/multilingual-e5-small (MIT) to GGUF, 8-bit (docs/SEMANTIC.md
// "The model file": convert_e5_gguf.py at the revision below, then llama-quantize q8_0, both of
// the llama.cpp release 3rdparty/llama/pin.json pins). The download is checked against its
// SHA-256, so the bytes never change whatever the repository does; REPOSITORY / REVISION say where
// it comes from — one constant to change when it moves.
const REPOSITORY: &str = "https://huggingface.co/janusz-bit/multilingual-e5-small-gguf";
/// The repository's commit that added the file (2026-11-22), not `main`: a later commit cannot
/// change what this version downloads.
const REVISION: &str = "57c0a8f1481a66ca991375e4f87311c9e4bd0cc5";
/// The Hugging Face model it was converted from, at the revision converted.
const SOURCE: &str = "https://huggingface.co/intfloat/multilingual-e5-small";

fn known_models() -> Vec<LocalModel> {
    let file = "multilingual-e5-small-q8_0.gguf";
    vec![LocalModel {
        id: "multilingual-e5-small".into(),
        name: "Multilingual E5 Small".into(),
        label: "E5 Small".into(),
        maker: "Microsoft".into(),
        format: "e5".into(),
        file: LocalFile {
            name: file.into(),
            url: format!("{REPOSITORY}/resolve/{REVISION}/{file}"),
            sha256: "3a98dd889ee152d923991c60df2fad21e39f7441a5ee302a0a050d5137993b60".into(),
            bytes: 132_440_544,
            path: String::new(),
        },
        license: "MIT".into(),
        license_url: "https://opensource.org/license/mit".into(),
        page_url: SOURCE.into(),
        thinks: false,
        ..LocalModel::default()
    }]
}

/// The models the app knows, the default first: multilingual-e5-small (8-bit, 132 MB).
pub fn semantic_models() -> &'static [LocalModel] {
    static MODELS: OnceLock<Vec<LocalModel>> = OnceLock::new();
    MODELS.get_or_init(known_models)
}

/// The model `id` names ("": the default); `None` for an unknown one.
pub fn semantic_model(id: &str) -> Option<&'static LocalModel> {
    let models = semantic_models();
    if id.is_empty() {
        return models.first();
    }
    models.iter().find(|m| m.id == id)
}

/// The mean embedding of short, note-search-style queries of the model `id` (`Calibration`'s
/// `query_mean`; the passage mean and the language direction come from the notebook itself). Empty
/// for a model without one: its queries are searched uncalibrated.
pub fn query_mean_of(id: &str) -> Vector {
    if id == "multilingual-e5-small" {
        return E5_SMALL_QUERY_MEAN.to_vec();
    }
    Vector::new()
}

/// The file name of a notebook's vector index kept on the device ([`crate::VectorIndex::save`]):
/// one per notebook (its `Vault::id()`) and model.
pub fn index_file_name(vault_id: &str, model_id: &str) -> String {
    format!("{vault_id}-{model_id}.vectors")
}
