//! Terminal graphics engine for `rb-assets` RGBA hardware renders.
//!
//! Three explicit modes, selected by `--graphics=auto|kitty-direct|halfblocks|ascii`:
//!
//! 1. **`kitty-direct`** — emits PNG payloads with Kitty direct placement
//!    (`a=T,f=100,t=d`) after the Ratatui draw. It never uses Unicode
//!    placeholders (`U=1` / `U+10EEEE`), so terminals such as Rex never paint
//!    missing-glyph garbage. Previous placements are cleared with `a=d,d=a`
//!    whenever the set of images changes (view switch, modal, resize, state).
//! 2. **`halfblocks`** — converts the RGBA image directly to Ratatui cells with
//!    `▀` and RGB truecolor (`fg` top pixel, `bg` bottom pixel, 2× vertical
//!    resolution). Zero broken glyphs, works under modals and in any truecolor
//!    terminal; this is the safe default for `auto`.
//! 3. **`ascii`** — no image backend; views draw the clean Unicode hardware.

use crate::theme::Theme;
use image::{DynamicImage, ImageFormat};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use rb_assets::{HardwareId, Renderer};
use rb_types::{AmpId, CabId, MAX_AMP_KNOBS, MAX_PEDAL_PARAMS, PedalId, RigConfig};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::{self, Cursor, Write};
use std::sync::Arc;

/// Requested terminal graphics backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphicsMode {
    /// Safe default: truecolor halfblocks unless explicitly overridden.
    #[default]
    Auto,
    /// Kitty direct PNG placement (no Unicode placeholders).
    KittyDirect,
    /// Ratatui `▀` truecolor cells rendered straight from the RGBA image.
    Halfblocks,
    /// No hardware images; clean Unicode/ASCII fallback.
    Ascii,
}

impl GraphicsMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "kitty" | "kitty-direct" | "kitty_direct" => Some(Self::KittyDirect),
            "halfblocks" | "half" => Some(Self::Halfblocks),
            "ascii" | "none" => Some(Self::Ascii),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::KittyDirect => "kitty-direct",
            Self::Halfblocks => "halfblocks",
            Self::Ascii => "ascii",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveMode {
    KittyDirect,
    Halfblocks,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GraphKey {
    id: HardwareId,
    w: u16,
    h: u16,
    state: u64,
}

#[derive(Clone, Copy)]
struct Placement {
    rect: Rect,
    key: GraphKey,
    id: u32,
    sig: u64,
}

/// Active hardware graphics backend with its own raster cache.
pub struct HardwareGraphics {
    active: ActiveMode,
    renderer: Renderer,
    cache: HashMap<GraphKey, Arc<DynamicImage>>,
    pending: Vec<Placement>,
    last_sig: Vec<u64>,
}

impl HardwareGraphics {
    /// Build the backend for `mode`. Returns `None` for [`GraphicsMode::Ascii`].
    /// `Auto` deliberately selects the infallible halfblocks renderer.
    pub fn from_mode(mode: GraphicsMode) -> Option<Self> {
        let active = match mode {
            GraphicsMode::Ascii => return None,
            GraphicsMode::Auto | GraphicsMode::Halfblocks => ActiveMode::Halfblocks,
            GraphicsMode::KittyDirect => ActiveMode::KittyDirect,
        };
        Some(Self {
            active,
            renderer: Renderer::new(),
            cache: HashMap::new(),
            pending: Vec::new(),
            last_sig: Vec::new(),
        })
    }

    pub fn protocol_name(&self) -> &'static str {
        match self.active {
            ActiveMode::KittyDirect => "KITTY-DIRECT",
            ActiveMode::Halfblocks => "HALFBLOCKS",
        }
    }

    /// Halfblocks draw into normal cells, so they can safely sit under modals.
    /// Kitty direct images are suppressed while a modal is open.
    pub fn draws_under_overlays(&self) -> bool {
        matches!(self.active, ActiveMode::Halfblocks)
    }

    pub fn is_kitty_direct(&self) -> bool {
        matches!(self.active, ActiveMode::KittyDirect)
    }

    /// Start a new frame; Kitty placements accumulated in the previous frame
    /// are discarded until the views register their current images.
    pub fn begin_frame(&mut self) {
        self.pending.clear();
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Emit queued Kitty direct placements (and clear stale ones) after the
    /// Ratatui frame has been flushed to the terminal. No-op for halfblocks.
    pub fn flush_post_draw(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.active != ActiveMode::KittyDirect {
            return Ok(());
        }
        let sig: Vec<u64> = self.pending.iter().map(|p| p.sig).collect();
        if sig == self.last_sig {
            return Ok(());
        }
        if !self.last_sig.is_empty() {
            out.write_all(b"\x1b_Ga=d,d=a,q=2\x1b\\")?;
        }
        if self.pending.is_empty() {
            self.last_sig.clear();
            out.flush()?;
            return Ok(());
        }
        let placements: Vec<Placement> = self.pending.clone();
        for p in placements {
            let Some(img) = self.cache.get(&p.key) else {
                continue;
            };
            let mut png = Vec::new();
            if img
                .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
                .is_err()
            {
                continue;
            }
            let b64 = base64_encode(&png);
            write!(
                out,
                "\x1b[{};{}H\x1b_Ga=T,f=100,t=d,i={},c={},r={},q=2;{}\x1b\\",
                p.rect.y.saturating_add(1),
                p.rect.x.saturating_add(1),
                p.id,
                p.rect.width.max(1),
                p.rect.height.max(1),
                b64
            )?;
        }
        self.last_sig = sig;
        out.flush()
    }

    /// Remove any Kitty placements owned by this instance (used on exit).
    pub fn emit_clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.active == ActiveMode::KittyDirect && !self.last_sig.is_empty() {
            out.write_all(b"\x1b_Ga=d,d=a,q=2\x1b\\")?;
            out.flush()?;
            self.last_sig.clear();
        }
        Ok(())
    }

    fn pixel_dims(&self, rect: Rect) -> (u32, u32) {
        match self.active {
            ActiveMode::Halfblocks => (rect.width.max(1) as u32, rect.height.max(1) as u32 * 2),
            ActiveMode::KittyDirect => {
                (rect.width.max(1) as u32 * 8, rect.height.max(1) as u32 * 16)
            }
        }
    }

    fn get_or_render(
        &mut self,
        key: GraphKey,
        render: impl FnOnce(&mut Renderer) -> Arc<DynamicImage>,
    ) -> bool {
        if self.cache.contains_key(&key) {
            return true;
        }
        if self.cache.len() >= 512 {
            self.cache.clear();
        }
        let img = render(&mut self.renderer);
        self.cache.insert(key, img);
        true
    }

    fn present(&mut self, frame: &mut Frame, rect: Rect, key: GraphKey, theme: &Theme) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        if self.active == ActiveMode::KittyDirect {
            // Clear the cells behind the image; the image itself is emitted
            // post-draw by kitty transmitted directly at this cell rect.
            let bg = Style::default().bg(theme.bg);
            for y in rect.top()..rect.bottom() {
                for x in rect.left()..rect.right() {
                    if let Some(c) = frame.buffer_mut().cell_mut((x, y)) {
                        c.set_symbol(" ").set_style(bg);
                    }
                }
            }
            let (id, sig) = placement_id(rect, key);
            self.pending.push(Placement { rect, key, id, sig });
            return;
        }
        // Halfblocks: fg = top pixel, bg = bottom pixel, symbol = upper half block.
        let Some(img) = self.cache.get(&key) else {
            return;
        };
        let Some(rgba) = img.as_rgba8() else {
            return;
        };
        let (bg_r, bg_g, bg_b) = rgb_of(theme.bg).unwrap_or((11, 12, 15));
        let iw = rgba.width();
        let ih = rgba.height();
        for cy in 0..rect.height {
            let py_top = (cy as u32 * 2).min(ih.saturating_sub(1));
            let py_bot = (cy as u32 * 2 + 1).min(ih.saturating_sub(1));
            for cx in 0..rect.width {
                let px = (cx as u32).min(iw.saturating_sub(1));
                let top = composite(rgba.get_pixel(px, py_top).0, (bg_r, bg_g, bg_b));
                let bot = composite(rgba.get_pixel(px, py_bot).0, (bg_r, bg_g, bg_b));
                if let Some(c) = frame.buffer_mut().cell_mut((rect.x + cx, rect.y + cy)) {
                    c.set_symbol("▀").set_style(
                        Style::default()
                            .fg(Color::Rgb(top.0, top.1, top.2))
                            .bg(Color::Rgb(bot.0, bot.1, bot.2)),
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_amp(
        &mut self,
        frame: &mut Frame,
        rect: Rect,
        amp: AmpId,
        knobs: &[f32; MAX_AMP_KNOBS],
        selected: usize,
        powered: bool,
        focused: bool,
        theme: &Theme,
    ) {
        if rect.width < 2 || rect.height < 2 {
            return;
        }
        let state = quantized_state(
            amp as u8,
            knobs,
            17,
            selected as u64,
            powered as u64,
            focused as u64,
        );
        let key = GraphKey {
            id: HardwareId::Amp(amp),
            w: rect.width,
            h: rect.height,
            state,
        };
        let (px_w, px_h) = self.pixel_dims(rect);
        let sel = selected.min(amp.knob_count().saturating_sub(1));
        self.get_or_render(key, |r| {
            r.render_amp_powered(amp, knobs, Some(sel), powered, px_w, px_h)
        });
        self.present(frame, rect, key, theme);
    }

    pub fn draw_cab(
        &mut self,
        frame: &mut Frame,
        rect: Rect,
        cab: CabId,
        rig: &RigConfig,
        theme: &Theme,
    ) {
        if rect.width < 2 || rect.height < 2 {
            return;
        }
        let state = quantized_state(
            cab as u8,
            &[rig.mic_pos, rig.mic_blend, rig.mic_room],
            7,
            0,
            0,
            0,
        );
        let key = GraphKey {
            id: HardwareId::Cab(cab),
            w: rect.width,
            h: rect.height,
            state,
        };
        let (px_w, px_h) = self.pixel_dims(rect);
        let mic = rig.mic_pos;
        self.get_or_render(key, |r| r.render_cab(cab, mic, px_w, px_h));
        self.present(frame, rect, key, theme);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_pedal(
        &mut self,
        frame: &mut Frame,
        rect: Rect,
        id: PedalId,
        active: bool,
        params: &[f32; MAX_PEDAL_PARAMS],
        focused: bool,
        theme: &Theme,
    ) {
        if rect.width < 2 || rect.height < 2 {
            return;
        }
        let state = quantized_state(id as u8, params, 20, active as u64, focused as u64, 0);
        let key = GraphKey {
            id: HardwareId::Pedal(id),
            w: rect.width,
            h: rect.height,
            state,
        };
        let (px_w, px_h) = self.pixel_dims(rect);
        self.get_or_render(key, |r| r.render_pedal(id, active, params, px_w, px_h));
        self.present(frame, rect, key, theme);
    }
}

fn placement_id(rect: Rect, key: GraphKey) -> (u32, u64) {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    rect.x.hash(&mut h);
    rect.y.hash(&mut h);
    rect.width.hash(&mut h);
    rect.height.hash(&mut h);
    let full = h.finish();
    let id = ((full as u32) & 0x7fff_ffff).max(1);
    (id, full)
}

fn quantized_state(tag: u8, vals: &[f32], scale: u64, a: u64, b: u64, c: u64) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325 ^ tag as u64;
    for v in vals {
        let q = if v.is_finite() {
            (v.clamp(0.0, 2.0) * scale as f32).round() as u64
        } else {
            0
        };
        h ^= q;
        h = h.wrapping_mul(0x100000001b3);
    }
    for extra in [a, b, c] {
        h ^= extra;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn rgb_of(c: Color) -> Option<(u8, u8, u8)> {
    match c {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        _ => None,
    }
}

fn composite(px: [u8; 4], bg: (u8, u8, u8)) -> (u8, u8, u8) {
    let a = px[3] as u32;
    if a >= 255 {
        return (px[0], px[1], px[2]);
    }
    let inv = 255 - a;
    let blend =
        |fg: u8, b: u8| -> u8 { ((fg as u32 * a + b as u32 * inv + 127) / 255).min(255) as u8 };
    (blend(px[0], bg.0), blend(px[1], bg.1), blend(px[2], bg.2))
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
#[path = "graphics_tests.rs"]
mod tests;
