//! Modal overlays: Preset browser, Tuner, Input Calibration, Device Setup,
//! Add Pedal, Help and text prompt.

pub mod add_pedal;
pub mod amp_picker;
pub mod cab_picker;
pub mod calibration;
pub mod device;
pub mod help;
pub mod presets;
pub mod prompt;
pub mod tuner;

use crate::hit::{HitMap, HitTarget};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::widgets::{Block, Borders, Clear};

/// Register clickable backdrop regions *outside* the popup rectangle so a
/// click outside closes the modal while clicks inside blank space do nothing.
pub fn push_backdrop(hit: &mut HitMap, area: Rect, popup_rect: Rect) {
    let x0 = popup_rect.x.max(area.x);
    let y0 = popup_rect.y.max(area.y);
    let x1 = popup_rect
        .x
        .saturating_add(popup_rect.width)
        .min(area.right());
    let y1 = popup_rect
        .y
        .saturating_add(popup_rect.height)
        .min(area.bottom());
    if y0 > area.y {
        hit.push(
            Rect::new(area.x, area.y, area.width, y0 - area.y),
            HitTarget::OverlayBackdrop,
        );
    }
    if y1 < area.bottom() {
        hit.push(
            Rect::new(area.x, y1, area.width, area.bottom() - y1),
            HitTarget::OverlayBackdrop,
        );
    }
    if x0 > area.x {
        hit.push(
            Rect::new(area.x, y0, x0 - area.x, y1.saturating_sub(y0)),
            HitTarget::OverlayBackdrop,
        );
    }
    if x1 < area.right() {
        hit.push(
            Rect::new(x1, y0, area.right() - x1, y1.saturating_sub(y0)),
            HitTarget::OverlayBackdrop,
        );
    }
}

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
