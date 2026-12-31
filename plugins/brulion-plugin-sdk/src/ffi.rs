//! Low-level WASM ABI v1 bridge (`brulion` host imports and guest exports).

use serde::de::DeserializeOwned;
use serde_json::Value;

pub const ABI_VERSION: i32 = 1;
pub const ABI_VERSION_V2: i32 = 2;
#[cfg(target_arch = "wasm32")]
const HOST_STATUS_OK: u32 = 0;

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "brulion")]
unsafe extern "C" {
    fn host_call(op_ptr: i32, op_len: i32, args_ptr: i32, args_len: i32) -> i64;
    fn host_read_result(dst_ptr: i32, dst_len: i32) -> i32;
}

/// Calls a Brulion host operation (`op`) with JSON `args`, returning the JSON response or error.
pub fn call_host(op: &str, args: &Value) -> Result<Value, String> {
    call_host_as(op, args)
}

/// [`call_host`] with the response read as a `T`. For a long one: a type with the fields that are
/// needed costs a fraction of the instructions and the memory of a [`Value`] that has them all.
pub fn call_host_as<T: DeserializeOwned>(op: &str, args: &Value) -> Result<T, String> {
    let json = call_host_text(op, args)?;
    serde_json::from_str(&json).map_err(|e| format!("decode host response: {e}"))
}

/// [`call_host`] with the response as its JSON text. For the longest ones: a type that borrows its
/// texts from it (`#[serde(borrow)] Cow<str>`) saves an allocation, some 2 500 instructions, for
/// each of them.
pub fn call_host_text(op: &str, args: &Value) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let args_bytes = serde_json::to_vec(args).map_err(|e| format!("encode args: {e}"))?;
        let packed = unsafe {
            host_call(
                op.as_ptr() as i32,
                op.len() as i32,
                args_bytes.as_ptr() as i32,
                args_bytes.len() as i32,
            )
        };
        let bits = packed as u64;
        let status = (bits >> 32) as u32;
        let len = (bits & 0xFFFF_FFFF) as usize;
        let mut buf = vec![0u8; len];
        if len > 0 {
            let copied = unsafe { host_read_result(buf.as_mut_ptr() as i32, len as i32) };
            if copied < 0 || copied as usize != len {
                return Err("host_read_result failed".into());
            }
        }
        if status != HOST_STATUS_OK {
            let msg = String::from_utf8_lossy(&buf).into_owned();
            return Err(msg);
        }
        if buf.is_empty() {
            return Ok("null".into());
        }
        // SAFETY: `buf` is the whole answer, and the ABI promises that it is UTF-8
        // (docs/WASM-PLUGINS.md): the host writes it with `serde_json::to_vec`. It is not checked:
        // that takes a long answer's texts letter by letter, also those the reader skips.
        Ok(unsafe { String::from_utf8_unchecked(buf) })
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (op, args);
        Err("brulion-plugin-sdk host calls are only available on wasm32".into())
    }
}

/// Allocates `len` bytes in guest linear memory for the host to write into.
pub fn alloc_guest(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let mut buf = Vec::<u8>::with_capacity(len as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as i32
}

/// Frees a buffer previously allocated by [`alloc_guest`] or [`leak_bytes`].
pub fn dealloc_guest(ptr: i32, len: i32) {
    if ptr <= 0 || len <= 0 {
        return;
    }
    // SAFETY: `ptr` and `len` originate from `alloc_guest` or `leak_bytes` with exact capacity `len`.
    unsafe {
        let _ = Vec::from_raw_parts(ptr as *mut u8, len as usize, len as usize);
    }
}

/// Moves `bytes` into an exact-sized heap allocation and returns packed `(ptr << 32) | len`.
pub fn leak_bytes(bytes: Vec<u8>) -> i64 {
    let mut boxed = bytes.into_boxed_slice();
    let len = boxed.len() as u32;
    let ptr = boxed.as_mut_ptr() as u32;
    std::mem::forget(boxed);
    ((u64::from(ptr) << 32) | u64::from(len)) as i64
}

/// Reads a slice written by the host into guest linear memory.
///
/// # Safety
/// `ptr` and `len` must point to a valid UTF-8/byte slice allocated via `brulion_alloc`.
pub unsafe fn read_guest_slice<'a>(ptr: i32, len: i32) -> &'a [u8] {
    if ptr <= 0 || len <= 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) }
}
