//! Studio stompbox rail: only active pedals (max 6) + `[+ ADD]`, joined by
//! `─▸` connectors. Each tile is rendered with `HardwareGraphics` when
//! available and registered in the hit map for click-to-toggle bypass.

use crate::graphics::HardwareGraphics;
use crate::hit::{HitMap, HitTarget};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use rb_types::{EngineSnapshot, PedalId, StageId};

pub(crate) fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_stage: StageId,
    mut graphics: Option<&mut HardwareGraphics>,
    hit: &mut HitMap,
) {
    frame
        .buffer_mut()
        .set_style(area, Style::default().bg(theme.surface));
    if area.height < 3 || area.width < 24 {
        return;
    }
    let buf = frame.buffer_mut();
    buf.set_string(
        area.x + 1,
        area.y,
        "STOMPBOXES",
        Style::default()
            .fg(theme.accent)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    let selected_txt = match selected_stage {
        StageId::Pedal(id) => {
            let active = snap
                .rig
                .chain
                .slot(selected_stage)
                .is_some_and(|s| !s.bypassed);
            format!(
                "  selected: {} [{}]  click tile to bypass · [ ] reorder · D bypass · A add",
                id.name(),
                if active { "ON" } else { "BYP" }
            )
        }
        StageId::Amp => "  selected: AMP  (click amp to pick)".into(),
        StageId::Cab => "  selected: CAB  (click cab to pick)".into(),
    };
    let sx = area.x + 1 + 11;
    if sx + 2 < area.right() {
        buf.set_string(
            sx,
            area.y,
            truncate(&selected_txt, area.right().saturating_sub(sx + 1) as usize),
            Style::default().fg(theme.dim).bg(theme.surface),
        );
    }
    let rail_y = area.y + 1;
    let rail_h = area.height.saturating_sub(1);
    let params_line_y = area.bottom().saturating_sub(1);
    let show_params = rail_h >= 6;
    let tile_h = if show_params {
        rail_h.saturating_sub(1)
    } else {
        rail_h
    };

    let active_pedals: Vec<(PedalId, &rb_types::ChainSlot)> = snap
        .rig
        .chain
        .slots
        .iter()
        .filter_map(|slot| match slot.stage {
            StageId::Pedal(id) if !slot.bypassed => Some((id, slot)),
            _ => None,
        })
        .collect();
    let total_active = active_pedals.len();
    let max_visible = if area.width >= 140 {
        6
    } else if area.width >= 100 {
        5
    } else {
        4
    };
    let visible_count = total_active.min(max_visible);
    let mut start = 0usize;
    if let StageId::Pedal(sel) = selected_stage
        && let Some(pos) = active_pedals.iter().position(|(id, _)| *id == sel)
        && visible_count > 0
        && pos >= visible_count
    {
        start = (pos + 1 - visible_count).min(total_active - visible_count);
    }
    let visible = &active_pedals[start..(start + visible_count).min(total_active)];
    let hidden = total_active.saturating_sub(visible.len());
    let tiles = visible.len() + 1; // + ADD tile

    if total_active == 0 && area.width > 48 {
        let msg = "  no active pedals — press A or click [+ ADD]";
        let mx = area.x + 1 + 11;
        let max_w = area.right().saturating_sub(mx + 1) as usize;
        let cleared = " ".repeat(max_w);
        frame.buffer_mut().set_string(
            mx,
            area.y,
            &cleared,
            Style::default().fg(theme.dim).bg(theme.surface),
        );
        frame.buffer_mut().set_string(
            mx,
            area.y,
            truncate(msg, max_w),
            Style::default().fg(theme.dim).bg(theme.surface),
        );
    }

    let connector_w = 2u16;
    let gaps = (tiles.saturating_sub(1)) as u16 * connector_w;
    let avail = area.width.saturating_sub(gaps);
    let tile_w = (avail / tiles as u16).clamp(6, 22);
    let total_w = tile_w * tiles as u16 + gaps;
    let start_x = area.x + area.width.saturating_sub(total_w) / 2;
    let mut x = start_x;
    for (idx, (id, slot)) in visible.iter().copied().enumerate() {
        if x + 4 > area.right() {
            break;
        }
        let w = tile_w.min(area.right().saturating_sub(x));
        let rect = Rect {
            x,
            y: rail_y,
            width: w,
            height: tile_h,
        };
        let stage = StageId::Pedal(id);
        let active = !slot.bypassed;
        let selected = selected_stage == stage;
        hit.push(rect, HitTarget::PedalToggle(id));
        if let Some(g) = graphics.as_deref_mut() {
            draw_pedal_tile_frame(frame.buffer_mut(), rect, selected, theme);
            let inner = Rect {
                x: rect.x + 1,
                y: rect.y + 1,
                width: rect.width.saturating_sub(2),
                height: rect.height.saturating_sub(2),
            };
            g.draw_pedal(frame, inner, id, active, &slot.params, selected, theme);
        } else {
            draw_pedal_tile(
                frame.buffer_mut(),
                rect,
                id,
                active,
                selected,
                Some(slot),
                theme,
            );
        }
        let _ = idx;
        x = x.saturating_add(tile_w);
        // Every visible pedal is followed by either the next pedal or ADD.
        draw_connector(frame.buffer_mut(), x, rail_y + tile_h / 2, theme);
        x = x.saturating_add(connector_w);
    }
    if x + 4 <= area.right() || visible.is_empty() {
        if visible.is_empty() {
            x = start_x;
        }
        let w = tile_w.min(area.right().saturating_sub(x));
        if w >= 5 && tile_h >= 2 {
            let rect = Rect {
                x,
                y: rail_y,
                width: w,
                height: tile_h,
            };
            hit.push(rect, HitTarget::OpenAddPedal);
            draw_add_tile(frame.buffer_mut(), rect, hidden, theme);
        }
    }
    if show_params
        && let StageId::Pedal(id) = selected_stage
        && let Some(slot) = snap.rig.chain.slot(selected_stage)
    {
        let specs = id.params();
        let parts: Vec<String> = specs
            .iter()
            .enumerate()
            .map(|(i, sp)| {
                format!(
                    "{}:{:.2}",
                    sp.label,
                    slot.params.get(i).copied().unwrap_or(0.0)
                )
            })
            .collect();
        let txt = format!("{:<14} {}", id.short_name(), parts.join("  "));
        frame.buffer_mut().set_string(
            area.x + 1,
            params_line_y,
            truncate(&txt, area.width.saturating_sub(2) as usize),
            Style::default().fg(theme.amber).bg(theme.surface),
        );
    }
}

fn draw_connector(buf: &mut ratatui::buffer::Buffer, x: u16, y: u16, theme: &Theme) {
    let style = Style::default().fg(theme.accent).bg(theme.surface);
    if let Some(c) = buf.cell_mut((x, y)) {
        c.set_symbol("─").set_style(style);
    }
    if let Some(c) = buf.cell_mut((x + 1, y)) {
        c.set_symbol("▸").set_style(style);
    }
}

fn draw_add_tile(buf: &mut ratatui::buffer::Buffer, area: Rect, hidden: usize, theme: &Theme) {
    if area.width < 4 || area.height < 2 {
        return;
    }
    let bg = theme.surface2;
    draw_tile_box(buf, area, false, bg, theme);
    let label = if hidden > 0 {
        format!("+ ADD (+{hidden})")
    } else {
        "+ ADD".to_owned()
    };
    let inner_w = area.width.saturating_sub(2) as usize;
    let shown = truncate(&label, inner_w);
    let lx = area.x + 1 + (inner_w.saturating_sub(shown.chars().count())) as u16 / 2;
    let ly = area.y + area.height / 2;
    buf.set_string(
        lx.min(area.right().saturating_sub(2)),
        ly,
        shown,
        Style::default()
            .fg(theme.accent)
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    );
    if area.height >= 4 {
        let hint = "[A]";
        let hx = area.x + 1 + inner_w.saturating_sub(3) as u16 / 2;
        buf.set_string(
            hx.min(area.right().saturating_sub(2)),
            area.bottom().saturating_sub(2),
            truncate(hint, inner_w),
            Style::default().fg(theme.dim).bg(bg),
        );
    }
}

fn draw_tile_box(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    selected: bool,
    bg: ratatui::style::Color,
    theme: &Theme,
) {
    if area.width < 3 || area.height < 2 {
        return;
    }
    let border_style = if selected {
        Style::default().fg(theme.accent).bg(bg)
    } else {
        Style::default().fg(theme.border).bg(bg)
    };
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_style(Style::default().bg(bg));
            }
        }
    }
    for x in area.left()..area.right() {
        if let Some(c) = buf.cell_mut((x, area.top())) {
            c.set_symbol("─").set_style(border_style);
        }
        if let Some(c) = buf.cell_mut((x, area.bottom() - 1)) {
            c.set_symbol("─").set_style(border_style);
        }
    }
    for y in area.top()..area.bottom() {
        if let Some(c) = buf.cell_mut((area.left(), y)) {
            c.set_symbol("│").set_style(border_style);
        }
        if let Some(c) = buf.cell_mut((area.right() - 1, y)) {
            c.set_symbol("│").set_style(border_style);
        }
    }
    if let Some(c) = buf.cell_mut((area.left(), area.top())) {
        c.set_symbol("┌").set_style(border_style);
    }
    if let Some(c) = buf.cell_mut((area.right() - 1, area.top())) {
        c.set_symbol("┐").set_style(border_style);
    }
    if let Some(c) = buf.cell_mut((area.left(), area.bottom() - 1)) {
        c.set_symbol("└").set_style(border_style);
    }
    if let Some(c) = buf.cell_mut((area.right() - 1, area.bottom() - 1)) {
        c.set_symbol("┘").set_style(border_style);
    }
}

fn draw_pedal_tile_frame(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    selected: bool,
    theme: &Theme,
) {
    let bg = if selected {
        theme.surface2
    } else {
        theme.surface
    };
    draw_tile_box(buf, area, selected, bg, theme);
}

fn draw_pedal_tile(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    id: PedalId,
    active: bool,
    selected: bool,
    slot: Option<&rb_types::ChainSlot>,
    theme: &Theme,
) {
    draw_pedal_tile_frame(buf, area, selected, theme);
    if area.width < 3 || area.height < 2 {
        return;
    }
    let bg = if selected {
        theme.surface2
    } else {
        theme.surface
    };
    let led_style = if active {
        Style::default()
            .fg(theme.green)
            .bg(bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.muted).bg(bg)
    };
    buf.set_string(
        area.x + 1,
        area.y + 1,
        if active { "●" } else { "○" },
        led_style,
    );
    let name_style = if selected {
        Style::default()
            .fg(theme.accent)
            .bg(bg)
            .add_modifier(Modifier::BOLD)
    } else if active {
        Style::default().fg(theme.text).bg(bg)
    } else {
        Style::default().fg(theme.muted).bg(bg)
    };
    let name_w = area.width.saturating_sub(3) as usize;
    if area.height >= 3 && name_w > 0 {
        buf.set_string(
            area.x + 2,
            area.y + 1,
            truncate(id.short_name(), name_w),
            name_style,
        );
    }
    if area.height >= 4 && name_w > 0 {
        let summary = match slot {
            Some(s) => {
                let p = id.params();
                let mut s_txt = String::new();
                for (i, _) in p.iter().take(2).enumerate() {
                    s_txt.push_str(&format!("{:.1} ", s.params.get(i).copied().unwrap_or(0.0)));
                }
                s_txt.trim_end().to_owned()
            }
            None => "-".into(),
        };
        buf.set_string(
            area.x + 2,
            area.y + 2,
            truncate(&summary, name_w),
            Style::default().fg(theme.dim).bg(bg),
        );
    }
}

fn truncate(s: &str, max: usize) -> String {
    let max = max.max(1);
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
