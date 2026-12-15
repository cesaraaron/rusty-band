//! Modal overlays: Preset browser, Tuner, Input Calibration, Device Setup,
//! Add Pedal, Help and text prompt.

pub mod add_pedal;
pub mod calibration;
pub mod device;
pub mod help;
pub mod presets;
pub mod prompt;
pub mod tuner;

use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::widgets::{Block, Borders, Clear};

/// Compute a centered rectangle with percentages of the parent area.
pub fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y.min(100)) / 2),
            Constraint::Percentage(percent_y.min(100)),
            Constraint::Percentage((100 - percent_y.min(100)) / 2),
        ])
        .split(area);
    let horiz = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x.min(100)) / 2),
            Constraint::Percentage(percent_x.min(100)),
            Constraint::Percentage((100 - percent_x.min(100)) / 2),
        ])
        .split(vert[1]);
    horiz[1]
}

/// Draw a bordered popup background, returning its inner content rect.
pub fn popup(frame: &mut Frame, area: Rect, title: &str, theme: &Theme) -> Rect {
    frame.render_widget(Clear, area);
    let block = Block::default()
        .title(format!(" {title} "))
        .title_style(theme.accent_bold())
        .borders(Borders::ALL)
        .border_style(theme.border_focus())
        .style(theme.surface());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

/// Truncate/pad helper for fixed-width columns.
pub fn fit(s: &str, width: usize) -> String {
    let count = s.chars().count();
    if count > width {
        if width <= 1 {
            return "…".into();
        }
        let mut out: String = s.chars().take(width - 1).collect();
        out.push('…');
        out
    } else {
        format!("{s:<width$}")
    }
}
