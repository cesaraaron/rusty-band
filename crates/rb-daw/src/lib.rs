//! `rb-daw` — control-thread session, decoding, portable project persistence,
//! offline export, presets and the unified [`StudioController`].

pub mod controller;
pub mod decode;
pub mod export;
pub mod fidelity;
pub mod presets;
pub mod project;
pub mod session;

pub use controller::StudioController;
pub use decode::{decode_audio, decode_wav_f32};
pub use export::{ExportOptions, ExportReport, export_wav, export_wav_with_options};
pub use fidelity::{FidelityReport, render_preset_report, run_fidelity_harness};
pub use presets::{Preset, factory_presets, load_all_presets, save_user_preset};
pub use project::{LoadedProject, load_project, save_project};
pub use session::{Session, Track, TrackData, compute_peaks};

pub use rb_types;

#[cfg(test)]
mod controller_tests {
    use super::*;
    use rb_types::*;
    use std::sync::atomic::Ordering::Relaxed;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rb-daw-ctl-{}-{name}", std::process::id()))
    }

    #[test]
    fn rig_commands_update_snapshot_and_rig_generation() {
        let mut c = StudioController::headless(48_000);
        let g0 = c.snapshot().rig_generation;
        c.handle(AppCommand::SetAmp(AmpId::Jcm800));
        assert_eq!(c.rig.amp, AmpId::Jcm800);
        c.handle(AppCommand::SetAmpKnob {
            index: 0,
            value: 0.9,
        });
        assert!((c.rig.amp_knobs[0] - 0.9).abs() < 1e-6);
        c.handle(AppCommand::SetCab(CabId::Wem));
        assert_eq!(c.rig.cab, CabId::Wem);
        let ts = StageId::Pedal(PedalId::TubeScreamer);
        c.handle(AppCommand::ToggleStage(ts));
        assert!(!c.rig.chain.slot(ts).unwrap().bypassed);
        c.handle(AppCommand::SetStageParam {
            pedal: PedalId::TubeScreamer,
            index: 0,
            value: 0.8,
        });
        assert!((c.rig.chain.slot(ts).unwrap().params[0] - 0.8).abs() < 1e-6);
        let before = c.rig.chain.find(ts).unwrap();
        c.handle(AppCommand::MoveStage {
            stage: ts,
            delta: -1,
        });
        assert!(c.rig.chain.find(ts).unwrap() != before);
        let snap = c.snapshot();
        assert!(snap.rig_generation != g0);
        assert_eq!(snap.rig.amp, AmpId::Jcm800);
    }

    #[test]
    fn select_audio_devices_with_missing_device_fails_safely() {
        let mut c = StudioController::headless(48_000);
        c.handle(AppCommand::SelectAudioDevices {
            input: "__missing_input_device__".into(),
            channel: 0,
            output: "__missing_output_device__".into(),
        });
        assert!(c.engine.is_none());
        assert!(c.needs_audio_setup());
        assert!(
            c.status.contains("Audio connect failed"),
            "status: {}",
            c.status
        );
    }

    #[test]
    fn preset_load_updates_rig_and_name() {
        let mut c = StudioController::headless(48_000);
        assert_eq!(c.presets.len().min(7), 7);
        c.handle(AppCommand::LoadPreset("Pink Floyd Comfortably Numb".into()));
        assert_eq!(c.preset_name, "Pink Floyd Comfortably Numb");
        assert_eq!(c.rig.amp, AmpId::Hiwatt);
        assert_eq!(c.rig.cab, CabId::Wem);
        let ts = c
            .rig
            .chain
            .find(StageId::Pedal(PedalId::TubeScreamer))
            .unwrap();
        let fz = c.rig.chain.find(StageId::Pedal(PedalId::Fuzz)).unwrap();
        assert!(ts < fz);
        let snap = c.snapshot();
        assert_eq!(snap.preset_names.len(), c.presets.len());
    }

    #[test]
    fn transport_and_track_commands_update_snapshot() {
        let mut c = StudioController::headless(48_000);
        c.handle(AppCommand::SetBpm(140));
        c.handle(AppCommand::Play);
        c.handle(AppCommand::SetLoop {
            start_tick: 0,
            end_tick: 3840,
        });
        c.handle(AppCommand::ToggleLoop);
        c.handle(AppCommand::SeekTicks(1920));
        c.handle(AppCommand::ToggleMetronome);
        let snap = c.snapshot();
        assert!(snap.playing);
        assert_eq!(snap.bpm, 140);
        assert!(snap.loop_enabled);
        assert_eq!(snap.loop_end_tick, 3840);
        assert_eq!(snap.playhead_tick, 1920);
        assert!(snap.metronome);
        let id = c.session.tracks()[0].id;
        c.handle(AppCommand::TrackGain {
            track: id,
            gain: 0.5,
        });
        c.handle(AppCommand::TrackPan {
            track: id,
            pan: -0.4,
        });
        c.handle(AppCommand::TrackMute {
            track: id,
            muted: true,
        });
        let s = c.snapshot();
        let t = s.tracks.iter().find(|t| t.id == id).unwrap();
        assert!((t.gain - 0.5).abs() < 1e-6);
        assert!((t.pan + 0.4).abs() < 1e-6);
        assert!(t.muted);
        c.handle(AppCommand::Pause);
        assert!(!c.snapshot().playing);
    }

    #[test]
    fn import_export_and_project_roundtrip_through_controller() {
        // Make a small WAV backing file.
        let wav = tmp("backing.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&wav, spec).unwrap();
        for i in 0..2400 {
            w.write_sample((i as f32 * 0.06).sin() * 0.2).unwrap();
        }
        w.finalize().unwrap();
        let mut c = StudioController::headless(48_000);
        let id = c.import_track(wav.clone()).unwrap();
        assert_eq!(c.session.track(id).unwrap().kind, TrackKind::Backing);
        assert_eq!(c.session.track(id).unwrap().frames(), 2400);
        let out = tmp("mix.wav");
        let _ = std::fs::remove_file(&out);
        let report = c.export_file(&out).unwrap();
        assert!(report.frames >= 2400);
        assert!(out.exists());
        let proj = tmp("proj.rband");
        let _ = std::fs::remove_dir_all(&proj);
        c.save_project_file(&proj, "My Song").unwrap();
        let mut c2 = StudioController::headless(48_000);
        c2.load_project_file(&proj).unwrap();
        assert_eq!(c2.preset_name, "My Song");
        assert!(
            c2.session
                .tracks()
                .iter()
                .any(|t| t.kind == TrackKind::Backing && t.frames() == 2400)
        );
        let _ = std::fs::remove_file(&wav);
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_dir_all(&proj);
    }

    #[test]
    fn calibration_commands_update_snapshot_and_trim() {
        let mut c = StudioController::headless(48_000);
        c.handle(AppCommand::SetInputTrim(6.0));
        assert_eq!(c.snapshot().calibration.trim_db, 6.0);
        c.handle(AppCommand::SetPickupClass(PickupClass::SingleCoil));
        assert_eq!(c.snapshot().calibration.pickup, PickupClass::SingleCoil);
        c.handle(AppCommand::StartCalibration);
        assert!(c.snapshot().calibration.measuring);
        // Feed 200 synthetic windows via shared calibration? finish without enough.
        c.handle(AppCommand::StopCalibration);
        assert!(!c.snapshot().calibration.measuring);
        assert_eq!(c.calibration.trim_db.load(Relaxed), 6.0);
    }
}
