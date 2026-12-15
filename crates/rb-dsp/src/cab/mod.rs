//! The 6 golden-era guitar cabinets, synthesized IR builder and external IR loader.

pub mod common;
pub use common::*;

pub mod external;
pub mod fender;
pub mod ir;
pub mod marshall;
pub mod supro;
pub mod tweed;
pub mod vox;
pub mod wem;

pub use external::{ExternalIrCab, LIVE_MAX_IR_LEN, LoadedIr, MAX_IR_LEN, load_ir};
pub use fender::FenderCab;
pub use marshall::MarshallCab;
pub use supro::SuproCab;
pub use tweed::TweedCab;
pub use vox::VoxCab;
pub use wem::WemCab;

use rb_types::CabId;

/// Mono amp sample → stereo mic'd cabinet output.
pub trait Cabinet: Send {
    /// `mic_pos` moves the close mic edge→centre, `blend` crossfades SM57 into
    /// R121 ribbon, and `room` adds ambient room capture.
    fn process(&mut self, sample: f32, mic_pos: f32, blend: f32, room: f32) -> (f32, f32);
}

/// Owns all six cabinet instances so filter state survives model switches and
/// transitions are declicked with a short crossfade.
pub struct CabBank {
    marshall: MarshallCab,
    wem: WemCab,
    vox: VoxCab,
    fender: FenderCab,
    supro: SuproCab,
    tweed: TweedCab,
    live: Option<CabId>,
    fading: Option<CabId>,
    ramp: f32,
    ramp_step: f32,
    fade_preroll: f32,
}

impl CabBank {
    pub fn new(sr: f32) -> Self {
        let ramp_step = 1.0 / (crate::BYPASS_DECLICK_SECS * sr).max(1.0);
        let mut bank = Self {
            marshall: MarshallCab::new(sr),
            wem: WemCab::new(sr),
            vox: VoxCab::new(sr),
            fender: FenderCab::new(sr),
            supro: SuproCab::new(sr),
            tweed: TweedCab::new(sr),
            live: None,
            fading: None,
            ramp: 1.0,
            ramp_step,
            fade_preroll: (crate::core::conv::latency() as f32 + (0.00025 * sr).ceil()) * ramp_step,
        };
        let (fs, q) = CabId::Marshall.speaker_load();
        bank.marshall.set_resonance(fs, q);
        let (fs, q) = CabId::Wem.speaker_load();
        bank.wem.set_resonance(fs, q);
        let (fs, q) = CabId::Vox.speaker_load();
        bank.vox.set_resonance(fs, q);
        let (fs, q) = CabId::Fender.speaker_load();
        bank.fender.set_resonance(fs, q);
        let (fs, q) = CabId::Supro.speaker_load();
        bank.supro.set_resonance(fs, q);
        let (fs, q) = CabId::Tweed.speaker_load();
        bank.tweed.set_resonance(fs, q);
        bank
    }

    pub(crate) fn reset(&mut self) {
        self.live = None;
        self.fading = None;
        self.ramp = 1.0;
    }

    #[inline]
    fn run(
        &mut self,
        model: CabId,
        sample: f32,
        mic_pos: f32,
        blend: f32,
        room: f32,
    ) -> (f32, f32) {
        match model {
            CabId::Marshall | CabId::ExternalIr => {
                self.marshall.process(sample, mic_pos, blend, room)
            }
            CabId::Wem => self.wem.process(sample, mic_pos, blend, room),
            CabId::Vox => self.vox.process(sample, mic_pos, blend, room),
            CabId::Fender => self.fender.process(sample, mic_pos, blend, room),
            CabId::Supro => self.supro.process(sample, mic_pos, blend, room),
            CabId::Tweed => self.tweed.process(sample, mic_pos, blend, room),
        }
    }

    fn clear_cab(&mut self, model: CabId) {
        match model {
            CabId::Marshall | CabId::ExternalIr => self.marshall.clear(),
            CabId::Wem => self.wem.clear(),
            CabId::Vox => self.vox.clear(),
            CabId::Fender => self.fender.clear(),
            CabId::Supro => self.supro.clear(),
            CabId::Tweed => self.tweed.clear(),
        }
    }

    #[inline]
    pub fn process(
        &mut self,
        model: CabId,
        sample: f32,
        mic_pos: f32,
        blend: f32,
        room: f32,
    ) -> (f32, f32) {
        if self.live != Some(model) {
            self.clear_cab(model);
            self.fading = self.live;
            self.ramp = -self.fade_preroll;
            self.live = Some(model);
        }
        let out = self.run(model, sample, mic_pos, blend, room);
        let Some(old) = self.fading else {
            return out;
        };
        if self.ramp >= 1.0 {
            self.fading = None;
            return out;
        }
        let prev = self.run(old, sample, mic_pos, blend, room);
        let g = self.ramp.clamp(0.0, 1.0);
        self.ramp = (self.ramp + self.ramp_step).min(1.0);
        (prev.0 + (out.0 - prev.0) * g, prev.1 + (out.1 - prev.1) * g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cab_is_finite_and_stable_across_rates() {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let mut bank = CabBank::new(sr);
            for cab in CabId::ALL {
                for n in 0..2048 {
                    let x = (n as f32 * 0.08).sin() * 0.3;
                    let (l, r) = bank.process(cab, x, 0.4, 0.0, 0.0);
                    assert!(l.is_finite() && r.is_finite(), "{cab:?} @ {sr}");
                }
            }
        }
    }

    #[test]
    fn silence_in_stays_silent_after_tails_settle() {
        let sr = 48_000.0;
        let mut bank = CabBank::new(sr);
        for cab in CabId::ALL {
            for _ in 0..4096 {
                let _ = bank.process(cab, 0.0, 0.4, 0.0, 0.0);
            }
            for _ in 0..512 {
                let (l, r) = bank.process(cab, 0.0, 0.4, 0.0, 0.0);
                assert!(l.abs() < 1e-5 && r.abs() < 1e-5);
            }
        }
    }

    #[test]
    fn cab_switching_is_bounded() {
        let sr = 48_000.0;
        let mut bank = CabBank::new(sr);
        let mut peak = 0.0f32;
        for n in 0..4096 {
            let cab = CabId::ALL[(n / 700) % CabId::ALL.len()];
            let x = (n as f32 * 0.13).sin() * 0.25;
            let (l, r) = bank.process(cab, x, 0.4, 0.2, 0.1);
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak > 0.0 && peak < 16.0);
    }
}
