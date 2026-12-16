//! `C` — Input Calibration overlay.

use crate::hit::{HitMap, HitTarget};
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
    let rect = centered_rect(62, 62, area);
    push_backdrop(hit, area, rect);
    let inner = popup(frame, rect, "INPUT CALIBRATION", theme);
    let c = &snap.calibration;
    let mut lines = Vec::new();
    lines.push(Line::from(vec![
        Span::styled("Pickup class: ", Style::default().fg(theme.dim)),
        Span::styled(c.pickup.name(), theme.accent_bold()),
    ]));
    lines.push(Line::from(vec![
        Span::styled("Input trim:   ", Style::default().fg(theme.dim)),
        Span::styled(
            format!("{:+.1} dB", c.trim_db),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ]));
    let peak_m = ((c.raw_peak.clamp(0.0, 1.0)) * 20.0).round() as usize;
    let peak_txt: String = std::iter::repeat_n('█', peak_m)
        .chain(std::iter::repeat_n('░', 20 - peak_m))
        .collect();
    lines.push(Line::from(vec![
        Span::styled("Raw peak:     ", Style::default().fg(theme.dim)),
        Span::styled(peak_txt, theme.meters(c.raw_peak)),
        Span::styled(
            format!(" {:.3}", c.raw_peak),
            Style::default().fg(theme.dim),
        ),
    ]));
    if c.raw_clip {
        lines.push(Line::from(Span::styled(
            "CLIPPING — lower your interface gain and retry",
            theme.rec(),
        )));
    }
    lines.push(Line::from(Span::styled(
        if c.measuring {
            "● MEASURING — play hard open chords for at least 2 s"
        } else {
            "○ Idle"
        },
        Style::default().fg(if c.measuring { theme.green } else { theme.dim }),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "p pickup   m start/stop measure   t trim -/+   Enter save   Esc close",
        Style::default().fg(theme.dim),
    )));
    let y = inner.y + lines.len() as u16 - 1;
    if y < inner.bottom() {
        hit.push(
            Rect::new(inner.x, y, inner.width, 1),
            HitTarget::OverlayConfirm,
        );
    }
    let _ = meter_bar;
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}
