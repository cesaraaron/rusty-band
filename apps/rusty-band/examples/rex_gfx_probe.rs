//! Quick visual probe for Rex/Kitty graphics backends.
//!
//! Draws the same `rb-assets` amp/cab/pedal with `halfblocks` on the left and
//! `kitty-direct` on the right (or a single selected mode), then exits after
//! `--seconds` (default 2) unless `--seconds=0` is passed.
//!
//! Usage:
//!   cargo run --example rex_gfx_probe -p rusty-band -- --graphics=auto
//!   cargo run --example rex_gfx_probe -p rusty-band -- --graphics=kitty-direct --seconds=2

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::Paragraph;
use rb_tui::theme::Theme;
use rb_tui::{GraphicsMode, HardwareGraphics};
use rb_types::{PedalId, RigConfig};
use std::io::{self, Stdout};
use std::time::{Duration, Instant};

struct Guard {
    term: Terminal<CrosstermBackend<Stdout>>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.term.backend_mut(), LeaveAlternateScreen);
        let _ = self.term.show_cursor();
    }
}

fn parse_seconds() -> u64 {
    for arg in std::env::args().skip(1) {
        if let Some(v) = arg.strip_prefix("--seconds=")
            && let Ok(n) = v.parse::<u64>()
        {
            return n;
        }
    }
    2
}

fn main() -> Result<()> {
    let requested = std::env::args()
        .skip(1)
        .find_map(|a| a.strip_prefix("--graphics=").map(|s| s.to_owned()))
        .and_then(|s| GraphicsMode::parse(&s))
        .unwrap_or(GraphicsMode::Auto);
    let seconds = parse_seconds();
    let split = matches!(requested, GraphicsMode::Auto);

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(io::stdout());
    let terminal = Terminal::new(backend)?;
    let mut guard = Guard { term: terminal };

    let mut left = HardwareGraphics::from_mode(GraphicsMode::Halfblocks);
    let mut right = if split {
        HardwareGraphics::from_mode(GraphicsMode::KittyDirect)
    } else {
        HardwareGraphics::from_mode(requested)
    };
    if !split && right.is_none() && requested != GraphicsMode::Ascii {
        anyhow::bail!(
            "graphics backend unavailable for mode {}",
            requested.as_str()
        );
    }
    let rig = RigConfig::default();
    let knobs = rig.amp_knobs;
    let params = PedalId::TubeScreamer.default_params();
    let started = Instant::now();
    loop {
        if let Some(g) = left.as_mut() {
            g.begin_frame();
        }
        if let Some(g) = right.as_mut() {
            g.begin_frame();
        }
        let geometry = guard.term.size()?;
        let area = Rect::new(0, 0, geometry.width, geometry.height);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(2), Constraint::Min(4)])
            .split(area);
        guard.term.draw(|frame| {
            let theme = Theme::rust();
            frame
                .buffer_mut()
                .set_style(area, Style::default().bg(theme.bg).fg(theme.text));
            let title = if split {
                format!(
                    " REX GFX PROBE · LEFT: halfblocks · RIGHT: kitty-direct · {}s (q/Esc quit)",
                    seconds
                )
            } else {
                format!(
                    " REX GFX PROBE · mode={} · {}s (q/Esc quit)",
                    requested.as_str(),
                    seconds
                )
            };
            frame.render_widget(
                Paragraph::new(title).style(
                    Style::default()
                        .fg(theme.accent)
                        .bg(theme.surface)
                        .add_modifier(Modifier::BOLD),
                ),
                chunks[0],
            );
            let body = chunks[1];
            let cols = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(body);
            let (l_rect, r_rect) = if split {
                (cols[0], cols[1])
            } else {
                (body, body)
            };
            if let Some(g) = left.as_mut() {
                draw_sample(frame, l_rect, g, &rig, &knobs, &params, &theme);
            }
            if let Some(g) = right.as_mut() {
                draw_sample(frame, r_rect, g, &rig, &knobs, &params, &theme);
            }
        })?;
        if let Some(g) = right.as_mut() {
            g.flush_post_draw(&mut io::stdout())?;
        }
        if let Some(g) = left.as_mut() {
            g.flush_post_draw(&mut io::stdout())?;
        }
        if event::poll(Duration::from_millis(33))? {
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    if matches!(
                        k.code,
                        KeyCode::Char('q') | KeyCode::Esc | KeyCode::Char('Q')
                    ) {
                        break;
                    }
                }
                _ => {}
            }
        }
        if seconds > 0 && started.elapsed() >= Duration::from_secs(seconds) {
            break;
        }
    }
    if let Some(g) = right.as_mut() {
        let _ = g.emit_clear(&mut io::stdout());
    }
    if let Some(g) = left.as_mut() {
        let _ = g.emit_clear(&mut io::stdout());
    }
    Ok(())
}

fn draw_sample(
    frame: &mut ratatui::Frame,
    area: Rect,
    g: &mut HardwareGraphics,
    rig: &RigConfig,
    knobs: &[f32; rb_types::MAX_AMP_KNOBS],
    params: &[f32; rb_types::MAX_PEDAL_PARAMS],
    theme: &Theme,
) {
    if area.width < 12 || area.height < 8 {
        return;
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(45),
            Constraint::Percentage(35),
            Constraint::Percentage(20),
        ])
        .split(area);
    let top = chunks[0];
    let half_w = top.width / 2;
    g.draw_amp(
        frame,
        Rect::new(top.x, top.y, half_w, top.height),
        rig.amp,
        knobs,
        0,
        true,
        true,
        theme,
    );
    g.draw_cab(
        frame,
        Rect::new(top.x + half_w, top.y, top.width - half_w, top.height),
        rig.cab,
        rig,
        theme,
    );
    g.draw_cab(frame, inset(chunks[1], 4, 0), rig.cab, rig, theme);
    g.draw_pedal(
        frame,
        inset(chunks[2], 4, 0),
        PedalId::TubeScreamer,
        true,
        params,
        true,
        theme,
    );
}

fn inset(r: Rect, x: u16, y: u16) -> Rect {
    Rect {
        x: r.x + x,
        y: r.y + y,
        width: r.width.saturating_sub(x * 2),
        height: r.height.saturating_sub(y * 2),
    }
}
