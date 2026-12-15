//! `HardwareImage` — amp and cabinet drawn as hardware, not generic boxes.
//!
//! Amp and Cab are always rendered at the **same height**, and the cab width is
//! derived from its real-world aspect ratio (`CabId::aspect_width`, so 4x12 is
//! wide, 2x12 medium, 1x10/1x12 narrow). In a graphics-capable terminal (Rex /
//! Kitty) `rb-assets` SVGs are rasterized via `resvg` and displayed through
//! `ratatui-image`; otherwise a clean Unicode hardware fallback with identical
//! layout and information is drawn directly into the cell buffer.

use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::StatefulProtocol;
use ratatui_image::{Resize, StatefulImage};
use rb_assets::{HardwareId, Renderer};
use rb_types::{AmpId, CabId, MAX_PEDAL_PARAMS, PedalId, RigConfig};
use std::collections::HashMap;

/// Which hardware element currently owns knob/edit focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HardwareFocus {
    #[default]
    Amp,
    Cab,
}

/// Geometry of the Amp/Cab pair inside `area`, in terminal cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairLayout {
    pub height: u16,
    pub amp_width: u16,
    pub cab_width: u16,
    pub gap: u16,
    pub amp: Rect,
    pub cab: Rect,
}

/// Compute the amp/cab pair layout: same height, cab width from model aspect.
pub fn pair_layout(area: Rect, cab: CabId) -> PairLayout {
    let gap = 2u16;
    let avail_h = area.height.max(4);
    let avail_w = area.width.max(12);
    let aspect = cab.aspect_width();
    let mut height = avail_h;
    let mut amp_width;
    let mut cab_width;
    loop {
        // Amp head is a wide control panel; its ceiling sits above the cab's
        // so the cab never dominates or outgrows the head visually. Cab width
        // stays proportional to its real-world aspect ratio at the shared height.
        amp_width = (height as f32 * 4.6).round().clamp(36.0, 68.0) as u16;
        cab_width = (height as f32 * 1.85 * aspect).round().clamp(9.0, 44.0) as u16;
        if amp_width + cab_width + gap <= avail_w || height <= 4 {
            break;
        }
        height -= 1;
    }
    if amp_width + cab_width + gap > avail_w {
        // Very narrow terminal: shrink cab first, then amp.
        let excess = amp_width + cab_width + gap - avail_w;
        if cab_width > excess + 6 {
            cab_width -= excess;
        } else {
            amp_width = amp_width.saturating_sub(excess);
            cab_width = cab_width
                .min(avail_w.saturating_sub(amp_width).saturating_sub(gap))
                .max(6);
        }
    }
    // Invariant: at the same height the cab stays narrower than the amp head.
    if cab_width >= amp_width {
        cab_width = amp_width.saturating_sub(4).max(6);
    }
    let total_w = amp_width + cab_width + gap;
    let start_x = area.x + area.width.saturating_sub(total_w) / 2;
    let start_y = area.y + area.height.saturating_sub(height) / 2;
    let amp = Rect {
        x: start_x,
        y: start_y,
        width: amp_width.min(avail_w),
        height,
    };
    let cab = Rect {
        x: start_x + amp.width + gap,
        y: start_y,
        width: cab_width.min(avail_w.saturating_sub(amp.width + gap)),
        height,
    };
    PairLayout {
        height,
        amp_width,
        cab_width,
        gap,
        amp,
        cab,
    }
}

/// Optional Rex/Kitty graphics backend: rasterizes `rb-assets` SVGs with resvg
/// and displays them through `ratatui-image`. Constructed only when the terminal
/// reports a native graphics protocol; `None` selects the ASCII fallback.
pub struct HardwareGraphics {
    picker: Picker,
    renderer: Renderer,
    cache: HashMap<GraphKey, StatefulProtocol>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GraphKey {
    id: HardwareId,
    w: u16,
    h: u16,
    state: u64,
}

impl HardwareGraphics {
    /// Detect terminal graphics support. Returns `None` for Halfblocks-only or
    /// non-interactive terminals (ASCII fallback handles those).
    pub fn try_new() -> Option<Self> {
        let picker = Picker::from_query_stdio().ok()?;
        if matches!(picker.protocol_type(), ProtocolType::Halfblocks) {
            return None;
        }
        Some(Self {
            picker,
            renderer: Renderer::new(),
            cache: HashMap::new(),
        })
    }

    pub fn protocol_name(&self) -> &'static str {
        match self.picker.protocol_type() {
            ProtocolType::Kitty => "KITTY",
            ProtocolType::Sixel => "SIXEL",
            ProtocolType::Iterm2 => "ITERM2",
            ProtocolType::Halfblocks => "HALFBLOCKS",
        }
    }

    fn font_size(&self) -> (u16, u16) {
        let fs = self.picker.font_size();
        (fs.0.max(1), fs.1.max(1))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_amp_image(
        &mut self,
        frame: &mut Frame,
        rect: Rect,
        amp: AmpId,
        knobs: &[f32; rb_types::MAX_AMP_KNOBS],
        selected: usize,
        powered: bool,
        focused: bool,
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
        if !self.cache.contains_key(&key) {
            let (fw, fh) = self.font_size();
            let px_w = rect.width as u32 * fw as u32;
            let px_h = rect.height as u32 * fh as u32;
            let img =
                self.renderer
                    .render_amp_powered(amp, knobs, Some(selected), powered, px_w, px_h);
            let proto = self.picker.new_resize_protocol((*img).clone());
            self.evict_if_needed();
            self.cache.insert(key, proto);
        }
        if let Some(proto) = self.cache.get_mut(&key) {
            frame.render_stateful_widget(
                StatefulImage::new().resize(Resize::Fit(None)),
                rect,
                proto,
            );
        } else {
            draw_amp(frame, rect, amp, knobs, &Theme::rust(), focused, selected);
        }
    }

    fn render_cab_image(&mut self, frame: &mut Frame, rect: Rect, cab: CabId, rig: &RigConfig) {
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
        if !self.cache.contains_key(&key) {
            let (fw, fh) = self.font_size();
            let px_h = rect.height as u32 * fh as u32;
            let px_w = ((px_h as f32 * cab.aspect_width()).round() as u32)
                .min(rect.width as u32 * fw as u32)
                .max(1);
            let img = self.renderer.render_cab(cab, rig.mic_pos, px_w, px_h);
            let proto = self.picker.new_resize_protocol((*img).clone());
            self.evict_if_needed();
            self.cache.insert(key, proto);
        }
        if let Some(proto) = self.cache.get_mut(&key) {
            frame.render_stateful_widget(
                StatefulImage::new().resize(Resize::Fit(None)),
                rect,
                proto,
            );
        } else {
            draw_cab(frame, rect, rig, &Theme::rust(), false);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_pedal_image(
        &mut self,
        frame: &mut Frame,
        rect: Rect,
        id: PedalId,
        active: bool,
        params: &[f32; MAX_PEDAL_PARAMS],
        focused: bool,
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
        if !self.cache.contains_key(&key) {
            let (fw, fh) = self.font_size();
            let px_w = rect.width as u32 * fw as u32;
            let px_h = rect.height as u32 * fh as u32;
            let img = self
                .renderer
                .render_pedal(id, active, &params[..], px_w, px_h);
            let proto = self.picker.new_resize_protocol((*img).clone());
            self.evict_if_needed();
            self.cache.insert(key, proto);
        }
        if let Some(proto) = self.cache.get_mut(&key) {
            frame.render_stateful_widget(
                StatefulImage::new().resize(Resize::Fit(None)),
                rect,
                proto,
            );
        }
    }

    fn evict_if_needed(&mut self) {
        if self.cache.len() >= 96 {
            self.cache.clear();
        }
    }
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

/// Render the amp/cab pair, using the native graphics backend when available.
pub fn render_pair_with(
    frame: &mut Frame,
    area: Rect,
    rig: &RigConfig,
    theme: &Theme,
    focus: HardwareFocus,
    selected_knob: usize,
    graphics: Option<&mut HardwareGraphics>,
) {
    if area.width < 12 || area.height < 4 {
        return;
    }
    let layout = pair_layout(area, rig.cab);
    if let Some(g) = graphics {
        g.render_amp_image(
            frame,
            layout.amp,
            rig.amp,
            &rig.amp_knobs,
            selected_knob.min(rig.amp.knob_count().saturating_sub(1)),
            true,
            focus == HardwareFocus::Amp,
        );
        g.render_cab_image(frame, layout.cab, rig.cab, rig);
    } else {
        draw_amp(
            frame,
            layout.amp,
            rig.amp,
            &rig.amp_knobs,
            theme,
            focus == HardwareFocus::Amp,
            selected_knob,
        );
        draw_cab(frame, layout.cab, rig, theme, focus == HardwareFocus::Cab);
    }
}

/// Render the amp + cab pair into `area`.
pub fn render_pair(
    frame: &mut Frame,
    area: Rect,
    rig: &RigConfig,
    theme: &Theme,
    focus: HardwareFocus,
    selected_knob: usize,
) {
    render_pair_with(frame, area, rig, theme, focus, selected_knob, None);
}

fn fill_rect(frame: &mut Frame, area: Rect, ch: &str, style: Style) {
    let buf = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_symbol(ch).set_style(style);
            }
        }
    }
}

fn draw_frame_box(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    bg: ratatui::style::Color,
    border: Style,
) {
    fill_rect(frame, area, " ", Style::default().bg(bg));
    let buf = frame.buffer_mut();
    for x in area.left()..area.right() {
        if let Some(c) = buf.cell_mut((x, area.y)) {
            c.set_symbol("─").set_style(border);
        }
        if area.height > 1
            && let Some(c) = buf.cell_mut((x, area.bottom() - 1))
        {
            c.set_symbol("─").set_style(border);
        }
    }
    for y in area.top()..area.bottom() {
        if let Some(c) = buf.cell_mut((area.x, y)) {
            c.set_symbol("│").set_style(border);
        }
        if area.width > 1
            && let Some(c) = buf.cell_mut((area.right() - 1, y))
        {
            c.set_symbol("│").set_style(border);
        }
    }
    if area.width > 1 && area.height > 1 {
        let corners = [
            (area.x, area.y, "┌"),
            (area.right() - 1, area.y, "┐"),
            (area.x, area.bottom() - 1, "└"),
            (area.right() - 1, area.bottom() - 1, "┘"),
        ];
        for (x, y, ch) in corners {
            if let Some(c) = frame.buffer_mut().cell_mut((x, y)) {
                c.set_symbol(ch).set_style(border);
            }
        }
    }
    let _ = theme;
}

fn draw_amp(
    frame: &mut Frame,
    area: Rect,
    amp: AmpId,
    knobs: &[f32; rb_types::MAX_AMP_KNOBS],
    theme: &Theme,
    focused: bool,
    selected_knob: usize,
) {
    let bg = theme.surface2;
    let border = if focused {
        theme.border_focus()
    } else {
        theme.border()
    };
    draw_frame_box(frame, area, theme, bg, border);
    if area.width < 6 || area.height < 4 {
        return;
    }
    // Nameplate + jewel light.
    let title = format!(
        " {} ",
        truncate(amp.name().to_uppercase().as_str(), area.width as usize - 6)
    );
    frame.buffer_mut().set_string(
        area.x + 2,
        area.y,
        title,
        Style::default()
            .fg(if focused { theme.accent } else { theme.amber })
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    );
    let jewel_x = area.right().saturating_sub(4);
    frame.buffer_mut().set_string(
        jewel_x,
        area.y,
        "◉",
        Style::default()
            .fg(if focused { theme.accent } else { theme.red })
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    );

    let specs = amp.controls();
    let n = specs.len().max(1);
    let inner_w = area.width.saturating_sub(2) as usize;
    let top = area.y + 1;
    let bottom = area.bottom().saturating_sub(1);
    let knob_area_h = bottom.saturating_sub(top) as usize;
    // Knob ring row, value row and label row. Every knob owns a dedicated
    // horizontal slot; labels/value are clamped to that slot so they never
    // overlap a neighbour.
    let ring_row = top + (knob_area_h.saturating_sub(2) / 2) as u16;
    let value_row = ring_row + 1;
    let label_row = (value_row + 1).min(bottom.saturating_sub(1));
    for (i, spec) in specs.iter().enumerate() {
        let slot_start = area.x + 1 + (i * inner_w / n) as u16;
        let slot_end = area.x + 1 + ((i + 1) * inner_w / n) as u16;
        let slot_w = slot_end.saturating_sub(slot_start).max(1);
        let cx = slot_start + slot_w / 2;
        let v = knobs
            .get(i)
            .copied()
            .unwrap_or(spec.default)
            .clamp(0.0, 1.0);
        let selected = focused && i == selected_knob;
        let ring_style = if selected {
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.amber).bg(bg)
        };
        if cx < area.right().saturating_sub(1) {
            let sym = match (v * 8.0).round() as u8 {
                0..=1 => "◔",
                2..=3 => "◑",
                4..=5 => "◕",
                6..=7 => "◉",
                _ => "●",
            };
            frame.buffer_mut().set_string(cx, ring_row, sym, ring_style);
            let pct = format!("{:>3}", (v * 100.0).round() as u16);
            if value_row < area.bottom().saturating_sub(1) && slot_w >= 3 {
                let vx = slot_start + slot_w.saturating_sub(3) / 2;
                frame.buffer_mut().set_string(
                    vx,
                    value_row,
                    &pct,
                    Style::default()
                        .fg(if selected { theme.accent } else { theme.dim })
                        .bg(bg),
                );
            }
            if label_row < area.bottom().saturating_sub(1) {
                let label = truncate(spec.label, slot_w as usize);
                frame.buffer_mut().set_string(
                    slot_start,
                    label_row,
                    &label,
                    Style::default()
                        .fg(if selected { theme.accent } else { theme.dim })
                        .bg(bg)
                        .add_modifier(if selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                );
            }
        }
    }
    if area.height >= 6 {
        let sub = format!("{}  ·  {} knobs", amp.short_name(), specs.len());
        frame.buffer_mut().set_string(
            area.x + 2,
            area.bottom() - 2,
            truncate(&sub, area.width.saturating_sub(4) as usize),
            Style::default().fg(theme.muted).bg(bg),
        );
    }
}

fn draw_cab(frame: &mut Frame, area: Rect, rig: &RigConfig, theme: &Theme, focused: bool) {
    let bg = theme.surface;
    let border = if focused {
        theme.border_focus()
    } else {
        theme.border()
    };
    draw_frame_box(frame, area, theme, bg, border);
    if area.width < 5 || area.height < 4 {
        return;
    }
    let cab = rig.cab;
    let title = format!(" {} ", truncate(cab.short_name(), area.width as usize - 4));
    frame.buffer_mut().set_string(
        area.x + 1,
        area.y,
        title,
        Style::default()
            .fg(if focused { theme.accent } else { theme.dim })
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    );
    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };
    if inner.width < 3 || inner.height < 2 {
        return;
    }
    // Grille cloth texture.
    let buf = frame.buffer_mut();
    for y in inner.top()..inner.bottom() {
        for x in inner.left()..inner.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_symbol("▒")
                    .set_style(Style::default().fg(theme.muted).bg(theme.surface2));
            }
        }
    }
    // Speaker layout per cabinet model.
    let (cols, rows) = match cab {
        CabId::Marshall | CabId::Wem => (2usize, 2usize),
        CabId::Vox | CabId::Fender => (2usize, 1usize),
        CabId::Supro | CabId::Tweed => (1usize, 1usize),
        CabId::ExternalIr => (1usize, 1usize),
    };
    let cell_w = inner.width as usize / cols;
    let cell_h = inner.height as usize / rows;
    if cell_w >= 3 && cell_h >= 2 {
        for r in 0..rows {
            for c in 0..cols {
                let cx = inner.x as usize + c * cell_w + cell_w / 2;
                let cy = inner.y as usize + r * cell_h + cell_h / 2;
                let sym = if cell_w >= 5 && cell_h >= 3 {
                    "(O)"
                } else {
                    "O"
                };
                let sx = cx.saturating_sub(sym.len() / 2) as u16;
                if cy < inner.bottom() as usize && sx + sym.len() as u16 <= inner.right() {
                    frame.buffer_mut().set_string(
                        sx,
                        cy as u16,
                        sym,
                        Style::default()
                            .fg(theme.amber)
                            .bg(theme.surface2)
                            .add_modifier(Modifier::BOLD),
                    );
                }
            }
        }
    }
    // Dynamic SM57 marker along the top edge based on mic_pos 0..1.
    let pos = rig.mic_pos.clamp(0.0, 1.0);
    let mx = inner.x + (pos * inner.width.saturating_sub(5) as f32).round() as u16;
    let my = inner.y;
    let marker = "SM57";
    if mx + marker.len() as u16 <= inner.right() && inner.height >= 2 {
        frame.buffer_mut().set_string(
            mx,
            my,
            marker,
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD),
        );
    }
    if area.height >= 5 {
        let info = format!(
            "MIC {:.2} BLEND {:.2} ROOM {:.2}",
            rig.mic_pos, rig.mic_blend, rig.mic_room
        );
        frame.buffer_mut().set_string(
            area.x + 2,
            area.bottom() - 2,
            truncate(&info, area.width.saturating_sub(4) as usize),
            Style::default()
                .fg(if focused { theme.accent } else { theme.dim })
                .bg(bg),
        );
    }
}

fn truncate(s: &str, max: usize) -> String {
    let width = max.max(1);
    if s.chars().count() <= width {
        s.to_owned()
    } else if width <= 1 {
        "…".into()
    } else {
        let mut out: String = s.chars().take(width - 1).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amp_and_cab_share_height_and_cab_width_tracks_aspect() {
        let area = Rect::new(0, 0, 120, 14);
        let l412 = pair_layout(area, CabId::Marshall);
        let l110 = pair_layout(area, CabId::Supro);
        assert_eq!(l412.amp.height, l412.cab.height);
        assert_eq!(l110.amp.height, l110.cab.height);
        assert!(
            l412.cab_width > l110.cab_width,
            "4x12 must be wider than 1x10"
        );
        assert_eq!(l412.amp.y, l412.cab.y);
        assert!(l412.cab.x + l412.cab.width <= area.right());
        for cab in CabId::ALL {
            let l = pair_layout(area, cab);
            assert_eq!(l.amp.height, l.cab.height);
            assert!(
                l.amp.width > l.cab.width,
                "{cab:?}: amp {} must be wider than cab {}",
                l.amp.width,
                l.cab.width
            );
        }
    }

    #[test]
    fn rig_focus_sized_pair_keeps_amp_wider_than_cab() {
        let area = Rect::new(0, 0, 120, 24);
        let l = pair_layout(area, CabId::Marshall);
        assert_eq!(l.amp.height, 24);
        assert!(
            l.amp.width > l.cab.width,
            "amp {} cab {}",
            l.amp.width,
            l.cab.width
        );
        assert!(l.amp.width >= 68);
        assert!(l.cab.x + l.cab.width <= area.right());
    }

    #[test]
    fn narrow_terminal_still_fits_pair() {
        let area = Rect::new(0, 0, 40, 6);
        let l = pair_layout(area, CabId::Wem);
        assert!(l.amp.width + l.cab.width + l.gap <= area.width);
    }
}

#[cfg(test)]
mod graphics_tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn pedal_graphics_path_rasterizes_and_caches_svg() {
        let mut g = HardwareGraphics {
            picker: Picker::halfblocks(),
            renderer: Renderer::new(),
            cache: HashMap::new(),
        };
        let backend = TestBackend::new(40, 14);
        let mut term = Terminal::new(backend).unwrap();
        let params = PedalId::Fuzz.default_params();
        term.draw(|f| {
            g.render_pedal_image(
                f,
                Rect::new(1, 1, 12, 7),
                PedalId::Fuzz,
                true,
                &params,
                true,
            );
        })
        .unwrap();
        assert_eq!(g.renderer.cache_len(), 1);
        assert_eq!(g.cache.len(), 1);
        // Rendering same state/size reuses the cached protocol.
        term.draw(|f| {
            g.render_pedal_image(
                f,
                Rect::new(1, 1, 12, 7),
                PedalId::Fuzz,
                true,
                &params,
                true,
            );
        })
        .unwrap();
        assert_eq!(g.cache.len(), 1);
        // Different active state creates a new cached stateful protocol.
        term.draw(|f| {
            g.render_pedal_image(
                f,
                Rect::new(1, 1, 12, 7),
                PedalId::Fuzz,
                false,
                &params,
                true,
            );
        })
        .unwrap();
        assert_eq!(g.cache.len(), 2);
    }
}
