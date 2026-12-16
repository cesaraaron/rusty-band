//! Single-line text prompt overlay (preset name, import path, export path).

use crate::hit::HitMap;
use crate::overlays::{centered_rect, popup, push_backdrop};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    SavePreset,
    ImportPath,
    ExportPath,
}

impl PromptKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::SavePreset => "SAVE PRESET AS",
            Self::ImportPath => "IMPORT BACKING TRACK",
            Self::ExportPath => "EXPORT MIX TO WAV",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::SavePreset => "Preset name, then Enter to save (Esc cancel)",
            Self::ImportPath => "Path to WAV / MP3 / FLAC file (Esc cancel)",
            Self::ExportPath => "Destination .wav path (Esc cancel)",
        }
    }
}

pub fn render(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    kind: PromptKind,
    text: &str,
    hit: &mut HitMap,
) {
    let rect = centered_rect(64, 34, area);
    push_backdrop(hit, area, rect);
    let inner = popup(frame, rect, kind.title(), theme);
    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(kind.hint(), Style::default().fg(theme.dim))),
        Line::from(""),
        Line::from(vec![
            Span::styled("› ", theme.accent_bold()),
            Span::styled(
                format!("{text}█"),
                Style::default()
                    .fg(theme.text)
                    .add_modifier(ratatui::style::Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Enter confirm   Esc cancel",
            Style::default().fg(theme.muted),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}
