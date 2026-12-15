//! Offline audio decoding (WAV / MP3 / FLAC via symphonia) and resampling to the
//! session sample rate. Runs on worker threads, never on the audio thread.

use crate::session::TrackData;
use anyhow::{Context, Result, anyhow};
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Decode an audio file to stereo `TrackData` at `target_sr`.
pub fn decode_audio(path: impl AsRef<Path>, target_sr: u32) -> Result<TrackData> {
    let path = path.as_ref();
    let file = std::fs::File::open(path)
        .with_context(|| format!("opening audio file {}", path.display()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .with_context(|| format!("unsupported or corrupt audio file {}", path.display()))?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| anyhow!("audio file has no playable track"))?
        .clone();
    let track_id = track.id;
    let src_sr = track.codec_params.sample_rate.unwrap_or(44_100);
    let target_sr = target_sr.max(1);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .with_context(|| format!("no decoder for audio file {}", path.display()))?;

    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut l: Vec<f32> = Vec::new();
    let mut r: Vec<f32> = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(e) => return Err(e).context("reading audio packet"),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let capacity = decoded.capacity();
                if sample_buf.as_ref().is_none_or(|b| b.capacity() < capacity) {
                    sample_buf = Some(SampleBuffer::<f32>::new(capacity as u64, spec));
                }
                let buf = sample_buf
                    .as_mut()
                    .ok_or_else(|| anyhow!("sample buffer missing"))?;
                buf.copy_interleaved_ref(decoded);
                let channels = spec.channels.count().max(1);
                for frame in buf.samples().chunks(channels) {
                    let c0 = frame.first().copied().unwrap_or(0.0);
                    let c1 = frame.get(1).copied().unwrap_or(c0);
                    l.push(if c0.is_finite() { c0 } else { 0.0 });
                    r.push(if c1.is_finite() { c1 } else { 0.0 });
                }
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(e).context("decoding audio packet"),
        }
    }
    if l.is_empty() {
        return Err(anyhow!("audio file decoded to no samples"));
    }
    if src_sr != target_sr {
        let ratio = target_sr as f32 / src_sr as f32;
        l = rb_dsp::core::resample::resample(&l, ratio);
        r = rb_dsp::core::resample::resample(&r, ratio);
    }
    Ok(TrackData::from_stereo(l, r))
}

/// Decode a mono or stereo 32-bit float WAV written by capture/project save.
pub fn decode_wav_f32(path: impl AsRef<Path>) -> Result<TrackData> {
    let path = path.as_ref();
    let mut reader = hound::WavReader::open(path)
        .with_context(|| format!("opening WAV {}", path.display()))?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<std::result::Result<_, _>>()
            .with_context(|| format!("reading WAV {}", path.display()))?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1i64 << (spec.bits_per_sample.clamp(1, 32) - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 * scale))
                .collect::<std::result::Result<_, _>>()
                .with_context(|| format!("reading WAV {}", path.display()))?
        }
    };
    let mut l = Vec::with_capacity(samples.len() / channels);
    let mut r = Vec::with_capacity(samples.len() / channels);
    for frame in samples.chunks(channels) {
        let l0 = frame.first().copied().unwrap_or(0.0);
        let r0 = frame.get(1).copied().unwrap_or(l0);
        l.push(l0);
        r.push(r0);
    }
    Ok(TrackData::from_stereo(l, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rb-daw-decode-{}-{name}", std::process::id()))
    }

    #[test]
    fn decode_rejects_missing_file() {
        assert!(decode_audio("/nonexistent/rb-nope.mp3", 48_000).is_err());
    }

    #[test]
    fn decodes_wav_float_and_downmixes_mono() {
        let path = tmp("mono.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..512 {
            w.write_sample((i as f32 * 0.05).sin()).unwrap();
        }
        w.finalize().unwrap();
        let d = decode_audio(&path, 48_000).unwrap();
        assert_eq!(d.frames(), 512);
        assert_eq!(d.l.len(), d.r.len());
        assert!(d.mono(0).abs() < 1e-6);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wav_roundtrip_and_resample_length() {
        let path = tmp("stereo.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..1000 {
            let x = (i as f32 * 0.01).sin() * 0.5;
            w.write_sample(x).unwrap();
            w.write_sample(-x).unwrap();
        }
        w.finalize().unwrap();
        let d = decode_audio(&path, 48_000).unwrap();
        let expected = (1000.0f64 * 48_000.0 / 44_100.0).round() as usize;
        assert!(d.frames().abs_diff(expected) <= 1);
        let d2 = decode_wav_f32(&path).unwrap();
        assert_eq!(d2.frames(), 1000);
        assert!((d2.l[0] - 0.0).abs() < 1e-6);
        let _ = std::fs::remove_file(&path);
    }
}
