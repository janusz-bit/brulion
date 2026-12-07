//! The plain search of `string.find` (`find(s, p, init, true)`), linear in the text and the
//! pattern. Luau's own is O(n·m) in one C call the time limit cannot interrupt (the C++ build
//! patches Luau to call its interrupt every 4096 candidates; here the search is as fast as it can
//! be and the loop around it is interrupted).

/// The first position of `needle` in `hay` (an empty needle is found at 0).
pub fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > hay.len() {
        return None;
    }
    // Knuth–Morris–Pratt.
    let mut fail = vec![0usize; needle.len()];
    let mut k = 0;
    for i in 1..needle.len() {
        while k > 0 && needle[i] != needle[k] {
            k = fail[k - 1];
        }
        if needle[i] == needle[k] {
            k += 1;
        }
        fail[i] = k;
    }
    let mut matched = 0;
    for (i, &b) in hay.iter().enumerate() {
        while matched > 0 && b != needle[matched] {
            matched = fail[matched - 1];
        }
        if b == needle[matched] {
            matched += 1;
            if matched == needle.len() {
                return Some(i + 1 - needle.len());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::find;

    #[test]
    fn finds_the_first_occurrence() {
        assert_eq!(find(b"abcabc", b"cab"), Some(2));
        assert_eq!(find(b"abc", b""), Some(0));
        assert_eq!(find(b"abc", b"abcd"), None);
        assert_eq!(find("zażółć gęślą".as_bytes(), "gęś".as_bytes()), Some(11));
        assert_eq!(find(b"aaaaaaaab", b"aaab"), Some(5));
        assert_eq!(find(b"aab", b"b"), Some(2));
    }

    #[test]
    fn long_texts_take_linear_time() {
        let hay = vec![b'a'; 2_000_000];
        let mut needle = vec![b'a'; 20_000];
        needle.push(b'b');
        assert_eq!(find(&hay, &needle), None);
    }
}
