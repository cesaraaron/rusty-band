//! `K` / `?` — keybinding help overlay.

use crate::hit::HitMap;
use crate::overlays::{centered_rect, popup, push_backdrop};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

pub const HELP_LINES: &[(&str, &str)] = &[
    ("1 / 2 / 3", "Studio / Rig Focus / Mixer"),
    ("Tab", "Cycle views"),
    ("Space", "Play / Pause"),
    ("R", "Record arm/toggle take"),
    ("L", "Loop toggle"),
    ("I", "Import backing track (WAV/MP3/FLAC)"),
    ("M / S", "Mute / Solo selected track"),
    ("[ / ]", "Move selected pedal stage in chain"),
    ("D", "Toggle bypass selected stage"),
    ("A", "Add / toggle pedal overlay"),
    ("T", "Tuner overlay"),
    ("C", "Input calibration overlay"),
    ("P", "Preset browser"),
    ("B", "Toggle Amp/Cab hardware focus"),
    ("← → ↑ ↓", "Select stage / knob / knob value"),
    ("+ / -", "Adjust selected control / fader / pan"),
    ("S / F2", "Audio Setup (input → channel → output)"),
    ("M / N", "Amp picker / Cab picker"),
    (
        "Mouse",
        "Click buttons/pedals/rows · drag knobs & faders · wheel scroll",
    ),
    ("Y", "Cycle theme Rust / Slate"),
    ("E", "Export current session to WAV"),
    ("Ctrl+S", "Save preset as… (name prompt)"),
    ("Q / Ctrl+C", "Quit"),
    ("Esc", "Close overlay / cancel prompt"),
];

pub fn render(frame: &mut Frame, area: Rect, theme: &Theme, scroll: usize, hit: &mut HitMap) {
    let pct_x = if area.width < 110 { 94 } else { 72 };
    let rect = centered_rect(pct_x, 88, area);
    push_backdrop(hit, area, rect);
    let inner = popup(frame, rect, "HELP — KEYBINDINGS", theme);
    let mut lines: Vec<Line> = Vec::new();
    let max_rows = inner.height.saturating_sub(2) as usize;
    for (key, desc) in HELP_LINES.iter().skip(scroll).take(max_rows) {
        lines.push(Line::from(vec![
            Span::styled(format!(" {key:<10} "), theme.accent_bold()),
            Span::styled(*desc, Style::default().fg(theme.text)),
        ]));
    }
    lines.push(Line::from(Span::styled(
        "↑/↓ scroll   Esc close",
        Style::default().fg(theme.dim),
    )));
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}
