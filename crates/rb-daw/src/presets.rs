//! Factory presets for the 7 golden-era bands plus user preset persistence.

use anyhow::{Context, Result, bail};
use rb_types::{AmpId, CabId, PedalId, RigConfig, StageId};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A named rig preset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u32>,
    pub rig: RigConfig,
}

impl Preset {
    pub fn new(name: &str, description: &str, rig: RigConfig) -> Self {
        Self {
            name: name.to_owned(),
            description: Some(description.to_owned()),
            tags: Vec::new(),
            year: None,
            rig,
        }
    }
}

fn base(amp: AmpId, cab: CabId) -> Preset {
    let mut rig = RigConfig {
        amp,
        amp_knobs: amp.default_knobs(),
        cab,
        ..RigConfig::default()
    };
    rig.sanitize();
    Preset::new("", "", rig)
}

fn knob(p: &mut Preset, slug: &str, value: f32) {
    if let Some(i) = p.rig.amp.knob_slot(slug) {
        p.rig.set_amp_knob(i, value);
    }
}

fn pedal(p: &mut Preset, id: PedalId, enabled: bool, values: &[(&str, f32)]) {
    let stage = StageId::Pedal(id);
    if let Some(slot) = p.rig.chain.slot_mut(stage) {
        slot.bypassed = !enabled;
    }
    let specs = id.params();
    for (slug, value) in values {
        if let Some(idx) = specs.iter().position(|s| s.slug == *slug) {
            p.rig.chain.set_param(id, idx, *value);
        }
    }
}

fn cab(p: &mut Preset, mic_pos: f32, blend: f32, room: f32) {
    p.rig.mic_pos = mic_pos;
    p.rig.mic_blend = blend;
    p.rig.mic_room = room;
}

fn master(p: &mut Preset, width: f32, output: f32) {
    p.rig.master_width = width;
    p.rig.master_output = output;
}

/// The 7 factory presets (Golden Era V1).
pub fn factory_presets() -> Vec<Preset> {
    let mut out = Vec::with_capacity(7);

    // 1. AC/DC — Back in Black
    let mut p = base(AmpId::Plexi, CabId::Marshall);
    p.name = "AC/DC Back in Black".into();
    p.description =
        Some("Cranked Plexi + Greenbacks with a low-drive TS bite, dry and immediate.".into());
    p.tags = vec!["ac/dc".into(), "rhythm".into(), "hard rock".into()];
    p.year = Some(1980);
    knob(&mut p, "gain", 0.66);
    knob(&mut p, "bass", 0.38);
    knob(&mut p, "mid", 0.64);
    knob(&mut p, "treble", 0.60);
    knob(&mut p, "presence", 0.52);
    cab(&mut p, 0.54, 0.20, 0.10);
    pedal(
        &mut p,
        PedalId::NoiseGate,
        true,
        &[("threshold", 0.08), ("release", 0.45)],
    );
    pedal(
        &mut p,
        PedalId::TubeScreamer,
        true,
        &[("drive", 0.12), ("tone", 0.58), ("level", 0.55)],
    );
    pedal(&mut p, PedalId::Reverb, false, &[("mix", 0.0)]);
    master(&mut p, 1.0, 0.55);
    out.push(p);

    // 2. Pink Floyd — Comfortably Numb
    let mut p = base(AmpId::Hiwatt, CabId::Wem);
    p.name = "Pink Floyd Comfortably Numb".into();
    p.description = Some(
        "TS before Big Muff into a Hiwatt DR103 and WEM 4x12, chorus, digital delay and hall."
            .into(),
    );
    p.tags = vec!["pink floyd".into(), "lead".into(), "classic rock".into()];
    p.year = Some(1979);
    knob(&mut p, "gain", 0.48);
    knob(&mut p, "bass", 0.15);
    knob(&mut p, "mid", 0.28);
    knob(&mut p, "treble", 0.65);
    knob(&mut p, "presence", 0.56);
    knob(&mut p, "master", 0.50);
    cab(&mut p, 0.52, 0.22, 0.22);
    pedal(
        &mut p,
        PedalId::NoiseGate,
        true,
        &[("threshold", 0.14), ("release", 0.50)],
    );
    pedal(
        &mut p,
        PedalId::Compressor,
        true,
        &[("sustain", 0.38), ("attack", 0.42), ("level", 0.52)],
    );
    pedal(
        &mut p,
        PedalId::Fuzz,
        true,
        &[
            ("fuzz", 0.30),
            ("tone", 0.60),
            ("level", 0.45),
            ("type", 0.0),
            ("model", 0.0),
        ],
    );
    pedal(
        &mut p,
        PedalId::TubeScreamer,
        true,
        &[("drive", 0.10), ("tone", 0.50), ("level", 0.35)],
    );
    pedal(
        &mut p,
        PedalId::Chorus,
        true,
        &[("rate", 0.45), ("depth", 0.50), ("mix", 0.12)],
    );
    pedal(
        &mut p,
        PedalId::Delay,
        true,
        &[
            ("time", 0.90),
            ("feedback", 0.30),
            ("mix", 0.17),
            ("type", 0.0),
        ],
    );
    pedal(
        &mut p,
        PedalId::Reverb,
        true,
        &[("room", 0.55), ("damp", 0.48), ("mix", 0.12)],
    );
    // TS before Muff
    p.rig
        .chain
        .move_stage(StageId::Pedal(PedalId::TubeScreamer), -1);
    master(&mut p, 1.0, 0.50);
    out.push(p);

    // 3. Led Zeppelin — Stairway
    let mut p = base(AmpId::Supro, CabId::Supro);
    p.name = "Led Zeppelin Stairway".into();
    p.description =
        Some("Small Supro combo pushed into a boxy 1x10 with a short slap and damped room.".into());
    p.tags = vec!["led zeppelin".into(), "lead".into(), "classic rock".into()];
    p.year = Some(1971);
    knob(&mut p, "gain", 1.0);
    knob(&mut p, "treble", 0.60);
    cab(&mut p, 0.50, 0.20, 0.22);
    pedal(
        &mut p,
        PedalId::NoiseGate,
        true,
        &[("threshold", 0.12), ("release", 0.36)],
    );
    pedal(
        &mut p,
        PedalId::TubeScreamer,
        true,
        &[("drive", 0.18), ("tone", 0.58), ("level", 0.66)],
    );
    pedal(
        &mut p,
        PedalId::Delay,
        true,
        &[
            ("time", 0.26),
            ("feedback", 0.18),
            ("mix", 0.14),
            ("type", 0.0),
        ],
    );
    pedal(
        &mut p,
        PedalId::Reverb,
        true,
        &[("room", 0.38), ("damp", 0.52), ("mix", 0.14)],
    );
    master(&mut p, 1.0, 0.50);
    out.push(p);

    // 4. Guns N' Roses — Sweet Child O' Mine
    let mut p = base(AmpId::Jcm800, CabId::Marshall);
    p.name = "Guns N' Roses Sweet Child".into();
    p.description =
        Some("Hot-rodded JCM800 rhythm and lead crunch with a TS mid boost and room.".into());
    p.tags = vec!["guns n roses".into(), "hard rock".into(), "lead".into()];
    p.year = Some(1987);
    knob(&mut p, "gain", 0.82);
    knob(&mut p, "bass", 0.55);
    knob(&mut p, "mid", 0.55);
    knob(&mut p, "treble", 0.68);
    knob(&mut p, "presence", 0.55);
    knob(&mut p, "master", 0.55);
    cab(&mut p, 0.50, 0.25, 0.15);
    pedal(
        &mut p,
        PedalId::NoiseGate,
        true,
        &[("threshold", 0.10), ("release", 0.40)],
    );
    pedal(
        &mut p,
        PedalId::TubeScreamer,
        true,
        &[("drive", 0.25), ("tone", 0.62), ("level", 0.60)],
    );
    pedal(
        &mut p,
        PedalId::Delay,
        true,
        &[
            ("time", 0.25),
            ("feedback", 0.22),
            ("mix", 0.10),
            ("type", 0.0),
        ],
    );
    pedal(
        &mut p,
        PedalId::Reverb,
        true,
        &[("room", 0.45), ("damp", 0.50), ("mix", 0.12)],
    );
    master(&mut p, 1.0, 0.52);
    out.push(p);

    // 5. Van Halen — Eruption
    let mut p = base(AmpId::Plexi, CabId::Marshall);
    p.name = "Van Halen Eruption".into();
    p.description = Some("Brown-sound Plexi with a slow phaser sweep and tape-style echo.".into());
    p.tags = vec!["van halen".into(), "lead".into(), "hard rock".into()];
    p.year = Some(1978);
    knob(&mut p, "gain", 0.88);
    knob(&mut p, "bass", 0.45);
    knob(&mut p, "mid", 0.40);
    knob(&mut p, "treble", 0.72);
    knob(&mut p, "presence", 0.60);
    cab(&mut p, 0.55, 0.30, 0.12);
    pedal(
        &mut p,
        PedalId::TubeScreamer,
        true,
        &[("drive", 0.20), ("tone", 0.55), ("level", 0.50)],
    );
    pedal(
        &mut p,
        PedalId::Phaser,
        true,
        &[
            ("rate", 0.25),
            ("depth", 0.55),
            ("feedback", 0.35),
            ("mix", 0.50),
            ("type", 0.0),
        ],
    );
    pedal(
        &mut p,
        PedalId::Delay,
        true,
        &[
            ("time", 0.35),
            ("feedback", 0.30),
            ("mix", 0.20),
            ("type", 0.0),
        ],
    );
    pedal(
        &mut p,
        PedalId::Reverb,
        true,
        &[("room", 0.50), ("damp", 0.40), ("mix", 0.15)],
    );
    master(&mut p, 1.0, 0.55);
    out.push(p);

    // 6. The Beatles — Abbey Road
    let mut p = base(AmpId::Vox, CabId::Vox);
    p.name = "The Beatles Abbey Road".into();
    p.description =
        Some("Chimey AC30 top boost with gentle compression, chorus and a warm plate.".into());
    p.tags = vec!["the beatles".into(), "clean".into(), "classic rock".into()];
    p.year = Some(1969);
    knob(&mut p, "gain", 0.65);
    knob(&mut p, "bass", 0.65);
    knob(&mut p, "treble", 0.68);
    knob(&mut p, "cut", 0.35);
    cab(&mut p, 0.45, 0.40, 0.20);
    pedal(
        &mut p,
        PedalId::Compressor,
        true,
        &[
            ("sustain", 0.45),
            ("attack", 0.35),
            ("level", 0.55),
            ("voice", 0.0),
        ],
    );
    pedal(
        &mut p,
        PedalId::Chorus,
        true,
        &[("rate", 0.25), ("depth", 0.45), ("mix", 0.35)],
    );
    pedal(
        &mut p,
        PedalId::Reverb,
        true,
        &[("room", 0.42), ("damp", 0.50), ("mix", 0.18)],
    );
    master(&mut p, 1.0, 0.50);
    out.push(p);

    // 7. Eagles — Hotel California
    let mut p = base(AmpId::Tweed, CabId::Tweed);
    p.name = "Eagles Hotel California".into();
    p.description = Some(
        "Cranked Tweed Deluxe lead tone with a low-drive bite, 200 ms echo and warm hall.".into(),
    );
    p.tags = vec!["eagles".into(), "lead".into(), "classic rock".into()];
    p.year = Some(1976);
    knob(&mut p, "gain", 0.82);
    knob(&mut p, "treble", 0.62);
    cab(&mut p, 0.48, 0.30, 0.28);
    pedal(
        &mut p,
        PedalId::NoiseGate,
        true,
        &[("threshold", 0.14), ("release", 0.42)],
    );
    pedal(
        &mut p,
        PedalId::TubeScreamer,
        true,
        &[("drive", 0.18), ("tone", 0.56), ("level", 0.70)],
    );
    pedal(
        &mut p,
        PedalId::Delay,
        true,
        &[
            ("time", 0.40),
            ("feedback", 0.28),
            ("mix", 0.18),
            ("type", 0.0),
        ],
    );
    pedal(
        &mut p,
        PedalId::Reverb,
        true,
        &[("room", 0.47), ("damp", 0.55), ("mix", 0.20)],
    );
    master(&mut p, 1.0, 0.50);
    out.push(p);

    for p in &mut out {
        p.rig.sanitize();
    }
    out
}

pub fn presets_root() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config/rusty-band/presets"))
}

fn sanitize_file_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    while s.contains("__") {
        s = s.replace("__", "_");
    }
    let s = s.trim_matches('_').to_lowercase();
    if s.is_empty() { "preset".into() } else { s }
}

/// Save a user preset into `dir`. Atomic write (temp + rename).
pub fn save_preset_to_dir(dir: &Path, preset: &Preset) -> Result<PathBuf> {
    if preset.name.trim().is_empty() {
        bail!("preset name cannot be empty");
    }
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.toml", sanitize_file_name(&preset.name)));
    let text = toml::to_string_pretty(preset).context("serializing preset")?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Save a user preset to `~/.config/rusty-band/presets/`.
pub fn save_user_preset(preset: &Preset) -> Result<PathBuf> {
    let dir = presets_root().context("cannot determine home directory")?;
    save_preset_to_dir(&dir, preset)
}

/// Load all user presets from `dir` (malformed files are skipped).
pub fn load_presets_from_dir(dir: &Path) -> Vec<Preset> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(mut preset) = toml::from_str::<Preset>(&text)
        {
            preset.rig.sanitize();
            out.push(preset);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// All presets: factory first, then user presets.
pub fn load_all_presets() -> Vec<Preset> {
    let mut out = factory_presets();
    if let Some(dir) = presets_root() {
        out.extend(load_presets_from_dir(&dir));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_factory_presets_are_valid_and_unique() {
        let presets = factory_presets();
        assert_eq!(presets.len(), 7);
        let names: std::collections::HashSet<_> = presets.iter().map(|p| p.name.clone()).collect();
        assert_eq!(names.len(), 7);
        for p in &presets {
            let mut rig = p.rig.clone();
            rig.sanitize();
            assert_eq!(rig.chain.slots.len(), 14, "{}", p.name);
            assert!(rig.chain.is_active(StageId::Amp) || rig.chain.find(StageId::Amp).is_some());
            assert!(rig.chain.find(StageId::Cab).is_some());
            assert!(
                rig.chain
                    .slots
                    .iter()
                    .all(|s| s.params.iter().all(|v| v.is_finite()))
            );
        }
    }

    #[test]
    fn comfortably_numb_has_ts_before_fuzz() {
        let presets = factory_presets();
        let p = presets
            .iter()
            .find(|p| p.name.contains("Comfortably"))
            .unwrap();
        let ts = p
            .rig
            .chain
            .find(StageId::Pedal(PedalId::TubeScreamer))
            .unwrap();
        let fuzz = p.rig.chain.find(StageId::Pedal(PedalId::Fuzz)).unwrap();
        assert!(ts < fuzz);
    }

    #[test]
    fn preset_toml_roundtrip_and_dir_load() {
        let dir = std::env::temp_dir().join(format!("rb-daw-presets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let presets = factory_presets();
        for p in &presets {
            save_preset_to_dir(&dir, p).unwrap();
        }
        let loaded = load_presets_from_dir(&dir);
        assert_eq!(loaded.len(), 7);
        for p in &presets {
            assert!(loaded.iter().any(|l| l.name == p.name));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
