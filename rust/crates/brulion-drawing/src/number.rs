//! Numbers as the scene and the SVG write them (`QString::number(v, 'f', n)`, [`brulion_qt::number_f`],
//! and its trimming).

use brulion_qt::number_f;

/// A number as the SVG and the scene write it: at most `decimals` decimals, no trailing zeros,
/// no exponent, "-0" as "0"; not finite: "0".
pub fn format_number(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return "0".into();
    }
    let mut s = number_f(value, decimals);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s
}
