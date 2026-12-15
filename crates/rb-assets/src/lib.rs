//! `rb-assets` — SVG hardware templates for amps, cabs and pedals plus a
//! resvg-based rasterizer with a bounded LRU cache.
//!
//! The crate is UI-agnostic: it returns SVG strings ([`svg`]) and RGBA8
//! [`image::DynamicImage`] values wrapped in [`std::sync::Arc`] ([`renderer`]).
//!
//! ```
//! use rb_assets::{Renderer, rb_types::AmpId};
//! let mut renderer = Renderer::new();
//! let img = renderer.render_amp(AmpId::Plexi, &AmpId::Plexi.default_knobs(), Some(0), 240, 100);
//! assert_eq!((img.width(), img.height()), (240, 100));
//! ```
pub use rb_types;

pub mod renderer;
pub mod svg;

mod cache;

pub use renderer::{DEFAULT_CACHE_CAPACITY, HardwareId, MAX_RENDER_DIM, Renderer};
pub use svg::{amp_svg, cab_svg, pedal_svg};
