//! `M` or click on the Amp — golden-era amplifier picker overlay.

use crate::hit::{HitMap, HitTarget};
use crate::overlays::{centered_rect, fit, popup, push_backdrop};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rb_types::{AmpId, EngineSnapshot};

/// Display name/description metadata for the picker (kept in the UI crate so
/// the frozen `rb-types` contracts stay untouched).
pub fn amp_display_name(id: AmpId) -> &'static str {
    match id {
        AmpId::Plexi => "Marshall Plexi",
        AmpId::Jcm800 => "Marshall JCM800",
        AmpId::Hiwatt => "Hiwatt DR103",
        AmpId::Vox => "Vox AC30",
        AmpId::Supro => "Supro Thunderbolt",
        AmpId::Tweed => "Tweed Deluxe",
        AmpId::Twin => "Fender Twin Reverb",
    }
}

pub fn amp_band(id: AmpId) -> &'static str {
    match id {
        AmpId::Plexi => "1960s British crunch · EL34",
        AmpId::Jcm800 => "1980s British high-gain · EL34",
        AmpId::Hiwatt => "1970s British clean headroom · KT88",
        AmpId::Vox => "1960s British chime · EL84",
        AmpId::Supro => "1960s American blues grit · 6L6",
        AmpId::Tweed => "1950s American tweed breakup · 6V6",
        AmpId::Twin => "1960s American clean + reverb · 6L6",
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
    let rect = centered_rect(pct_x, 74, area);
    push_backdrop(hit, area, rect);
    let inner = popup(frame, rect, "AMP PICKER — GOLDEN ERA", theme);
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        format!("{:<4} {:<24} {}", "#", "AMPLIFIER", "BAND / ERA"),
        Style::default().fg(theme.dim),
    )));
    for (i, id) in AmpId::ALL.iter().enumerate() {
        let selected = i == cursor.min(AmpId::ALL.len() - 1);
        let current = *id == snap.rig.amp;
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
            Span::styled(fit(amp_display_name(*id), 24), style),
            Span::styled(
                amp_band(*id),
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
            amp_display_name(snap.rig.amp)
        ),
        Style::default().fg(theme.dim),
    )));
    if let Some(last) = lines.last() {
        let _ = last;
        let y = inner.y + lines.len() as u16 - 1;
        if y < inner.bottom() {
            hit.push(
                Rect::new(inner.x, y, inner.width, 1),
                HitTarget::OverlayConfirm,
            );
        }
    }
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}
