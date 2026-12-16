//! `T` — chromatic tuner overlay with cents needle and spectrum bars.

use crate::hit::HitMap;
use crate::overlays::{centered_rect, popup, push_backdrop};
use crate::theme::{Theme, meter_bar};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rb_types::EngineSnapshot;

pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    hit: &mut HitMap,
) {
    let rect = centered_rect(60, 66, area);
    push_backdrop(hit, area, rect);
    let inner = popup(frame, rect, "TUNER", theme);
    let t = &snap.tuner;
    let mut lines = Vec::new();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!(
            "{:^width$}",
            t.note,
            width = inner.width.saturating_sub(2) as usize
        ),
        Style::default()
            .fg(if t.active { theme.amber } else { theme.dim })
            .add_modifier(Modifier::BOLD),
    )));
    let cents = t.cents;
    let needle_pos = (((cents.clamp(-50.0, 50.0) + 50.0) / 100.0) * 41.0).round() as usize;
    let mut needle: Vec<char> = vec!['─'; 41];
    needle[20] = '┼';
    if needle_pos < needle.len() {
        needle[needle_pos] = if cents.abs() < 5.0 { '●' } else { '◆' };
    }
    let nline: String = needle.into_iter().collect();
    let color = if !t.active {
        theme.muted
    } else if cents.abs() < 5.0 {
        theme.green
    } else {
        theme.yellow
    };
    lines.push(Line::from(Span::styled(
        format!("-50 ┤{nline}├ +50"),
        Style::default().fg(color),
    )));
    lines.push(Line::from(Span::styled(
        format!(
            "{:+.1} cents   {:.1} Hz   {}",
            t.cents,
            t.frequency,
            if t.active {
                "LISTENING"
            } else {
                "OFF (press T to engage)"
            }
        ),
        Style::default().fg(theme.dim),
    )));
    lines.push(Line::from(""));
    let bars = 16usize;
    let step = (t.spectrum.len() / bars).max(1);
    let mut spec = String::new();
    for b in 0..bars {
        let v = t
            .spectrum
            .get(b * step)
            .copied()
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let blocks = (v * 4.0).round() as usize;
        spec.push_str(&" ▁▂▃▄▅▆▇█"[blocks.min(8)..blocks.min(8) + 1]);
    }
    lines.push(Line::from(Span::styled(
        format!("SPECTRUM {spec}"),
        Style::default().fg(theme.accent),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Play a clean note. Esc close.",
        Style::default().fg(theme.dim),
    )));
    let _ = meter_bar;
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}
