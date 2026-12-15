//! SVG → RGBA rasterizer and bounded render cache.
//!
//! [`Renderer`] turns the deterministic SVG templates from [`crate::svg`] into
//! `image::DynamicImage` values (RGBA8) via `resvg` + `tiny-skia`, caching the
//! results as `Arc<DynamicImage>` so unchanged hardware state never re-renders.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use image::{DynamicImage, RgbaImage};
use rb_types::{AmpId, CabId, PedalId};
use resvg::usvg;
use tiny_skia::Pixmap;

use crate::cache::LruCache;
use crate::svg::{amp_svg, cab_svg, canon01, pedal_svg};

/// Default number of cached renders kept by [`Renderer::new`].
pub const DEFAULT_CACHE_CAPACITY: usize = 128;
/// Largest pixel dimension a render request can produce (requests are clamped).
pub const MAX_RENDER_DIM: u32 = 2048;

/// Font files probed (first existing ones loaded) so SVG `<text>` labels render
/// without enumerating every system font.
const FONT_CANDIDATES: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/Library/Fonts/Arial Bold.ttf",
    "/Library/Fonts/Arial.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "C:\\Windows\\Fonts\\arialbd.ttf",
    "C:\\Windows\\Fonts\\arial.ttf",
];

/// Identifies which piece of hardware an SVG/render belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HardwareId {
    Amp(AmpId),
    Cab(CabId),
    Pedal(PedalId),
}

/// Cache key: hardware identity, clamped pixel size and quantized-state hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    hardware: HardwareId,
    w: u32,
    h: u32,
    state_hash: u64,
}

/// Rasterizes hardware SVGs to RGBA8 images and memoizes them in an LRU cache.
pub struct Renderer {
    cache: LruCache<CacheKey, Arc<DynamicImage>>,
    options: usvg::Options<'static>,
}

impl Renderer {
    /// Create a renderer with the default cache capacity (128 entries).
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_CACHE_CAPACITY)
    }

    /// Create a renderer with a custom cache capacity (minimum 1).
    pub fn with_capacity(capacity: usize) -> Self {
        let mut options = usvg::Options {
            font_family: "Arial".to_string(),
            ..usvg::Options::default()
        };
        let db = options.fontdb_mut();
        for path in FONT_CANDIDATES {
            let p = std::path::Path::new(path);
            if p.exists() {
                let _ = db.load_font_file(p);
            }
        }
        Self {
            cache: LruCache::new(capacity),
            options,
        }
    }

    /// Number of cached images.
    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    /// Maximum number of cached images.
    pub fn cache_capacity(&self) -> usize {
        self.cache.capacity()
    }

    /// Drop every cached render.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Rasterize an amp head with the jewel lamp powered on.
    ///
    /// Equivalent to [`Renderer::render_amp_powered`] with `powered = true`.
    pub fn render_amp(
        &mut self,
        id: AmpId,
        knobs: &[f32],
        selected: Option<usize>,
        px_w: u32,
        px_h: u32,
    ) -> Arc<DynamicImage> {
        self.render_amp_powered(id, knobs, selected, true, px_w, px_h)
    }

    /// Rasterize an amp head with explicit jewel-lamp / power state.
    ///
    /// `knobs` are normalized in `id.controls()` order. Dimensions are clamped
    /// to `1..=MAX_RENDER_DIM`.
    pub fn render_amp_powered(
        &mut self,
        id: AmpId,
        knobs: &[f32],
        selected: Option<usize>,
        powered: bool,
        px_w: u32,
        px_h: u32,
    ) -> Arc<DynamicImage> {
        let (w, h) = clamp_dims(px_w, px_h);
        let selected = selected.filter(|&i| i < id.knob_count());
        let state = hash_amp(id, knobs, selected, powered);
        let key = CacheKey {
            hardware: HardwareId::Amp(id),
            w,
            h,
            state_hash: state,
        };
        self.render_cached(key, || amp_svg(id, knobs, selected, powered))
    }

    /// Rasterize a cabinet (or external IR) with the SM57 marker at `mic_pos`.
    pub fn render_cab(
        &mut self,
        id: CabId,
        mic_pos: f32,
        px_w: u32,
        px_h: u32,
    ) -> Arc<DynamicImage> {
        let (w, h) = clamp_dims(px_w, px_h);
        let mp = canon01(mic_pos);
        let mut hasher = DefaultHasher::new();
        HardwareId::Cab(id).hash(&mut hasher);
        mp.to_bits().hash(&mut hasher);
        let key = CacheKey {
            hardware: HardwareId::Cab(id),
            w,
            h,
            state_hash: hasher.finish(),
        };
        self.render_cached(key, || cab_svg(id, mp))
    }

    /// Rasterize a stompbox; `params` are normalized in `id.params()` order.
    pub fn render_pedal(
        &mut self,
        id: PedalId,
        active: bool,
        params: &[f32],
        px_w: u32,
        px_h: u32,
    ) -> Arc<DynamicImage> {
        let (w, h) = clamp_dims(px_w, px_h);
        let state = hash_pedal(id, active, params);
        let key = CacheKey {
            hardware: HardwareId::Pedal(id),
            w,
            h,
            state_hash: state,
        };
        self.render_cached(key, || pedal_svg(id, active, params))
    }

    fn render_cached(
        &mut self,
        key: CacheKey,
        make_svg: impl FnOnce() -> String,
    ) -> Arc<DynamicImage> {
        if let Some(hit) = self.cache.get(&key) {
            return hit;
        }
        let img = rasterize_svg(&make_svg(), key.w, key.h, &self.options);
        self.cache.insert(key, Arc::clone(&img));
        img
    }
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

fn clamp_dims(px_w: u32, px_h: u32) -> (u32, u32) {
    (px_w.clamp(1, MAX_RENDER_DIM), px_h.clamp(1, MAX_RENDER_DIM))
}

fn hash_amp(id: AmpId, knobs: &[f32], selected: Option<usize>, powered: bool) -> u64 {
    let mut hasher = DefaultHasher::new();
    HardwareId::Amp(id).hash(&mut hasher);
    for (i, spec) in id.controls().iter().enumerate() {
        let v = canon01(knobs.get(i).copied().unwrap_or(spec.default));
        v.to_bits().hash(&mut hasher);
    }
    selected.hash(&mut hasher);
    powered.hash(&mut hasher);
    hasher.finish()
}

fn hash_pedal(id: PedalId, active: bool, params: &[f32]) -> u64 {
    let mut hasher = DefaultHasher::new();
    HardwareId::Pedal(id).hash(&mut hasher);
    active.hash(&mut hasher);
    for (i, spec) in id.params().iter().enumerate() {
        let v = canon01(params.get(i).copied().unwrap_or(spec.default));
        v.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

/// Rasterize an SVG string into an opaque-sized RGBA8 image, returning a
/// transparent fallback image (never panicking) when parsing or rendering fails.
fn rasterize_svg(
    svg: &str,
    px_w: u32,
    px_h: u32,
    options: &usvg::Options<'_>,
) -> Arc<DynamicImage> {
    let fallback = || Arc::new(DynamicImage::ImageRgba8(RgbaImage::new(px_w, px_h)));

    let Ok(tree) = usvg::Tree::from_str(svg, options) else {
        return fallback();
    };
    let Some(mut pixmap) = Pixmap::new(px_w, px_h) else {
        return fallback();
    };
    // `resvg::render` draws in the tree's own coordinate space, so scale the
    // SVG viewBox onto the requested pixel rectangle.
    let size = tree.size();
    let scale_x = px_w as f32 / size.width();
    let scale_y = px_h as f32 / size.height();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale_x, scale_y),
        &mut pixmap.as_mut(),
    );
    // Templates paint an opaque background, so premultiplied tiny-skia pixels
    // equal straight RGBA.
    match RgbaImage::from_raw(px_w, px_h, pixmap.take()) {
        Some(buf) => Arc::new(DynamicImage::ImageRgba8(buf)),
        None => fallback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rb_types::{MAX_AMP_KNOBS, MAX_PEDAL_PARAMS};

    fn all_cabs() -> Vec<CabId> {
        let mut v = CabId::ALL.to_vec();
        v.push(CabId::ExternalIr);
        v
    }

    fn opaque_ratio(img: &DynamicImage) -> f32 {
        let rgba = img.as_rgba8().expect("RGBA8 image");
        let total = rgba.pixels().len();
        let opaque = rgba.pixels().filter(|p| p.0[3] == 255).count();
        opaque as f32 / total as f32
    }

    #[test]
    fn renders_amp_opaque_and_non_uniform() {
        let mut r = Renderer::new();
        let img = r.render_amp(
            AmpId::Plexi,
            &AmpId::Plexi.default_knobs(),
            Some(0),
            240,
            100,
        );
        assert_eq!(img.width(), 240);
        assert_eq!(img.height(), 100);
        let rgba = img.as_rgba8().unwrap();
        assert!(opaque_ratio(&img) > 0.99);
        let first = rgba.get_pixel(0, 0);
        assert!(rgba.pixels().any(|p| p != first), "image is a flat fill");
        assert_eq!(r.cache_len(), 1);
    }

    #[test]
    fn renders_every_cab_and_pedal_non_empty() {
        let mut r = Renderer::new();
        for id in all_cabs() {
            let img = r.render_cab(id, 0.4, 200, 140);
            assert_eq!((img.width(), img.height()), (200, 140));
            assert!(opaque_ratio(&img) > 0.99, "{id:?} has transparent pixels");
            let rgba = img.as_rgba8().unwrap();
            let first = rgba.get_pixel(0, 0);
            assert!(rgba.pixels().any(|p| p != first), "{id:?} is flat");
        }
        for id in PedalId::ALL {
            let img = r.render_pedal(id, true, &id.default_params(), 120, 140);
            assert_eq!((img.width(), img.height()), (120, 140));
            assert!(opaque_ratio(&img) > 0.99, "{id:?} has transparent pixels");
            let rgba = img.as_rgba8().unwrap();
            let first = rgba.get_pixel(0, 0);
            assert!(rgba.pixels().any(|p| p != first), "{id:?} is flat");
        }
    }

    #[test]
    fn cache_returns_same_arc_for_identical_state_and_new_arc_on_change() {
        let mut r = Renderer::new();
        let knobs = AmpId::Jcm800.default_knobs();
        let a = r.render_amp(AmpId::Jcm800, &knobs, Some(2), 240, 100);
        let b = r.render_amp(AmpId::Jcm800, &knobs, Some(2), 240, 100);
        assert!(Arc::ptr_eq(&a, &b), "identical state should hit the cache");
        assert_eq!(r.cache_len(), 1);

        let mut changed = knobs;
        changed[2] = 0.12;
        let c = r.render_amp(AmpId::Jcm800, &changed, Some(2), 240, 100);
        assert!(!Arc::ptr_eq(&a, &c));
        assert_eq!(r.cache_len(), 2);

        // Selected knob and size are part of the key too.
        let d = r.render_amp(AmpId::Jcm800, &knobs, Some(3), 240, 100);
        assert!(!Arc::ptr_eq(&a, &d));
        let e = r.render_amp(AmpId::Jcm800, &knobs, Some(2), 200, 100);
        assert!(!Arc::ptr_eq(&a, &e));

        // Canonicalized values hit the same entry (-0.0 == 0.0, NaN == 0.0).
        let z1 = [0.0f32; MAX_AMP_KNOBS];
        let mut z2 = [0.0f32; MAX_AMP_KNOBS];
        z2[0] = -0.0;
        z2[1] = f32::NAN;
        let p1 = r.render_amp(AmpId::Supro, &z1, None, 240, 100);
        let p2 = r.render_amp(AmpId::Supro, &z2, None, 240, 100);
        assert!(Arc::ptr_eq(&p1, &p2));

        // Cab and pedal keys also distinguish state; out-of-range values clamp.
        let c1 = r.render_cab(CabId::Vox, -0.3, 200, 140);
        let c2 = r.render_cab(CabId::Vox, 0.0, 200, 140);
        assert!(Arc::ptr_eq(&c1, &c2));
        let c3 = r.render_cab(CabId::Vox, 0.8, 200, 140);
        assert!(!Arc::ptr_eq(&c1, &c3));
        let c4 = r.render_cab(CabId::Fender, 0.0, 200, 140);
        assert!(!Arc::ptr_eq(&c1, &c4));

        let mut pp = [0.0f32; MAX_PEDAL_PARAMS];
        pp[0] = 0.5;
        let d1 = r.render_pedal(PedalId::Delay, true, &pp, 120, 140);
        let d2 = r.render_pedal(PedalId::Delay, true, &pp, 120, 140);
        assert!(Arc::ptr_eq(&d1, &d2));
        let d3 = r.render_pedal(PedalId::Delay, false, &pp, 120, 140);
        assert!(!Arc::ptr_eq(&d1, &d3));
        pp[0] = 0.6;
        let d4 = r.render_pedal(PedalId::Delay, true, &pp, 120, 140);
        assert!(!Arc::ptr_eq(&d1, &d4));
    }

    #[test]
    fn cache_is_bounded_and_evicts_lru() {
        let mut r = Renderer::with_capacity(3);
        assert_eq!(r.cache_capacity(), 3);
        let mut kept = Vec::new();
        for i in 0..10u32 {
            let knobs = [i as f32 / 10.0; MAX_AMP_KNOBS];
            let img = r.render_amp(AmpId::Tweed, &knobs, None, 64, 32);
            if i == 0 {
                kept.push(img);
            }
            assert!(r.cache_len() <= 3);
        }
        assert_eq!(r.cache_len(), 3);
        // First entry was evicted; re-requesting it misses and re-caches.
        let again = r.render_amp(AmpId::Tweed, &[0.0; MAX_AMP_KNOBS], None, 64, 32);
        assert!(!Arc::ptr_eq(&kept[0], &again));
        assert_eq!(r.cache_len(), 3);

        r.clear_cache();
        assert_eq!(r.cache_len(), 0);
    }

    #[test]
    fn extreme_sizes_are_clamped_and_do_not_panic() {
        let mut r = Renderer::with_capacity(2);
        let zero = r.render_cab(CabId::Supro, 0.5, 0, 0);
        assert_eq!((zero.width(), zero.height()), (1, 1));
        let one = r.render_pedal(PedalId::Fuzz, true, &[], 1, 1);
        assert_eq!((one.width(), one.height()), (1, 1));

        let huge = r.render_cab(CabId::ExternalIr, 0.5, u32::MAX, 10_000);
        assert_eq!(
            (huge.width(), huge.height()),
            (MAX_RENDER_DIM, MAX_RENDER_DIM)
        );
        // Default renderer also handles a single huge dimension.
        let mut d = Renderer::new();
        let wide = d.render_amp(AmpId::Vox, &[], None, 100_000, 1);
        assert_eq!((wide.width(), wide.height()), (MAX_RENDER_DIM, 1));
        assert!(opaque_ratio(&wide) > 0.99);
    }

    #[test]
    fn invalid_svg_returns_transparent_fallback() {
        let opts = usvg::Options::default();
        let img = rasterize_svg("<svg><not-closed", 32, 16, &opts);
        assert_eq!((img.width(), img.height()), (32, 16));
        let rgba = img.as_rgba8().unwrap();
        assert!(rgba.pixels().all(|p| p.0[3] == 0));
        assert_eq!(opaque_ratio(&img), 0.0);
    }

    #[test]
    fn hardware_id_is_hashable_identity() {
        use std::collections::HashSet;
        let mut set = HashSet::new();
        for id in AmpId::ALL {
            set.insert(HardwareId::Amp(id));
        }
        for id in all_cabs() {
            set.insert(HardwareId::Cab(id));
        }
        for id in PedalId::ALL {
            set.insert(HardwareId::Pedal(id));
        }
        assert_eq!(set.len(), 7 + 7 + 12);
        assert_ne!(HardwareId::Amp(AmpId::Vox), HardwareId::Cab(CabId::Vox));
    }
}
