//! Audio device enumeration, low-latency config negotiation and selection probe.

use anyhow::{Context, Result, anyhow};
use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputInfo {
    pub name: String,
    pub channels: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceInfo {
    pub inputs: Vec<InputInfo>,
    pub outputs: Vec<String>,
}

/// Persisted audio device selection (`~/.config/rusty-band/audio.toml`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioSelection {
    pub input: String,
    #[serde(default)]
    pub channel: usize,
    pub output: String,
}

/// Path of the saved audio selection.
pub fn selection_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config/rusty-band/audio.toml"))
}

/// Load the saved selection at an explicit path (test seam).
pub fn load_selection_at(path: &Path) -> Option<AudioSelection> {
    let text = std::fs::read_to_string(path).ok()?;
    tomllib(&text).ok()
}

fn tomllib(text: &str) -> std::result::Result<AudioSelection, toml::de::Error> {
    toml::from_str(text)
}

/// Save the selection at an explicit path atomically (test seam).
pub fn save_selection_at(path: &Path, selection: &AudioSelection) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating config dir {}", parent.display()))?;
    }
    let text = toml::to_string_pretty(selection).context("serializing audio selection")?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("committing {}", path.display()))?;
    Ok(())
}

/// Load the saved audio selection from `~/.config/rusty-band/audio.toml`.
pub fn load_selection() -> Option<AudioSelection> {
    selection_path().and_then(|p| load_selection_at(&p))
}

/// Persist the audio selection to `~/.config/rusty-band/audio.toml`.
pub fn save_selection(selection: &AudioSelection) -> Result<()> {
    let path = selection_path().context("cannot determine home directory")?;
    save_selection_at(&path, selection)
}

/// Human-readable description for a cpal device (0.18 API).
pub(crate) fn device_name(d: &cpal::Device, fallback_idx: usize) -> String {
    d.description()
        .map(|desc| desc.name().to_owned())
        .unwrap_or_else(|_| format!("device-{fallback_idx}"))
}

fn is_null_device(name: &str) -> bool {
    name.contains("Discard all samples") || name.eq_ignore_ascii_case("null")
}

/// Enumerate inputs, dropping the ALSA null pseudo-device and collapsing entries
/// sharing `(name, channels)`.
pub(crate) fn collect_inputs(host: &cpal::Host) -> Result<Vec<(cpal::Device, InputInfo)>> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (i, d) in host.input_devices()?.enumerate() {
        let name = device_name(&d, i);
        if is_null_device(&name) {
            continue;
        }
        let channels = d
            .default_input_config()
            .map(|c| c.channels() as usize)
            .unwrap_or(1);
        if seen.insert((name.clone(), channels)) {
            out.push((d, InputInfo { name, channels }));
        }
    }
    Ok(out)
}

/// Output counterpart to [`collect_inputs`].
pub(crate) fn collect_outputs(host: &cpal::Host) -> Result<Vec<(cpal::Device, String)>> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (i, d) in host.output_devices()?.enumerate() {
        let name = device_name(&d, i);
        if is_null_device(&name) {
            continue;
        }
        if seen.insert(name.clone()) {
            out.push((d, name));
        }
    }
    Ok(out)
}

/// List available audio devices (never panics; empty lists when none).
pub fn list_devices() -> DeviceInfo {
    let host = cpal::default_host();
    let inputs = collect_inputs(&host)
        .map(|v| v.into_iter().map(|(_, info)| info).collect())
        .unwrap_or_default();
    let outputs = collect_outputs(&host)
        .map(|v| v.into_iter().map(|(_, name)| name).collect())
        .unwrap_or_default();
    DeviceInfo { inputs, outputs }
}

/// Rank sample formats by conversion cost (prefer native f32/int formats).
pub(crate) fn format_rank(f: cpal::SampleFormat) -> u8 {
    match f {
        cpal::SampleFormat::F32 => 5,
        cpal::SampleFormat::I32 => 4,
        cpal::SampleFormat::I16 => 3,
        cpal::SampleFormat::U16 => 2,
        cpal::SampleFormat::I24 => 1,
        cpal::SampleFormat::U24 => 1,
        _ => 0,
    }
}

/// Negotiate matching input/output stream configs at the input's default rate.
pub(crate) fn negotiate_configs(
    input: &cpal::Device,
    output: &cpal::Device,
) -> Result<(
    cpal::StreamConfig,
    cpal::StreamConfig,
    f32,
    cpal::SampleFormat,
    cpal::SampleFormat,
)> {
    let in_sup = input
        .default_input_config()
        .map_err(|e| anyhow!("input default config: {e}"))?;
    let in_sr = in_sup.sample_rate();
    let in_fmt = in_sup.sample_format();
    let out_default = output.default_output_config().ok();
    let preferred_channels = out_default.as_ref().map(|c| c.channels());
    let out_sup = match out_default {
        Some(d) if d.sample_rate() == in_sr => d,
        _ => {
            let chosen = output.supported_output_configs().ok().and_then(|configs| {
                configs
                    .filter(|r| r.min_sample_rate() <= in_sr && r.max_sample_rate() >= in_sr)
                    .max_by_key(|r| {
                        (
                            Some(r.channels()) == preferred_channels,
                            format_rank(r.sample_format()),
                            r.channels(),
                        )
                    })
            });
            match chosen {
                Some(range) => range.with_sample_rate(in_sr),
                None => {
                    let default = output.default_output_config().map_err(|e| {
                        anyhow!("output has no supported config for {in_sr} Hz: {e}")
                    })?;
                    return Err(anyhow!(
                        "output does not support {in_sr} Hz (default {} Hz)",
                        default.sample_rate()
                    ));
                }
            }
        }
    };
    let out_fmt = out_sup.sample_format();
    let in_cfg: cpal::StreamConfig = in_sup.into();
    let out_cfg: cpal::StreamConfig = out_sup.into();
    Ok((in_cfg, out_cfg, in_sr as f32, in_fmt, out_fmt))
}

/// Requested low-latency buffer size (frames). Falls back to backend default.
pub const REQUESTED_BUFFER_FRAMES: u32 = 64;

/// Returns a copy of `cfg` with a replaced buffer size.
pub(crate) fn with_buffer(
    cfg: &cpal::StreamConfig,
    buffer_size: cpal::BufferSize,
) -> cpal::StreamConfig {
    cpal::StreamConfig {
        buffer_size,
        ..*cfg
    }
}

/// Probe whether a device accepts a small fixed buffer; returns the requested
/// size when supported or `None` (backend default) otherwise. Control-thread only.
pub fn probe_low_latency(device: &cpal::Device, is_input: bool, frames: u32) -> Option<u32> {
    // cpal does not expose supported buffer sizes directly; check that the
    // device exposes at least one config range and let `start()` fall back to
    // `BufferSize::Default` if stream construction rejects a fixed period.
    let has_config = if is_input {
        device
            .supported_input_configs()
            .ok()
            .and_then(|mut it| it.next())
            .is_some()
    } else {
        device
            .supported_output_configs()
            .ok()
            .and_then(|mut it| it.next())
            .is_some()
    };
    has_config.then_some(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_devices_never_panics_and_is_deterministic_shape() {
        let a = list_devices();
        let b = list_devices();
        assert_eq!(a.inputs.len(), b.inputs.len());
        assert_eq!(a.outputs.len(), b.outputs.len());
    }

    #[test]
    fn null_device_filter_matches_known_aliases() {
        assert!(is_null_device("Discard all samples (playback)"));
        assert!(is_null_device("null"));
        assert!(!is_null_device("MacBook Pro Microphone"));
    }

    #[test]
    fn format_rank_prefers_f32() {
        assert!(format_rank(cpal::SampleFormat::F32) > format_rank(cpal::SampleFormat::I16));
    }

    #[test]
    fn with_buffer_preserves_channels_and_rate() {
        let cfg = cpal::StreamConfig {
            channels: 2,
            sample_rate: 48_000,
            buffer_size: cpal::BufferSize::Default,
        };
        let c2 = with_buffer(&cfg, cpal::BufferSize::Fixed(64));
        assert_eq!(c2.channels, 2);
        assert_eq!(c2.sample_rate, 48_000);
        assert!(matches!(c2.buffer_size, cpal::BufferSize::Fixed(64)));
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn audio_selection_roundtrips_atomically() {
        let dir = std::env::temp_dir().join(format!("rb-audio-sel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("audio.toml");
        let sel = AudioSelection {
            input: "Scarlett 2i2".into(),
            channel: 1,
            output: "MacBook Speakers".into(),
        };
        save_selection_at(&path, &sel).unwrap();
        assert_eq!(load_selection_at(&path), Some(sel));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Scarlett 2i2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_malformed_selection_is_none() {
        let dir = std::env::temp_dir().join(format!("rb-audio-sel-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audio.toml");
        assert_eq!(load_selection_at(&path), None);
        std::fs::write(&path, "not = [valid").unwrap();
        assert_eq!(load_selection_at(&path), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
