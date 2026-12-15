use crate::core::biquad::Biquad;
use crate::core::conv::FftConvolver;
use crate::core::oversample::Oversampler4;

// ── Speaker nonlinearities (shared by every cab) ───────────────────────────────

// The blended convolution above is the cab's *linear* response (cone+cab+mic+room
// magnitude and the reflection/modal time structure). Two things a fixed IR can
// never capture happen at the speaker itself, *before* the mic picks the sound up,
// so they are modelled on the mono drive signal feeding the convolver:
//
//   • cone-breakup saturation — a real cone is not a perfectly rigid piston; pushed
//     hard it flexes and the radiated waveform soft-saturates, adding low-order
//     harmonic "thickness" that grows with how hard the cone is driven;
//   • power compression — the voice coil heats under sustained high power, its
//     resistance rises, and acoustic output compresses. It is a *thermal* effect:
//     slow to engage and slow to release, so transients punch through while
//     sustained loud passages "push back". This is what makes a loud cab feel alive
//     rather than a flat playback of an IR.
//
// Both are deliberately gentle. The goal is the weight of a real driver, not an
// audible distortion/limiter effect, so at normal levels the signal passes almost
// untouched and the shaping only emerges when the cab is genuinely driven hard.

/// Cone-breakup soft saturation. `1 + DRIVE` small-signal gain ≈ unity (a clean
/// cone), with a gentle, slightly asymmetric saturation on peaks. The asymmetry
/// adds the even-harmonic warmth a real cone produces; any DC it introduces is
/// removed downstream by the cab IR (whose 0 Hz gain is ~0). Bounded via `tanh`,
/// so it also can't blow up on a hot amp input.
const BREAKUP_DRIVE: f32 = 0.16;
const BREAKUP_ASYM: f32 = 0.07;

#[inline]
fn cone_breakup(x: f32) -> f32 {
    let s = x * (1.0 + BREAKUP_DRIVE);
    ((s + BREAKUP_ASYM).tanh() - BREAKUP_ASYM.tanh()) / (1.0 + BREAKUP_DRIVE)
}

/// Power-compression knee: below the threshold the drive is untouched; above it the
/// gain falls smoothly. `RATIO_K` sets how hard it leans in — kept mild so the cab
/// rounds and thickens rather than pumps.
const PC_THRESHOLD: f32 = 0.35;
const PC_RATIO_K: f32 = 0.6;
const PC_ATK_MS: f32 = 20.0; // fast enough to pass transients, slow enough to be thermal
const PC_REL_MS: f32 = 350.0; // slow recovery: sustained loud passages stay compressed

/// Off-axis comb: path-length differences across the cone toward the edge sum a
/// short-delayed copy of the signal back in, carving the comb notches that make an
/// edge mic sound hollow/dark. ~0.28 ms puts the first notch near 1.8 kHz.
const COMB_MS: f32 = 0.28;
const COMB_MAX_DEPTH: f32 = 0.5;

/// Proximity: moving on-axis/closer (toward centre) lifts the lows. A low shelf
/// centred low, swinging ±(RANGE/2) dB across the knob, neutral at the centre detent.
const PROX_FREQ: f32 = 150.0;
const PROX_RANGE_DB: f32 = 6.0;

/// Axis brightness (the original behaviour): centre is on-axis/bright, edge dark.
const SHELF_FREQ: f32 = 5000.0;
const SHELF_RANGE_DB: f32 = 12.0;

/// Short feed-forward comb (`y = x + g·x[n−d]`) for the off-axis mic colouration.
struct Comb {
    buf: Vec<f32>,
    pos: usize,
}

impl Comb {
    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }

    fn new(sr: f32, max_ms: f32) -> Self {
        let n = (sr * max_ms / 1000.0) as usize + 2;
        Self {
            buf: vec![0.0; n.max(2)],
            pos: 0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32, g: f32, delay: usize) -> f32 {
        let len = self.buf.len();
        let d = delay.clamp(1, len - 1);
        let read = (self.pos + len - d) % len;
        let delayed = self.buf[read];
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % len;
        x + g * delayed
    }
}

// ── Stage 1: speaker drive (mono, pre-mic) ──────────────────────────────────────

// Frequency-dependent driver distortion. The broadband [`cone_breakup`] above is
// only part of the story: a real speaker's distortion is dominated by cone
// *displacement*, which lives almost entirely below ~150 Hz (excursion falls
// ~12 dB/oct above the driver resonance). Two displacement-driven effects:
//
//   • motor (Bl) droop — the voice coil leaves the magnetic gap at high
//     excursion, so the *gain of the whole signal* sags with instantaneous
//     displacement: LF picks up odd harmonics and, crucially, sustained bass
//     amplitude-modulates the mids/treble riding on it;
//   • Doppler FM — the treble is radiated from a cone that the bass is
//     physically moving, phase-modulating it. Bass excursion puts FM sidebands
//     around every HF partial at the bass fundamental's spacing — the "growl"
//     of a pushed 4×12 under palm mutes, and an effect no static waveshaper
//     (breakup included) can produce.
//
// Both scale with drive: transparent on quiet playing, emerging as the cab is
// pushed — the same design contract as the breakup/compression stages.

/// Displacement estimator: 2nd-order lowpass at the driver resonance. Its output
/// approximates cone excursion in signal units (bass ≈ full swing, mids/HF ≈ 0).
const DISP_FC: f32 = 100.0;
const DISP_Q: f32 = 0.9;
/// Motor droop: gain = 1 / (1 + K·d²). At full drive (d ≈ 1) ≈ −1.6 dB of
/// displacement-synchronous gain modulation; negligible below d ≈ 0.3.
const BL_DROOP_K: f32 = 0.20;
/// Doppler depth in samples of delay per unit displacement (±). ~0.45 samples at
/// 48 kHz ≈ ±9 µs ≈ ±3 mm of cone travel — a 4×12 driven hard.
const DOPPLER_DEPTH: f32 = 0.45;
/// Base delay for the Doppler line so modulation never reads the future.
const DOPPLER_BASE: f32 = 2.0;

/// Input sensitivity of the speaker-drive stage. The nonlinearities here are
/// calibrated around unit-level drive, but the amps deliver only ~0.05–0.16 RMS
/// (0.12–0.49 peak) at real settings (see the engagement table in
/// `examples/cab_analysis.rs`) — at unit sensitivity every "alive" stage sat
/// dormant and the cab degenerated to a static IR player. This gain shifts the
/// operating point to where the amps actually play — the stages stay subtle at
/// default knobs and engage solidly when cranked — and the output is scaled
/// back down, so small-signal level through the cab is unchanged.
///
/// Lowered from 3.5 to 2.75: at 3.5 the `cone_breakup` `tanh` was near-square on a
/// driven amp (peak ~0.5 maps to ~1.75), so a hot rig heard the *speaker* clip
/// rather than the amp/pedals — the "hit a speaker past what it can take" sound.
/// 2.75 maps the same peak to ~1.4, keeping the drive coming from the amp and the
/// cab-growl for genuine extremes only. It cannot go much lower: the cab's
/// compression is what pulls the hottest amps down, so a lighter drive re-exposes
/// the Marshall/Mesa imbalance the chord test guards (`power_chord_..._level_matched`).
const SPKR_SENS: f32 = 2.75;

/// The driver nonlinearities a fixed IR can't hold, applied to the mono drive
/// before the mic picks the sound up: displacement-driven motor droop, stateless
/// [`cone_breakup`] saturation, voice-coil thermal power compression, and
/// displacement-driven Doppler FM on the radiated output.
/// The rate the speaker drive stage runs at. See [`SpeakerDrive::process`].
///
/// Anything expressed in **base-rate samples** inside that stage has to be scaled
/// by this, or it silently becomes `N` times shorter. The Doppler delay is the
/// case that bites.
const DRIVE_OS_RATE: f32 = 4.0;

pub(crate) struct SpeakerDrive {
    env: f32,
    atk: f32,
    rel: f32,
    /// Sample rate the stage is clocked at (base rate).
    sr: f32,
    /// The speaker's physical fundamental resonance, in Hz (see
    /// [`CabModel::speaker_load`](rb_types::CabId::speaker_load)).
    fs: f32,
    disp_lp: Biquad,
    /// Sized in `new_with_resonance` for the longest Doppler delay at this
    /// sample rate: `(DOPPLER_BASE + DOPPLER_DEPTH * 1.5) * DRIVE_OS_RATE *
    /// (sr / 48000)`, plus the interpolation tap. At 48 kHz that is ~12,
    /// rounded up to 16.
    dop_buf: Vec<f32>,
    dop_pos: usize,
    /// The drive stage runs at 4x because every interesting part of it is
    /// nonlinear or time-varying. See [`SpeakerDrive::process`].
    os: Oversampler4,
}

impl SpeakerDrive {
    /// Zero every piece of state that would otherwise carry over from a previous
    /// selection: the envelope follower, the cone displacement low-pass and the
    /// 8-sample Doppler delay.
    pub(crate) fn clear(&mut self) {
        self.env = 0.0;
        self.disp_lp.clear();
        self.dop_buf.fill(0.0);
        self.dop_pos = 0;
        self.os.reset();
    }

    pub(crate) fn new(sr: f32) -> Self {
        Self::new_with_resonance(sr, DISP_FC, DISP_Q)
    }

    /// Build the stage with the speaker's own cone-excursion resonance `(fs, q)`.
    fn new_with_resonance(sr: f32, fs: f32, q: f32) -> Self {
        let coeff = |ms: f32| 1.0 - (-1.0 / (sr * ms / 1000.0)).exp();
        Self {
            env: 0.0,
            atk: coeff(PC_ATK_MS),
            rel: coeff(PC_REL_MS),
            sr,
            fs,
            // Clocked once per oversampled sample (see `process`), so design it
            // at the oversampled rate or the corner lands 4x high.
            disp_lp: Biquad::lowpass(sr * DRIVE_OS_RATE, fs, q),
            dop_buf: vec![
                0.0;
                (((DOPPLER_BASE + DOPPLER_DEPTH * 1.5) * DRIVE_OS_RATE * sr / 48_000.0).ceil()
                    as usize
                    + 2)
                .max(16)
            ],
            dop_pos: 0,
            os: Oversampler4::new(sr),
        }
    }

    /// Retune the cone-excursion low-pass to a different speaker's `(fs, q)`,
    /// preserving filter state (a cab switch is ramped, not restarted).
    fn set_resonance(&mut self, fs: f32, q: f32) {
        self.disp_lp.set_lowpass(self.sr * DRIVE_OS_RATE, fs, q);
        self.fs = fs;
    }

    fn resonance_hz(&self) -> f32 {
        self.fs
    }

    /// Motor droop → cone breakup → thermal power compression → Doppler FM.
    /// The compression envelope tracks the signal with a fast-ish attack and slow
    /// release (so transients pass and only sustained level compresses).
    ///
    /// **Runs at 4x.** Every mechanism in this stage is either a hard nonlinearity
    /// or a time-varying one, and at base rate they all fold back:
    ///
    /// - `cone_breakup` is a `tanh` fed from `SPKR_SENS`, so a hot amp drives it
    ///   well past the knee and it behaves as a near-hard clipper. Its harmonics alias
    ///   straight down: measured, a 7 kHz tone folds to 1 kHz at **0.43** of the
    ///   fundamental — an audible pitched artifact out of a bright amp.
    /// - Motor droop and thermal compression are `1/(1+k·d²)` and `1/(1+k·over)`,
    ///   both strongly level-dependent gains.
    /// - The Doppler delay is *fractionally* modulated, which is a linear
    ///   time-varying filter and generates HF images on its own.
    ///
    /// 4x rather than 8x because the drive stage's own bandwidth is limited — the
    /// cone displacement low-pass and the 8-sample delay sit well below Nyquist, so
    /// the images that survive are already low. The amps use 8x because their input
    /// is a raw DI with full-bandwidth harmonics.
    ///
    /// The compression envelope is updated once per **base** sample and held across
    /// the four subsamples: its time constants are milliseconds, so running it at
    /// 4x would change its attack and release by 4x. This is the same reasoning the
    /// amps use for `supply`.
    #[inline]
    pub(crate) fn process(&mut self, x: f32) -> f32 {
        // Shift the operating point to the amps' real output range (undone at
        // the end, so the stage stays unit-gain for small signals).
        let x = x * SPKR_SENS;
        // Thermal compression from the *previous* sample's envelope. The follower is
        // millisecond-scale, so one sample of delay against it is inaudible — and it
        // has to be a sample of delay, because the value has to exist before the
        // subsample loop that needs it.
        let over = (self.env - PC_THRESHOLD).max(0.0);
        let up = self.os.upsample(x);
        let mut down = [0.0f32; 4];
        let mut mag_sum = 0.0f32;
        for (o, &u) in down.iter_mut().zip(up.iter()) {
            // Instantaneous cone displacement (bounded so a hot amp can't blow up
            // the droop/Doppler maths).
            let d = self.disp_lp.process(u).clamp(-1.5, 1.5);

            // Motor (Bl) droop: displacement-synchronous gain on the whole signal.
            let y = u / (1.0 + BL_DROOP_K * d * d);

            let y = cone_breakup(y);
            mag_sum += y.abs();
            let y = y / (1.0 + PC_RATIO_K * over);

            // Doppler: read the output through a short delay line whose length is
            // modulated by displacement (linear interpolation; sub-sample swing).
            self.dop_buf[self.dop_pos] = y;
            let len = self.dop_buf.len();
            // Base-rate samples -> oversampled samples. Without this the delay is
            // 4x shorter at 4x rate, which is a completely different sound.
            // `DOPPLER_BASE`/`DOPPLER_DEPTH` are base-rate samples at 48 kHz;
            // scale by the rate ratio or the physical delay shrinks 4x at
            // 192 kHz (and the buffer would be too short besides).
            let delay = (DOPPLER_BASE + DOPPLER_DEPTH * d) * DRIVE_OS_RATE * self.sr / 48_000.0;
            let ipart = delay as usize;
            let frac = delay - ipart as f32;
            let i0 = (self.dop_pos + len - ipart) % len;
            let i1 = (self.dop_pos + len - ipart - 1) % len;
            self.dop_pos = (self.dop_pos + 1) % len;
            *o = self.dop_buf[i0] * (1.0 - frac) + self.dop_buf[i1] * frac;
        }
        // Envelope follower, base rate, fed the mean of the four subsample
        // magnitudes. Feeding it a single subsample instead is subtly wrong: the
        // interpolator's phases are different points on the waveform than the
        // base-rate sample, so the follower would track a slightly different signal
        // and shift the thermal compression — which moves the level and the whole
        // spectrum, not just the aliasing.
        let a = mag_sum * 0.25;
        let coeff = if a > self.env { self.atk } else { self.rel };
        self.env += (a - self.env) * coeff;
        self.os.downsample(down) / SPKR_SENS
    }
}

// ── Stage 1b: multi-speaker interference (4×12 geometry) ────────────────────────

// A close mic on one cone of a 4×12 also hears the three neighbouring cones —
// the same drive signal arriving late (longer path) and dull (heard far
// off-axis, where a 12" cone beams away its top end, and off the cardioid mic's
// axis too). The IRs' early reflections gesture at this, but here the arrivals
// are derived from the actual box geometry: 12" drivers on a ~28 cm pitch, mic
// capsule ~10 cm from the near cone ("an inch from the grille" plus the grille
// standoff and the cone's recess — this distance matches the ~0.6 ms echo-delay
// peak measured on real 4×12 captures). Two equidistant side/below neighbours
// share one tap; the diagonal cone is farther and quieter.
const CONE_PITCH_M_4X12: f32 = 0.28;
/// A 2×12 stacks two drivers vertically on a slightly wider pitch than a 4×12's
/// grid; the close mic on one cone hears the other one late and dull.
const CONE_PITCH_M_2X12: f32 = 0.32;
const MIC_DIST_M: f32 = 0.10;
const SOUND_SPEED_M_S: f32 = 343.0;

/// Physical speaker layout a cab is built from. It sets only the neighbour-cone
/// interference geometry — a closed 4×12's three surrounding cones versus an
/// open-back 2×12's single stacked partner, or a small combo's lone speaker.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CabLayout {
    FourByTwelve,
    TwoByTwelve,
    /// A single speaker: no neighbour cone, so the spread stage is a passthrough.
    Single,
}
/// Off-axis + cardioid-rejection loss applied on top of 1/r spreading,
/// calibrated so the summed tap gains (~0.22 side / ~0.07 diagonal) keep the
/// echo-scan comb real 4×12 captures measure at τ ≈ 0.6 ms at ~±2 dB of
/// *ripple*: at the old 0.45/0.36 the comb measured 1.1–1.3 dB std-dev through
/// 250–500 Hz where the reference captures stay smooth (0.3–0.4 dB).
const NEIGHBOR_AXIS_LOSS_SIDE: f32 = 0.32;
const NEIGHBOR_AXIS_LOSS_DIAG: f32 = 0.28;
/// Neighbour arrivals are heard ~80° off the cone's axis: strong beaming loss,
/// but real captures keep comb ripple through the 1–2 kHz octave, so the
/// corner sits at 2.2 kHz rather than a brick wall at the beaming onset.
const NEIGHBOR_LP_HZ: f32 = 2200.0;

/// The three neighbour-cone arrivals summed back into the drive signal.
/// Power-normalised: the IR voicings were measured against real captures (which
/// already include the neighbours' steady-state energy), so this stage adds the
/// comb/arrival *time structure* without re-tilting the overall level.
///
/// Each neighbour is an *extended* source — a 12" cone, not a point — so its
/// energy arrives smeared over a few hundred microseconds (nearest rim first,
/// far rim last), modelled as a short cluster of sub-taps per neighbour. A
/// single point tap put a full-depth comb null at 1/(2τ) ≈ 700–870 Hz, carving
/// the 0.5–1 kHz body real echo-scans show only *rippling* by ~3 dB; the
/// cluster keeps the same total neighbour energy but softens the null into
/// that shallow ripple.
struct ConeSpread {
    buf: Vec<f32>,
    pos: usize,
    /// (delay, gain) sub-taps for both neighbour clusters.
    taps: [(usize, f32); 5],
    norm: f32,
    lp: Biquad,
}

impl ConeSpread {
    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.lp.clear();
    }

    fn new(sr: f32, layout: CabLayout) -> Self {
        let path = |cone_dist: f32| (cone_dist * cone_dist + MIC_DIST_M * MIC_DIST_M).sqrt();
        let delay = |p: f32| ((p - MIC_DIST_M) / SOUND_SPEED_M_S * sr) as usize;
        // Neighbour energies and first-arrival delays per layout. 4×12: two
        // equidistant side/below neighbours (share one cluster) plus the farther
        // diagonal. 2×12: a single stacked partner.
        let (g_side, g_diag, d_side, d_diag) = match layout {
            CabLayout::FourByTwelve => {
                let side_path = path(CONE_PITCH_M_4X12);
                let diag_path = path(CONE_PITCH_M_4X12 * std::f32::consts::SQRT_2);
                let d_side = delay(side_path).max(1);
                let d_diag = delay(diag_path).max(d_side + 1);
                (
                    2.0 * (MIC_DIST_M / side_path) * NEIGHBOR_AXIS_LOSS_SIDE,
                    (MIC_DIST_M / diag_path) * NEIGHBOR_AXIS_LOSS_DIAG,
                    d_side,
                    d_diag,
                )
            }
            CabLayout::TwoByTwelve => {
                let p = path(CONE_PITCH_M_2X12);
                let d = delay(p).max(1);
                ((MIC_DIST_M / p) * NEIGHBOR_AXIS_LOSS_SIDE, 0.0, d, d + 4)
            }
            // A single speaker has no neighbour cone: zero taps make the stage an
            // exact passthrough (the delays just size the scratch buffer).
            CabLayout::Single => (0.0, 0.0, 1, 4),
        };
        // Sub-tap spreads (samples ≈ the extra path across the cone face,
        // calibrated at 48 kHz and scaled with the rate); the nearest-rim tap
        // leads each cluster so `d_side`/`d_diag` stay the first-arrival
        // delays. Gains split the neighbour total irregularly so the
        // sub-cluster does not build its own periodic comb.
        let spread = |n: f32| ((n * sr / 48_000.0).round() as usize).max(1);
        let taps = [
            (d_side, g_side * 0.50),
            (d_side + spread(3.0), g_side * 0.32),
            (d_side + spread(7.0), g_side * 0.18),
            (d_diag, g_diag * 0.60),
            (d_diag + spread(4.0), g_diag * 0.40),
        ];
        let power: f32 = taps.iter().map(|&(_, g)| g * g).sum();
        Self {
            // Sized past the furthest tap (the `+6` was the 48 kHz spread).
            buf: vec![0.0; taps.iter().map(|&(d, _)| d).max().unwrap_or(0) + 2],
            pos: 0,
            taps,
            norm: 1.0 / (1.0 + power).sqrt(),
            lp: Biquad::lowpass(sr, NEIGHBOR_LP_HZ, 0.707),
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let len = self.buf.len();
        self.buf[self.pos] = x;
        let mut neighbors = 0.0;
        for &(d, g) in &self.taps {
            neighbors += g * self.buf[(self.pos + len - d) % len];
        }
        self.pos = (self.pos + 1) % len;
        (x + self.lp.process(neighbors)) * self.norm
    }
}

/// Impulse response of a fresh [`ConeSpread`] — analysis-tool access (see
/// `examples/cone_interference.rs`) to the isolated neighbour-cone comb, which
/// is otherwise buried under the mic IRs' own reflection texture in the full
/// cab path. Not part of the public API.
#[doc(hidden)]
pub fn cone_spread_response(sr: f32, len: usize) -> Vec<f32> {
    let mut cs = ConeSpread::new(sr, CabLayout::FourByTwelve);
    (0..len)
        .map(|i| cs.process(if i == 0 { 1.0 } else { 0.0 }))
        .collect()
}

// ── Stage 1c: dust-cap & grille micro-reflections ───────────────────────────────

// The last acoustic surfaces between the cone and the mic capsule are the speaker's
// own front geometry. Two very short reflections colour the top: because their delays
// are an order of magnitude shorter than the neighbour-cone arrivals [`ConeSpread`]
// models (mm–cm, not the 28 cm cone pitch), they comb the *presence/air* band rather
// than the body — the same class of physics one octave up.
//
//   • grille reflection — the front grille (perforated metal + cloth/frame) sits a
//     couple of cm proud of the cone. Treble radiated forward reflects off it, back
//     to the cone, and re-radiates to the mic: a ~0.13 ms round-trip echo. Long
//     wavelengths simply diffract around the perforations — the grille is acoustically
//     transparent in the lows — so only the top is combed, the metallic sheen/"air" a
//     close capture picks up off the grille. This is the effect God's Cab's grill knob
//     leans on.
//   • dust-cap reflection — the rigid central dome sits proud of the surrounding cone
//     and beams the extreme top from ~1.5 cm nearer the capsule than the cone around
//     it: a ~45 µs path difference that ripples only the very top (>8 kHz), the fine
//     dome "sizzle".
//
// Both are summed back into the mono drive just before the mic capture (the mic hears
// the grille bounce, not the amp), the reflected copy high-passed so the lows stay
// clean, and the whole stage power-normalised (like [`ConeSpread`]) so it adds comb
// *structure*, not overall level. The taps are fractional: at 48 kHz the dust-cap echo
// is ~2 samples, so integer rounding would misplace its comb by kHz — linear
// interpolation pins it.

/// Cone→grille standoff (metres); the echo is the 2× round trip cone→grille→cone.
const GRILLE_STANDOFF_M: f32 = 0.022;
/// Net gain of the double bounce. Negative places the first comb *peak* in the
/// presence band (~3.9 kHz) and its null up in the fizz region (~7.8 kHz) — an airy
/// sheen that also tames the top, rather than a hollow presence notch. Kept gentle:
/// at −0.24 the comb's lower side measured a −1.2…−1.9 dB carve through 1.6–2.6 kHz
/// on every cab — the octave real captures hold as they climb out of the mid pocket
/// (see `examples/cab_analysis`).
const GRILLE_GAIN: f32 = -0.16;
/// The grille is transparent below here (long waves diffract past the perforations),
/// so only the treble reflection is combed.
const GRILLE_HP_HZ: f32 = 1600.0;

/// Dust-cap "proud" path difference (metres): the dome radiates the top from nearer
/// the capsule than the surrounding cone.
const DUSTCAP_PATH_M: f32 = 0.015;
/// Gentle: the dome ripple is a fine top-end texture, not a voicing move.
const DUSTCAP_GAIN: f32 = 0.13;
/// Only the beamy extreme top is radiated off the dome, so comb just the very top.
const DUSTCAP_HP_HZ: f32 = 4000.0;

/// The dust-cap and grille micro-reflections summed back into the drive just before
/// the mic capture. Fractional-delay feed-forward taps, high-passed (grille
/// transparent in the lows) and power-normalised so only the presence/air comb
/// structure is added, not level.
struct GrilleEcho {
    buf: Vec<f32>,
    pos: usize,
    d_grille: f32,
    d_dust: f32,
    grille_hp: Biquad,
    dust_hp: Biquad,
    norm: f32,
}

impl GrilleEcho {
    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
        self.grille_hp.clear();
        self.dust_hp.clear();
    }

    fn new(sr: f32) -> Self {
        let samples = |m: f32| m / SOUND_SPEED_M_S * sr;
        let d_grille = samples(2.0 * GRILLE_STANDOFF_M);
        let d_dust = samples(DUSTCAP_PATH_M);
        let maxd = d_grille.max(d_dust).ceil() as usize + 2;
        Self {
            buf: vec![0.0; maxd.max(2)],
            pos: 0,
            d_grille,
            d_dust,
            grille_hp: Biquad::highpass(sr, GRILLE_HP_HZ, 0.707),
            dust_hp: Biquad::highpass(sr, DUSTCAP_HP_HZ, 0.707),
            norm: 1.0 / (1.0 + GRILLE_GAIN * GRILLE_GAIN + DUSTCAP_GAIN * DUSTCAP_GAIN).sqrt(),
        }
    }

    /// Linear-interpolated read `d` fractional samples back from the write head.
    /// Both taps are fixed at construction and sit well behind the head (a few
    /// hundred samples at any real rate), so this never reads the just-written
    /// `x`. The assert is the tripwire if a tap is ever retuned past the buffer.
    #[inline]
    fn frac_tap(&self, d: f32) -> f32 {
        let len = self.buf.len();
        debug_assert!(
            d + 1.0 < len as f32,
            "GrilleEcho tap delay {d} does not clear its {len}-sample buffer"
        );
        let i = d.floor() as usize;
        let frac = d - i as f32;
        let a = self.buf[(self.pos + len - i) % len];
        let b = self.buf[(self.pos + len - i - 1) % len];
        a * (1.0 - frac) + b * frac
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.buf[self.pos] = x;
        let g = self.frac_tap(self.d_grille);
        let d = self.frac_tap(self.d_dust);
        let grille = self.grille_hp.process(g);
        let dust = self.dust_hp.process(d);
        self.pos = (self.pos + 1) % self.buf.len();
        // `norm` guards the *tap* sum only. It used to multiply the whole expression,
        // which put a −0.181 dB tilt on the direct path too: the normalisation
        // assumes both taps contribute at full gain, but both are high-passed, so at
        // low frequencies they contribute nothing and the signal was being
        // attenuated by 0.181 dB for no reason — a broadband tilt with a specific low
        // deficit, exactly where the grille cloth does least.
        x + self.norm * (GRILLE_GAIN * grille + DUSTCAP_GAIN * dust)
    }
}

/// Impulse response of a fresh [`GrilleEcho`] — analysis-tool access to the isolated
/// dust-cap/grille comb, otherwise buried under the mic IRs in the full cab path.
/// Not part of the public API.
#[doc(hidden)]
pub fn grille_echo_response(sr: f32, len: usize) -> Vec<f32> {
    let mut ge = GrilleEcho::new(sr);
    (0..len)
        .map(|i| ge.process(if i == 0 { 1.0 } else { 0.0 }))
        .collect()
}

/// How much of [`SpeakerDrive`]'s nonlinear range a drive signal actually
/// exercises — analysis-tool access (see `examples/cab_analysis.rs`).
///
/// The speaker nonlinearities are tuned to emerge only when the cab is pushed,
/// which creates an implicit gain-staging contract with the amps: if a real
/// amp's output never reaches the thermal knee or meaningful cone displacement,
/// power compression, motor droop and Doppler contribute nothing and the cab
/// degenerates to a static IR player. This measures that contract on a real
/// drive signal. Not part of the public API.
#[doc(hidden)]
pub struct SpeakerDriveStats {
    /// Fraction of samples with the thermal envelope above the compression knee.
    pub thermal_engaged: f32,
    /// Peak thermal gain reduction reached (dB).
    pub max_compression_db: f32,
    /// Mean |cone displacement| (signal units; droop scales with d², Doppler with d).
    pub mean_abs_disp: f32,
}

#[doc(hidden)]
pub fn speaker_drive_stats(sr: f32, drive: &[f32]) -> SpeakerDriveStats {
    // Mirrors SpeakerDrive::process (same module constants, so thresholds can't
    // drift) while recording the envelope and displacement it develops.
    let coeff = |ms: f32| 1.0 - (-1.0 / (sr * ms / 1000.0)).exp();
    let (atk, rel) = (coeff(PC_ATK_MS), coeff(PC_REL_MS));
    // Mirror the real stage's 4x clock: design at the oversampled rate and run
    // four sub-steps per base sample, so the statistic sees the same cutoff.
    let mut disp_lp = Biquad::lowpass(sr * DRIVE_OS_RATE, DISP_FC, DISP_Q);
    let mut env = 0.0f32;
    let mut engaged = 0usize;
    let mut max_over = 0.0f32;
    let mut dsum = 0.0f64;
    for &x in drive {
        let x = x * SPKR_SENS;
        let mut d = 0.0f32;
        for _ in 0..DRIVE_OS_RATE as usize {
            d = disp_lp.process(x).clamp(-1.5, 1.5);
        }
        dsum += f64::from(d.abs());
        let x = x / (1.0 + BL_DROOP_K * d * d);
        let x = cone_breakup(x);
        let a = x.abs();
        let c = if a > env { atk } else { rel };
        env += (a - env) * c;
        let over = (env - PC_THRESHOLD).max(0.0);
        if over > 0.0 {
            engaged += 1;
        }
        max_over = max_over.max(over);
    }
    let n = drive.len().max(1) as f32;
    SpeakerDriveStats {
        thermal_engaged: engaged as f32 / n,
        max_compression_db: 20.0 * (1.0 + PC_RATIO_K * max_over).log10(),
        mean_abs_disp: (dsum / f64::from(n)) as f32,
    }
}

// ── Stage 2: multi-mic blend convolution ────────────────────────────────────────

/// The three-mic blend rendered as a single pair of convolvers. Each capture is a
/// full impulse response (its own voicing + reflection texture, with the room mic
/// carrying extra pre-delay and denser late reflections). Because convolution is
/// linear, blending the mics is just a weighted **sum of their IRs**: the three IRs
/// are precomputed once and, whenever a blend knob moves, recombined into the live
/// convolver taps. The per-sample cost is therefore exactly two convolutions
/// regardless of how many mics are in the blend, and swapping the taps preserves the
/// delay-line history so it never clicks.
struct MicBlend {
    conv_l: FftConvolver,
    conv_r: FftConvolver,
    // Per-mic impulse responses (close / ribbon / room), per channel. All six are
    // truncated to a common length in `new`.
    close_l: Vec<f32>,
    close_r: Vec<f32>,
    ribbon_l: Vec<f32>,
    ribbon_r: Vec<f32>,
    room_l: Vec<f32>,
    room_r: Vec<f32>,
    // Preallocated combine buffers so the hot path never allocates.
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    last_blend: f32,
    last_room: f32,
    /// Samples until another recombine is permitted — see [`MIC_BLEND_RECOMBINE_INTERVAL`].
    cooldown: u32,
}

/// How often [`MicBlend`] may recombine its taps, in samples.
///
/// `recombine` is 2x~4.5k multiply-adds plus two `FftConvolver::load`s — about 70
/// FFT(256), 0.3–0.5 ms, **12–19% of a 128-frame block budget in a single call**. It
/// only runs when a blend knob moves, so normal playing is unaffected, but a fast
/// sweep arrives as a burst of parameter changes and would otherwise bunch that cost
/// into consecutive samples.
///
/// 128 is one block, so the worst case is one recombine per block and the added
/// latency on a knob move is at most 2.7 ms — well below where a mic-blend sweep
/// reads as lag.
///
/// **A faster-looking alternative was tried and measured slower.** Moving the FFTs off
/// this path entirely — transform the three per-mic IRs once at construction and blend
/// the *spectra*, which is exact because convolution is linear — does 7x less
/// arithmetic: ~9k multiply-adds against ~190k flops. It measured **slower** end to
/// end (7.5–8.3% of the realtime budget against 6.7–7.7%), because it streams six
/// ~110 KB spectra per call while the FFT path's 256-sample scratch stays resident in
/// L1. With recombine suppressed entirely the bench reads 5.3–5.9%, so the blend path
/// costs ~2 points of budget per block and the time-domain version costs ~1.5. Reverted
/// deliberately; the rate limit is the cheap, measured win.
const MIC_BLEND_RECOMBINE_INTERVAL: u32 = 128;

impl MicBlend {
    fn clear(&mut self) {
        self.conv_l.clear();
        self.conv_r.clear();
    }

    /// `irs` is `[close_l, close_r, ribbon_l, ribbon_r, room_l, room_r]`.
    fn new(irs: [Vec<f32>; 6]) -> Self {
        let [
            mut close_l,
            mut close_r,
            mut ribbon_l,
            mut ribbon_r,
            mut room_l,
            mut room_r,
        ] = irs;
        // Every IR in a blend must be the same length: they are summed sample by
        // sample into one tap vector and `recombine` walks that vector with this
        // bound. Truncating **all six** to the shortest is the only choice that cannot
        // lose meaningful content — a few trailing zeros of one mic against another's
        // tail is inaudible, whereas a length mismatch is an out-of-bounds read on the
        // audio thread.
        let len = close_l
            .len()
            .min(close_r.len())
            .min(ribbon_l.len())
            .min(ribbon_r.len())
            .min(room_l.len())
            .min(room_r.len());
        for ir in [
            &mut close_l,
            &mut close_r,
            &mut ribbon_l,
            &mut ribbon_r,
            &mut room_l,
            &mut room_r,
        ] {
            ir.truncate(len);
        }
        let cap = len + 1;
        let mut blend = Self {
            conv_l: FftConvolver::new(cap),
            conv_r: FftConvolver::new(cap),
            scratch_l: vec![0.0; len],
            scratch_r: vec![0.0; len],
            close_l,
            close_r,
            ribbon_l,
            ribbon_r,
            room_l,
            room_r,
            last_blend: -1.0,
            last_room: -1.0,
            cooldown: 0,
        };
        blend.recombine(0.0, 0.0);
        blend
    }

    /// Recompute the live taps if the blend changed. `blend` 0 = close dynamic,
    /// 1 = ribbon; `room` 0-1 = ambient room amount.
    fn set(&mut self, blend: f32, room: f32) {
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return;
        }
        if (blend - self.last_blend).abs() > 0.001 || (room - self.last_room).abs() > 0.001 {
            self.recombine(blend, room);
            self.cooldown = MIC_BLEND_RECOMBINE_INTERVAL;
        }
    }

    fn recombine(&mut self, blend: f32, room: f32) {
        let wc = 1.0 - blend; // close dynamic weight
        let wr = blend; // ribbon weight
        let wroom = room * 0.9; // room ambience: real captures carry ~25% late energy
        for (i, s) in self.scratch_l.iter_mut().enumerate() {
            *s = wc * self.close_l[i] + wr * self.ribbon_l[i] + wroom * self.room_l[i];
        }
        for (i, s) in self.scratch_r.iter_mut().enumerate() {
            *s = wc * self.close_r[i] + wr * self.ribbon_r[i] + wroom * self.room_r[i];
        }
        self.conv_l.load(&self.scratch_l);
        self.conv_r.load(&self.scratch_r);
        self.last_blend = blend;
        self.last_room = room;
    }

    #[inline]
    fn process(&mut self, drive: f32) -> (f32, f32) {
        (self.conv_l.process(drive), self.conv_r.process(drive))
    }
}

// ── Stage 3: physical mic-position colouration (per channel) ────────────────────

/// One captured channel's mic-position colouration, applied in physical order:
/// proximity low-shelf → axis-brightness high-shelf → off-axis comb.
struct MicChannel {
    prox: Biquad,
    shelf: Biquad,
    comb: Comb,
}

impl MicChannel {
    fn clear(&mut self) {
        self.prox.clear();
        self.shelf.clear();
        self.comb.clear();
    }

    fn new(sr: f32) -> Self {
        Self {
            prox: Biquad::low_shelf(sr, PROX_FREQ, 0.0),
            shelf: Biquad::high_shelf(sr, SHELF_FREQ, 0.0),
            comb: Comb::new(sr, COMB_MS),
        }
    }

    /// Re-dial the two shelves for a new mic position. The comb gain/delay are shared
    /// across channels and passed into [`MicChannel::process`].
    ///
    /// Retunes in place: the MIC knob steps 0.05 per keypress, so rebuilding
    /// would zip two filters on every press.
    fn retune(&mut self, sr: f32, prox_db: f32, bright_db: f32) {
        self.prox.set_low_shelf(sr, PROX_FREQ, prox_db);
        self.shelf.set_high_shelf(sr, SHELF_FREQ, bright_db);
    }

    #[inline]
    fn process(&mut self, x: f32, comb_g: f32, comb_d: usize) -> f32 {
        let x = self.prox.process(x);
        let x = self.shelf.process(x);
        self.comb.process(x, comb_g, comb_d)
    }
}

/// The mic-position model across both channels: maps the edge↔centre knob to
/// proximity lows, axis brightness, and an off-axis comb, so the knob feels like
/// sliding a mic across the cone rather than tilting an EQ.
///
/// Also reused as a gentle post-EQ for external (already-miked) IRs: the capture
/// already bakes mic/room, but a small position trim stays musical and avoids a
/// dead knob. See [`ExternalIrCab`](super::external::ExternalIrCab).
pub(crate) struct MicPosition {
    sr: f32,
    l: MicChannel,
    r: MicChannel,
    comb_g: f32,
    comb_d: usize,
    last_pos: f32,
}

impl MicPosition {
    pub(crate) fn clear(&mut self) {
        self.l.clear();
        self.r.clear();
        // Force the next `set` to retune. A cab switch is exactly the moment the
        // incoming cab must adopt the current mic position; leaving this at 0.0
        // silently skipped `set(0.0)` (Edge) and kept the neutral voicing.
        self.last_pos = -1.0;
    }

    pub(crate) fn new(sr: f32) -> Self {
        Self {
            sr,
            l: MicChannel::new(sr),
            r: MicChannel::new(sr),
            comb_g: 0.0,
            comb_d: ((sr * COMB_MS / 1000.0) as usize).max(1),
            last_pos: -1.0,
        }
    }

    /// Re-dial the per-channel filters and comb if the position changed.
    pub(crate) fn set(&mut self, pos: f32) {
        if (pos - self.last_pos).abs() <= 0.001 {
            return;
        }
        // 0 = edge (off-axis, dark), 1 = centre (on-axis, bright); 0.5 = neutral.
        let bright = (pos - 0.5) * SHELF_RANGE_DB;
        // Proximity: lows rise on-axis/closer (toward centre), fall toward edge.
        let prox = (pos - 0.5) * PROX_RANGE_DB;
        self.l.retune(self.sr, prox, bright);
        self.r.retune(self.sr, prox, bright);
        // Off-axis comb: only when moving past centre toward the edge.
        let off_axis = (0.5 - pos).max(0.0) * 2.0; // 0 at centre, 1 at the edge
        self.comb_g = -off_axis * COMB_MAX_DEPTH;
        self.last_pos = pos;
    }

    #[inline]
    pub(crate) fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        (
            self.l.process(l, self.comb_g, self.comb_d),
            self.r.process(r, self.comb_g, self.comb_d),
        )
    }
}

// ── Stage 4: mic/transformer saturation ─────────────────────────────────────────

/// The last, genuinely tiny nonlinearity in the capture chain: the mic's output
/// transformer (an SM57's iron, a ribbon's step-up) and the preamp's input iron
/// compress the loudest peaks by a fraction of a dB. Odd-symmetric, so it adds
/// no DC; at normal levels it is inaudibly close to unity.
const MIC_SAT_DRIVE: f32 = 0.12;

#[inline]
pub(crate) fn mic_sat(x: f32) -> f32 {
    (x * MIC_SAT_DRIVE).tanh() / MIC_SAT_DRIVE
}

// ── Composed cabinet ────────────────────────────────────────────────────────────

/// A studio "mic'd cab" assembled from four stages, in signal order:
///   1. [`SpeakerDrive`] — the speaker's cone-breakup saturation and thermal power
///      compression on the mono drive (the parts of a real cab a fixed IR can't hold),
///      then [`ConeSpread`] — the three neighbouring cones' late, dull arrivals,
///      derived from real 4×12 geometry, then [`GrilleEcho`] — the much shorter
///      dust-cap and grille micro-reflections that comb the presence/air band;
///   2. [`MicBlend`] — the linear capture: a blend of three mic IRs (close SM57
///      dynamic, close R121 ribbon, ambient room) convolved per channel;
///   3. [`MicPosition`] — the physical edge↔centre mic-position colouration on each
///      captured channel (proximity low-shelf + axis brightness + off-axis comb);
///   4. [`mic_sat`] — the tiny mic/preamp transformer saturation on each channel.
///
/// Each stage owns its own state, parameter-change caching, and coefficient updates;
/// `process` just threads a sample through them.
pub struct BlendedCab {
    speaker: SpeakerDrive,
    spread: ConeSpread,
    grille: GrilleEcho,
    blend: MicBlend,
    mic: MicPosition,
    /// Fixed per-cab level trim so switching cabs (or presets built on them) doesn't
    /// jump the volume. The cabs' captures were not level-normalized against each
    /// other; this pulls their perceived (mid-band) output together.
    level: f32,
}

impl BlendedCab {
    /// Build from the six prebuilt IRs: `[close_l, close_r, ribbon_l, ribbon_r,
    /// room_l, room_r]`, with the physical speaker `layout` driving the
    /// neighbour-cone interference geometry.
    pub fn new(sr: f32, irs: [Vec<f32>; 6], layout: CabLayout) -> Self {
        Self {
            speaker: SpeakerDrive::new(sr),
            spread: ConeSpread::new(sr, layout),
            grille: GrilleEcho::new(sr),
            blend: MicBlend::new(irs),
            mic: MicPosition::new(sr),
            level: 1.0,
        }
    }

    /// Retune the speaker-drive excursion physics to a speaker's `(fs, q)`.
    ///
    /// Uses `set_lowpass`, so the filter's `z1/z2` state survives (this runs at
    /// construction and could be used for a live cab change) rather than
    /// restarting the excursion state from zero.
    pub fn set_resonance(&mut self, fs: f32, q: f32) {
        self.speaker.set_resonance(fs, q);
    }

    /// The cone-excursion resonance this cab is tuned to, in Hz.
    pub fn resonance_hz(&self) -> f32 {
        self.speaker.resonance_hz()
    }

    /// Zero every piece of state, keeping the loaded IRs and tuning.
    ///
    /// Called when a cabinet is *selected*, because all eight are kept alive so
    /// their state would otherwise survive a model switch — and that stale state is
    /// the bug. See [`CabBank`].
    pub fn clear(&mut self) {
        self.speaker.clear();
        self.spread.clear();
        self.grille.clear();
        self.blend.clear();
        self.mic.clear();
    }

    /// Set the per-cab output level trim (see the `level` field).
    pub fn set_level(&mut self, level: f32) {
        self.level = level;
    }

    #[inline]
    pub fn process(&mut self, sample: f32, mic_pos: f32, blend: f32, room: f32) -> (f32, f32) {
        self.blend.set(blend, room);
        self.mic.set(mic_pos);

        let drive = self
            .grille
            .process(self.spread.process(self.speaker.process(sample)));
        let (l, r) = self.blend.process(drive);
        let (l, r) = self.mic.process(l, r);
        (mic_sat(l) * self.level, mic_sat(r) * self.level)
    }
}
