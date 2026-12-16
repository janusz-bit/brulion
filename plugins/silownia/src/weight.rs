//! Body weight log reading, Hacker's Diet exponential trend smoothing, and summary calculations.

use brulion_plugin_sdk::prelude::*;

use crate::i18n::Written;
use crate::parser::{format_weighing, parse_weighing};
use crate::util::{FastSet, KG_PER_LB, add_days_iso, days_between_iso};

#[derive(Debug, Clone)]
pub struct Weighing {
    pub date: String,
    pub block_ref: String,
    pub line: i64,
    pub text: String,
    pub weight: f64,
    pub unit: String,
    pub kg: f64,
    pub fat: Option<f64>,
    pub notes: String,
}

#[derive(Debug, Clone)]
pub struct WeightDay {
    pub date: String,
    pub kg: f64,
    pub fat: Option<f64>,
    pub trend: f64,
}

#[derive(Debug, Default)]
pub struct WeightSummary {
    pub last: Option<WeightDay>,
    pub trend: Option<f64>,
    pub change7: Option<f64>,
    pub change30: Option<f64>,
    pub fat: Option<f64>,
}

pub struct WeightCache {
    revision: i64,
    unit: String,
    entries: Vec<Weighing>,
    days: Vec<WeightDay>,
}

impl Default for WeightCache {
    fn default() -> Self {
        Self {
            revision: -1,
            unit: String::new(),
            entries: Vec::new(),
            days: Vec::new(),
        }
    }
}

impl WeightCache {
    pub fn get(&mut self, default_unit: &str) -> Result<(&[Weighing], &[WeightDay]), String> {
        let rev = brulion::revision()?;
        if self.revision == rev && self.unit == default_unit {
            return Ok((&self.entries, &self.days));
        }

        let mut entries: Vec<Weighing> = Vec::new();
        let mut seen: FastSet<String> = FastSet::default();
        for tag in ["waga", "weight"] {
            for block in brulion::blocks(json!({ "tag": tag, "journal": true }))? {
                let Some(date) = block.get("date").and_then(Value::as_str) else {
                    continue;
                };
                let Some(block_ref) = block.get("ref").and_then(Value::as_str) else {
                    continue;
                };
                if !seen.insert(block_ref.to_string()) {
                    continue;
                }
                let text = block.get("text").and_then(Value::as_str).unwrap_or("");
                if let Some(parsed) = parse_weighing(text, default_unit) {
                    let kg = to_kg(parsed.weight, &parsed.unit);
                    let line = block.get("line").and_then(Value::as_i64).unwrap_or(0);
                    entries.push(Weighing {
                        date: date.to_string(),
                        block_ref: block_ref.to_string(),
                        line,
                        text: text.to_string(),
                        weight: parsed.weight,
                        unit: parsed.unit,
                        kg,
                        fat: parsed.fat,
                        notes: parsed.notes,
                    });
                }
            }
        }

        entries.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.line.cmp(&b.line)));

        let days = trend_days(&entries)?;

        self.revision = rev;
        self.unit = default_unit.to_string();
        self.entries = entries;
        self.days = days;
        Ok((&self.entries, &self.days))
    }
}

fn to_kg(weight: f64, unit: &str) -> f64 {
    if unit == "lb" {
        weight * KG_PER_LB
    } else {
        weight
    }
}

/// One day per date (the day's last weighing wins; its last body-fat reading is kept) with the
/// Hacker's Diet trend: `trend += (1 - 0.9^gap) * (kg - trend)`, `gap` in days (at least 1).
/// `entries` must be sorted by date and line.
fn trend_days(entries: &[Weighing]) -> Result<Vec<WeightDay>, String> {
    let mut days: Vec<WeightDay> = Vec::new();
    for e in entries {
        if let Some(last) = days.last_mut()
            && last.date == e.date
        {
            last.kg = e.kg;
            if e.fat.is_some() {
                last.fat = e.fat;
            }
        } else {
            days.push(WeightDay {
                date: e.date.clone(),
                kg: e.kg,
                fat: e.fat,
                trend: e.kg,
            });
        }
    }

    for i in 1..days.len() {
        let gap = days_between_iso(&days[i - 1].date, &days[i].date)?.max(1);
        let prev_trend = days[i - 1].trend;
        let kg = days[i].kg;
        days[i].trend = prev_trend + (1.0 - 0.9_f64.powi(gap as i32)) * (kg - prev_trend);
    }
    Ok(days)
}

pub fn day_on_or_before<'a>(days: &'a [WeightDay], date: &str) -> Option<&'a WeightDay> {
    if days.is_empty() {
        return None;
    }
    let idx = days.partition_point(|d| d.date.as_str() <= date);
    if idx == 0 { None } else { Some(&days[idx - 1]) }
}

pub fn body_weight_on(days: &[WeightDay], date: &str) -> Option<f64> {
    day_on_or_before(days, date)
        .or_else(|| days.first())
        .map(|d| d.kg)
}

pub fn weight_summary(days: &[WeightDay]) -> Result<WeightSummary, String> {
    let Some(last) = days.last() else {
        return Ok(WeightSummary::default());
    };
    let change = |n: i64| -> Result<Option<f64>, String> {
        let cutoff = add_days_iso(&last.date, -n)?;
        let before = day_on_or_before(days, &cutoff);
        Ok(match before {
            Some(b) if b.date != last.date => Some(last.trend - b.trend),
            _ => None,
        })
    };
    let mut fat = None;
    for day in days.iter().rev() {
        if day.fat.is_some() {
            fat = day.fat;
            break;
        }
    }
    Ok(WeightSummary {
        last: Some(last.clone()),
        trend: Some(last.trend),
        change7: change(7)?,
        change30: change(30)?,
        fat,
    })
}

pub fn write_weighing(
    date: &str,
    weight: f64,
    weight_unit: &str,
    fat: Option<f64>,
    notes: &str,
    w: &Written,
    comma: bool,
) -> Result<String, String> {
    let line = format_weighing(weight, weight_unit, fat, notes, None, w, comma);
    brulion::append_to_journal(date, &format!("- {line}"))?;
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weighing(date: &str, line: i64, weight: f64, unit: &str, fat: Option<f64>) -> Weighing {
        Weighing {
            date: date.into(),
            block_ref: format!("{date}#{line}"),
            line,
            text: String::new(),
            weight,
            unit: unit.into(),
            kg: to_kg(weight, unit),
            fat,
            notes: String::new(),
        }
    }

    fn day(date: &str, kg: f64, trend: f64, fat: Option<f64>) -> WeightDay {
        WeightDay {
            date: date.into(),
            kg,
            fat,
            trend,
        }
    }

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn pounds_become_kilograms() {
        assert_eq!(to_kg(80.0, "kg"), 80.0);
        assert!(approx(to_kg(181.0, "lb"), 181.0 * 0.453_592_37));
        assert!(approx(to_kg(1.0, "lb"), KG_PER_LB));
        // Anything but "lb" is kilograms.
        assert_eq!(to_kg(80.0, "LB"), 80.0);
        assert_eq!(to_kg(80.0, ""), 80.0);
    }

    #[test]
    fn trend_follows_the_hackers_diet() {
        let days = trend_days(&[
            weighing("2026-11-01", 0, 80.0, "kg", None),
            weighing("2026-11-02", 0, 81.0, "kg", None),
            weighing("2026-11-05", 0, 79.0, "kg", None),
        ])
        .unwrap();
        assert_eq!(days.len(), 3);
        assert_eq!(days[0].trend, 80.0);
        // One day: 10 % of the way.
        assert!(approx(days[1].trend, 80.1));
        // Three days: 1 - 0.9^3 = 27.1 % of the way.
        assert!(approx(days[2].trend, 80.1 + 0.271 * (79.0 - 80.1)));
    }

    #[test]
    fn several_weighings_a_day_make_one_day() {
        let days = trend_days(&[
            weighing("2026-11-01", 1, 80.0, "kg", Some(20.0)),
            weighing("2026-11-01", 2, 79.5, "kg", None),
            weighing("2026-11-02", 0, 180.0, "lb", Some(19.0)),
            weighing("2026-11-02", 1, 181.0, "lb", Some(18.5)),
        ])
        .unwrap();
        assert_eq!(days.len(), 2);
        // The last weighing wins, but a reading without fat keeps the day's earlier fat.
        assert_eq!(days[0].kg, 79.5);
        assert_eq!(
            days[0].trend, 80.0,
            "the first entry's weight seeds the trend"
        );
        assert_eq!(days[0].fat, Some(20.0));
        assert!(approx(days[1].kg, 181.0 * KG_PER_LB));
        assert_eq!(days[1].fat, Some(18.5));
    }

    #[test]
    fn trend_edge_cases() {
        assert!(trend_days(&[]).unwrap().is_empty());
        let one = trend_days(&[weighing("2028-02-29", 0, 70.0, "kg", None)]).unwrap();
        assert_eq!(one[0].trend, 70.0);
        // A gap across the leap day counts real days; a backwards gap counts as one day.
        let leap = trend_days(&[
            weighing("2028-02-28", 0, 70.0, "kg", None),
            weighing("2028-03-01", 0, 80.0, "kg", None),
        ])
        .unwrap();
        assert!(approx(leap[1].trend, 70.0 + 0.19 * 10.0));
        let back = trend_days(&[
            weighing("2026-11-05", 0, 70.0, "kg", None),
            weighing("2026-11-01", 0, 80.0, "kg", None),
        ])
        .unwrap();
        assert!(approx(back[1].trend, 71.0));
        // A long gap jumps nearly all the way.
        let long = trend_days(&[
            weighing("2020-01-01", 0, 70.0, "kg", None),
            weighing("2026-01-01", 0, 90.0, "kg", None),
        ])
        .unwrap();
        assert!(approx(long[1].trend, 90.0));
        // An invalid date needs the host (absent natively): an error, not a panic.
        assert!(
            trend_days(&[
                weighing("2026-11-01", 0, 70.0, "kg", None),
                weighing("2026-02-30", 0, 70.0, "kg", None),
            ])
            .is_err()
        );
    }

    #[test]
    fn day_lookup_on_or_before() {
        let days = vec![
            day("2026-11-01", 80.0, 80.0, None),
            day("2026-11-05", 79.0, 79.5, None),
            day("2026-11-09", 78.0, 79.0, None),
        ];
        assert!(day_on_or_before(&days, "2026-10-31").is_none());
        assert_eq!(day_on_or_before(&days, "2026-11-01").unwrap().kg, 80.0);
        assert_eq!(day_on_or_before(&days, "2026-11-04").unwrap().kg, 80.0);
        assert_eq!(day_on_or_before(&days, "2026-11-05").unwrap().kg, 79.0);
        assert_eq!(day_on_or_before(&days, "2030-01-01").unwrap().kg, 78.0);
        assert!(day_on_or_before(&[], "2026-11-01").is_none());

        // Before the first weighing the first one stands in.
        assert_eq!(body_weight_on(&days, "2026-10-01"), Some(80.0));
        assert_eq!(body_weight_on(&days, "2026-11-06"), Some(79.0));
        assert_eq!(body_weight_on(&[], "2026-11-06"), None);
    }

    #[test]
    fn summary_changes_and_latest_fat() {
        let s = weight_summary(&[]).unwrap();
        assert!(s.last.is_none() && s.trend.is_none() && s.change7.is_none());
        assert!(s.change30.is_none() && s.fat.is_none());

        let days = vec![
            day("2026-10-01", 85.0, 85.0, Some(22.0)),
            day("2026-11-01", 82.0, 83.0, Some(21.0)),
            day("2026-11-03", 81.0, 82.0, None),
            day("2026-11-10", 80.0, 81.0, None),
        ];
        let s = weight_summary(&days).unwrap();
        assert_eq!(s.last.as_ref().unwrap().date, "2026-11-10");
        assert_eq!(s.trend, Some(81.0));
        // 7 days back is 2026-11-03 itself; 30 days back falls on 2026-10-01's reading.
        assert!(approx(s.change7.unwrap(), -1.0));
        assert!(approx(s.change30.unwrap(), -4.0));
        assert_eq!(s.fat, Some(21.0));

        // A single day has no change to show.
        let s = weight_summary(&days[..1]).unwrap();
        assert_eq!(s.change7, None);
        assert_eq!(s.change30, None);
        assert_eq!(s.fat, Some(22.0));

        // Nothing old enough: no change.
        let s = weight_summary(&days[2..]).unwrap();
        assert!(approx(s.change7.unwrap(), -1.0));
        assert_eq!(s.change30, None);
        assert_eq!(s.fat, None);
    }

    #[test]
    fn logged_lines_parse_into_kilograms() {
        let p = parse_weighing("181 lb 18,5 % rano #waga", "kg").unwrap();
        assert!(approx(to_kg(p.weight, &p.unit), 181.0 * KG_PER_LB));
        let p = parse_weighing("82,5 #weight", "kg").unwrap();
        assert_eq!(to_kg(p.weight, &p.unit), 82.5);
        let p = parse_weighing("82,5 #weight", "lb").unwrap();
        assert!(approx(to_kg(p.weight, &p.unit), 82.5 * KG_PER_LB));
    }
}
