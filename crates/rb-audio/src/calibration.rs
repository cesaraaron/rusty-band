//! Input-level calibration: lock-free state, per-sample input conditioning and
//! pure calibration math + persistence.

use atomic_float::AtomicF32;
use rb_types::PickupClass;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Length of one measurement window in milliseconds.
pub const CAL_WINDOW_MS: f32 = 10.0;
/// Capacity of the audio → UI window-stats ring.
pub const CAL_RING_CAPACITY: usize = 4096;
/// `|x|` at or above this counts as raw clipping.
pub const CLIP_THRESHOLD: f32 = 0.999;
/// Time constant of the trim-gain smoother.
pub const TRIM_SMOOTH_MS: f32 = 20.0;

#[inline]
pub(crate) fn finite_or(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

#[inline]
pub fn db_lin(db: f32) -> f32 {
    if db.is_finite() {
        10f32.powf(db / 20.0)
    } else {
        0.0
    }
}

#[inline]
pub fn lin_db(x: f32) -> f32 {
    if x.is_finite() && x > 0.0 {
        20.0 * x.log10()
    } else {
        -120.0
    }
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f32 * p.clamp(0.0, 1.0)).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

/// Shared, lock-free input-calibration state (control thread ⇄ audio thread).
#[derive(Default)]
pub struct InputCalibration {
    pub trim_db: AtomicF32,
    pub measuring: AtomicBool,
    pub raw_clip: AtomicBool,
    pub stats_overflow: AtomicBool,
}

impl InputCalibration {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset_flags(&self) {
        self.raw_clip.store(false, Relaxed);
        self.stats_overflow.store(false, Relaxed);
    }
}

/// One accumulated measurement window on the raw (pre-trim) signal.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowStat {
    pub peak_raw: f32,
    pub sum_sq_raw: f32,
    pub frames: u32,
}

/// Audio-thread trim smoother state.
#[derive(Clone, Copy, Debug)]
pub struct TrimState {
    pub gain: f32,
    pub coeff: f32,
}

impl TrimState {
    pub fn new(sr: f32, trim_db: f32) -> Self {
        Self {
            gain: db_lin(trim_db),
            coeff: 1.0 - (-1.0 / (sr.max(1.0) * TRIM_SMOOTH_MS / 1000.0)).exp(),
        }
    }
}

/// Sticky flags raised by one processed block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub clipped: bool,
    pub overflow: bool,
}

/// Apply the smoothed trim to `buf` in place, reporting raw clipping and, while
/// `measuring`, accumulating windows into `sink`. Never allocates.
pub fn condition_block(
    buf: &mut [f32],
    state: &mut TrimState,
    win: &mut WindowStat,
    win_len: u32,
    target: f32,
    measuring: bool,
    mut sink: impl FnMut(WindowStat) -> bool,
) -> Flags {
    let mut flags = Flags::default();
    if !measuring {
        *win = WindowStat::default();
    }
    for x in buf.iter_mut() {
        let raw = if x.is_finite() { *x } else { 0.0 };
        if raw.abs() >= CLIP_THRESHOLD {
            flags.clipped = true;
        }
        if measuring {
            win.peak_raw = win.peak_raw.max(raw.abs());
            win.sum_sq_raw += raw * raw;
            win.frames += 1;
            if win.frames >= win_len {
                if !sink(*win) {
                    flags.overflow = true;
                }
                *win = WindowStat::default();
            }
        }
        state.gain += state.coeff * (target - state.gain);
        *x = raw * state.gain;
    }
    flags
}

// ── Persistence ───────────────────────────────────────────────────────────────

pub const REFERENCE_VERSION: u32 = 3;

/// Identity of an input: device name, channel count and guitar channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputIdentity {
    pub device: String,
    pub channels: u16,
    pub channel: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalibrationEntry {
    pub device: String,
    pub channels: u16,
    pub channel: u16,
    #[serde(default)]
    pub trim_db: f32,
    #[serde(default = "default_pickup")]
    pub pickup: PickupClass,
    #[serde(default)]
    pub measured_peak_dbfs: f32,
    #[serde(default)]
    pub target_peak_dbfs: f32,
    #[serde(default = "current_reference_version")]
    pub reference_version: u32,
    #[serde(default)]
    pub calibrated_unix: u64,
    #[serde(default)]
    pub note: String,
}

fn default_pickup() -> PickupClass {
    PickupClass::Humbucker
}

fn current_reference_version() -> u32 {
    REFERENCE_VERSION
}

impl CalibrationEntry {
    pub fn identity(&self) -> InputIdentity {
        InputIdentity {
            device: self.device.clone(),
            channels: self.channels,
            channel: self.channel,
        }
    }

    pub fn matches(&self, identity: &InputIdentity) -> bool {
        self.device == identity.device
            && self.channels == identity.channels
            && self.channel == identity.channel
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalibrationFile {
    #[serde(default = "current_reference_version")]
    pub version: u32,
    #[serde(default)]
    pub inputs: Vec<CalibrationEntry>,
}

pub fn calibration_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config/rusty-band/input-calibration.toml"))
}

fn read_file(path: &Path) -> CalibrationFile {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str::<CalibrationFile>(&text).ok())
        .unwrap_or_else(|| CalibrationFile {
            version: REFERENCE_VERSION,
            inputs: Vec::new(),
        })
}

fn write_file(path: &Path, file: &CalibrationFile) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = toml::to_string_pretty(file)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

pub fn load_calibration_at(path: &Path, identity: &InputIdentity) -> Option<CalibrationEntry> {
    read_file(path)
        .inputs
        .into_iter()
        .find(|e| e.matches(identity))
}

pub fn save_calibration_at(path: &Path, entry: &CalibrationEntry) -> std::io::Result<()> {
    let mut file = read_file(path);
    file.version = REFERENCE_VERSION;
    let identity = entry.identity();
    file.inputs.retain(|e| !e.matches(&identity));
    file.inputs.push(entry.clone());
    write_file(path, &file)
}

pub fn remove_calibration_at(path: &Path, identity: &InputIdentity) -> std::io::Result<()> {
    let mut file = read_file(path);
    file.inputs.retain(|e| !e.matches(identity));
    write_file(path, &file)
}

// ── Calibration computation ───────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct CalResult {
    pub measured_peak_dbfs: f32,
    pub noise_floor_dbfs: f32,
    pub target_peak_dbfs: f32,
    pub trim_db: f32,
    pub warnings: Vec<CalWarning>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalError {
    Clipped,
    TooShort,
    NoSignal,
    Overflow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalWarning {
    HighTrim,
    LowSnr,
    Clamped,
}

const MIN_PLAY_WINDOWS: usize = 200;

pub fn compute_calibration(
    play: &[WindowStat],
    noise: &[WindowStat],
    pickup: PickupClass,
    clipped: bool,
    overflow: bool,
) -> Result<CalResult, CalError> {
    if clipped {
        return Err(CalError::Clipped);
    }
    if overflow {
        return Err(CalError::Overflow);
    }
    if play.len() < MIN_PLAY_WINDOWS {
        return Err(CalError::TooShort);
    }
    let mut peaks: Vec<f32> = play.iter().map(|w| w.peak_raw).collect();
    peaks.sort_by(f32::total_cmp);
    let measured_peak_dbfs = lin_db(percentile(&peaks, 0.99));
    if measured_peak_dbfs < -50.0 {
        return Err(CalError::NoSignal);
    }
    let noise_frames: f32 = noise.iter().map(|w| w.frames as f32).sum();
    let noise_rms = if noise_frames <= 0.0 {
        0.0
    } else {
        (noise.iter().map(|w| w.sum_sq_raw).sum::<f32>() / noise_frames).sqrt()
    };
    let noise_floor_dbfs = lin_db(noise_rms);
    let target = pickup.target_peak_dbfs();
    let raw_trim = target - measured_peak_dbfs;
    let trim_db = raw_trim.clamp(-24.0, 24.0);
    let mut warnings = Vec::new();
    if (raw_trim - trim_db).abs() > f32::EPSILON {
        warnings.push(CalWarning::Clamped);
    }
    if trim_db > 18.0 {
        warnings.push(CalWarning::HighTrim);
    }
    if measured_peak_dbfs - noise_floor_dbfs < 40.0 {
        warnings.push(CalWarning::LowSnr);
    }
    Ok(CalResult {
        measured_peak_dbfs,
        noise_floor_dbfs,
        target_peak_dbfs: target,
        trim_db,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_trim_is_bit_transparent_and_measuring_accumulates() {
        let mut state = TrimState::new(48_000.0, 0.0);
        let mut win = WindowStat::default();
        let mut buf: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let orig = buf.clone();
        let mut got = Vec::new();
        let flags = condition_block(&mut buf, &mut state, &mut win, 250, 1.0, true, |w| {
            got.push(w);
            true
        });
        assert!(!flags.clipped && !flags.overflow);
        assert_eq!(got.len(), 4);
        for (a, b) in buf.iter().zip(orig.iter()) {
            assert!((a - b).abs() < 1e-6);
        }
    }

    #[test]
    fn trim_smooths_toward_target_and_clips_are_flagged() {
        let mut state = TrimState::new(48_000.0, 0.0);
        let mut win = WindowStat::default();
        let target = db_lin(12.0);
        for _ in 0..20 {
            let mut buf = vec![0.01f32; 4096];
            let flags = condition_block(&mut buf, &mut state, &mut win, 480, target, false, |_| true);
            assert!(!flags.clipped);
        }
        assert!((state.gain - target).abs() < 0.05);
        let mut hot = [1.0f32; 8];
        let flags = condition_block(&mut hot, &mut state, &mut win, 480, target, false, |_| true);
        assert!(flags.clipped);
    }

    #[test]
    fn calibration_math_rejects_clipped_or_silent_and_computes_trim() {
        let play: Vec<WindowStat> = (0..200)
            .map(|_| WindowStat {
                peak_raw: 0.1,
                sum_sq_raw: 0.001,
                frames: 480,
            })
            .collect();
        let noise = vec![WindowStat {
            peak_raw: 0.0001,
            sum_sq_raw: 0.00000001,
            frames: 480,
        }];
        let r = compute_calibration(&play, &noise, PickupClass::Humbucker, false, false).unwrap();
        assert!((r.trim_db - (-19.7 - (-20.0))).abs() < 1e-3);
        assert_eq!(
            compute_calibration(&play, &noise, PickupClass::Humbucker, true, false),
            Err(CalError::Clipped)
        );
        let silent: Vec<WindowStat> = (0..200)
            .map(|_| WindowStat::default())
            .collect();
        assert_eq!(
            compute_calibration(&silent, &noise, PickupClass::Humbucker, false, false),
            Err(CalError::NoSignal)
        );
    }

    #[test]
    fn calibration_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("rb-cal-test-{}", std::process::id()));
        let path = dir.join("cal.toml");
        let id = InputIdentity {
            device: "Scarlett".into(),
            channels: 2,
            channel: 0,
        };
        let entry = CalibrationEntry {
            device: id.device.clone(),
            channels: 2,
            channel: 0,
            trim_db: 6.5,
            pickup: PickupClass::SingleCoil,
            measured_peak_dbfs: -31.1,
            target_peak_dbfs: -24.6,
            reference_version: REFERENCE_VERSION,
            calibrated_unix: 0,
            note: String::new(),
        };
        save_calibration_at(&path, &entry).unwrap();
        let got = load_calibration_at(&path, &id).unwrap();
        assert!((got.trim_db - 6.5).abs() < 1e-6);
        remove_calibration_at(&path, &id).unwrap();
        assert!(load_calibration_at(&path, &id).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
