//! `rb-tui` — ratatui + ratatui-image terminal interface for rusty-band.

pub mod app;
pub mod overlays;
pub mod theme;
pub mod views;
pub mod widgets;

pub use app::{App, Overlay};
pub use theme::{Theme, ThemeKind};
pub use views::mixer::MixerField;
pub use widgets::hardware::HardwareFocus;

pub use rb_types;
