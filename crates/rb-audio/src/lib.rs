//! `rb-audio` — realtime audio I/O (cpal), lock-free players, dry-DI capture,
//! calibration and the realtime callback state.

pub mod calibration;
pub mod callback;
pub mod capture;
pub mod devices;
pub mod engine;
pub mod player;

pub use calibration::{InputCalibration, WindowStat};
pub use callback::{RigPatch, SharedLevels, SharedTransport};
pub use capture::{
    CaptureCommand, CaptureResult, CaptureState, LivePeaks, capture_ring, spawn_capture_worker,
};
pub use devices::{
    AudioSelection, DeviceInfo, InputInfo, list_devices, load_selection, save_selection,
};
pub use engine::{AudioEngine, EngineConfig, rig_patches};
pub use player::{Frame, InstallError, MAX_TRACKS, PlayerTrack, PlayerVoice, TrackSlot, Transport};

pub use rb_types;
