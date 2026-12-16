//! `rb-tui` — ratatui terminal interface for rusty-band (halfblocks / Kitty
//! direct graphics, no Unicode placeholder glyphs, full mouse interaction).

pub mod app;
pub mod graphics;
pub mod hit;
mod keys;
mod keys_overlay;
mod mouse;
mod mouse_overlay;
pub mod overlays;
pub mod theme;
pub mod views;
pub mod widgets;

pub use app::{App, Overlay};
pub use graphics::{GraphicsMode, HardwareGraphics};
pub use hit::{HitMap, HitTarget};
pub use theme::{Theme, ThemeKind};
pub use views::mixer::MixerField;
pub use widgets::hardware::HardwareFocus;

pub use rb_types;
