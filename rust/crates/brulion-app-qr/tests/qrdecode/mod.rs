//! A QR code read back for the tests (the C++ test's `qrdecode.h`): an error-free reader of
//! byte-mode codes, written from ISO/IEC 18004 apart from the generator, so that the tests check
//! what a scanner would read — the format information (error correction, mask and its BCH code,
//! both copies), the version information (from version 7), the dark module, the codewords in the
//! zigzag order around the function patterns, the blocks de-interleaved with their Reed-Solomon
//! codewords checked (every syndrome zero), the byte segment, its terminator and the pad codewords.
//! Not a scanner: the modules come in as booleans, nothing is damaged.

#![allow(dead_code)]

/// A code read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub version: i32,
    /// 'L', 'M', 'Q' or 'H'.
    pub ecc: char,
    pub mask: i32,
    pub bytes: Vec<u8>,
}

// ISO/IEC 18004 table 9 by error correction (L, M, Q, H) and version (index 0 unused).
const ECC_PER_BLOCK: [[i32; 41]; 4] = [
    [
        -1, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28,
        30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        -1, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28,
        28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    ],
    [
        -1, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30,
        30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
    [
        -1, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24,
        30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
    ],
];
const BLOCK_COUNT: [[i32; 41]; 4] = [
    [
        -1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12,
        13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25,
    ],
    [
        -1, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21,
        23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49,
    ],
    [
        -1, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27,
        29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68,
    ],
    [
        -1, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32,
        35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81,
    ],
];

/// The centres of the alignment patterns of `version` on either axis (annex E).
fn alignment_centres(version: i32) -> Vec<i32> {
    if version == 1 {
        return Vec::new();
    }
    let size = version * 4 + 17;
    let count = version / 7 + 2;
    let step = if version == 32 {
        26
    } else {
        (version * 4 + count * 2 + 1) / (count * 2 - 2) * 2
    };
    let mut centres = vec![6];
    for i in (0..=count - 2).rev() {
        centres.push(size - 7 - i * step);
    }
    centres
}

/// GF(256) with the polynomial x^8 + x^4 + x^3 + x^2 + 1 (0x11D), generator 2.
struct Field {
    exp: [i32; 512],
    log: [i32; 256],
}

impl Field {
    fn new() -> Self {
        let mut f = Field {
            exp: [0; 512],
            log: [0; 256],
        };
        let mut x = 1;
        for i in 0..255 {
            f.exp[i] = x;
            f.log[x as usize] = i as i32;
            x <<= 1;
            if x & 0x100 != 0 {
                x ^= 0x11D;
            }
        }
        for i in 255..512 {
            f.exp[i] = f.exp[i - 255];
        }
        f
    }

    fn multiply(&self, a: i32, b: i32) -> i32 {
        if a == 0 || b == 0 {
            0
        } else {
            self.exp[(self.log[a as usize] + self.log[b as usize]) as usize]
        }
    }
}

/// A block's codewords are a Reed-Solomon codeword: zero at each root 2^0 … 2^(ecc_count - 1).
fn syndromes_zero(codewords: &[u8], ecc_count: i32) -> bool {
    let field = Field::new();
    (0..ecc_count).all(|i| {
        let root = field.exp[i as usize];
        let mut value = 0; // Horner, highest power first
        for &c in codewords {
            value = field.multiply(value, root) ^ i32::from(c);
        }
        value == 0
    })
}

fn masked(mask: i32, x: i32, y: i32) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (x / 3 + y / 2) % 2 == 0,
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3) % 2 == 0,
        _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
    }
}

/// The remainder of `value` × x^`bits` divided by `polynomial` (a BCH code's check bits).
fn bch_remainder(value: i32, bits: i32, polynomial: i32) -> i32 {
    let mut rem = value;
    for _ in 0..bits {
        rem = (rem << 1) ^ ((rem >> (bits - 1)) * polynomial);
    }
    rem & ((1 << bits) - 1)
}

/// The code of size × size `modules` (row by row from the top left, true dark, no quiet zone)
/// read; `Err` with why when it is no well-formed byte-mode code.
pub fn decode(size: i32, modules: &[bool]) -> Result<Decoded, &'static str> {
    let version = (size - 17) / 4;
    if !(1..=40).contains(&version)
        || size != version * 4 + 17
        || modules.len() != (size * size) as usize
    {
        return Err("no code's size");
    }
    let dark = |x: i32, y: i32| modules[(y * size + x) as usize];
    let bit = |x: i32, y: i32| i32::from(dark(x, y));

    // The finder patterns.
    let finder_at = |cx: i32, cy: i32| {
        for dy in -4..=4 {
            for dx in -4..=4 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= size || y >= size {
                    continue;
                }
                let ring = dx.abs().max(dy.abs());
                if dark(x, y) != (ring != 2 && ring != 4) {
                    return false;
                }
            }
        }
        true
    };
    if !finder_at(3, 3) || !finder_at(size - 4, 3) || !finder_at(3, size - 4) {
        return Err("finder pattern");
    }
    for i in 8..size - 8 {
        if dark(i, 6) != (i % 2 == 0) || dark(6, i) != (i % 2 == 0) {
            return Err("timing pattern");
        }
    }

    // The format information, both copies.
    let mut format = 0;
    for i in 0..=5 {
        format |= bit(8, i) << i;
    }
    format |= bit(8, 7) << 6;
    format |= bit(8, 8) << 7;
    format |= bit(7, 8) << 8;
    for i in 9..15 {
        format |= bit(14 - i, 8) << i;
    }
    let mut copy = 0;
    for i in 0..8 {
        copy |= bit(size - 1 - i, 8) << i;
    }
    for i in 8..15 {
        copy |= bit(8, size - 15 + i) << i;
    }
    if format != copy {
        return Err("format copies differ");
    }
    if !dark(8, size - 8) {
        return Err("dark module");
    }
    let unmasked = format ^ 0x5412;
    let format_data = unmasked >> 10;
    if bch_remainder(format_data, 10, 0x537) != (unmasked & 0x3FF) {
        return Err("format BCH");
    }
    let mask = format_data & 7;
    let ecc_index = [1usize, 0, 3, 2][(format_data >> 3) as usize]; // M L H Q → L M Q H
    if version >= 7 {
        let (mut info, mut other) = (0, 0);
        for i in 0..18 {
            info |= bit(size - 11 + i % 3, i / 3) << i;
            other |= bit(i / 3, size - 11 + i % 3) << i;
        }
        if info != other
            || info >> 12 != version
            || bch_remainder(version, 12, 0x1F25) != (info & 0xFFF)
        {
            return Err("version information");
        }
    }

    // The function patterns' modules.
    let centres = alignment_centres(version);
    let function = |x: i32, y: i32| {
        if x == 6 || y == 6 {
            return true;
        }
        let near = |a: i32, b: i32, r: i32| (a - b).abs() <= r;
        if (near(x, 3, 4) && near(y, 3, 4))
            || (near(x, size - 4, 4) && near(y, 3, 4))
            || (near(x, 3, 4) && near(y, size - 4, 4))
        {
            return true;
        }
        if (x == 8 && (y <= 8 || y >= size - 8)) || (y == 8 && (x <= 8 || x >= size - 8)) {
            return true;
        }
        if version >= 7
            && ((x >= size - 11 && x <= size - 9 && y <= 5)
                || (y >= size - 11 && y <= size - 9 && x <= 5))
        {
            return true;
        }
        let last = centres.len().saturating_sub(1);
        for i in 0..centres.len() {
            for j in 0..centres.len() {
                if (i == 0 && j == 0) || (i == 0 && j == last) || (i == last && j == 0) {
                    continue;
                }
                if near(x, centres[i], 2) && near(y, centres[j], 2) {
                    return true;
                }
            }
        }
        false
    };

    // The codewords: two columns at a time from the right, up and down in turn.
    let mut bits: Vec<u8> = Vec::new();
    let mut right = size - 1;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        let upward = ((right + 1) & 2) == 0;
        for step in 0..size {
            let y = if upward { size - 1 - step } else { step };
            for j in 0..2 {
                let x = right - j;
                if !function(x, y) {
                    bits.push(u8::from(dark(x, y) != masked(mask, x, y)));
                }
            }
        }
        right -= 2;
    }
    let raw = bits.len() / 8; // the remainder bits carry nothing
    let mut codewords = vec![0u8; raw];
    for i in 0..raw * 8 {
        codewords[i / 8] |= bits[i] << (7 - i % 8);
    }

    // The blocks, interleaved codeword by codeword; short blocks have a data codeword less.
    let blocks = BLOCK_COUNT[ecc_index][version as usize] as usize;
    let ecc_count = ECC_PER_BLOCK[ecc_index][version as usize] as usize;
    let short_blocks = blocks - raw % blocks;
    let short_length = raw / blocks;
    let short_data = short_length - ecc_count;
    let mut padded = vec![vec![0u8; short_length + 1]; blocks];
    let mut k = 0;
    for i in 0..=short_length {
        for (j, block) in padded.iter_mut().enumerate() {
            if i == short_data && j < short_blocks {
                continue;
            }
            block[i] = codewords[k];
            k += 1;
        }
    }
    if k != raw {
        return Err("block layout");
    }
    let mut data = Vec::new();
    for (j, block) in padded.iter().enumerate() {
        let data_length = if j < short_blocks {
            short_data
        } else {
            short_data + 1
        };
        let mut whole = block[..data_length].to_vec();
        whole.extend_from_slice(&block[block.len() - ecc_count..]);
        if !syndromes_zero(&whole, ecc_count as i32) {
            return Err("Reed-Solomon codewords");
        }
        data.extend_from_slice(&whole[..data_length]);
    }

    // The data: one byte segment, its terminator, then the pad codewords.
    let mut at = 0usize;
    let data_bits = data.len() * 8;
    let mut take = |count: usize| {
        let mut value = 0i32;
        for _ in 0..count {
            value = (value << 1) | i32::from((data[at / 8] >> (7 - at % 8)) & 1);
            at += 1;
        }
        value
    };
    if take(4) != 0b0100 {
        return Err("not a byte segment");
    }
    let count_bits = if version <= 9 { 8 } else { 16 };
    let length = take(count_bits) as usize;
    if 4 + count_bits + length * 8 > data_bits {
        return Err("segment longer than the code");
    }
    let bytes: Vec<u8> = (0..length).map(|_| take(8) as u8).collect();
    let mut at_now = 4 + count_bits + length * 8;
    let terminator = 4.min(data_bits - at_now);
    if take(terminator) != 0 {
        return Err("terminator");
    }
    at_now += terminator;
    while !at_now.is_multiple_of(8) {
        if take(1) != 0 {
            return Err("bits before the padding");
        }
        at_now += 1;
    }
    let mut pad = 0xEC;
    while at_now < data_bits {
        if take(8) != pad {
            return Err("pad codewords");
        }
        at_now += 8;
        pad ^= 0xEC ^ 0x11;
    }
    Ok(Decoded {
        version,
        ecc: ['L', 'M', 'Q', 'H'][ecc_index],
        mask,
        bytes,
    })
}
