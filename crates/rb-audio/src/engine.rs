//! Real-time audio engine: opens cpal input/output streams, wires the callback
//! state with lock-free command rings, capture/tuner workers and exposes a
//! control-thread API used by `rb-daw::StudioController`.

use crate::calibration::{CAL_RING_CAPACITY, InputCalibration, WindowStat};
use crate::callback::{
    InputState, InputWiring, RigPatch, SharedLevels, SharedTransport, TrackCommand,
    apply_rig_patch, stage_to_u8,
};
use crate::capture::{CaptureState, capture_ring};
use crate::devices::{
    REQUESTED_BUFFER_FRAMES, collect_inputs, collect_outputs, negotiate_configs, with_buffer,
};
use crate::player::PlayerTrack;
use anyhow::{Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Stream, StreamConfig};
use rb_dsp::cab::ExternalIrCab;
use rb_dsp::core::tuner::{Tuner, TunerDetector};
use rb_types::{RigConfig, StageId, TrackId, TrackKind};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::Duration;

const TRACK_QUEUE_CAP: usize = 64;
const RIG_QUEUE_CAP: usize = 4096;
const IR_QUEUE_CAP: usize = 8;
const RING_PREFILL_MS: f32 = 20.0;
const RING_HIGH_WATER_MS: f32 = 100.0;

/// Device selection / engine options.
#[derive(Clone, Debug, Default)]
pub struct EngineConfig {
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    /// Zero-based input channel used as the guitar DI.
    pub input_channel: usize,
}

/// The live audio engine handle. Dropping it stops the streams and workers.
pub struct AudioEngine {
    _input_stream: Stream,
    _output_stream: Stream,
    sample_rate: f32,
    input_name: String,
    output_name: String,
    rig_tx: Producer<RigPatch>,
    track_tx: Producer<TrackCommand>,
    track_drop_rx: Consumer<PlayerTrack>,
    ir_tx: Producer<Option<Box<ExternalIrCab>>>,
    ir_drop_rx: Consumer<Box<ExternalIrCab>>,
    capture_rx: Option<Consumer<f32>>,
    cal_rx: Consumer<WindowStat>,
    input_errors: Arc<AtomicU64>,
    output_errors: Arc<AtomicU64>,
    tuner_stop: Arc<AtomicBool>,
    tuner_thread: Option<JoinHandle<()>>,
    pub transport: Arc<SharedTransport>,
    pub levels: Arc<SharedLevels>,
    pub capture: Arc<CaptureState>,
    pub tuner: Arc<Tuner>,
    pub calibration: Arc<InputCalibration>,
}

/// Pop one whole stereo frame (`L`, `R` — always 2 f32 samples) from the output
/// ring and distribute it to the device frame `dst` (one entry per output
/// channel). The callback always pushes stereo pairs regardless of device
/// channel count, so the ring is drained at exactly 2 samples per frame. Mono
/// devices receive `0.5 * (L + R)`; stereo receives `[L, R]`; multi-channel
/// devices receive repeated L/R pairs `[L, R, L, R, ...]`.
/// If fewer than 2 samples are queued, the whole device frame is silence (a
/// partial pop would permanently misalign channels and ring timing).
fn pop_frame<T>(consumer: &mut Consumer<f32>, channels: usize, dst: &mut [T])
where
    T: cpal::SizedSample + FromSample<f32>,
{
    let channels = channels.max(1);
    debug_assert_eq!(dst.len(), channels);
    if consumer.slots() >= 2 {
        let l = consumer.pop().unwrap_or(0.0);
        let r = consumer.pop().unwrap_or(0.0);
        if channels == 1 {
            dst[0] = T::from_sample(0.5 * (l + r));
        } else {
            for (i, s) in dst.iter_mut().enumerate() {
                let v = if i % 2 == 0 { l } else { r };
                *s = T::from_sample(v);
            }
        }
    } else {
        for s in dst.iter_mut() {
            *s = T::from_sample(0.0);
        }
    }
}

fn build_input_stream<T>(
    device: &cpal::Device,
    cfg: StreamConfig,
    mut state: InputState,
    errors: Arc<AtomicU64>,
) -> Result<Stream>
where
    T: cpal::SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            cfg,
            move |data: &[T], _| state.on_input(data),
            move |_e| {
                errors.fetch_add(1, Relaxed);
            },
            None,
        )
        .map_err(|e| anyhow!("input stream: {e}"))
}

fn build_output_stream<T>(
    device: &cpal::Device,
    cfg: StreamConfig,
    mut consumer: Consumer<f32>,
    errors: Arc<AtomicU64>,
) -> Result<Stream>
where
    T: cpal::SizedSample + FromSample<f32>,
{
    let channels = (cfg.channels as usize).max(1);
    // The ring always carries stereo pairs (2 f32 per timeline frame),
    // independent of how many channels the output device has.
    let high_water = (cfg.sample_rate as f32 * RING_HIGH_WATER_MS / 1000.0).round() as usize * 2;
    device
        .build_output_stream(
            cfg,
            move |data: &mut [T], _| {
                let slots = consumer.slots();
                if slots > high_water {
                    let excess = slots - high_water;
                    let drop = excess - excess % 2;
                    for _ in 0..drop {
                        let _ = consumer.pop();
                    }
                }
                let framed = data.len() / channels * channels;
                for frame in data[..framed].chunks_exact_mut(channels) {
                    pop_frame(&mut consumer, channels, frame);
                }
                for s in data.iter_mut().skip(framed) {
                    *s = T::from_sample(0.0);
                }
            },
            move |_e| {
                errors.fetch_add(1, Relaxed);
            },
            None,
        )
        .map_err(|e| anyhow!("output stream: {e}"))
}

fn spawn_tuner_worker(
    mut rx: Consumer<f32>,
    tuner: Arc<Tuner>,
    sr: f32,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut detector = TunerDetector::new(sr);
        let mut scratch = vec![0.0f32; 512];
        while !stop.load(Relaxed) {
            if tuner.reset.swap(false, Relaxed) {
                detector.reset();
            }
            let mut n = 0usize;
            while n < scratch.len() {
                match rx.pop() {
                    Ok(s) => {
                        scratch[n] = s;
                        n += 1;
                    }
                    Err(_) => break,
                }
            }
            if n > 0 {
                if tuner.active.load(Relaxed) {
                    detector.process(&scratch[..n], &tuner);
                }
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    })
}

impl AudioEngine {
    /// Open default (or named) audio devices and start realtime processing.
    pub fn start(rig: RigConfig, cfg: EngineConfig) -> Result<Self> {
        let host = cpal::default_host();
        let inputs = collect_inputs(&host)?;
        let outputs = collect_outputs(&host)?;
        let input_device = match cfg.input_device.as_deref() {
            Some(name) => inputs
                .iter()
                .find(|(_, info)| info.name == name)
                .map(|(d, _)| d)
                .ok_or_else(|| anyhow!("input device '{name}' not found"))?,
            None => {
                let fallback = &inputs.first().ok_or_else(|| anyhow!("no input devices"))?.0;
                if let Some(d) = host.default_input_device() {
                    let name = d
                        .description()
                        .map(|x| x.name().to_owned())
                        .unwrap_or_default();
                    inputs
                        .iter()
                        .find(|(_, info)| info.name == name)
                        .map(|(d, _)| d)
                        .unwrap_or(fallback)
                } else {
                    fallback
                }
            }
        };
        let output_device = match cfg.output_device.as_deref() {
            Some(name) => outputs
                .iter()
                .find(|(_, n)| n == name)
                .map(|(d, _)| d)
                .ok_or_else(|| anyhow!("output device '{name}' not found"))?,
            None => {
                let fallback = &outputs
                    .first()
                    .ok_or_else(|| anyhow!("no output devices"))?
                    .0;
                if let Some(d) = host.default_output_device() {
                    let name = d
                        .description()
                        .map(|x| x.name().to_owned())
                        .unwrap_or_default();
                    outputs
                        .iter()
                        .find(|(_, n)| *n == name)
                        .map(|(d, _)| d)
                        .unwrap_or(fallback)
                } else {
                    fallback
                }
            }
        };

        let input_name = input_device
            .description()
            .map(|d| d.name().to_owned())
            .unwrap_or_else(|_| "input".into());
        let output_name = output_device
            .description()
            .map(|d| d.name().to_owned())
            .unwrap_or_else(|_| "output".into());

        let (in_cfg, out_cfg, sr, in_fmt, out_fmt) =
            negotiate_configs(input_device, output_device)?;
        let in_channels = in_cfg.channels as usize;
        let guitar_ch = cfg.input_channel.min(in_channels.saturating_sub(1));

        let shared_transport = Arc::new(SharedTransport::new());
        let levels = Arc::new(SharedLevels::new());
        let capture = Arc::new(CaptureState::new());
        capture.sample_rate.store(sr as u32, Relaxed);
        let calibration = Arc::new(InputCalibration::new());
        let tuner = Arc::new(Tuner::new());

        #[allow(clippy::type_complexity)]
        let try_build = |buf_fixed: bool| -> Result<(
            Stream,
            Stream,
            Producer<RigPatch>,
            Producer<TrackCommand>,
            Consumer<PlayerTrack>,
            Producer<Option<Box<ExternalIrCab>>>,
            Consumer<Box<ExternalIrCab>>,
            Option<Consumer<f32>>,
            Consumer<WindowStat>,
            Arc<AtomicU64>,
            Arc<AtomicU64>,
            Arc<AtomicBool>,
            Option<JoinHandle<()>>,
        )> {
            let buffer = if buf_fixed {
                cpal::BufferSize::Fixed(REQUESTED_BUFFER_FRAMES)
            } else {
                cpal::BufferSize::Default
            };
            let in_cfg = with_buffer(&in_cfg, buffer);
            let out_cfg = with_buffer(&out_cfg, buffer);

            // Stereo-pair ring: 2 f32 samples per timeline frame regardless of
            // the device's output channel count.
            let ring_samples = ((sr as usize / 5).max(1).saturating_mul(2)).max(4096);
            let (mut out_tx, out_rx) = RingBuffer::<f32>::new(ring_samples);
            let prefill = ((sr * RING_PREFILL_MS / 1000.0).round() as usize) * 2;
            for _ in 0..prefill.min(ring_samples / 2) {
                let _ = out_tx.push(0.0);
            }
            let (rig_tx, rig_rx) = RingBuffer::<RigPatch>::new(RIG_QUEUE_CAP);
            let (track_tx, track_rx) = RingBuffer::<TrackCommand>::new(TRACK_QUEUE_CAP);
            let (track_drop_tx, track_drop_rx) = RingBuffer::<PlayerTrack>::new(TRACK_QUEUE_CAP);
            let (ir_tx, ir_rx) = RingBuffer::<Option<Box<ExternalIrCab>>>::new(IR_QUEUE_CAP);
            let (ir_drop_tx, ir_drop_rx) = RingBuffer::<Box<ExternalIrCab>>::new(IR_QUEUE_CAP);
            let (capture_tx, capture_rx) = capture_ring(sr);
            let (cal_tx, cal_rx) = RingBuffer::<WindowStat>::new(CAL_RING_CAPACITY);
            let (tuner_tx, tuner_rx) = RingBuffer::<f32>::new(8192);

            let state = InputState::new(InputWiring {
                sr,
                rig: rig.clone(),
                in_channels,
                guitar_ch,
                transport: Arc::clone(&shared_transport),
                levels: Arc::clone(&levels),
                capture: Arc::clone(&capture),
                capture_tx,
                calibration: Arc::clone(&calibration),
                cal_tx,
                tuner: Arc::clone(&tuner),
                tuner_tx,
                rig_rx,
                track_rx,
                track_drop_tx,
                ir_rx,
                ir_drop_tx,
                out_ring: out_tx,
            });

            let input_errors = Arc::new(AtomicU64::new(0));
            let output_errors = Arc::new(AtomicU64::new(0));
            let tuner_stop = Arc::new(AtomicBool::new(false));

            let input_stream = match in_fmt {
                cpal::SampleFormat::F32 => build_input_stream::<f32>(
                    input_device,
                    in_cfg,
                    state,
                    Arc::clone(&input_errors),
                )?,
                cpal::SampleFormat::I16 => build_input_stream::<i16>(
                    input_device,
                    in_cfg,
                    state,
                    Arc::clone(&input_errors),
                )?,
                cpal::SampleFormat::I32 => build_input_stream::<i32>(
                    input_device,
                    in_cfg,
                    state,
                    Arc::clone(&input_errors),
                )?,
                cpal::SampleFormat::U16 => build_input_stream::<u16>(
                    input_device,
                    in_cfg,
                    state,
                    Arc::clone(&input_errors),
                )?,
                other => return Err(anyhow!("input sample format {other} is not supported")),
            };

            let output_stream = match out_fmt {
                cpal::SampleFormat::F32 => build_output_stream::<f32>(
                    output_device,
                    out_cfg,
                    out_rx,
                    Arc::clone(&output_errors),
                )?,
                cpal::SampleFormat::I16 => build_output_stream::<i16>(
                    output_device,
                    out_cfg,
                    out_rx,
                    Arc::clone(&output_errors),
                )?,
                cpal::SampleFormat::I32 => build_output_stream::<i32>(
                    output_device,
                    out_cfg,
                    out_rx,
                    Arc::clone(&output_errors),
                )?,
                cpal::SampleFormat::U16 => build_output_stream::<u16>(
                    output_device,
                    out_cfg,
                    out_rx,
                    Arc::clone(&output_errors),
                )?,
                other => return Err(anyhow!("output sample format {other} is not supported")),
            };

            input_stream.play()?;
            output_stream.play()?;
            let tuner_thread =
                spawn_tuner_worker(tuner_rx, Arc::clone(&tuner), sr, Arc::clone(&tuner_stop));
            Ok((
                input_stream,
                output_stream,
                rig_tx,
                track_tx,
                track_drop_rx,
                ir_tx,
                ir_drop_rx,
                Some(capture_rx),
                cal_rx,
                input_errors,
                output_errors,
                tuner_stop,
                Some(tuner_thread),
            ))
        };

        let (
            input_stream,
            output_stream,
            mut rig_tx,
            track_tx,
            track_drop_rx,
            ir_tx,
            ir_drop_rx,
            capture_rx,
            cal_rx,
            input_errors,
            output_errors,
            tuner_stop,
            tuner_thread,
        ) = match try_build(true) {
            Ok(built) => built,
            Err(_err) => try_build(false)?,
        };
        // Push the initial rig snapshot through the ring.
        for patch in rig_patches(&rig) {
            let _ = rig_tx.push(patch);
        }

        Ok(Self {
            _input_stream: input_stream,
            _output_stream: output_stream,
            sample_rate: sr,
            input_name,
            output_name,
            rig_tx,
            track_tx,
            track_drop_rx,
            ir_tx,
            ir_drop_rx,
            capture_rx,
            cal_rx,
            input_errors,
            output_errors,
            tuner_stop,
            tuner_thread,
            transport: shared_transport,
            levels,
            capture,
            tuner,
            calibration,
        })
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn input_name(&self) -> &str {
        &self.input_name
    }

    pub fn output_name(&self) -> &str {
        &self.output_name
    }

    pub fn stream_errors(&self) -> (u64, u64) {
        (
            self.input_errors.load(Relaxed),
            self.output_errors.load(Relaxed),
        )
    }

    /// Queue one rig patch for the audio callback.
    pub fn send_rig(&mut self, patch: RigPatch) -> bool {
        self.rig_tx.push(patch).is_ok()
    }

    /// Queue a complete rig configuration (preset load / initial sync).
    pub fn set_rig(&mut self, rig: &RigConfig) -> bool {
        for patch in rig_patches(rig) {
            if self.rig_tx.push(patch).is_err() {
                return false;
            }
        }
        true
    }

    /// Queue a track command; returns false if the ring is full.
    pub fn send_track(&mut self, cmd: TrackCommand) -> bool {
        self.track_tx.push(cmd).is_ok()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn install_track(
        &mut self,
        id: TrackId,
        kind: TrackKind,
        track: PlayerTrack,
        gain: f32,
        muted: bool,
        pan: f32,
        solo: bool,
    ) -> bool {
        self.send_track(TrackCommand::Install {
            id,
            kind,
            track,
            gain,
            muted,
            pan,
            solo,
        })
    }

    pub fn remove_track(&mut self, id: TrackId) -> bool {
        self.send_track(TrackCommand::Remove { id })
    }

    pub fn set_track_gain(&mut self, id: TrackId, gain: f32) -> bool {
        self.send_track(TrackCommand::SetGain { id, gain })
    }

    pub fn set_track_mute(&mut self, id: TrackId, muted: bool) -> bool {
        self.send_track(TrackCommand::SetMute { id, muted })
    }

    pub fn set_track_pan(&mut self, id: TrackId, pan: f32) -> bool {
        self.send_track(TrackCommand::SetPan { id, pan })
    }

    pub fn set_track_solo(&mut self, id: TrackId, solo: bool) -> bool {
        self.send_track(TrackCommand::SetSolo { id, solo })
    }

    pub fn set_track_start(&mut self, id: TrackId, start: usize) -> bool {
        self.send_track(TrackCommand::SetStart { id, start })
    }

    /// Hand an external IR (or `None` to clear) to the audio callback.
    pub fn set_external_ir(&mut self, cab: Option<Box<ExternalIrCab>>) -> bool {
        self.ir_tx.push(cab).is_ok()
    }

    /// Take ownership of the dry-capture ring consumer (once) to spawn the
    /// capture writer worker in the controller.
    pub fn take_capture_consumer(&mut self) -> Option<Consumer<f32>> {
        self.capture_rx.take()
    }

    /// Drain calibration windows pushed by the callback.
    pub fn drain_cal_stats(&mut self, out: &mut Vec<WindowStat>) {
        while let Ok(w) = self.cal_rx.pop() {
            out.push(w);
        }
    }

    /// Drop tracks/IRs displaced by the audio callback on this control thread.
    pub fn drain_disposals(&mut self) {
        while let Ok(track) = self.track_drop_rx.pop() {
            drop(track);
        }
        while let Ok(cab) = self.ir_drop_rx.pop() {
            drop(cab);
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.tuner_stop.store(true, Relaxed);
        if let Some(handle) = self.tuner_thread.take() {
            let _ = handle.join();
        }
    }
}

/// Translate a full `RigConfig` into the minimal Copy patch sequence.
pub fn rig_patches(rig: &RigConfig) -> Vec<RigPatch> {
    let mut out = Vec::with_capacity(64);
    out.push(RigPatch::SetAmp(rig.amp as u8));
    for (i, v) in rig.amp_knobs.iter().enumerate() {
        out.push(RigPatch::SetAmpKnob {
            index: i as u8,
            value: *v,
        });
    }
    out.push(RigPatch::SetCab(rig.cab as u8));
    out.push(RigPatch::SetCabMic {
        pos: rig.mic_pos,
        blend: rig.mic_blend,
        room: rig.mic_room,
    });
    out.push(RigPatch::SetMasterWidth(rig.master_width));
    out.push(RigPatch::SetMasterOutput(rig.master_output));
    for slot in &rig.chain.slots {
        let stage = stage_to_u8(slot.stage);
        out.push(RigPatch::SetStageBypass {
            stage,
            bypassed: slot.bypassed,
        });
        if let StageId::Pedal(id) = slot.stage {
            for (i, v) in slot.params.iter().enumerate() {
                out.push(RigPatch::SetStageParam {
                    pedal: id as u8,
                    index: i as u8,
                    value: *v,
                });
            }
        }
    }
    let mut order = [0u8; 14];
    let len = rig.chain.slots.len().min(14);
    for (i, slot) in rig.chain.slots.iter().take(len).enumerate() {
        order[i] = stage_to_u8(slot.stage);
    }
    out.push(RigPatch::SetOrder {
        order,
        len: len as u8,
    });
    out
}

/// Apply a patch to a control-side reference rig (helper for controller sync).
pub fn apply_patch_control(rig: &mut RigConfig, patch: RigPatch) {
    apply_rig_patch(rig, patch);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;

    #[test]
    fn pop_frame_distributes_stereo_pairs_to_mono_stereo_and_multichannel() {
        // mono
        let (mut tx, mut rx) = RingBuffer::<f32>::new(16);
        tx.push(0.8).unwrap();
        tx.push(0.4).unwrap();
        let mut mono = [0.0f32; 1];
        pop_frame(&mut rx, 1, &mut mono);
        assert!((mono[0] - 0.6).abs() < 1e-6, "mono should be 0.5*(L+R)");
        assert_eq!(rx.slots(), 0, "exactly 2 ring samples consumed per frame");

        // stereo
        tx.push(0.5).unwrap();
        tx.push(-0.5).unwrap();
        let mut stereo = [0.0f32; 2];
        pop_frame(&mut rx, 2, &mut stereo);
        assert_eq!(stereo, [0.5, -0.5]);

        // 4-channel interface: L/R repeated in pairs, still 2 ring samples/frame
        tx.push(0.25).unwrap();
        tx.push(-0.75).unwrap();
        let mut quad = [9.0f32; 4];
        pop_frame(&mut rx, 4, &mut quad);
        assert_eq!(quad, [0.25, -0.75, 0.25, -0.75]);
        assert_eq!(rx.slots(), 0);

        // 8-channel interface
        tx.push(0.1).unwrap();
        tx.push(0.2).unwrap();
        let mut octa = [0.0f32; 8];
        pop_frame(&mut rx, 8, &mut octa);
        assert_eq!(octa, [0.1, 0.2, 0.1, 0.2, 0.1, 0.2, 0.1, 0.2]);
        assert_eq!(rx.slots(), 0);
    }

    #[test]
    fn pop_frame_never_splits_a_partial_stereo_frame() {
        let (mut tx, mut rx) = RingBuffer::<f32>::new(16);
        tx.push(1.0).unwrap(); // only L queued
        let mut stereo = [9.0f32; 2];
        pop_frame(&mut rx, 2, &mut stereo);
        assert_eq!(stereo, [0.0, 0.0], "partial frame must emit silence");
        assert_eq!(rx.slots(), 1, "queued L must stay untouched");
        tx.push(2.0).unwrap(); // complete frame now
        pop_frame(&mut rx, 2, &mut stereo);
        assert_eq!(stereo, [1.0, 2.0]);
        assert_eq!(rx.slots(), 0);
    }

    #[test]
    fn several_device_frames_consume_ring_at_stereo_pair_rate() {
        // 3 device frames on an 8-channel interface must consume exactly 6 floats
        // (3 stereo pairs), not 24.
        let (mut tx, mut rx) = RingBuffer::<f32>::new(32);
        for i in 0..6 {
            tx.push(i as f32).unwrap();
        }
        for f in 0..3 {
            let mut frame = [0.0f32; 8];
            pop_frame(&mut rx, 8, &mut frame);
            let l = (f * 2) as f32;
            let r = (f * 2 + 1) as f32;
            assert_eq!(frame, [l, r, l, r, l, r, l, r]);
        }
        assert_eq!(rx.slots(), 0);
    }
}
