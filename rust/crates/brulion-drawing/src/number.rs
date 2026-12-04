//! Numbers as the scene and the SVG write them (`QString::number(v, 'f', n)` and its trimming).

/// The exact decimal digits of `|v|` and the decimal point's place (0.digits × 10^decpt).
fn exact_digits(v: f64) -> (Vec<u8>, i32) {
    let text = format!("{:.800e}", v.abs());
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let mut digits: Vec<u8> = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|d| d - b'0')
        .collect();
    while digits.len() > 1 && digits.last() == Some(&0) {
        digits.pop();
    }
    (digits, exponent.parse::<i32>().unwrap_or(0) + 1)
}

/// `QString::number(v, 'f', precision)`: an exact tie rounded away from zero; a negative value
/// keeps its sign when it rounds to zero ("-0", "-0.00").
pub(crate) fn number_f(v: f64, precision: usize) -> String {
    // The fast path: Rust's formatting is exact but breaks a tie to even; a tie (the exact value
    // ends with a 5 right after the kept digits) takes the exact path below.
    if v.is_finite() && v.abs() < 1e15 && precision <= 20 {
        let v = if v == 0.0 { 0.0 } else { v };
        let exact = format!("{:.60}", v.abs());
        let fraction = exact.split_once('.').map_or("", |(_, f)| f).as_bytes();
        let tie = fraction.len() > precision
            && fraction[precision] == b'5'
            && fraction[precision + 1..].iter().all(|&b| b == b'0');
        if !tie {
            return format!("{v:.precision$}");
        }
    }
    number_f_exact(v, precision)
}

fn number_f_exact(v: f64, precision: usize) -> String {
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".into()
        } else if v < 0.0 {
            "-inf".into()
        } else {
            "inf".into()
        };
    }
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    let (digits, decpt) = if v == 0.0 {
        (vec![0], 1)
    } else {
        exact_digits(v)
    };
    let mut all: Vec<u8> = Vec::new();
    let mut point = decpt;
    if decpt <= 0 {
        all.extend(std::iter::repeat_n(0, (1 - decpt) as usize));
        point = 1;
    }
    all.extend(&digits);
    let keep = point as usize + precision;
    while all.len() < keep {
        all.push(0);
    }
    let up = all.len() > keep && all[keep] >= 5;
    all.truncate(keep);
    let mut longer = false;
    if up {
        let mut i = keep;
        loop {
            if i == 0 {
                all.insert(0, 1);
                longer = true;
                break;
            }
            i -= 1;
            if all[i] == 9 {
                all[i] = 0;
            } else {
                all[i] += 1;
                break;
            }
        }
    }
    let point = point as usize + usize::from(longer);
    let text = |d: &[u8]| d.iter().map(|x| char::from(b'0' + x)).collect::<String>();
    out += &text(&all[..point]);
    if precision > 0 {
        out.push('.');
        out += &text(&all[point..]);
    }
    out
}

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
