//! Controller → UI snapshot (immutable, cheap to clone).

use crate::command::PickupClass;
use crate::ids::{Generation, TrackId};
use crate::rig::RigConfig;
use serde::{Deserialize, Serialize};

/// Project ticks per quarter note (independent of sample rate).
pub const PPQ: u32 = 960;

/// Convert project ticks to audio frames at a given tempo / sample rate.
pub fn ticks_to_frames(ticks: u64, bpm: u32, sample_rate: u32) -> u64 {
    let bpm = bpm.max(1) as f64;
    let sr = sample_rate.max(1) as f64;
    let frames = ticks as f64 * 60.0 * sr / (PPQ as f64 * bpm);
    if frames.is_finite() && frames >= 0.0 {
        frames.round() as u64
    } else {
        0
    }
}

/// Convert audio frames back to project ticks.
pub fn frames_to_ticks(frames: u64, bpm: u32, sample_rate: u32) -> u64 {
    let bpm = bpm.max(1) as f64;
    let sr = sample_rate.max(1) as f64;
    if sr <= 0.0 {
        return 0;
    }
    let ticks = frames as f64 * PPQ as f64 * bpm / (60.0 * sr);
    if ticks.is_finite() && ticks >= 0.0 {
        ticks.round() as u64
    } else {
        0
    }
}

/// What a track feeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    /// Imported stereo backing/reference audio → monitor bus.
    Backing,
    /// Dry mono DI guitar take → program bus / re-amp.
    Guitar,
}

/// Downsampled min/max waveform envelope bucket.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WaveformPeak {
    pub min: f32,
    pub max: f32,
}

/// Snapshot of one track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackSnapshot {
    pub id: TrackId,
    pub name: String,
    pub kind: TrackKind,
    pub muted: bool,
    pub solo: bool,
    pub record_armed: bool,
    /// Linear fader gain `0.0..=2.0`.
    pub gain: f32,
    /// Pan `-1.0..=1.0`.
    pub pan: f32,
    pub start_tick: u64,
    pub length_ticks: u64,
    pub frames: u64,
    pub generation: Generation,
    pub peaks: Vec<WaveformPeak>,
    pub playing: bool,
}

/// Meter levels (linear amplitudes / dB gain reduction).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LevelsSnapshot {
    pub input: f32,
    pub output: f32,
    /// Stereo-linked limiter gain reduction in dB (`<= 0.0`).
    pub limiter_gr_db: f32,
    /// Mix limiter is engaging (0..1 smoothed indicator).
    pub limiting: f32,
}

/// Tuner reading for the `T` overlay.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TunerSnapshot {
    pub active: bool,
    pub note: String,
    pub cents: f32,
    pub frequency: f32,
    pub spectrum: Vec<f32>,
}

/// Input calibration status.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalibrationSnapshot {
    pub trim_db: f32,
    pub pickup: PickupClass,
    pub measuring: bool,
    pub raw_peak: f32,
    pub raw_clip: bool,
}

impl Default for CalibrationSnapshot {
    fn default() -> Self {
        Self {
            trim_db: 0.0,
            pickup: PickupClass::Humbucker,
            measuring: false,
            raw_peak: 0.0,
            raw_clip: false,
        }
    }
}

/// Complete immutable view of the engine for rendering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub playing: bool,
    pub recording: bool,
    pub loop_enabled: bool,
    pub playhead_tick: u64,
    pub loop_start_tick: u64,
    pub loop_end_tick: u64,
    pub bpm: u32,
    pub metronome: bool,
    pub sample_rate: u32,
    pub levels: LevelsSnapshot,
    pub tracks: Vec<TrackSnapshot>,
    pub selected_track: Option<TrackId>,
    pub rig: RigConfig,
    pub rig_generation: Generation,
    pub preset_name: String,
    pub preset_names: Vec<String>,
    pub tuner: TunerSnapshot,
    pub calibration: CalibrationSnapshot,
    pub input_device: String,
    pub output_device: String,
    pub status_message: String,
}

impl Default for EngineSnapshot {
    fn default() -> Self {
        Self {
            playing: false,
            recording: false,
            loop_enabled: false,
            playhead_tick: 0,
            loop_start_tick: 0,
            loop_end_tick: PPQ as u64 * 16,
            bpm: 120,
            metronome: false,
            sample_rate: 48_000,
            levels: LevelsSnapshot::default(),
            tracks: Vec::new(),
            selected_track: None,
            rig: RigConfig::default(),
            rig_generation: Generation::default(),
            preset_name: "Init".into(),
            preset_names: Vec::new(),
            tuner: TunerSnapshot::default(),
            calibration: CalibrationSnapshot::default(),
            input_device: "No input".into(),
            output_device: "No output".into(),
            status_message: String::new(),
        }
    }
}
