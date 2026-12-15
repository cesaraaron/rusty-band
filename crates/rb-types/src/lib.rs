//! `rb-types` — frozen, UI-agnostic contracts for rusty-band.
//!
//! Every crate communicates exclusively through the types in this crate:
//! - [`AppCommand`] flows UI → `StudioController` (and on to the engine).
//! - [`EngineSnapshot`] flows controller → UI for rendering.
//! - [`RigConfig`], [`SignalChain`], IDs and parameter specs are the shared
//!   vocabulary for presets, DSP, assets and UI.

mod command;
mod ids;
mod rig;
mod snapshot;

pub use command::*;
pub use ids::*;
pub use rig::*;
pub use snapshot::*;

/// Validate that a normalized parameter is finite and inside `0.0..=1.0`.
#[inline]
pub fn clamp_norm(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Convert a linear amplitude to dBFS (floor at -120 dB).
#[inline]
pub fn lin_to_db(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        20.0 * v.log10()
    } else {
        -120.0
    }
}

/// Convert dB to linear gain.
#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    if db.is_finite() {
        10f32.powf(db / 20.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_chain_is_complete_and_sanitized() {
        let mut chain = SignalChain::new_default();
        assert_eq!(chain.slots.len(), PedalId::ALL.len() + 2);
        assert_eq!(
            chain.find(StageId::Amp).unwrap() + 1,
            chain.find(StageId::Cab).unwrap()
        );
        chain.slots.push(ChainSlot::amp());
        chain.sanitize();
        assert_eq!(chain.slots.len(), PedalId::ALL.len() + 2);
        assert_eq!(
            chain
                .slots
                .iter()
                .filter(|s| s.stage == StageId::Amp)
                .count(),
            1
        );
    }

    #[test]
    fn move_stage_reorders_pedals_across_amp_and_cab() {
        let mut chain = SignalChain::new_default();
        let gate = StageId::Pedal(PedalId::NoiseGate);
        let start = chain.find(gate).unwrap();
        let amp = chain.find(StageId::Amp).unwrap();
        assert!(chain.move_stage(gate, (amp - start) as i32));
        assert_eq!(
            chain.find(StageId::Amp).unwrap() + 1,
            chain.find(gate).unwrap()
        );
        assert!(!chain.move_stage(StageId::Amp, 1));
    }

    #[test]
    fn rig_sanitize_clamps_nan_and_out_of_range() {
        let mut rig = RigConfig::default();
        rig.amp_knobs[0] = f32::NAN;
        rig.mic_pos = 9.0;
        rig.master_output = -1.0;
        rig.sanitize();
        assert_eq!(rig.amp_knobs[0], 0.0);
        assert_eq!(rig.mic_pos, 1.0);
        assert_eq!(rig.master_output, 0.0);
    }

    #[test]
    fn ticks_frames_roundtrip_at_various_rates() {
        for sr in [44_100, 48_000, 96_000] {
            for bpm in [90, 120, 140] {
                let frames = ticks_to_frames(PPQ as u64 * 4, bpm, sr);
                let back = frames_to_ticks(frames, bpm, sr);
                assert!(back.abs_diff(PPQ as u64 * 4) <= 1);
            }
        }
    }

    #[test]
    fn catalog_has_expected_counts_and_finite_defaults() {
        assert_eq!(AmpId::ALL.len(), 7);
        assert_eq!(CabId::ALL.len(), 6);
        assert_eq!(PedalId::ALL.len(), 12);
        for amp in AmpId::ALL {
            assert!(amp.knob_count() <= MAX_AMP_KNOBS);
            for v in amp.default_knobs() {
                assert!((0.0..=1.0).contains(&v));
            }
        }
        for pedal in PedalId::ALL {
            assert!(pedal.params().len() <= MAX_PEDAL_PARAMS);
            for v in pedal.default_params() {
                assert!((0.0..=1.0).contains(&v));
            }
        }
    }
}
