//! `local.h` / `local.cpp`: a model on the device itself (the provider "local"): which models
//! there are (their files, sizes, licenses). How a request is written for one and how its answer
//! is read is [`crate::localfmt`]; the runner that turns the pieces into tokens is the host's
//! ([`crate::localrunner`]).

use std::sync::OnceLock;

use brulion_markdown::Value as Variant;

use crate::ai::{Settings, VariantMap, default_model};

/// A file of a model, downloaded into the app's models folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LocalFile {
    /// Its name there ("": no such file).
    pub name: String,
    /// Where it comes from: one revision, so the file never changes.
    pub url: String,
    /// Of the whole file, hex — checked after the download.
    pub sha256: String,
    pub bytes: i64,
    /// A file of the user's own ([`LocalModel::own`]): where it is — on a computer where the user
    /// keeps it, on Android the app's copy in the models folder. "": in the models folder by
    /// `name`.
    pub path: String,
}

impl LocalFile {
    fn new(name: &str, url: String, sha256: &str, bytes: i64) -> Self {
        Self {
            name: name.into(),
            url,
            sha256: sha256.into(),
            bytes,
            path: String::new(),
        }
    }
}

/// A model the app can download and run on the device. A file may be another model's too (a model
/// adapted to the app and the same model as its maker gives it): it is downloaded once and stays
/// while either of them is on the device. Two models share a file only as the identical
/// [`LocalFile`] — name, url, checksum and size: a name is a file's place in the models folder,
/// so two different files never have one.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalModel {
    /// The settings' and a reply's name for it: "lfm3-vl-2b".
    pub id: String,
    /// "LFM3-VL 2B"
    pub name: String,
    /// What the settings' chooser shows of it, short enough for all the models side by side on a
    /// narrow phone ("": its name).
    pub label: String,
    /// Who made it ("Liquid AI"); of an adapted model, who trained the adapter ("Brulion") — the
    /// model under it is `base_name` by `base_maker`, whose licence it keeps.
    pub maker: String,
    /// How its prompts are written ([`crate::localfmt::prompt`]): "lfm3", or a format of a model
    /// of the user's own ("chatml", "llama3", "gemma" … — "+think" when it thinks).
    pub format: String,
    /// The model itself (GGUF).
    pub file: LocalFile,
    /// What was learnt on top of it: a LoRA adapter (GGUF) the runner adds to the weights of
    /// `file`, which stays as it is; none: the model as its maker gives it.
    pub adapter: LocalFile,
    /// An adapted model's own: the model `file` is, by name ("LFM3 1.7B"), and who made it.
    pub base_name: String,
    pub base_maker: String,
    /// What lets it see pictures (GGUF); none: it reads text only.
    pub projector: LocalFile,
    /// The license's name (not a free-software one: the user downloads the files).
    pub license: String,
    pub license_url: String,
    /// The maker's page about the model (of an adapted one: about the adapter).
    pub page_url: String,
    /// It may think before it answers, when the request lets it (an effort other than "low");
    /// false: it always answers at once.
    pub thinks: bool,
    /// Trained on the built-in assistant's own work — its tools and instructions as they are.
    pub trained: bool,
    /// A GGUF file of the user's own: `file.path` says where it is, and nothing about it is
    /// checked against a known checksum.
    pub own: bool,
    /// Its parameters (1.7e9; 0: not known) — what tells a small model.
    pub parameters: i64,
    /// The most tokens it was trained to hold at once (0: not known).
    pub trained_context: i32,
    /// The maker's sampling: a low temperature for answers that follow the notes.
    pub temperature: f32,
    pub top_k: i32,
    pub repeat_penalty: f32,
    /// Where the sampling starts: the same request gets the same answer.
    pub seed: u32,
    /// The most tokens of one answer, thoughts included.
    pub answer_tokens: i32,
}

impl Default for LocalModel {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            label: String::new(),
            maker: String::new(),
            format: String::new(),
            file: LocalFile::default(),
            adapter: LocalFile::default(),
            base_name: String::new(),
            base_maker: String::new(),
            projector: LocalFile::default(),
            license: String::new(),
            license_url: String::new(),
            page_url: String::new(),
            thinks: true,
            trained: false,
            own: false,
            parameters: 0,
            trained_context: 0,
            temperature: 0.1,
            top_k: 50,
            repeat_penalty: 1.1,
            seed: 0xB201_1017,
            answer_tokens: 2048,
        }
    }
}

impl LocalModel {
    pub fn adapted(&self) -> bool {
        !self.adapter.name.is_empty()
    }

    pub fn sees(&self) -> bool {
        !self.projector.name.is_empty()
    }

    /// Its files, the model first.
    pub fn files(&self) -> Vec<LocalFile> {
        let mut list = vec![self.file.clone()];
        if self.adapted() {
            list.push(self.adapter.clone());
        }
        if self.sees() {
            list.push(self.projector.clone());
        }
        list
    }

    pub fn bytes(&self) -> i64 {
        self.file.bytes + self.adapter.bytes + self.projector.bytes
    }
}

/// A model of at most this many parameters is a small one (`brulion.aiModel()`'s `small`: the
/// assistant gives it fewer tools and shorter instructions). Without a count, a file of at most
/// [`SMALL_BYTES`].
pub const SMALL_PARAMETERS: i64 = 4_500_000_000;
pub const SMALL_BYTES: i64 = 3 * 1024 * 1024 * 1024;

// Liquid AI's models on Hugging Face, each pinned to one revision of its repository (the files
// behind a revision never change) with the SHA-256 the download is checked against.
fn liquid_file(repository: &str, revision: &str, file: &str) -> String {
    format!("https://huggingface.co/LiquidAI/{repository}/resolve/{revision}/{file}")
}

fn known_models() -> Vec<LocalModel> {
    let license = "LFM Open License v1.0";

    // Sees pictures: the language model (4-bit, trained for that precision) and its projector —
    // the weakest of them at working through a notebook.
    let vision_revision = "1add221a5ea6c047fcf1eaaf2d247939d7cf8849";
    let vision = LocalModel {
        id: "lfm3-vl-2b".into(),
        name: "LFM3-VL 2B".into(),
        maker: "Liquid AI".into(),
        format: "lfm3".into(),
        file: LocalFile::new(
            "LFM3-VL-2B-QAD-Q4_0.gguf",
            liquid_file(
                "LFM3-VL-2B-GGUF",
                vision_revision,
                "LFM3-VL-2B-QAD-Q4_0.gguf",
            ),
            "621c455376cb96a20891697deb9975c6fb47dd5ea98ed3ad1f3b7e8f24f0b1e6",
            1_049_615_648,
        ),
        projector: LocalFile::new(
            "mmproj-LFM3-VL-2B-Q8_0.gguf",
            liquid_file(
                "LFM3-VL-2B-GGUF",
                vision_revision,
                "mmproj-LFM3-VL-2B-Q8_0.gguf",
            ),
            "c5c5b58d544a18da919172d2d0368090ea1a4a351b6feb7f8a326a264a5918ab",
            203_031_872,
        ),
        license: license.into(),
        license_url: format!(
            "https://huggingface.co/LiquidAI/LFM3-VL-2B-GGUF/blob/{vision_revision}/LICENSE"
        ),
        page_url: "https://huggingface.co/LiquidAI/LFM3-VL-2B".into(),
        parameters: 2_000_000_000,
        ..LocalModel::default()
    };

    // Text only: better than the vision model at working through a notebook with tools.
    let text_revision = "cd0c74c575b5c416f3011b5b4c298077f26ca8c2";
    let text = LocalModel {
        id: "lfm3-1.7b".into(),
        name: "LFM3 1.7B".into(),
        maker: "Liquid AI".into(),
        format: "lfm3".into(),
        file: LocalFile::new(
            "LFM3-1.7B-QAD-Q4_0.gguf",
            liquid_file("LFM3-1.7B-GGUF", text_revision, "LFM3-1.7B-QAD-Q4_0.gguf"),
            "43a7d09a0e9cba91b63eb7052488b9564569bddfd65754d2e426465e572a7452",
            1_049_615_680,
        ),
        license: license.into(),
        license_url: format!(
            "https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF/blob/{text_revision}/LICENSE"
        ),
        page_url: "https://huggingface.co/LiquidAI/LFM3-1.7B".into(),
        parameters: 1_700_000_000,
        ..LocalModel::default()
    };

    // The text model trained further for the built-in assistant, without thinking (SFT, then
    // GRPO: docs/FINETUNE.md): a LoRA adapter over the text model's very file — downloaded once
    // for both. The best of them with the assistant, so the default (first). Liquid AI's model
    // under its licence still (a Derivative Work), not made by them. Brulion's own repository on
    // Hugging Face, pinned the same way: one revision for the adapter and the LICENSE beside it.
    let assistant_repository = "https://huggingface.co/janusz-bit/brulion-assistant-1.7b";
    let assistant_revision = "4764e842038721cc7cc52cda67e9feff6474baa6";
    let adapter = "brulion-assistant-1.7b-lora.gguf";
    let assistant = LocalModel {
        id: "brulion-assistant-1.7b".into(),
        name: "Brulion Assistant 1.7B".into(),
        label: "Brulion".into(), // (the three names side by side would not fit a phone of 360 px)
        maker: "Brulion".into(),
        base_name: text.name.clone(),
        base_maker: text.maker.clone(),
        format: text.format.clone(),
        file: text.file.clone(),
        adapter: LocalFile::new(
            adapter,
            format!("{assistant_repository}/resolve/{assistant_revision}/{adapter}"),
            "abd6fff7106c375c6f1d28927f3e77c96be36f09211a58585d755e7d5777b452",
            96_654_336,
        ),
        license: license.into(),
        license_url: format!("{assistant_repository}/blob/{assistant_revision}/LICENSE"),
        page_url: assistant_repository.into(),
        thinks: false, // (trained to answer at once)
        trained: true, // (on the assistant's tools and instructions: docs/FINETUNE.md)
        parameters: text.parameters,
        ..LocalModel::default()
    };

    vec![assistant, text, vision]
}

/// The models the app knows, the default first.
pub fn local_models() -> &'static [LocalModel] {
    static MODELS: OnceLock<Vec<LocalModel>> = OnceLock::new();
    MODELS.get_or_init(known_models)
}

/// The model `id` names ("": the default); `None` for an unknown one.
pub fn local_model(id: &str) -> Option<&'static LocalModel> {
    let models = local_models();
    if id.is_empty() {
        return models.first();
    }
    models.iter().find(|m| m.id == id)
}

/// Is `model` a small one?
pub fn is_small(model: &LocalModel) -> bool {
    if model.parameters > 0 {
        return model.parameters <= SMALL_PARAMETERS;
    }
    model.file.bytes > 0 && model.file.bytes <= SMALL_BYTES
}

/// What `brulion.aiModel()` tells a script of the model that answers its requests on this
/// device: `{provider, model, name, onDevice, small, trained, sees?, contextTokens?}` — `model`
/// the settings' (or the provider's default), `local` the model on the device it names (`None`:
/// none, or another provider). Nothing secret: no key, no address.
pub fn model_info(
    settings: &Settings,
    local: Option<&LocalModel>,
    context_tokens: i32,
) -> VariantMap {
    let provider = if settings.provider.is_empty() {
        "anthropic"
    } else {
        &settings.provider
    };
    let mut info = VariantMap::new();
    info.insert("provider".into(), Variant::String(provider.into()));
    info.insert("onDevice".into(), Variant::Bool(provider == "local"));
    if provider == "local" {
        if let Some(local) = local {
            info.insert("model".into(), Variant::String(local.id.clone()));
            info.insert("name".into(), Variant::String(local.name.clone()));
            info.insert("small".into(), Variant::Bool(is_small(local)));
            info.insert("trained".into(), Variant::Bool(local.trained));
            info.insert("sees".into(), Variant::Bool(local.sees()));
            info.insert("own".into(), Variant::Bool(local.own));
        } else {
            info.insert("model".into(), Variant::String(settings.model.clone()));
            info.insert("small".into(), Variant::Bool(true)); // (a model on a device: never a large one)
            info.insert("trained".into(), Variant::Bool(false));
        }
        if context_tokens > 0 {
            info.insert(
                "contextTokens".into(),
                Variant::Int(i64::from(context_tokens)),
            );
        }
        return info;
    }
    let model = if settings.model.is_empty() {
        default_model(provider)
    } else {
        settings.model.clone()
    };
    info.insert("model".into(), Variant::String(model.clone()));
    info.insert("name".into(), Variant::String(model));
    info.insert("small".into(), Variant::Bool(false));
    info.insert("trained".into(), Variant::Bool(false));
    info
}
