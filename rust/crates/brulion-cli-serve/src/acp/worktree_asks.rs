//! The worktrees made for threads a device starts, by the message's `id`: a device that does not
//! know whether its request arrived asks again and gets the same worktree, not a second one.
//!
//! Pure: [`WorktreeAsks`] over the caller's clock; the host makes the worktrees.

use std::collections::VecDeque;

use crate::http::Reply;

/// How long, and how many of, the worktrees made are remembered (the oldest forgotten first).
pub const WORKTREE_ASK_KEEP_MS: u64 = 24 * 60 * 60 * 1000;
pub const MAX_WORKTREE_ASKS: usize = 128;

/// A worktree a device asks for. Its device is part of it: none sees another's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeAsk {
    pub device: String,
    pub project: String,
    /// The `id` of the message the thread starts with.
    pub id: String,
    /// The branch it starts from ("" the project's HEAD).
    pub base: String,
}

/// What is known of a [`WorktreeAsk`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedWorktree {
    New,
    /// It is being made: the reply waits for it.
    Making,
    Made {
        folder: String,
        branch: String,
    },
}

#[derive(Debug)]
enum State {
    Making(Vec<Reply>),
    Made {
        folder: String,
        branch: String,
        at: u64,
    },
}

#[derive(Debug, Default)]
pub struct WorktreeAsks {
    asks: VecDeque<(WorktreeAsk, State)>,
}

impl WorktreeAsks {
    /// What is known of `ask`; `reply` is kept for [`WorktreeAsks::finished`] while it is being
    /// made.
    pub fn known(&mut self, ask: &WorktreeAsk, reply: Reply, now: u64) -> AskedWorktree {
        self.asks.retain(|(_, state)| match state {
            State::Making(_) => true,
            State::Made { at, .. } => now.saturating_sub(*at) < WORKTREE_ASK_KEEP_MS,
        });
        match self.asks.iter_mut().find(|(known, _)| known == ask) {
            None => AskedWorktree::New,
            Some((_, State::Making(waiting))) => {
                waiting.push(reply);
                AskedWorktree::Making
            }
            Some((_, State::Made { folder, branch, .. })) => AskedWorktree::Made {
                folder: folder.clone(),
                branch: branch.clone(),
            },
        }
    }

    /// The worktree of `ask` is being made from now on.
    pub fn making(&mut self, ask: &WorktreeAsk) {
        self.asks
            .push_back((ask.clone(), State::Making(Vec::new())));
    }

    /// It is made (its folder and branch), or not (`None`: it may be asked for again). Answers who
    /// waits for it beside the first.
    pub fn finished(
        &mut self,
        ask: &WorktreeAsk,
        made: Option<(&str, &str)>,
        now: u64,
    ) -> Vec<Reply> {
        let waiting = match self.take(ask) {
            Some(State::Making(waiting)) => waiting,
            _ => Vec::new(),
        };
        if let Some((folder, branch)) = made {
            // (A folder made again is another worktree than the one removed from there.)
            self.asks.retain(
                |(_, state)| !matches!(state, State::Made { folder: f, .. } if f == folder),
            );
            self.asks.push_back((
                ask.clone(),
                State::Made {
                    folder: folder.to_owned(),
                    branch: branch.to_owned(),
                    at: now,
                },
            ));
            let is_made = |(_, state): &(WorktreeAsk, State)| matches!(state, State::Made { .. });
            if self.asks.iter().filter(|a| is_made(a)).count() > MAX_WORKTREE_ASKS
                && let Some(oldest) = self.asks.iter().position(is_made)
            {
                self.asks.remove(oldest);
            }
        }
        waiting
    }

    /// The worktree is no longer there: `ask` is a new one.
    pub fn forget(&mut self, ask: &WorktreeAsk) {
        self.take(ask);
    }

    fn take(&mut self, ask: &WorktreeAsk) -> Option<State> {
        let at = self.asks.iter().position(|(known, _)| known == ask)?;
        self.asks.remove(at).map(|(_, state)| state)
    }
}
