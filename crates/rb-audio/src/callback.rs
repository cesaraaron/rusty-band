//! Realtime audio callback state: drains lock-free command rings, runs the dry
//! input through calibration trim, records dry DI, processes the rig chain and
//! sums Program (guitar + re-amped take) and Monitor (backing + click) buses with
//! the `-5 dB` headroom trim into a `-1 dBFS` lookahead limiter.
//!
//! Everything in `on_input` is allocation-free and lock-free.

use crate::calibration::{CAL_WINDOW_MS, InputCalibration, TrimState, WindowStat, condition_block};
use crate::capture::CaptureState;
use crate::player::{InstallError, PlayerTrack, PlayerVoice, Transport};
use atomic_float::AtomicF32;
use cpal::Sample;
use rb_dsp::MAX_BLOCK;
use rb_dsp::cab::ExternalIrCab;
use rb_dsp::chain::DspChain;
use rb_dsp::core::limiter::Limiter;
use rb_dsp::core::metronome::MetronomeVoice;
use rb_dsp::core::tuner::Tuner;
use rb_types::TrackKind;
use rb_types::{AmpId, CabId, MIX_HEADROOM, PedalId, RigConfig, StageId, TrackId};
use rtrb::{Consumer, Producer};
use std::sync::Arc;
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64,
    Ordering::{AcqRel, Relaxed, Release},
};

/// Final mix limiter ceiling (-1 dBFS).
pub const MIX_CEILING: f32 = 0.891;

/// Lock-free transport state shared control thread ⇄ audio callback.
pub struct SharedTransport {
    pub playing: AtomicBool,
    pub loop_enabled: AtomicBool,
    pub loop_start: AtomicU64,
    pub loop_end: AtomicU64,
    pub seek_frame: AtomicU64,
    pub seek_pending: AtomicBool,
    pub playhead: AtomicU64,
    pub bpm: AtomicU32,
    pub metronome: AtomicBool,
}

impl Default for SharedTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedTransport {
    pub fn new() -> Self {
        Self {
            playing: AtomicBool::new(false),
            loop_enabled: AtomicBool::new(false),
            loop_start: AtomicU64::new(0),
            loop_end: AtomicU64::new(0),
            seek_frame: AtomicU64::new(0),
            seek_pending: AtomicBool::new(false),
            playhead: AtomicU64::new(0),
            bpm: AtomicU32::new(120),
            metronome: AtomicBool::new(false),
        }
    }

    pub fn seek(&self, frame: u64) {
        self.seek_frame.store(frame, Relaxed);
        self.seek_pending.store(true, Release);
    }

    pub fn playhead(&self) -> u64 {
        self.playhead.load(Relaxed)
    }
}

/// Lock-free meter levels audio callback → UI.
pub struct SharedLevels {
    pub input: AtomicF32,
    pub output: AtomicF32,
    pub output_peak: AtomicF32,
    pub limiting: AtomicF32,
    pub gr_db: AtomicF32,
}

impl Default for SharedLevels {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedLevels {
    pub fn new() -> Self {
        Self {
            input: AtomicF32::new(0.0),
            output: AtomicF32::new(0.0),
            output_peak: AtomicF32::new(0.0),
            limiting: AtomicF32::new(0.0),
            gr_db: AtomicF32::new(0.0),
        }
    }
}

/// Stage byte encoding used by the lock-free rig ring: pedals 0..11, Amp=12, Cab=13.
#[inline]
pub fn stage_to_u8(stage: StageId) -> u8 {
    match stage {
        StageId::Pedal(id) => id as u8,
        StageId::Amp => 12,
        StageId::Cab => 13,
    }
}

#[inline]
fn stage_from_u8(v: u8) -> StageId {
    match v {
        0..=11 => StageId::Pedal(PedalId::from_u8(v)),
        12 => StageId::Amp,
        _ => StageId::Cab,
    }
}

/// A Copy rig mutation sent through the lock-free ring (no allocation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RigPatch {
    SetAmp(u8),
    SetCab(u8),
    SetAmpKnob { index: u8, value: f32 },
    SetCabMic { pos: f32, blend: f32, room: f32 },
    SetStageBypass { stage: u8, bypassed: bool },
    SetStageParam { pedal: u8, index: u8, value: f32 },
    MoveStage { stage: u8, delta: i8 },
    SetMasterWidth(f32),
    SetMasterOutput(f32),
    SetOrder { order: [u8; 14], len: u8 },
}

/// Apply a patch to the callback's owned `RigConfig` without allocating.
pub fn apply_rig_patch(rig: &mut RigConfig, patch: RigPatch) {
    match patch {
        RigPatch::SetAmp(v) => rig.set_amp(AmpId::from_u8(v)),
        RigPatch::SetCab(v) => rig.cab = CabId::from_u8(v),
        RigPatch::SetAmpKnob { index, value } => {
            rig.set_amp_knob(index as usize, value);
        }
        RigPatch::SetCabMic { pos, blend, room } => {
            rig.mic_pos = pos;
            rig.mic_blend = blend;
            rig.mic_room = room;
            rig.sanitize();
        }
        RigPatch::SetStageBypass { stage, bypassed } => {
            if let Some(slot) = rig.chain.slot_mut(stage_from_u8(stage)) {
                slot.bypassed = bypassed;
            }
        }
        RigPatch::SetStageParam {
            pedal,
            index,
            value,
        } => {
            rig.chain
                .set_param(PedalId::from_u8(pedal), index as usize, value);
        }
        RigPatch::MoveStage { stage, delta } => {
            rig.chain.move_stage(stage_from_u8(stage), delta as i32);
        }
        RigPatch::SetMasterWidth(v) => rig.master_width = v,
        RigPatch::SetMasterOutput(v) => rig.master_output = v,
        RigPatch::SetOrder { order, len } => {
            let len = (len as usize).min(order.len()).min(rig.chain.slots.len());
            for (pos, &want) in order.iter().take(len).enumerate() {
                if let Some(found) = (pos..rig.chain.slots.len())
                    .find(|&i| stage_to_u8(rig.chain.slots[i].stage) == want)
                {
                    rig.chain.slots.swap(pos, found);
                }
            }
        }
    }
    rig.sanitize();
}

/// Timeline-track command sent control thread → audio callback.
pub enum TrackCommand {
    Install {
        id: TrackId,
        kind: TrackKind,
        track: PlayerTrack,
        gain: f32,
        muted: bool,
        pan: f32,
        solo: bool,
    },
    Remove {
        id: TrackId,
    },
    SetGain {
        id: TrackId,
        gain: f32,
    },
    SetMute {
        id: TrackId,
        muted: bool,
    },
    SetPan {
        id: TrackId,
        pan: f32,
    },
    SetSolo {
        id: TrackId,
        solo: bool,
    },
    SetStart {
        id: TrackId,
        start: usize,
    },
}

/// Convert a cpal device sample to the engine's f32 domain safely.
#[inline]
pub(crate) fn to_f32<T>(v: T) -> f32
where
    T: Sample,
    f32: cpal::FromSample<T>,
{
    let x = f32::from_sample(v);
    if x.is_finite() { x } else { 0.0 }
}

/// All state owned by the audio input callback.
pub(crate) struct InputState {
    chain: DspChain,
    rig: RigConfig,
    /// Independent rig instance for re-amping recorded dry takes, so live
    /// guitar and playback never share a nonlinear amp/pedal stage (no
    /// intermodulation), matching headroom's separate take bus.
    take_chain: DspChain,
    take_rig: RigConfig,
    /// Remaining frames of effect tail after the last take sample.
    take_tail_frames: usize,
    take_tail_max: usize,
    player: PlayerVoice,
    metro_voice: MetronomeVoice,
    transport: Arc<SharedTransport>,
    levels: Arc<SharedLevels>,
    capture: Arc<CaptureState>,
    capture_tx: Producer<f32>,
    capture_started: bool,
    capture_generation: u64,
    cal: Arc<InputCalibration>,
    cal_tx: Producer<WindowStat>,
    trim: TrimState,
    win: WindowStat,
    win_len: u32,
    tuner: Arc<Tuner>,
    tuner_tx: Producer<f32>,
    rig_rx: Consumer<RigPatch>,
    track_rx: Consumer<TrackCommand>,
    track_drop_tx: Producer<PlayerTrack>,
    ir_rx: Consumer<Option<Box<ExternalIrCab>>>,
    ir_drop_tx: Producer<Box<ExternalIrCab>>,
    mix_limiter: Limiter,
    attack: f32,
    release: f32,
    in_env: f32,
    out_env: f32,
    out_peak: f32,
    limit_indicator: f32,
    limit_decay: f32,
    in_channels: usize,
    guitar_ch: usize,
    buf: Vec<f32>,
    out_ring: Producer<f32>,
}

/// Parameters bundled for [`InputState::new`] to keep the signature readable.
pub(crate) struct InputWiring {
    pub sr: f32,
    pub rig: RigConfig,
    pub in_channels: usize,
    pub guitar_ch: usize,
    pub transport: Arc<SharedTransport>,
    pub levels: Arc<SharedLevels>,
    pub capture: Arc<CaptureState>,
    pub capture_tx: Producer<f32>,
    pub calibration: Arc<InputCalibration>,
    pub cal_tx: Producer<WindowStat>,
    pub tuner: Arc<Tuner>,
    pub tuner_tx: Producer<f32>,
    pub rig_rx: Consumer<RigPatch>,
    pub track_rx: Consumer<TrackCommand>,
    pub track_drop_tx: Producer<PlayerTrack>,
    pub ir_rx: Consumer<Option<Box<ExternalIrCab>>>,
    pub ir_drop_tx: Producer<Box<ExternalIrCab>>,
    pub out_ring: Producer<f32>,
}

impl InputState {
    pub(crate) fn new(w: InputWiring) -> Self {
        let sr = w.sr;
        let chain = DspChain::new(sr, &w.rig);
        let take_chain = DspChain::new(sr, &w.rig);
        let take_rig = w.rig.clone();
        let trim_db = w.calibration.trim_db.load(Relaxed);
        let attack = 1.0 - (-1.0 / (0.001 * sr)).exp();
        let release = 1.0 - (-1.0 / (0.300 * sr)).exp();
        let win_len = (sr * CAL_WINDOW_MS / 1000.0).round().max(1.0) as u32;
        Self {
            chain,
            rig: w.rig,
            take_chain,
            take_rig,
            take_tail_frames: 0,
            take_tail_max: (sr * 2.0).round().max(1.0) as usize,
            player: PlayerVoice::new(sr),
            metro_voice: MetronomeVoice::new(sr),
            transport: w.transport,
            levels: w.levels,
            capture: w.capture,
            capture_tx: w.capture_tx,
            capture_started: false,
            capture_generation: 0,
            cal: w.calibration,
            cal_tx: w.cal_tx,
            trim: TrimState::new(sr, trim_db),
            win: WindowStat::default(),
            win_len,
            tuner: w.tuner,
            tuner_tx: w.tuner_tx,
            rig_rx: w.rig_rx,
            track_rx: w.track_rx,
            track_drop_tx: w.track_drop_tx,
            ir_rx: w.ir_rx,
            ir_drop_tx: w.ir_drop_tx,
            mix_limiter: Limiter::output_stage_at(sr, MIX_CEILING),
            attack,
            release,
            in_env: 0.0,
            out_env: 0.0,
            out_peak: 0.0,
            limit_indicator: 0.0,
            limit_decay: (-1.0 / (0.4 * sr)).exp(),
            in_channels: w.in_channels.max(1),
            guitar_ch: w.guitar_ch,
            buf: vec![0.0; MAX_BLOCK],
            out_ring: w.out_ring,
        }
    }

    /// Drain pending rig/IR/track commands at the top of a callback.
    fn drain_commands(&mut self) {
        while let Ok(patch) = self.rig_rx.pop() {
            apply_rig_patch(&mut self.rig, patch);
            apply_rig_patch(&mut self.take_rig, patch);
        }
        while !self.ir_drop_tx.is_full() {
            let Ok(cmd) = self.ir_rx.pop() else { break };
            if let Some(old) = self.chain.replace_external_cab(cmd) {
                let _ = self.ir_drop_tx.push(old);
            }
        }
        while !self.track_drop_tx.is_full() {
            let Ok(cmd) = self.track_rx.pop() else { break };
            let displaced = match cmd {
                TrackCommand::Install {
                    id,
                    kind,
                    track,
                    gain,
                    muted,
                    pan,
                    solo,
                } => match self.player.install(id, kind, track, gain, muted, pan, solo) {
                    Ok(old) => old,
                    Err((InstallError::Full, rejected)) => Some(rejected),
                },
                TrackCommand::Remove { id } => self.player.remove(id).map(|s| s.track),
                TrackCommand::SetGain { id, gain } => {
                    self.player.set_gain(id, gain);
                    None
                }
                TrackCommand::SetMute { id, muted } => {
                    self.player.set_muted(id, muted);
                    None
                }
                TrackCommand::SetPan { id, pan } => {
                    self.player.set_pan(id, pan);
                    None
                }
                TrackCommand::SetSolo { id, solo } => {
                    self.player.set_solo(id, solo);
                    None
                }
                TrackCommand::SetStart { id, start } => {
                    self.player.set_start(id, start);
                    None
                }
            };
            if let Some(old) = displaced {
                let _ = self.track_drop_tx.push(old);
            }
        }
    }

    /// Entry point called from the cpal input stream callback.
    pub(crate) fn on_input<T>(&mut self, data: &[T])
    where
        T: Sample,
        f32: cpal::FromSample<T>,
    {
        self.drain_commands();
        let channels = self.in_channels;
        let frames = data.len() / channels;
        let mut start = 0usize;
        while start < frames {
            let end = (start + MAX_BLOCK).min(frames);
            self.process_chunk(&data[start * channels..end * channels], end - start);
            start = end;
        }
        self.transport
            .playhead
            .store(self.player.cursor() as u64, Relaxed);
        self.levels.input.store(self.in_env, Relaxed);
        self.levels.output.store(self.out_env, Relaxed);
        self.levels.output_peak.store(self.out_peak, Relaxed);
        self.levels.limiting.store(self.limit_indicator, Relaxed);
        let gr = self.mix_limiter.take_gr_db();
        self.levels.gr_db.store(gr, Relaxed);
    }

    fn process_chunk<T>(&mut self, chunk: &[T], frames: usize)
    where
        T: Sample,
        f32: cpal::FromSample<T>,
    {
        let ch = self.in_channels;
        let guitar = self.guitar_ch.min(ch - 1);
        let n = frames.min(self.buf.len());
        if n == 0 {
            return;
        }
        for i in 0..n {
            self.buf[i] = to_f32(chunk[i * ch + guitar]);
        }

        // Input calibration trim + measurement on the dry signal.
        let measuring = self.cal.measuring.load(Relaxed);
        let target = crate::calibration::db_lin(self.cal.trim_db.load(Relaxed));
        let win_len = self.win_len;
        let cal_tx = &mut self.cal_tx;
        let trim = &mut self.trim;
        let win = &mut self.win;
        let flags = condition_block(
            &mut self.buf[..n],
            trim,
            win,
            win_len,
            target,
            measuring,
            |w| cal_tx.push(w).is_ok(),
        );
        if flags.clipped {
            self.cal.raw_clip.store(true, Release);
        }
        if flags.overflow {
            self.cal.stats_overflow.store(true, Release);
        }

        let playing = self.transport.playing.load(Relaxed);
        let seek = if self.transport.seek_pending.swap(false, AcqRel) {
            Some(self.transport.seek_frame.load(Relaxed) as usize)
        } else {
            None
        };
        let t = Transport {
            playing,
            seek,
            loop_enabled: self.transport.loop_enabled.load(Relaxed),
            loop_start: self.transport.loop_start.load(Relaxed) as usize,
            loop_end: self.transport.loop_end.load(Relaxed) as usize,
        };
        let did_seek = t.seek.is_some();
        self.player.begin(&t, false);
        if did_seek {
            self.take_chain.clear_feedback_tails();
            self.take_tail_frames = 0;
        }
        let bpm = self.transport.bpm.load(Relaxed).clamp(40, 240);
        let metro_active = self.transport.metronome.load(Relaxed);
        let tuner_active = self.tuner.active.load(Relaxed);

        // Capture arming/generation bookkeeping.
        let generation = self.capture.generation.load(Relaxed);
        if generation != self.capture_generation {
            self.capture_generation = generation;
            self.capture_started = false;
        }
        let capture_active = self.capture.active.load(Relaxed);
        if !capture_active {
            self.capture_started = false;
        }
        let mut capturing = capture_active && !self.capture.auto_stop.load(Relaxed) && playing;
        let mut capture_overflowed = false;

        for i in 0..n {
            let dry = self.buf[i];
            let cursor = self.player.cursor();

            if capturing && t.loop_enabled && t.loop_end > t.loop_start && cursor >= t.loop_end {
                self.capture.auto_stop.store(true, Release);
                capturing = false;
            }
            if capturing {
                if !self.capture_started {
                    self.capture.start_frame.store(cursor as u64, Release);
                    self.capture_started = true;
                }
                if self.capture_tx.push(dry).is_err() {
                    capture_overflowed = true;
                }
            }

            let a = dry.abs();
            self.in_env += if a > self.in_env {
                self.attack
            } else {
                self.release
            } * (a - self.in_env);

            if tuner_active && self.tuner_tx.push(dry).is_err() {
                // Tuner ring full: drop analysis sample, never block audio.
            }

            let click = self.metro_voice.next_sample(metro_active, bpm);
            let frame = self.player.next_frame(&t);

            // Live guitar and re-amped takes run through independent rig
            // instances; only the linear mix stage sums them. This prevents
            // intermodulation inside nonlinear amp/pedal stages when a take is
            // playing under the live guitar.
            let (live_l, live_r) = if tuner_active {
                (dry, dry)
            } else {
                self.chain.process(dry, &self.rig)
            };
            let (take_l, take_r) = if tuner_active {
                // Tuner bypass is linear (clean dry signal), so summing the dry
                // take with the live input cannot intermodulate.
                (frame.take, frame.take)
            } else {
                if frame.take != 0.0 {
                    self.take_tail_frames = self.take_tail_max;
                }
                if self.take_tail_frames > 0 {
                    self.take_tail_frames -= 1;
                    let (tl, tr) = self.take_chain.process(frame.take, &self.take_rig);
                    if self.take_tail_frames == 0 {
                        self.take_chain.clear_feedback_tails();
                    }
                    (tl, tr)
                } else {
                    (0.0, 0.0)
                }
            };

            let program_l = (live_l + take_l) * MIX_HEADROOM;
            let program_r = (live_r + take_r) * MIX_HEADROOM;
            let monitor_l = (frame.backing_l + click) * MIX_HEADROOM;
            let monitor_r = (frame.backing_r + click) * MIX_HEADROOM;
            let (out_l, out_r) = self
                .mix_limiter
                .process(program_l + monitor_l, program_r + monitor_r);

            let out_l = if out_l.is_finite() { out_l } else { 0.0 };
            let out_r = if out_r.is_finite() { out_r } else { 0.0 };

            let oa = out_l.abs().max(out_r.abs());
            self.out_env += if oa > self.out_env {
                self.attack
            } else {
                self.release
            } * (oa - self.out_env);
            self.out_peak = (self.out_peak * self.limit_decay).max(oa);
            self.limit_indicator = if oa >= MIX_CEILING - 1e-4 {
                1.0
            } else {
                self.limit_indicator * self.limit_decay
            };

            // Push a complete stereo frame; if the ring lacks room for both
            // samples, skip the whole frame to preserve L/R alignment.
            if self.out_ring.slots() >= 2 {
                let _ = self.out_ring.push(out_l);
                let _ = self.out_ring.push(out_r);
            }
        }

        if capture_active && self.capture_started && capture_overflowed {
            self.capture.overflowed.store(true, Release);
        }
        self.capture.producer_idle.store(!capturing, Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rb_dsp::chain::DspChain;
    use rb_types::{AmpId, PedalId, StageId};

    const SR: f32 = 48_000.0;

    struct Harness {
        state: InputState,
        out: Consumer<f32>,
        _keep: Vec<Box<dyn std::any::Any>>,
    }

    fn new_harness(rig: &RigConfig, out_frames: usize) -> Harness {
        let (rig_tx, rig_rx) = rtrb::RingBuffer::<RigPatch>::new(64);
        let (track_tx, track_rx) = rtrb::RingBuffer::<TrackCommand>::new(64);
        let (track_drop_tx, track_drop_rx) = rtrb::RingBuffer::<PlayerTrack>::new(64);
        let (ir_tx, ir_rx) = rtrb::RingBuffer::<Option<Box<ExternalIrCab>>>::new(8);
        let (ir_drop_tx, ir_drop_rx) = rtrb::RingBuffer::<Box<ExternalIrCab>>::new(8);
        let (capture_tx, capture_rx) = crate::capture::capture_ring(SR);
        let (cal_tx, cal_rx) = rtrb::RingBuffer::<WindowStat>::new(256);
        let (tuner_tx, tuner_rx) = rtrb::RingBuffer::<f32>::new(1024);
        let (out_tx, out_rx) = rtrb::RingBuffer::<f32>::new((out_frames * 2 + 128).max(4096));
        let transport = Arc::new(SharedTransport::new());
        transport.playing.store(true, Relaxed);
        transport.bpm.store(120, Relaxed);
        let levels = Arc::new(SharedLevels::new());
        let capture = Arc::new(CaptureState::new());
        let calibration = Arc::new(InputCalibration::new());
        let tuner = Arc::new(Tuner::new());
        let state = InputState::new(InputWiring {
            sr: SR,
            rig: rig.clone(),
            in_channels: 1,
            guitar_ch: 0,
            transport,
            levels,
            capture,
            capture_tx,
            calibration,
            cal_tx,
            tuner,
            tuner_tx,
            rig_rx,
            track_rx,
            track_drop_tx,
            ir_rx,
            ir_drop_tx,
            out_ring: out_tx,
        });
        Harness {
            state,
            out: out_rx,
            _keep: vec![
                Box::new(rig_tx),
                Box::new(track_tx),
                Box::new(track_drop_rx),
                Box::new(ir_tx),
                Box::new(ir_drop_rx),
                Box::new(capture_rx),
                Box::new(cal_rx),
                Box::new(tuner_rx),
            ],
        }
    }

    fn render(rig: &RigConfig, input: &[f32], take: Option<&[f32]>) -> Vec<f32> {
        let mut h = new_harness(rig, input.len());
        if let Some(samples) = take {
            let track = PlayerTrack {
                l: samples.to_vec(),
                r: samples.to_vec(),
                start: 0,
            };
            let _ = h.state.player.install(
                TrackId(1),
                TrackKind::Guitar,
                track,
                1.0,
                false,
                0.0,
                false,
            );
        }
        h.state.on_input(input);
        let mut out = Vec::new();
        while let Ok(s) = h.out.pop() {
            out.push(s);
        }
        out
    }

    fn drive_rig() -> RigConfig {
        let mut rig = RigConfig {
            amp: AmpId::Plexi,
            amp_knobs: AmpId::Plexi.default_knobs(),
            ..RigConfig::default()
        };
        rig.amp_knobs[0] = 0.85;
        rig.master_output = 0.25;
        let ts = StageId::Pedal(PedalId::TubeScreamer);
        if let Some(slot) = rig.chain.slot_mut(ts) {
            slot.bypassed = false;
        }
        rig.chain.set_param(PedalId::TubeScreamer, 0, 1.0);
        rig
    }

    #[test]
    fn live_and_take_do_not_intermodulate_inside_the_rig() {
        let rig = drive_rig();
        let frames = 2048usize;
        let live: Vec<f32> = (0..frames)
            .map(|n| (n as f32 * 2.0 * std::f32::consts::PI * 220.0 / SR).sin() * 0.18)
            .collect();
        let take: Vec<f32> = (0..frames)
            .map(|n| (n as f32 * 2.0 * std::f32::consts::PI * 330.0 / SR).sin() * 0.14)
            .collect();
        let zeros = vec![0.0f32; frames];

        let live_out = render(&rig, &live, None);
        let take_out = render(&rig, &zeros, Some(&take));
        let combined = render(&rig, &live, Some(&take));
        assert_eq!(combined.len(), frames * 2);
        assert_eq!(combined.len(), live_out.len());
        assert_eq!(combined.len(), take_out.len());

        let mut max_diff = 0.0f32;
        for i in 0..combined.len() {
            max_diff = max_diff.max((combined[i] - (live_out[i] + take_out[i])).abs());
        }
        assert!(
            max_diff < 1e-3,
            "combined output must equal independently re-amped live + take (diff {max_diff})"
        );

        // Sanity check that the old single-chain summing would have produced
        // measurable intermodulation with this driving rig.
        let mut c_live = DspChain::new(SR, &rig);
        let mut c_take = DspChain::new(SR, &rig);
        let mut c_sum = DspChain::new(SR, &rig);
        let mut old_diff = 0.0f32;
        for n in 0..frames {
            let (ll, _) = c_live.process(live[n], &rig);
            let (tl, _) = c_take.process(take[n], &rig);
            let (sl, _) = c_sum.process(live[n] + take[n], &rig);
            old_diff = old_diff.max((sl - (ll + tl)).abs());
        }
        assert!(
            old_diff > 1e-3,
            "test rig must be nonlinear enough to expose intermodulation (diff {old_diff})"
        );
    }
}
