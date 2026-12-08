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
                    let kg = if parsed.unit == "lb" {
                        parsed.weight * KG_PER_LB
                    } else {
                        parsed.weight
                    };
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

        let mut days: Vec<WeightDay> = Vec::new();
        for e in &entries {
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

        self.revision = rev;
        self.unit = default_unit.to_string();
        self.entries = entries;
        self.days = days;
        Ok((&self.entries, &self.days))
    }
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
