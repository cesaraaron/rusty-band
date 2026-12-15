//! UI → controller commands (unidirectional state).

use crate::ids::{AmpId, CabId, PedalId, StageId, TrackId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Which pickup class the input calibration wizard is measuring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickupClass {
    SingleCoil,
    P90,
    Humbucker,
}

impl PickupClass {
    pub const ALL: [Self; 3] = [Self::SingleCoil, Self::P90, Self::Humbucker];

    pub fn name(self) -> &'static str {
        match self {
            Self::SingleCoil => "Single Coil",
            Self::P90 => "P90",
            Self::Humbucker => "Humbucker",
        }
    }

    /// Engine-reference target peak (dBFS) for a defined performance.
    pub fn target_peak_dbfs(self) -> f32 {
        match self {
            Self::SingleCoil => -24.6,
            Self::P90 => -22.0,
            Self::Humbucker => -19.7,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::SingleCoil => Self::P90,
            Self::P90 => Self::Humbucker,
            Self::Humbucker => Self::SingleCoil,
        }
    }
}

/// Main views of the TUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewId {
    Studio,
    RigFocus,
    Mixer,
}

/// The single command channel into `rb-daw::StudioController`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppCommand {
    // ── Transport ──────────────────────────────────────────────────────────
    Play,
    Pause,
    TogglePlay,
    Stop,
    SeekTicks(u64),
    ToggleLoop,
    SetLoop {
        start_tick: u64,
        end_tick: u64,
    },
    SetBpm(u32),
    ToggleMetronome,
    ToggleRecord,
    ArmTrack(TrackId),

    // ── Tracks ─────────────────────────────────────────────────────────────
    SelectTrack(TrackId),
    TrackMute {
        track: TrackId,
        muted: bool,
    },
    TrackSolo {
        track: TrackId,
        solo: bool,
    },
    TrackRecordArm {
        track: TrackId,
        armed: bool,
    },
    TrackGain {
        track: TrackId,
        gain: f32,
    },
    TrackPan {
        track: TrackId,
        pan: f32,
    },
    TrackImport {
        path: PathBuf,
    },
    TrackDelete {
        track: TrackId,
    },
    AddTrack,

    // ── Rig ────────────────────────────────────────────────────────────────
    SetAmp(AmpId),
    SetCab(CabId),
    SetAmpKnob {
        index: usize,
        value: f32,
    },
    SetCabMic {
        pos: f32,
        blend: f32,
        room: f32,
    },
    SetStageBypass {
        stage: StageId,
        bypassed: bool,
    },
    ToggleStage(StageId),
    SetStageParam {
        pedal: PedalId,
        index: usize,
        value: f32,
    },
    MoveStage {
        stage: StageId,
        delta: i32,
    },
    SetMasterWidth(f32),
    SetMasterOutput(f32),
    SetExternalIr(Option<String>),

    // ── Presets ────────────────────────────────────────────────────────────
    LoadPreset(String),
    LoadPresetIndex(usize),
    SavePreset {
        name: String,
    },
    NextPreset,
    PrevPreset,

    // ── Calibration / devices ──────────────────────────────────────────────
    SetInputTrim(f32),
    SetPickupClass(PickupClass),
    StartCalibration,
    StopCalibration,
    AcceptCalibration,
    RefreshDevices,
    /// Connect/reconnect the audio engine to explicit devices and channel.
    /// The controller restarts the engine safely and persists the selection.
    SelectAudioDevices {
        input: String,
        channel: usize,
        output: String,
    },

    // ── Export ─────────────────────────────────────────────────────────────
    ExportWav {
        path: PathBuf,
    },

    // ── UI/meta ────────────────────────────────────────────────────────────
    SetView(ViewId),
    Quit,
}

impl AppCommand {
    /// Convenience constructors used by the TUI dispatcher.
    pub fn mute(track: TrackId, muted: bool) -> Self {
        Self::TrackMute { track, muted }
    }

    pub fn solo(track: TrackId, solo: bool) -> Self {
        Self::TrackSolo { track, solo }
    }

    pub fn gain(track: TrackId, gain: f32) -> Self {
        Self::TrackGain { track, gain }
    }

    pub fn pan(track: TrackId, pan: f32) -> Self {
        Self::TrackPan { track, pan }
    }

    pub fn record_arm(track: TrackId, armed: bool) -> Self {
        Self::TrackRecordArm { track, armed }
    }
}
