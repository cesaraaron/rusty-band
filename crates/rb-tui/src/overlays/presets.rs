//! `P` — Preset browser overlay.

use crate::overlays::{centered_rect, fit, popup};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rb_types::EngineSnapshot;

pub fn render(frame: &mut Frame, area: Rect, snap: &EngineSnapshot, theme: &Theme, cursor: usize) {
    let rect = centered_rect(64, 72, area);
    let inner = popup(frame, rect, "PRESET BROWSER", theme);
    let mut lines: Vec<Line> = Vec::new();
    let total = snap.preset_names.len();
    lines.push(Line::from(Span::styled(
        format!("{:<4} {:<34} {}", "#", "PRESET", "STATUS"),
        Style::default().fg(theme.dim),
    )));
    for (i, name) in snap.preset_names.iter().enumerate() {
        let selected = i == cursor;
        let current = *name == snap.preset_name;
        let style = if selected {
            theme.selected()
        } else if current {
            Style::default().fg(theme.amber)
        } else {
            Style::default().fg(theme.text)
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{:<4}", i + 1), style),
            Span::styled(fit(name, 34), style),
            Span::styled(
                if current { "● loaded" } else { "" },
                if selected {
                    Style::default().fg(theme.bg).bg(theme.accent)
                } else {
                    Style::default().fg(theme.green)
                },
            ),
        ]));
    }
    if total == 0 {
        lines.push(Line::from("No presets found"));
    }
    if let Some(p) = snap.preset_names.get(cursor) {
        lines.push(Line::from(""));
        let desc = snapshot_description(snap, p);
        lines.push(Line::from(Span::styled(
            desc,
            Style::default()
                .fg(theme.dim)
                .add_modifier(Modifier::ITALIC),
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑/↓ select   Enter load   s save current as…   Esc close",
        Style::default().fg(theme.dim),
    )));
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}

fn snapshot_description(snap: &EngineSnapshot, name: &str) -> String {
    if snap.rig.amp.name().is_empty() {
        String::new()
    } else if *name == snap.preset_name {
        format!("{}  ·  {}", snap.rig.amp.name(), snap.rig.cab.name())
    } else {
        "Factory / user preset — Enter to load".into()
    }
}
