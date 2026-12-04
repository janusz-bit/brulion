//! `QHostAddress` as Qt 6.12 reads and writes an address — `qhostaddress.cpp` and
//! `qipaddress.cpp` ported step by step, quirks included, so that what tailscaled says and what a
//! peer's address is are judged as the C++ judges them:
//!
//! * the text is `QString::simplified()` first (" 100.64.0.7 " is an address);
//! * IPv4 is read as `inet_aton` reads it: one to four parts, each decimal, octal (`010`) or hex
//!   (`0x7f`), the last part filling the remaining bytes ("1" is 0.0.0.1, "1.65536" 1.1.0.0),
//!   white space and a `+` before a part allowed;
//! * IPv6 takes a scope after its last `%`, an IPv4 tail only at its end, and writes itself in
//!   Qt's RFC 5952 form (`::ffff:1.2.3.4` and `::1.2.3.4` with their IPv4 tails);
//! * an IPv4-mapped IPv6 address (and `::`) also answers [`HostAddress::to_ipv4_address`], and is
//!   loopback when its IPv4 address is.
//!
//! Checked against Qt itself: `tests/qt_hostaddress.txt` (from the Qt oracle,
//! `tests/oracle/hostaddress.py`).

use crate::{simplified, strntoull};
use std::fmt;

/// The network layer of an address (`QAbstractSocket::NetworkLayerProtocol`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Protocol {
    /// No address (`QHostAddress::isNull()`).
    #[default]
    Unknown,
    IPv4,
    IPv6,
}

/// An IPv4 or IPv6 address (`QHostAddress`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct HostAddress {
    protocol: Protocol,
    /// The IPv4 address; for IPv6 the mapped IPv4 address, else 0.
    a: u32,
    /// The IPv6 address; for IPv4 its mapped form (`::ffff:a`, `::` for 0.0.0.0).
    a6: [u8; 16],
    scope_id: String,
}

impl HostAddress {
    /// The address `text` names (`QHostAddress(const QString &)`); a null address when it names
    /// none.
    pub fn parse(text: &str) -> Self {
        let a = simplified(text);
        if a.is_empty() {
            return Self::default();
        }
        if a.contains(':') {
            let (address, scope) = match a.rfind('%') {
                Some(at) => (&a[..at], &a[at + 1..]),
                None => (a.as_str(), ""),
            };
            if let Some(a6) = parse_ip6(address) {
                let mut out = Self::from_ipv6(a6);
                out.scope_id = scope.to_owned();
                return out;
            }
        }
        match parse_ip4(&a) {
            Some(v4) => Self::from_ipv4(v4),
            None => Self::default(),
        }
    }

    /// An IPv4 address (`QHostAddress(quint32)`).
    pub fn from_ipv4(a: u32) -> Self {
        let mut a6 = [0u8; 16];
        if a != 0 {
            a6[10] = 0xff;
            a6[11] = 0xff;
            a6[12..].copy_from_slice(&a.to_be_bytes());
        }
        Self {
            protocol: Protocol::IPv4,
            a,
            a6,
            scope_id: String::new(),
        }
    }

    /// An IPv6 address (`QHostAddress(const quint8 *)`).
    pub fn from_ipv6(a6: [u8; 16]) -> Self {
        Self {
            protocol: Protocol::IPv6,
            a: mapped_ipv4(&a6).unwrap_or(0),
            a6,
            scope_id: String::new(),
        }
    }

    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    pub fn is_null(&self) -> bool {
        self.protocol == Protocol::Unknown
    }

    pub fn scope_id(&self) -> &str {
        &self.scope_id
    }

    /// The IPv6 bytes (an IPv4 address in its mapped form).
    pub fn to_ipv6_address(&self) -> [u8; 16] {
        self.a6
    }

    /// `QHostAddress::toIPv4Address(&ok)`: the IPv4 address of an IPv4 address, of an
    /// IPv4-mapped IPv6 address, and 0 for `::`; `None` for any other.
    pub fn to_ipv4_address(&self) -> Option<u32> {
        let ok = self.protocol == Protocol::IPv4
            || (self.protocol == Protocol::IPv6 && mapped_ipv4(&self.a6).is_some());
        ok.then_some(self.a)
    }

    /// `QHostAddress::isLoopback()`: 127.0.0.0/8 (also mapped) or `::1`.
    pub fn is_loopback(&self) -> bool {
        if self.a != 0 {
            return self.a & 0xff00_0000 == 0x7f00_0000;
        }
        let high = u64::from_be_bytes(self.a6[..8].try_into().unwrap_or_default());
        let low = u64::from_be_bytes(self.a6[8..].try_into().unwrap_or_default());
        high == 0 && low == 1
    }

    /// `QHostAddress::isInSubnet(subnet, netmask)`: the first `netmask` bits are `subnet`'s (of
    /// the same protocol).
    pub fn is_in_subnet(&self, subnet: &HostAddress, netmask: i32) -> bool {
        if subnet.protocol != self.protocol || netmask < 0 {
            return false;
        }
        let (ip, net, netmask): (Vec<u8>, Vec<u8>, usize) = match self.protocol {
            Protocol::IPv4 => (
                self.a.to_be_bytes().to_vec(),
                subnet.a.to_be_bytes().to_vec(),
                netmask.min(32) as usize,
            ),
            Protocol::IPv6 => (
                self.a6.to_vec(),
                subnet.a6.to_vec(),
                netmask.min(128) as usize,
            ),
            Protocol::Unknown => return false,
        };
        if netmask >= 8 && ip[..netmask / 8] != net[..netmask / 8] {
            return false;
        }
        if netmask & 7 == 0 {
            return true;
        }
        let bytemask = (256u16 - (1u16 << (8 - (netmask & 7)))) as u8;
        ip[netmask / 8] & bytemask == net[netmask / 8] & bytemask
    }
}

/// `QHostAddress::toString()`: dotted IPv4, Qt's RFC 5952 IPv6 with its scope, "" for none.
impl fmt::Display for HostAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.protocol {
            Protocol::Unknown => Ok(()),
            Protocol::IPv4 => f.write_str(&ipv4_to_string(self.a)),
            Protocol::IPv6 => {
                f.write_str(&ipv6_to_string(&self.a6))?;
                if !self.scope_id.is_empty() {
                    write!(f, "%{}", self.scope_id)?;
                }
                Ok(())
            }
        }
    }
}

/// `convertToIpv4()` with `ConvertV4MappedToIPv4 | ConvertUnspecifiedAddress`.
fn mapped_ipv4(a6: &[u8; 16]) -> Option<u32> {
    if a6[..8].iter().any(|&b| b != 0) {
        return None;
    }
    let mid = u32::from_be_bytes([a6[8], a6[9], a6[10], a6[11]]);
    let low = u32::from_be_bytes([a6[12], a6[13], a6[14], a6[15]]);
    match (mid, low) {
        (0xffff, _) => Some(low),
        (0, 0) => Some(0),
        _ => None,
    }
}

fn ipv4_to_string(a: u32) -> String {
    let [b0, b1, b2, b3] = a.to_be_bytes();
    format!("{b0}.{b1}.{b2}.{b3}")
}

/// `QIPAddressUtils::toString(IPv6Address)`.
fn ipv6_to_string(a: &[u8; 16]) -> String {
    let mut embedded_ip4 = false;
    if a[..10].iter().all(|&b| b == 0) {
        if a[10] == 0xff && a[11] == 0xff {
            embedded_ip4 = true;
        } else if a[10] == 0 && a[11] == 0 {
            if a[12] != 0 || a[13] != 0 || a[14] != 0 {
                embedded_ip4 = true;
            } else if a[15] == 0 {
                return "::".to_owned();
            }
        }
    }
    // The longest run of zero words (in octets), the first of equals.
    let mut zero_run_length = 0;
    let mut zero_run_offset = 0;
    let mut i = 0;
    while i < 16 {
        if a[i] == 0 && a[i + 1] == 0 {
            let mut j = i;
            while j < 16 && a[j] == 0 && a[j + 1] == 0 {
                j += 2;
            }
            if j - i > zero_run_length {
                zero_run_length = j - i;
                zero_run_offset = i;
                i = j;
            }
        }
        i += 2;
    }
    let mut out = String::new();
    let zero_run_offset = if zero_run_length < 4 {
        usize::MAX
    } else {
        if zero_run_offset == 0 {
            out.push(':');
        }
        zero_run_offset
    };
    let mut i = 0;
    while i < 16 {
        if i == zero_run_offset {
            out.push(':');
            i += zero_run_length;
            continue;
        }
        if i == 12 && embedded_ip4 {
            out.push_str(&ipv4_to_string(u32::from_be_bytes([
                a[12], a[13], a[14], a[15],
            ])));
            return out;
        }
        out.push_str(&format!("{:x}", u16::from_be_bytes([a[i], a[i + 1]])));
        if i != 14 {
            out.push(':');
        }
        i += 2;
    }
    out
}

/// The text as Qt's parsers see it: ASCII below DEL, then a NUL (C-string scans stop at the first
/// one); `None` for any other character.
fn checked_to_ascii(text: &str) -> Option<Vec<u8>> {
    if text.bytes().any(|b| b >= 0x7f) {
        return None;
    }
    let mut buffer = text.as_bytes().to_vec();
    buffer.push(0);
    Some(buffer)
}

/// The length of the C string at `at`.
fn c_len(buffer: &[u8], at: usize) -> usize {
    buffer[at..]
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(buffer.len() - at)
}

/// `QIPAddressUtils::parseIp4()` (QUrl's and QHostAddress's): one to four parts, each decimal,
/// octal (0…) or hex (0x…), as `inet_aton` reads them ("1" is 0.0.0.1, "0x7f.1" 127.0.0.1); the
/// text must be ASCII below DEL, a NUL ends it.
pub fn parse_ip4(text: &str) -> Option<u32> {
    let buffer = checked_to_ascii(text)?;
    parse_ip4_internal(&buffer, 0, true)
}

/// `parseIp4Internal()`: the C string in `buffer` from `at`.
fn parse_ip4_internal(buffer: &[u8], mut at: usize, accept_leading_zero: bool) -> Option<u32> {
    let stop = at + c_len(buffer, at);
    let mut address: u32 = 0;
    let mut dot_count = 0;
    while dot_count < 4 {
        if !accept_leading_zero
            && buffer[at] == b'0'
            && buffer[at + 1] != b'.'
            && buffer[at + 1] != 0
        {
            return None;
        }
        let (ll, used) = strntoull(&buffer[at..stop], 0)?;
        let x = u32::try_from(ll).ok()?;
        let next = buffer[at + used];
        if next == b'.' || dot_count == 3 {
            if x & !0xff != 0 {
                return None;
            }
            address <<= 8;
        } else if dot_count == 2 {
            if x & !0xffff != 0 {
                return None;
            }
            address <<= 16;
        } else if dot_count == 1 {
            if x & !0xff_ffff != 0 {
                return None;
            }
            address <<= 24;
        }
        address |= x;
        if dot_count == 3 || next == 0 {
            return (next == 0).then_some(address);
        }
        if next != b'.' {
            return None;
        }
        dot_count += 1;
        at += used + 1;
    }
    None
}

/// `QIPAddressUtils::parseIp6()`.
fn parse_ip6(text: &str) -> Option<[u8; 16]> {
    let length = text.encode_utf16().count();
    if length < 2 {
        return None;
    }
    let buffer = checked_to_ascii(text)?;
    let stop = buffer.len(); // (the NUL included, as Qt's buffer.size())
    let scanned = &buffer[..c_len(&buffer, 0)];
    let colon_count = scanned.iter().filter(|&&b| b == b':').count();
    let dot_count = scanned.iter().filter(|&&b| b == b'.').count();
    if dot_count != 0 && dot_count != 3 {
        return None;
    }
    let mut address = [0u8; 16];
    if colon_count == 2 && length == 2 {
        return Some(address); // "::"
    }
    let at = |i: usize| buffer.get(i).copied().unwrap_or(0);
    let mut zero_words_to_fill: i64 =
        if (at(0) == b':' && at(1) == b':') || (at(length - 2) == b':' && at(length - 1) == b':') {
            9 - colon_count as i64
        } else if !(2..=7).contains(&colon_count) {
            return None;
        } else {
            8 - colon_count as i64
        };
    if dot_count != 0 {
        zero_words_to_fill -= 1;
    }
    let mut ptr = 0;
    let mut pos: usize = 0;
    while pos < 15 {
        if at(ptr) == b':' {
            if zero_words_to_fill < 1 {
                return None;
            }
            if pos == 0 || pos == colon_count * 2 {
                if at(ptr) == 0 || at(ptr + 1) != b':' {
                    return None;
                }
                ptr += 1;
            }
            pos += (zero_words_to_fill * 2) as usize;
            zero_words_to_fill = 0;
            ptr += 1;
            continue;
        }
        let (ll, used) = strntoull(&buffer[ptr..stop], 16)?;
        if used > 4 {
            return None;
        }
        let x = ll as u16;
        if at(ptr + used) == b'.' {
            if pos != 12 {
                return None;
            }
            let ip4 = parse_ip4_internal(&buffer, ptr, false)?;
            address[12..].copy_from_slice(&ip4.to_be_bytes());
            return Some(address);
        }
        if pos + 1 >= 16 {
            return None;
        }
        address[pos] = (x >> 8) as u8;
        address[pos + 1] = (x & 0xff) as u8;
        pos += 2;
        if at(ptr + used) == 0 {
            break;
        }
        if at(ptr + used) != b':' {
            return None;
        }
        ptr += used + 1;
    }
    (pos == 16).then_some(address)
}
