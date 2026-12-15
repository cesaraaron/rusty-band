//! `rb-dsp` — realtime, zero-allocation guitar DSP engine.
//!
//! Modules:
//! - [`core`]: reusable DSP primitives
//! - [`amp`]: 7 golden-era amp models + [`amp::AmpBank`]
//! - [`cab`]: 6 cabinets, IR builder and external IR loader
//! - [`pedal`]: 12 classic stompboxes + shared pedal traits
//! - [`chain`]: dynamic ordered signal chain (see `chain.rs`)

/// Maximum block size the engine processes in one callback chunk.
pub const MAX_BLOCK: usize = 4096;

/// Short declick crossfade for bypass/stage transitions.
pub(crate) const BYPASS_DECLICK_SECS: f32 = 0.006;

pub mod amp;
pub mod cab;
pub mod chain;
pub mod core;
pub mod pedal;

pub use rb_types;
