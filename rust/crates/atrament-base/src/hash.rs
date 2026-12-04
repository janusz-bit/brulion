//! Hashing for Atrament's caches and element ids (`src/atrament/base/hash.h`): 64-bit FNV-1a over
//! bytes, and a combiner. Not for anything security-related.

pub const HASH_SEED: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a of `data`, continuing from `h`.
pub const fn hash_bytes(data: &[u8], mut h: u64) -> u64 {
    let mut i = 0;
    while i < data.len() {
        h ^= data[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    h
}

/// A string's UTF-8 bytes (docs/RUST.md R5: the C++ hashes UTF-16; these hashes never leave the
/// process, so the two need not agree).
pub fn hash_str(s: &str, h: u64) -> u64 {
    hash_bytes(s.as_bytes(), h)
}

/// Mixes a value into a running hash (splitmix64's finaliser over the xor).
pub const fn hash_combine(h: u64, v: u64) -> u64 {
    let mut x = h
        ^ (v.wrapping_add(0x9e37_79b9_7f4a_7c15)
            .wrapping_add(h << 6)
            .wrapping_add(h >> 2));
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    x
}

/// A float's bits with -0 as +0: equal values, equal bits (NaNs are never equal anyway).
pub fn float_bits(f: f32) -> u32 {
    if f == 0.0 { 0 } else { f.to_bits() }
}

pub fn hash_float(f: f32, h: u64) -> u64 {
    hash_combine(h, float_bits(f) as u64)
}
