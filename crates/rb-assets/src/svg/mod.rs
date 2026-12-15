//! Pure SVG template generators for the rusty-band hardware widgets.
//!
//! Every template is a self-contained, deterministic SVG string that fills its
//! whole viewBox with the theme background (`#0b0c0f`), so rasterized images are
//! fully opaque and letterbox-free in the terminal.
//!
//! - [`amp_svg`] — 7 amp heads with live knob angles, knob highlight and jewel lamp.
//! - [`cab_svg`] — 6 cabinets + external IR with model aspect ratio and SM57 marker.
//! - [`pedal_svg`] — 12 stompboxes (compact, round fuzz, narrow wah) with LED/params.

mod amp;
mod cab;
mod pedal;

pub use amp::amp_svg;
pub use cab::cab_svg;
pub use pedal::pedal_svg;

/// Font stack embedded in every template (resolved from fonts loaded by the renderer).
pub(crate) const FONT: &str = "Arial, 'DejaVu Sans', Helvetica, sans-serif";
/// Monospace stack for numeric readouts.
pub(crate) const MONO: &str = "Menlo, 'DejaVu Sans Mono', Consolas, monospace";

/// Theme background (UI_SPEC Rust `bg`).
pub(crate) const BG: &str = "#0b0c0f";
/// Theme accent (UI_SPEC Rust `accent`).
pub(crate) const ACCENT: &str = "#f08826";
/// Theme amber used for knob pointers and values.
pub(crate) const AMBER: &str = "#f6c453";

/// Clamp a normalized value to `0.0..=1.0`.
///
/// Non-finite inputs collapse to `0.0` and `-0.0` is canonicalized to `0.0` so
/// that state hashes and rendered output always agree.
pub(crate) fn canon01(v: f32) -> f32 {
    if v.is_finite() {
        let c = v.clamp(0.0, 1.0);
        if c == 0.0 { 0.0 } else { c }
    } else {
        0.0
    }
}

/// Format a finite coordinate with one decimal place (no `-0.0`).
pub(crate) fn f1(v: f32) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let r = (v * 10.0).round() / 10.0;
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r:.1}")
}

/// Escape text for XML character data.
pub(crate) fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Open an SVG document whose viewBox already spans the full canvas, and paint
/// the opaque theme background.
pub(crate) fn svg_open(w: f32, h: f32, defs: &str) -> String {
    let (w, h) = (f1(w), f1(h));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" preserveAspectRatio="none"><defs>{defs}</defs><rect x="0" y="0" width="{w}" height="{h}" fill="{BG}"/>"#
    )
}

/// Bold sans-serif label centered/anchored at `(x, y)`.
pub(crate) fn text(
    x: f32,
    y: f32,
    size: f32,
    fill: &str,
    anchor: &str,
    content: &str,
) -> String {
    format!(
        r#"<text x="{}" y="{}" font-family="{FONT}" font-size="{}" font-weight="700" fill="{fill}" text-anchor="{anchor}">{}</text>"#,
        f1(x),
        f1(y),
        f1(size),
        esc(content)
    )
}

/// Bold sans-serif label with extra letter spacing.
pub(crate) fn text_ls(
    x: f32,
    y: f32,
    size: f32,
    fill: &str,
    anchor: &str,
    spacing: f32,
    content: &str,
) -> String {
    format!(
        r#"<text x="{}" y="{}" font-family="{FONT}" font-size="{}" font-weight="700" letter-spacing="{}" fill="{fill}" text-anchor="{anchor}">{}</text>"#,
        f1(x),
        f1(y),
        f1(size),
        f1(spacing),
        esc(content)
    )
}

/// Bold monospace numeric readout.
pub(crate) fn mono(
    x: f32,
    y: f32,
    size: f32,
    fill: &str,
    anchor: &str,
    content: &str,
) -> String {
    format!(
        r#"<text x="{}" y="{}" font-family="{MONO}" font-size="{}" font-weight="700" fill="{fill}" text-anchor="{anchor}">{}</text>"#,
        f1(x),
        f1(y),
        f1(size),
        esc(content)
    )
}

/// Visual style for a rotary knob.
pub(crate) struct KnobLook<'a> {
    /// Pointer stroke color (amber by default).
    pub pointer: &'a str,
    /// Tick-mark stroke color (usually the label color of the surface).
    pub tick: &'a str,
    /// Highlight ring + halo (selected control).
    pub highlight: bool,
}

/// Rotary knob centered at `(cx, cy)` with radius `r`.
///
/// `value` is normalized `0.0..=1.0`; `0` points to 7 o'clock, `1` to 5 o'clock.
pub(crate) fn knob(cx: f32, cy: f32, r: f32, value: f32, look: &KnobLook<'_>) -> String {
    let v = canon01(value);
    let angle = -135.0 + v * 270.0;
    let mut s = String::with_capacity(900);

    // 11 tick marks across the 270° sweep, drawn on the panel around the knob.
    for i in 0..11 {
        let a = (-135.0 + i as f32 * 27.0).to_radians();
        let (dx, dy) = (a.sin(), -a.cos());
        let r0 = r + 2.0;
        let r1 = r + 4.5;
        s.push_str(&format!(
            r##"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-opacity="0.55" stroke-width="1.3" stroke-linecap="round"/>"###,
            f1(cx + dx * r0),
            f1(cy + dy * r0),
            f1(cx + dx * r1),
            f1(cy + dy * r1),
            look.tick
        ));
    }
    if look.highlight {
        s.push_str(&format!(
            r##"<circle cx="{}" cy="{}" r="{}" fill="none" stroke="{ACCENT}" stroke-opacity="0.35" stroke-width="5"/>"###,
            f1(cx),
            f1(cy),
            f1(r + 1.5)
        ));
    }
    let ring = if look.highlight { ACCENT } else { "#2c303c" };
    let ring_w = if look.highlight { 2.6 } else { 1.6 };
    s.push_str(&format!(
        r##"<circle cx="{}" cy="{}" r="{}" fill="##14161c" stroke="{ring}" stroke-width="{ring_w}"/>"###,
        f1(cx),
        f1(cy),
        f1(r)
    ));
    s.push_str(&format!(
        r##"<circle cx="{}" cy="{}" r="{}" fill="##20232d" stroke="##62687a" stroke-width="1"/>"###,
        f1(cx),
        f1(cy),
        f1(r * 0.7)
    ));
    let pw = (r * 0.16).clamp(2.0, 4.0);
    s.push_str(&format!(
        r##"<g transform="rotate({:.1} {} {})"><line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="{}" stroke-linecap="round"/></g>"###,
        angle,
        f1(cx),
        f1(cy),
        f1(cx),
        f1(cy),
        f1(cx),
        f1(cy - r * 0.8),
        look.pointer,
        f1(pw)
    ));
    s
}

/// Jewel indicator lamp with halo when powered on.
pub(crate) fn jewel(cx: f32, cy: f32, r: f32, on: bool, color: &str) -> String {
    let mut s = String::with_capacity(400);
    if on {
        s.push_str(&format!(
            r##"<circle cx="{}" cy="{}" r="{}" fill="{color}" fill-opacity="0.30"/>"###,
            f1(cx),
            f1(cy),
            f1(r * 2.4)
        ));
        s.push_str(&format!(
            r##"<circle cx="{}" cy="{}" r="{}" fill="{color}" fill-opacity="0.50"/>"###,
            f1(cx),
            f1(cy),
            f1(r * 1.45)
        ));
    }
    s.push_str(&format!(
        r##"<circle cx="{}" cy="{}" r="{}" fill="##1b1d24" stroke="##0b0c0f" stroke-width="2"/>"###,
        f1(cx),
        f1(cy),
        f1(r + 1.8)
    ));
    let lens = if on { color } else { "#3a2024" };
    s.push_str(&format!(
        r##"<circle cx="{}" cy="{}" r="{}" fill="{lens}" stroke="##000000" stroke-opacity="0.5" stroke-width="1"/>"###,
        f1(cx),
        f1(cy),
        f1(r)
    ));
    if on {
        s.push_str(&format!(
            r##"<circle cx="{}" cy="{}" r="{}" fill="##ffffff" fill-opacity="0.65"/>"###,
            f1(cx - r * 0.3),
            f1(cy - r * 0.3),
            f1(r * 0.28)
        ));
    }
    s
}

/// Small panel toggle switch with a caption underneath.
pub(crate) fn toggle(x: f32, y: f32, caption: &str, on: bool, caption_fill: &str) -> String {
    let lever_y = if on { y + 3.0 } else { y + 9.0 };
    format!(
        concat!(
            r##"<rect x="{}" y="{}" width="12" height="22" rx="2" fill="##181a1f" stroke="##444a57" stroke-width="1"/>"###,
            r##"<rect x="{}" y="{}" width="8" height="8" rx="1" fill="{}"/>"###,
            r##"<text x="{}" y="{}" font-family="{FONT}" font-size="7.5" font-weight="700" fill="{caption_fill}" text-anchor="middle">{}</text>"##
        ),
        f1(x),
        f1(y),
        f1(x + 2.0),
        f1(lever_y),
        if on { "#c8cdd6" } else { "#6b7280" },
        f1(x + 6.0),
        f1(y + 35.0),
        esc(caption)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canon01_handles_non_finite_and_negative_zero() {
        assert_eq!(canon01(0.5), 0.5);
        assert_eq!(canon01(-3.0), 0.0);
        assert_eq!(canon01(9.0), 1.0);
        assert_eq!(canon01(f32::NAN), 0.0);
        assert_eq!(canon01(f32::INFINITY), 0.0);
        assert_eq!(canon01(-0.0).to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn esc_escapes_xml_metacharacters() {
        assert_eq!(esc("A&B<C>\"'\""), "A&amp;B&lt;C&gt;&quot;&apos;&quot;");
    }

    #[test]
    fn svg_open_paints_opaque_background() {
        let s = svg_open(100.0, 50.0, "");
        assert!(s.contains(r#"viewBox="0 0 100.0 50.0""#));
        assert!(s.contains(r#"fill="#0b0c0f""#));
    }
}
