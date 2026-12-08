//! Local calendar day numbers (days since 1970-01-01, proleptic Gregorian calendar).
//! No clock, no time zones, so DST and year boundaries change nothing.

const MONTH_DAYS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

#[inline]
pub fn is_leap(y: i64) -> bool {
    (y.rem_euclid(4) == 0 && y.rem_euclid(100) != 0) || y.rem_euclid(400) == 0
}

#[inline]
pub fn days_in_month(y: i64, m: i64) -> i64 {
    if m == 2 && is_leap(y) {
        29
    } else {
        MONTH_DAYS[(m - 1) as usize]
    }
}

/// Days since 1970-01-01 of a valid `(y, m, d)` (proleptic Gregorian calendar).
pub fn from_civil(mut y: i64, m: i64, d: i64) -> i64 {
    if m <= 2 {
        y -= 1;
    }
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9).rem_euclid(12);
    let doy = (153 * mp + 2).div_euclid(5) + d - 1;
    let doe = yoe * 365 + yoe.div_euclid(4) - yoe.div_euclid(100) + doy;
    era * 146_097 + doe - 719_468
}

/// Day number (days since 1970-01-01) -> `(year, month, day)`.
pub fn civil(mut n: i64) -> (i64, i64, i64) {
    n += 719_468;
    let era = n.div_euclid(146_097);
    let doe = n - era * 146_097;
    let yoe = (doe - doe.div_euclid(1460) + doe.div_euclid(36_524) - doe.div_euclid(146_096))
        .div_euclid(365);
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe.div_euclid(4) - yoe.div_euclid(100));
    let mp = (5 * doy + 2).div_euclid(153);
    let d = doy - (153 * mp + 2).div_euclid(5) + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `"YYYY-MM-DD"` -> its day number, `None` for anything else.
pub fn day_of(date: &str) -> Option<i64> {
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    if !b[0..4].iter().all(u8::is_ascii_digit)
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || !b[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let y: i64 = date[0..4].parse().ok()?;
    let m: i64 = date[5..7].parse().ok()?;
    let d: i64 = date[8..10].parse().ok()?;
    if y < 1 || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    Some(from_civil(y, m, d))
}

pub fn date_of(n: i64) -> String {
    let (y, m, d) = civil(n);
    format!("{y:04}-{m:02}-{d:02}")
}

/// 1 = Monday … 7 = Sunday (1970-01-01 was a Thursday).
#[inline]
pub fn weekday_of(n: i64) -> i64 {
    (n + 3).rem_euclid(7) + 1
}

pub fn add_months(n: i64, k: i64) -> i64 {
    let (y, m, d) = civil(n);
    let index = y * 12 + (m - 1) + k;
    let ny = index.div_euclid(12);
    let nm = index.rem_euclid(12) + 1;
    from_civil(ny, nm, d.min(days_in_month(ny, nm)))
}

pub fn add_years(n: i64, k: i64) -> i64 {
    let (y, m, d) = civil(n);
    from_civil(y + k, m, d.min(days_in_month(y + k, m)))
}

pub fn months_between(a: i64, b: i64) -> i64 {
    let (ya, ma, _) = civil(a);
    let (yb, mb, _) = civil(b);
    (yb - ya) * 12 + (mb - ma)
}
