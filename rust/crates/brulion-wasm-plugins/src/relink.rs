//! Pure-Rust WebAssembly binary Section-2 import-module relinker and zero-WASI gate.
//!
//! 1:1 port of `blood/packages/brulion_plugin_sdk/wasm_relink.blood` with zero `unsafe` and zero
//! recursion so both `brulion-cli` and `src-tauri` relink Blood `wasm32-unknown` artifacts and
//! audit untrusted `.wasm` plugins in-process.
//!
//! Enforced invariants (fail-closed):
//! - Size bounded by [`MAX_WASM_BYTES`] (16 MiB).
//! - Exact 8-byte header `\0asm\x01\x00\x00\x00`.
//! - Bounded unsigned 32-bit LEB128 decoding (`<= 32` bits; rejects 5th-byte overflow).
//! - Rejects unknown section IDs (`> 12`), duplicate Section 2 (Import), out-of-bounds section
//!   sizes, and trailing bytes inside Section 2.
//! - [`relink_brulion_wasm_imports`] rewrites `Func` imports `env.host_call` /
//!   `env.host_read_result` to `brulion.host_call` / `brulion.host_read_result`, passes already
//!   canonical `brulion.{host_call,host_read_result}` through, rejects every other import
//!   (including WASI, arbitrary `env.*`, other `brulion.*`, and all `Table`/`Memory`/`Global`
//!   imports), and copies all non-Section-2 sections byte-for-byte.
//! - [`validate_zero_wasi`] enforces the stricter ready-to-run invariant: only canonical
//!   `brulion.{host_call,host_read_result}` `Func` imports are accepted.

use std::fmt;

use crate::abi::{HOST_CALL_FN, HOST_MODULE, HOST_READ_RESULT_FN};
use crate::page::MAX_WASM_BYTES;

pub const WASM_MAGIC_0: u8 = 0x00;
pub const WASM_MAGIC_1: u8 = 0x61;
pub const WASM_MAGIC_2: u8 = 0x73;
pub const WASM_MAGIC_3: u8 = 0x6D;
pub const WASM_VERSION_1: u32 = 1;

pub const WASM_SECTION_CUSTOM: u8 = 0;
pub const WASM_SECTION_TYPE: u8 = 1;
pub const WASM_SECTION_IMPORT: u8 = 2;
pub const WASM_SECTION_FUNCTION: u8 = 3;
pub const WASM_SECTION_TABLE: u8 = 4;
pub const WASM_SECTION_MEMORY: u8 = 5;
pub const WASM_SECTION_GLOBAL: u8 = 6;
pub const WASM_SECTION_EXPORT: u8 = 7;
pub const WASM_SECTION_START: u8 = 8;
pub const WASM_SECTION_ELEMENT: u8 = 9;
pub const WASM_SECTION_CODE: u8 = 10;
pub const WASM_SECTION_DATA: u8 = 11;
pub const WASM_SECTION_DATACOUNT: u8 = 12;

pub const WASM_IMPORT_KIND_FUNC: u8 = 0x00;
pub const WASM_IMPORT_KIND_TABLE: u8 = 0x01;
pub const WASM_IMPORT_KIND_MEMORY: u8 = 0x02;
pub const WASM_IMPORT_KIND_GLOBAL: u8 = 0x03;

/// Error returned while validating, inspecting, or relinking a WebAssembly binary module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmRelinkError {
    TooLarge {
        actual: usize,
        max: usize,
    },
    TruncatedHeader {
        actual: usize,
    },
    BadMagic,
    UnsupportedVersion {
        version: u32,
    },
    UnexpectedEof {
        offset: usize,
    },
    Leb128Overflow {
        offset: usize,
    },
    UnknownSectionId {
        id: u8,
        offset: usize,
    },
    DuplicateImportSection {
        offset: usize,
    },
    SectionOutOfBounds {
        id: u8,
        declared_size: usize,
        remaining: usize,
    },
    TrailingSectionBytes {
        id: u8,
        trailing: usize,
    },
    InvalidUtf8 {
        offset: usize,
    },
    InvalidImportDesc {
        kind: u8,
        offset: usize,
    },
    DisallowedImport {
        module: String,
        name: String,
    },
}

impl fmt::Display for WasmRelinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { actual, max } => {
                write!(
                    f,
                    "WASM binary exceeds maximum size ({actual} > {max} bytes)"
                )
            }
            Self::TruncatedHeader { actual } => {
                write!(f, "truncated WASM header (expected 8 bytes, got {actual})")
            }
            Self::BadMagic => write!(f, "invalid WASM binary magic (expected \\0asm)"),
            Self::UnsupportedVersion { version } => {
                write!(f, "unsupported WASM binary version {version} (expected 1)")
            }
            Self::UnexpectedEof { offset } => {
                write!(f, "unexpected end of WASM binary at byte offset {offset}")
            }
            Self::Leb128Overflow { offset } => {
                write!(f, "ULEB128 u32 overflow at byte offset {offset}")
            }
            Self::UnknownSectionId { id, offset } => {
                write!(f, "unknown WASM section id {id} at byte offset {offset}")
            }
            Self::DuplicateImportSection { offset } => {
                write!(
                    f,
                    "duplicate WASM Import section (id 2) at byte offset {offset}"
                )
            }
            Self::SectionOutOfBounds {
                id,
                declared_size,
                remaining,
            } => write!(
                f,
                "WASM section {id} declared size {declared_size} exceeds remaining {remaining} bytes"
            ),
            Self::TrailingSectionBytes { id, trailing } => {
                write!(f, "WASM section {id} has {trailing} trailing byte(s)")
            }
            Self::InvalidUtf8 { offset } => {
                write!(
                    f,
                    "invalid UTF-8 name in WASM import section at byte offset {offset}"
                )
            }
            Self::InvalidImportDesc { kind, offset } => {
                write!(
                    f,
                    "invalid WASM import descriptor kind 0x{kind:02x} at byte offset {offset}"
                )
            }
            Self::DisallowedImport { module, name } => write!(
                f,
                "disallowed WASM import `{module}.{name}` (only `{HOST_MODULE}.{HOST_CALL_FN}` and `{HOST_MODULE}.{HOST_READ_RESULT_FN}` Func imports are permitted)"
            ),
        }
    }
}

impl std::error::Error for WasmRelinkError {}

/// Decoded WebAssembly import descriptor (WebAssembly Core Spec §5.5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WasmImportDesc {
    Func {
        type_idx: u32,
    },
    Table {
        elem_type: u8,
        min: u32,
        max: Option<u32>,
    },
    Memory {
        min: u32,
        max: Option<u32>,
        shared: bool,
    },
    Global {
        val_type: u8,
        mutable: bool,
    },
}

/// One parsed entry from WebAssembly Section 2 (Import section).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmImportEntry {
    pub module: String,
    pub name: String,
    pub desc: WasmImportDesc,
}

/// One parsed WebAssembly section (`id` + raw payload bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmSection {
    pub id: u8,
    pub payload: Vec<u8>,
}

// ---- Unsigned LEB128 (u32) Codec ---------------------------------------------------------------

/// Appends the canonical minimal unsigned LEB128 encoding of `val` (`u32`, 1..=5 bytes) to `out`.
pub fn encode_uleb128_u32(val: u32, out: &mut Vec<u8>) {
    let mut v = val;
    loop {
        let byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            out.push(byte | 0x80);
        } else {
            out.push(byte);
            break;
        }
    }
}

/// Decodes an unsigned 32-bit LEB128 integer from `bytes[*pos..limit]`, advancing `*pos`.
/// Rejects truncated streams ([`WasmRelinkError::UnexpectedEof`]) and >32-bit encodings
/// ([`WasmRelinkError::Leb128Overflow`]).
pub fn decode_uleb128_u32(
    bytes: &[u8],
    pos: &mut usize,
    limit: usize,
) -> Result<u32, WasmRelinkError> {
    let mut shift: u32 = 0;
    let mut acc: u64 = 0;
    loop {
        if *pos >= limit {
            return Err(WasmRelinkError::UnexpectedEof { offset: *pos });
        }
        let cur_off = *pos;
        let byte = bytes[*pos];
        *pos += 1;
        if shift == 28 {
            // 5th byte of a u32 LEB128 may only occupy bits 0..=3 (no continuation, no bits >= 32).
            if (byte & 0xF0) != 0 {
                return Err(WasmRelinkError::Leb128Overflow { offset: cur_off });
            }
            return Ok((acc | (u64::from(byte & 0x0F) << 28)) as u32);
        }
        acc |= u64::from(byte & 0x7F) << shift;
        if (byte & 0x80) == 0 {
            return Ok(acc as u32);
        }
        shift += 7;
    }
}

// ---- Header & Section Parsing Helpers ----------------------------------------------------------

/// Validates the size cap and 8-byte WebAssembly binary header (`\0asm\x01\x00\x00\x00`).
pub fn validate_wasm_header(wasm: &[u8]) -> Result<(), WasmRelinkError> {
    if wasm.len() > MAX_WASM_BYTES {
        return Err(WasmRelinkError::TooLarge {
            actual: wasm.len(),
            max: MAX_WASM_BYTES,
        });
    }
    if wasm.len() < 8 {
        return Err(WasmRelinkError::TruncatedHeader { actual: wasm.len() });
    }
    if wasm[0] != WASM_MAGIC_0
        || wasm[1] != WASM_MAGIC_1
        || wasm[2] != WASM_MAGIC_2
        || wasm[3] != WASM_MAGIC_3
    {
        return Err(WasmRelinkError::BadMagic);
    }
    let version = u32::from_le_bytes([wasm[4], wasm[5], wasm[6], wasm[7]]);
    if version != WASM_VERSION_1 {
        return Err(WasmRelinkError::UnsupportedVersion { version });
    }
    Ok(())
}

fn read_wasm_name(wasm: &[u8], pos: &mut usize, limit: usize) -> Result<String, WasmRelinkError> {
    let byte_len = decode_uleb128_u32(wasm, pos, limit)? as usize;
    if byte_len > limit.saturating_sub(*pos) {
        return Err(WasmRelinkError::UnexpectedEof { offset: *pos });
    }
    let start = *pos;
    let end = start + byte_len;
    *pos = end;
    std::str::from_utf8(&wasm[start..end])
        .map(str::to_owned)
        .map_err(|_| WasmRelinkError::InvalidUtf8 { offset: start })
}

const fn is_valid_wasm_valtype(b: u8) -> bool {
    matches!(
        b,
        0x7F // i32
            | 0x7E // i64
            | 0x7D // f32
            | 0x7C // f64
            | 0x7B // v128
            | 0x70 // funcref
            | 0x6F // externref
    )
}

fn read_import_desc(
    wasm: &[u8],
    pos: &mut usize,
    limit: usize,
) -> Result<WasmImportDesc, WasmRelinkError> {
    if *pos >= limit {
        return Err(WasmRelinkError::UnexpectedEof { offset: *pos });
    }
    let desc_off = *pos;
    let kind = wasm[*pos];
    *pos += 1;

    match kind {
        WASM_IMPORT_KIND_FUNC => {
            let type_idx = decode_uleb128_u32(wasm, pos, limit)?;
            Ok(WasmImportDesc::Func { type_idx })
        }
        WASM_IMPORT_KIND_TABLE => {
            if *pos >= limit {
                return Err(WasmRelinkError::UnexpectedEof { offset: *pos });
            }
            let elem_type = wasm[*pos];
            *pos += 1;
            if elem_type != 0x70 && elem_type != 0x6F {
                return Err(WasmRelinkError::InvalidImportDesc {
                    kind,
                    offset: desc_off,
                });
            }
            if *pos >= limit {
                return Err(WasmRelinkError::UnexpectedEof { offset: *pos });
            }
            let flags = wasm[*pos];
            *pos += 1;
            match flags {
                0x00 => {
                    let min = decode_uleb128_u32(wasm, pos, limit)?;
                    Ok(WasmImportDesc::Table {
                        elem_type,
                        min,
                        max: None,
                    })
                }
                0x01 => {
                    let min = decode_uleb128_u32(wasm, pos, limit)?;
                    let max = decode_uleb128_u32(wasm, pos, limit)?;
                    Ok(WasmImportDesc::Table {
                        elem_type,
                        min,
                        max: Some(max),
                    })
                }
                _ => Err(WasmRelinkError::InvalidImportDesc {
                    kind,
                    offset: desc_off,
                }),
            }
        }
        WASM_IMPORT_KIND_MEMORY => {
            if *pos >= limit {
                return Err(WasmRelinkError::UnexpectedEof { offset: *pos });
            }
            let flags = wasm[*pos];
            *pos += 1;
            match flags {
                0x00 => {
                    let min = decode_uleb128_u32(wasm, pos, limit)?;
                    Ok(WasmImportDesc::Memory {
                        min,
                        max: None,
                        shared: false,
                    })
                }
                0x01 => {
                    let min = decode_uleb128_u32(wasm, pos, limit)?;
                    let max = decode_uleb128_u32(wasm, pos, limit)?;
                    Ok(WasmImportDesc::Memory {
                        min,
                        max: Some(max),
                        shared: false,
                    })
                }
                0x03 => {
                    let min = decode_uleb128_u32(wasm, pos, limit)?;
                    let max = decode_uleb128_u32(wasm, pos, limit)?;
                    Ok(WasmImportDesc::Memory {
                        min,
                        max: Some(max),
                        shared: true,
                    })
                }
                _ => Err(WasmRelinkError::InvalidImportDesc {
                    kind,
                    offset: desc_off,
                }),
            }
        }
        WASM_IMPORT_KIND_GLOBAL => {
            if limit.saturating_sub(*pos) < 2 {
                return Err(WasmRelinkError::UnexpectedEof { offset: *pos });
            }
            let val_type = wasm[*pos];
            let mut_flag = wasm[*pos + 1];
            *pos += 2;
            if !is_valid_wasm_valtype(val_type) || mut_flag > 1 {
                return Err(WasmRelinkError::InvalidImportDesc {
                    kind,
                    offset: desc_off,
                });
            }
            Ok(WasmImportDesc::Global {
                val_type,
                mutable: mut_flag == 1,
            })
        }
        _ => Err(WasmRelinkError::InvalidImportDesc {
            kind,
            offset: desc_off,
        }),
    }
}

fn parse_import_section_payload(
    wasm: &[u8],
    start: usize,
    end: usize,
) -> Result<Vec<WasmImportEntry>, WasmRelinkError> {
    let mut pos = start;
    let count = decode_uleb128_u32(wasm, &mut pos, end)? as usize;
    // Each import entry requires at least 3 bytes (mod_len, name_len, desc kind); guard DoS counts.
    if count > end.saturating_sub(pos) / 3 {
        return Err(WasmRelinkError::UnexpectedEof { offset: pos });
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let module = read_wasm_name(wasm, &mut pos, end)?;
        let name = read_wasm_name(wasm, &mut pos, end)?;
        let desc = read_import_desc(wasm, &mut pos, end)?;
        out.push(WasmImportEntry { module, name, desc });
    }
    if pos != end {
        return Err(WasmRelinkError::TrailingSectionBytes {
            id: WASM_SECTION_IMPORT,
            trailing: end - pos,
        });
    }
    Ok(out)
}

fn encode_import_desc(desc: WasmImportDesc, out: &mut Vec<u8>) {
    match desc {
        WasmImportDesc::Func { type_idx } => {
            out.push(WASM_IMPORT_KIND_FUNC);
            encode_uleb128_u32(type_idx, out);
        }
        WasmImportDesc::Table {
            elem_type,
            min,
            max,
        } => {
            out.push(WASM_IMPORT_KIND_TABLE);
            out.push(elem_type);
            match max {
                None => {
                    out.push(0x00);
                    encode_uleb128_u32(min, out);
                }
                Some(mx) => {
                    out.push(0x01);
                    encode_uleb128_u32(min, out);
                    encode_uleb128_u32(mx, out);
                }
            }
        }
        WasmImportDesc::Memory { min, max, shared } => {
            out.push(WASM_IMPORT_KIND_MEMORY);
            match max {
                None => {
                    out.push(0x00);
                    encode_uleb128_u32(min, out);
                }
                Some(mx) => {
                    out.push(if shared { 0x03 } else { 0x01 });
                    encode_uleb128_u32(min, out);
                    encode_uleb128_u32(mx, out);
                }
            }
        }
        WasmImportDesc::Global { val_type, mutable } => {
            out.push(WASM_IMPORT_KIND_GLOBAL);
            out.push(val_type);
            out.push(u8::from(mutable));
        }
    }
}

/// Encodes a slice of [`WasmImportEntry`] values into the raw payload bytes of Section 2.
pub fn encode_import_section_payload(imports: &[WasmImportEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    encode_uleb128_u32(imports.len() as u32, &mut out);
    for imp in imports {
        encode_uleb128_u32(imp.module.len() as u32, &mut out);
        out.extend_from_slice(imp.module.as_bytes());
        encode_uleb128_u32(imp.name.len() as u32, &mut out);
        out.extend_from_slice(imp.name.as_bytes());
        encode_import_desc(imp.desc, &mut out);
    }
    out
}

/// Encodes a sequence of [`WasmSection`] records into a complete valid WebAssembly v1 binary module.
pub fn encode_wasm_module(sections: &[WasmSection]) -> Vec<u8> {
    let mut out = vec![WASM_MAGIC_0, WASM_MAGIC_1, WASM_MAGIC_2, WASM_MAGIC_3];
    out.extend_from_slice(&WASM_VERSION_1.to_le_bytes());
    for sec in sections {
        out.push(sec.id);
        encode_uleb128_u32(sec.payload.len() as u32, &mut out);
        out.extend_from_slice(&sec.payload);
    }
    out
}

// ---- Sandbox Policy & Public Inspection / Relinking Entry Points -------------------------------

/// Returns `true` iff `entry` satisfies Brulion's relinker input policy:
/// strictly a `Func` import from `"env"` or `"brulion"` named `"host_call"` or `"host_read_result"`.
pub fn is_allowed_brulion_import(entry: &WasmImportEntry) -> bool {
    let is_func = matches!(entry.desc, WasmImportDesc::Func { .. });
    let ok_mod = entry.module == "env" || entry.module == HOST_MODULE;
    let ok_name = entry.name == HOST_CALL_FN || entry.name == HOST_READ_RESULT_FN;
    is_func && ok_mod && ok_name
}

/// Returns `true` iff `entry` satisfies Brulion's ready-to-run zero-WASI sandbox policy:
/// strictly a `Func` import from `"brulion"` named `"host_call"` or `"host_read_result"`.
pub fn is_canonical_brulion_import(entry: &WasmImportEntry) -> bool {
    let is_func = matches!(entry.desc, WasmImportDesc::Func { .. });
    let ok_mod = entry.module == HOST_MODULE;
    let ok_name = entry.name == HOST_CALL_FN || entry.name == HOST_READ_RESULT_FN;
    is_func && ok_mod && ok_name
}

/// Validates and rewrites a single [`WasmImportEntry`], failing closed on any disallowed import.
pub fn relink_import_entry(entry: &WasmImportEntry) -> Result<WasmImportEntry, WasmRelinkError> {
    if !is_allowed_brulion_import(entry) {
        return Err(WasmRelinkError::DisallowedImport {
            module: entry.module.clone(),
            name: entry.name.clone(),
        });
    }
    Ok(WasmImportEntry {
        module: HOST_MODULE.to_owned(),
        name: entry.name.clone(),
        desc: entry.desc,
    })
}

/// Validates `wasm` (size cap, header, all section bounds, duplicate Section 2) and returns every section.
pub fn inspect_wasm_sections(wasm: &[u8]) -> Result<Vec<WasmSection>, WasmRelinkError> {
    validate_wasm_header(wasm)?;
    let total = wasm.len();
    let mut pos: usize = 8;
    let mut saw_import = false;
    let mut out = Vec::new();

    while pos < total {
        let sec_off = pos;
        let sec_id = wasm[pos];
        pos += 1;
        if sec_id > WASM_SECTION_DATACOUNT {
            return Err(WasmRelinkError::UnknownSectionId {
                id: sec_id,
                offset: sec_off,
            });
        }
        if sec_id == WASM_SECTION_IMPORT {
            if saw_import {
                return Err(WasmRelinkError::DuplicateImportSection { offset: sec_off });
            }
            saw_import = true;
        }
        let sec_size = decode_uleb128_u32(wasm, &mut pos, total)? as usize;
        let remaining = total - pos;
        if sec_size > remaining {
            return Err(WasmRelinkError::SectionOutOfBounds {
                id: sec_id,
                declared_size: sec_size,
                remaining,
            });
        }
        let payload_start = pos;
        let payload_end = pos + sec_size;
        if sec_id == WASM_SECTION_IMPORT {
            let _ = parse_import_section_payload(wasm, payload_start, payload_end)?;
        }
        out.push(WasmSection {
            id: sec_id,
            payload: wasm[payload_start..payload_end].to_vec(),
        });
        pos = payload_end;
    }
    Ok(out)
}

/// Validates `wasm` and returns all decoded entries from Section 2 (Import section).
/// Does not filter disallowed imports so callers can audit untrusted `.wasm` binaries.
pub fn inspect_wasm_imports(wasm: &[u8]) -> Result<Vec<WasmImportEntry>, WasmRelinkError> {
    validate_wasm_header(wasm)?;
    let total = wasm.len();
    let mut pos: usize = 8;
    let mut saw_import = false;
    let mut imports = Vec::new();

    while pos < total {
        let sec_off = pos;
        let sec_id = wasm[pos];
        pos += 1;
        if sec_id > WASM_SECTION_DATACOUNT {
            return Err(WasmRelinkError::UnknownSectionId {
                id: sec_id,
                offset: sec_off,
            });
        }
        if sec_id == WASM_SECTION_IMPORT {
            if saw_import {
                return Err(WasmRelinkError::DuplicateImportSection { offset: sec_off });
            }
            saw_import = true;
        }
        let sec_size = decode_uleb128_u32(wasm, &mut pos, total)? as usize;
        let remaining = total - pos;
        if sec_size > remaining {
            return Err(WasmRelinkError::SectionOutOfBounds {
                id: sec_id,
                declared_size: sec_size,
                remaining,
            });
        }
        let payload_start = pos;
        let payload_end = pos + sec_size;
        if sec_id == WASM_SECTION_IMPORT {
            imports = parse_import_section_payload(wasm, payload_start, payload_end)?;
        }
        pos = payload_end;
    }
    Ok(imports)
}

/// Validates that `wasm` is structurally sound, bounded by [`MAX_WASM_BYTES`], and contains ZERO
/// WASI or non-Brulion imports (every Section-2 entry must be a canonical
/// `brulion.host_call` or `brulion.host_read_result` `Func` import).
pub fn validate_zero_wasi(wasm: &[u8]) -> Result<(), WasmRelinkError> {
    let imports = inspect_wasm_imports(wasm)?;
    for entry in imports {
        if !is_canonical_brulion_import(&entry) {
            return Err(WasmRelinkError::DisallowedImport {
                module: entry.module,
                name: entry.name,
            });
        }
    }
    Ok(())
}

/// Pure-Rust WebAssembly Section-2 import-module relinker for Brulion WASM plugins.
///
/// - Validates size (`<= MAX_WASM_BYTES`), the 8-byte `\0asm\x01\x00\x00\x00` header, and every
///   section's bounds.
/// - Rewrites `env.host_call` and `env.host_read_result` (`Func` imports only) to module `"brulion"`.
/// - Passes already-`"brulion"` `host_call` and `host_read_result` `Func` imports through unchanged.
/// - Fails closed ([`WasmRelinkError::DisallowedImport`]) on ANY other import (WASI, arbitrary
///   `env.*`, other `brulion.*`, or any `Table`/`Memory`/`Global` import).
/// - Re-encodes Section 2's exact ULEB128 byte length and copies every other section byte-for-byte.
pub fn relink_brulion_wasm_imports(wasm: &[u8]) -> Result<Vec<u8>, WasmRelinkError> {
    validate_wasm_header(wasm)?;
    let total = wasm.len();
    let mut out = Vec::with_capacity(total.saturating_add(32));
    out.extend_from_slice(&wasm[..8]);

    let mut pos: usize = 8;
    let mut saw_import = false;

    while pos < total {
        let sec_start = pos;
        let sec_id = wasm[pos];
        pos += 1;
        if sec_id > WASM_SECTION_DATACOUNT {
            return Err(WasmRelinkError::UnknownSectionId {
                id: sec_id,
                offset: sec_start,
            });
        }
        if sec_id == WASM_SECTION_IMPORT {
            if saw_import {
                return Err(WasmRelinkError::DuplicateImportSection { offset: sec_start });
            }
            saw_import = true;
        }
        let sec_size = decode_uleb128_u32(wasm, &mut pos, total)? as usize;
        let remaining = total - pos;
        if sec_size > remaining {
            return Err(WasmRelinkError::SectionOutOfBounds {
                id: sec_id,
                declared_size: sec_size,
                remaining,
            });
        }
        let payload_start = pos;
        let payload_end = pos + sec_size;

        if sec_id == WASM_SECTION_IMPORT {
            let parsed = parse_import_section_payload(wasm, payload_start, payload_end)?;
            let mut rewritten = Vec::with_capacity(parsed.len());
            for entry in &parsed {
                rewritten.push(relink_import_entry(entry)?);
            }
            let new_payload = encode_import_section_payload(&rewritten);
            out.push(WASM_SECTION_IMPORT);
            encode_uleb128_u32(new_payload.len() as u32, &mut out);
            out.extend_from_slice(&new_payload);
        } else {
            // Copy every non-Import section (header + LEB128 size + payload) byte-for-byte.
            out.extend_from_slice(&wasm[sec_start..payload_end]);
        }
        pos = payload_end;
    }

    if out.len() > MAX_WASM_BYTES {
        return Err(WasmRelinkError::TooLarge {
            actual: out.len(),
            max: MAX_WASM_BYTES,
        });
    }

    Ok(out)
}
