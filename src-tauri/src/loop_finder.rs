//! Placeholder for the automatic loop finder (future work, crate `rustfft`).
//!
//! Intended approach: estimate the fundamental period on the sustain part of the
//! sample, then search for a (start, end) pair of zero crossings whose distance is
//! a multiple of the period and whose surrounding windows correlate best, and
//! derive a crossfade length from the residual mismatch.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopSuggestion {
    pub loop_start: u64,
    pub loop_end: u64,
    pub loop_crossfade: u64,
}

/// Not implemented yet: always returns `None`. The UI shows the button disabled.
pub fn suggest_loop(_samples: &[f32], _channels: usize, _sample_rate: u32) -> Option<LoopSuggestion> {
    None
}
