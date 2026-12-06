//! `gguf.h` / `gguf.cpp`: what a GGUF file says of itself (a model of the user's own): its
//! architecture, name, size, quantization, context length, chat template and the tags of its
//! vocabulary — read from its header with bounds checks, nothing trusted. A file may come from
//! anywhere: a length or a count larger than what is left of the file ends the reading with an
//! error, never a large allocation; a text longer than the limits below is skipped (its letters
//! not kept). Only the header is read — the weights after it never.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use brulion_qt::{ascii_space, bytes_to_i64, from_utf8, number_f};

/// What a GGUF file says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GgufInfo {
    pub ok: bool,
    /// Why it is no GGUF this app can read ("not a GGUF file", "the file ends early" …).
    pub error: String,
    pub version: u32,
    /// general.architecture: "llama", "qwen3", "clip" (a projector) …
    pub architecture: String,
    /// general.type: "model", "adapter", "mmproj" ("": not said)
    pub r#type: String,
    /// general.name ("": not said)
    pub name: String,
    /// general.basename
    pub basename: String,
    /// general.size_label: "4B", "8x7B"
    pub size_label: String,
    /// general.license
    pub license: String,
    /// tokenizer.chat_template ("": none, or longer than [`MAX_TEMPLATE_BYTES`])
    pub chat_template: String,
    /// general.file_type (llama.cpp's llama_ftype; -1: not said)
    pub file_type: i32,
    /// `<architecture>.context_length`
    pub context_length: i64,
    /// `<architecture>.block_count`
    pub block_count: i32,
    /// `<architecture>.embedding_length`
    pub embedding_length: i32,
    /// `<architecture>.attention.head_count` (per layer: the largest)
    pub head_count: i32,
    /// `<architecture>.attention.head_count_kv` summed over the layers (one number: times the
    /// layers; a list per layer, as hybrid models give it: 0 for a layer without attention).
    pub kv_heads: i64,
    /// `<architecture>.attention.key_length` (0: embedding / heads)
    pub key_length: i32,
    /// `<architecture>.attention.value_length`
    pub value_length: i32,
    /// tokenizer.ggml.tokens
    pub vocabulary_size: i64,
    /// The control tags of chat formats its vocabulary has ([`known_tags`]).
    pub tags: Vec<String>,
    /// clip.has_vision_encoder: a projector that sees pictures
    pub vision_encoder: bool,
    pub tensor_count: i64,
    /// The tensors' elements together.
    pub parameters: i64,
    /// The ggml type most of the parameters are in (when file_type is not said).
    pub common_tensor_type: i32,
    pub file_bytes: i64,
}

impl Default for GgufInfo {
    fn default() -> Self {
        Self {
            ok: false,
            error: String::new(),
            version: 0,
            architecture: String::new(),
            r#type: String::new(),
            name: String::new(),
            basename: String::new(),
            size_label: String::new(),
            license: String::new(),
            chat_template: String::new(),
            file_type: -1,
            context_length: 0,
            block_count: 0,
            embedding_length: 0,
            head_count: 0,
            kv_heads: 0,
            key_length: 0,
            value_length: 0,
            vocabulary_size: 0,
            tags: Vec::new(),
            vision_encoder: false,
            tensor_count: 0,
            parameters: 0,
            common_tensor_type: -1,
            file_bytes: 0,
        }
    }
}

/// At most this much of a chat template is kept (some are tens of kilobytes).
pub const MAX_TEMPLATE_BYTES: i64 = 1024 * 1024;
/// A file whose header claims more than these is refused.
pub const MAX_METADATA_ENTRIES: i64 = 1 << 16;
pub const MAX_TENSORS: i64 = 1 << 20;

// GGUF's value types.
const U8: u32 = 0;
const I8: u32 = 1;
const U16: u32 = 2;
const I16: u32 = 3;
const U32: u32 = 4;
const I32: u32 = 5;
const F32: u32 = 6;
const BOOL: u32 = 7;
const STRING: u32 = 8;
const ARRAY: u32 = 9;
const U64: u32 = 10;
const I64: u32 = 11;
const F64: u32 = 12;

/// The bytes of a scalar of `ty` (0: not a scalar).
fn scalar_bytes(ty: u32) -> i64 {
    match ty {
        U8 | I8 | BOOL => 1,
        U16 | I16 => 2,
        U32 | I32 | F32 => 4,
        U64 | I64 | F64 => 8,
        _ => 0,
    }
}

/// A key's text is at most this long (llama.cpp's are some tens of bytes).
const MAX_KEY_BYTES: i64 = 64 * 1024;
/// A text value kept (a longer one is skipped): a model's name, its licence …
const MAX_TEXT_BYTES: i64 = 64 * 1024;
/// A list of numbers kept per layer (head counts): at most so many layers.
const MAX_LAYERS: u64 = 4096;
/// GGML's most dimensions of a tensor.
const MAX_DIMS: u32 = 4;
/// A vocabulary's token longer than this is no tag of a chat format.
const MAX_TAG_BYTES: i64 = 64;
/// Lists in lists: deeper than this is not a model's header.
const MAX_DEPTH: i32 = 3;

const ENDS_EARLY: &str = "the file ends early: it is cut off or no model";

struct Reader<'a, R: Read + Seek> {
    device: &'a mut R,
    size: i64,
    pos: i64,
    error: String,
}

impl<R: Read + Seek> Reader<'_, R> {
    fn left(&self) -> i64 {
        self.size - self.pos
    }

    /// Records the first reason; always `None`.
    fn fail<T>(&mut self, why: &str) -> Option<T> {
        if self.error.is_empty() {
            self.error = why.into();
        }
        None
    }

    fn read_into(&mut self, out: &mut [u8]) -> Option<()> {
        let n = out.len() as i64;
        if n > self.left() {
            return self.fail(ENDS_EARLY);
        }
        if n > 0 && self.device.read_exact(out).is_err() {
            return self.fail("the file cannot be read");
        }
        self.pos += n;
        Some(())
    }

    fn skip(&mut self, n: i64) -> Option<()> {
        if n < 0 || n > self.left() {
            return self.fail(ENDS_EARLY);
        }
        if n > 0 && self.device.seek(SeekFrom::Current(n)).is_err() {
            return self.fail("the file cannot be read");
        }
        self.pos += n;
        Some(())
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut bytes = [0u8; N];
        self.read_into(&mut bytes)?;
        Some(bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.bytes::<4>().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.bytes::<8>().map(u64::from_le_bytes)
    }

    /// A string's length, checked against what is left of the file.
    fn length(&mut self) -> Option<u64> {
        let n = self.u64()?;
        if n > self.left() as u64 {
            return self.fail("a text in the file's header runs past its end");
        }
        Some(n)
    }

    /// A string: its bytes when at most `max`, else skipped (`None` inside: not kept).
    fn string(&mut self, max: i64) -> Option<Option<Vec<u8>>> {
        let n = self.length()? as i64;
        if n > max {
            self.skip(n)?;
            return Some(None);
        }
        let mut bytes = vec![0u8; n as usize];
        self.read_into(&mut bytes)?;
        Some(Some(bytes))
    }

    /// A scalar as a whole number (floats as theirs, rounded down; a truth value as 0 / 1).
    fn scalar(&mut self, ty: u32) -> Option<i64> {
        Some(match ty {
            U8 => i64::from(self.bytes::<1>()?[0]),
            I8 => i64::from(self.bytes::<1>()?[0] as i8),
            BOOL => i64::from(self.bytes::<1>()?[0] != 0),
            U16 => i64::from(u16::from_le_bytes(self.bytes::<2>()?)),
            I16 => i64::from(i16::from_le_bytes(self.bytes::<2>()?)),
            U32 => i64::from(self.u32()?),
            I32 => i64::from(self.u32()? as i32),
            U64 => {
                let v = self.u64()?;
                i64::try_from(v).unwrap_or(i64::MAX)
            }
            I64 => self.u64()? as i64,
            F32 => {
                let f = f32::from_bits(self.u32()?);
                if f.is_finite() && f.abs() < 9.0e18 {
                    f as i64
                } else {
                    0
                }
            }
            F64 => {
                let d = f64::from_bits(self.u64()?);
                if d.is_finite() && d.abs() < 9.0e18 {
                    d as i64
                } else {
                    0
                }
            }
            _ => {
                return self.fail(&format!(
                    "the file's header has a value of an unknown type ({ty})"
                ));
            }
        })
    }

    /// Skips a value of `ty` (lists in lists to [`MAX_DEPTH`]).
    fn skip_value(&mut self, ty: u32, depth: i32) -> Option<()> {
        let bytes = scalar_bytes(ty);
        if bytes > 0 {
            return self.skip(bytes);
        }
        if ty == STRING {
            let n = self.length()?;
            return self.skip(n as i64);
        }
        if ty != ARRAY {
            return self.fail(&format!(
                "the file's header has a value of an unknown type ({ty})"
            ));
        }
        if depth >= MAX_DEPTH {
            return self.fail("the file's header nests lists too deeply");
        }
        let element = self.u32()?;
        let count = self.u64()?;
        let bytes = scalar_bytes(element);
        if bytes > 0 {
            if count > (self.left() / bytes) as u64 {
                return self.fail("a list in the file's header runs past its end");
            }
            return self.skip(count as i64 * bytes);
        }
        // (Each element takes at least 8 bytes: a string's length, a list's type and count.)
        if count > (self.left() / 8) as u64 {
            return self.fail("a list in the file's header runs past its end");
        }
        for _ in 0..count {
            self.skip_value(element, depth + 1)?;
        }
        Some(())
    }
}

/// The ggml type names (ggml.h), by number.
fn ggml_type_name(ty: i32) -> &'static str {
    match ty {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        6 => "Q5_0",
        7 => "Q5_1",
        8 => "Q8_0",
        9 => "Q8_1",
        10 => "Q2_K",
        11 => "Q3_K",
        12 => "Q4_K",
        13 => "Q5_K",
        14 => "Q6_K",
        15 => "Q8_K",
        16 => "IQ2_XXS",
        17 => "IQ2_XS",
        18 => "IQ3_XXS",
        19 => "IQ1_S",
        20 => "IQ4_NL",
        21 => "IQ3_S",
        22 => "IQ2_S",
        23 => "IQ4_XS",
        29 => "IQ1_M",
        30 => "BF16",
        34 => "TQ1_0",
        35 => "TQ2_0",
        39 => "MXFP4",
        40 => "NVFP4",
        41 => "Q1_0",
        42 => "Q2_0",
        43 => "F8_E4M3",
        _ => "",
    }
}

/// llama.cpp's file types (llama.h, llama_ftype), by number.
fn file_type_name(ty: i32) -> &'static str {
    match ty {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "Q2_K_S",
        22 => "IQ3_XS",
        23 => "IQ3_XXS",
        24 => "IQ1_S",
        25 => "IQ4_NL",
        26 => "IQ3_S",
        27 => "IQ3_M",
        28 => "IQ2_S",
        29 => "IQ2_M",
        30 => "IQ4_XS",
        31 => "IQ1_M",
        32 => "BF16",
        36 => "TQ1_0",
        37 => "TQ2_0",
        38 => "MXFP4_MOE",
        39 => "NVFP4",
        40 => "Q1_0",
        41 => "Q2_0",
        42 => "F8_E4M3",
        _ => "",
    }
}

/// The metadata keys whose numbers are kept: "<architecture>.<suffix>".
const ARCHITECTURE_KEYS: [&str; 7] = [
    "context_length",
    "block_count",
    "embedding_length",
    "attention.head_count",
    "attention.head_count_kv",
    "attention.key_length",
    "attention.value_length",
];

/// The key's suffix after its architecture's name ("qwen3.context_length" → "context_length"),
/// when it is one of [`ARCHITECTURE_KEYS`].
fn is_architecture_key(key: &str) -> bool {
    match key.find('.') {
        Some(dot) if dot > 0 => ARCHITECTURE_KEYS.contains(&&key[dot + 1..]),
        _ => false,
    }
}

/// The tags of chat formats looked for in a vocabulary ([`GgufInfo::tags`]).
pub fn known_tags() -> &'static [&'static str] {
    &[
        "<|im_start|>",
        "<|im_end|>",
        "<|im_sep|>",
        "<|start_header_id|>",
        "<|end_header_id|>",
        "<|eot_id|>",
        "<start_of_turn>",
        "<end_of_turn>",
        "<|system|>",
        "<|user|>",
        "<|assistant|>",
        "<|end|>",
        "[INST]",
        "[/INST]",
        "[SYSTEM_PROMPT]",
        "[/SYSTEM_PROMPT]",
        "<｜User｜>",
        "<｜Assistant｜>",
        "<｜end▁of▁sentence｜>",
        "<tool_call>",
        "</tool_call>",
        "<tool_response>",
        "</tool_response>",
        "<think>",
        "</think>",
        "<|startoftext|>",
        "<function=",
        "<parameter=",
    ]
}

/// Reads the header from `device` (at its start) of a file of `file_bytes` bytes (0: the device's
/// size).
pub fn read_gguf<R: Read + Seek>(device: &mut R, file_bytes: i64) -> GgufInfo {
    let file_bytes = if file_bytes > 0 {
        file_bytes
    } else {
        let size = device.seek(SeekFrom::End(0)).unwrap_or(0) as i64;
        let _ = device.seek(SeekFrom::Start(0));
        size
    };
    let mut info = GgufInfo {
        file_bytes,
        ..GgufInfo::default()
    };
    let mut input = Reader {
        device,
        size: info.file_bytes,
        pos: 0,
        error: String::new(),
    };
    match read_header(&mut input, &mut info) {
        Ok(()) => info.ok = true,
        Err(why) => {
            info.ok = false;
            info.error = if why.is_empty() {
                input.error.clone()
            } else {
                why
            };
        }
    }
    info
}

/// `Err("")`: the reader's own reason.
fn read_header<R: Read + Seek>(input: &mut Reader<R>, info: &mut GgufInfo) -> Result<(), String> {
    let silent = || String::new();
    let not_gguf = || "not a GGUF file (a model for llama.cpp ends in .gguf)".to_string();
    let magic = input.bytes::<4>().ok_or_else(not_gguf)?;
    if &magic != b"GGUF" {
        return Err(not_gguf());
    }
    let version = input.u32().ok_or_else(silent)?;
    if version == 0x0200_0000 || version == 0x0300_0000 {
        return Err(
            "a GGUF file of the other byte order (big-endian): not one this device reads".into(),
        );
    }
    if !(2..=3).contains(&version) {
        return Err(if version == 1 {
            "a GGUF file of the first version, which llama.cpp reads no longer".into()
        } else {
            format!("a GGUF file of an unknown version ({version})")
        });
    }
    info.version = version;
    let tensors = input.u64().ok_or_else(silent)?;
    let entries = input.u64().ok_or_else(silent)?;
    if tensors > MAX_TENSORS as u64 || entries > MAX_METADATA_ENTRIES as u64 {
        return Err(format!(
            "the file's header claims more than a model has ({tensors} tensors, {entries} entries)"
        ));
    }
    info.tensor_count = tensors as i64;

    let mut numbers: HashMap<String, i64> = HashMap::new(); // "<architecture>.<suffix>" → its value
    let mut per_layer: HashMap<String, Vec<i64>> = HashMap::new(); // the same, given per layer
    let mut tags: HashSet<String> = HashSet::new();
    let wanted = known_tags();
    for _ in 0..entries {
        let key_bytes = input.string(MAX_KEY_BYTES).ok_or_else(silent)?;
        let Some(key_bytes) = key_bytes else {
            return Err("the file's header has a key longer than any model's".into());
        };
        let key = from_utf8(&key_bytes);
        let ty = input.u32().ok_or_else(silent)?;
        let architecture_key = is_architecture_key(&key);
        if ty == STRING {
            let chat = key == "tokenizer.chat_template";
            let value = input
                .string(if chat {
                    MAX_TEMPLATE_BYTES
                } else {
                    MAX_TEXT_BYTES
                })
                .ok_or_else(silent)?
                .unwrap_or_default();
            let text = from_utf8(&value);
            match key.as_str() {
                "general.architecture" => info.architecture = text,
                "general.type" => info.r#type = text,
                "general.name" => info.name = text,
                "general.basename" => info.basename = text,
                "general.size_label" => info.size_label = text,
                "general.license" => info.license = text,
                _ if chat => info.chat_template = text,
                _ => {}
            }
        } else if scalar_bytes(ty) > 0 {
            let value = input.scalar(ty).ok_or_else(silent)?;
            if key == "general.file_type" {
                info.file_type = if (0..1024).contains(&value) {
                    value as i32
                } else {
                    -1
                };
            } else if key == "clip.has_vision_encoder" {
                info.vision_encoder = value != 0;
            } else if architecture_key {
                numbers.insert(key, value);
            }
        } else if ty == ARRAY {
            let element = input.u32().ok_or_else(silent)?;
            let count = input.u64().ok_or_else(silent)?;
            if key == "tokenizer.ggml.tokens" && element == STRING {
                if count > (input.left() / 8) as u64 {
                    return Err("a list in the file's header runs past its end".into());
                }
                info.vocabulary_size = count as i64;
                for _ in 0..count {
                    let token = input.string(MAX_TAG_BYTES).ok_or_else(silent)?;
                    if let Some(token) = token
                        && matches!(token.first(), Some(b'<' | b'['))
                    {
                        let tag = from_utf8(&token);
                        if wanted.contains(&tag.as_str()) {
                            tags.insert(tag);
                        }
                    }
                }
            } else if architecture_key && scalar_bytes(element) > 0 && count <= MAX_LAYERS {
                let mut values = Vec::new();
                for _ in 0..count {
                    values.push(input.scalar(element).ok_or_else(silent)?);
                }
                per_layer.insert(key, values);
            } else {
                let bytes = scalar_bytes(element);
                if bytes > 0 {
                    if count > (input.left() / bytes) as u64 {
                        return Err("a list in the file's header runs past its end".into());
                    }
                    input.skip(count as i64 * bytes).ok_or_else(silent)?;
                } else {
                    if count > (input.left() / 8) as u64 {
                        return Err("a list in the file's header runs past its end".into());
                    }
                    for _ in 0..count {
                        input.skip_value(element, 1).ok_or_else(silent)?;
                    }
                }
            }
        } else {
            return Err(format!(
                "the file's header has a value of an unknown type ({ty})"
            ));
        }
    }
    for tag in wanted {
        if tags.contains(*tag) {
            info.tags.push((*tag).to_string());
        }
    }

    // Its architecture's numbers.
    let arch = format!("{}.", info.architecture);
    let value = |suffix: &str| -> i64 {
        numbers
            .get(&format!("{arch}{suffix}"))
            .copied()
            .unwrap_or(0)
    };
    let most = |suffix: &str| -> i64 {
        match per_layer.get(&format!("{arch}{suffix}")) {
            Some(list) if !list.is_empty() => list.iter().copied().max().unwrap_or(0),
            _ => value(suffix),
        }
    };
    let clamp_int = |v: i64| v.clamp(0, i64::from(i32::MAX)) as i32;
    info.context_length = value("context_length").max(0);
    info.block_count = clamp_int(value("block_count"));
    info.embedding_length = clamp_int(value("embedding_length"));
    info.head_count = clamp_int(most("attention.head_count"));
    info.key_length = clamp_int(value("attention.key_length"));
    info.value_length = clamp_int(value("attention.value_length"));
    match per_layer.get(&format!("{arch}attention.head_count_kv")) {
        Some(kv) if !kv.is_empty() => {
            for heads in kv {
                info.kv_heads += (*heads).clamp(0, 1 << 16);
            }
        }
        _ => {
            let heads = if numbers.contains_key(&format!("{arch}attention.head_count_kv")) {
                value("attention.head_count_kv")
            } else {
                i64::from(info.head_count)
            };
            info.kv_heads = heads.clamp(0, 1 << 16) * i64::from(info.block_count);
        }
    }

    // The tensors: what they hold together, and in which type most of it is.
    let mut by_type: BTreeMap<i32, i64> = BTreeMap::new();
    const MOST_ELEMENTS: i64 = 1 << 53;
    for _ in 0..tensors {
        input.string(MAX_KEY_BYTES).ok_or_else(silent)?;
        let dims = input.u32().ok_or_else(silent)?;
        if dims == 0 || dims > MAX_DIMS {
            return Err(format!(
                "a tensor in the file has {dims} dimensions: not a model"
            ));
        }
        let mut elements: i64 = 1;
        for _ in 0..dims {
            let size = input.u64().ok_or_else(silent)?;
            if size == 0 || size > MOST_ELEMENTS as u64 || elements > MOST_ELEMENTS / size as i64 {
                return Err("a tensor in the file is of an impossible size".into());
            }
            elements *= size as i64;
        }
        let ty = input.u32().ok_or_else(silent)?;
        let offset = input.u64().ok_or_else(silent)?;
        if offset >= info.file_bytes as u64 {
            return Err("a tensor in the file lies past its end: it is cut off".into());
        }
        info.parameters = MOST_ELEMENTS.min(info.parameters + elements);
        *by_type.entry(ty as i32).or_insert(0) += elements;
    }
    let mut best = 0;
    for (ty, elements) in &by_type {
        // (The 1-D tensors — norms, in 32 bits — are a small part.)
        if *elements > best {
            best = *elements;
            info.common_tensor_type = *ty;
        }
    }
    Ok(())
}

/// Reads the header of the file at `path`.
pub fn read_gguf_file(path: &Path) -> GgufInfo {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) => {
            let text = error.to_string();
            let text = text.split(" (os error").next().unwrap_or("");
            return GgufInfo {
                error: if path.exists() {
                    format!("the file cannot be read: {text}")
                } else {
                    "there is no such file".into()
                },
                ..GgufInfo::default()
            };
        }
    };
    let size = file.metadata().map_or(0, |m| m.len() as i64);
    read_gguf(&mut file, size)
}

/// Its quantization as people name it: "Q4_K_M", "Q8_0", "F16" … — from general.file_type, else
/// the type of most of its parameters; "" when neither says.
pub fn quantization_name(info: &GgufInfo) -> String {
    let named = file_type_name(info.file_type);
    if !named.is_empty() {
        return named.into();
    }
    if info.common_tensor_type >= 0 {
        ggml_type_name(info.common_tensor_type).into()
    } else {
        String::new()
    }
}

/// Its size as its maker names it ("4B") or from the parameters counted ("4.0B", "350M"); "".
pub fn size_name(info: &GgufInfo) -> String {
    if !info.size_label.is_empty() {
        return info.size_label.clone();
    }
    if info.parameters <= 0 {
        return String::new();
    }
    let p = info.parameters as f64;
    if p >= 1.0e9 {
        return format!("{}B", number_f(p / 1.0e9, 1));
    }
    if p >= 1.0e6 {
        return format!("{}M", number_f((p / 1.0e6).round(), 0));
    }
    info.parameters.to_string()
}

/// The memory the model takes on the processor holding `context_tokens` at once: its weights (the
/// file's size), the context's cells (its attention's keys and values in 16 bits for every layer
/// and token) and some working buffers. 0 when the file says too little to tell.
pub fn memory_needed(info: &GgufInfo, context_tokens: i32) -> i64 {
    if info.file_bytes <= 0 {
        return 0;
    }
    let mut cells = 0i64;
    if info.kv_heads > 0 && context_tokens > 0 {
        let head_dim = if info.head_count > 0 && info.embedding_length > 0 {
            i64::from(info.embedding_length / info.head_count)
        } else {
            0
        };
        let keys = if info.key_length > 0 {
            i64::from(info.key_length)
        } else {
            head_dim
        };
        let values = if info.value_length > 0 {
            i64::from(info.value_length)
        } else {
            head_dim
        };
        // (16 bits each: two bytes.)
        cells = info.kv_heads * (keys + values) * 2 * i64::from(context_tokens);
    }
    // The weights (laid out anew for the processor, the file's pages let go), the cells and some
    // 300 MB of working buffers.
    info.file_bytes + cells + 300 * 1024 * 1024
}

/// The device's memory from the text of Linux's /proc/meminfo ("MemTotal:  3775512 kB" → bytes);
/// 0 where there is none.
pub fn mem_total_from(meminfo: &[u8]) -> i64 {
    for line in meminfo.split(|b| *b == b'\n') {
        let Some(rest) = line.strip_prefix(b"MemTotal:") else {
            continue;
        };
        let parts: Vec<&[u8]> = rest
            .split(|b| ascii_space(*b))
            .filter(|p| !p.is_empty())
            .collect();
        let Some(value) = parts.first().and_then(|p| bytes_to_i64(p)) else {
            return 0;
        };
        if value <= 0 {
            return 0;
        }
        let unit = parts
            .get(1)
            .map(|u| u.to_ascii_lowercase())
            .unwrap_or_default();
        return match unit.as_slice() {
            b"kb" => value * 1024,
            b"mb" => value * 1024 * 1024,
            b"" => value,
            _ => 0,
        };
    }
    0
}

/// The device's memory from Linux's /proc/meminfo; 0 where there is none (another system, an
/// unreadable file).
pub fn device_memory(meminfo: &Path) -> i64 {
    use std::io::Read as _;
    let Ok(file) = std::fs::File::open(meminfo) else {
        return 0;
    };
    let mut bytes = Vec::new();
    if file.take(64 * 1024).read_to_end(&mut bytes).is_err() {
        return 0;
    }
    mem_total_from(&bytes)
}
