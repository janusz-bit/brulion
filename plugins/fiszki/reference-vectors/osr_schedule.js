// SPDX-License-Identifier: MIT
// Verbatim port of obsidian-spaced-repetition main: src/scheduling/algorithms/osr/note-scheduling.ts
// (osrSchedule) and DueDateHistogram.findLeastUsedIntervalOverRange, to print Rust test rows.
const TICKS_PER_DAY = 24 * 3600 * 1000;
const RR = { Easy: 0, Good: 1, Hard: 2, Again: 3 };
class DueDateHistogram {
  constructor(entries) { this.dueDatesMap = new Map(entries); }
  hasEntryForDays(d) { return this.dueDatesMap.has(d); }
  findLeastUsedIntervalOverRange(originalInterval, fuzz) {
    if (!this.hasEntryForDays(originalInterval)) return originalInterval;
    let interval = originalInterval;
    outer: for (let i = 1; i <= fuzz; i++) {
      for (const ivl of [originalInterval - i, originalInterval + i]) {
        if (!this.hasEntryForDays(ivl)) { interval = ivl; break outer; }
        if (this.dueDatesMap.get(ivl) < this.dueDatesMap.get(interval)) interval = ivl;
      }
    }
    return interval;
  }
}
function osrSchedule(response, originalInterval, ease, delayedBeforeReview, settings, dueDateHistogram) {
  const delayedBeforeReviewDays = Math.max(0, Math.floor(delayedBeforeReview / TICKS_PER_DAY));
  let interval = Math.max(1, originalInterval);
  if (response === RR.Easy) { ease += 20; interval = ((interval + delayedBeforeReviewDays) * ease) / 100; interval *= settings.easyBonus; }
  else if (response === RR.Good) { interval = ((interval + delayedBeforeReviewDays / 2) * ease) / 100; }
  else if (response === RR.Hard) { ease = Math.max(130, ease - 20); interval = Math.max(1, (interval + delayedBeforeReviewDays / 4) * settings.lapsesIntervalChange); }
  else if (response === RR.Again) { ease = Math.max(130, ease - 20); interval = 0; }
  if (settings.loadBalance && dueDateHistogram !== undefined) {
    interval = Math.round(interval);
    if (interval > 7) {
      let fuzz;
      if (interval <= 21) fuzz = 1;
      else if (interval <= 180) fuzz = Math.min(3, Math.floor(interval * 0.05));
      else fuzz = Math.min(7, Math.floor(interval * 0.025));
      interval = dueDateHistogram.findLeastUsedIntervalOverRange(interval, fuzz);
    }
  }
  interval = Math.min(interval, settings.maximumInterval);
  interval = Math.round(interval * 10) / 10;
  return { interval, ease };
}
const resp = { 4: RR.Easy, 3: RR.Good, 2: RR.Hard };
const f = (x) => (Number.isInteger(x) ? x.toFixed(1) : String(x));
function row(name, g, ivl, ease, late, o, hist) {
  const settings = { easyBonus: o.eb ?? 1.3, lapsesIntervalChange: o.lic ?? 0.5, maximumInterval: o.max ?? 36525, loadBalance: o.lb ?? true };
  const h = hist === null ? undefined : new DueDateHistogram(hist);
  const r = osrSchedule(resp[g], ivl, ease, late * TICKS_PER_DAY, settings, h);
  const hs = hist === null ? "None" : `Some(&[${hist.map(([k, v]) => `(${k}, ${v})`).join(", ")}])`;
  console.log(`    O { name: "${name}", g: ${g}, ivl: ${f(ivl)}, ease: ${f(ease)}, late: ${f(late)}, easy_bonus: ${f(settings.easyBonus)}, lic: ${f(settings.lapsesIntervalChange)}, max: ${settings.maximumInterval}, lb: ${settings.loadBalance}, hist: ${hs}, out_ivl: ${f(r.interval)}, out_ease: ${f(r.ease)} },`);
}
for (const g of [2, 3, 4]) {
  row(`plain_g${g}`, g, 10, 250, 0, { lb: false }, null);
  row(`late_5_7_days_g${g}`, g, 10, 250, 5.7, { lb: false }, null);
  row(`early_review_g${g}`, g, 10, 250, -3, { lb: false }, null);
  row(`zero_interval_g${g}`, g, 0, 250, 0, { lb: false }, null);
  row(`odd_ease_g${g}`, g, 3.3, 137, 2, { eb: 1.7, lic: 0.3 }, null);
  row(`capped_g${g}`, g, 500, 300, 0, { max: 365 }, []);
}
row("hard_ease_floor_from_140", 2, 10, 140, 0, {}, null);
row("hard_ease_floor_at_130", 2, 10, 130, 0, {}, null);
row("hard_interval_floor_1", 2, 1, 250, 0, { lic: 0.1 }, null);
row("rounding_to_tenths", 3, 1.37, 250, 0, { lb: false }, null);
row("rounding_to_tenths_half_up", 3, 1.14, 250, 0, { lb: false }, null);
// load balancing
row("lb_empty_histogram", 3, 10, 250, 0, {}, []);
row("lb_no_fuzz_at_7", 3, 2.8, 250, 0, {}, [[7, 5]]);
row("lb_target_free", 3, 10, 250, 0, {}, [[24, 3], [26, 1]]);
row("lb_minus_one_free", 3, 10, 250, 0, {}, [[25, 9], [26, 1]]);
row("lb_plus_one_free", 3, 10, 250, 0, {}, [[25, 9], [24, 1], [22, 0]]);
row("lb_pick_lowest_minus", 3, 10, 250, 0, {}, [[22, 9], [23, 1], [24, 3], [25, 5], [26, 2], [27, 4], [28, 9]]);
row("lb_pick_lowest_plus", 3, 10, 250, 0, {}, [[22, 9], [23, 7], [24, 3], [25, 5], [26, 4], [27, 6], [28, 1]]);
row("lb_tie_keeps_earlier", 3, 10, 250, 0, {}, [[22, 2], [23, 2], [24, 2], [25, 2], [26, 2], [27, 2], [28, 2]]);
row("lb_zero_bucket_wins", 3, 10, 250, 0, {}, [[22, 5], [23, 5], [24, 0], [25, 5], [26, 0], [27, 5], [28, 5]]);
row("lb_saturated_buckets", 3, 10, 250, 0, {}, [[22, 9007199254740991], [23, 9007199254740991], [24, 9007199254740991], [25, 9007199254740991], [26, 9007199254740990], [27, 9007199254740991], [28, 9007199254740991]]);
row("lb_window_8_is_1", 3, 3.2, 250, 0, {}, [[7, 9], [8, 9], [9, 1]]);
row("lb_window_21_is_1", 3, 8.4, 250, 0, {}, [[19, 0], [20, 3], [21, 9], [22, 1], [23, 0]]);
row("lb_window_22_is_1", 3, 8.8, 250, 0, {}, [[20, 0], [21, 3], [22, 9], [23, 1], [24, 0]]);
row("lb_window_40_is_2", 3, 16, 250, 0, {}, [[37, 0], [38, 3], [39, 4], [40, 9], [41, 5], [42, 1], [43, 0]]);
row("lb_window_180_is_3", 3, 72, 250, 0, {}, [[176, 0], [177, 2], [178, 3], [179, 4], [180, 9], [181, 5], [182, 6], [183, 7], [184, 0]]);
row("lb_window_181_is_4", 3, 72.4, 250, 0, {}, [[176, 0], [177, 2], [178, 3], [179, 4], [180, 9], [181, 9], [182, 6], [183, 7], [184, 5], [185, 1], [186, 0]]);
row("lb_window_400_is_7", 3, 160, 250, 0, {}, [[392, 0], [393, 1], [394, 3], [395, 3], [396, 3], [397, 3], [398, 3], [399, 3], [400, 9], [401, 3], [402, 3], [403, 3], [404, 3], [405, 3], [406, 3], [407, 2], [408, 0]]);
row("lb_window_capped_at_7", 3, 1000, 250, 0, {}, Array.from({ length: 41 }, (_, k) => [2480 + k, k === 0 ? 0 : 5]));
row("lb_free_day_stops_search", 3, 16, 250, 0, {}, [[40, 9], [41, 1], [38, 0], [42, 0]]);
row("lb_free_plus_day_stops_search", 3, 72, 250, 0, {}, [[180, 9], [179, 5], [177, 0], [183, 0]]);
row("lb_off_ignores_histogram", 3, 10, 250, 0, { lb: false }, [[25, 9]]);
