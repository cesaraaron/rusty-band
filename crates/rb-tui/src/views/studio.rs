//! View 1 — Studio: multitrack timeline with waveforms + M/S/R, the amp/cab
//! hardware pair at matched height, and a compact stompbox rail.

use crate::theme::Theme;
use crate::widgets::hardware::{HardwareFocus, HardwareGraphics, render_pair_with};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use rb_types::{EngineSnapshot, PedalId, RigConfig, StageId, TrackSnapshot};

#[allow(clippy::too_many_arguments)]
pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_stage: StageId,
    hardware_focus: HardwareFocus,
    selected_knob: usize,
    mut graphics: Option<&mut HardwareGraphics>,
) {
    if area.height < 10 || area.width < 24 {
        return;
    }
    let h = area.height;
    let timeline_h = ((h * 40) / 100).clamp(6, h.saturating_sub(10));
    let hardware_h = ((h * 34) / 100).clamp(7, h.saturating_sub(timeline_h + 6));
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(timeline_h),
            Constraint::Length(hardware_h),
            Constraint::Min(5),
        ])
        .split(area);
    render_timeline(frame, chunks[0], snap, theme);
    render_hardware(
        frame,
        chunks[1],
        snap,
        theme,
        hardware_focus,
        selected_knob,
        graphics.as_deref_mut(),
    );
    render_pedal_rail(frame, chunks[2], snap, theme, selected_stage, graphics);
}

#[allow(clippy::too_many_arguments)]
fn render_hardware(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    focus: HardwareFocus,
    selected_knob: usize,
    graphics: Option<&mut HardwareGraphics>,
) {
    fill(frame, area, Style::default().bg(theme.bg));
    // Reserve a compact caption row at the bottom of the hardware region.
    let pair_area = Rect {
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height.saturating_sub(1),
    };
    render_pair_with(
        frame,
        pair_area,
        &snap.rig,
        theme,
        focus,
        selected_knob,
        graphics,
    );
    let caption = format!(
        " {} / {}   [B] focus: {}   ←/→ knob   ↑/↓ or +/- value   1 Studio · 2 Rig Focus · 3 Mixer",
        snap.rig.amp.name(),
        snap.rig.cab.name(),
        match focus {
            HardwareFocus::Amp => "AMP",
            HardwareFocus::Cab => "CAB",
        }
    );
    frame.buffer_mut().set_string(
        area.x + 1,
        area.bottom().saturating_sub(1),
        truncate(&caption, area.width.saturating_sub(2) as usize),
        Style::default().fg(theme.dim).bg(theme.bg),
    );
}

fn render_timeline(frame: &mut Frame, area: Rect, snap: &EngineSnapshot, theme: &Theme) {
    fill(frame, area, Style::default().bg(theme.surface));
    if area.height < 3 || area.width < 12 {
        return;
    }
    let header_w = 22u16.min(area.width / 3).max(10);
    let lane_x = area.x + header_w;
    let lane_w = area.width.saturating_sub(header_w);
    let total_ticks = timeline_span(snap);
    // Ruler row.
    let buf = frame.buffer_mut();
    buf.set_string(
        area.x + 1,
        area.y,
        "TIMELINE",
        Style::default()
            .fg(theme.accent)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    draw_ruler(buf, lane_x, area.y, lane_w, total_ticks, snap, theme);
    // Loop region highlight across lane.
    if snap.loop_enabled && snap.loop_end_tick > snap.loop_start_tick {
        let x1 = lane_x + tick_to_x(snap.loop_start_tick, total_ticks, lane_w);
        let x2 = lane_x + tick_to_x(snap.loop_end_tick, total_ticks, lane_w);
        let loop_style = Style::default().bg(theme.surface2).fg(theme.dim);
        for y in area.y + 1..area.bottom() {
            for x in x1..x2.min(lane_x + lane_w) {
                if let Some(c) = buf.cell_mut((x, y)) {
                    c.set_style(loop_style);
                }
            }
        }
    }
    let lanes_top = area.y + 1;
    let lanes_h = area.height.saturating_sub(1);
    let row_h = 3u16;
    let max_rows = (lanes_h / row_h).max(1) as usize;
    let selected_idx = snap
        .selected_track
        .and_then(|id| snap.tracks.iter().position(|t| t.id == id))
        .unwrap_or(0);
    let offset = selected_idx.saturating_sub(max_rows.saturating_sub(1));
    if snap.tracks.is_empty() {
        let buf = frame.buffer_mut();
        buf.set_string(
            lane_x + 2,
            lanes_top + 1,
            "No tracks — press I to import a backing track or R to record",
            Style::default().fg(theme.dim).bg(theme.surface),
        );
        return;
    }
    for (row, track) in snap.tracks.iter().skip(offset).take(max_rows).enumerate() {
        let y = lanes_top + row as u16 * row_h;
        let selected = offset + row == selected_idx;
        draw_track_header(
            frame.buffer_mut(),
            Rect {
                x: area.x,
                y,
                width: header_w,
                height: row_h.min(area.bottom().saturating_sub(y)),
            },
            track,
            theme,
            selected,
        );
        draw_lane(
            frame.buffer_mut(),
            lane_x,
            y,
            lane_w,
            row_h.min(area.bottom().saturating_sub(y)),
            track,
            total_ticks,
            theme,
            snap,
        );
    }
    // Playhead line on top.
    let px = lane_x + tick_to_x(snap.playhead_tick, total_ticks, lane_w);
    if px < lane_x + lane_w {
        let style = Style::default().fg(theme.accent).bg(theme.accent);
        for y in area.y..area.bottom() {
            if let Some(c) = frame.buffer_mut().cell_mut((px, y)) {
                c.set_symbol(if y == area.y { "▼" } else { "│" })
                    .set_style(Style::default().fg(theme.accent).bg(theme.bg));
            }
        }
        let _ = style;
    }
}

fn draw_ruler(
    buf: &mut ratatui::buffer::Buffer,
    lane_x: u16,
    y: u16,
    lane_w: u16,
    total_ticks: u64,
    snap: &EngineSnapshot,
    theme: &Theme,
) {
    let style = Style::default().fg(theme.dim).bg(theme.surface);
    let beats = 4u64;
    let beat_ticks = rb_types::PPQ as u64 * beats;
    let mut tick = 0u64;
    while tick <= total_ticks {
        let x = lane_x + tick_to_x(tick, total_ticks, lane_w);
        if x < lane_x + lane_w {
            for yy in y..y.saturating_add(1) {
                if let Some(c) = buf.cell_mut((x, yy)) {
                    c.set_symbol("┤").set_style(style);
                }
            }
            if tick == 0 {
                buf.set_string(
                    x.saturating_add(1).min(lane_x + lane_w.saturating_sub(1)),
                    y,
                    format!("{}", snap.bpm),
                    Style::default().fg(theme.muted).bg(theme.surface),
                );
            }
        }
        tick += beat_ticks;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_lane(
    buf: &mut ratatui::buffer::Buffer,
    lane_x: u16,
    y: u16,
    lane_w: u16,
    row_h: u16,
    track: &TrackSnapshot,
    total_ticks: u64,
    theme: &Theme,
    snap: &EngineSnapshot,
) {
    if row_h == 0 {
        return;
    }
    let audible = !track.muted && !(snap.tracks.iter().any(|t| t.solo) && !track.solo);
    let base = Style::default().bg(theme.surface);
    let wave_color = if !audible {
        theme.muted
    } else if snap.selected_track == Some(track.id) {
        theme.accent
    } else {
        theme.green
    };
    // Baseline separation.
    for x in lane_x..lane_x + lane_w {
        if let Some(c) = buf.cell_mut((x, y + row_h - 1)) {
            c.set_symbol("─")
                .set_style(Style::default().fg(theme.border).bg(theme.surface));
        }
    }
    if track.peaks.is_empty() || track.length_ticks == 0 {
        if row_h >= 2 {
            let msg = if track.kind == rb_types::TrackKind::Guitar {
                "··· arm + press R to record dry DI ···"
            } else {
                "··· empty track ···"
            };
            let x = lane_x + 2;
            if x + 4 < lane_x + lane_w {
                buf.set_string(
                    x,
                    y,
                    truncate(msg, lane_w.saturating_sub(4) as usize),
                    Style::default().fg(theme.muted).bg(theme.surface),
                );
            }
        }
        return;
    }
    let start_frac = tick_to_x(track.start_tick, total_ticks, lane_w);
    let end_frac = tick_to_x(track.start_tick + track.length_ticks, total_ticks, lane_w);
    let x0 = lane_x + start_frac;
    let x1 = (lane_x + end_frac).min(lane_x + lane_w);
    if x1 <= x0 {
        return;
    }
    let mid_y = y + row_h.saturating_sub(1) / 2;
    let buckets = track.peaks.len();
    let width = (x1 - x0).max(1);
    for x in x0..x1 {
        let rel = (x - x0) as f32 / width as f32;
        let b = ((rel * buckets as f32) as usize).min(buckets - 1);
        let peak = track.peaks[b];
        let amp = peak.max.abs().max(peak.min.abs()).clamp(0.0, 1.0);
        let level = (amp.sqrt() * 3.9).round().clamp(0.0, 4.0) as usize;
        let sym = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"][level.min(8)];
        let style = Style::default().fg(wave_color).bg(theme.surface);
        if let Some(c) = buf.cell_mut((x, mid_y)) {
            c.set_symbol(sym).set_style(style);
        }
        if row_h >= 3 && amp > 0.35 {
            let upper = if amp > 0.75 { "▄" } else { "▂" };
            if mid_y > y
                && let Some(c) = buf.cell_mut((x, mid_y - 1))
            {
                c.set_symbol(upper).set_style(style);
            }
            if mid_y + 1 < y + row_h - 1
                && let Some(c) = buf.cell_mut((x, mid_y + 1))
            {
                c.set_symbol("▄").set_style(style);
            }
        }
    }
    let _ = base;
}

fn draw_track_header(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    track: &TrackSnapshot,
    theme: &Theme,
    selected: bool,
) {
    let bg = if selected {
        theme.surface2
    } else {
        theme.surface
    };
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_style(Style::default().bg(bg));
            }
        }
    }
    let style = Style::default()
        .fg(if selected { theme.accent } else { theme.text })
        .bg(bg)
        .add_modifier(if selected {
            Modifier::BOLD
        } else {
            Modifier::empty()
        });
    let kind = match track.kind {
        rb_types::TrackKind::Guitar => "DI",
        rb_types::TrackKind::Backing => "BG",
    };
    buf.set_string(
        area.x + 1,
        area.y,
        truncate(&format!("[{kind}] {}", track.name), area.width as usize - 2),
        style,
    );
    if area.height >= 2 {
        let btn = |on: bool| {
            if on {
                Style::default()
                    .fg(theme.bg)
                    .bg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.dim).bg(bg)
            }
        };
        let mut x = area.x + 1;
        for (label, on) in [
            ("M", track.muted),
            ("S", track.solo),
            ("R", track.record_armed),
        ] {
            buf.set_string(x, area.y + 1, format!(" {label} "), btn(on));
            x += 4;
        }
        buf.set_string(
            x + 1,
            area.y + 1,
            format!("{:+.1}dB", db(track.gain)),
            Style::default().fg(theme.dim).bg(bg),
        );
    }
}

fn render_pedal_rail(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_stage: StageId,
    mut graphics: Option<&mut HardwareGraphics>,
) {
    fill(frame, area, Style::default().bg(theme.surface));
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
                "  selected: {} [{}]  [ ] reorder · D bypass · A add",
                id.name(),
                if active { "ON" } else { "BYP" }
            )
        }
        StageId::Amp => "  selected: AMP  (B toggles hardware focus)".into(),
        StageId::Cab => "  selected: CAB  (B toggles hardware focus)".into(),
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
    let n = PedalId::ALL.len() as u16;
    let tile_w = (area.width / n).max(6);
    let params_line_y = area.bottom().saturating_sub(1);
    let show_params = rail_h >= 6;
    let tile_h = if show_params {
        rail_h.saturating_sub(1)
    } else {
        rail_h
    };
    let mut x = area.x;
    for id in PedalId::ALL {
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
        let slot = snap.rig.chain.slot(stage);
        let active = slot.is_some_and(|s| !s.bypassed);
        let selected = selected_stage == stage;
        if let Some(g) = graphics.as_deref_mut() {
            draw_pedal_tile_frame(frame.buffer_mut(), rect, selected, theme);
            let inner = Rect {
                x: rect.x + 1,
                y: rect.y + 1,
                width: rect.width.saturating_sub(2),
                height: rect.height.saturating_sub(2),
            };
            let params = slot
                .map(|s| s.params)
                .unwrap_or_else(|| id.default_params());
            g.render_pedal_image(frame, inner, id, active, &params, selected);
        } else {
            draw_pedal_tile(frame.buffer_mut(), rect, id, active, selected, slot, theme);
        }
        x = x.saturating_add(tile_w);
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
    let _ = RigConfig::default;
}

fn draw_pedal_tile_frame(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    selected: bool,
    theme: &Theme,
) {
    if area.width < 3 || area.height < 2 {
        return;
    }
    let border_style = if selected {
        Style::default().fg(theme.accent).bg(theme.surface)
    } else {
        Style::default().fg(theme.border).bg(theme.surface)
    };
    let bg = if selected {
        theme.surface2
    } else {
        theme.surface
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
    // LED + short name.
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

fn timeline_span(snap: &EngineSnapshot) -> u64 {
    let mut end = rb_types::PPQ as u64 * 4;
    if snap.loop_enabled {
        end = end.max(snap.loop_end_tick);
    }
    for t in &snap.tracks {
        end = end.max(t.start_tick + t.length_ticks);
    }
    end.max(snap.playhead_tick + rb_types::PPQ as u64).max(1)
}

fn tick_to_x(tick: u64, total: u64, width: u16) -> u16 {
    if total == 0 || width == 0 {
        return 0;
    }
    let frac = (tick as f64 / total as f64).clamp(0.0, 1.0);
    (frac * width.saturating_sub(1) as f64).round() as u16
}

fn fill(frame: &mut Frame, area: Rect, style: Style) {
    frame.buffer_mut().set_style(area, style);
}

fn db(v: f32) -> f32 {
    if v.is_finite() && v > 1e-6 {
        20.0 * v.log10()
    } else {
        -120.0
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
