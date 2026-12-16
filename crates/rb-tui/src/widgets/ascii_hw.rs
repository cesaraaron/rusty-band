//! Clean Unicode/ASCII hardware fallback drawings (when graphics mode is ascii
//! or a terminal lacks truecolor graphics).

use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use rb_types::{AmpId, CabId, MAX_AMP_KNOBS, RigConfig};

pub(crate) fn draw_amp(
    frame: &mut Frame,
    area: Rect,
    amp: AmpId,
    knobs: &[f32; MAX_AMP_KNOBS],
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
    draw_frame_box(frame, area, bg, border);
    if area.width < 6 || area.height < 4 {
        return;
    }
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
}

pub(crate) fn draw_cab(
    frame: &mut Frame,
    area: Rect,
    rig: &RigConfig,
    theme: &Theme,
    focused: bool,
) {
    let bg = theme.surface;
    let border = if focused {
        theme.border_focus()
    } else {
        theme.border()
    };
    draw_frame_box(frame, area, bg, border);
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
    let buf = frame.buffer_mut();
    for y in inner.top()..inner.bottom() {
        for x in inner.left()..inner.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_symbol("▒")
                    .set_style(Style::default().fg(theme.muted).bg(theme.surface2));
            }
        }
    }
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

fn draw_frame_box(frame: &mut Frame, area: Rect, bg: ratatui::style::Color, border: Style) {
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
