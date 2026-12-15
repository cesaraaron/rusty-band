//! Device Setup overlay (`F2`).

use crate::overlays::{centered_rect, fit, popup};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rb_types::EngineSnapshot;

/// Device overlay rows: index 0 = input list, 1 = output list, 2 = input channel.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    cursor: usize,
    devices: &rb_audio::DeviceInfo,
) {
    let rect = centered_rect(68, 68, area);
    let inner = popup(frame, rect, "DEVICE SETUP", theme);
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        format!(
            "Active: IN {}  →  OUT {}",
            snap.input_device, snap.output_device
        ),
        Style::default().fg(theme.amber),
    )));
    lines.push(Line::from(Span::styled(
        format!("Engine rate: {} Hz", snap.sample_rate),
        Style::default().fg(theme.dim),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "INPUT DEVICES",
        theme.accent_bold(),
    )));
    if devices.inputs.is_empty() {
        lines.push(Line::from("  (none)"));
    }
    for (i, info) in devices.inputs.iter().enumerate() {
        let active = info.name == snap.input_device;
        let style = if info.name == snap.input_device {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.text)
        };
        let marker = if active { "●" } else { "○" };
        let _ = (i, cursor);
        lines.push(Line::from(Span::styled(
            format!("  {marker} {}  ({} ch)", fit(&info.name, 44), info.channels),
            style,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "OUTPUT DEVICES",
        theme.accent_bold(),
    )));
    if devices.outputs.is_empty() {
        lines.push(Line::from("  (none)"));
    }
    for name in &devices.outputs {
        let active = *name == snap.output_device;
        let style = if active {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.text)
        };
        let marker = if active { "●" } else { "○" };
        lines.push(Line::from(Span::styled(
            format!("  {marker} {}", fit(name, 50)),
            style,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "r refresh devices   s save selection   Esc close",
        Style::default().fg(theme.dim),
    )));
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}
