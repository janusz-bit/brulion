//! The differential test of `HostAddress`: every text of `qt_hostaddress.txt` (written by
//! `oracle/generate.py` from what Qt 6.12's `QHostAddress` itself answered) must give Qt's
//! protocol, text, loopback and IPv4 answer.

use brulion_tailscale::{HostAddress, Protocol};

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn every_address_as_qt_reads_it() {
    let mut failures = Vec::new();
    let mut checked = 0;
    for line in include_str!("qt_hostaddress.txt").lines() {
        let (input, expected) = line.split_once('\t').expect("a tab");
        let text = String::from_utf8(unhex(input)).expect("UTF-8");
        let a = HostAddress::parse(&text);
        let ours = if a.is_null() {
            "NULL".to_owned()
        } else {
            let v4 = a.to_ipv4_address();
            format!(
                "{} {} {} {} {}",
                if a.protocol() == Protocol::IPv4 { 4 } else { 6 },
                a,
                u8::from(a.is_loopback()),
                u8::from(v4.is_some()),
                v4.unwrap_or(0)
            )
        };
        // (Qt's toIPv4Address() returns its stored 0 when it is no IPv4: the same number.)
        if ours != expected {
            failures.push(format!("{text:?}: qt {expected:?}, ours {ours:?}"));
        }
        checked += 1;
    }
    assert!(checked > 300);
    assert!(
        failures.is_empty(),
        "{} of {checked} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
