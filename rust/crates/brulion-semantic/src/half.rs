//! Half-precision floats (`qfloat16`) for the vector index's file: IEEE 754 binary16.

/// A half float's bits as a `f32` (exact).
pub(crate) fn f16_to_f32(bits: u16) -> f32 {
    let sign = (u32::from(bits) & 0x8000) << 16;
    let exp = u32::from(bits >> 10) & 0x1f;
    let man = u32::from(bits) & 0x3ff;
    match exp {
        0 if man == 0 => f32::from_bits(sign),
        0 => {
            // A subnormal: man · 2^-24.
            let magnitude = man as f32 / 16_777_216.0;
            if sign == 0 { magnitude } else { -magnitude }
        }
        31 => f32::from_bits(sign | 0x7f80_0000 | (man << 13)),
        _ => f32::from_bits(sign | ((exp + 112) << 23) | (man << 13)),
    }
}

/// The half float nearest to `x` (ties to even, as the F16C and ARM instructions round; Qt's
/// table fallback truncates), as bits; too large a magnitude is an infinity.
pub(crate) fn f32_to_f16(x: f32) -> u16 {
    let bits = x.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let man = bits & 0x7f_ffff;
    if exp == 0xff {
        // An infinity, or a NaN (kept a NaN: its quiet bit set).
        return sign
            | 0x7c00
            | if man != 0 {
                0x200 | (man >> 13) as u16
            } else {
                0
            };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        // A subnormal half, or zero.
        if e < -10 {
            return sign;
        }
        let m = man | 0x80_0000;
        let shift = (14 - e) as u32;
        let mut half = (m >> shift) as u16;
        let rest = m & ((1 << shift) - 1);
        let middle = 1 << (shift - 1);
        if rest > middle || (rest == middle && half & 1 == 1) {
            half += 1;
        }
        return sign | half;
    }
    let mut h = ((e as u32) << 10) | (man >> 13);
    let rest = man & 0x1fff;
    if rest > 0x1000 || (rest == 0x1000 && h & 1 == 1) {
        h += 1; // (a carry into the exponent is right: the next binade, or an infinity)
    }
    sign | h as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        let rows: [(f32, u16); 12] = [
            (0.0, 0x0000),
            (-0.0, 0x8000),
            (1.0, 0x3c00),
            (-2.0, 0xc000),
            (0.5, 0x3800),
            (65504.0, 0x7bff),
            (65520.0, 0x7c00),          // rounds up to the infinity
            (1.0e-8, 0x0000),           // under half the smallest subnormal
            (2.0f32.powi(-24), 0x0001), // the smallest subnormal
            (2.0f32.powi(-14), 0x0400), // the smallest normal
            (0.6, 0x38cd),
            (1.0 / 3.0, 0x3555),
        ];
        for (x, bits) in rows {
            assert_eq!(f32_to_f16(x), bits, "{x}");
        }
        assert_eq!(f32_to_f16(f32::INFINITY), 0x7c00);
        assert_eq!(f32_to_f16(f32::NEG_INFINITY), 0xfc00);
        assert_eq!(f32_to_f16(f32::NAN) & 0x7c00, 0x7c00);
        assert_ne!(f32_to_f16(f32::NAN) & 0x03ff, 0);
    }

    #[test]
    fn ties_go_to_even() {
        // Between 1.0 (0x3c00) and the next half 1 + 2^-10: the middle goes to the even one.
        assert_eq!(f32_to_f16(1.0 + 2.0f32.powi(-11)), 0x3c00);
        assert_eq!(f32_to_f16(1.0 + 3.0 * 2.0f32.powi(-11)), 0x3c02);
        assert_eq!(
            f32_to_f16(1.0 + 2.0f32.powi(-11) + 2.0f32.powi(-20)),
            0x3c01
        );
        // A subnormal's middle: 1.5 · 2^-24 goes to 2 · 2^-24, 2.5 · 2^-24 to 2 · 2^-24.
        assert_eq!(f32_to_f16(1.5 * 2.0f32.powi(-24)), 0x0002);
        assert_eq!(f32_to_f16(2.5 * 2.0f32.powi(-24)), 0x0002);
    }

    #[test]
    fn every_half_survives_a_round_trip() {
        for bits in 0..=u16::MAX {
            let x = f16_to_f32(bits);
            if x.is_nan() {
                assert!(f32_to_f16(x) & 0x7c00 == 0x7c00 && f32_to_f16(x) & 0x03ff != 0);
            } else {
                assert_eq!(f32_to_f16(x), bits, "{bits:#06x} = {x}");
            }
        }
    }

    #[test]
    fn the_nearest_half_is_chosen() {
        // Against the neighbours: nothing else is nearer.
        let mut x = -70000.0f32;
        while x < 70000.0 {
            let bits = f32_to_f16(x);
            let back = f64::from(f16_to_f32(bits));
            if back.is_finite() {
                let error = (back - f64::from(x)).abs();
                for other in [bits.wrapping_add(1), bits.wrapping_sub(1)] {
                    let o = f64::from(f16_to_f32(other));
                    if o.is_finite() && (o > 0.0) == (back > 0.0) {
                        assert!(error <= (o - f64::from(x)).abs() + 1e-12, "{x}");
                    }
                }
            }
            x += 37.123;
        }
    }
}
