//! Card moves queued to play one after another, skipped to the end at once,
//! and a report of when the table has settled.
//!
//! A [`CardQueue`] holds steps in the order they play. A step is whatever the
//! game shows moving together for a while: one [`CardMove`], or a game's own
//! beat of several piles or packets. It only has to say how many seconds it
//! lasts ([`Step::seconds`]). The first step moves at once; each later one
//! starts when the one before lands, and time left over when a step lands goes
//! to the next. [`CardQueue::skip`] lands every step at once, so each card
//! takes its resting pose. The queue is settled when no step is left to move.
//!
//! The queue holds no clock, no input and no picture. The game advances it
//! with whatever clock it keeps, decides which inputs skip, poses each card from
//! its step's [`Phase`] (a [`CardMove`] at the elapsed time while it moves, its
//! rest once landed), and decides what the table shows and refuses while the
//! queue is not settled.
//!
//! Nothing is checked or refused: give steps of seconds that are not negative,
//! and advances that are not negative; no test holds other values. The shared
//! tests hold the phases and the settled report; how a step looks and what
//! inputs skip are held by each game's own checks.

use crate::card_motion::CardMove;

/// One step of a queue: what moves together, and for how long.
pub trait Step {
    /// Seconds from the step's start until it lands.
    fn seconds(&self) -> f32;
}

impl Step for CardMove {
    fn seconds(&self) -> f32 {
        self.duration
    }
}

/// Where a step is in its queue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Steps before it are still moving.
    Waiting,
    /// It is moving, this many seconds after it started.
    Moving(f32),
    /// It has landed, or was skipped.
    Landed,
}

/// Whether anything is left to move after an advance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// A step is still moving.
    Moving,
    /// Every step has landed: the table has settled.
    Settled,
}

/// Steps that play one after another.
#[derive(Clone, Debug)]
pub struct CardQueue<S> {
    steps: Vec<S>,
    /// Steps landed so far; the one at this index is moving.
    landed: usize,
    /// Seconds since the moving step started.
    elapsed: f32,
}

impl<S> Default for CardQueue<S> {
    /// An empty queue, settled.
    fn default() -> Self {
        Self {
            steps: Vec::new(),
            landed: 0,
            elapsed: 0.,
        }
    }
}

impl<S: Step> CardQueue<S> {
    /// A queue whose first step moves at once.
    pub fn new(steps: impl IntoIterator<Item = S>) -> Self {
        Self {
            steps: steps.into_iter().collect(),
            ..Self::default()
        }
    }

    /// Adds a step after the others. On a settled queue it moves at once.
    pub fn push(&mut self, step: S) {
        if self.is_settled() {
            self.elapsed = 0.;
        }
        self.steps.push(step);
    }

    /// Lets `seconds` pass, landing every step whose time is up.
    pub fn advance(&mut self, seconds: f32) -> Progress {
        if self.is_settled() {
            return Progress::Settled;
        }
        self.elapsed += seconds;
        while let Some(step) = self.steps.get(self.landed) {
            if self.elapsed < step.seconds() {
                return Progress::Moving;
            }
            self.elapsed -= step.seconds();
            self.landed += 1;
        }
        self.elapsed = 0.;
        Progress::Settled
    }

    /// Lands every step at once.
    pub fn skip(&mut self) {
        self.landed = self.steps.len();
        self.elapsed = 0.;
    }

    /// Whether no step is left to move.
    pub fn is_settled(&self) -> bool {
        self.landed >= self.steps.len()
    }

    /// The step moving, and the seconds since it started.
    pub fn current(&self) -> Option<(&S, f32)> {
        self.steps.get(self.landed).map(|step| (step, self.elapsed))
    }

    /// How many steps have landed.
    pub fn landed(&self) -> usize {
        self.landed
    }

    /// Reads the phase of a zero-based step index in constant time.
    /// Returns `None` if the index is outside the queue.
    pub fn phase(&self, index: usize) -> Option<Phase> {
        self.steps.get(index).map(|_| self.phase_of_step(index))
    }

    /// Every step in order, with its phase.
    pub fn phases(&self) -> impl Iterator<Item = (&S, Phase)> {
        self.steps
            .iter()
            .enumerate()
            .map(|(index, step)| (step, self.phase_of_step(index)))
    }

    fn phase_of_step(&self, index: usize) -> Phase {
        match index.cmp(&self.landed) {
            std::cmp::Ordering::Less => Phase::Landed,
            std::cmp::Ordering::Equal => Phase::Moving(self.elapsed),
            std::cmp::Ordering::Greater => Phase::Waiting,
        }
    }
}
