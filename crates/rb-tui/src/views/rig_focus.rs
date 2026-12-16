//! View 2 — Rig Focus: interactive signal-flow editor above and enlarged
//! Amp/Cab hardware pair below with clickable/draggable control strips.
//! Pedal cards expose clickable `[◀]`/`[▶]` move buttons and body toggles.

use crate::graphics::HardwareGraphics;
use crate::hit::{HitMap, HitTarget};
use crate::theme::Theme;
use crate::views::rig_flow;
use crate::widgets::hardware::{HardwareFocus, render_pair_hit};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use rb_types::{EngineSnapshot, PedalId, StageId};

#[allow(clippy::too_many_arguments)]
pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_stage: StageId,
    hardware_focus: HardwareFocus,
    selected_knob: usize,
    selected_cab_field: usize,
    selected_param: usize,
    graphics: Option<&mut HardwareGraphics>,
    hit: &mut HitMap,
) {
    if area.height < 10 || area.width < 24 {
        return;
    }
    frame
        .buffer_mut()
        .set_style(area, Style::default().bg(theme.bg));
    let flow_h = if area.height >= 26 {
        8
    } else if area.height >= 18 {
        7
    } else {
        5
    };
    let detail_h = 3u16.min(area.height / 4).max(2);
    let hw_h = area.height.saturating_sub(flow_h + detail_h);
    render_flow(
        frame,
        Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: flow_h,
        },
        snap,
        theme,
        selected_stage,
        hit,
    );
    let hw = Rect {
        x: area.x,
        y: area.y + flow_h,
        width: area.width,
        height: hw_h,
    };
    if hw.height >= 4 {
        let _ = render_pair_hit(
            frame,
            hw,
            &snap.rig,
            theme,
            hardware_focus,
            selected_knob,
            selected_cab_field,
            graphics,
            hit,
        );
    }
    render_detail(
        frame,
        Rect {
            x: area.x,
            y: area.y + area.height.saturating_sub(detail_h),
            width: area.width,
            height: detail_h,
        },
        snap,
        theme,
        selected_stage,
        hardware_focus,
        selected_knob,
        selected_cab_field,
        selected_param,
        hit,
    );
}

fn render_flow(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_stage: StageId,
    hit: &mut HitMap,
) {
    rig_flow::render(frame, area, snap, theme, selected_stage, hit);
}

#[allow(clippy::too_many_arguments)]
fn render_detail(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_stage: StageId,
    focus: HardwareFocus,
    selected_knob: usize,
    selected_cab_field: usize,
    selected_param: usize,
    hit: &mut HitMap,
) {
    let buf = frame.buffer_mut();
    buf.set_style(area, Style::default().bg(theme.bg));
    if area.height == 0 || area.width < 16 {
        return;
    }
    match selected_stage {
        StageId::Pedal(id) => {
            render_pedal_detail(frame, area, snap, theme, id, selected_param, hit)
        }
        StageId::Amp => render_amp_detail(frame, area, snap, theme, selected_knob),
        StageId::Cab => render_cab_detail(frame, area, snap, theme, selected_cab_field),
    }
    let _ = focus;
}

fn render_pedal_detail(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    id: PedalId,
    selected_param: usize,
    hit: &mut HitMap,
) {
    let specs = id.params();
    let n = specs.len().max(1);
    let slot = snap.rig.chain.slot(StageId::Pedal(id));
    let active = slot.is_some_and(|s| !s.bypassed);
    let name = format!(
        " {} [{}]  drag params · [ ] move · D bypass",
        id.short_name(),
        if active { "ON" } else { "BYP" }
    );
    frame.buffer_mut().set_string(
        area.x + 1,
        area.y,
        truncate(&name, area.width.saturating_sub(2) as usize),
        Style::default()
            .fg(if active { theme.amber } else { theme.dim })
            .bg(theme.bg)
            .add_modifier(Modifier::BOLD),
    );
    if area.height < 2 {
        return;
    }
    let row_y = area.y + 1;
    for (i, spec) in specs.iter().enumerate() {
        let sx = area.x + (i * area.width as usize / n) as u16;
        let ex = area.x + ((i + 1) * area.width as usize / n) as u16;
        let w = ex.saturating_sub(sx).max(1);
        let rect = Rect::new(sx, row_y, w, 1);
        hit.push(
            rect,
            HitTarget::PedalParam {
                pedal: id,
                index: i,
            },
        );
        let selected = i == selected_param.min(n - 1);
        let v = slot
            .and_then(|s| s.params.get(i).copied())
            .unwrap_or(spec.default);
        let style = if selected {
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text).bg(theme.surface2)
        };
        for x in sx..sx + w {
            if let Some(c) = frame.buffer_mut().cell_mut((x, row_y)) {
                c.set_symbol(" ").set_style(style);
            }
        }
        frame.buffer_mut().set_string(
            sx + 1,
            row_y,
            truncate(
                &format!("{} {:.2}", spec.label, v),
                w.saturating_sub(2) as usize,
            ),
            style,
        );
    }
    if area.height >= 3 {
        frame.buffer_mut().set_string(
            area.x + 1,
            area.y + 2,
            truncate(
                " click/drag a parameter · wheel adjusts · ←/→ stage · Esc Studio",
                area.width.saturating_sub(2) as usize,
            ),
            Style::default().fg(theme.dim).bg(theme.bg),
        );
    }
}

fn render_amp_detail(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_knob: usize,
) {
    let specs = snap.rig.amp.controls();
    let idx = selected_knob.min(specs.len().saturating_sub(1));
    let mut y = area.y;
    if let Some(spec) = specs.get(idx) {
        let v = snap.rig.amp_knobs[idx].clamp(0.0, 1.0);
        let bar_w = 16usize.min(area.width as usize / 3);
        let bar = crate::theme::meter_bar(v, bar_w);
        let line = format!(
            " {} {}  [{}] {:>3}%   drag knobs · ←/→ knob",
            snap.rig.amp.short_name(),
            spec.label,
            bar,
            (v * 100.0).round() as u16
        );
        frame.buffer_mut().set_string(
            area.x + 1,
            y,
            truncate(&line, area.width.saturating_sub(2) as usize),
            Style::default()
                .fg(theme.accent)
                .bg(theme.bg)
                .add_modifier(Modifier::BOLD),
        );
    }
    y += 1;
    if y < area.y + area.height {
        let all: Vec<String> = specs
            .iter()
            .enumerate()
            .map(|(i, s)| {
                format!(
                    "{}:{:>3}",
                    s.label,
                    (snap.rig.amp_knobs[i] * 100.0).round() as u16
                )
            })
            .collect();
        let line = format!(" {}", all.join("  "));
        frame.buffer_mut().set_string(
            area.x + 1,
            y,
            truncate(&line, area.width.saturating_sub(2) as usize),
            Style::default().fg(theme.dim).bg(theme.bg),
        );
    }
}

fn render_cab_detail(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_cab_field: usize,
) {
    let vals = [snap.rig.mic_pos, snap.rig.mic_blend, snap.rig.mic_room];
    let labels = ["MIC POS", "BLEND", "ROOM"];
    let bar_w = 10usize;
    let mut line = String::new();
    for (i, (label, v)) in labels.iter().zip(vals.iter()).enumerate() {
        let sel = i == selected_cab_field.min(2);
        line.push_str(&format!(
            "{}{} [{}] {:.2}  ",
            if sel { "▸" } else { " " },
            label,
            crate::theme::meter_bar(*v, bar_w),
            v
        ));
    }
    frame.buffer_mut().set_string(
        area.x + 1,
        area.y,
        truncate(line.trim_end(), area.width.saturating_sub(2) as usize),
        Style::default()
            .fg(theme.accent)
            .bg(theme.bg)
            .add_modifier(Modifier::BOLD),
    );
    if area.height >= 2 {
        frame.buffer_mut().set_string(
            area.x + 1,
            area.y + 1,
            " ←/→ field   drag MIC/BLEND/ROOM strip   B Amp/Cab focus",
            Style::default().fg(theme.dim).bg(theme.bg),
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

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn rig_focus_renders_and_registers_flow_and_hardware_hits() {
        let backend = TestBackend::new(100, 30);
        let mut term = Terminal::new(backend).unwrap();
        let snap = EngineSnapshot::default();
        let theme = Theme::rust();
        let mut hit = HitMap::new();
        term.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 100, 30),
                &snap,
                &theme,
                StageId::Pedal(rb_types::PedalId::TubeScreamer),
                HardwareFocus::Amp,
                0,
                0,
                0,
                None,
                &mut hit,
            )
        })
        .unwrap();
        assert!(hit.len() > 10);
        let buf = term.backend().buffer();
        let mut text = String::new();
        for y in 0..30 {
            for x in 0..100 {
                text.push_str(buf[(x, y)].symbol());
            }
            text.push('\n');
        }
        assert!(text.contains("AMP"));
        assert!(text.contains("ADD"));
        assert!(text.contains("OUT"));
        assert!(!text.contains('\u{10EEEE}'));
    }
}
