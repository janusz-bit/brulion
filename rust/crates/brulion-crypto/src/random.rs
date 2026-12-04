//! Randomness (C++ `crypto/random.h`).

/// Fills its argument with random bytes. Functions that need randomness take one, so tests can
/// pass a fixed sequence; `None` means [`system_random`].
pub type RandomSource<'a> = &'a mut dyn FnMut(&mut [u8]);

/// Fills `out` from the system's cryptographically secure generator (`getrandom`, `arc4random`,
/// `ProcessPrng`, `crypto.getRandomValues()` in the browser), as `QRandomGenerator::system()`.
///
/// # Panics
/// When the system has no generator to give (which `QRandomGenerator::system()` treats as fatal
/// too): secrets must never come from a weak source.
pub fn system_random(out: &mut [u8]) {
    getrandom::fill(out).expect("the system's random generator failed");
}

/// `size` random bytes from `source` (`None`: [`system_random`]).
pub fn random_bytes(size: usize, source: Option<RandomSource<'_>>) -> Vec<u8> {
    let mut out = vec![0; size];
    if size > 0 {
        match source {
            Some(fill) => fill(&mut out),
            None => system_random(&mut out),
        }
    }
    out
}
