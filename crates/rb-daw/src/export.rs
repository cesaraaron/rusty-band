//! Offline WAV export using exactly the realtime DSP (`rb-dsp::DspChain`,
//! `ticks_to_frames`, Program/Monitor buses with `-5 dB` trim and one
//! stereo-linked lookahead limiter at `-1 dBFS`).

use crate::session::Session;
use anyhow::{Context, Result, bail};
use rb_dsp::chain::DspChain;
use rb_dsp::core::limiter::Limiter;
use rb_dsp::core::mixer::stereo_balance;
use rb_types::TrackKind;
use rb_types::{MIX_HEADROOM, RigConfig};
use std::path::{Path, PathBuf};

/// Final mix ceiling matching `rb-audio::callback::MIX_CEILING` (-1 dBFS).
pub const EXPORT_CEILING: f32 = 0.891;

/// Export options.
#[derive(Clone, Copy, Debug)]
pub struct ExportOptions {
    /// Extra seconds rendered after the last track so delay/reverb tails ring out.
    pub tail_secs: f32,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self { tail_secs: 1.0 }
    }
}

/// Summary of a completed export.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportReport {
    pub path: PathBuf,
    pub frames: u64,
    pub sample_rate: u32,
    pub peak: f32,
    /// Maximum gain reduction applied by the output limiter (dB, <= 0).
    pub limiter_gr_db: f32,
}

struct GuitarVoice {
    track_idx: usize,
    chain: DspChain,
    start: u64,
}

/// Render the whole session to a stereo 32-bit float WAV at the session rate.
pub fn export_wav(
    session: &Session,
    rig: &RigConfig,
    dest: impl AsRef<Path>,
) -> Result<ExportReport> {
    export_wav_with_options(session, rig, dest, ExportOptions::default())
}

/// Render the whole session with explicit options.
pub fn export_wav_with_options(
    session: &Session,
    rig: &RigConfig,
    dest: impl AsRef<Path>,
    opts: ExportOptions,
) -> Result<ExportReport> {
    let dest = dest.as_ref();
    let sr = session.sample_rate.max(1);
    let mut rig = rig.clone();
    rig.sanitize();

    // Collect audible tracks with audio.
    let mut has_audio = false;
    let mut last_end = 0u64;
    let mut guitar_indices = Vec::new();
    for (i, t) in session.tracks().iter().enumerate() {
        let Some(data) = &t.data else { continue };
        if data.frames() == 0 {
            continue;
        }
        has_audio = true;
        let start = session.start_frame(t);
        last_end = last_end.max(start + data.frames() as u64);
        if t.kind == TrackKind::Guitar && session.is_audible(t) {
            guitar_indices.push(i);
        }
    }
    if !has_audio {
        bail!("nothing to export: session has no audio tracks");
    }
    let tail_frames = ((opts.tail_secs.max(0.0) * sr as f32).round() as u64).min(sr as u64 * 12);
    let total_frames = last_end + tail_frames;
    if total_frames == 0 {
        bail!("nothing to export");
    }

    // One independent chain per audible guitar track (re-amped independently).
    let mut guitars: Vec<GuitarVoice> = guitar_indices
        .into_iter()
        .map(|track_idx| {
            let t = &session.tracks()[track_idx];
            GuitarVoice {
                track_idx,
                chain: DspChain::new(sr as f32, &rig),
                start: session.start_frame(t),
            }
        })
        .collect();

    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating export dir {}", parent.display()))?;
    }
    let file_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow::anyhow!("invalid export path {}", dest.display()))?;
    let tmp = dest.with_file_name(format!(".{file_name}.tmp"));
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(&tmp, spec)
        .with_context(|| format!("creating {}", tmp.display()))?;
    let mut limiter = Limiter::output_stage_at(sr as f32, EXPORT_CEILING);
    let mut peak = 0.0f32;

    let tracks = session.tracks();
    for f in 0..total_frames {
        let mut backing_l = 0.0f32;
        let mut backing_r = 0.0f32;
        for t in tracks {
            if t.kind != TrackKind::Backing || !session.is_audible(t) {
                continue;
            }
            let Some(data) = &t.data else { continue };
            let start = session.start_frame(t);
            let Some(idx) = f.checked_sub(start) else {
                continue;
            };
            if idx >= data.frames() as u64 {
                continue;
            }
            let (l, r) = data.stereo(idx as usize);
            let (gl, gr) = stereo_balance(t.pan);
            let g = t.gain;
            backing_l += l * g * gl;
            backing_r += r * g * gr;
        }

        let mut program_l = 0.0f32;
        let mut program_r = 0.0f32;
        for gv in &mut guitars {
            let t = &tracks[gv.track_idx];
            let Some(data) = &t.data else { continue };
            let dry = match f.checked_sub(gv.start) {
                Some(idx) if idx < data.frames() as u64 => data.mono(idx as usize),
                _ => 0.0,
            };
            let (l, r) = gv.chain.process(dry, &rig);
            let (gl, gr) = stereo_balance(t.pan);
            let g = t.gain;
            program_l += l * g * gl;
            program_r += r * g * gr;
        }

        // Both buses get the -5 dB headroom trim, then one final limiter.
        let mix_l = (program_l + backing_l) * MIX_HEADROOM;
        let mix_r = (program_r + backing_r) * MIX_HEADROOM;
        let (out_l, out_r) = limiter.process(mix_l, mix_r);
        let out_l = if out_l.is_finite() { out_l } else { 0.0 };
        let out_r = if out_r.is_finite() { out_r } else { 0.0 };
        peak = peak.max(out_l.abs()).max(out_r.abs());
        writer
            .write_sample(out_l)
            .context("writing export sample")?;
        writer
            .write_sample(out_r)
            .context("writing export sample")?;
    }
    writer.finalize().context("finalizing export WAV")?;
    std::fs::rename(&tmp, dest).with_context(|| format!("committing export {}", dest.display()))?;
    let gr = limiter.take_gr_db();
    Ok(ExportReport {
        path: dest.to_path_buf(),
        frames: total_frames,
        sample_rate: sr,
        peak,
        limiter_gr_db: gr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Session, TrackData};

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rb-daw-export-{}-{name}.wav", std::process::id()))
    }

    fn sine_data(n: usize, amp: f32) -> TrackData {
        TrackData::from_mono(
            (0..n)
                .map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 220.0 / 48_000.0).sin() * amp)
                .collect(),
        )
    }

    #[test]
    fn empty_session_export_errors() {
        let mut s = Session::new(48_000);
        let id = s.tracks()[0].id;
        s.set_track_data(id, None);
        assert!(export_wav(&s, &RigConfig::default(), tmp("empty")).is_err());
    }

    #[test]
    fn export_writes_finite_bounded_stereo_wav() {
        let mut s = Session::new(48_000);
        let id = s.tracks()[0].id;
        s.set_track_data(id, Some(sine_data(24_000, 0.4)));
        let path = tmp("basic");
        let _ = std::fs::remove_file(&path);
        let opts = ExportOptions { tail_secs: 0.25 };
        let rep = export_wav_with_options(&s, &RigConfig::default(), &path, opts).unwrap();
        assert_eq!(rep.frames, 24_000 + 12_000);
        assert!(rep.peak.is_finite() && rep.peak <= EXPORT_CEILING + 1e-3);
        assert!(rep.limiter_gr_db <= 0.0);
        let mut reader = hound::WavReader::open(&path).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.channels, 2);
        assert_eq!(spec.sample_rate, 48_000);
        assert_eq!(spec.bits_per_sample, 32);
        assert_eq!(reader.samples::<f32>().count(), rep.frames as usize * 2);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn muted_track_is_not_rendered() {
        let mut s = Session::new(48_000);
        let gid = s.tracks()[0].id;
        s.set_track_data(gid, Some(sine_data(4_000, 0.5)));
        let path = tmp("muted");
        let _ = std::fs::remove_file(&path);
        let opts = ExportOptions { tail_secs: 0.0 };
        let with = export_wav_with_options(&s, &RigConfig::default(), &path, opts).unwrap();
        s.set_muted(gid, true);
        let path2 = tmp("muted2");
        let _ = std::fs::remove_file(&path2);
        let without = export_wav_with_options(&s, &RigConfig::default(), &path2, opts);
        // All tracks muted still counts as having audio, renders silence.
        let without = without.unwrap();
        assert!(with.peak > 0.001);
        assert!(without.peak < 1e-6, "peak {}", without.peak);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&path2);
    }

    #[test]
    fn export_is_deterministic() {
        let mut s = Session::new(48_000);
        let id = s.tracks()[0].id;
        s.set_track_data(id, Some(sine_data(4_000, 0.3)));
        let p1 = tmp("det1");
        let p2 = tmp("det2");
        let opts = ExportOptions { tail_secs: 0.0 };
        export_wav_with_options(&s, &RigConfig::default(), &p1, opts).unwrap();
        export_wav_with_options(&s, &RigConfig::default(), &p2, opts).unwrap();
        let a = std::fs::read(&p1).unwrap();
        let b = std::fs::read(&p2).unwrap();
        assert_eq!(a, b);
        let _ = std::fs::remove_file(&p1);
        let _ = std::fs::remove_file(&p2);
    }
}
