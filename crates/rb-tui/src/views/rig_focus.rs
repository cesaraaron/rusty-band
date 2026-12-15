//! View 2 — Rig Focus: interactive signal-flow editor
//! `GUITAR IN ▸ Pre ▸ AMP→CAB ▸ Post ▸ OUT`, with pedal reordering `[ ]` across
//! Amp/Cab and the enlarged amp/cab hardware pair below for fine knob editing.

use crate::theme::Theme;
use crate::widgets::hardware::{HardwareFocus, HardwareGraphics, render_pair_with};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use rb_types::{EngineSnapshot, StageId};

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
    graphics: Option<&mut HardwareGraphics>,
) {
    if area.height < 10 || area.width < 24 {
        return;
    }
    frame
        .buffer_mut()
        .set_style(area, Style::default().bg(theme.bg));
    let flow_h = 6u16.min(area.height / 3).max(4);
    let detail_h = 3u16.min(area.height / 4).max(2);
    let hw = Rect {
        x: area.x,
        y: area.y + flow_h,
        width: area.width,
        height: area.height.saturating_sub(flow_h + detail_h),
    };
    render_flow(
        frame,
        Rect {
            height: flow_h,
            ..area
        },
        snap,
        theme,
        selected_stage,
    );
    render_pair_with(
        frame,
        hw,
        &snap.rig,
        theme,
        hardware_focus,
        selected_knob,
        graphics,
    );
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
        hardware_focus,
        selected_knob,
        selected_cab_field,
    );
}

fn render_flow(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_stage: StageId,
) {
    frame
        .buffer_mut()
        .set_style(area, Style::default().bg(theme.surface));
    if area.height < 3 || area.width < 20 {
        return;
    }
    let buf = frame.buffer_mut();
    buf.set_string(
        area.x + 1,
        area.y,
        "RIG FOCUS — SIGNAL FLOW",
        Style::default()
            .fg(theme.accent)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    let hint = "[ ] move pedal  D bypass  ←/→ stage  B Amp/Cab  +/- adjust  Esc close";
    let hint_len = hint.chars().count() as u16;
    if area.right() > area.x + 2 + hint_len + 28 {
        buf.set_string(
            area.right().saturating_sub(hint_len + 1),
            area.y,
            hint,
            Style::default().fg(theme.dim).bg(theme.surface),
        );
    }

    let slots = &snap.rig.chain.slots;
    let amp_pos = snap.rig.chain.find(StageId::Amp).unwrap_or(0);
    let cab_pos = snap.rig.chain.find(StageId::Cab).unwrap_or(amp_pos + 1);
    let pre_end = amp_pos.min(slots.len());
    let post_start = (cab_pos + 1).min(slots.len());
    let pre_count = pre_end;
    let post_count = slots.len().saturating_sub(post_start);
    let flow_line = format!(" GUITAR IN ▸ Pre({pre_count}) ▸ AMP→CAB ▸ Post({post_count}) ▸ OUT ");
    buf.set_string(
        area.x + 1,
        area.y + 1,
        flow_line,
        Style::default()
            .fg(theme.amber)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );

    // Draw chain slots in up to 2 rows of pills (7 per row).
    let per_row = 7usize;
    let pill_row0 = area.y + 2;
    let pill_row1 = area.y + 3;
    let pill_w = ((area.width.saturating_sub(2)) / per_row as u16).max(6);
    for (i, slot) in slots.iter().enumerate() {
        let row = i / per_row;
        if row > 1 {
            break;
        }
        let col = i % per_row;
        let x = area.x + 1 + col as u16 * pill_w;
        let y = if row == 0 { pill_row0 } else { pill_row1 };
        if y >= area.bottom() || x + 4 > area.right() {
            continue;
        }
        let selected = slot.stage == selected_stage;
        let is_amp_cab = matches!(slot.stage, StageId::Amp | StageId::Cab);
        let active = !slot.bypassed;
        let label = match slot.stage {
            StageId::Pedal(id) => format!("{} {}", if active { "●" } else { "○" }, id.short_name()),
            StageId::Amp => "AMP".to_owned(),
            StageId::Cab => "CAB".to_owned(),
        };
        let max_chars = pill_w.saturating_sub(2) as usize;
        let text = truncate(&format!("{label:<max_chars$}"), max_chars);
        let style = if selected {
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else if is_amp_cab {
            Style::default()
                .fg(theme.bg)
                .bg(if active { theme.amber } else { theme.muted })
                .add_modifier(Modifier::BOLD)
        } else if active {
            Style::default().fg(theme.green).bg(theme.surface2)
        } else {
            Style::default().fg(theme.muted).bg(theme.surface)
        };
        buf.set_string(x, y, " ", Style::default().bg(theme.surface));
        buf.set_string(x + 1, y, text, style);
        if selected {
            buf.set_string(
                x,
                y,
                "▸",
                Style::default().fg(theme.accent).bg(theme.surface),
            );
        }
    }
    // Small bypass/status line at bottom of flow area if space.
    if area.height >= 5 {
        let info = match selected_stage {
            StageId::Pedal(id) => {
                let slot = snap.rig.chain.slot(selected_stage);
                let bypassed = slot.is_some_and(|s| s.bypassed);
                let specs = id.params();
                let values = specs
                    .iter()
                    .enumerate()
                    .map(|(i, sp)| {
                        format!(
                            "{}:{:.2}",
                            sp.label,
                            slot.and_then(|s| s.params.get(i)).copied().unwrap_or(0.0)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(
                    " {} · {} · {}",
                    id.name(),
                    if bypassed { "BYPASSED" } else { "ACTIVE" },
                    values
                )
            }
            StageId::Amp => format!(" {} · {} ", snap.rig.amp.name(), snap.rig.amp.short_name()),
            StageId::Cab => format!(" {} ", snap.rig.cab.name()),
        };
        buf.set_string(
            area.x + 1,
            area.y + 4,
            truncate(&info, area.width.saturating_sub(2) as usize),
            Style::default().fg(theme.dim).bg(theme.surface),
        );
    }
}

fn render_detail(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    focus: HardwareFocus,
    selected_knob: usize,
    selected_cab_field: usize,
) {
    let buf = frame.buffer_mut();
    buf.set_style(area, Style::default().bg(theme.bg));
    if area.height == 0 || area.width < 16 {
        return;
    }
    match focus {
        HardwareFocus::Amp => {
            let specs = snap.rig.amp.controls();
            let idx = selected_knob.min(specs.len().saturating_sub(1));
            if let Some(spec) = specs.get(idx) {
                let v = snap.rig.amp_knobs[idx].clamp(0.0, 1.0);
                let bar_w = 16usize.min(area.width as usize / 3);
                let bar = crate::theme::meter_bar(v, bar_w);
                let line = format!(
                    " {} {}  [{}] {:>3}%   ←/→ knob   +/- value",
                    snap.rig.amp.short_name(),
                    spec.label,
                    bar,
                    (v * 100.0).round() as u16
                );
                buf.set_string(
                    area.x + 1,
                    area.y,
                    truncate(&line, area.width.saturating_sub(2) as usize),
                    Style::default()
                        .fg(theme.accent)
                        .bg(theme.bg)
                        .add_modifier(Modifier::BOLD),
                );
            }
            if area.height >= 2 {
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
                buf.set_string(
                    area.x + 1,
                    area.y + 1,
                    truncate(&line, area.width.saturating_sub(2) as usize),
                    Style::default().fg(theme.dim).bg(theme.bg),
                );
            }
        }
        HardwareFocus::Cab => {
            let vals = [snap.rig.mic_pos, snap.rig.mic_blend, snap.rig.mic_room];
            let labels = ["MIC POS", "BLEND", "ROOM"];
            let bar_w = 10usize;
            let mut line = String::new();
            for (i, (label, v)) in labels.iter().zip(vals.iter()).enumerate() {
                let sel = i == selected_cab_field;
                line.push_str(&format!(
                    "{}{} [{}] {:.2}  ",
                    if sel { "▸" } else { " " },
                    label,
                    crate::theme::meter_bar(*v, bar_w),
                    v
                ));
            }
            buf.set_string(
                area.x + 1,
                area.y,
                truncate(line.trim_end(), area.width.saturating_sub(2) as usize),
                Style::default()
                    .fg(theme.accent)
                    .bg(theme.bg)
                    .add_modifier(Modifier::BOLD),
            );
            if area.height >= 2 {
                buf.set_string(
                    area.x + 1,
                    area.y + 1,
                    " ←/→ field   +/- adjust mic position / blend / room",
                    Style::default().fg(theme.dim).bg(theme.bg),
                );
            }
        }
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
    fn rig_focus_renders_headless() {
        let backend = TestBackend::new(100, 30);
        let mut term = Terminal::new(backend).unwrap();
        let snap = EngineSnapshot::default();
        let theme = Theme::rust();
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
                None,
            )
        })
        .unwrap();
    }
}
