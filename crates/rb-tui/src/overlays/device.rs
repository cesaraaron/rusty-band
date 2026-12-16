//! Audio Setup overlay (`S` / `F2`): flat selectable list of
//! Input Device → Input Channel → Output Device with a visible cursor.

use crate::hit::{HitMap, HitTarget};
use crate::overlays::{centered_rect, fit, popup, push_backdrop};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rb_audio::DeviceInfo;
use rb_types::EngineSnapshot;

/// UI-local cursor/selection state for the Audio Setup overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceView {
    /// Flat row cursor: input rows, then one channel row, then output rows.
    pub cursor: usize,
    pub input_idx: usize,
    pub output_idx: usize,
    pub channel: usize,
}

impl DeviceView {
    /// Number of input rows before the channel row.
    pub fn channel_row(&self, devices: &DeviceInfo) -> usize {
        devices.inputs.len()
    }

    /// First output row.
    pub fn output_start(&self, devices: &DeviceInfo) -> usize {
        devices.inputs.len() + 1
    }

    pub fn total_rows(&self, devices: &DeviceInfo) -> usize {
        devices.inputs.len() + 1 + devices.outputs.len()
    }

    /// Clamp indices/cursor against the current device list.
    pub fn clamp(&mut self, devices: &DeviceInfo) {
        if devices.inputs.is_empty() {
            self.input_idx = 0;
        } else {
            self.input_idx = self.input_idx.min(devices.inputs.len() - 1);
        }
        if devices.outputs.is_empty() {
            self.output_idx = 0;
        } else {
            self.output_idx = self.output_idx.min(devices.outputs.len() - 1);
        }
        let max_ch = devices
            .inputs
            .get(self.input_idx)
            .map(|i| i.channels.max(1))
            .unwrap_or(1);
        self.channel = self.channel.min(max_ch.saturating_sub(1));
        let total = self.total_rows(devices);
        self.cursor = self.cursor.min(total.saturating_sub(1));
    }

    /// Sync the explicit input/output indices from a new cursor position.
    pub fn sync_from_cursor(&mut self, devices: &DeviceInfo) {
        let n_in = devices.inputs.len();
        if self.cursor < n_in {
            self.input_idx = self.cursor;
            let max_ch = devices.inputs[self.input_idx].channels.max(1);
            self.channel = self.channel.min(max_ch.saturating_sub(1));
        } else if self.cursor > n_in
            && let Some(idx) = self.cursor.checked_sub(n_in + 1)
            && idx < devices.outputs.len()
        {
            self.output_idx = idx;
        } else {
            // Channel row: just clamp channel against the selected input.
            let max_ch = devices
                .inputs
                .get(self.input_idx)
                .map(|i| i.channels.max(1))
                .unwrap_or(1);
            self.channel = self.channel.min(max_ch.saturating_sub(1));
        }
    }
}

pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    view: &DeviceView,
    devices: &DeviceInfo,
    hit: &mut HitMap,
) {
    let pct_x = if area.width < 110 { 94 } else { 70 };
    let rect = centered_rect(pct_x, 76, area);
    push_backdrop(hit, area, rect);
    let inner = popup(frame, rect, "AUDIO SETUP", theme);
    let mut lines: Vec<Line> = Vec::new();
    let active_in = devices
        .inputs
        .get(view.input_idx)
        .map(|i| i.name.as_str())
        .unwrap_or("—");
    let active_out = devices
        .outputs
        .get(view.output_idx)
        .map(|s| s.as_str())
        .unwrap_or("—");
    let max_ch = devices
        .inputs
        .get(view.input_idx)
        .map(|i| i.channels.max(1))
        .unwrap_or(1);
    lines.push(Line::from(Span::styled(
        format!(
            "Active: IN {}  →  OUT {}  ({} Hz)",
            snap.input_device, snap.output_device, snap.sample_rate
        ),
        Style::default().fg(theme.amber),
    )));
    lines.push(Line::from(Span::styled(
        format!(
            "Pending: {} · ch {} · {}",
            active_in,
            view.channel + 1,
            active_out
        ),
        Style::default().fg(theme.dim),
    )));
    lines.push(Line::from(""));

    let n_in = devices.inputs.len();
    let output_start = view.output_start(devices);

    lines.push(Line::from(Span::styled(
        "INPUT DEVICE",
        theme.accent_bold(),
    )));
    if devices.inputs.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no input devices found — press r to refresh)",
            Style::default().fg(theme.red),
        )));
    }
    for (i, info) in devices.inputs.iter().enumerate() {
        let selected = view.cursor == i;
        let chosen = view.input_idx == i;
        let active = info.name == snap.input_device;
        let style = if selected {
            theme.selected()
        } else if chosen {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.text)
        };
        let cursor = if selected { "▸" } else { " " };
        let check = if chosen { "✓" } else { " " };
        let dot = if active { "●" } else { "○" };
        lines.push(Line::from(Span::styled(
            format!(
                " {cursor} {check} {dot} {}  ({} ch)",
                fit(&info.name, 40),
                info.channels
            ),
            style,
        )));
        let row_y = inner.y + lines.len() as u16 - 1;
        if row_y < inner.bottom() {
            hit.push(
                Rect::new(inner.x, row_y, inner.width, 1),
                HitTarget::OverlayRow(i),
            );
        }
    }
    lines.push(Line::from(""));

    // Channel row at flat index n_in.
    let channel_selected = view.cursor == n_in;
    let channel_style = if channel_selected {
        theme.selected()
    } else {
        Style::default().fg(theme.text)
    };
    let cursor = if channel_selected { "▸" } else { " " };
    lines.push(Line::from(vec![
        Span::styled("INPUT CHANNEL", theme.accent_bold()),
        Span::styled("  (←/→ change)", Style::default().fg(theme.dim)),
    ]));
    lines.push(Line::from(Span::styled(
        format!(
            " {cursor}   ◀  channel {} / {}  ▶",
            (view.channel + 1).min(max_ch),
            max_ch
        ),
        channel_style,
    )));
    let channel_y = inner.y + lines.len() as u16 - 1;
    if channel_y < inner.bottom() {
        hit.push(
            Rect::new(inner.x, channel_y, inner.width, 1),
            HitTarget::OverlayRow(n_in),
        );
    }
    lines.push(Line::from(""));

    lines.push(Line::from(Span::styled(
        "OUTPUT DEVICE",
        theme.accent_bold(),
    )));
    if devices.outputs.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (no output devices found — press r to refresh)",
            Style::default().fg(theme.red),
        )));
    }
    for (j, name) in devices.outputs.iter().enumerate() {
        let row = output_start + j;
        let selected = view.cursor == row;
        let chosen = view.output_idx == j;
        let active = *name == snap.output_device;
        let style = if selected {
            theme.selected()
        } else if chosen {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.text)
        };
        let cursor = if selected { "▸" } else { " " };
        let check = if chosen { "✓" } else { " " };
        let dot = if active { "●" } else { "○" };
        lines.push(Line::from(Span::styled(
            format!(" {cursor} {check} {dot} {}", fit(name, 44)),
            style,
        )));
        let row_y = inner.y + lines.len() as u16 - 1;
        if row_y < inner.bottom() {
            hit.push(
                Rect::new(inner.x, row_y, inner.width, 1),
                HitTarget::OverlayRow(row),
            );
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " ↑/↓ move   ←/→ input channel   Enter connect & save   r refresh   Esc close",
        Style::default().fg(theme.dim),
    )));
    let hint_y = inner.y + lines.len() as u16 - 1;
    if hint_y < inner.bottom() {
        hit.push(
            Rect::new(inner.x, hint_y, inner.width, 1),
            HitTarget::OverlayConfirm,
        );
    }
    if snap.status_message.starts_with("Audio connect failed") {
        lines.push(Line::from(Span::styled(
            format!(" {}", snap.status_message),
            Style::default().fg(theme.red).add_modifier(Modifier::BOLD),
        )));
    }
    frame.render_widget(Paragraph::new(lines).style(theme.surface()), inner);
}
