//! `StudioController` — control-thread facade receiving [`AppCommand`] values,
//! driving session/rig/presets/calibration/capture/import/export and producing
//! immutable [`EngineSnapshot`] views for any frontend.

use crate::decode::decode_audio;
use crate::export::{ExportReport, export_wav};
use crate::presets::{Preset, load_all_presets, save_user_preset};
use crate::project::{load_project, save_project};
use crate::session::{Session, TrackData, compute_peaks};
use anyhow::{Context, Result};
use rb_audio::calibration::{
    CAL_WINDOW_MS, CalibrationEntry, InputCalibration, InputIdentity, REFERENCE_VERSION,
    WindowStat, calibration_path, compute_calibration, save_calibration_at,
};
use rb_audio::callback::{RigPatch, SharedLevels, SharedTransport, stage_to_u8};
use rb_audio::capture::{
    CaptureCommand, CaptureResult, CaptureState, LivePeaks, spawn_capture_worker,
};
use rb_audio::devices::{AudioSelection, DeviceInfo, list_devices, load_selection, save_selection};
use rb_audio::engine::{AudioEngine, EngineConfig};
use rb_audio::player::PlayerTrack;
use rb_dsp::cab::{ExternalIrCab, LIVE_MAX_IR_LEN, load_ir};
use rb_dsp::core::tuner::{Tuner, note_of};
use rb_types::{
    AppCommand, CabId, CalibrationSnapshot, EngineSnapshot, Generation, LevelsSnapshot,
    PickupClass, RigConfig, TrackId, TrackKind, TunerSnapshot, ViewId, frames_to_ticks,
    ticks_to_frames,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
struct ControlTransport {
    playing: bool,
    metronome: bool,
    playhead_frame: u64,
}

/// The central UI-agnostic controller.
pub struct StudioController {
    pub session: Session,
    pub rig: RigConfig,
    pub presets: Vec<Preset>,
    pub preset_name: String,
    pub preset_index: Option<usize>,
    pub view: ViewId,
    pub status: String,
    pub devices: DeviceInfo,
    pub engine: Option<AudioEngine>,
    pub transport: Arc<SharedTransport>,
    pub levels: Arc<SharedLevels>,
    pub capture_state: Arc<CaptureState>,
    pub tuner: Arc<Tuner>,
    pub calibration: Arc<InputCalibration>,
    pub audio_selection: Option<AudioSelection>,
    pub input_channel: usize,
    pub audio_setup_required: bool,
    capture_tx: Option<Sender<CaptureCommand>>,
    capture_result_rx: Option<Receiver<CaptureResult>>,
    capture_live: Arc<Mutex<LivePeaks>>,
    recording: bool,
    recording_target: Option<TrackId>,
    import_rx: Option<Receiver<Result<(String, TrackData), String>>>,
    next_generation: Generation,
    local_transport: ControlTransport,
    cal_stats: Vec<WindowStat>,
    cal_snapshot: CalibrationSnapshot,
    cal_pickup: PickupClass,
    quit: bool,
    rig_generation: Generation,
}

impl StudioController {
    /// Start without grabbing the system default microphone. If a saved
    /// selection exists in `~/.config/rusty-band/audio.toml`, connect to those
    /// devices; otherwise stay headless and flag that Audio Setup is required.
    pub fn new() -> Self {
        let mut ctrl = Self::headless(48_000);
        if let Some(selection) = load_selection() {
            ctrl.audio_selection = Some(selection.clone());
            ctrl.input_channel = selection.channel;
            if let Err(e) = ctrl.connect_audio(selection) {
                ctrl.audio_setup_required = true;
                ctrl.status = format!("Audio setup required — press S to choose devices ({e})");
            }
        } else {
            ctrl.audio_setup_required = true;
            ctrl.status = "Audio setup required — press S to choose devices".into();
        }
        ctrl
    }

    /// True when no audio device is connected yet and the UI should prompt the
    /// user to pick input/channel/output.
    pub fn needs_audio_setup(&self) -> bool {
        self.audio_setup_required
    }

    /// Construct in headless mode (no cpal streams).
    pub fn headless(sample_rate: u32) -> Self {
        let sr = sample_rate.max(1);
        let devices = list_devices();
        let mut status = String::from("Ready (headless)");
        if devices.inputs.is_empty() || devices.outputs.is_empty() {
            status = "No audio devices found (headless)".into();
        }
        Self {
            session: Session::new(sr),
            rig: RigConfig::default(),
            presets: load_all_presets(),
            preset_name: "Init".into(),
            preset_index: None,
            view: ViewId::Studio,
            status,
            devices,
            engine: None,
            transport: Arc::new(SharedTransport::new()),
            levels: Arc::new(SharedLevels::new()),
            capture_state: Arc::new(CaptureState::new()),
            tuner: Arc::new(Tuner::new()),
            calibration: Arc::new(InputCalibration::new()),
            audio_selection: None,
            input_channel: 0,
            audio_setup_required: false,
            capture_tx: None,
            capture_result_rx: None,
            capture_live: Arc::new(Mutex::new(LivePeaks::new(sr))),
            recording: false,
            recording_target: None,
            import_rx: None,
            next_generation: Generation::new(1),
            local_transport: ControlTransport {
                playing: false,
                metronome: false,
                playhead_frame: 0,
            },
            cal_stats: Vec::new(),
            cal_snapshot: CalibrationSnapshot::default(),
            cal_pickup: PickupClass::Humbucker,
            quit: false,
            rig_generation: Generation::new(1),
        }
    }

    /// Build with an explicit engine config, opening real audio streams when
    /// possible and falling back to headless otherwise.
    pub fn with_config(config: EngineConfig, fallback_sr: u32) -> Self {
        let mut ctrl = Self::headless(fallback_sr);
        ctrl.input_channel = config.input_channel;
        match AudioEngine::start(RigConfig::default(), config.clone()) {
            Ok(mut engine) => {
                let sr = engine.sample_rate().round().max(1.0) as u32;
                if sr != ctrl.session.sample_rate {
                    ctrl.session = Session::new(sr);
                    ctrl.capture_live = Arc::new(Mutex::new(LivePeaks::new(sr)));
                }
                let state = Arc::clone(&engine.capture);
                if let Some(consumer) = engine.take_capture_consumer() {
                    ctrl.capture_tx = Some(spawn_capture_worker(consumer, state));
                }
                ctrl.capture_state = Arc::clone(&engine.capture);
                ctrl.tuner = Arc::clone(&engine.tuner);
                ctrl.calibration = Arc::clone(&engine.calibration);
                ctrl.transport = Arc::clone(&engine.transport);
                ctrl.levels = Arc::clone(&engine.levels);
                ctrl.engine = Some(engine);
                ctrl.status = "Audio ready".into();
                ctrl.audio_setup_required = false;
                if let Some(eng) = ctrl.engine.as_mut() {
                    eng.set_rig(&ctrl.rig);
                }
                ctrl.sync_transport();
            }
            Err(e) => {
                ctrl.audio_setup_required = true;
                ctrl.status = format!("Audio unavailable — headless mode ({e})");
            }
        }
        ctrl
    }

    /// Safely drop any current engine and reconnect to the selected devices,
    /// resampling session tracks if the new device runs at a different rate,
    /// reinstalling the rig/tracks/transport and persisting the selection.
    pub fn connect_audio(&mut self, selection: AudioSelection) -> Result<()> {
        if self.recording {
            self.stop_recording();
        }
        self.capture_tx = None;
        self.capture_result_rx = None;
        self.recording = false;
        self.recording_target = None;
        // Stop the previous streams/worker before opening the new devices.
        drop(self.engine.take());

        let cfg = EngineConfig {
            input_device: Some(selection.input.clone()),
            output_device: Some(selection.output.clone()),
            input_channel: selection.channel,
        };
        let mut engine = AudioEngine::start(self.rig.clone(), cfg)?;
        let new_sr = engine.sample_rate().round().max(1.0) as u32;
        if new_sr != self.session.sample_rate {
            let old_sr = self.session.sample_rate.max(1);
            let ratio = new_sr as f32 / old_sr as f32;
            for track in self.session.tracks_mut() {
                if let Some(data) = &mut track.data {
                    data.l = rb_dsp::core::resample::resample(&data.l, ratio);
                    data.r = rb_dsp::core::resample::resample(&data.r, ratio);
                }
                if let Some(data) = &track.data {
                    track.peaks = compute_peaks(data, 1024);
                }
            }
            self.session.sample_rate = new_sr;
            self.capture_live = Arc::new(Mutex::new(LivePeaks::new(new_sr)));
        }
        let state = Arc::clone(&engine.capture);
        if let Some(consumer) = engine.take_capture_consumer() {
            self.capture_tx = Some(spawn_capture_worker(consumer, state));
        }
        self.capture_state = Arc::clone(&engine.capture);
        self.tuner = Arc::clone(&engine.tuner);
        self.calibration = Arc::clone(&engine.calibration);
        self.transport = Arc::clone(&engine.transport);
        self.levels = Arc::clone(&engine.levels);
        self.engine = Some(engine);
        self.audio_selection = Some(selection.clone());
        self.input_channel = selection.channel;
        self.audio_setup_required = false;
        self.devices = list_devices();
        let save_err = save_selection(&selection).err();
        self.status = match save_err {
            Some(e) => format!("Audio connected (selection not saved: {e})"),
            None => format!(
                "Audio: {} ch {} → {}",
                selection.input,
                selection.channel + 1,
                selection.output
            ),
        };
        let rig = self.rig.clone();
        if let Some(eng) = self.engine.as_mut() {
            eng.set_rig(&rig);
        }
        let ids: Vec<TrackId> = self.session.tracks().iter().map(|t| t.id).collect();
        for id in ids {
            self.install_track_into_engine(id);
        }
        self.sync_transport();
        Ok(())
    }

    pub fn should_quit(&self) -> bool {
        self.quit
    }

    pub fn request_quit(&mut self) {
        self.quit = true;
    }

    fn sample_rate(&self) -> u32 {
        self.session.sample_rate
    }

    /// Push control-side transport state to the lock-free shared transport.
    pub fn sync_transport(&mut self) {
        let sr = self.sample_rate();
        let bpm = self.session.bpm;
        let ls = ticks_to_frames(self.session.loop_start_tick, bpm, sr);
        let le = ticks_to_frames(self.session.loop_end_tick, bpm, sr);
        self.transport
            .playing
            .store(self.local_transport.playing, Relaxed);
        self.transport
            .loop_enabled
            .store(self.session.loop_enabled, Relaxed);
        self.transport.loop_start.store(ls, Relaxed);
        self.transport.loop_end.store(le, Relaxed);
        self.transport.bpm.store(bpm, Relaxed);
        self.transport
            .metronome
            .store(self.local_transport.metronome, Relaxed);
    }

    fn send_patch(&mut self, patch: RigPatch) {
        if let Some(engine) = self.engine.as_mut() {
            let _ = engine.send_rig(patch);
        }
    }

    fn order_patch(&self) -> RigPatch {
        let mut order = [0u8; 14];
        let len = self.rig.chain.slots.len().min(14);
        for (i, slot) in self.rig.chain.slots.iter().take(len).enumerate() {
            order[i] = stage_to_u8(slot.stage);
        }
        RigPatch::SetOrder {
            order,
            len: len as u8,
        }
    }

    fn install_track_into_engine(&mut self, id: TrackId) {
        let payload = self.session.track(id).and_then(|t| {
            let data = t.data.as_ref()?;
            Some((
                t.kind,
                PlayerTrack {
                    l: data.l.clone(),
                    r: data.r.clone(),
                    start: self.session.start_frame(t) as usize,
                },
                t.gain,
                t.muted,
                t.pan,
                t.solo,
            ))
        });
        if let Some((kind, track, gain, muted, pan, solo)) = payload
            && let Some(engine) = self.engine.as_mut()
        {
            engine.install_track(id, kind, track, gain, muted, pan, solo);
        }
    }

    // ── Import ────────────────────────────────────────────────────────────
    pub fn import_track(&mut self, path: PathBuf) -> Result<TrackId> {
        let sr = self.sample_rate();
        let data = decode_audio(&path, sr)?;
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported")
            .to_owned();
        let id = self.session.add_backing(&name, data);
        self.install_track_into_engine(id);
        self.status = format!("Imported {}", path.display());
        Ok(id)
    }

    fn poll_imports(&mut self) {
        let Some(rx) = self.import_rx.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok((name, data))) => {
                let id = self.session.add_backing(&name, data);
                self.install_track_into_engine(id);
                self.status = format!("Imported {name}");
            }
            Ok(Err(e)) => self.status = format!("Import failed: {e}"),
            Err(TryRecvError::Empty) => self.import_rx = Some(rx),
            Err(TryRecvError::Disconnected) => self.status = "Import worker disconnected".into(),
        }
    }

    // ── Capture / recording ───────────────────────────────────────────────
    fn take_path(&self, generation: u64) -> PathBuf {
        let root = dirs::home_dir()
            .map(|h| h.join(".config/rusty-band/takes"))
            .unwrap_or_else(|| std::env::temp_dir().join("rusty-band-takes"));
        root.join(format!("take-{generation}.wav"))
    }

    fn start_recording(&mut self) {
        if self.recording {
            return;
        }
        if self.capture_tx.is_none() {
            self.status = "Recording requires the audio engine".into();
            return;
        }
        let target = self
            .session
            .tracks()
            .iter()
            .find(|t| t.kind == TrackKind::Guitar && t.record_armed)
            .or_else(|| {
                self.session
                    .selected_track()
                    .filter(|t| t.kind == TrackKind::Guitar)
            })
            .map(|t| t.id);
        let target = match target {
            Some(id) => id,
            None => {
                let id = self.session.add_track(TrackKind::Guitar, "Guitar Take");
                self.session.set_record_armed(id, true);
                id
            }
        };
        let generation = self.next_generation.bump().0;
        let path = self.take_path(generation);
        let (tx, rx) = channel();
        let sr = self.sample_rate();
        let live = Arc::new(Mutex::new(LivePeaks::new(sr)));
        self.capture_live = Arc::clone(&live);
        self.capture_result_rx = Some(rx);
        self.recording_target = Some(target);
        self.recording = true;
        self.capture_state.arm(generation);
        let sent = self.capture_tx.as_ref().is_some_and(|cmd| {
            cmd.send(CaptureCommand::Begin {
                generation,
                path,
                sample_rate: sr,
                result: tx,
                live,
            })
            .is_ok()
        });
        if !sent {
            self.recording = false;
            self.capture_state.disarm();
            self.status = "Could not start capture worker".into();
            return;
        }
        self.local_transport.playing = true;
        self.sync_transport();
        self.status = "Recording dry DI take…".into();
    }

    fn stop_recording(&mut self) {
        if !self.recording {
            return;
        }
        self.capture_state.disarm();
        if let Some(tx) = &self.capture_tx {
            let _ = tx.send(CaptureCommand::End);
        }
        self.recording = false;
        self.status = "Finalizing take…".into();
    }

    fn poll_capture(&mut self) {
        let Some(rx) = self.capture_result_rx.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(res) => {
                let target = self.recording_target.take();
                if let Some(track) = res.track {
                    if let Some(id) = target {
                        let data = TrackData::from_stereo(track.l, track.r);
                        let start_frame = self.capture_state.start_frame.load(Relaxed);
                        let start_tick = frames_to_ticks(
                            start_frame,
                            self.session.bpm,
                            self.session.sample_rate,
                        );
                        self.session.set_track_data(id, Some(data));
                        self.session.set_start_tick(id, start_tick);
                        self.install_track_into_engine(id);
                        self.status = format!("Recorded {} frames", res.frames);
                    }
                } else if let Some(err) = res.error {
                    self.status = format!("Take failed: {err}");
                } else {
                    self.status = "Take was empty".into();
                }
            }
            Err(TryRecvError::Empty) => self.capture_result_rx = Some(rx),
            Err(TryRecvError::Disconnected) => {
                self.status = "Capture worker disconnected".into();
            }
        }
    }

    // ── Presets ───────────────────────────────────────────────────────────
    fn load_preset(&mut self, preset: Preset, index: Option<usize>) {
        let mut rig = preset.rig;
        rig.sanitize();
        self.rig = rig.clone();
        self.preset_name = preset.name.clone();
        self.preset_index = index;
        self.rig_generation.bump();
        if let Some(engine) = self.engine.as_mut() {
            engine.set_rig(&rig);
        }
        self.status = format!("Loaded preset: {}", preset.name);
    }

    fn step_preset(&mut self, delta: i32) {
        if self.presets.is_empty() {
            return;
        }
        let n = self.presets.len() as i32;
        let cur = self.preset_index.unwrap_or(0) as i32;
        let next = ((cur + delta) % n + n) % n;
        let preset = self.presets[next as usize].clone();
        self.load_preset(preset, Some(next as usize));
    }

    // ── Project / export ──────────────────────────────────────────────────
    pub fn save_project_file(&self, path: impl AsRef<Path>, name: &str) -> Result<PathBuf> {
        save_project(path, name, &self.session, &self.rig)
    }

    pub fn load_project_file(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let loaded = load_project(path)?;
        let old_ids: Vec<TrackId> = self.session.tracks().iter().map(|t| t.id).collect();
        self.session = loaded.session;
        self.rig = loaded.rig;
        self.rig.sanitize();
        self.preset_name = loaded.name;
        self.preset_index = None;
        self.rig_generation.bump();
        if let Some(engine) = self.engine.as_mut() {
            for id in old_ids {
                engine.remove_track(id);
            }
            engine.set_rig(&self.rig);
        }
        let ids: Vec<TrackId> = self.session.tracks().iter().map(|t| t.id).collect();
        for id in ids {
            self.install_track_into_engine(id);
        }
        self.sync_transport();
        self.status = format!("Loaded project: {}", self.preset_name);
        Ok(())
    }

    pub fn export_file(&self, path: impl AsRef<Path>) -> Result<ExportReport> {
        export_wav(&self.session, &self.rig, path)
    }

    // ── Calibration ───────────────────────────────────────────────────────
    fn drain_cal(&mut self) {
        if let Some(engine) = self.engine.as_mut() {
            engine.drain_cal_stats(&mut self.cal_stats);
        }
        if self.cal_stats.len() > 8192 {
            self.cal_stats.drain(0..4096);
        }
        self.cal_snapshot.measuring = self.calibration.measuring.load(Relaxed);
        self.cal_snapshot.raw_clip = self.calibration.raw_clip.load(Relaxed);
        self.cal_snapshot.trim_db = self.calibration.trim_db.load(Relaxed);
        self.cal_snapshot.pickup = self.cal_pickup;
        let raw_peak = self
            .cal_stats
            .iter()
            .rev()
            .take(100)
            .map(|w| w.peak_raw)
            .fold(0.0f32, f32::max);
        self.cal_snapshot.raw_peak = raw_peak;
    }

    fn finish_calibration(&mut self) {
        self.calibration.measuring.store(false, Relaxed);
        self.cal_snapshot.measuring = false;
        if self.cal_stats.len() < 200 {
            self.status = "Calibration needs at least 2 s of playing".into();
            return;
        }
        let play = self.cal_stats.clone();
        match compute_calibration(
            &play,
            &[],
            self.cal_pickup,
            false,
            self.calibration.stats_overflow.load(Relaxed),
        ) {
            Ok(res) => {
                self.calibration.trim_db.store(res.trim_db, Relaxed);
                self.cal_snapshot.trim_db = res.trim_db;
                self.status = format!(
                    "Calibrated: peak {:.1} dBFS -> trim {:+.1} dB",
                    res.measured_peak_dbfs, res.trim_db
                );
            }
            Err(e) => self.status = format!("Calibration failed: {e:?}"),
        }
    }

    fn accept_calibration(&mut self) {
        let Some(path) = calibration_path() else {
            self.status = "No config directory for calibration".into();
            return;
        };
        let identity = InputIdentity {
            device: self
                .devices
                .inputs
                .first()
                .map(|i| i.name.clone())
                .unwrap_or_else(|| "default".into()),
            channels: self
                .devices
                .inputs
                .first()
                .map(|i| i.channels as u16)
                .unwrap_or(1),
            channel: 0,
        };
        let entry = CalibrationEntry {
            device: identity.device.clone(),
            channels: identity.channels,
            channel: identity.channel,
            trim_db: self.cal_snapshot.trim_db,
            pickup: self.cal_pickup,
            measured_peak_dbfs: 0.0,
            target_peak_dbfs: self.cal_pickup.target_peak_dbfs(),
            reference_version: REFERENCE_VERSION,
            calibrated_unix: 0,
            note: String::new(),
        };
        match save_calibration_at(&path, &entry) {
            Ok(()) => self.status = "Calibration saved".into(),
            Err(e) => self.status = format!("Saving calibration failed: {e}"),
        }
    }

    // ── Tuner helpers for overlays ────────────────────────────────────────
    pub fn set_tuner_active(&mut self, active: bool) {
        self.tuner.active.store(active, Relaxed);
        if active {
            self.tuner.reset.store(true, Release);
        }
    }

    pub fn toggle_tuner(&mut self) -> bool {
        let now = !self.tuner.active.load(Relaxed);
        self.set_tuner_active(now);
        now
    }

    // ── Command dispatch ──────────────────────────────────────────────────
    pub fn handle(&mut self, cmd: AppCommand) {
        match cmd {
            AppCommand::Play => {
                self.local_transport.playing = true;
                self.sync_transport();
            }
            AppCommand::Pause => {
                self.local_transport.playing = false;
                if self.recording {
                    self.stop_recording();
                }
                self.sync_transport();
            }
            AppCommand::TogglePlay => {
                let now = !self.local_transport.playing;
                self.local_transport.playing = now;
                if !now && self.recording {
                    self.stop_recording();
                }
                self.sync_transport();
            }
            AppCommand::Stop => {
                self.local_transport.playing = false;
                if self.recording {
                    self.stop_recording();
                }
                self.seek_ticks(0);
                self.sync_transport();
            }
            AppCommand::SeekTicks(tick) => self.seek_ticks(tick),
            AppCommand::ToggleLoop => {
                self.session.toggle_loop();
                self.sync_transport();
            }
            AppCommand::SetLoop {
                start_tick,
                end_tick,
            } => {
                let enabled = self.session.loop_enabled;
                self.session.set_loop(start_tick, end_tick, enabled);
                self.sync_transport();
            }
            AppCommand::SetBpm(bpm) => {
                self.session.set_bpm(bpm);
                self.sync_transport();
            }
            AppCommand::ToggleMetronome => {
                self.local_transport.metronome = !self.local_transport.metronome;
                self.sync_transport();
            }
            AppCommand::ToggleRecord => {
                if self.recording {
                    self.stop_recording();
                } else {
                    self.start_recording();
                }
            }
            AppCommand::ArmTrack(id) => {
                let target_armed = self
                    .session
                    .track(id)
                    .map(|t| !t.record_armed)
                    .unwrap_or(false);
                for t in self.session.tracks_mut() {
                    t.record_armed = false;
                }
                if target_armed {
                    self.session.set_record_armed(id, true);
                }
                self.session.select(id);
            }
            AppCommand::SelectTrack(id) => {
                if !self.session.select(id) {
                    self.status = "Track not found".into();
                }
            }
            AppCommand::TrackMute { track, muted } => {
                if self.session.set_muted(track, muted)
                    && let Some(engine) = self.engine.as_mut()
                {
                    engine.set_track_mute(track, muted);
                }
            }
            AppCommand::TrackSolo { track, solo } => {
                if self.session.set_solo(track, solo)
                    && let Some(engine) = self.engine.as_mut()
                {
                    engine.set_track_solo(track, solo);
                }
            }
            AppCommand::TrackRecordArm { track, armed } => {
                if armed {
                    for t in self.session.tracks_mut() {
                        t.record_armed = false;
                    }
                }
                self.session.set_record_armed(track, armed);
            }
            AppCommand::TrackGain { track, gain } => {
                if self.session.set_gain(track, gain)
                    && let Some(engine) = self.engine.as_mut()
                {
                    engine
                        .set_track_gain(track, self.session.track(track).map_or(gain, |t| t.gain));
                }
            }
            AppCommand::TrackPan { track, pan } => {
                if self.session.set_pan(track, pan)
                    && let Some(engine) = self.engine.as_mut()
                {
                    engine.set_track_pan(track, self.session.track(track).map_or(pan, |t| t.pan));
                }
            }
            AppCommand::TrackImport { path } => {
                let sr = self.sample_rate();
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Imported")
                    .to_owned();
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let result = decode_audio(&path, sr)
                        .map(|d| (stem, d))
                        .map_err(|e| e.to_string());
                    let _ = tx.send(result);
                });
                self.import_rx = Some(rx);
                self.status = "Importing audio…".into();
            }
            AppCommand::TrackDelete { track } => {
                if let Some(removed) = self.session.delete_track(track) {
                    if let Some(engine) = self.engine.as_mut() {
                        engine.remove_track(track);
                    }
                    drop(removed);
                    self.status = "Track deleted".into();
                }
            }
            AppCommand::AddTrack => {
                let id = self.session.add_track(TrackKind::Guitar, "Guitar Track");
                self.session.select(id);
                self.status = "Track added".into();
            }
            AppCommand::SetAmp(amp) => {
                self.rig.set_amp(amp);
                self.rig_generation.bump();
                self.send_patch(RigPatch::SetAmp(amp as u8));
            }
            AppCommand::SetCab(cab) => {
                self.rig.cab = cab;
                self.rig_generation.bump();
                self.send_patch(RigPatch::SetCab(cab as u8));
            }
            AppCommand::SetAmpKnob { index, value } => {
                if self.rig.set_amp_knob(index, value) {
                    let v = self.rig.amp_knobs[index];
                    self.rig_generation.bump();
                    self.send_patch(RigPatch::SetAmpKnob {
                        index: index as u8,
                        value: v,
                    });
                }
            }
            AppCommand::SetCabMic { pos, blend, room } => {
                self.rig.mic_pos = pos;
                self.rig.mic_blend = blend;
                self.rig.mic_room = room;
                self.rig.sanitize();
                self.rig_generation.bump();
                self.send_patch(RigPatch::SetCabMic {
                    pos: self.rig.mic_pos,
                    blend: self.rig.mic_blend,
                    room: self.rig.mic_room,
                });
            }
            AppCommand::SetStageBypass { stage, bypassed } => {
                if let Some(slot) = self.rig.chain.slot_mut(stage)
                    && !matches!(stage, rb_types::StageId::Amp | rb_types::StageId::Cab)
                {
                    slot.bypassed = bypassed;
                    self.rig_generation.bump();
                    self.send_patch(RigPatch::SetStageBypass {
                        stage: stage_to_u8(stage),
                        bypassed,
                    });
                }
            }
            AppCommand::ToggleStage(stage) => {
                if let Some(bypassed) = self.rig.chain.toggle_bypass(stage) {
                    self.rig_generation.bump();
                    self.send_patch(RigPatch::SetStageBypass {
                        stage: stage_to_u8(stage),
                        bypassed,
                    });
                }
            }
            AppCommand::SetStageParam {
                pedal,
                index,
                value,
            } => {
                if self.rig.chain.set_param(pedal, index, value) {
                    let v = self
                        .rig
                        .chain
                        .slot_mut(rb_types::StageId::Pedal(pedal))
                        .map(|s| s.params[index])
                        .unwrap_or(value);
                    self.rig_generation.bump();
                    self.send_patch(RigPatch::SetStageParam {
                        pedal: pedal as u8,
                        index: index as u8,
                        value: v,
                    });
                }
            }
            AppCommand::MoveStage { stage, delta } => {
                if self.rig.move_stage(stage, delta) {
                    self.rig_generation.bump();
                    let patch = self.order_patch();
                    self.send_patch(patch);
                }
            }
            AppCommand::SetMasterWidth(v) => {
                self.rig.master_width = v;
                self.rig.sanitize();
                self.rig_generation.bump();
                self.send_patch(RigPatch::SetMasterWidth(self.rig.master_width));
            }
            AppCommand::SetMasterOutput(v) => {
                self.rig.master_output = v;
                self.rig.sanitize();
                self.rig_generation.bump();
                self.send_patch(RigPatch::SetMasterOutput(self.rig.master_output));
            }
            AppCommand::SetExternalIr(path) => self.set_external_ir(path),
            AppCommand::LoadPreset(name) => {
                let found = self
                    .presets
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case(&name) || p.name == name);
                match found {
                    Some(idx) => {
                        let preset = self.presets[idx].clone();
                        self.load_preset(preset, Some(idx));
                    }
                    None => self.status = format!("Preset not found: {name}"),
                }
            }
            AppCommand::LoadPresetIndex(idx) => {
                if let Some(preset) = self.presets.get(idx).cloned() {
                    self.load_preset(preset, Some(idx));
                }
            }
            AppCommand::SavePreset { name } => self.save_preset(name),
            AppCommand::NextPreset => self.step_preset(1),
            AppCommand::PrevPreset => self.step_preset(-1),
            AppCommand::SetInputTrim(db) => {
                let v = if db.is_finite() {
                    db.clamp(-24.0, 24.0)
                } else {
                    0.0
                };
                self.calibration.trim_db.store(v, Relaxed);
                self.cal_snapshot.trim_db = v;
                self.status = format!("Input trim {v:+.1} dB");
            }
            AppCommand::SetPickupClass(p) => {
                self.cal_pickup = p;
                self.cal_snapshot.pickup = p;
            }
            AppCommand::StartCalibration => {
                self.cal_stats.clear();
                self.calibration.reset_flags();
                self.calibration.measuring.store(true, Relaxed);
                self.cal_snapshot.measuring = true;
                self.status = "Calibration: play hard open chords…".into();
            }
            AppCommand::StopCalibration => self.finish_calibration(),
            AppCommand::AcceptCalibration => self.accept_calibration(),
            AppCommand::RefreshDevices => {
                self.devices = list_devices();
                self.status = format!(
                    "Devices refreshed: {} in / {} out",
                    self.devices.inputs.len(),
                    self.devices.outputs.len()
                );
            }
            AppCommand::SelectAudioDevices {
                input,
                channel,
                output,
            } => {
                let selection = AudioSelection {
                    input,
                    channel,
                    output,
                };
                if let Err(e) = self.connect_audio(selection) {
                    self.audio_setup_required = true;
                    self.status = format!("Audio connect failed: {e}");
                }
            }
            AppCommand::ExportWav { path } => match self.export_file(&path) {
                Ok(rep) => {
                    self.status = format!(
                        "Exported {} ({} frames, peak {:.1} dBFS)",
                        rep.path.display(),
                        rep.frames,
                        20.0 * rep.peak.max(1e-9).log10()
                    );
                }
                Err(e) => self.status = format!("Export failed: {e}"),
            },
            AppCommand::SetView(view) => self.view = view,
            AppCommand::Quit => self.quit = true,
        }
    }

    fn seek_ticks(&mut self, tick: u64) {
        let frame = ticks_to_frames(tick, self.session.bpm, self.sample_rate());
        self.local_transport.playhead_frame = frame;
        self.transport.seek(frame);
    }

    fn set_external_ir(&mut self, path: Option<String>) {
        match path {
            Some(p) => {
                let sr = self.sample_rate() as f32;
                match load_ir(&p, sr, LIVE_MAX_IR_LEN) {
                    Ok(loaded) => {
                        let cab: Box<ExternalIrCab> = Box::new(ExternalIrCab::new(sr, loaded));
                        if let Some(engine) = self.engine.as_mut() {
                            let _ = engine.set_external_ir(Some(cab));
                        }
                        self.rig.cab = CabId::ExternalIr;
                        self.rig.external_ir = Some(p.clone());
                        self.rig_generation.bump();
                        self.send_patch(RigPatch::SetCab(CabId::ExternalIr as u8));
                        self.status = format!("Loaded IR {p}");
                    }
                    Err(e) => self.status = format!("IR load failed: {e}"),
                }
            }
            None => {
                if let Some(engine) = self.engine.as_mut() {
                    let _ = engine.set_external_ir(None);
                }
                self.rig.external_ir = None;
                if self.rig.cab == CabId::ExternalIr {
                    self.rig.cab = CabId::Marshall;
                    self.send_patch(RigPatch::SetCab(CabId::Marshall as u8));
                }
                self.status = "External IR cleared".into();
            }
        }
    }

    fn save_preset(&mut self, name: String) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            self.status = "Preset name cannot be empty".into();
            return;
        }
        let preset = Preset {
            name: name.clone(),
            description: Some("User preset".into()),
            tags: Vec::new(),
            year: None,
            rig: self.rig.clone(),
        };
        match save_user_preset(&preset) {
            Ok(path) => {
                self.presets.retain(|p| p.name != name);
                self.presets.push(preset);
                self.preset_index = self.presets.len().checked_sub(1);
                self.preset_name = name;
                self.status = format!("Saved preset to {}", path.display());
            }
            Err(e) => self.status = format!("Saving preset failed: {e}"),
        }
    }

    // ── Snapshot for rendering ────────────────────────────────────────────
    pub fn tick(&mut self) {
        self.poll_capture();
        self.poll_imports();
        self.drain_cal();
        if let Some(engine) = self.engine.as_mut() {
            engine.drain_disposals();
        }
    }

    pub fn snapshot(&mut self) -> EngineSnapshot {
        self.tick();
        let sr = self.sample_rate();
        let bpm = self.session.bpm;
        let playhead_frame = if let Some(engine) = &self.engine {
            engine.transport.playhead()
        } else {
            self.local_transport.playhead_frame
        };
        let playhead_tick = frames_to_ticks(playhead_frame, bpm, sr);
        let levels = LevelsSnapshot {
            input: self.levels.input.load(Relaxed),
            output: self.levels.output.load(Relaxed),
            limiter_gr_db: self.levels.gr_db.load(Relaxed),
            limiting: self.levels.limiting.load(Relaxed),
        };
        let freq = self.tuner.freq.load(Relaxed);
        let tuner = if freq > 0.0 {
            let nr = note_of(freq);
            TunerSnapshot {
                active: self.tuner.active.load(Relaxed),
                note: format!("{}{}", nr.name, nr.octave),
                cents: nr.cents,
                frequency: freq,
                spectrum: self
                    .tuner
                    .spectrum
                    .iter()
                    .map(|b| b.load(Relaxed))
                    .collect(),
            }
        } else {
            TunerSnapshot {
                active: self.tuner.active.load(Relaxed),
                note: "--".into(),
                cents: 0.0,
                frequency: 0.0,
                spectrum: self
                    .tuner
                    .spectrum
                    .iter()
                    .map(|b| b.load(Relaxed))
                    .collect(),
            }
        };
        let devices = &self.devices;
        let input_device = self
            .engine
            .as_ref()
            .map(|e| e.input_name().to_owned())
            .unwrap_or_else(|| {
                devices
                    .inputs
                    .first()
                    .map(|i| i.name.clone())
                    .unwrap_or_else(|| "No input".into())
            });
        let output_device = self
            .engine
            .as_ref()
            .map(|e| e.output_name().to_owned())
            .unwrap_or_else(|| {
                devices
                    .outputs
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "No output".into())
            });
        let mut tracks = self.session.snapshots();
        for t in &mut tracks {
            t.playing = self.local_transport.playing;
        }
        EngineSnapshot {
            playing: self.local_transport.playing,
            recording: self.recording && self.capture_state.active.load(Acquire),
            loop_enabled: self.session.loop_enabled,
            playhead_tick,
            loop_start_tick: self.session.loop_start_tick,
            loop_end_tick: self.session.loop_end_tick,
            bpm,
            metronome: self.local_transport.metronome,
            sample_rate: sr,
            levels,
            tracks,
            selected_track: self.session.selected(),
            rig: self.rig.clone(),
            rig_generation: self.rig_generation,
            preset_name: self.preset_name.clone(),
            preset_names: self.presets.iter().map(|p| p.name.clone()).collect(),
            tuner,
            calibration: self.cal_snapshot,
            input_device,
            output_device,
            status_message: self.status.clone(),
        }
    }

    /// Calibration progress helper for the overlay: `(stats_count, needed)`.
    pub fn calibration_progress(&self) -> (usize, usize) {
        let needed = ((CAL_WINDOW_MS / 10.0) as usize).max(200);
        (self.cal_stats.len(), needed)
    }
}

impl Default for StudioController {
    fn default() -> Self {
        Self::headless(48_000)
    }
}

/// Context helper used by callers that need a clear error message.
pub fn require_engine(engine: Option<&AudioEngine>) -> Result<&AudioEngine> {
    engine.context("audio engine is not attached")
}
