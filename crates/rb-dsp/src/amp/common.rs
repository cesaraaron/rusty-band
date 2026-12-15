use crate::core::biquad::Biquad;

/// Maximum number of front-panel knobs any single amp model exposes. Each model's
/// [`KNOBS`](AmpKnob) list is decoded positionally by its `process`, so the array
/// passed to [`Amplifier::process`] is always this long and trailing slots are
/// simply ignored by models with fewer controls.
pub const AMP_MAX: usize = 7;

/// One amp front-panel control.
///
/// `slug` is the stable key used by presets and by the semantic test helpers; the
/// shared roles (`gain`, `bass`, `mid`, `treble`, `presence`, `master`) are the
/// same string across models so a control can be addressed by role, while
/// model-specific controls (`normal`, `cut`, later `reverb`/`speed`/`intensity`)
/// use their own slugs. `label` is the short uppercase panel text.
pub struct AmpKnob {
    pub label: &'static str,
    pub slug: &'static str,
    pub default: f32,
}

/// Build an [`AMP_MAX`] knob array by *role* for a given model, falling back to
/// each control's default for roles the model doesn't have. Used by the tests
/// (and anywhere a semantic handful of controls must be swept across every model
/// regardless of its exact panel).
pub fn standard_knobs(
    model: rb_types::AmpId,
    gain: f32,
    bass: f32,
    mid: f32,
    treble: f32,
    presence: f32,
    master: f32,
) -> [f32; AMP_MAX] {
    let mut k = [0.0f32; AMP_MAX];
    for (i, knob) in model.controls().iter().enumerate() {
        k[i] = match knob.slug {
            "gain" => gain,
            "bass" => bass,
            "mid" => mid,
            "treble" => treble,
            "presence" => presence,
            "master" => master,
            _ => knob.default,
        };
    }
    k
}

/// Models the way a real power amp "sees" the loudspeaker's impedance curve
/// through its negative-feedback loop.
///
/// A speaker is not a flat resistive load: its impedance has a tall resonant peak
/// near the cabinet's tuning (~80–110 Hz) and rises again through the treble from
/// voice-coil inductance. Because the power amp has a finite output impedance, more
/// drive develops across the speaker exactly where its impedance is high — so the
/// low-frequency resonance blooms and the top end lifts. Crucially this is
/// *dynamic*: as the power supply sags under hard playing the damping factor drops
/// and the low-end resonance opens up further, giving the amp its touch-dependent
/// "give" and three-dimensional low end.
///
/// We tap a resonant band (a 0 dB band-pass at the resonance) and feed back a
/// portion that grows with the sag envelope, plus a static high shelf for the
/// inductive treble rise. A displacement estimator adds excursion-driven bloom:
/// palm-mute lows physically push the cone, dropping damping and opening the
/// resonance further for a few tens of ms — the "thump" a static load can't give.
///
/// `exc_amt` bounds that bloom per amp. Phase 7 cut it to 0.10 on the Hiwatt,
/// whose WEM cab already piled on structural lows; the other amps keep the larger
/// A3 value, because the pile-up was Hiwatt/WEM-specific and the global cut
/// removed their low-end bloom for no reason. Even at 0.35 the stage sits after
/// every user control, so it must stay feel, not loudness.
pub(crate) struct SpeakerLoad {
    resonance: Biquad,
    /// Rate and current tuning of `resonance`, so a cab change can retune it in
    /// place (state preserved) and only when the numbers actually differ.
    sr: f32,
    fs: f32,
    q: f32,
    presence: Biquad,
    disp_lp: Biquad,
    exc_env: f32,
    exc_atk: f32,
    exc_rel: f32,
    res_base: f32,
    res_dyn: f32,
    exc_amt: f32,
}

impl SpeakerLoad {
    /// `fs` resonance frequency, `q` its sharpness, `res_base` the static
    /// resonance amount, `res_dyn` how much more drive level adds, `pres_db`
    /// the inductive high-shelf lift (at 5 kHz), and `exc_amt` the max
    /// excursion-driven resonance bloom.
    pub fn new(
        sr: f32,
        fs: f32,
        q: f32,
        res_base: f32,
        res_dyn: f32,
        pres_db: f32,
        exc_amt: f32,
    ) -> Self {
        let coeff = |ms: f32| 1.0 - (-1.0 / (sr * ms / 1000.0)).exp();
        Self {
            resonance: Biquad::bandpass(sr, fs, q),
            sr,
            fs,
            q,
            presence: Biquad::high_shelf(sr, 5000.0, pres_db),
            disp_lp: Biquad::lowpass(sr, 100.0, 0.9),
            exc_env: 0.0,
            exc_atk: coeff(8.0),
            exc_rel: coeff(50.0),
            res_base,
            res_dyn,
            exc_amt,
        }
    }

    /// Retune the speaker resonance for a different cabinet.
    ///
    /// The **cabinet** owns the load: the amp drives whatever is patched into it, so
    /// a JCM800 into a Supro must load a 1×10 and not the 4×12 its model used to
    /// assume. `res_base` / `res_dyn` / `exc_amt` deliberately stay with the model —
    /// how hard the amp drives the load is the amp's character, what the load *is* is
    /// the cab's.
    ///
    /// Retuned in place so the filter state survives a cab switch, and skipped
    /// entirely when the numbers are unchanged so the common case costs a compare.
    #[inline]
    pub fn set_load(&mut self, fs: f32, q: f32) {
        if (fs - self.fs).abs() < 0.01 && (q - self.q).abs() < 0.001 {
            return;
        }
        self.resonance.set_bandpass(self.sr, fs, q);
        self.fs = fs;
        self.q = q;
    }

    #[inline]
    pub fn process(&mut self, x: f32, drive_level: f32) -> f32 {
        // Excursion follows bass displacement (fast attack, ~50 ms release so
        // chugs thump then recover instead of hanging over the next hit or
        // stacking into loudness).
        let d = self.disp_lp.process(x).clamp(-1.5, 1.5).abs();
        let c = if d > self.exc_env {
            self.exc_atk
        } else {
            self.exc_rel
        };
        self.exc_env += c * (d - self.exc_env);
        let exc = (self.exc_env * self.exc_amt).min(self.exc_amt);
        let band = self.resonance.process(x);
        let amt = self.res_base + self.res_dyn * drive_level + exc;
        self.presence.process(x + band * amt)
    }
}

/// Slow envelope follower used to give a gain stage playing dynamics.
///
/// A real tube's operating point drifts under sustained drive (grid-bias
/// excursion / cathode self-bias). Feeding this envelope in as a small DC bias
/// before an asymmetric waveshaper increases even-harmonic content and adds a
/// gentle "give" the harder you play — the touch sensitivity and bloom that make
/// a tube amp feel alive rather than statically clamped. The following
/// inter-stage high-pass removes the injected DC, leaving only the harmonic and
/// compression effect.
pub(crate) struct Bloom {
    env: f32,
    atk: f32,
    rel: f32,
}

impl Bloom {
    pub fn new(sr: f32, atk_ms: f32, rel_ms: f32) -> Self {
        Self {
            env: 0.0,
            atk: 1.0 - (-1.0 / (atk_ms * 0.001 * sr)).exp(),
            rel: 1.0 - (-1.0 / (rel_ms * 0.001 * sr)).exp(),
        }
    }

    #[inline]
    pub fn follow(&mut self, x: f32) -> f32 {
        let a = x.abs();
        let c = if a > self.env { self.atk } else { self.rel };
        self.env += c * (a - self.env);
        self.env
    }
}

/// Per-stage dynamic grid/cathode bias with an RC recovery time constant — the
/// "live" core of a real 12AX7 stage that a memoryless waveshaper cannot capture.
///
/// In a cathode-biased triode the cathode-bypass cap holds the DC operating point.
/// Hard positive grid excursions draw grid current, which charges the coupling and
/// cathode network and pushes the *average* bias toward cutoff. That shift decays
/// back over an RC time constant (the caps bleeding through the grid-leak resistor).
/// The audible consequences are the two things players feel as "tube give":
///   • **Blocking-distortion bloom** — under a hard transient the stage momentarily
///     biases colder, so gain sags then recovers, swelling the note instead of
///     clamping it flat.
///   • **Dynamic asymmetry** — the moving operating point shifts where on the
///     transfer curve the signal sits, so even-harmonic content grows the harder
///     you dig in and relaxes when you back off (touch sensitivity).
///
/// This runs *at the oversampled rate*, just before the stage's waveshaper, and the
/// DC component of the shift is removed downstream by the inter-stage coupling
/// high-pass — leaving only the dynamic gain/harmonic motion.
pub(crate) struct CathodeBias {
    pub(crate) bias: f32,
    charge: f32,
    recover: f32,
    depth: f32,
    thresh: f32,
}

impl CathodeBias {
    /// `sr` is the rate this is clocked at (the oversampled rate). `charge_ms` is
    /// the (fast) grid-conduction charging time, `recover_ms` the (slow) RC bleed
    /// back to the resting bias, `depth` how far the stored charge shifts the
    /// operating point, and `thresh` the drive level at which grid current starts.
    pub fn new(sr: f32, charge_ms: f32, recover_ms: f32, depth: f32, thresh: f32) -> Self {
        Self {
            bias: 0.0,
            charge: 1.0 - (-1.0 / (charge_ms * 0.001 * sr)).exp(),
            recover: 1.0 - (-1.0 / (recover_ms * 0.001 * sr)).exp(),
            depth,
            thresh,
        }
    }

    /// Apply the dynamic bias shift to a stage input already scaled to the
    /// waveshaper's drive range. Returns the bias-shifted value to clip.
    #[inline]
    pub fn shift(&mut self, x: f32) -> f32 {
        // Grid current flows only on hard positive excursions past the conduction
        // threshold. It charges the cap fast and bleeds away slowly (RC recovery).
        let conduction = (x - self.thresh).max(0.0);
        let c = if conduction > self.bias {
            self.charge
        } else {
            self.recover
        };
        self.bias += c * (conduction - self.bias);
        // Stored charge biases the stage toward cutoff, reducing gain on the
        // samples that follow — the blocking-distortion "give".
        x - self.bias * self.depth
    }
}

/// Power-supply ripple riding on the sag — the source of "ghost notes".
///
/// A real amp's B+ rail is a rectified mains supply: full-wave rectification
/// leaves a ripple at twice the mains frequency (100 Hz UK/EU, 120 Hz US) whose
/// amplitude grows as the supply is loaded down by hard playing. Because the
/// power stage's gain tracks the rail, that ripple amplitude-modulates the
/// signal, putting faint sidebands ±100/120 Hz around every note — the
/// subliminal "ghost notes" of a big amp working hard, part of the amp-in-the-
/// room texture no smooth sag envelope produces. At idle the supply is barely
/// loaded and the ripple (and its modulation) all but vanishes.
pub(crate) struct SupplyRipple {
    phase: f32,
    inc: f32,
    depth: f32,
}

impl SupplyRipple {
    /// `hz` is the ripple frequency (2× mains: 100 or 120 Hz), `depth` the peak
    /// gain-modulation at full supply load.
    pub fn new(sr: f32, hz: f32, depth: f32) -> Self {
        Self {
            phase: 0.0,
            inc: 2.0 * std::f32::consts::PI * hz / sr,
            depth,
        }
    }

    /// Modulate the sag gain by the ripple. `load` is the sag envelope: the
    /// harder the supply is worked, the deeper the ripple rides on the rail.
    #[inline]
    pub fn gain(&mut self, sag: f32, load: f32) -> f32 {
        self.phase += self.inc;
        if self.phase > 2.0 * std::f32::consts::PI {
            self.phase -= 2.0 * std::f32::consts::PI;
        }
        sag * (1.0 + self.depth * load.min(1.0) * self.phase.sin())
    }
}

/// Blocking distortion proper: the harsh "crackle-then-recover" of a truly
/// slammed input stage, distinct from [`CathodeBias`]'s gentle within-note give.
///
/// When the grid is driven hard past conduction, grid current through the
/// coupling cap is not proportional — the diode-like grid-cathode junction turns
/// on exponentially, so charge accumulation grows roughly with the *square* of
/// the overdrive. On a hard transient the cap charges almost instantly, slamming
/// the stage toward cutoff (the note's attack spits and chokes), then the charge
/// bleeds off through the grid-leak resistor over tens of milliseconds and the
/// gain recovers into the note. The gain split across stages keeps ordinary
/// playing away from this regime; only genuinely slammed inputs (a boost into a
/// cranked front end, a violent transient) trigger it — which is exactly the
/// behaviour of the real circuit. Runs at the oversampled rate before the
/// stage-1 waveshaper; the inter-stage HP strips the DC component downstream.
pub(crate) struct GridBlock {
    pub(crate) bias: f32,
    charge: f32,
    recover: f32,
    depth: f32,
    thresh: f32,
    /// Anode voltage ceiling — see [`GridBlock::shift`].
    ceiling: f32,
}

/// How far past its conduction threshold the anode still follows the grid.
///
/// Past this the transfer function goes dead flat. Expressed as a multiple of the
/// stage's own threshold so it needs no per-model tuning: at 2.5x it sits well
/// clear of normal operation and only engages once the stage is genuinely slammed.
const GRID_CEILING_MULT: f32 = 2.5;

/// The quadratic charge target is capped so a sustained max-gain signal shifts
/// the operating point by a bounded amount instead of choking the stage dead.
const GRID_BLOCK_CAP: f32 = 2.0;

impl GridBlock {
    /// `thresh` sits above [`CathodeBias`]'s conduction threshold (in waveshaper
    /// drive units), `charge_ms` is near-instant, `recover_ms` the grid-leak
    /// bleed, `depth` how far full charge shifts the bias.
    pub fn new(sr: f32, charge_ms: f32, recover_ms: f32, depth: f32, thresh: f32) -> Self {
        Self {
            bias: 0.0,
            charge: 1.0 - (-1.0 / (charge_ms * 0.001 * sr)).exp(),
            recover: 1.0 - (-1.0 / (recover_ms * 0.001 * sr)).exp(),
            depth,
            thresh,
            ceiling: thresh * GRID_CEILING_MULT,
        }
    }

    #[inline]
    pub fn shift(&mut self, x: f32) -> f32 {
        let over = (x - self.thresh).max(0.0);
        // Exponential grid conduction ≈ quadratic charge growth past threshold.
        let target = (over * over).min(GRID_BLOCK_CAP);
        let c = if target > self.bias {
            self.charge
        } else {
            self.recover
        };
        self.bias += c * (target - self.bias);
        let shifted = x - self.bias * self.depth;
        // **Grid conduction.** The bias shift above *tilts* the gain down. A real
        // grid does not stop the anode dead that way: driven past the conduction
        // point it starts drawing current, the anode can no longer follow it, and
        // the transfer function goes **flat** — a hard ceiling rather than a tilt.
        //
        // That is what the "slam" at the top of a cranked preamp actually is: the
        // peaks stop rising while the valleys keep swinging, so the stage sounds
        // hard-edged and compressed rather than merely louder. With only the
        // gain-reduction arm, a hard-driven Marshall kept folding its peaks back in
        // smoothly, which is the smooth "hiss" of an overdriven solid state and not
        // the grainy crunch of a valve stage being pushed into conduction.
        //
        // Runs inside the 8x oversampled section, so the new corner does not alias.
        shifted.clamp(-self.ceiling, self.ceiling)
    }
}

/// Presence that lives where the real one does: inside the power-amp negative-
/// feedback loop, so its action changes with drive.
///
/// The presence pot bleeds high frequencies out of the NFB divider — the boost
/// exists only because the *loop* stops correcting the highs. When the power
/// stage is driven hard its incremental gain collapses, the loop loses
/// authority, and the response drifts toward the open-loop voicing regardless
/// of where the knob sits: the knob's range shrinks and the top end settles on
/// the amp's natural (NFB-free) lift. A static shelf can't do that. Modelled as
/// a high-frequency tap whose gain crossfades, per sample, from the knob's
/// shelf toward a fixed open-loop lift as the sag envelope loads the loop.
pub(crate) struct DynamicPresence {
    /// First-order lowpass used as `x - lp(x)` for the high-frequency tap.
    /// A 2nd-order highpass has 180° of phase below its corner, so adding it
    /// back to `x` cancelled the band an octave under the presence corner.
    lp: crate::pedal::OnePoleLp,
    g_knob: f32,
    g_open: f32,
    sag_k: f32,
}

impl DynamicPresence {
    /// `freq` is the shelf corner, `open_db` the open-loop HF lift the response
    /// collapses toward under drive, `sag_k` how fast the sag envelope eats the
    /// loop gain. Call [`set_knob`](Self::set_knob) to dial the static shelf.
    pub fn new(sr: f32, freq: f32, open_db: f32, sag_k: f32) -> Self {
        let mut lp = crate::pedal::OnePoleLp::new();
        lp.set_cutoff(freq, sr);
        Self {
            lp,
            g_knob: 0.0,
            g_open: 10.0_f32.powf(open_db / 20.0) - 1.0,
            sag_k,
        }
    }

    /// Re-dial the knob's shelf amount (dB at full loop authority).
    pub fn set_knob(&mut self, db: f32) {
        self.g_knob = 10.0_f32.powf(db / 20.0) - 1.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32, env: f32) -> f32 {
        // Loop authority falls as the supply sags; the shelf gain slides from
        // the knob's setting toward the open-loop lift.
        let w = 1.0 / (1.0 + self.sag_k * env);
        let g = self.g_knob * w + self.g_open * (1.0 - w);
        // First-order complementary split: `x - lp(x)` is the high band with no
        // out-of-phase residue, so the presence lift cannot notch the midrange.
        let high = x - self.lp.process(x);
        x + g * high
    }
}

/// Output-transformer character: low-frequency core saturation plus a trace of
/// class-AB crossover content.
///
/// A guitar output transformer is not a clean gain block. At high flux — which on
/// a transformer means *low frequencies* — the core saturates, gently compressing
/// and rounding the bottom end. That is the woolly, breathing low end of a cranked
/// power amp, and crucially it is frequency-selective: the highs (low flux) stay
/// linear, so only the lows compress. Separately, a push-pull output pair handing
/// the signal off at the zero crossing leaves a small amount of crossover content
/// that adds odd-harmonic complexity and "bite" without an audible hard kink.
pub(crate) struct OutputTransformer {
    /// Base-rate convenience oversampler used by the isolated unit tests only.
    /// The production path runs [`process_subsample`](Self::process_subsample)
    /// inside [`PowerOs`]'s single 8× loop, so there is no second up/down-sampler.
    #[cfg(test)]
    #[allow(dead_code)]
    os: crate::core::oversample::Oversampler8,
    lf: crate::pedal::OnePoleLp,
    lf_corner: f32,
    sr: f32,
    drive: f32,
    xover: f32,
}

impl OutputTransformer {
    /// `lf_corner` splits the saturating low-frequency flux from the linear highs,
    /// `drive` sets how hard the core is pushed (higher = more LF compression), and
    /// `xover` the depth of the class-AB crossover content.
    pub fn new(sr: f32, lf_corner: f32, drive: f32, xover: f32) -> Self {
        let mut lf = crate::pedal::OnePoleLp::new();
        // Clocked at 8× inside the power stage, so design the split there.
        lf.set_cutoff(lf_corner, sr * POWER_OS_RATE);
        Self {
            #[cfg(test)]
            os: crate::core::oversample::Oversampler8::new(sr),
            lf,
            lf_corner,
            sr,
            drive,
            xover,
        }
    }

    /// Clear the LF-split filter state (model switch / stream restart).
    pub fn reset(&mut self) {
        self.lf = crate::pedal::OnePoleLp::new();
        self.lf.set_cutoff(self.lf_corner, self.sr * POWER_OS_RATE);
    }

    /// One high-rate sample of the transformer shaper. Called from inside
    /// [`PowerOs::shape_closed_loop`]'s 8× loop, so no oversampling happens here.
    #[inline]
    pub fn process_subsample(&mut self, u: f32) -> f32 {
        xfmr_shape(u, &mut self.lf, self.drive, self.xover)
    }

    /// Base-rate convenience wrapper for the isolated unit tests. It calls the
    /// **same** [`xfmr_shape`] helper the production 8× loop uses, so those
    /// tests guard the real shaper rather than a duplicated copy.
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn process(&mut self, x: f32) -> f32 {
        let Self {
            os,
            lf,
            drive,
            xover,
            ..
        } = self;
        os.process(x, |u| xfmr_shape(u, lf, *drive, *xover))
    }
}

/// The transformer's per-sample shaper, shared by the production 8× loop and
/// the isolated base-rate tests so the two can never drift apart.
///
/// First-order complementary split: `low + high` is exactly `u` at every
/// frequency, so the saturating path does not leave an out-of-phase residue at
/// the corner the way the old 2nd-order split did. Core saturation acts on the
/// lows only (normalised so small-signal gain is unity), and a touch of
/// crossover dips the gain through the zero-crossing handoff.
#[inline]
fn xfmr_shape(u: f32, lf: &mut crate::pedal::OnePoleLp, drive: f32, xover: f32) -> f32 {
    let low = lf.process(u);
    let high = u - low;
    let y = (low * drive).tanh() / drive + high;
    y - xover * y * (-(y * y) * 25.0).exp()
}

/// One triode's clipping characteristic, as a per-model/per-stage instance.
///
/// The curve family is unchanged — `atan` with a faster-saturating negative half —
/// but the negative-half multiplier is now a **field** rather than a hard-coded
/// `1.1`. That single number is where a tube's harmonic fingerprint actually lives:
/// an asymmetric transfer function is the *only* source of even harmonics in a
/// stage, so two amps that share it share their h2 exactly.
///
/// See the per-model constants below for the values, and [`TubeClip::shape`] for
/// what the asymmetry does.
///
/// The Mesa is deliberately absent — silicon is linear until it nears a rail, so
/// `silicon_clip_asym` in `mesa.rs` is a different curve and stays there.
#[derive(Clone, Copy)]
pub(crate) struct TubeClip {
    /// Curvature asymmetry at the quiescent operating point. `1.0` is symmetric;
    /// larger saturates the negative half sooner, which is what generates 2nd- and
    /// 4th-harmonic content.
    pub asymmetry: f32,
}

impl TubeClip {
    /// A push-pull power stage feeding a centre-tapped output transformer.
    ///
    /// **Mostly symmetric, and that is the point.** A push-pull output transformer
    /// is a differential device: the two halves swing opposite ways through a shared
    /// magnetic path, so the even-harmonic currents they generate largely cancel in
    /// the secondary. A real power amp's output is therefore **odd-harmonic
    /// dominant**, and even harmonics are mostly a property of the driver and the
    /// preamp ahead of it, not of the output devices.
    ///
    /// The old code ran the same h2-rich curve (asymmetry 1.10) in the power stage
    /// as in the preamp, putting a second and quite independent even-harmonic
    /// source at the very end of the chain — so h2 grew far faster with drive than
    /// it should, and every model's output was warm in a way that smeared the
    /// differences between them.
    ///
    /// **Why 1.05 and not 1.0.** Ideal cancellation is the right first-order physics
    /// and 1.0 does halve the effect again, but it reads too thin: valve pairs are
    /// never perfectly matched and transformer leakage inductance is real, so a
    /// measured tube amp does show even harmonics at the speaker. 1.05 keeps the
    /// touch-sensitive bloom the preamp legitimately provides while cutting the
    /// power stage's spurious contribution roughly in half. Measured on a Marshall
    /// (h2/h1 at hard drive / absolute h2 growth from soft to hard):
    ///
    /// | power-stage asymmetry | h2/h1 | h2 growth |
    /// | --- | --- | --- |
    /// | 1.10 (before C4) | 0.0184 | 4.3x |
    /// | **1.05 (this)** | **0.0094** | **2.9x** |
    /// | 1.00 (ideal) | 0.0053 | 1.5x |
    ///
    /// Pre-existing h2 from the preamp is unaffected by any of these: the power
    /// stage can only fail to *generate* more of it, never remove what arrived.
    pub const PUSH_PULL: TubeClip = TubeClip { asymmetry: 1.05 };

    /// 12AX7 — mu ≈ 17, the classic JCM800 preamp valve. The most asymmetric of
    /// the set, which is why a Marshall's preamp breakup is so noticeably warm.
    pub const AX7: TubeClip = TubeClip { asymmetry: 1.10 };

    /// EL84 — mu ≈ 10, low plate resistance, the AC30's valve. Low-mu valves
    /// compress earlier and asymmetrically *less*; the AC30's brightness is a
    /// high-frequency gain-staging fact, not an even-harmonic one.
    pub const EL84: TubeClip = TubeClip { asymmetry: 1.05 };

    /// 6V6 / 6L6 — mu ≈ 10, the Tweed and large-power-tube family.
    pub const V6: TubeClip = TubeClip { asymmetry: 1.07 };

    /// 6V6/6SL7 preamp — the small-valve Fender voicing, slightly gentler than a
    /// 6V6 proper.
    pub const V6_PREAMP: TubeClip = TubeClip { asymmetry: 1.06 };

    #[inline]
    pub fn shape(&self, x: f32) -> f32 {
        use std::f32::consts::FRAC_2_PI;
        if x >= 0.0 {
            FRAC_2_PI * x.atan()
        } else {
            // Negative half saturates sooner and lands on a lower rail. The
            // `1/asymmetry` output scale matches the positive half's slope at
            // the origin: without it a quiet signal is rectified at every zero
            // crossing, adding scale-invariant even harmonics.
            (FRAC_2_PI / self.asymmetry) * (x * self.asymmetry).atan()
        }
    }

    /// Drive this stage for a designed small-signal voltage gain of `k`, clipping
    /// against a fixed ±1 rail.
    ///
    /// **This is gain staging.** It divides out the curve's own insertion loss
    /// ([`INSERTION_LOSS`], about −3.9 dB) so the gain you ask for is the gain you
    /// get, and — critically — it makes the *ceiling* a property of the rail rather
    /// than of the drive setting.
    ///
    /// The old form everywhere in this tree was `shape(x * g) / g.sqrt()`, which has
    /// small-signal gain `0.6366 * sqrt(g)` and saturated output `1/sqrt(g)`. Both
    /// facts together meant turning the gain up made a stage clip *more* and get
    /// *quieter*, so a Marshall had ~0.8 dB of level authority across the whole knob
    /// and it was non-monotonic. That is a compression control wearing a gain
    /// knob's label, and it left the master pot nowhere to go.
    ///
    /// Here, small-signal gain is exactly `k` and the ceiling is always ±1, so
    /// `gain` means gain and `master` has real range to work with.
    #[inline]
    pub fn stage(&self, x: f32, k: f32) -> f32 {
        self.shape(x * k / INSERTION_LOSS)
    }
}

/// The `atan` clipping curve's small-signal slope, `2/π` — about −3.9 dB.
///
/// Two cascaded stages therefore cost −7.9 dB, which used to be absorbed by fixed
/// `VoiceBalance` shelves of up to +9 dB that the user could not dial out and that
/// partially cancelled their own bass and treble moves. [`TubeClip::stage`] divides
/// this out explicitly instead.
pub(crate) const INSERTION_LOSS: f32 = std::f32::consts::FRAC_2_PI;

/// The master position at which the power stage is driven at full — the default for
/// every master-equipped model. A real master volume is a pre-phase-inverter control
/// that scales the signal *into* the power amp, so backing it off reduces power-amp
/// drive, sag and clipping rather than only the output level. Referencing the default
/// keeps the boot tone and level exactly as they were and gives the knob real
/// authority on both sides of it. `power_amp` receives this as a fixed divider input;
/// the master knob scales the drive separately.
pub(crate) const MASTER_DRIVE_REF: f32 = 0.55;

/// Global negative feedback around the power stage.
///
/// The engine had no loop gain, no gain reduction and no damping factor anywhere.
/// The only NF-adjacent artefact was [`DynamicPresence`]: a level-dependent shelf
/// placed *after* the output transformer and speaker load, driven by the pre-sag
/// level envelope. That is a description of a symptom — a cranked amp should sound
/// different because its **loop** collapsed, not because a shelf moved.
///
/// Three things a real global NFB loop does, all of them missing here:
///
/// 1. **Tightens the midrange.** The loop subtracts a fraction of the power stage's
///    own output from its input, so gain falls where the loop acts.
/// 2. **Scoops selectively.** The divider is LF-shaped — less feedback at low
///    frequency — so closing the loop pulls the midrange down while leaving the bass
///    alone. That LF-versus-mid relationship *is* the "scooped and tight" character.
/// 3. **Runs at a fixed loop gain.** The loop is a fixed resistor network: on a
///    JCM800 the master volume is a **pre-phase-inverter** control and is *not* part
///    of the feedback divider (the loop runs from the output tap to the PI tail).
///    The master therefore scales the power stage's *drive* — see
///    [`MASTER_DRIVE_REF`] and each model's `power_amp` — not the loop.
///
/// And the loop's authority **falls as the supply sags**, for free: [`sagged_rail`]
/// reduces the power stage's drive as the rails fall, so less signal reaches the
/// divider and there is less to subtract. Nothing extra is needed for the "loop
/// collapses under drive" behaviour — it falls out of the sag model.
///
/// Presence is wired *into* the divider rather than sitting after it, which is where
/// it lives on a real amp: the pot bleeds high frequencies out of the feedback path.
/// Oversampling factor of the power-stage clipper. Anything expressed in
/// base-rate samples inside the loop must be scaled by this. Derived from the
/// `Oversampler8` alias so the divider's design rate cannot silently drift.
pub(crate) const POWER_OS_RATE: f32 = crate::core::oversample::OVERSAMPLE8_FACTOR as f32;

pub(crate) struct GlobalNfb {
    /// Lowpass forming the LF-shaping of the divider. Feedback below its corner is
    /// reduced, so the loop pulls the midrange down without scooping the bass.
    lf: Biquad,
    /// Highpass used to bleed the top out of the divider for the presence pot.
    bleed: Biquad,
    /// Previous divider output, for the 2-tap high-rate Nyquist null.
    nyq: f32,
    /// Fixed loop gain.
    beta: f32,
}

impl GlobalNfb {
    /// `sr` is the **base** rate.
    ///
    /// The divider is clocked once per oversampled sample (see
    /// [`PowerOs::shape_closed_loop`]), so its corners must be designed at
    /// `POWER_OS_RATE * sr` or they move by 8×: the 220 Hz LF corner would become
    /// 1.76 kHz and the 4 kHz presence corner 32 kHz.
    pub fn new(sr: f32, beta: f32, lf_corner: f32) -> Self {
        let os_sr = sr * POWER_OS_RATE;
        Self {
            lf: Biquad::lowpass(os_sr, lf_corner, 0.707),
            bleed: Biquad::highpass(os_sr, 4000.0, 0.707),
            nyq: 0.0,
            beta,
        }
    }

    /// Zero the divider state (both biquads and the Nyquist-null tap).
    ///
    /// Called on amp-model switch: the amps are kept alive across switches,
    /// so without this a returning model would re-enter its closed power-amp
    /// loop carrying the feedback state of its last session — a stale burst
    /// injected into the first samples back.
    pub fn reset(&mut self) {
        self.lf.clear();
        self.bleed.clear();
        self.nyq = 0.0;
    }

    /// The feedback signal to subtract from the power stage's input.
    ///
    /// `v_out` is the power stage's **previous** output and `presence` the pot, which
    /// bleeds the top out of the loop path. The loop gain is fixed; the master is not
    /// in the divider.
    #[inline]
    pub fn feedback(&mut self, v_out: f32, presence: f32) -> f32 {
        // LF-shaping: subtract the low band so the loop does not act on the bass.
        let shaped = v_out - self.lf.process(v_out);
        // Presence bleed: the pot removes the *top* from the loop path, so more
        // presence means less high-frequency feedback (a brighter, less damped
        // top). `presence` 0.5 = neutral, so the pot does not shift the amp's
        // balance at rest. Using `shaped - HP(shaped)` here would bleed the
        // midrange instead and leave the top untouched.
        let bled = self.bleed.process(shaped);
        let bleed_amt = (presence - 0.5) * 2.0;
        let looped = shaped - bleed_amt * bled;
        // One high-rate sample of loop delay has an alternating (high-rate
        // Nyquist) mode. At low presence the divider doubles the top, which can
        // put the loop above unity there on the hotter models; bounded by the
        // clipper, that becomes a limit cycle biasing its operating point. The
        // 2-tap average is a zero exactly at that Nyquist and unity (0.16 deg at
        // 20 kHz) across the audio band.
        let nulled = 0.5 * (looped + self.nyq);
        self.nyq = looped;
        self.beta * nulled
    }
}

/// Split a preamp's total voltage gain into two stages, **front-loaded**.
///
/// `k1 = front_load * pregain^p` and `k2 = total / k1`, so the product is exactly
/// `total` while the first stage takes the drive and the second is an attenuator
/// (`k2 < 1`) carrying a small signal onwards.
///
/// **Why this shape, and not an even split.** An even split is the obvious choice and
/// it is wrong for a valve preamp. It matches the *total* small-signal gain but leaves
/// each stage barely into saturation, and a stage that is barely clipping generates
/// almost no harmonics. Measured on the Marshall, an even split drove clipper 1 to an
/// input argument of **2.06**; the pre-C1 normalisation drove it to **6.21**. That is
/// the whole reason the first C1 attempt sounded thin: preamp h3/h1 fell from 0.425
/// to 0.258 and the final output's absolute h3 nearly halved.
///
/// The old `g` values *looked* enormous (12–28 at full gain) but existed only to be
/// divided straight back out by `sqrt(g)`; what reached the curve was `u * g`, and
/// that is the number that sets the saturation. So the split is specified by how hard
/// **stage one** should be driven, and stage two follows from the total.
///
/// Front-loading is also what a real gain-staged triode preamp does: the first stage
/// is where an input breaks up, and interstage coupling attenuates into the second.
pub(crate) fn split_gain(total: f32, pregain: f32, front_load: f32, p: f32) -> (f32, f32) {
    let k1 = front_load * pregain.powf(p);
    let k2 = if k1 > 1e-6 { total / k1 } else { 1.0 };
    (k1, k2)
}

/// Three-stage form of [`split_gain`].
///
/// The exponents must sum to 1 so `k1 * k2 * k3 == total`. The Mesa uses this for
/// its three-triode preamp, where the last stage is the hotter silicon inverter.
#[allow(dead_code)]
pub(crate) fn split_gain3(
    total: f32,
    p1: f32,
    c1: f32,
    p2: f32,
    c2: f32,
    p3: f32,
    c3: f32,
) -> (f32, f32, f32) {
    debug_assert!(
        (p1 + p2 + p3 - 1.0).abs() < 1e-4,
        "the stage exponents must sum to 1 so the total gain is preserved"
    );
    let norm = (c1 * c2 * c3).cbrt();
    let (a, b, c) = (c1 / norm, c2 / norm, c3 / norm);
    let k1 = total.powf(p1) * a;
    let k2 = total.powf(p2) * b;
    let k3 = total.powf(p3) * c;
    (k1, k2, k3)
}

/// Split a sagging power supply into `(clip drive, rail)` for one oversampled
/// sample.
///
/// `rail` is the supply voltage as a fraction of nominal, in `(0, 1]`; `drive` is
/// the model's nominal clipping drive. The caller applies its own clipper between
/// the two and its own output trim afterwards:
///
/// ```text
/// let (drive_up, rail) = sagged_rail(supply, 2.2);
/// os_power.shape_closed_loop(x, &mut nfb, presence, &mut pf_out, Some(&mut xfmr), |u| {
///     clip(u * drive_up) * rail * 0.62
/// })
/// ```
///
/// **Why the sag divides the drive instead of scaling the signal.** Every model
/// used to write this as `clip(u * supply * drive) * trim`, which is backwards. A
/// collapsing supply leaves *less* headroom, so the stage reaches its knee earlier
/// and clips *harder*; the old form pushed **less** signal into the clipper as the
/// rail fell, so distortion *decreased* under load. That is a 1/k level compressor
/// wearing a power supply's clothes, and it is wrong on the one axis that matters
/// most for feel: a Marshall should get dirtier and more compressed when you lean
/// on it, not cleaner.
///
/// Dividing the drive by the rail and multiplying the output back by it fixes both
/// halves at once, and **the small-signal gain cancels exactly**:
///
/// ```text
/// clip(u * drive / rail) * rail  ->  slope * drive * u     for any rail
/// ```
///
/// That cancellation is the point, and it is physically right: a sagging rail does
/// nothing to a signal far below it. Near and past the rail the curve bites earlier
/// and the asymptote comes down together, so the amp gets quieter *and* dirtier
/// under load — which is what a sagging supply does, and what the old model could
/// not express.
///
/// The exponent on the drive is 1.0 (the physical value). The per-model sag
/// constants were tuned against the old formulation, so the depth of sag now reads
/// slightly stronger at high load; that is intended, and the per-model output
/// trims absorb the level.
#[inline]
pub(crate) fn sagged_rail(rail: f32, drive: f32) -> (f32, f32) {
    // Guard the reciprocal: a pathological envelope must not produce an infinite
    // drive. 0.05 caps the boost at 20x, far past any real sag depth.
    let rail = rail.clamp(0.05, 1.0);
    (drive / rail, rail)
}

/// Treble-bleed ("bright") cap bridging the gain pot, as on a Marshall-style
/// preamp.
///
/// A small cap across the gain control passes high frequencies around the wiper.
/// Its effect is strongest with the pot turned down (more resistance for the cap to
/// bleed across) and washes out as the pot is opened up. Musically this adds
/// sparkle and cut at low-to-moderate gain that tightens as the amp is cranked —
/// the reason a Marshall stays articulate at the edge of breakup.
pub(crate) struct BrightCap {
    hp: Biquad,
    amount: f32,
}

impl BrightCap {
    /// `corner` is the cap's high-pass corner (above which it bleeds), `amount` the
    /// peak amount of high end injected (at gain = 0).
    pub fn new(sr: f32, corner: f32, amount: f32) -> Self {
        Self {
            hp: Biquad::highpass(sr, corner, 0.707),
            amount,
        }
    }

    /// Inject the bright-cap highs, weighted by how far the gain pot is *down*.
    #[inline]
    pub fn process(&mut self, x: f32, gain: f32) -> f32 {
        let highs = self.hp.process(x);
        x + highs * self.amount * (1.0 - gain)
    }
}

/// Shared preamp front end: a fixed DC blocker followed by the model's input
/// high-pass.
///
/// Every model opens the same way — strip any DC at ~10 Hz, then a model-specific
/// subsonic/rumble high-pass before the gain stages. Only the input-HP corner
/// differs (tube amps sit lower, the solid-state Randall tighter), so that is the
/// one knob the constructor takes.
pub(crate) struct FrontEnd {
    dc_block: Biquad,
    input_hp: Biquad,
}

impl FrontEnd {
    pub fn new(sr: f32, input_hp_hz: f32) -> Self {
        Self {
            dc_block: Biquad::highpass(sr, 10.0, 0.707),
            input_hp: Biquad::highpass(sr, input_hp_hz, 0.707),
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.input_hp.process(self.dc_block.process(x))
    }
}

/// Structural voicing balance applied after the tone stack: a low shelf that
/// restores low-mid body and a high shelf that tames the tone stack's treble-
/// forward tilt, so notes stay even in level across the neck.
///
/// Every model needs this same body-up / tilt-down pair (the gain-stage
/// high-passes and peak-normalised tone stacks otherwise leave the upper register
/// blasting out); only the corner frequencies and depths are voiced per model.
pub(crate) struct VoiceBalance {
    body: Biquad,
    tilt: Biquad,
}

impl VoiceBalance {
    pub fn new(sr: f32, body_hz: f32, body_db: f32, tilt_hz: f32, tilt_db: f32) -> Self {
        Self {
            body: Biquad::low_shelf(sr, body_hz, body_db),
            tilt: Biquad::high_shelf(sr, tilt_hz, tilt_db),
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.tilt.process(self.body.process(x))
    }
}

/// Tracks the value a control was last at so an expensive coefficient recompute
/// only fires when the knob actually moves. Starts "dirty" (NaN), so the first
/// real call always recomputes.
pub(crate) struct Cached {
    last: f32,
}

impl Cached {
    pub fn new() -> Self {
        Self { last: f32::NAN }
    }

    /// Returns `true` (and latches the new value) when `v` has moved beyond the
    /// smoothing epsilon since the last latched value. The initial NaN forces the
    /// first call to report changed, syncing coefficients to the real control value.
    #[inline]
    pub fn changed(&mut self, v: f32) -> bool {
        if self.last.is_nan() || (v - self.last).abs() > 0.001 {
            self.last = v;
            true
        } else {
            false
        }
    }
}

/// The three-knob counterpart of [`Cached`] for the bass/mid/treble tone stack,
/// whose coefficients are recomputed as a set whenever *any* of the three moves.
pub(crate) struct ToneCache {
    bass: f32,
    mid: f32,
    treble: f32,
}

impl ToneCache {
    pub fn new() -> Self {
        Self {
            bass: f32::NAN,
            mid: f32::NAN,
            treble: f32::NAN,
        }
    }

    #[inline]
    pub fn changed(&mut self, bass: f32, mid: f32, treble: f32) -> bool {
        let moved = self.bass.is_nan()
            || (bass - self.bass).abs() > 0.001
            || (mid - self.mid).abs() > 0.001
            || (treble - self.treble).abs() > 0.001;
        if moved {
            self.bass = bass;
            self.mid = mid;
            self.treble = treble;
        }
        moved
    }
}

/// 8× oversampling wrapper for a power-stage memoryless waveshaper.
///
/// The preamp already runs at 8×, but the power-amp clipper ran at base rate and
/// folded harmonics back as fizz. The sag/ripple envelope is slow (ms) so it is
/// computed once per base-rate sample and held constant across the 8 subsamples —
/// only the memoryless clip is evaluated at high rate. Owns an independent
/// [`Oversampler`](crate::core::oversample::Oversampler) so preamp history is
/// untouched; the extra round-trip group delay (~M base samples) is series delay,
/// well inside the gigging budget.
pub(crate) struct PowerOs {
    os: crate::core::oversample::Oversampler8,
}

impl PowerOs {
    pub fn new(sr: f32) -> Self {
        Self {
            os: crate::core::oversample::Oversampler8::new(sr),
        }
    }

    /// Zero both FIR histories, so the stage starts from silence after a switch.
    pub fn reset(&mut self) {
        self.os.reset();
    }

    /// Run the power-stage curve at 8× with the global NFB loop closed *inside*
    /// the oversampled loop.
    ///
    /// `pf_out` carries the previous **high-rate** output sample, so the loop's
    /// only delay is one high-rate sample (1/8 base sample) instead of the
    /// interpolator + decimator's ~11 base-rate samples. That 12-sample delay is
    /// what used to turn the divider into a comb filter at 2/4/6 kHz.
    #[inline]
    pub fn shape_closed_loop<F: FnMut(f32) -> f32>(
        &mut self,
        x: f32,
        nfb: &mut GlobalNfb,
        presence: f32,
        pf_out: &mut f32,
        xfmr: Option<&mut OutputTransformer>,
        mut f: F,
    ) -> f32 {
        let up = self.os.upsample(x);
        let mut down = [0.0f32; 8];
        let mut prev = *pf_out;
        match xfmr {
            Some(xfmr) => {
                for (o, &u) in down.iter_mut().zip(up.iter()) {
                    let y = f(u - nfb.feedback(prev, presence));
                    prev = y;
                    *o = xfmr.process_subsample(y);
                }
            }
            None => {
                for (o, &u) in down.iter_mut().zip(up.iter()) {
                    let y = f(u - nfb.feedback(prev, presence));
                    *o = y;
                    prev = y;
                }
            }
        }
        *pf_out = prev;
        self.os.downsample(down)
    }
}
