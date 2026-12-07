//! Interface scale choices (`src/app/ui/uiscale.h`, `uiscale_choices.cpp`).

const STEPS: [f64; 10] = [0.8, 0.9, 1.0, 1.1, 1.15, 1.25, 1.35, 1.5, 1.75, 2.0];

/// The scale "Automatic" picks for a screen whose available height is `screen_height`
/// device-independent pixels: `1.0` up to 1299 px, then `1.15` (1440p), `1.25` (1600p), `1.35`
/// (1800p), `1.5` (2160p), `1.75` beyond.
pub fn auto_interface_scale(screen_height: i32) -> f64 {
    if screen_height < 1300 {
        1.0
    } else if screen_height < 1500 {
        1.15
    } else if screen_height < 1700 {
        1.25
    } else if screen_height < 2000 {
        1.35
    } else if screen_height < 2400 {
        1.5
    } else {
        1.75
    }
}

/// A chosen scale on 5 % steps within `0.8 ..= 2.0`; `0` or less (or NaN) means "Automatic" (`0.0`).
pub fn clean_interface_scale(scale: f64) -> f64 {
    if scale.is_nan() || scale <= 0.0 {
        return 0.0;
    }
    let stepped = (scale * 20.0).round() / 20.0;
    stepped.clamp(0.8, 2.0)
}

/// Effective scale factor for a stored setting (`0.0` uses `automatic`, falling back to `1.0`).
pub fn effective_interface_scale(setting: f64, automatic: f64) -> f64 {
    let chosen = clean_interface_scale(setting);
    if chosen > 0.0 {
        chosen
    } else if automatic > 0.0 {
        automatic
    } else {
        1.0
    }
}

/// Next larger (`steps > 0`) or smaller (`steps < 0`) zoom step from `current`, clamped to ends.
pub fn stepped_interface_scale(current: f64, mut steps: i32) -> f64 {
    if steps == 0 {
        let cleaned = clean_interface_scale(current);
        return if cleaned > 0.0 { cleaned } else { 1.0 };
    }
    let mut at = 0usize;
    for (i, &step) in STEPS.iter().enumerate().skip(1) {
        if (step - current).abs() < (STEPS[at] - current).abs() {
            at = i;
        }
    }
    if steps > 0 && STEPS[at] > current + 1e-6 {
        steps -= 1;
    } else if steps < 0 && STEPS[at] < current - 1e-6 {
        steps += 1;
    }
    let to = (at as isize + steps as isize).clamp(0, (STEPS.len() - 1) as isize) as usize;
    STEPS[to]
}
