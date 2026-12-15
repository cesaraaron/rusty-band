//! Portable `.rband` project persistence: a project folder named `*.rband`
//! containing `project.json`, the full rig snapshot, and portable stereo WAV
//! assets under `audio/`. Asset paths in the manifest are relative and validated
//! to stay inside the project folder on both save and load.

use crate::decode::decode_wav_f32;
use crate::session::{Session, Track, TrackData};
use anyhow::{Context, Result, anyhow, bail};
use rb_types::{Generation, RigConfig, TrackId, TrackKind};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

pub const PROJECT_FILE: &str = "project.json";
pub const PROJECT_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectTrack {
    pub id: u64,
    pub name: String,
    pub kind: TrackKind,
    pub muted: bool,
    pub solo: bool,
    pub record_armed: bool,
    pub gain: f32,
    pub pan: f32,
    pub start_tick: u64,
    pub generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectFile {
    pub version: u32,
    pub name: String,
    pub sample_rate: u32,
    pub bpm: u32,
    pub loop_enabled: bool,
    pub loop_start_tick: u64,
    pub loop_end_tick: u64,
    pub rig: RigConfig,
    #[serde(default)]
    pub selected_track: Option<u64>,
    pub tracks: Vec<ProjectTrack>,
}

/// A project loaded from disk, ready to be installed in the controller.
pub struct LoadedProject {
    pub name: String,
    pub session: Session,
    pub rig: RigConfig,
}

fn validate_relative(rel: &str) -> Result<PathBuf> {
    let p = Path::new(rel);
    if p.is_absolute() {
        bail!("absolute asset path not allowed: {rel}");
    }
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(c) => out.push(c),
            _ => bail!("asset path escapes project folder: {rel}"),
        }
    }
    if out.as_os_str().is_empty() {
        bail!("empty asset path");
    }
    Ok(out)
}

fn write_wav(path: &Path, data: &TrackData, sample_rate: u32) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec)
        .with_context(|| format!("creating {}", path.display()))?;
    for i in 0..data.frames() {
        w.write_sample(data.l[i])?;
        w.write_sample(data.r[i])?;
    }
    w.finalize()?;
    Ok(())
}

/// Save a session + rig into a portable project folder (`path`, typically
/// ending in `.rband`). Returns the manifest path. Assets are written before
/// the manifest is atomically committed.
pub fn save_project(
    path: impl AsRef<Path>,
    name: &str,
    session: &Session,
    rig: &RigConfig,
) -> Result<PathBuf> {
    let dir = path.as_ref();
    std::fs::create_dir_all(dir)
        .with_context(|| format!("creating project folder {}", dir.display()))?;
    let mut tracks = Vec::with_capacity(session.tracks().len());
    for t in session.tracks() {
        let audio = if let Some(data) = &t.data {
            let rel = format!("audio/track-{}.wav", t.id.0);
            let full = dir.join(&rel);
            write_wav(&full, data, session.sample_rate)?;
            Some(rel)
        } else {
            None
        };
        tracks.push(ProjectTrack {
            id: t.id.0,
            name: t.name.clone(),
            kind: t.kind,
            muted: t.muted,
            solo: t.solo,
            record_armed: t.record_armed,
            gain: t.gain,
            pan: t.pan,
            start_tick: t.start_tick,
            generation: t.generation.0,
            audio,
        });
    }
    let file = ProjectFile {
        version: PROJECT_VERSION,
        name: name.to_owned(),
        sample_rate: session.sample_rate,
        bpm: session.bpm,
        loop_enabled: session.loop_enabled,
        loop_start_tick: session.loop_start_tick,
        loop_end_tick: session.loop_end_tick,
        rig: rig.clone(),
        selected_track: session.selected().map(|id| id.0),
        tracks,
    };
    let json = serde_json::to_string_pretty(&file)?;
    let manifest = dir.join(PROJECT_FILE);
    let tmp = dir.join("project.json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, &manifest)?;
    Ok(manifest)
}

/// Load a portable project folder, decoding and rate-matching all assets.
pub fn load_project(path: impl AsRef<Path>) -> Result<LoadedProject> {
    let dir = path.as_ref();
    let manifest_path = if dir.is_file() {
        dir.to_path_buf()
    } else {
        dir.join(PROJECT_FILE)
    };
    let base = manifest_path
        .parent()
        .ok_or_else(|| anyhow!("invalid project path"))?
        .to_path_buf();
    let text = std::fs::read_to_string(&manifest_path)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    let file: ProjectFile = serde_json::from_str(&text)
        .with_context(|| format!("parsing {}", manifest_path.display()))?;
    if file.version != PROJECT_VERSION {
        bail!("unsupported project version {}", file.version);
    }
    let sample_rate = file.sample_rate.max(1);
    let mut tracks = Vec::with_capacity(file.tracks.len());
    for pt in &file.tracks {
        let data = match &pt.audio {
            Some(rel) => {
                let rel_path = validate_relative(rel)?;
                let full = base.join(rel_path);
                let mut d = decode_wav_f32(&full)?;
                // Ensure assets match project rate (re-save keeps it exact; resample
                // defensively if a WAV was edited externally).
                let spec_sr = hound::WavReader::open(&full)
                    .map(|r| r.spec().sample_rate)
                    .unwrap_or(sample_rate);
                if spec_sr != sample_rate {
                    let ratio = sample_rate as f32 / spec_sr.max(1) as f32;
                    d.l = rb_dsp::core::resample::resample(&d.l, ratio);
                    d.r = rb_dsp::core::resample::resample(&d.r, ratio);
                }
                Some(d)
            }
            None => None,
        };
        let generation = Generation::new(pt.generation);
        let mut track = Track {
            id: TrackId::new(pt.id),
            name: pt.name.clone(),
            kind: pt.kind,
            muted: pt.muted,
            solo: pt.solo,
            record_armed: pt.record_armed,
            gain: pt.gain,
            pan: pt.pan,
            start_tick: pt.start_tick,
            generation,
            data: None,
            peaks: Vec::new(),
        };
        track.replace_audio(data, generation);
        tracks.push(track);
    }
    let session = Session::restore(
        sample_rate,
        file.bpm,
        file.loop_enabled,
        file.loop_start_tick,
        file.loop_end_tick,
        tracks,
        file.selected_track.map(TrackId::new),
    );
    let mut rig = file.rig;
    rig.sanitize();
    Ok(LoadedProject {
        name: file.name,
        session,
        rig,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::TrackData;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rb-daw-proj-{}-{name}.rband", std::process::id()))
    }

    #[test]
    fn project_roundtrip_preserves_tracks_rig_and_audio() {
        let dir = temp_dir("roundtrip");
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Session::new(48_000);
        let gid = s.tracks()[0].id;
        s.set_track_data(
            gid,
            Some(TrackData::from_mono(
                (0..500).map(|i| i as f32 / 500.0).collect(),
            )),
        );
        s.set_gain(gid, 0.75);
        s.set_pan(gid, -0.2);
        let bid = s.add_backing(
            "Backing",
            TrackData::from_stereo(vec![0.1; 200], vec![-0.1; 200]),
        );
        s.set_start_tick(bid, 960);
        s.set_bpm(140);
        let mut rig = RigConfig::default();
        rig.amp = rb_types::AmpId::Jcm800;
        rig.amp_knobs = rig.amp.default_knobs();
        rig.set_amp_knob(0, 0.9);
        let manifest = save_project(&dir, "Test Song", &s, &rig).unwrap();
        assert!(manifest.exists());
        assert!(dir.join("audio/track-1.wav").exists());
        let loaded = load_project(&dir).unwrap();
        assert_eq!(loaded.name, "Test Song");
        assert_eq!(loaded.session.tracks().len(), 2);
        assert_eq!(loaded.session.bpm, 140);
        assert_eq!(loaded.rig.amp, rb_types::AmpId::Jcm800);
        assert!((loaded.rig.amp_knobs[0] - 0.9).abs() < 1e-6);
        let g = loaded.session.track(gid).unwrap();
        assert_eq!(g.frames(), 500);
        assert!((g.data.as_ref().unwrap().l[499] - 499.0 / 500.0).abs() < 1e-4);
        assert_eq!(loaded.session.track(bid).unwrap().start_tick, 960);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn escaping_asset_path_is_rejected() {
        assert!(validate_relative("../evil.wav").is_err());
        assert!(validate_relative("/etc/passwd").is_err());
        assert!(validate_relative("audio/track-1.wav").is_ok());
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let dir = temp_dir("badver");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(PROJECT_FILE),
            r#"{"version":999,"name":"x","sample_rate":48000,"bpm":120,"loop_enabled":false,"loop_start_tick":0,"loop_end_tick":0,"rig":{},"tracks":[]}"#,
        )
        .unwrap();
        assert!(load_project(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
