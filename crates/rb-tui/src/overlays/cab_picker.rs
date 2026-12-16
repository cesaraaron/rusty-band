//! `N` or click on the Cab — golden-era cabinet picker overlay.

use crate::hit::{HitMap, HitTarget};
use crate::overlays::{centered_rect, fit, popup, push_backdrop};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rb_types::{CabId, EngineSnapshot};

pub fn cab_display_name(id: CabId) -> &'static str {
    match id {
        CabId::Marshall => "Marshall 4x12 (GB)",
        CabId::Wem => "WEM 4x12 (Fane)",
        CabId::Vox => "Vox 2x12 (Alnico Blue)",
        CabId::Fender => "Fender 2x12 (Jensen)",
        CabId::Supro => "Supro 1x10",
        CabId::Tweed => "Tweed 1x12",
        CabId::ExternalIr => "External IR",
    }
}

pub fn cab_config(id: CabId) -> &'static str {
    match id {
        CabId::Marshall => "4x12 — Celestion Greenbacks",
        CabId::Wem => "4x12 — Fane classic rock",
        CabId::Vox => "2x12 — Alnico Blue chime",
        CabId::Fender => "2x12 — Jensen clean",
        CabId::Supro => "1x10 — boxy vintage alnico",
        CabId::Tweed => "1x12 — Jensen tweed breakup",
        CabId::ExternalIr => "External impulse response",
    }
}

pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    cursor: usize,
    hit: &mut HitMap,
) {
    let pct_x = if area.width < 110 { 92 } else { 70 };
    let rect = centered_rect(pct_x, 70, area);
    push_backdrop(hit, area, rect);
    let inner = popup(frame, rect, "CAB PICKER — GOLDEN ERA", theme);
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!("{:<4} {:<24} {}", "#", "CABINET", "CONFIGURATION"),
        Style::default().fg(theme.dim),
    )));
    for (i, id) in CabId::ALL.iter().enumerate() {
        let selected = i == cursor.min(CabId::ALL.len() - 1);
        let current = *id == snap.rig.cab;
        let style = if selected {
            theme.selected()
        } else if current {
            Style::default()
                .fg(theme.amber)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{:<4}", i + 1), style),
            Span::styled(fit(cab_display_name(*id), 24), style),
            Span::styled(
                cab_config(*id),
                if selected {
                    Style::default().fg(theme.bg).bg(theme.accent)
                } else {
                    Style::default().fg(theme.dim)
                },
            ),
        ]));
        let row = inner.y + lines.len() as u16 - 1;
        if row < inner.bottom() {
            hit.push(
                Rect::new(inner.x, row, inner.width, 1),
                HitTarget::OverlayRow(i),
            );
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(
            "Current: {}  ·  click / Enter applies · ↑/↓ select · Esc close",
            cab_display_name(snap.rig.cab)
        ),
        Style::default().fg(theme.dim),
    )));
    let y = inner.y + lines.len() as u16 - 1;
    if y < inner.bottom() {
        hit.push(
            Rect::new(inner.x, y, inner.width, 1),
            HitTarget::OverlayConfirm,
        );
    }
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}
