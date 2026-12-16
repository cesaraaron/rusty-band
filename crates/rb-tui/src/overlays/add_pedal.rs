//! `A` — Add / toggle pedal overlay.

use crate::hit::{HitMap, HitTarget};
use crate::overlays::{centered_rect, popup, push_backdrop};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rb_types::{EngineSnapshot, PedalId};

pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    cursor: usize,
    hit: &mut HitMap,
) {
    let rect = centered_rect(60, 78, area);
    push_backdrop(hit, area, rect);
    let inner = popup(frame, rect, "PEDAL BOARD / ADD PEDAL", theme);
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        "Enter toggles bypass · [ ] reorders in chain",
        Style::default().fg(theme.dim),
    )));
    lines.push(Line::from(""));
    for (i, id) in PedalId::ALL.iter().enumerate() {
        let stage = rb_types::StageId::Pedal(*id);
        let slot = snap.rig.chain.slot(stage);
        let active = slot.is_some_and(|s| !s.bypassed);
        let pos = snap
            .rig
            .chain
            .find(stage)
            .map(|p| format!("#{:<2}", p + 1))
            .unwrap_or_else(|| "--".into());
        let selected = i == cursor;
        let style = if selected {
            theme.selected()
        } else if active {
            Style::default().fg(theme.green)
        } else {
            Style::default().fg(theme.dim)
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{:<2} ", i + 1), style),
            Span::styled(format!("{} ", if active { "●" } else { "○" }), style),
            Span::styled(format!("{:<16}", id.name()), style),
            Span::styled(format!("{:<8}", id.short_name()), style),
            Span::styled(pos, style),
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
        "↑/↓ select   Enter toggle   Esc close",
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
