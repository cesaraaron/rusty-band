//! Shared mix-bus primitives: the post-rig guitar high-pass, stereo balance,
//! and a click-free parameter smoother.
//!
//! These are deliberately tiny and allocation-free so the realtime callback can
//! hold them directly and the offline exporter can run the exact same maths.

use crate::core::biquad::Biquad;

/// Butterworth Q for a 2nd-order high-pass. `1/√2` is maximally flat (no
/// passband ripple), which is what a mix-clearing HPF wants.
const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Smoothing time for the parameter ramps below. 5 ms is long enough to hide a
/// fader/key step and short enough to feel immediate.
const SMOOTH_SECS: f32 = 0.005;

/// A stereo high-pass pair sharing one [`GuitarHpf`] setting.
///
/// `Off` bypasses the filters entirely (bit-identical), and re-enabling clears
/// the frozen state so a long-bypassed filter cannot dump stale samples.
pub struct StereoHpf {
    sr: f32,
    mode: GuitarHpf,
    l: Biquad,
    r: Biquad,
    /// Dry→wet crossfade, so switching `Off` in or out cannot step the signal.
    mix: Smoother,
    mix_target: f32,
}

impl StereoHpf {
    pub fn new(sr: f32, mode: GuitarHpf) -> Self {
        let wet = if mode == GuitarHpf::Off { 0.0 } else { 1.0 };
        let mut hp = Self {
            sr,
            mode: GuitarHpf::Off,
            l: Biquad::highpass(sr, 80.0, BUTTERWORTH_Q),
            r: Biquad::highpass(sr, 80.0, BUTTERWORTH_Q),
            mix: Smoother::new(sr, wet),
            mix_target: wet,
        };
        hp.set_mode(mode);
        hp
    }

    pub fn mode(&self) -> GuitarHpf {
        self.mode
    }

    /// Retune in place. Preserves state across a corner change; a transition
    /// from `Off` clears it (there is no meaningful history to preserve) and
    /// crossfades in over the smoother's 5 ms.
    pub fn set_mode(&mut self, mode: GuitarHpf) {
        if mode == self.mode {
            return;
        }
        let was_off = self.mode == GuitarHpf::Off;
        self.mode = mode;
        if let Some(hz) = mode.cutoff_hz() {
            self.l.set_highpass(self.sr, hz, BUTTERWORTH_Q);
            self.r.set_highpass(self.sr, hz, BUTTERWORTH_Q);
            if was_off {
                self.l.clear();
                self.r.clear();
            }
            self.mix_target = 1.0;
        } else {
            // Fade the wet path out; keep processing until it reaches zero.
            self.mix_target = 0.0;
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let mix = self.mix.process(self.mix_target);
        if mix <= 0.0 {
            return (l, r);
        }
        let (wl, wr) = (self.l.process(l), self.r.process(r));
        (l + (wl - l) * mix, r + (wr - r) * mix)
    }
}

/// Post-rig guitar high-pass mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GuitarHpf {
    #[default]
    Off,
    Hz80,
    Hz100,
    Hz120,
}

impl GuitarHpf {
    /// The corner frequency in Hz, or `None` when bypassed.
    pub fn cutoff_hz(self) -> Option<f32> {
        match self {
            Self::Off => None,
            Self::Hz80 => Some(80.0),
            Self::Hz100 => Some(100.0),
            Self::Hz120 => Some(120.0),
        }
    }

    /// Cycle Off -> 80 -> 100 -> 120 -> Off.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Hz80,
            Self::Hz80 => Self::Hz100,
            Self::Hz100 => Self::Hz120,
            Self::Hz120 => Self::Off,
        }
    }

    /// Compact UI label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Hz80 => "80",
            Self::Hz100 => "100",
            Self::Hz120 => "120",
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Hz80 => 1,
            Self::Hz100 => 2,
            Self::Hz120 => 3,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Hz80,
            2 => Self::Hz100,
            3 => Self::Hz120,
            _ => Self::Off,
        }
    }
}

/// Stereo balance gains for a pan position in `[-1, 1]`.
///
/// This is the balance law, not constant-power: centre is unity on both sides
/// (`1.0 / 1.0`), so a centred stereo source stays bit-identical, and a hard pan
/// leaves the opposite channel silent. That is the right law for an already
/// mixed stereo source (imports, the cab-simmed guitar); a mono source would
/// want `cos/sin` instead, but every bus here is stereo.
#[inline]
pub fn stereo_balance(pan: f32) -> (f32, f32) {
    let pan = if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0))
}

/// A one-pole smoother with a 5 ms time constant.
///
/// The audio thread calls [`Self::process`] once per frame; the value converges
/// toward the target without ever stepping, so a fader move cannot zipper.
#[derive(Clone, Copy, Debug)]
pub struct Smoother {
    current: f32,
    coeff: f32,
}

impl Smoother {
    pub fn new(sr: f32, initial: f32) -> Self {
        Self {
            current: if initial.is_finite() { initial } else { 0.0 },
            coeff: 1.0 - (-1.0 / (SMOOTH_SECS * sr.max(1.0))).exp(),
        }
    }

    /// Snap to a value without smoothing (used when a track is installed and
    /// there is no previous position to glide from).
    pub fn reset(&mut self, value: f32) {
        if value.is_finite() {
            self.current = value;
        }
    }

    pub fn current(&self) -> f32 {
        self.current
    }

    #[inline]
    pub fn process(&mut self, target: f32) -> f32 {
        // A non-finite target (corrupt session value, diverged filter) must not
        // latch the smoother at NaN: ignore it and keep the last good value.
        if !target.is_finite() {
            return self.current;
        }
        self.current += self.coeff * (target - self.current);
        // Snap once the remainder is below audibility: a pure exponential
        // never reaches its target, and a muted slot should be exactly zero.
        if (target - self.current).abs() < 1.0e-4 {
            self.current = target;
        }
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_balance_is_unity_at_centre_and_hard_at_the_edges() {
        assert_eq!(stereo_balance(0.0), (1.0, 1.0));
        assert_eq!(stereo_balance(-1.0), (1.0, 0.0));
        assert_eq!(stereo_balance(1.0), (0.0, 1.0));
        let (l, r) = stereo_balance(-0.5);
        assert!((l - 1.0).abs() < 1e-6);
        assert!((r - 0.5).abs() < 1e-6);
    }

    #[test]
    fn smoother_converges_without_clicking() {
        let sr = 48_000.0;
        let mut s = Smoother::new(sr, 1.0);
        let mut prev = s.current();
        for _ in 0..(sr * 0.05) as usize {
            let v = s.process(0.0);
            assert!(
                (v - prev).abs() < 0.01,
                "a 5 ms smoother stepped by {}",
                (v - prev).abs()
            );
            prev = v;
        }
        assert_eq!(s.current(), 0.0, "mute must settle at exactly zero");
    }

    #[test]
    fn smoother_ignores_non_finite_targets() {
        let mut s = Smoother::new(48_000.0, 0.5);
        assert_eq!(s.process(f32::NAN), 0.5);
        assert_eq!(s.process(f32::INFINITY), 0.5);
        assert_eq!(s.process(f32::NEG_INFINITY), 0.5);
        assert_eq!(stereo_balance(f32::NAN), (1.0, 1.0));
        let nan_initial = Smoother::new(48_000.0, f32::NAN);
        assert!(nan_initial.current().is_finite());
    }

    #[test]
    fn off_is_bit_identical_and_80_hz_cuts_the_low_end() {
        // Off: untouched samples.
        let mut off = StereoHpf::new(48_000.0, GuitarHpf::Off);
        assert_eq!(off.process(0.25, -0.5), (0.25, -0.5));

        // 80 Hz: a 40 Hz tone is attenuated, a 1 kHz tone passes.
        let sr = 48_000.0;
        let mut low_hp = StereoHpf::new(sr, GuitarHpf::Hz80);
        let mut high_hp = StereoHpf::new(sr, GuitarHpf::Hz80);
        let mut peak_low = 0.0f32;
        let mut peak_high = 0.0f32;
        for i in 0..(sr as usize) {
            let t = i as f32 / sr;
            let low = (2.0 * std::f32::consts::PI * 40.0 * t).sin() * 0.5;
            let high = (2.0 * std::f32::consts::PI * 1_000.0 * t).sin() * 0.5;
            let (lo, _) = low_hp.process(low, low);
            let (hi, _) = high_hp.process(high, high);
            if i > 2_000 {
                peak_low = peak_low.max(lo.abs());
                peak_high = peak_high.max(hi.abs());
            }
        }
        assert!(peak_low < 0.15, "40 Hz should be well down: {peak_low}");
        assert!(peak_high > 0.45, "1 kHz should pass: {peak_high}");
    }
}
