//! Single global transport bar rendered at the top of every view.

use crate::theme::{Theme, amp_to_meter, meter_bar};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rb_types::{EngineSnapshot, ViewId};

/// Format project ticks as `mm:ss.mmm` using BPM and PPQ.
pub fn format_timecode(ticks: u64, bpm: u32) -> String {
    let bpm = bpm.max(1) as f64;
    let secs = ticks as f64 * 60.0 / (rb_types::PPQ as f64 * bpm);
    let total_ms = (secs * 1000.0).round().max(0.0) as u64;
    let mins = total_ms / 60_000;
    let s = (total_ms / 1000) % 60;
    let ms = total_ms % 1000;
    format!("{mins:02}:{s:02}.{ms:03}")
}

/// Render the top bar (2 lines high).
pub fn render(frame: &mut Frame, area: Rect, snap: &EngineSnapshot, theme: &Theme, view: ViewId) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let bg = Style::default().bg(theme.surface).fg(theme.text);
    frame.buffer_mut().set_style(area, bg);

    let compact = area.width < 130;
    let tabs = [
        (ViewId::Studio, "1 Studio"),
        (ViewId::RigFocus, "2 Rig Focus"),
        (ViewId::Mixer, "3 Mixer"),
    ];

    let mut line1: Vec<Span> = Vec::new();
    line1.push(Span::styled(
        " rusty-band ",
        Style::default()
            .fg(theme.bg)
            .bg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ));
    line1.push(Span::raw(" "));
    line1.push(Span::styled(
        format!(
            "✦ {}",
            truncate(&snap.preset_name, if compact { 16 } else { 26 })
        ),
        Style::default()
            .fg(theme.amber)
            .add_modifier(Modifier::BOLD),
    ));
    line1.push(Span::raw("  "));
    if snap.playing {
        line1.push(Span::styled(
            "▶ PLAY",
            Style::default()
                .fg(theme.green)
                .add_modifier(Modifier::BOLD),
        ));
    } else {
        line1.push(Span::styled("⏸ PAUSE", Style::default().fg(theme.dim)));
    }
    line1.push(Span::raw(" "));
    if snap.recording {
        line1.push(Span::styled("● REC", theme.rec()));
    } else {
        line1.push(Span::styled("○ REC", Style::default().fg(theme.muted)));
    }
    line1.push(Span::raw(" "));
    let loop_style = if snap.loop_enabled {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.muted)
    };
    line1.push(Span::styled("↻ LOOP", loop_style));
    line1.push(Span::raw("  "));
    line1.push(Span::styled(
        format_timecode(snap.playhead_tick, snap.bpm),
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
    ));
    line1.push(Span::raw("  "));
    line1.push(Span::styled(
        format!("♩ {} BPM", snap.bpm),
        Style::default().fg(theme.dim),
    ));
    line1.push(Span::raw(" "));
    if snap.metronome {
        line1.push(Span::styled("▶ METRO", Style::default().fg(theme.accent)));
    } else {
        line1.push(Span::styled("▷ METRO", Style::default().fg(theme.muted)));
    }
    line1.push(Span::raw("  "));

    for (id, label) in tabs {
        let style = if id == view {
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.dim).add_modifier(Modifier::DIM)
        };
        line1.push(Span::styled(format!(" {label} "), style));
        line1.push(Span::raw(" "));
    }

    let line2 = build_meters_line(snap, theme, compact);
    let text = vec![Line::from(line1), line2];
    let paragraph = Paragraph::new(text).style(bg);
    frame.render_widget(
        paragraph,
        Rect {
            height: 2.min(area.height),
            ..area
        },
    );

    if area.height > 2 {
        let rest = Rect {
            x: area.x,
            y: area.y + 2,
            width: area.width,
            height: area.height - 2,
        };
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100)])
            .split(rest);
        if let Some(c) = chunks.first() {
            let _ = c;
        }
    }
}

fn build_meters_line<'a>(snap: &'a EngineSnapshot, theme: &Theme, compact: bool) -> Line<'a> {
    let mut spans = Vec::new();
    let lv = &snap.levels;
    let in_m = amp_to_meter(lv.input);
    let out_m = amp_to_meter(lv.output);
    let bar_w = if compact { 6 } else { 10 };
    spans.push(Span::styled(" IN ", Style::default().fg(theme.dim)));
    spans.push(Span::styled(meter_bar(in_m, bar_w), theme.meters(in_m)));
    spans.push(Span::styled(
        format!(" {:>5.1}dB ", db(lv.input)),
        Style::default().fg(theme.dim),
    ));
    spans.push(Span::styled(" OUT ", Style::default().fg(theme.dim)));
    spans.push(Span::styled(meter_bar(out_m, bar_w), theme.meters(out_m)));
    spans.push(Span::styled(
        format!(" {:>5.1}dB ", db(lv.output)),
        Style::default().fg(theme.dim),
    ));
    let gr = lv.limiter_gr_db;
    let lim_style = if gr < -0.05 || lv.limiting > 0.2 {
        Style::default().fg(theme.red).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.green)
    };
    spans.push(Span::styled(" LIM ", Style::default().fg(theme.dim)));
    spans.push(Span::styled(
        format!("{gr:>5.1}dB {}", if gr < -0.05 { "●" } else { "○" }),
        lim_style,
    ));
    spans.push(Span::styled(
        "  [S] Audio",
        Style::default().fg(theme.accent),
    ));
    if !compact {
        spans.push(Span::styled(
            format!("  {}Hz  {} ", snap.sample_rate, snap.input_device),
            Style::default().fg(theme.muted),
        ));
        if !snap.status_message.is_empty() {
            spans.push(Span::styled(
                format!("│ {}", truncate(&snap.status_message, 60)),
                Style::default().fg(theme.dim),
            ));
        }
    }
    Line::from(spans)
}

fn db(amp: f32) -> f32 {
    if amp.is_finite() && amp > 1e-6 {
        20.0 * amp.log10()
    } else {
        -120.0
    }
}

fn truncate(s: &str, max: usize) -> String {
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
    fn timecode_formats_at_120_bpm() {
        // 1920 ticks = 1 second at 120 BPM (2 beats/s).
        assert_eq!(format_timecode(1920, 120), "00:01.000");
        assert_eq!(format_timecode(0, 120), "00:00.000");
    }

    #[test]
    fn top_bar_renders_without_panic_at_80x24() {
        let backend = TestBackend::new(80, 24);
        let mut term = Terminal::new(backend).unwrap();
        let snap = EngineSnapshot::default();
        let theme = Theme::rust();
        term.draw(|f| render(f, Rect::new(0, 0, 80, 2), &snap, &theme, ViewId::Studio))
            .unwrap();
        let buf = term.backend().buffer();
        let text: String = (0..2)
            .flat_map(|y| (0..80).map(move |x| (x, y)))
            .map(|(x, y)| buf[(x, y)].symbol().to_owned())
            .collect();
        assert!(text.contains("rusty-band"));
    }
}
