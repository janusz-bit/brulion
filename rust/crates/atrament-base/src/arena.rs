//! The frame arena (docs/ATRAMENT.md D4; `src/atrament/base/arena.h`): memory a frame's elements,
//! their children and their listeners live in until the next frame starts. A bump allocator
//! ([`bumpalo`]) whose memory stays across `reset()`, so a steady UI allocates nothing from the
//! heap per frame.
//!
//! What differs from the C++: Rust's ownership replaces the arena's destructor list — what needs
//! a destructor is allocated as an [`ArenaBox`] and dropped with the frame's tree, before the
//! borrow checker lets `reset()` run (the C++ ran registered destructors newest first in reset()).
//! And no thread-local "current" arena: a frame's builders get the arena they allocate from as an
//! argument.

use bumpalo::Bump;

pub use bumpalo::boxed::Box as ArenaBox;
pub use bumpalo::collections::Vec as ArenaVec;

#[derive(Debug, Default)]
pub struct FrameArena {
    bump: Bump,
    // The most a frame used: after a frame that needed several chunks, the next starts with one
    // chunk that holds it all (bumpalo keeps only the newest chunk across a reset).
    high_water: usize,
}

impl FrameArena {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(bytes: usize) -> Self {
        FrameArena {
            bump: Bump::with_capacity(bytes),
            high_water: 0,
        }
    }

    /// The bump allocator itself: `arena.bump().alloc(v)`, `ArenaVec::new_in(arena.bump())`,
    /// `ArenaBox::new_in(v, arena.bump())`.
    pub fn bump(&self) -> &Bump {
        &self.bump
    }

    pub fn alloc<T>(&self, value: T) -> &mut T {
        self.bump.alloc(value)
    }

    pub fn alloc_str(&self, s: &str) -> &mut str {
        self.bump.alloc_str(s)
    }

    /// Bytes handed out since the last reset (alignment padding included).
    pub fn used(&mut self) -> usize {
        self.bump.iter_allocated_chunks().map(|c| c.len()).sum()
    }

    /// Bytes the arena holds.
    pub fn capacity(&self) -> usize {
        self.bump.allocated_bytes()
    }

    /// Starts the next frame: everything allocated is gone (the borrow checker has made sure no
    /// reference to it is left); the memory stays.
    pub fn reset(&mut self) {
        let total = self.bump.allocated_bytes();
        let chunks = self.bump.iter_allocated_chunks().count();
        self.high_water = self.high_water.max(total);
        if chunks > 1 {
            self.bump = Bump::with_capacity(self.high_water);
        } else {
            self.bump.reset();
        }
    }
}
