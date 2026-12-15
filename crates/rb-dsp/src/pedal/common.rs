use crate::core::biquad::Biquad;
use std::f32::consts::PI;

const PARAM_EPSILON: f32 = 0.001;

/// Has a control moved far enough since we last acted on it to justify a rebuild?
#[inline]
pub fn param_changed(new: f32, last: f32) -> bool {
    (new - last).abs() > PARAM_EPSILON
}

/// Constant-power wet/dry gains for a **decorrelated** wet path (reverb, delay):
/// returns `(dry, wet)` with `dry² + wet² = 1`, so the middle of the knob is neither
/// the −3 dB power dip of a plain linear fader nor a boost.
///
/// This normalises the **linear** crossfade to constant power rather than using the
/// `cos/sin` equal-power law, which matters: it **preserves the linear wet/dry ratio**
/// (`wet/dry = m/(1−m)`) exactly. A preset voiced against the old linear fader
/// therefore keeps its balance — a low mix stays a subtle, mostly-dry effect — and
/// only the level dip is removed. The `cos/sin` law would instead double the wet at
/// `m = 0.25`, making every reverb/delay sound wetter than it was dialed.
///
/// Not for the flanger/chorus/phaser, whose wet is a (modulated) copy of the dry:
/// there the two paths are correlated and the linear fader is the right curve.
#[inline]
pub fn constant_power_mix(mix: f32) -> (f32, f32) {
    let m = mix.clamp(0.0, 1.0);
    let d = 1.0 - m;
    let norm = 1.0 / (d * d + m * m).sqrt().max(1e-9);
    (d * norm, m * norm)
}

/// Fractional read `delay` samples behind `write`, with 4-point Catmull-Rom
/// interpolation.
///
/// Smoother than linear for a **time-varying** delay: linear interpolation is a
/// piecewise-linear approximation whose slope steps at every integer boundary, and a
/// swept delay turns those steps into a zipper (worst where the wet is loud — the
/// flanger reaches ~12× the dry at high feedback). The two extra taps cost a handful
/// of multiplies. `delay` is clamped so all four taps stay in the ring.
#[inline]
pub fn read_cubic(buf: &[f32], write: usize, delay: f32) -> f32 {
    let len = buf.len();
    if len < 5 {
        return buf.get(write % len.max(1)).copied().unwrap_or(0.0);
    }
    // Taps at delays i-1, i, i+1, i+2 must all be in range, and `idx(0)` is the
    // slot the caller has not written yet: it still holds the oldest sample in
    // the ring. Two samples is the shortest tap that only reads written history.
    let d = delay.clamp(2.0, (len - 3) as f32);
    let i = d.floor() as usize;
    let t = d - i as f32;
    // `idx(k)` is `k` samples behind the write head; larger k = older.
    let idx = |k: usize| buf[(write + len - k) % len];
    let (p0, p1, p2, p3) = (idx(i - 1), idx(i), idx(i + 1), idx(i + 2));
    // Catmull-Rom between p1 (t = 0) and p2 (t = 1).
    let a = -0.5 * p0 + 1.5 * p1 - 1.5 * p2 + 0.5 * p3;
    let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c = -0.5 * p0 + 0.5 * p2;
    ((a * t + b) * t + c) * t + p1
}

/// Default smoothing time for an output-scaling coefficient.
///
/// Long enough that no single-sample step is audible, short enough that a knob
/// move still feels immediate (a fader that lags visibly reads as broken).
const DEFAULT_SMOOTH_MS: f32 = 8.0;

/// A one-pole smoother for a gain or level coefficient.
///
/// Every output-scaling control used to be applied as an instantaneous per-sample
/// multiply. That is a step in the waveform — a zipper, or a click when the step
/// is large. Two cases make it audible in practice:
///
/// - **A knob move.** The TS-808's drive reaches a 41 dB step (its shelf gain
///   goes to 117×), the clean boost's gain a 24 dB step. One keypress, one
///   discontinuity.
/// - **A MIDI CC sweep.** `MidiTarget` binds a CC to `delay_mix`, `reverb_mix`,
///   `chorus_mix`, `boost_gain`, `ts_drive`, `ds_drive` and others
///   (`src/midi.rs`). An expression pedal moving those writes a *new* value
///   every few samples, so the unsmoothed gain is effectively a staircase at
///   audio rate. This is the case that made the problem real rather than
///   theoretical.
///
/// The smoother is a one-pole (`y += (target - y) * k`), which is linear in
/// amplitude — a constant time constant, the usual choice for a fader. It costs
/// one multiply-add per sample per control.
pub struct SmoothedGain {
    pub(crate) current: f32,
    target: f32,
    coeff: f32,
    /// Has a value been set since construction? Until then the `current` seed is
    /// only a placeholder, because the effect has not actually been given a
    /// control value yet.
    primed: bool,
}

impl SmoothedGain {
    /// Create a smoother already settled on `initial`.
    ///
    /// `initial` is a *placeholder* for the value a control has not been given
    /// yet. The first [`set`](Self::set) adopts its argument verbatim, so an
    /// effect that is constructed and immediately driven at `mix = 0` passes its
    /// input through bit-exactly rather than ramping in from the default.
    pub fn new(initial: f32, sr: f32) -> Self {
        Self::with_ms(initial, DEFAULT_SMOOTH_MS, sr)
    }

    /// As [`new`](Self::new), with an explicit smoothing time in milliseconds.
    pub fn with_ms(initial: f32, ms: f32, sr: f32) -> Self {
        let coeff = if ms <= 0.0 {
            1.0
        } else {
            1.0 - (-1.0 / (ms * 0.001 * sr)).exp()
        };
        Self {
            current: initial,
            target: initial,
            coeff,
            primed: false,
        }
    }

    /// Set the value to move toward. Cheap enough to call every sample; the
    /// smoothing is what makes that safe.
    ///
    /// The **first** call after construction snaps: there is no prior value to
    /// ramp from, and a phantom ramp here would make a freshly-constructed
    /// effect audibly wrong until it settled (and would break bit-exact dry
    /// transparency). Later calls ramp as normal.
    #[inline]
    pub fn set(&mut self, value: f32) {
        if !self.primed {
            self.primed = true;
            self.current = value;
            self.target = value;
            return;
        }
        self.target = value;
    }

    /// Forget the primed flag, so the next `set` snaps again. Used when a
    /// constructor seeds a placeholder that the first real control value must
    /// replace outright.
    pub(crate) fn unprime(&mut self) {
        self.primed = false;
    }

    /// Advance one sample and return the smoothed value. Named `step`
    /// rather than `next` so it does not read as an `Iterator` method.
    #[inline]
    pub fn step(&mut self) -> f32 {
        self.current += (self.target - self.current) * self.coeff;
        self.current
    }

    /// The current smoothed value, without advancing.
    #[inline]
    pub fn value(&self) -> f32 {
        self.current
    }
}

/// First-order Antiderivative Anti-Aliasing (ADAA1) for a memoryless waveshaper.
///
/// A hard or asymmetric clip has a discontinuous derivative, so its harmonics
/// decay slowly and fold back into the audio band even at 4×/8× oversampling.
/// ADAA reconstructs the *integral* of the shaper over each sample interval and
/// differentiates it, which is equivalent to much higher oversampling for the
/// cost of one subtraction and divide per sample:
///
/// `y[n] = (F(x[n]) - F(x[n-1])) / (x[n] - x[n-1])`
///
/// where `F` is the closed-form antiderivative of the shaper `f`.
pub struct Adaa1 {
    prev_x: f64,
    prev_f: f64,
}

impl Default for Adaa1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Adaa1 {
    pub const fn new() -> Self {
        Self {
            prev_x: 0.0,
            prev_f: 0.0,
        }
    }

    /// Evaluate ADAA1 for sample `x`, the memoryless shaper `f(x)` and its
    /// antiderivative `int_f(x)`. When two samples are (near) equal the quotient
    /// is singular, so fall back to the shaper at the interval midpoint — the
    /// limit the quotient converges to.
    ///
    /// Computed in `f64` throughout: at high drive the shaper input reaches
    /// `x ≈ 30..60`, where the antiderivative is comparably large and the
    /// difference quotient `(F(x) − F(x_prev)) / dx` cancels catastrophically
    /// in `f32` — ULP rounding on the endpoints, amplified by the absolute
    /// `1e-5` threshold, produced double-digit-percent overshoot glitches on
    /// waveform crests. The closures take `f64` for the same reason.
    #[inline]
    pub fn process(
        &mut self,
        x: f32,
        f: impl FnOnce(f64) -> f64,
        int_f: impl FnOnce(f64) -> f64,
    ) -> f32 {
        let x = f64::from(x);
        let fx = int_f(x);
        let dx = x - self.prev_x;
        let y = if dx.abs() > 1e-5 {
            (fx - self.prev_f) / dx
        } else {
            f(0.5 * (x + self.prev_x))
        };
        self.prev_x = x;
        self.prev_f = fx;
        y as f32
    }
}

/// Antiderivative of the unit hard clipper `f(x) = clamp(x, -1, 1)`, in `f64`
/// for [`Adaa1`] (see its note on cancellation).
#[inline]
pub fn int_hard_clip(x: f64) -> f64 {
    let ax = x.abs();
    if ax <= 1.0 { 0.5 * x * x } else { ax - 0.5 }
}

/// Antiderivative of `tanh`: `ln(cosh x)`, evaluated in the numerically stable
/// form `|x| + ln(1 + e^(-2|x|)) - ln 2` so it never overflows for large |x|.
#[inline]
pub fn int_tanh(x: f64) -> f64 {
    let ax = x.abs();
    ax + (-2.0 * ax).exp().ln_1p() - std::f64::consts::LN_2
}

/// Convert decibels to a linear amplitude ratio.
#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// Convert a linear amplitude (floored to avoid `-inf`) to decibels.
#[inline]
pub fn lin_to_db(x: f32) -> f32 {
    20.0 * x.max(1e-6).log10()
}

/// One-pole low-pass filter — the workhorse behind passive "tone" controls.
///
/// A guitar pedal's tone knob is, electrically, a variable RC low-pass: turn it
/// down and the corner frequency drops, rolling off the highs. Both the TS-808 and
/// the Big Muff model their tone stage exactly this way, so they share this filter
/// and only differ in the frequency range they sweep it across.
pub struct OnePoleLp {
    z: f32,
    coeff: f32,
}

impl OnePoleLp {
    pub fn new() -> Self {
        Self { z: 0.0, coeff: 0.0 }
    }

    /// Set the −3 dB corner to `freq` Hz at sample rate `sr`.
    #[inline]
    pub fn set_cutoff(&mut self, freq: f32, sr: f32) {
        self.coeff = 1.0 - (-2.0 * PI * freq / sr).exp();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.z += self.coeff * (x - self.z);
        self.z
    }
}

impl Default for OnePoleLp {
    fn default() -> Self {
        Self::new()
    }
}

/// Mono three-band equalizer: low shelf → mid peak → high shelf in series.
///
/// Both the pre-amp EQ and the post-cab parametric EQ are this exact topology;
/// they differ only in their centre frequencies, mid Q and gain range. Factoring
/// the filter trio out here means the [`ParametricEq`] (stereo = two of these) and
/// [`PreampEq`] (mono = one) wrappers only own their voicing and the dirty-check,
/// not three biquads' worth of duplicated rebuild code.
pub struct ThreeBandEq {
    sr: f32,
    low_freq: f32,
    mid_freq: f32,
    mid_q: f32,
    high_freq: f32,
    low: Biquad,
    mid: Biquad,
    high: Biquad,
}

impl ThreeBandEq {
    /// Build a flat (0 dB) EQ with the given band layout.
    pub fn new(sr: f32, low_freq: f32, mid_freq: f32, mid_q: f32, high_freq: f32) -> Self {
        Self {
            sr,
            low_freq,
            mid_freq,
            mid_q,
            high_freq,
            low: Biquad::low_shelf(sr, low_freq, 0.0),
            mid: Biquad::peak_eq(sr, mid_freq, mid_q, 0.0),
            high: Biquad::high_shelf(sr, high_freq, 0.0),
        }
    }

    /// Recompute the three biquads for the given per-band gains (in dB).
    ///
    /// Retunes in place so a live knob move does not discard the filter state
    /// and click (three state resets, six across the stereo pair).
    pub fn set_gains_db(&mut self, low_db: f32, mid_db: f32, high_db: f32) {
        self.low.set_low_shelf(self.sr, self.low_freq, low_db);
        self.mid
            .set_peak_eq(self.sr, self.mid_freq, self.mid_q, mid_db);
        self.high.set_high_shelf(self.sr, self.high_freq, high_db);
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.high.process(self.mid.process(self.low.process(x)))
    }
}

