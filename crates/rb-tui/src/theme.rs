//! Color palettes and shared styles for the rusty-band terminal UI.

use ratatui::style::{Color, Modifier, Style};

/// Complete UI palette (Rust default, Slate alternate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub surface: Color,
    pub surface2: Color,
    pub border: Color,
    pub border_accent: Color,
    pub accent: Color,
    pub amber: Color,
    pub text: Color,
    pub dim: Color,
    pub muted: Color,
    pub green: Color,
    pub red: Color,
    pub yellow: Color,
}

const fn rgb(hex: u32) -> Color {
    Color::Rgb(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

impl Theme {
    /// Default "Rust" palette.
    pub const fn rust() -> Self {
        Self {
            name: "RUST",
            bg: rgb(0x0b0c0f),
            surface: rgb(0x12141a),
            surface2: rgb(0x181b22),
            border: rgb(0x2a2d38),
            border_accent: rgb(0x3d2c1e),
            accent: rgb(0xf08826),
            amber: rgb(0xf6c453),
            text: rgb(0xe8e6e1),
            dim: rgb(0x7f8594),
            muted: rgb(0x4b505d),
            green: rgb(0x38c172),
            red: rgb(0xe5484d),
            yellow: rgb(0xf5b942),
        }
    }

    /// Alternate "Slate" palette.
    pub const fn slate() -> Self {
        Self {
            name: "SLATE",
            bg: rgb(0x0a0d12),
            surface: rgb(0x10151e),
            surface2: rgb(0x161d29),
            border: rgb(0x243240),
            border_accent: rgb(0x274450),
            accent: rgb(0x5fb3b3),
            amber: rgb(0xf2c97d),
            text: rgb(0xe8e6e1),
            dim: rgb(0x7f8594),
            muted: rgb(0x4b505d),
            green: rgb(0x38c172),
            red: rgb(0xe5484d),
            yellow: rgb(0xf5b942),
        }
    }

    pub fn base(&self) -> Style {
        Style::default().fg(self.text).bg(self.bg)
    }

    pub fn dim(&self) -> Style {
        Style::default().fg(self.dim).bg(self.bg)
    }

    pub fn muted(&self) -> Style {
        Style::default().fg(self.muted).bg(self.bg)
    }

    pub fn surface(&self) -> Style {
        Style::default().fg(self.text).bg(self.surface)
    }

    pub fn accent_bold(&self) -> Style {
        Style::default()
            .fg(self.accent)
            .bg(self.bg)
            .add_modifier(Modifier::BOLD)
    }

    pub fn border(&self) -> Style {
        Style::default().fg(self.border).bg(self.bg)
    }

    pub fn border_focus(&self) -> Style {
        Style::default().fg(self.accent).bg(self.bg)
    }

    pub fn selected(&self) -> Style {
        Style::default()
            .fg(self.bg)
            .bg(self.accent)
            .add_modifier(Modifier::BOLD)
    }

    pub fn button_on(&self) -> Style {
        Style::default().fg(self.green).add_modifier(Modifier::BOLD)
    }

    pub fn button_off(&self) -> Style {
        Style::default().fg(self.muted)
    }

    pub fn rec(&self) -> Style {
        Style::default().fg(self.red).add_modifier(Modifier::BOLD)
    }

    pub fn meters(&self, level: f32) -> Style {
        if level > 0.9 {
            Style::default().fg(self.red)
        } else if level > 0.65 {
            Style::default().fg(self.yellow)
        } else {
            Style::default().fg(self.green)
        }
    }
}

/// Theme variant persisted in UI-local state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeKind {
    #[default]
    Rust,
    Slate,
}

impl ThemeKind {
    pub fn next(self) -> Self {
        match self {
            Self::Rust => Self::Slate,
            Self::Slate => Self::Rust,
        }
    }

    pub fn theme(self) -> Theme {
        match self {
            Self::Rust => Theme::rust(),
            Self::Slate => Theme::slate(),
        }
    }
}

/// Compact horizontal meter string, e.g. `█████░░░░░` filled from `0..=1`.
pub fn meter_bar(level: f32, width: usize) -> String {
    let level = if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = (level * width as f32).round() as usize;
    let mut s = String::with_capacity(width * 3);
    for i in 0..width {
        if i < filled {
            s.push('█')
        } else {
            s.push('░')
        }
    }
    s
}

/// Convert linear amplitude to a 0..=1 meter fraction with a -60..0 dB scale.
pub fn amp_to_meter(amp: f32) -> f32 {
    if !amp.is_finite() || amp <= 1e-5 {
        return 0.0;
    }
    let db = 20.0 * amp.log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_are_distinct_and_meter_bar_is_bounded() {
        assert_ne!(Theme::rust().accent, Theme::slate().accent);
        assert_eq!(meter_bar(0.0, 8).chars().count(), 8);
        assert_eq!(meter_bar(1.0, 8), "████████");
        assert_eq!(meter_bar(f32::NAN, 4), "░░░░");
    }

    #[test]
    fn amp_meter_follows_db_scale() {
        assert_eq!(amp_to_meter(0.0), 0.0);
        assert!((amp_to_meter(1.0) - 1.0).abs() < 1e-6);
        assert!((amp_to_meter(10f32.powf(-30.0 / 20.0)) - 0.5).abs() < 1e-3);
        assert_eq!(amp_to_meter(0.001), 0.0);
    }
}
