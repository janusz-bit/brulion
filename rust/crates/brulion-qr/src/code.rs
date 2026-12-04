//! One QR code (C++ `qr/qrcode.h`): the text's UTF-8 in byte mode, which phone cameras and scanner
//! apps read as text — Polish letters and emoji included. No ECI header: scanners take UTF-8
//! without one, and some show the header as stray characters.

use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};

/// The most bytes one code holds: version 40 (177 × 177 modules), byte mode, error correction L.
pub const MAX_BYTES: usize = 2953;

/// Light modules a scanner needs around a code (the quiet zone): 4 by the standard. Not part of
/// [`Code`]; whoever draws a code leaves them.
pub const QUIET_ZONE: i32 = 4;

/// Error correction (ISO/IEC 18004): how much of a code may be unreadable — L about 7 % of its
/// codewords, M 15 %, Q 25 %, H 30 %.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ecc {
    #[default]
    Low,
    Medium,
    Quartile,
    High,
}

/// One QR code (Model 2) without its quiet zone: size × size modules, `true` dark.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Code {
    /// 1 … 40.
    pub version: i32,
    /// Modules per side, version × 4 + 17 (21 … 177).
    pub size: i32,
    /// The error correction it has.
    pub ecc: Ecc,
    /// The mask pattern it has, 0 … 7.
    pub mask: i32,
    /// size × size, row by row from the top left corner.
    pub modules: Vec<bool>,
}

impl Code {
    /// The module at column `x`, row `y`; light (false) outside the code.
    pub fn dark(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.size || y >= self.size {
            return false;
        }
        self.modules[(y * self.size + x) as usize]
    }
}

/// `bytes` as one code in byte mode: the smallest version that holds them with error correction
/// L, the correction then raised as far as that version allows (a short text gets H, which a
/// scratched screen or glare spoils less), the mask with the lowest penalty of the standard.
/// Empty bytes are a version 1 code. `None` when they are more than [`MAX_BYTES`].
pub fn encode_bytes(bytes: &[u8]) -> Option<Code> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let segments = [QrSegment::make_bytes(bytes)];
    let qr = QrCode::encode_segments_advanced(
        &segments,
        QrCodeEcc::Low,
        Version::MIN,
        Version::MAX,
        None,
        true,
    )
    .ok()?;
    let size = qr.size();
    let mut modules = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            modules.push(qr.get_module(x, y));
        }
    }
    Some(Code {
        version: i32::from(qr.version().value()),
        size,
        ecc: match qr.error_correction_level() {
            QrCodeEcc::Low => Ecc::Low,
            QrCodeEcc::Medium => Ecc::Medium,
            QrCodeEcc::Quartile => Ecc::Quartile,
            QrCodeEcc::High => Ecc::High,
        },
        mask: i32::from(qr.mask().value()),
        modules,
    })
}

/// `text` as one code of its UTF-8 bytes ([`encode_bytes`]).
pub fn encode(text: &str) -> Option<Code> {
    encode_bytes(text.as_bytes())
}
