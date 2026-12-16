//! View 3 — Mixer: narrow centered console channel strips (16–20 cols per
//! track + 20 cols Master) with draggable faders, stereo L/R VU, pan bars,
//! clickable M/S/R and a Master limiter-GR / width bar.

use crate::hit::{HitMap, HitTarget};
use crate::theme::{Theme, amp_to_meter};
use crate::views::mixer_master::draw_master_strip;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use rb_types::{EngineSnapshot, TrackSnapshot};

/// Which control is focused inside a mixer strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MixerField {
    #[default]
    Fader,
    Pan,
    Mute,
    Solo,
    Rec,
    Master,
}

impl MixerField {
    pub fn next(self) -> Self {
        match self {
            Self::Fader => Self::Pan,
            Self::Pan => Self::Mute,
            Self::Mute => Self::Solo,
            Self::Solo => Self::Rec,
            Self::Rec => Self::Master,
            Self::Master => Self::Fader,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Fader => Self::Master,
            Self::Pan => Self::Fader,
            Self::Mute => Self::Pan,
            Self::Solo => Self::Mute,
            Self::Rec => Self::Solo,
            Self::Master => Self::Rec,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fader => "FADER",
            Self::Pan => "PAN",
            Self::Mute => "MUTE",
            Self::Solo => "SOLO",
            Self::Rec => "REC",
            Self::Master => "MASTER",
        }
    }
}

/// Render the mixer for `snap`.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    field: MixerField,
    hit: &mut HitMap,
) {
    if area.width == 0 || area.height < 4 {
        return;
    }
    let desired = if area.width >= 140 {
        20u16
    } else if area.width >= 100 {
        18
    } else {
        16
    };
    let gap = 1u16;
    let n_tracks = snap.tracks.len();
    let cap = ((area.width + gap) / (desired + gap)).max(1) as usize;
    let reserve_master = cap >= 2 || n_tracks == 0;
    let per_track = if reserve_master {
        (cap - 1).max(1)
    } else {
        cap
    };
    let selected_idx = snap
        .selected_track
        .and_then(|id| snap.tracks.iter().position(|t| t.id == id))
        .unwrap_or(0);
    let offset = if n_tracks <= per_track || selected_idx < per_track {
        0
    } else {
        (selected_idx + 1 - per_track).min(n_tracks - per_track)
    };
    let shown = n_tracks.saturating_sub(offset).min(per_track);
    let total_strips = shown + usize::from(reserve_master);
    if total_strips == 0 {
        return;
    }
    let gaps = total_strips.saturating_sub(1) as u16 * gap;
    let strip_w = if total_strips as u16 * desired + gaps <= area.width {
        desired
    } else {
        (area.width.saturating_sub(gaps) / total_strips as u16).max(8)
    };
    let total_w = strip_w * total_strips as u16 + gaps;
    let mut x = area.x + area.width.saturating_sub(total_w) / 2;
    for i in 0..shown {
        let idx = offset + i;
        let track = &snap.tracks[idx];
        if x + strip_w > area.right() {
            break;
        }
        let rect = Rect {
            x,
            y: area.y,
            width: strip_w,
            height: area.height,
        };
        draw_track_strip(
            frame,
            rect,
            track,
            snap,
            theme,
            field,
            idx == selected_idx,
            hit,
        );
        x = x.saturating_add(strip_w + gap);
    }
    if reserve_master {
        let w = strip_w.min(area.right().saturating_sub(x));
        if w >= 8 {
            let rect = Rect {
                x,
                y: area.y,
                width: w,
                height: area.height,
            };
            draw_master_strip(frame, rect, snap, theme, field, hit);
        }
    }
}

pub(super) fn draw_box(frame: &mut Frame, area: Rect, theme: &Theme, focused: bool) {
    let buf = frame.buffer_mut();
    let border_style = if focused {
        theme.border_focus()
    } else {
        theme.border()
    };
    buf.set_style(area, Style::default().bg(theme.surface));
    for x in area.left()..area.right() {
        if let Some(c) = buf.cell_mut((x, area.y)) {
            c.set_symbol("─").set_style(border_style);
        }
        if area.height > 1
            && let Some(c) = buf.cell_mut((x, area.bottom() - 1))
        {
            c.set_symbol("─").set_style(border_style);
        }
    }
    for y in area.top()..area.bottom() {
        if let Some(c) = buf.cell_mut((area.x, y)) {
            c.set_symbol("│").set_style(border_style);
        }
        if area.width > 1
            && let Some(c) = buf.cell_mut((area.right() - 1, y))
        {
            c.set_symbol("│").set_style(border_style);
        }
    }
    if let Some(c) = buf.cell_mut((area.x, area.y)) {
        c.set_symbol("┌").set_style(border_style);
    }
    if area.width > 1 {
        if let Some(c) = buf.cell_mut((area.right() - 1, area.y)) {
            c.set_symbol("┐").set_style(border_style);
        }
        if area.height > 1
            && let Some(c) = buf.cell_mut((area.x, area.bottom() - 1))
        {
            c.set_symbol("└").set_style(border_style);
        }
        if area.height > 1
            && let Some(c) = buf.cell_mut((area.right() - 1, area.bottom() - 1))
        {
            c.set_symbol("┘").set_style(border_style);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_track_strip(
    frame: &mut Frame,
    area: Rect,
    track: &TrackSnapshot,
    snap: &EngineSnapshot,
    theme: &Theme,
    field: MixerField,
    focused: bool,
    hit: &mut HitMap,
) {
    draw_box(frame, area, theme, focused);
    if area.width < 6 || area.height < 8 {
        return;
    }
    let inner_x = area.x + 2;
    let inner_w_u = area.width.saturating_sub(4);
    let inner_w = inner_w_u as usize;
    let name = truncate(&track.name, inner_w);
    let buf = frame.buffer_mut();
    buf.set_string(
        inner_x,
        area.y + 1,
        format!("{name:<inner_w$}"),
        Style::default()
            .fg(if focused { theme.accent } else { theme.text })
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    let kind = match track.kind {
        rb_types::TrackKind::Guitar => "GUITAR DI",
        rb_types::TrackKind::Backing => "BACKING",
    };
    buf.set_string(
        inner_x,
        area.y + 2,
        format!("{kind:<inner_w$}"),
        Style::default().fg(theme.dim).bg(theme.surface),
    );
    hit.push(
        Rect::new(inner_x, area.y + 1, inner_w_u, 2),
        HitTarget::TrackSelect(track.id),
    );
    let pan_style = focus_style(field == MixerField::Pan, theme);
    let pan_txt = pan_line(track.pan, inner_w);
    buf.set_string(inner_x, area.y + 3, pan_txt, pan_style);
    let pan_bar = Rect::new(inner_x, area.y + 3, inner_w_u, 1);
    hit.push(
        pan_bar,
        HitTarget::MixerPan {
            track: track.id,
            bar: pan_bar,
        },
    );

    let top = area.y + 4;
    let bottom = area.bottom().saturating_sub(5);
    let meter_h = bottom.saturating_sub(top);
    if meter_h >= 2 && inner_w >= 6 {
        let audible =
            snap.playing && !track.muted && !(snap.tracks.iter().any(|t| t.solo) && !track.solo);
        let gain_safe = if track.gain.is_finite() {
            track.gain.clamp(0.0, 2.0)
        } else {
            0.0
        };
        let base = if audible {
            amp_to_meter(snap.levels.output) * gain_safe.min(1.0)
        } else {
            0.0
        };
        let pan = track.pan.clamp(-1.0, 1.0);
        let left_level = base * (1.0 - pan.max(0.0) * 0.5);
        let right_level = base * (1.0 - (-pan).max(0.0) * 0.5);
        let left_cells = (left_level * meter_h as f32).round() as u16;
        let right_cells = (right_level * meter_h as f32).round() as u16;
        let fader_pos = ((gain_safe / 2.0).clamp(0.0, 1.0) * (meter_h - 1) as f32).round() as u16;
        let fader_col = area.x + 2 + (inner_w_u / 2).saturating_sub(1);
        let left_vu = inner_x;
        let right_vu = area.right().saturating_sub(3);
        let rail = Rect::new(fader_col.saturating_sub(1), top, 3.min(area.width), meter_h);
        hit.push(
            rail,
            HitTarget::MixerFader {
                track: track.id,
                rail,
            },
        );
        for row in 0..meter_h {
            let y = bottom - 1 - row;
            for (col, cells) in [(left_vu, left_cells), (right_vu, right_cells)] {
                let lit = row < cells;
                let vu_style = Style::default()
                    .fg(if lit {
                        vu_color(theme, row, meter_h)
                    } else {
                        theme.muted
                    })
                    .bg(theme.surface);
                if let Some(c) = frame.buffer_mut().cell_mut((col, y)) {
                    c.set_symbol(if lit { "█" } else { "░" })
                        .set_style(vu_style);
                }
            }
            let rail_style = if field == MixerField::Fader {
                Style::default().fg(theme.accent).bg(theme.surface)
            } else {
                Style::default().fg(theme.muted).bg(theme.surface)
            };
            if let Some(c) = frame.buffer_mut().cell_mut((fader_col, y)) {
                if row == fader_pos {
                    c.set_symbol("█")
                        .set_style(Style::default().fg(theme.accent).bg(theme.surface));
                } else {
                    c.set_symbol("│").set_style(rail_style);
                }
            }
        }
        let buf = frame.buffer_mut();
        buf.set_string(
            inner_x,
            top,
            "0",
            Style::default().fg(theme.muted).bg(theme.surface),
        );
        buf.set_string(
            fader_col.saturating_sub(1),
            top,
            "+6",
            Style::default().fg(theme.muted).bg(theme.surface),
        );
    }

    let btn_y = area.bottom().saturating_sub(4);
    let buttons = [
        (
            "M",
            track.muted,
            MixerField::Mute,
            theme.red,
            HitTarget::TrackMute(track.id),
        ),
        (
            "S",
            track.solo,
            MixerField::Solo,
            theme.yellow,
            HitTarget::TrackSolo(track.id),
        ),
        (
            "R",
            track.record_armed,
            MixerField::Rec,
            theme.red,
            HitTarget::TrackArm(track.id),
        ),
    ];
    let mut bx = inner_x;
    for (label, on, f, color, target) in buttons {
        let style = if field == f {
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else if on {
            Style::default().fg(color).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.muted)
        };
        if bx + 3 <= area.right().saturating_sub(1) {
            frame
                .buffer_mut()
                .set_string(bx, btn_y, format!(" {label} "), style);
            hit.push(Rect::new(bx, btn_y, 3, 1), target);
        }
        bx = bx.saturating_add(4);
    }
    let buf = frame.buffer_mut();
    let gain_txt = format!("{:+.1}dB", db(track.gain));
    let gain_style = focus_style(field == MixerField::Fader, theme);
    let gx = inner_x + inner_w_u.saturating_sub(gain_txt.len() as u16) / 2;
    buf.set_string(gx, area.bottom().saturating_sub(2), &gain_txt, gain_style);
    let pan_txt2 = format!("{:+.2}", track.pan);
    let px = inner_x + inner_w_u.saturating_sub(pan_txt2.len() as u16) / 2;
    buf.set_string(
        px,
        area.bottom().saturating_sub(3),
        &pan_txt2,
        Style::default().fg(theme.dim).bg(theme.surface),
    );
}

pub(super) fn focus_style(focused: bool, theme: &Theme) -> Style {
    if focused {
        Style::default()
            .fg(theme.bg)
            .bg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text).bg(theme.surface)
    }
}

pub(super) fn pan_line(pan: f32, width: usize) -> String {
    let w = width.max(5);
    let pos = (((pan.clamp(-1.0, 1.0) + 1.0) * 0.5) * (w - 1) as f32).round() as usize;
    let mut chars: Vec<char> = vec!['─'; w];
    chars[pos] = '●';
    chars.iter().collect()
}

pub(super) fn vu_color(theme: &Theme, row: u16, height: u16) -> ratatui::style::Color {
    let frac = row as f32 / height.max(1) as f32;
    if frac > 0.82 {
        theme.red
    } else if frac > 0.62 {
        theme.yellow
    } else {
        theme.green
    }
}

pub(super) fn db(amp: f32) -> f32 {
    if amp.is_finite() && amp > 1e-6 {
        20.0 * amp.log10()
    } else {
        -120.0
    }
}

pub(super) fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else if max <= 1 {
        "…".into()
    } else {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
#[path = "mixer_tests.rs"]
mod tests;
