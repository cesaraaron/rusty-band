//! Offline fidelity harness: renders the 7 factory presets over a deterministic
//! synthetic DI plus a `-6 dBFS` backing sine and verifies finite output, DC
//! offset, True Peak ceiling and zero limiter gain reduction in normal use.

use crate::presets::{Preset, factory_presets};
use rb_dsp::chain::DspChain;
use rb_dsp::core::limiter::Limiter;
use rb_dsp::core::oversample::Oversampler4;
use rb_types::db_to_lin;
use rb_types::{MIX_HEADROOM, RigConfig};

/// Peak ceiling of the final mix limiter (-1 dBFS).
pub const CEILING: f32 = 0.891;
/// Backing track level used by the fidelity harness (-6 dBFS peak sine).
pub const BACKING_PEAK: f32 = 0.501_187_2;

/// One preset's measured fidelity report.
#[derive(Clone, Debug)]
pub struct FidelityReport {
    pub preset: String,
    pub frames: usize,
    pub finite: bool,
    pub peak: f32,
    pub true_peak_dbfs: f32,
    pub dc_dbfs: f32,
    pub limiter_gr_db: f32,
}

impl FidelityReport {
    /// True when every plan requirement holds:
    /// finite, DC < -60 dB, True Peak <= -1.0 dBFS, 0.0 dB limiter GR.
    pub fn passes(&self) -> bool {
        self.finite
            && self.dc_dbfs < -60.0
            && self.true_peak_dbfs <= -1.0 + 0.02
            && self.limiter_gr_db.abs() < 1e-4
    }
}

/// Deterministic synthetic guitar DI: decaying plucked harmonics / strums.
pub fn synthetic_di(sr: f32, frames: usize, amp: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    let plucks = 6usize;
    let pluck_period = (frames / plucks).max(1);
    for n in 0..frames {
        let t = n as f32 / sr.max(1.0);
        let local = (n % pluck_period) as f32 / sr;
        let env = (-6.0 * local).exp() * (1.0 - (-400.0 * local).exp());
        let f0 = 110.0 * 2f32.powf(((n / pluck_period) % 4) as f32 / 6.0);
        let mut s = (2.0 * std::f32::consts::PI * f0 * t).sin()
            + 0.45 * (2.0 * std::f32::consts::PI * 2.0 * f0 * t).sin()
            + 0.22 * (2.0 * std::f32::consts::PI * 3.0 * f0 * t).sin();
        s *= env * amp;
        out.push(if s.is_finite() { s } else { 0.0 });
    }
    out
}

fn backing_sine(sr: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| {
            let t = n as f32 / sr.max(1.0);
            (2.0 * std::f32::consts::PI * 196.0 * t).sin() * BACKING_PEAK
        })
        .collect()
}

fn render_preset(preset: &Preset, sr: f32, di: &[f32], backing: &[f32]) -> FidelityReport {
    let mut rig: RigConfig = preset.rig.clone();
    rig.sanitize();
    let mut chain = DspChain::new(sr, &rig);
    let mut limiter = Limiter::output_stage_at(sr, CEILING);
    let mut tp_l = Oversampler4::new(sr);
    let mut tp_r = Oversampler4::new(sr);
    let mut finite = true;
    let mut peak = 0.0f32;
    let mut true_peak = 0.0f32;
    let mut sum_l = 0.0f64;
    let mut sum_r = 0.0f64;
    let frames = di.len().min(backing.len());
    for n in 0..frames {
        let (pl, pr) = chain.process(di[n], &rig);
        let (ol, or) = limiter.process(
            (pl + backing[n]) * MIX_HEADROOM,
            (pr + backing[n]) * MIX_HEADROOM,
        );
        if !ol.is_finite() || !or.is_finite() {
            finite = false;
        }
        let l = if ol.is_finite() { ol } else { 0.0 };
        let r = if or.is_finite() { or } else { 0.0 };
        peak = peak.max(l.abs()).max(r.abs());
        for u in tp_l.upsample(l) {
            true_peak = true_peak.max(u.abs());
        }
        for u in tp_r.upsample(r) {
            true_peak = true_peak.max(u.abs());
        }
        sum_l += l as f64;
        sum_r += r as f64;
    }
    let gr = limiter.take_gr_db();
    let mean = ((sum_l / frames.max(1) as f64)
        .abs()
        .max((sum_r / frames.max(1) as f64).abs())) as f32;
    let dc_dbfs = if mean > 0.0 {
        20.0 * mean.log10()
    } else {
        -120.0
    };
    let true_peak_dbfs = if true_peak > 0.0 {
        20.0 * true_peak.log10()
    } else {
        -120.0
    };
    FidelityReport {
        preset: preset.name.clone(),
        frames,
        finite,
        peak,
        true_peak_dbfs,
        dc_dbfs,
        limiter_gr_db: gr,
    }
}

/// Run the harness for all factory presets at 48 kHz.
pub fn run_fidelity_harness() -> Vec<FidelityReport> {
    let sr = 48_000.0f32;
    let frames = 48_000usize; // 1 second
    let di = synthetic_di(sr, frames, 0.16);
    let backing = backing_sine(sr, frames);
    factory_presets()
        .iter()
        .map(|p| render_preset(p, sr, &di, &backing))
        .collect()
}

/// Render one preset (used by tests / examples for 44.1k / 96k stability).
pub fn render_preset_report(
    preset: &Preset,
    sr: f32,
    frames: usize,
    di_amp: f32,
) -> FidelityReport {
    let di = synthetic_di(sr, frames, di_amp);
    let backing = backing_sine(sr, frames);
    render_preset(preset, sr, &di, &backing)
}

/// Convert a linear amplitude to dBFS (helper for examples).
pub fn dbfs(v: f32) -> f32 {
    if v > 0.0 { 20.0 * v.log10() } else { -120.0 }
}

/// Keep `db_to_lin` re-export meaningful and checked by tests.
pub fn six_db_amplitude() -> f32 {
    db_to_lin(-6.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_seven_presets_pass_fidelity_criteria() {
        let reports = run_fidelity_harness();
        assert_eq!(reports.len(), 7);
        for r in &reports {
            assert!(
                r.passes(),
                "preset {} failed: finite={} peak={:.4} TP={:.2}dBFS DC={:.1}dB GR={:.4}dB",
                r.preset,
                r.finite,
                r.peak,
                r.true_peak_dbfs,
                r.dc_dbfs,
                r.limiter_gr_db
            );
        }
    }

    #[test]
    fn backing_reference_is_six_dbfs() {
        assert!((six_db_amplitude() - BACKING_PEAK).abs() < 1e-4);
    }

    #[test]
    fn presets_stay_finite_at_44k1_and_96k() {
        let presets = factory_presets();
        for sr in [44_100.0f32, 96_000.0] {
            for p in &presets {
                let r = render_preset_report(p, sr, (sr as usize) / 2, 0.12);
                assert!(r.finite, "{} @ {sr}", p.name);
                assert!(r.peak <= CEILING + 0.02, "{} peak {}", p.name, r.peak);
            }
        }
    }
}
