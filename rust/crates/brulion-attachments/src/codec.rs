//! Little-endian integers for the module's files (`codec_p.h`) and a bounds-checked reader.

pub(crate) fn put_u8(out: &mut Vec<u8>, v: u8) {
    out.push(v);
}

pub(crate) fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub(crate) fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub(crate) fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// FNV-1a 32 (the files' checksums: corruption, not attacks).
pub(crate) fn fnv1a32(data: &[u8]) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for &c in data {
        h ^= u32::from(c);
        h = h.wrapping_mul(16_777_619);
    }
    h
}

/// Reads integers and byte runs; past the end every read gives 0 / nothing and `ok()` turns false.
pub(crate) struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    ok: bool,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Reader {
            data,
            pos: 0,
            ok: true,
        }
    }

    pub(crate) fn ok(&self) -> bool {
        self.ok
    }

    pub(crate) fn remaining(&self) -> usize {
        if self.ok {
            self.data.len() - self.pos
        } else {
            0
        }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if !self.ok || n > self.data.len() - self.pos {
            self.ok = false;
            return None;
        }
        self.pos += n;
        Some(&self.data[self.pos - n..self.pos])
    }

    pub(crate) fn u8(&mut self) -> u8 {
        self.take(1).map_or(0, |b| b[0])
    }

    pub(crate) fn u16(&mut self) -> u16 {
        self.take(2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
    }

    pub(crate) fn u32(&mut self) -> u32 {
        self.take(4)
            .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub(crate) fn u64(&mut self) -> u64 {
        self.take(8).map_or(0, |b| {
            let mut a = [0u8; 8];
            a.copy_from_slice(b);
            u64::from_le_bytes(a)
        })
    }

    pub(crate) fn bytes(&mut self, n: usize) -> &'a [u8] {
        self.take(n).unwrap_or(&[])
    }
}
