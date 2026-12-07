//! Shared helpers of the planning tests (`planningtest.h`): the host over an in-memory index, a
//! small deterministic random generator and the view mirror that replays a model's events.
#![allow(dead_code)]

use std::rc::Rc;

use brulion_app_planning::events::ModelEvent;
use brulion_app_planning::fake_host::FakePlanningHost;

pub fn host(files: &[(&str, &str)]) -> Rc<FakePlanningHost> {
    Rc::new(FakePlanningHost::new(files))
}

/// `QRandomGenerator`'s role: a deterministic sequence per seed (xorshift64*; the numbers differ
/// from Qt's, the tests' claims do not depend on them).
#[derive(Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }

    /// 0 … `n` − 1.
    pub fn bounded(&mut self, n: usize) -> usize {
        (self.next_u32() as usize) % n
    }
}

/// What a view shows of a model when it reads rows only when the model's signals say so
/// (`ModelMirror`): every row's text taken when it is inserted, signalled by `dataChanged` or
/// after a reset, and moved and removed with the model's rows. Equal to the model's rows read
/// afresh only when the model signals every row whose data changed. (The rows are read after the
/// call whose events are replayed, so the text is the model's final state.)
#[derive(Debug, Default)]
pub struct Mirror {
    pub rows: Vec<String>,
    /// Rows signalled by `dataChanged`.
    pub changed_rows: usize,
}

impl Mirror {
    pub fn new(count: usize, text: &dyn Fn(usize) -> String) -> Self {
        Mirror {
            rows: (0..count).map(text).collect(),
            changed_rows: 0,
        }
    }

    /// Replays `events` for a model that now has `count` rows.
    pub fn apply<R>(
        &mut self,
        events: &[ModelEvent<R>],
        count: usize,
        text: &dyn Fn(usize) -> String,
    ) {
        for event in events {
            match event {
                ModelEvent::Reset => self.rows = (0..count).map(text).collect(),
                ModelEvent::Inserted { first, last } => {
                    for r in *first..=*last {
                        self.rows.insert(r.min(self.rows.len()), text(r));
                    }
                }
                ModelEvent::Removed { first, last } => {
                    drop(self.rows.drain(*first..=*last));
                }
                ModelEvent::Moved {
                    first,
                    last,
                    destination,
                } => {
                    let block: Vec<String> = self.rows.drain(*first..=*last).collect();
                    let at = if destination > last {
                        destination - block.len()
                    } else {
                        *destination
                    };
                    for (k, row) in block.into_iter().enumerate() {
                        self.rows.insert(at + k, row);
                    }
                }
                ModelEvent::Changed { first, last, .. } => {
                    for r in *first..=*last {
                        self.rows[r] = text(r);
                        self.changed_rows += 1;
                    }
                }
            }
        }
    }

    /// The model's rows read now.
    pub fn current(count: usize, text: &dyn Fn(usize) -> String) -> Vec<String> {
        (0..count).map(text).collect()
    }
}
