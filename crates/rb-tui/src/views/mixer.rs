//! View 3 — Mixer: vertical channel strips for every track plus the Master bus.

use crate::theme::{Theme, amp_to_meter};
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
) {
    if area.width == 0 || area.height < 4 {
        return;
    }
    let min_strip = 15u16;
    let cap = (area.width / min_strip).max(1) as usize;
    let reserve_master = cap >= 2;
    let per_track = if reserve_master { cap - 1 } else { cap };
    let n_tracks = snap.tracks.len();
    let selected_idx = snap
        .selected_track
        .and_then(|id| snap.tracks.iter().position(|t| t.id == id))
        .unwrap_or(0);
    let offset = if n_tracks <= per_track || per_track == 0 || selected_idx < per_track {
        0
    } else {
        (selected_idx + 1 - per_track).min(n_tracks - per_track)
    };
    let shown = n_tracks.saturating_sub(offset).min(per_track);
    let total_strips = shown + usize::from(reserve_master);
    if total_strips == 0 {
        return;
    }
    let width = (area.width / total_strips as u16).max(min_strip.min(area.width));
    let mut x = area.x;
    for i in 0..shown {
        let idx = offset + i;
        let track = &snap.tracks[idx];
        let w = if i + 1 == total_strips && !reserve_master {
            area.width.saturating_sub(x - area.x)
        } else {
            width.min(area.right().saturating_sub(x))
        };
        if w < 4 {
            break;
        }
        let rect = Rect {
            x,
            y: area.y,
            width: w,
            height: area.height,
        };
        draw_track_strip(frame, rect, track, snap, theme, field, idx == selected_idx);
        x = x.saturating_add(width);
    }
    if reserve_master && x < area.right() {
        let rect = Rect {
            x,
            y: area.y,
            width: area.right().saturating_sub(x),
            height: area.height,
        };
        draw_master_strip(frame, rect, snap, theme, field);
    }
}

fn draw_box(frame: &mut Frame, area: Rect, theme: &Theme, focused: bool) {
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

    // Pan indicator row.
    let pan_style = focus_style(field == MixerField::Pan, theme);
    let pan_txt = pan_line(track.pan, inner_w);
    buf.set_string(inner_x, area.y + 3, pan_txt, pan_style);

    // Vertical fader + stereo VU meter region.
    let top = area.y + 4;
    let bottom = area.bottom().saturating_sub(5);
    let meter_h = bottom.saturating_sub(top);
    if meter_h >= 2 && inner_w >= 6 {
        let level =
            if snap.playing && !track.muted && !(snap.tracks.iter().any(|t| t.solo) && !track.solo)
            {
                amp_to_meter(snap.levels.output) * track.gain.min(1.0)
            } else {
                0.0
            };
        let vu_cells = (level * meter_h as f32).round() as u16;
        let fader_pos = ((track.gain / 2.0).clamp(0.0, 1.0) * (meter_h - 1) as f32).round() as u16;
        let fader_col = area.x + 2 + (inner_w_u / 2).saturating_sub(1);
        let left_vu = inner_x;
        let right_vu = area.right().saturating_sub(3);
        for row in 0..meter_h {
            let y = bottom - 1 - row;
            let lit = row < vu_cells;
            let vu_style = Style::default()
                .fg(if lit {
                    vu_color(theme, row, meter_h)
                } else {
                    theme.muted
                })
                .bg(theme.surface);
            if let Some(c) = frame.buffer_mut().cell_mut((left_vu, y)) {
                c.set_symbol(if lit { "█" } else { "░" })
                    .set_style(vu_style);
            }
            if let Some(c) = frame.buffer_mut().cell_mut((right_vu, y)) {
                c.set_symbol(if lit { "█" } else { "░" })
                    .set_style(vu_style);
            }
            // Fader rail + thumb.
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
        // Scale ticks labels.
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

    // M / S / R buttons.
    let btn_y = area.bottom().saturating_sub(4);
    let buttons = [
        ("M", track.muted, MixerField::Mute, theme.red),
        ("S", track.solo, MixerField::Solo, theme.yellow),
        ("R", track.record_armed, MixerField::Rec, theme.red),
    ];
    let mut bx = inner_x;
    for (label, on, f, color) in buttons {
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
        if bx + 2 <= area.right().saturating_sub(1) {
            frame
                .buffer_mut()
                .set_string(bx, btn_y, format!(" {label} "), style);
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

fn draw_master_strip(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    field: MixerField,
) {
    draw_box(frame, area, theme, field == MixerField::Master);
    if area.width < 6 || area.height < 8 {
        return;
    }
    let inner_x = area.x + 2;
    let inner_w_u = area.width.saturating_sub(4);
    let inner_w = inner_w_u as usize;
    let buf = frame.buffer_mut();
    buf.set_string(
        inner_x,
        area.y + 1,
        format!("{:<inner_w$}", truncate("MASTER", inner_w)),
        Style::default()
            .fg(theme.amber)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    buf.set_string(
        inner_x,
        area.y + 2,
        format!("{:<inner_w$}", "STEREO OUT"),
        Style::default().fg(theme.dim).bg(theme.surface),
    );
    let top = area.y + 4;
    let bottom = area.bottom().saturating_sub(5);
    let meter_h = bottom.saturating_sub(top);
    if meter_h >= 2 && inner_w >= 6 {
        let level = amp_to_meter(snap.levels.output);
        let cells = (level * meter_h as f32).round() as u16;
        let fader_pos =
            (snap.rig.master_output.clamp(0.0, 1.0) * (meter_h - 1) as f32).round() as u16;
        let fader_col = area.x + 2 + (inner_w_u / 2).saturating_sub(1);
        let left_vu = inner_x;
        let right_vu = area.right().saturating_sub(3);
        for row in 0..meter_h {
            let y = bottom - 1 - row;
            let lit = row < cells;
            let vu_style = Style::default()
                .fg(if lit {
                    vu_color(theme, row, meter_h)
                } else {
                    theme.muted
                })
                .bg(theme.surface);
            if let Some(c) = frame.buffer_mut().cell_mut((left_vu, y)) {
                c.set_symbol(if lit { "█" } else { "░" })
                    .set_style(vu_style);
            }
            if let Some(c) = frame.buffer_mut().cell_mut((right_vu, y)) {
                c.set_symbol(if lit { "█" } else { "░" })
                    .set_style(vu_style);
            }
            if let Some(c) = frame.buffer_mut().cell_mut((fader_col, y)) {
                if row == fader_pos {
                    c.set_symbol("█")
                        .set_style(Style::default().fg(theme.accent).bg(theme.surface));
                } else {
                    let st = if field == MixerField::Master {
                        Style::default().fg(theme.accent).bg(theme.surface)
                    } else {
                        Style::default().fg(theme.muted).bg(theme.surface)
                    };
                    c.set_symbol("│").set_style(st);
                }
            }
        }
    }
    let buf = frame.buffer_mut();
    let lim_style = if snap.levels.limiter_gr_db < -0.05 {
        Style::default().fg(theme.red).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.green)
    };
    let lim_txt = format!("LIM {:+.1}dB", snap.levels.limiter_gr_db);
    let lx = inner_x + inner_w_u.saturating_sub(lim_txt.len() as u16) / 2;
    buf.set_string(lx, area.bottom().saturating_sub(4), lim_txt, lim_style);
    let out_txt = format!("OUT {:+.1}dB", db(snap.rig.master_output));
    let ox = inner_x + inner_w_u.saturating_sub(out_txt.len() as u16) / 2;
    buf.set_string(
        ox,
        area.bottom().saturating_sub(2),
        out_txt,
        focus_style(field == MixerField::Master, theme),
    );
    let w_txt = format!("WIDTH {:.2}", snap.rig.master_width);
    let wx = inner_x + inner_w_u.saturating_sub(w_txt.len() as u16) / 2;
    buf.set_string(
        wx,
        area.bottom().saturating_sub(3),
        w_txt,
        Style::default().fg(theme.dim).bg(theme.surface),
    );
}

fn focus_style(focused: bool, theme: &Theme) -> Style {
    if focused {
        Style::default()
            .fg(theme.bg)
            .bg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text).bg(theme.surface)
    }
}

fn pan_line(pan: f32, width: usize) -> String {
    let w = width.max(5);
    let pos = (((pan.clamp(-1.0, 1.0) + 1.0) * 0.5) * (w - 1) as f32).round() as usize;
    let mut chars: Vec<char> = vec!['─'; w];
    chars[pos] = '●';
    chars.iter().collect()
}

fn vu_color(theme: &Theme, row: u16, height: u16) -> ratatui::style::Color {
    let frac = row as f32 / height.max(1) as f32;
    if frac > 0.82 {
        theme.red
    } else if frac > 0.62 {
        theme.yellow
    } else {
        theme.green
    }
}

fn db(amp: f32) -> f32 {
    if amp.is_finite() && amp > 1e-6 {
        20.0 * amp.log10()
    } else {
        -120.0
    }
}

fn truncate(s: &str, max: usize) -> String {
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
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn mixer_renders_headless_without_panic() {
        let snap = EngineSnapshot {
            tracks: vec![TrackSnapshot {
                id: rb_types::TrackId::new(1),
                name: "Guitar DI".into(),
                kind: rb_types::TrackKind::Guitar,
                muted: false,
                solo: false,
                record_armed: true,
                gain: 1.0,
                pan: 0.0,
                start_tick: 0,
                length_ticks: 0,
                frames: 48_000,
                generation: rb_types::Generation::new(1),
                peaks: vec![],
                playing: false,
            }],
            ..EngineSnapshot::default()
        };
        let backend = TestBackend::new(100, 30);
        let mut term = Terminal::new(backend).unwrap();
        let theme = Theme::rust();
        term.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 100, 30),
                &snap,
                &theme,
                MixerField::Fader,
            )
        })
        .unwrap();
    }

    #[test]
    fn field_cycle_is_closed() {
        let mut f = MixerField::Fader;
        for _ in 0..6 {
            f = f.next();
        }
        assert_eq!(f, MixerField::Fader);
        assert_eq!(f.prev(), MixerField::Master);
    }
}
