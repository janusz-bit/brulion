//! A GGUF file written in a test as llama.cpp writes one (little-endian, version 3): metadata of
//! every kind, tensors' entries, malformed values as raw bytes — the header only, the weights
//! zeros (`tests/common/ggufwriter.h`).

#[derive(Debug, Clone)]
pub struct Gguf {
    pub version: u32,
    kv: Vec<u8>,
    tensors: Vec<u8>,
    kv_count: u64,
    tensor_count: u64,
}

impl Default for Gguf {
    fn default() -> Self {
        Self {
            version: 3,
            kv: Vec::new(),
            tensors: Vec::new(),
            kv_count: 0,
            tensor_count: 0,
        }
    }
}

pub fn number(out: &mut Vec<u8>, value: u64, bytes: usize) {
    for i in 0..bytes {
        out.push(((value >> (8 * i)) & 0xFF) as u8);
    }
}

pub fn string(out: &mut Vec<u8>, value: &[u8]) {
    number(out, value.len() as u64, 8);
    out.extend_from_slice(value);
}

impl Gguf {
    pub fn new() -> Self {
        Self::default()
    }

    fn key8(&mut self, key: &str, ty: u32) {
        string(&mut self.kv, key.as_bytes());
        number(&mut self.kv, u64::from(ty), 4);
        self.kv_count += 1;
    }

    pub fn text(&mut self, key: &str, value: &str) {
        self.text_bytes(key, value.as_bytes());
    }

    pub fn text_bytes(&mut self, key: &str, value: &[u8]) {
        self.key8(key, 8);
        string(&mut self.kv, value);
    }

    pub fn u32(&mut self, key: &str, value: u32) {
        self.key8(key, 4);
        number(&mut self.kv, u64::from(value), 4);
    }

    pub fn flag(&mut self, key: &str, value: bool) {
        self.key8(key, 7);
        self.kv.push(u8::from(value));
    }

    pub fn strings(&mut self, key: &str, values: &[&str]) {
        self.key8(key, 9);
        number(&mut self.kv, 8, 4);
        number(&mut self.kv, values.len() as u64, 8);
        for v in values {
            string(&mut self.kv, v.as_bytes());
        }
    }

    pub fn i32s(&mut self, key: &str, values: &[i32]) {
        self.key8(key, 9);
        number(&mut self.kv, 5, 4);
        number(&mut self.kv, values.len() as u64, 8);
        for v in values {
            number(&mut self.kv, u64::from(*v as u32), 4);
        }
    }

    /// Raw bytes as an entry's value (malformed ones), after its key and type.
    pub fn raw(&mut self, key: &str, ty: u32, value: &[u8]) {
        self.key8(key, ty);
        self.kv.extend_from_slice(value);
    }

    pub fn tensor(&mut self, name: &str, dims: &[u64], ty: u32, offset: u64) {
        string(&mut self.tensors, name.as_bytes());
        number(&mut self.tensors, dims.len() as u64, 4);
        for d in dims {
            number(&mut self.tensors, *d, 8);
        }
        number(&mut self.tensors, u64::from(ty), 4);
        number(&mut self.tensors, offset, 8);
        self.tensor_count += 1;
    }

    /// The file: the header and `data` zeros (the weights).
    pub fn bytes(&self) -> Vec<u8> {
        self.bytes_with(4096, None, None)
    }

    pub fn bytes_of(&self, data: usize) -> Vec<u8> {
        self.bytes_with(data, None, None)
    }

    /// `tensors` and `entries` as the header claims them (none: the real counts).
    pub fn bytes_with(&self, data: usize, tensors: Option<u64>, entries: Option<u64>) -> Vec<u8> {
        let mut out = b"GGUF".to_vec();
        number(&mut out, u64::from(self.version), 4);
        number(&mut out, tensors.unwrap_or(self.tensor_count), 8);
        number(&mut out, entries.unwrap_or(self.kv_count), 8);
        out.extend_from_slice(&self.kv);
        out.extend_from_slice(&self.tensors);
        out.resize(out.len() + data, 0); // (the weights)
        out
    }

    pub fn header_size(&self) -> usize {
        24 + self.kv.len() + self.tensors.len()
    }
}
