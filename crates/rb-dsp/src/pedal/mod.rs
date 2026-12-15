//! Classic stompboxes and shared pedal infrastructure.
//!
//! Every pedal implements the object-safe [`PedalEffect`] trait, processing a
//! stereo pair (mono pedals sum to mono and duplicate back) with normalized
//! parameters (`0.0..=1.0`) matching [`rb_types::PedalId::params`].

use rb_types::{MAX_PEDAL_PARAMS, PedalId};

pub mod common;
pub use common::*;

pub mod chorus;
pub mod clean_boost;
pub mod compressor;
pub mod delay;
pub mod flanger;
pub mod fuzz;
pub mod noise_gate;
pub mod phaser;
pub mod reverb;
pub mod rotary;
pub mod spring;
pub mod tremolo;
pub mod tube_screamer;
pub mod wah;

pub use chorus::Chorus;
pub use clean_boost::CleanBoost;
pub use compressor::Compressor;
pub use delay::Delay;
pub use flanger::Flanger;
pub use fuzz::Fuzz;
pub use noise_gate::NoiseGate;
pub use phaser::Phaser;
pub use reverb::Reverb;
pub use rotary::Rotary;
pub use spring::SpringReverb;
pub use tremolo::Tremolo;
pub use tube_screamer::TubeScreamer;
pub use wah::Wah;

/// Stereo, allocation-free effect interface. Parameters are normalized `0..=1`.
pub trait PedalEffect: Send {
    fn process(
        &mut self,
        l: f32,
        r: f32,
        params: &[f32; MAX_PEDAL_PARAMS],
    ) -> (f32, f32);

    /// Drop recirculating buffers (called on reorder / full bypass).
    fn reset(&mut self) {}
}

/// Construct the boxed effect for a catalog pedal at a sample rate.
/// Allocates: control thread only, never the audio callback.
pub fn build_pedal(id: PedalId, sr: f32) -> Box<dyn PedalEffect> {
    match id {
        PedalId::NoiseGate => Box::new(NoiseGate::new(sr)),
        PedalId::Wah => Box::new(Wah::new(sr)),
        PedalId::Compressor => Box::new(Compressor::new(sr)),
        PedalId::Fuzz => Box::new(Fuzz::new(sr)),
        PedalId::TubeScreamer => Box::new(TubeScreamer::new(sr)),
        PedalId::CleanBoost => Box::new(CleanBoost::new(sr)),
        PedalId::Phaser => Box::new(Phaser::new(sr)),
        PedalId::Flanger => Box::new(Flanger::new(sr)),
        PedalId::Chorus => Box::new(Chorus::new(sr)),
        PedalId::Rotary => Box::new(Rotary::new(sr)),
        PedalId::Delay => Box::new(Delay::new(sr)),
        PedalId::Reverb => Box::new(Reverb::new(sr)),
    }
}

#[inline]
fn p(params: &[f32; MAX_PEDAL_PARAMS], i: usize) -> f32 {
    params.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0)
}

#[inline]
fn mono_pair(y: f32) -> (f32, f32) {
    if y.is_finite() { (y, y) } else { (0.0, 0.0) }
}

#[inline]
fn sanitize_pair(l: f32, r: f32) -> (f32, f32) {
    (
        if l.is_finite() { l } else { 0.0 },
        if r.is_finite() { r } else { 0.0 },
    )
}

impl PedalEffect for NoiseGate {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let x = 0.5 * (l + r);
        mono_pair(NoiseGate::process(self, x, p(params, 0), p(params, 1)))
    }
}

impl PedalEffect for Wah {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let x = 0.5 * (l + r);
        // mode = 0 (auto envelope wah), treadle position unused.
        mono_pair(Wah::process(
            self,
            x,
            p(params, 0),
            p(params, 1),
            p(params, 2),
            p(params, 3),
            0.0,
            0.5,
        ))
    }
}

impl PedalEffect for Compressor {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let x = 0.5 * (l + r);
        mono_pair(Compressor::process(
            self,
            x,
            p(params, 0),
            p(params, 1),
            p(params, 2),
            p(params, 3),
        ))
    }
}

impl PedalEffect for Fuzz {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let x = 0.5 * (l + r);
        mono_pair(Fuzz::process(
            self,
            x,
            p(params, 0),
            p(params, 1),
            p(params, 2),
            p(params, 3),
            p(params, 4),
            p(params, 5),
        ))
    }
}

impl PedalEffect for TubeScreamer {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let x = 0.5 * (l + r);
        mono_pair(TubeScreamer::process(
            self,
            x,
            p(params, 0),
            p(params, 1),
            p(params, 2),
        ))
    }
}

impl PedalEffect for CleanBoost {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let x = 0.5 * (l + r);
        mono_pair(CleanBoost::process(
            self,
            x,
            p(params, 0),
            p(params, 1),
            p(params, 2),
        ))
    }
}

impl PedalEffect for Phaser {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let (l, r) = Phaser::process(
            self,
            l,
            r,
            p(params, 0),
            p(params, 1),
            p(params, 2),
            p(params, 3),
            p(params, 4),
        );
        sanitize_pair(l, r)
    }

    fn reset(&mut self) {
        self.clear_buffers();
    }
}

impl PedalEffect for Flanger {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let (l, r) = Flanger::process(
            self,
            l,
            r,
            p(params, 0),
            p(params, 1),
            p(params, 2),
            p(params, 3),
            p(params, 4),
        );
        sanitize_pair(l, r)
    }

    fn reset(&mut self) {
        self.clear_buffers();
    }
}

impl PedalEffect for Chorus {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let (l, r) = Chorus::process(self, l, r, p(params, 0), p(params, 1), p(params, 2));
        sanitize_pair(l, r)
    }

    fn reset(&mut self) {
        self.clear_buffers();
    }
}

impl PedalEffect for Rotary {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let (l, r) = Rotary::process(
            self,
            l,
            r,
            p(params, 0),
            p(params, 1),
            p(params, 2),
            p(params, 3),
            p(params, 4),
        );
        sanitize_pair(l, r)
    }

    fn reset(&mut self) {
        self.clear_buffers();
    }
}

impl PedalEffect for Delay {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let (l, r) = Delay::process(
            self,
            l,
            r,
            p(params, 0),
            p(params, 1),
            p(params, 2),
            p(params, 3),
        );
        sanitize_pair(l, r)
    }

    fn reset(&mut self) {
        self.clear_buffers();
    }
}

impl PedalEffect for Reverb {
    fn process(&mut self, l: f32, r: f32, params: &[f32; MAX_PEDAL_PARAMS]) -> (f32, f32) {
        let (l, r) = Reverb::process(self, l, r, p(params, 0), p(params, 1), p(params, 2));
        sanitize_pair(l, r)
    }

    fn reset(&mut self) {
        self.clear_buffers();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pedal_is_finite_and_stable_across_sample_rates() {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            for id in PedalId::ALL {
                let mut fx = build_pedal(id, sr);
                let params = id.default_params();
                for n in 0..2048 {
                    let x = (n as f32 * 0.07).sin() * 0.5;
                    let (l, r) = fx.process(x, -x, &params);
                    assert!(l.is_finite() && r.is_finite(), "{id:?} @ {sr}");
                }
            }
        }
    }

    #[test]
    fn every_pedal_passes_silence_to_silence() {
        for sr in [44_100.0, 48_000.0] {
            for id in PedalId::ALL {
                let mut fx = build_pedal(id, sr);
                let params = id.default_params();
                // Let stateful startup transients settle, then silence must stay silent.
                for _ in 0..2048 {
                    let _ = fx.process(0.0, 0.0, &params);
                }
                for _ in 0..256 {
                    let (l, r) = fx.process(0.0, 0.0, &params);
                    assert!(l.abs() < 1e-4 && r.abs() < 1e-4, "{id:?} leaked {l} {r}");
                }
            }
        }
    }

    #[test]
    fn default_parameters_produce_bounded_gain() {
        for sr in [48_000.0] {
            for id in PedalId::ALL {
                let mut fx = build_pedal(id, sr);
                let params = id.default_params();
                let mut peak = 0.0f32;
                for n in 0..4096 {
                    let x = (n as f32 * 0.1).sin() * 0.25;
                    let (l, r) = fx.process(x, x, &params);
                    peak = peak.max(l.abs()).max(r.abs());
                }
                assert!(peak.is_finite() && peak < 16.0, "{id:?} peak {peak}");
            }
        }
    }
}
