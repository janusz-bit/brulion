//! The layout of whole roots kept across frames (`layout/memo.h`, docs/ATRAMENT.md "M4: a
//! keystroke's frame"). A frame rebuilds every node, but a root whose subtree is the same as last
//! frame's — the same styles in the same shape, the same measured leaves — laid out in the same
//! available space has the same rects: the memo gives them back instead of the flex algorithm.
//!
//! "The same" is a fingerprint of 128 bits (two hashes with independent seeds) over every field of
//! every style, the children's fingerprints in order, and each measured leaf's key. A measured
//! leaf without a key makes its root's fingerprint unusable. Entries live while used: one a frame
//! did not ask for is dropped at the next frame's clear().

use std::collections::HashMap;

use atrament_base::{HASH_SEED, float_bits, hash_combine, hash_float};

use crate::engine::NodeLayout;
use crate::style::{AvailableSpace, LayoutStyle, Length};

/// The second hash's own seed: the two never mix the same way.
const SECOND_SEED: u64 = 0x6c61796f75746d6d; // "layoutmm"

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fingerprint {
    a: u64,
    b: u64,
    /// False: a measured leaf below has no key.
    pub keyed: bool,
}

fn pair(x: f32, y: f32) -> u64 {
    (float_bits(x) as u64) << 32 | float_bits(y) as u64
}

fn length_word(l: Length) -> u64 {
    let (unit, value) = match l {
        Length::Auto => (0u64, 0.0),
        Length::Px(v) => (1, v),
        Length::Percent(v) => (2, v),
    };
    unit << 32 | float_bits(value) as u64
}

impl Fingerprint {
    /// A style's every field (a new LayoutStyle field must come here: the destructuring below
    /// stops the build until it does).
    pub fn of_style(s: &LayoutStyle) -> Fingerprint {
        let LayoutStyle {
            display,
            position,
            flex_direction,
            flex_wrap,
            justify_content,
            align_items,
            align_self,
            align_content,
            flex_grow,
            flex_shrink,
            flex_basis,
            width,
            height,
            min_width,
            min_height,
            max_width,
            max_height,
            aspect_ratio,
            margin,
            padding,
            border,
            row_gap,
            column_gap,
            inset,
            overflow_x,
            overflow_y,
        } = s;
        let mut words = [0u64; 28];
        words[0] = (*display as u64) << 56
            | (*position as u64) << 48
            | (*flex_direction as u64) << 40
            | (*flex_wrap as u64) << 32
            | (*justify_content as u64) << 24
            | (*align_items as u64) << 16
            | (*align_self as u64) << 8
            | *align_content as u64;
        words[1] =
            (*overflow_x as u64) << 40 | (*overflow_y as u64) << 32 | aspect_ratio.is_some() as u64;
        words[2] = pair(*flex_grow, *flex_shrink);
        words[3] = pair(aspect_ratio.unwrap_or(0.0), *row_gap);
        words[4] = pair(*column_gap, 0.0);
        let lengths = [
            *flex_basis,
            *width,
            *height,
            *min_width,
            *min_height,
            *max_width,
            *max_height,
            margin.top,
            margin.right,
            margin.bottom,
            margin.left,
            inset.top,
            inset.right,
            inset.bottom,
            inset.left,
        ];
        for (w, l) in words[5..20].iter_mut().zip(lengths) {
            *w = length_word(l);
        }
        for (i, e) in [padding, border].into_iter().enumerate() {
            words[20 + 2 * i] = pair(e.top, e.right);
            words[21 + 2 * i] = pair(e.bottom, e.left);
        }
        // Four lanes hashed side by side (a style's 28 words are most of a frame's node building:
        // one chain of multiplications through all of them was), then folded into the two hashes.
        let mut lanes = [
            HASH_SEED,
            SECOND_SEED,
            HASH_SEED.rotate_left(17),
            SECOND_SEED.rotate_left(31),
        ];
        for chunk in words.as_chunks::<4>().0 {
            for (lane, &w) in lanes.iter_mut().zip(chunk) {
                *lane = (*lane ^ w).wrapping_mul(0x9e3779b97f4a7c15);
                *lane ^= *lane >> 29;
            }
        }
        let mut f = Fingerprint {
            a: HASH_SEED,
            b: SECOND_SEED,
            keyed: true,
        };
        for lane in lanes {
            f.add(lane);
        }
        f
    }

    pub fn add(&mut self, v: u64) {
        self.a = (self.a ^ v).wrapping_mul(0x9e3779b97f4a7c15);
        self.a ^= self.a >> 32;
        self.b = self.b.wrapping_add(v).wrapping_mul(0xc2b2ae3d27d4eb4f);
        self.b ^= self.b >> 29;
    }

    pub fn add_child(&mut self, child: &Fingerprint) {
        self.add(child.a);
        self.add(child.b);
        self.keyed = self.keyed && child.keyed;
    }
}

struct Entry {
    print: Fingerprint,
    width: AvailableSpace,
    height: AvailableSpace,
    layouts: Vec<NodeLayout>,
    used: bool,
}

#[derive(Default)]
pub(crate) struct LayoutMemo {
    entries: HashMap<u64, Entry>,
    hits: usize,
    misses: usize,
}

fn key_of(print: &Fingerprint, width: AvailableSpace, height: AvailableSpace) -> u64 {
    let h = hash_combine(print.a, (width.kind() as u64) << 8 | height.kind() as u64);
    hash_float(height.value(), hash_float(width.value(), h))
}

impl LayoutMemo {
    /// The rects of the subtree laid out for this fingerprint in this space (in the engine's walk
    /// order).
    pub fn find(
        &mut self,
        print: &Fingerprint,
        width: AvailableSpace,
        height: AvailableSpace,
    ) -> Option<&Vec<NodeLayout>> {
        match self.entries.get_mut(&key_of(print, width, height)) {
            Some(e) if e.print == *print && e.width == width && e.height == height => {
                self.hits += 1;
                e.used = true;
                Some(&e.layouts)
            }
            _ => {
                self.misses += 1;
                None
            }
        }
    }

    pub fn store(
        &mut self,
        print: Fingerprint,
        width: AvailableSpace,
        height: AvailableSpace,
        layouts: Vec<NodeLayout>,
    ) {
        self.entries.insert(
            key_of(&print, width, height),
            Entry {
                print,
                width,
                height,
                layouts,
                used: true,
            },
        );
    }

    /// A frame ended: what it did not use goes.
    pub fn end_frame(&mut self) {
        self.entries.retain(|_, e| e.used);
        for e in self.entries.values_mut() {
            e.used = false;
        }
    }

    pub fn hits(&self) -> usize {
        self.hits
    }
    pub fn misses(&self) -> usize {
        self.misses
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}
