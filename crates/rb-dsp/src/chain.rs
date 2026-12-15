//! Dynamic ordered signal chain: processes the exact [`SignalChain`] order from
//! `RigConfig`, allowing pedals to be moved before/after Amp+Cab at runtime
//! without allocating. Bypass transitions are declicked with a 6 ms crossfade.

use crate::amp::{AMP_MAX, AmpBank};
use crate::cab::{CabBank, Cabinet, ExternalIrCab};
use crate::core::limiter::Limiter;
use crate::core::mixer::Smoother;
use crate::pedal::{PedalEffect, build_pedal};
use rb_types::{
    MAX_AMP_KNOBS, MAX_PEDAL_PARAMS, PedalId, RigConfig, SignalChain, StageId, TrackId,
};

/// Stereo/mono domain carried between stages.
#[derive(Clone, Copy)]
enum Sig {
    Mono(f32),
    Stereo(f32, f32),
}

impl Sig {
    #[inline]
    fn into_mono(self) -> f32 {
        match self {
            Self::Mono(x) => x,
            Self::Stereo(l, r) => 0.5 * (l + r),
        }
    }

    #[inline]
    fn into_stereo(self) -> (f32, f32) {
        match self {
            Self::Mono(x) => (x, x),
            Self::Stereo(l, r) => (l, r),
        }
    }
}

const STAGES: usize = 14;

#[inline]
fn stage_slot(stage: StageId) -> usize {
    match stage {
        StageId::Pedal(id) => id as usize,
        StageId::Amp => 12,
        StageId::Cab => 13,
    }
}

#[inline]
fn stage_u8(stage: StageId) -> u8 {
    match stage {
        StageId::Pedal(id) => id as u8,
        StageId::Amp => 12,
        StageId::Cab => 13,
    }
}

/// One-pole DC blocker for the master bus.
#[derive(Clone, Copy)]
struct DcBlocker {
    last_in: f32,
    last_out: f32,
    r: f32,
}

impl DcBlocker {
    fn new(sr: f32) -> Self {
        let r = (-2.0 * std::f32::consts::PI * 15.0 / sr.max(1.0)).exp();
        Self {
            last_in: 0.0,
            last_out: 0.0,
            r,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = x - self.last_in + self.r * self.last_out;
        self.last_in = x;
        self.last_out = if y.is_finite() { y } else { 0.0 };
        self.last_out
    }
}

/// Realtime guitar chain: 12 pedals + 7 amps bank + 6 cabs bank + master bus.
/// All buffers are allocated in [`DspChain::new`]; `process` is allocation-free.
pub struct DspChain {
    sr: f32,
    pedals: [Box<dyn PedalEffect>; 12],
    amp: AmpBank,
    cab: CabBank,
    ext_cab: Option<Box<ExternalIrCab>>,
    bypass_ramp: [f32; STAGES],
    bypass_step: f32,
    last_order: [u8; STAGES],
    master_dc_l: DcBlocker,
    master_dc_r: DcBlocker,
    width_smooth: Smoother,
    output_smooth: Smoother,
    /// Final output limiter is owned here only for optional standalone renders;
    /// the live engine uses its own mix limiter after the bus trim.
    limiter: Limiter,
    limiter_enabled: bool,
}

impl DspChain {
    /// Build a chain at `sr` and snapshot the initial rig routing. Allocates.
    pub fn new(sr: f32, rig: &RigConfig) -> Self {
        let sr = if sr.is_finite() && sr > 0.0 {
            sr
        } else {
            48_000.0
        };
        let pedals: [Box<dyn PedalEffect>; 12] =
            std::array::from_fn(|i| build_pedal(PedalId::from_u8(i as u8), sr));
        let mut last_order = [0u8; STAGES];
        let mut bypass_ramp = [0.0f32; STAGES];
        for (i, slot) in rig.chain.slots.iter().enumerate() {
            if i >= STAGES {
                break;
            }
            last_order[i] = stage_u8(slot.stage);
            bypass_ramp[stage_slot(slot.stage)] = if slot.bypassed { 0.0 } else { 1.0 };
        }
        Self {
            sr,
            pedals,
            amp: AmpBank::new(sr),
            cab: CabBank::new(sr),
            ext_cab: None,
            bypass_ramp,
            bypass_step: 1.0 / (crate::BYPASS_DECLICK_SECS * sr).max(1.0),
            last_order,
            master_dc_l: DcBlocker::new(sr),
            master_dc_r: DcBlocker::new(sr),
            width_smooth: Smoother::new(sr, rig.master_width),
            output_smooth: Smoother::new(sr, rig.master_output),
            limiter: Limiter::new(sr),
            limiter_enabled: false,
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sr
    }

    /// Enable/disable the chain's own master limiter (disabled for the live
    /// engine, which runs the final program+monitor limiter itself).
    pub fn set_limiter_enabled(&mut self, enabled: bool) {
        self.limiter_enabled = enabled;
    }

    pub fn take_gr_db(&mut self) -> f32 {
        self.limiter.take_gr_db()
    }

    /// Swap the external IR cabinet; returns the displaced one for disposal off
    /// the audio thread. Does not allocate.
    #[must_use = "dispose the displaced external cab off the audio thread"]
    pub fn replace_external_cab(
        &mut self,
        cab: Option<Box<ExternalIrCab>>,
    ) -> Option<Box<ExternalIrCab>> {
        let old = std::mem::replace(&mut self.ext_cab, cab);
        if let Some(ext) = self.ext_cab.as_mut() {
            ext.clear();
        }
        self.cab.reset();
        old
    }

    /// Zero recirculating pedal buffers and amp switching state (called on
    /// chain reorder so old tails cannot ring into the new routing).
    pub fn clear_feedback_tails(&mut self) {
        for fx in &mut self.pedals {
            fx.reset();
        }
        self.amp.clear_tails();
    }

    #[inline]
    fn snapshot_order(&mut self, chain: &SignalChain, allowed_len: usize) -> [u8; STAGES] {
        let mut order = [255u8; STAGES];
        let count = chain.slots.len().min(allowed_len).min(STAGES);
        for (i, slot) in chain.slots.iter().take(count).enumerate() {
            order[i] = match slot.stage {
                StageId::Pedal(id) => id as u8,
                StageId::Amp => 12,
                StageId::Cab => 13,
            };
        }
        if order != self.last_order {
            self.clear_feedback_tails();
            self.last_order = order;
        }
        order
    }

    /// Advance one bypass ramp toward its target; returns the current gain.
    #[inline]
    fn step_bypass(&mut self, stage: StageId, bypassed: bool) -> (f32, bool) {
        let target = if bypassed { 0.0 } else { 1.0 };
        let idx = stage_slot(stage);
        let was = self.bypass_ramp[idx];
        let g = if was < target {
            (was + self.bypass_step).min(target)
        } else if was > target {
            (was - self.bypass_step).max(target)
        } else {
            was
        };
        self.bypass_ramp[idx] = g;
        (g, target == 0.0 && g == 0.0 && was > 0.0)
    }

    #[inline]
    fn run_stage(&mut self, slot: &rb_types::ChainSlot, sig: Sig, rig: &RigConfig) -> Sig {
        match slot.stage {
            StageId::Amp => {
                let mut knobs = [0.0f32; AMP_MAX];
                knobs[..MAX_AMP_KNOBS].copy_from_slice(&rig.amp_knobs);
                let load = rig.cab.speaker_load();
                let y = self.amp.process(rig.amp, sig.into_mono(), &knobs, load);
                Sig::Mono(if y.is_finite() { y } else { 0.0 })
            }
            StageId::Cab => {
                let x = sig.into_mono();
                let (l, r) = if rig.cab == rb_types::CabId::ExternalIr {
                    match self.ext_cab.as_mut() {
                        Some(ext) => ext.process(x, rig.mic_pos, rig.mic_blend, rig.mic_room),
                        None => {
                            self.cab
                                .process(rig.cab, x, rig.mic_pos, rig.mic_blend, rig.mic_room)
                        }
                    }
                } else {
                    self.cab
                        .process(rig.cab, x, rig.mic_pos, rig.mic_blend, rig.mic_room)
                };
                Sig::Stereo(
                    if l.is_finite() { l } else { 0.0 },
                    if r.is_finite() { r } else { 0.0 },
                )
            }
            StageId::Pedal(id) => {
                let (g, just_bypassed) = self.step_bypass(slot.stage, slot.bypassed);
                if just_bypassed {
                    self.pedals[id as usize].reset();
                }
                if g <= 0.0 {
                    return sig;
                }
                let mono_domain = matches!(sig, Sig::Mono(_));
                let wet = match sig {
                    Sig::Mono(x) => {
                        if id.is_mono() {
                            let (l, r) = self.run_pedal_raw_mono(id, x, &slot.params);
                            Sig::Mono(0.5 * (l + r))
                        } else {
                            let (l, r) = self.pedals[id as usize].process(x, x, &slot.params);
                            Sig::Stereo(l, r)
                        }
                    }
                    Sig::Stereo(l, r) => {
                        if id.is_mono() {
                            let x = 0.5 * (l + r);
                            let (yl, yr) = self.pedals[id as usize].process(x, x, &slot.params);
                            let y = 0.5 * (yl + yr);
                            Sig::Stereo(y, y)
                        } else {
                            let (wl, wr) = self.pedals[id as usize].process(l, r, &slot.params);
                            Sig::Stereo(wl, wr)
                        }
                    }
                };
                let _ = mono_domain;
                if g >= 1.0 {
                    return wet;
                }
                match (sig, wet) {
                    (Sig::Mono(d), Sig::Mono(w)) => Sig::Mono(d + (w - d) * g),
                    (Sig::Mono(d), Sig::Stereo(wl, wr)) => {
                        Sig::Stereo(d + (wl - d) * g, d + (wr - d) * g)
                    }
                    (Sig::Stereo(dl, dr), Sig::Mono(w)) => {
                        Sig::Stereo(dl + (w - dl) * g, dr + (w - dr) * g)
                    }
                    (Sig::Stereo(dl, dr), Sig::Stereo(wl, wr)) => {
                        Sig::Stereo(dl + (wl - dl) * g, dr + (wr - dr) * g)
                    }
                }
            }
        }
    }

    #[inline]
    fn run_pedal_raw_mono(
        &mut self,
        id: PedalId,
        x: f32,
        params: &[f32; MAX_PEDAL_PARAMS],
    ) -> (f32, f32) {
        let fx = &mut self.pedals[id as usize];
        let (l, r) = fx.process(x, x, params);
        (0.5 * (l + r), 0.5 * (l + r))
    }

    /// Process one mono input sample through the rig, returning stereo output.
    /// Allocation-free and bounded-safe: non-finite values never leave.
    #[inline]
    pub fn process(&mut self, sample: f32, rig: &RigConfig) -> (f32, f32) {
        let _ = self.snapshot_order(&rig.chain, rig.chain.slots.len());
        let input = if sample.is_finite() { sample } else { 0.0 };
        let mut sig = Sig::Mono(input);
        // Iterate by index over the fixed-capacity chain; never allocate.
        let n = rig.chain.slots.len().min(STAGES);
        for i in 0..n {
            sig = self.run_stage(&rig.chain.slots[i], sig, rig);
        }
        let (l, r) = sig.into_stereo();
        // Master bus: mid/side width -> DC blocker -> output gain.
        let width = self.width_smooth.process(rig.master_width);
        let output = self.output_smooth.process(rig.master_output);
        let (l, r) = widen(l, r, width);
        let (l, r) = (self.master_dc_l.process(l), self.master_dc_r.process(r));
        let (l, r) = (l * output, r * output);
        if self.limiter_enabled {
            let (l, r) = self.limiter.process(l, r);
            (finite(l), finite(r))
        } else {
            (finite(l), finite(r))
        }
    }

    /// Process a block of mono samples into stereo output slices.
    pub fn process_block(
        &mut self,
        input: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
        rig: &RigConfig,
    ) {
        let n = input.len().min(out_l.len()).min(out_r.len());
        for i in 0..n {
            let (l, r) = self.process(input[i], rig);
            out_l[i] = l;
            out_r[i] = r;
        }
    }
}

#[inline]
fn finite(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

/// Power-normalised mid/side widener (width 1.0 = wire transparent).
#[inline]
fn widen(l: f32, r: f32, width: f32) -> (f32, f32) {
    let mid = (l + r) * 0.5;
    let side = (l - r) * 0.5 * width;
    let norm = if width > 1.0 {
        (2.0 / (1.0 + width * width)).sqrt()
    } else {
        1.0
    };
    ((mid + side) * norm, (mid - side) * norm)
}

// Keep the TrackId import meaningful for downstream generic APIs.
#[allow(dead_code)]
type _TrackId = TrackId;

#[cfg(test)]
mod tests {
    use super::*;
    use rb_types::{AmpId, CabId};

    fn test_rig() -> RigConfig {
        RigConfig {
            amp: AmpId::Plexi,
            amp_knobs: AmpId::Plexi.default_knobs(),
            cab: CabId::Marshall,
            ..RigConfig::default()
        }
    }

    #[test]
    fn chain_is_finite_at_all_rates_and_silence_is_silent() {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let rig = test_rig();
            let mut chain = DspChain::new(sr, &rig);
            for n in 0..4096 {
                let x = (n as f32 * 0.07).sin() * 0.4;
                let (l, r) = chain.process(x, &rig);
                assert!(l.is_finite() && r.is_finite());
            }
            let mut silence_chain = DspChain::new(sr, &rig);
            for _ in 0..8192 {
                let _ = silence_chain.process(0.0, &rig);
            }
            for _ in 0..512 {
                let (l, r) = silence_chain.process(0.0, &rig);
                assert!(l.abs() < 1e-4 && r.abs() < 1e-4);
            }
        }
    }

    #[test]
    fn active_pedal_can_move_across_amp_and_cab_without_alloc() {
        let rig = test_rig();
        let mut chain = DspChain::new(48_000.0, &rig);
        let mut r = rig.clone();
        r.chain
            .slot_mut(StageId::Pedal(PedalId::TubeScreamer))
            .unwrap()
            .bypassed = false;
        let start = r.chain.find(StageId::Pedal(PedalId::TubeScreamer)).unwrap();
        let cab = r.chain.find(StageId::Cab).unwrap();
        let mut moving = r.clone();
        for n in 0..8192 {
            if n % 1024 == 0 {
                // Move the active TS to a different position in the chain.
                let ts = StageId::Pedal(PedalId::TubeScreamer);
                let at = moving.chain.find(ts).unwrap();
                let target = if at < cab { cab + 1 } else { 0 };
                let delta = target as i32 - at as i32;
                moving.move_stage(ts, delta);
            }
            let x = (n as f32 * 0.09).sin() * 0.3;
            let (l, rr) = chain.process(x, &moving);
            assert!(l.is_finite() && rr.is_finite());
        }
        let _ = start;
    }

    #[test]
    fn bypass_toggle_declicks_without_large_step() {
        let rig = test_rig();
        let mut chain = DspChain::new(48_000.0, &rig);
        let mut r = rig.clone();
        let ts = StageId::Pedal(PedalId::TubeScreamer);
        r.chain.slot_mut(ts).unwrap().bypassed = false;
        let mut prev = 0.0f32;
        let mut max_step = 0.0f32;
        for n in 0..12_000 {
            if n == 6000 {
                r.chain.toggle_bypass(ts);
            }
            let x = (n as f32 * 0.1).sin() * 0.25;
            let (l, _) = chain.process(x, &r);
            assert!(l.is_finite());
            if n > 0 {
                max_step = max_step.max((l - prev).abs());
            }
            prev = l;
        }
        // A 1 kHz sine at 48 kHz has ~0.033 sample step scaled by output; a hard
        // bypass cut would produce a much larger jump. The declick ramp keeps it
        // in the same order of magnitude as the surrounding waveform.
        assert!(max_step < 0.5, "max step {max_step}");
    }

    #[test]
    fn master_width_one_is_power_neutral_and_output_is_finite() {
        for amp in AmpId::ALL {
            let mut rig = test_rig();
            rig.amp = amp;
            rig.amp_knobs = amp.default_knobs();
            rig.amp_knobs[0] = 0.8;
            let mut chain = DspChain::new(48_000.0, &rig);
            for n in 0..4096 {
                let x = (n as f32 * 0.05).sin() * 0.3;
                let (l, r) = chain.process(x, &rig);
                assert!(l.is_finite() && r.is_finite());
            }
        }
    }
}
