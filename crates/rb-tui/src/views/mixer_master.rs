//! Master bus strip for the Mixer view (stereo VU, fader, limiter GR, width).

use super::mixer::{MixerField, db, draw_box, focus_style, pan_line, truncate, vu_color};
use crate::hit::{HitMap, HitTarget};
use crate::theme::{Theme, amp_to_meter, meter_bar};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use rb_types::EngineSnapshot;

pub(super) fn draw_master_strip(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    field: MixerField,
    hit: &mut HitMap,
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
        let base = amp_to_meter(snap.levels.output);
        let cells = (base * meter_h as f32).round() as u16;
        let master_out = snap.rig.master_output.clamp(0.0, 1.0);
        let fader_pos = (master_out * (meter_h - 1) as f32).round() as u16;
        let fader_col = area.x + 2 + (inner_w_u / 2).saturating_sub(1);
        let left_vu = inner_x;
        let right_vu = area.right().saturating_sub(3);
        let rail = Rect::new(fader_col.saturating_sub(1), top, 3.min(area.width), meter_h);
        hit.push(rail, HitTarget::MasterOutput { rail });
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
    let gr = snap.levels.limiter_gr_db;
    let lim_style = if gr < -0.05 {
        Style::default().fg(theme.red).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.green)
    };
    let gr_frac = ((-gr) / 12.0).clamp(0.0, 1.0);
    let gr_bar = meter_bar(gr_frac, inner_w.saturating_sub(7).clamp(2, 6));
    let lim_txt = format!("GR{gr_bar} {gr:+.1}");
    let lx = inner_x + inner_w_u.saturating_sub(lim_txt.len() as u16) / 2;
    buf.set_string(lx, area.bottom().saturating_sub(4), &lim_txt, lim_style);

    // WIDTH clickable/draggable bar.
    let width = snap.rig.master_width.clamp(0.0, 1.5);
    let width_frac = (width / 1.5).clamp(0.0, 1.0);
    let bar_w = inner_w.saturating_sub(7).max(2);
    let wbar = pan_line(width_frac * 2.0 - 1.0, bar_w);
    let w_txt = format!("W {:.2} {}", width, wbar);
    let width_row = area.bottom().saturating_sub(3);
    let width_bar = Rect::new(inner_x, width_row, inner_w_u, 1);
    hit.push(width_bar, HitTarget::MasterWidth { bar: width_bar });
    buf.set_string(
        inner_x,
        width_row,
        truncate(&w_txt, inner_w),
        Style::default().fg(theme.dim).bg(theme.surface),
    );
    let out_txt = format!("OUT {:+.1}dB", db(snap.rig.master_output));
    let ox = inner_x + inner_w_u.saturating_sub(out_txt.len() as u16) / 2;
    buf.set_string(
        ox,
        area.bottom().saturating_sub(2),
        out_txt,
        focus_style(field == MixerField::Master, theme),
    );
}
