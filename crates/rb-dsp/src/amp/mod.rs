//! The 7 golden-era amp models and their shared tube/load primitives.
//!
//! Every model implements [`AmpModel`] and keeps all DSP state preallocated so
//! `process` is allocation-free. [`AmpBank`] owns one instance of each model and
//! crossfades between them on a model switch, preserving filter state.

pub mod common;
pub use common::*;

pub mod hiwatt;
pub mod jcm800;
pub mod plexi;
pub mod supro;
pub mod tweed;
pub mod twin;
pub mod vox;

pub use hiwatt::Hiwatt;
pub use jcm800::Jcm800;
pub use plexi::Plexi;
pub use supro::Supro;
pub use tweed::Tweed;
pub use twin::Twin;
pub use vox::Vox;

use rb_types::AmpId;

/// Common interface every amp model satisfies (frozen in the plan as `AmpModel`).
///
/// `knobs` holds normalized front-panel values in `controls()` order, padded to
/// [`AMP_MAX`]. Trailing slots are ignored.
pub trait AmpModel: Send {
    fn process(&mut self, sample: f32, knobs: &[f32; AMP_MAX]) -> f32;

    /// Drop state that must not survive a model switch (oversampler histories,
    /// spring tank). The rectifier-sag envelope is preserved.
    fn reset_switch_state(&mut self) {}

    /// Adopt the selected cabinet's speaker load as `(fs, q)`.
    fn set_load(&mut self, load: (f32, f32));
}

/// Backwards-compatible alias used by the ported model files.
pub use AmpModel as Amplifier;

/// Owns all seven amp instances simultaneously so filter state survives model
/// switches and transitions are declicked with a short crossfade.
pub struct AmpBank {
    plexi: Plexi,
    jcm800: Jcm800,
    hiwatt: Hiwatt,
    vox: Vox,
    supro: Supro,
    tweed: Tweed,
    twin: Twin,
    live: Option<AmpId>,
    fading: Option<AmpId>,
    ramp: f32,
    ramp_step: f32,
    live_knobs: [f32; AMP_MAX],
    fading_knobs: [f32; AMP_MAX],
    last_load: Option<(f32, f32)>,
}

impl AmpBank {
    pub fn new(sr: f32) -> Self {
        Self {
            plexi: Plexi::new(sr),
            jcm800: Jcm800::new(sr),
            hiwatt: Hiwatt::new(sr),
            vox: Vox::new(sr),
            supro: Supro::new(sr),
            tweed: Tweed::new(sr),
            twin: Twin::new(sr),
            live: None,
            fading: None,
            ramp: 1.0,
            ramp_step: 1.0 / (crate::BYPASS_DECLICK_SECS * sr).max(1.0),
            live_knobs: [0.0; AMP_MAX],
            fading_knobs: [0.0; AMP_MAX],
            last_load: None,
        }
    }

    #[inline]
    fn process_model(&mut self, model: AmpId, sample: f32, knobs: &[f32; AMP_MAX]) -> f32 {
        match model {
            AmpId::Plexi => self.plexi.process(sample, knobs),
            AmpId::Jcm800 => self.jcm800.process(sample, knobs),
            AmpId::Hiwatt => self.hiwatt.process(sample, knobs),
            AmpId::Vox => self.vox.process(sample, knobs),
            AmpId::Supro => self.supro.process(sample, knobs),
            AmpId::Tweed => self.tweed.process(sample, knobs),
            AmpId::Twin => self.twin.process(sample, knobs),
        }
    }

    #[inline]
    fn clear_switch_state(&mut self, model: AmpId) {
        match model {
            AmpId::Plexi => self.plexi.reset_switch_state(),
            AmpId::Jcm800 => self.jcm800.reset_switch_state(),
            AmpId::Hiwatt => self.hiwatt.reset_switch_state(),
            AmpId::Vox => self.vox.reset_switch_state(),
            AmpId::Supro => self.supro.reset_switch_state(),
            AmpId::Tweed => self.tweed.reset_switch_state(),
            AmpId::Twin => self.twin.reset_switch_state(),
        }
    }

    /// Drop every model's switch state (called on chain reorder).
    pub fn clear_tails(&mut self) {
        for model in AmpId::ALL {
            self.clear_switch_state(model);
        }
    }

    #[inline]
    pub fn process(
        &mut self,
        model: AmpId,
        sample: f32,
        knobs: &[f32; AMP_MAX],
        load: (f32, f32),
    ) -> f32 {
        if self.last_load != Some(load) {
            self.last_load = Some(load);
            self.plexi.set_load(load);
            self.jcm800.set_load(load);
            self.hiwatt.set_load(load);
            self.vox.set_load(load);
            self.supro.set_load(load);
            self.tweed.set_load(load);
            self.twin.set_load(load);
        }
        if self.live != Some(model) {
            self.clear_switch_state(model);
            self.fading_knobs = self.live_knobs;
            self.fading = self.live;
            self.ramp = 0.0;
            self.live = Some(model);
        }
        let next = self.process_model(model, sample, knobs);
        let out = if let Some(old) = self.fading {
            let fading_knobs = self.fading_knobs;
            let prev = self.process_model(old, sample, &fading_knobs);
            let ramp = self.ramp;
            self.ramp = (ramp + self.ramp_step).min(1.0);
            if self.ramp >= 1.0 {
                self.fading = None;
            }
            prev + (next - prev) * ramp
        } else {
            next
        };
        self.live_knobs = *knobs;
        if out.is_finite() { out } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_seven_amps_are_finite_and_stable_at_all_rates() {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let mut bank = AmpBank::new(sr);
            for amp in AmpId::ALL {
                let knobs = amp.default_knobs();
                let load = rb_types::CabId::Marshall.speaker_load();
                for n in 0..2048 {
                    let x = (n as f32 * 0.11).sin() * 0.4;
                    let y = bank.process(amp, x, &knobs, load);
                    assert!(y.is_finite(), "{amp:?} @ {sr}");
                }
            }
        }
    }

    #[test]
    fn silence_in_produces_silence_out_for_every_amp() {
        let sr = 48_000.0;
        let mut bank = AmpBank::new(sr);
        for amp in AmpId::ALL {
            let knobs = amp.default_knobs();
            let load = (92.0, 0.75);
            for _ in 0..4096 {
                let _ = bank.process(amp, 0.0, &knobs, load);
            }
            for _ in 0..256 {
                let y = bank.process(amp, 0.0, &knobs, load);
                assert!(y.abs() < 1e-4, "{amp:?} leaked {y}");
            }
        }
    }

    #[test]
    fn switching_models_stays_finite_and_bounded() {
        let sr = 48_000.0;
        let mut bank = AmpBank::new(sr);
        let load = (92.0, 0.75);
        let mut peak = 0.0f32;
        for n in 0..4096 {
            let amp = AmpId::ALL[(n / 512) % AmpId::ALL.len()];
            let knobs = amp.default_knobs();
            let x = (n as f32 * 0.09).sin() * 0.25;
            let y = bank.process(amp, x, &knobs, load);
            assert!(y.is_finite());
            peak = peak.max(y.abs());
        }
        assert!(peak > 0.0 && peak < 32.0, "peak {peak}");
    }
}
