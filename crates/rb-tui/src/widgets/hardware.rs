//! `HardwareImage` — amp and cabinet drawn as hardware, not generic boxes.
//!
//! Amp and Cab are always rendered at the **same height**, and the cab width is
//! derived from its real-world aspect ratio (`CabId::aspect_width`, so 4x12 is
//! wide, 2x12 medium, 1x10/1x12 narrow). Graphical terminals use
//! [`HardwareGraphics`] (halfblocks or Kitty-direct, both without Unicode
//! placeholders); otherwise a clean Unicode hardware fallback with identical
//! layout is drawn directly into the cell buffer. Clickable/draggable control
//! strips are integrated at the bottom of the faceplate and cab.

use crate::graphics::HardwareGraphics;
use crate::hit::{HitMap, HitTarget};
use crate::theme::Theme;
use crate::widgets::ascii_hw;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use rb_types::{AmpId, CabId, RigConfig};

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
        amp_width = (height as f32 * 4.6).round().clamp(36.0, 68.0) as u16;
        cab_width = (height as f32 * 1.85 * aspect).round().clamp(9.0, 44.0) as u16;
        if amp_width + cab_width + gap <= avail_w || height <= 4 {
            break;
        }
        height -= 1;
    }
    if amp_width + cab_width + gap > avail_w {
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

/// Split the pair into graphical faceplate rects and integrated control strips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairRects {
    pub layout: PairLayout,
    pub amp_image: Rect,
    pub amp_strip: Rect,
    pub cab_image: Rect,
    pub cab_strip: Rect,
}

pub fn pair_rects(area: Rect, cab: CabId) -> PairRects {
    let layout = pair_layout(area, cab);
    let strip_h = if layout.height >= 8 {
        2
    } else if layout.height >= 5 {
        1
    } else {
        0
    };
    let amp_image = Rect {
        height: layout.amp.height.saturating_sub(strip_h),
        ..layout.amp
    };
    let cab_image = Rect {
        height: layout.cab.height.saturating_sub(strip_h),
        ..layout.cab
    };
    let amp_strip = Rect {
        x: layout.amp.x,
        y: amp_image.bottom(),
        width: layout.amp.width,
        height: strip_h,
    };
    let cab_strip = Rect {
        x: layout.cab.x,
        y: cab_image.bottom(),
        width: layout.cab.width,
        height: strip_h,
    };
    PairRects {
        layout,
        amp_image,
        amp_strip,
        cab_image,
        cab_strip,
    }
}

/// Render the amp/cab pair with optional graphics backend, registering all
/// clickable/draggable hit regions (amp/cab pickers + knob/cab control strips).
#[allow(clippy::too_many_arguments)]
pub fn render_pair_hit(
    frame: &mut Frame,
    area: Rect,
    rig: &RigConfig,
    theme: &Theme,
    focus: HardwareFocus,
    selected_knob: usize,
    selected_cab_field: usize,
    graphics: Option<&mut HardwareGraphics>,
    hit: &mut HitMap,
) -> PairRects {
    let rects = pair_rects(area, rig.cab);
    if area.width < 12 || area.height < 4 {
        return rects;
    }
    let amp_focused = focus == HardwareFocus::Amp;
    let cab_focused = focus == HardwareFocus::Cab;
    let knob_idx = selected_knob.min(rig.amp.knob_count().saturating_sub(1));
    match graphics {
        Some(g) => {
            g.draw_amp(
                frame,
                rects.amp_image,
                rig.amp,
                &rig.amp_knobs,
                knob_idx,
                true,
                amp_focused,
                theme,
            );
            g.draw_cab(frame, rects.cab_image, rig.cab, rig, theme);
        }
        None => {
            ascii_hw::draw_amp(
                frame,
                rects.amp_image,
                rig.amp,
                &rig.amp_knobs,
                theme,
                amp_focused,
                knob_idx,
            );
            ascii_hw::draw_cab(frame, rects.cab_image, rig, theme, cab_focused);
        }
    }
    if rects.amp_image.width > 0 && rects.amp_image.height > 0 {
        hit.push(rects.amp_image, HitTarget::OpenAmpPicker);
    }
    if rects.cab_image.width > 0 && rects.cab_image.height > 0 {
        hit.push(rects.cab_image, HitTarget::OpenCabPicker);
    }
    draw_amp_strip(
        frame,
        rects.amp_strip,
        rig.amp,
        &rig.amp_knobs,
        knob_idx,
        amp_focused,
        theme,
        hit,
    );
    draw_cab_strip(
        frame,
        rects.cab_strip,
        rig,
        selected_cab_field.min(2),
        cab_focused,
        theme,
        hit,
    );
    rects
}

#[allow(clippy::too_many_arguments)]
fn draw_amp_strip(
    frame: &mut Frame,
    strip: Rect,
    amp: AmpId,
    knobs: &[f32; rb_types::MAX_AMP_KNOBS],
    selected_knob: usize,
    focused: bool,
    theme: &Theme,
    hit: &mut HitMap,
) {
    if strip.width == 0 || strip.height == 0 {
        return;
    }
    fill(frame, strip, Style::default().bg(theme.surface2));
    let specs = amp.controls();
    let n = specs.len().max(1);
    for (i, spec) in specs.iter().enumerate() {
        let sx = strip.x + (i * strip.width as usize / n) as u16;
        let ex = strip.x + ((i + 1) * strip.width as usize / n) as u16;
        let slot_w = ex.saturating_sub(sx).max(1);
        let slot = Rect::new(sx, strip.y, slot_w, strip.height);
        hit.push(slot, HitTarget::AmpKnob { index: i });
        let selected = focused && i == selected_knob;
        let value = knobs
            .get(i)
            .copied()
            .unwrap_or(spec.default)
            .clamp(0.0, 1.0);
        let pct = (value * 100.0).round() as u16;
        let bg = if selected {
            theme.border_accent
        } else {
            theme.surface2
        };
        fill(frame, slot, Style::default().bg(bg));
        let label_style = Style::default()
            .fg(if selected { theme.accent } else { theme.dim })
            .bg(bg)
            .add_modifier(if selected {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
        let value_style = Style::default()
            .fg(if selected { theme.amber } else { theme.text })
            .bg(bg);
        if strip.height >= 2 {
            put_hard(frame, sx, strip.y, spec.label, slot_w as usize, label_style);
            put(
                frame,
                sx,
                strip.y + 1,
                &format!("{pct:>3}%"),
                slot_w as usize,
                value_style,
            );
        } else {
            let txt = format!("{} {pct}", spec.label);
            put_hard(frame, sx, strip.y, &txt, slot_w as usize, label_style);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cab_strip(
    frame: &mut Frame,
    strip: Rect,
    rig: &RigConfig,
    selected_field: usize,
    focused: bool,
    theme: &Theme,
    hit: &mut HitMap,
) {
    if strip.width == 0 || strip.height == 0 {
        return;
    }
    fill(frame, strip, Style::default().bg(theme.surface2));
    let labels = ["MIC", "BLEND", "ROOM"];
    let values = [rig.mic_pos, rig.mic_blend, rig.mic_room];
    for i in 0..3usize {
        let sx = strip.x + (i * strip.width as usize / 3) as u16;
        let ex = strip.x + ((i + 1) * strip.width as usize / 3) as u16;
        let slot_w = ex.saturating_sub(sx).max(1);
        let slot = Rect::new(sx, strip.y, slot_w, strip.height);
        hit.push(slot, HitTarget::CabControl { field: i });
        let selected = focused && i == selected_field;
        let bg = if selected {
            theme.border_accent
        } else {
            theme.surface2
        };
        fill(frame, slot, Style::default().bg(bg));
        let label_style = Style::default()
            .fg(if selected { theme.accent } else { theme.dim })
            .bg(bg)
            .add_modifier(if selected {
                Modifier::BOLD
            } else {
                Modifier::empty()
            });
        let value_style = Style::default()
            .fg(if selected { theme.amber } else { theme.text })
            .bg(bg);
        let val = values[i].clamp(0.0, 1.0);
        if strip.height >= 2 {
            put(frame, sx, strip.y, labels[i], slot_w as usize, label_style);
            put(
                frame,
                sx,
                strip.y + 1,
                &format!("{val:.2}"),
                slot_w as usize,
                value_style,
            );
        } else {
            let txt = format!("{} {val:.2}", labels[i]);
            put(frame, sx, strip.y, &txt, slot_w as usize, label_style);
        }
    }
}

/// Render the amp + cab pair into `area` without mouse hit registration.
pub fn render_pair(
    frame: &mut Frame,
    area: Rect,
    rig: &RigConfig,
    theme: &Theme,
    focus: HardwareFocus,
    selected_knob: usize,
) {
    let mut hit = HitMap::new();
    let _ = render_pair_hit(
        frame,
        area,
        rig,
        theme,
        focus,
        selected_knob,
        0,
        None,
        &mut hit,
    );
}

fn fill(frame: &mut Frame, area: Rect, style: Style) {
    frame.buffer_mut().set_style(area, style);
}

fn put(frame: &mut Frame, x: u16, y: u16, text: &str, max_w: usize, style: Style) {
    if max_w == 0 {
        return;
    }
    let s = truncate(text, max_w);
    frame.buffer_mut().set_string(x, y, s, style);
}

fn put_hard(frame: &mut Frame, x: u16, y: u16, text: &str, max_w: usize, style: Style) {
    if max_w == 0 {
        return;
    }
    let s: String = text.chars().take(max_w).collect();
    frame.buffer_mut().set_string(x, y, s, style);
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
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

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

    #[test]
    fn pair_rects_and_hits_expose_pickers_knobs_and_cab_controls() {
        let backend = TestBackend::new(120, 20);
        let mut term = Terminal::new(backend).unwrap();
        let rig = RigConfig::default();
        let theme = Theme::rust();
        let mut hit = HitMap::new();
        let mut rects = None;
        term.draw(|f| {
            rects = Some(render_pair_hit(
                f,
                Rect::new(0, 0, 120, 16),
                &rig,
                &theme,
                HardwareFocus::Amp,
                0,
                0,
                None,
                &mut hit,
            ));
        })
        .unwrap();
        let r = rects.unwrap();
        assert_eq!(r.amp_image.height, r.cab_image.height);
        assert_eq!(r.amp_image.bottom(), r.amp_strip.y);
        let amp_mid = (r.amp_image.x + 1, r.amp_image.y + 1);
        assert_eq!(
            hit.hit_test(amp_mid.0, amp_mid.1),
            Some(&HitTarget::OpenAmpPicker)
        );
        let cab_mid = (r.cab_image.x + 1, r.cab_image.y + 1);
        assert_eq!(
            hit.hit_test(cab_mid.0, cab_mid.1),
            Some(&HitTarget::OpenCabPicker)
        );
        assert!(
            hit.hit_test(r.amp_strip.x, r.amp_strip.y)
                .is_some_and(|t| matches!(t, HitTarget::AmpKnob { .. }))
        );
        assert!(
            hit.hit_test(r.cab_strip.x, r.cab_strip.y)
                .is_some_and(|t| matches!(t, HitTarget::CabControl { .. }))
        );
    }
}
