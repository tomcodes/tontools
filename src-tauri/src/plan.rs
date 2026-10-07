//! Sampling plan: which note is played at which velocity, and when.
//!
//! Slots are ordered by ascending pitch, then ascending velocity.
//! Timeline (seconds):
//!   start_i = pre_roll + i * slot_len,  slot_len = note_len + release + guard
//!   total   = pre_roll + n * slot_len + (note_len + release)   (final tail margin)

use serde::{Deserialize, Serialize};

use crate::notes::note_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VelocityCurve {
    /// Evenly spaced velocities between min and max.
    Linear,
    /// Layers packed more densely near the top of the range.
    TightHigh,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanParams {
    pub low_note: u8,
    pub high_note: u8,
    pub step: u8,
    pub layers: u8,
    pub curve: VelocityCurve,
    pub vel_min: u8,
    pub vel_max: u8,
    pub note_len: f64,
    pub release: f64,
    pub guard: f64,
    pub pre_roll: f64,
    pub bpm: f64,
}

impl Default for PlanParams {
    fn default() -> Self {
        Self {
            low_note: 21,
            high_note: 108,
            step: 3,
            layers: 16,
            curve: VelocityCurve::Linear,
            vel_min: 8,
            vel_max: 127,
            note_len: 10.0,
            release: 1.5,
            guard: 0.5,
            pre_roll: 1.0,
            bpm: 120.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub index: usize,
    pub pitch: u8,
    pub note_name: String,
    pub velocity: u8,
    /// Note-on time in seconds from the start of the MIDI clip.
    pub start: f64,
    pub note_len: f64,
    pub release: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub params: PlanParams,
    pub pitches: Vec<u8>,
    pub velocities: Vec<u8>,
    pub slots: Vec<Slot>,
    pub sample_count: usize,
    pub total_secs: f64,
    /// Estimated render size for stereo / 48 kHz / 24-bit, in gigabytes (1e9 bytes).
    pub size_gb: f64,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum PlanError {
    #[error("low key must be lower than or equal to high key")]
    NoteRange,
    #[error("step must be at least 1 semitone")]
    Step,
    #[error("at least 1 velocity layer is required")]
    Layers,
    #[error("velocities must be between 1 and 127, min <= max")]
    VelocityRange,
    #[error("durations must be positive and BPM > 0")]
    Durations,
}

impl PlanParams {
    pub fn validate(&self) -> Result<(), PlanError> {
        if self.low_note > self.high_note {
            return Err(PlanError::NoteRange);
        }
        if self.step == 0 {
            return Err(PlanError::Step);
        }
        if self.layers == 0 {
            return Err(PlanError::Layers);
        }
        if self.vel_min == 0 || self.vel_max > 127 || self.vel_min > self.vel_max {
            return Err(PlanError::VelocityRange);
        }
        if self.note_len <= 0.0
            || self.release < 0.0
            || self.guard < 0.0
            || self.pre_roll < 0.0
            || self.bpm <= 0.0
        {
            return Err(PlanError::Durations);
        }
        Ok(())
    }

    pub fn slot_len(&self) -> f64 {
        self.note_len + self.release + self.guard
    }

    pub fn pitches(&self) -> Vec<u8> {
        (self.low_note..=self.high_note)
            .step_by(self.step as usize)
            .collect()
    }

    /// Captured velocities, ascending, deduplicated.
    pub fn velocities(&self) -> Vec<u8> {
        let n = self.layers as usize;
        let (lo, hi) = (self.vel_min as f64, self.vel_max as f64);
        let mut out: Vec<u8> = (0..n)
            .map(|k| {
                let t = if n == 1 { 1.0 } else { k as f64 / (n - 1) as f64 };
                let shaped = match self.curve {
                    VelocityCurve::Linear => t,
                    VelocityCurve::TightHigh => t.sqrt(),
                };
                (lo + (hi - lo) * shaped).round().clamp(1.0, 127.0) as u8
            })
            .collect();
        out.dedup();
        out
    }
}

/// Builds the full plan from its parameters.
pub fn build_plan(params: &PlanParams) -> Result<Plan, PlanError> {
    params.validate()?;
    let pitches = params.pitches();
    let velocities = params.velocities();
    let slot_len = params.slot_len();

    let mut slots = Vec::with_capacity(pitches.len() * velocities.len());
    for &pitch in &pitches {
        for &velocity in &velocities {
            let index = slots.len();
            slots.push(Slot {
                index,
                pitch,
                note_name: note_name(pitch),
                velocity,
                start: params.pre_roll + index as f64 * slot_len,
                note_len: params.note_len,
                release: params.release,
            });
        }
    }

    let sample_count = slots.len();
    let total_secs =
        params.pre_roll + sample_count as f64 * slot_len + params.note_len + params.release;
    let size_gb = total_secs * 48_000.0 * 2.0 * 3.0 / 1e9;

    Ok(Plan {
        params: params.clone(),
        pitches,
        velocities,
        slots,
        sample_count,
        total_secs,
        size_gb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_plan_has_480_slots_and_96_2_minutes() {
        let plan = build_plan(&PlanParams::default()).unwrap();
        assert_eq!(plan.sample_count, 480);
        assert_eq!(plan.slots.len(), 480);
        assert_eq!(plan.pitches.len(), 30);
        assert_eq!(plan.velocities.len(), 16);
        let minutes = (plan.total_secs / 60.0 * 10.0).round() / 10.0;
        assert_eq!(minutes, 96.2);
    }

    #[test]
    fn default_velocities_are_linear_8_to_127() {
        let v = PlanParams::default().velocities();
        assert_eq!(v[0], 8);
        assert_eq!(v[1], 16);
        assert_eq!(v[2], 24);
        assert_eq!(*v.last().unwrap(), 127);
    }

    #[test]
    fn slots_are_ordered_by_pitch_then_velocity() {
        let plan = build_plan(&PlanParams::default()).unwrap();
        assert_eq!(plan.slots[0].pitch, 21);
        assert_eq!(plan.slots[0].velocity, 8);
        assert_eq!(plan.slots[0].note_name, "A0");
        assert_eq!(plan.slots[1].pitch, 21);
        assert_eq!(plan.slots[1].velocity, 16);
        assert_eq!(plan.slots[16].pitch, 24);
        assert_eq!(plan.slots[16].velocity, 8);
        assert_eq!(plan.slots[479].pitch, 108);
        assert_eq!(plan.slots[479].velocity, 127);
        assert_eq!(plan.slots[0].start, 1.0);
        assert_eq!(plan.slots[1].start, 13.0);
        for w in plan.slots.windows(2) {
            assert!((w[0].pitch, w[0].velocity) < (w[1].pitch, w[1].velocity));
            assert!(w[0].start < w[1].start);
        }
    }

    #[test]
    fn tight_high_curve_is_denser_near_the_top() {
        let p = PlanParams {
            curve: VelocityCurve::TightHigh,
            ..Default::default()
        };
        let v = p.velocities();
        assert_eq!(v.len(), 16);
        assert_eq!(v[0], 8);
        assert_eq!(*v.last().unwrap(), 127);
        let first_gap = v[1] - v[0];
        let last_gap = v[15] - v[14];
        assert!(first_gap > last_gap);
    }

    #[test]
    fn invalid_params_are_rejected() {
        let p = PlanParams {
            low_note: 100,
            high_note: 50,
            ..Default::default()
        };
        assert_eq!(build_plan(&p).unwrap_err(), PlanError::NoteRange);
        let p = PlanParams {
            step: 0,
            ..Default::default()
        };
        assert_eq!(build_plan(&p).unwrap_err(), PlanError::Step);
    }
}
