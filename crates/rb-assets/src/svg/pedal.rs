//! Stompbox SVG templates (the 12 classic pedals).
//!
//! Canvas: `180 x 230` for every pedal so a pedal rail renders at a uniform
//! tile aspect; the physical shape is expressed inside the canvas:
//! - `compact` — standard rounded stompbox (most pedals),
//! - `round` — Fuzz-Face style circular housing (`PedalId::Fuzz`),
//! - `wah` — narrow treadle body with a tilting rocker pedal (`PedalId::Wah`).
//!
//! The LED reflects `active` (true = engaged); rotary knobs show normalized
//! parameter values in `PedalId::params()` order. Bypassed pedals are dimmed.

use rb_types::PedalId;

use super::{ACCENT, AMBER, BG, KnobLook, canon01, f1, jewel, knob, mono, svg_open, text_ls};

const W: f32 = 180.0;
const H: f32 = 230.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Compact,
    Round,
    Wah,
}

struct PedalSpec {
    bg: &'static str,
    fg: &'static str,
    shape: Shape,
}

fn spec(id: PedalId) -> PedalSpec {
    match id {
        PedalId::NoiseGate => PedalSpec {
            bg: "#2b3038",
            fg: "#e5a93c",
            shape: Shape::Compact,
        },
        PedalId::Wah => PedalSpec {
            bg: "#1a1c22",
            fg: "#d4d7de",
            shape: Shape::Wah,
        },
        PedalId::Compressor => PedalSpec {
            bg: "#b43028",
            fg: "#f7e6d4",
            shape: Shape::Compact,
        },
        PedalId::Fuzz => PedalSpec {
            bg: "#9b2c2c",
            fg: "#f3e5cc",
            shape: Shape::Round,
        },
        PedalId::TubeScreamer => PedalSpec {
            bg: "#2a7849",
            fg: "#dcf7e3",
            shape: Shape::Compact,
        },
        PedalId::CleanBoost => PedalSpec {
            bg: "#222630",
            fg: ACCENT,
            shape: Shape::Compact,
        },
        PedalId::Phaser => PedalSpec {
            bg: "#d96b1f",
            fg: "#1a1410",
            shape: Shape::Compact,
        },
        PedalId::Flanger => PedalSpec {
            bg: "#2d495f",
            fg: "#80e5c8",
            shape: Shape::Compact,
        },
        PedalId::Chorus => PedalSpec {
            bg: "#2a68a8",
            fg: "#eaf6ff",
            shape: Shape::Compact,
        },
        PedalId::Rotary => PedalSpec {
            bg: "#5a3d28",
            fg: AMBER,
            shape: Shape::Compact,
        },
        PedalId::Delay => PedalSpec {
            bg: "#242830",
            fg: "#68c2c2",
            shape: Shape::Compact,
        },
        PedalId::Reverb => PedalSpec {
            bg: "#3a314a",
            fg: "#dac2fc",
            shape: Shape::Compact,
        },
    }
}

/// Dark veil drawn over bypassed pedals (same footprint as the housing).
fn bypass_veil(shape: Shape) -> String {
    match shape {
        Shape::Compact => format!(
            r##"<rect x="10" y="10" width="160" height="210" rx="16" fill="{BG}" fill-opacity="0.45"/>"##
        ),
        Shape::Round => {
            format!(r##"<circle cx="90" cy="115" r="88" fill="{BG}" fill-opacity="0.45"/>"##)
        }
        Shape::Wah => format!(
            r##"<rect x="34" y="10" width="112" height="210" rx="14" fill="{BG}" fill-opacity="0.45"/>"##
        ),
    }
}

fn body_svg(s: &PedalSpec, fill: &str, stroke: &str, stroke_opacity: f32) -> String {
    match s.shape {
        Shape::Compact => format!(
            r##"<rect class="body" data-shape="compact" x="10" y="10" width="160" height="210" rx="16" fill="{fill}" stroke="{stroke}" stroke-opacity="{}" stroke-width="2"/><rect x="15" y="15" width="150" height="200" rx="12" fill="none" stroke="#000000" stroke-opacity="0.25" stroke-width="1"/>"##,
            f1(stroke_opacity)
        ),
        Shape::Round => {
            let mut out = format!(
                r##"<circle class="body" data-shape="round" cx="90" cy="115" r="88" fill="{fill}" stroke="{stroke}" stroke-opacity="{}" stroke-width="2"/><circle cx="90" cy="115" r="83" fill="none" stroke="#000000" stroke-opacity="0.25" stroke-width="1"/>"##,
                f1(stroke_opacity)
            );
            for (dx, dy) in [(-52.0, -52.0), (52.0, -52.0), (-52.0, 52.0), (52.0, 52.0)] {
                out.push_str(&format!(
                    r##"<circle cx="{}" cy="{}" r="2.6" fill="#000000" fill-opacity="0.35"/>"##,
                    f1(90.0 + dx),
                    f1(115.0 + dy)
                ));
            }
            out
        }
        Shape::Wah => format!(
            r##"<rect class="body" data-shape="wah" x="34" y="10" width="112" height="210" rx="14" fill="{fill}" stroke="{stroke}" stroke-opacity="{}" stroke-width="2"/><rect x="38" y="14" width="104" height="202" rx="11" fill="none" stroke="#000000" stroke-opacity="0.25" stroke-width="1"/>"##,
            f1(stroke_opacity)
        ),
    }
}

fn footswitch(cx: f32, cy: f32, r: f32) -> String {
    format!(
        concat!(
            r##"<circle cx="{cx}" cy="{cy}" r="{ro}" fill="#181a1f" stroke="#0b0c0f" stroke-width="1.5"/>"##,
            r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="#8f96a6" stroke="#22252e" stroke-width="2"/>"##,
            r##"<circle cx="{hx}" cy="{hy}" r="{hr}" fill="#eef1f6" fill-opacity="0.75"/>"##,
            r##"<circle cx="{cx}" cy="{cy}" r="{rc}" fill="#6b7280" fill-opacity="0.55"/>"##
        ),
        cx = f1(cx),
        cy = f1(cy),
        r = f1(r),
        ro = f1(r + 2.5),
        hx = f1(cx - r * 0.28),
        hy = f1(cy - r * 0.28),
        hr = f1(r * 0.42),
        rc = f1(r * 0.3)
    )
}

/// Split `n` knobs over two balanced rows (`[3,2]`, `[3,3]`, `[2,2]`).
fn split_rows(n: usize) -> [usize; 2] {
    let first = n.div_ceil(2);
    [first, n - first]
}

/// Knob centers `(cx, cy, r)` for `n` params on `shape`.
fn knob_layout(n: usize, shape: Shape) -> Vec<(f32, f32, f32)> {
    let mut out = Vec::with_capacity(n);
    if n == 0 || shape == Shape::Wah {
        return out;
    }
    match shape {
        Shape::Compact => match n {
            1 => out.push((90.0, 92.0, 26.0)),
            2 => {
                out.push((64.0, 92.0, 23.0));
                out.push((116.0, 92.0, 23.0));
            }
            3 => {
                out.push((40.0, 92.0, 22.0));
                out.push((90.0, 92.0, 22.0));
                out.push((140.0, 92.0, 22.0));
            }
            4 => {
                for i in 0..4 {
                    out.push((90.0 + (i as f32 - 1.5) * 37.0, 92.0, 17.0));
                }
            }
            _ => {
                let rows = split_rows(n);
                for (row, &count) in rows.iter().enumerate() {
                    let cy = if row == 0 { 73.0 } else { 120.0 };
                    for j in 0..count {
                        let cx = 90.0 + (j as f32 - (count as f32 - 1.0) * 0.5) * 42.0;
                        out.push((cx, cy, 15.0));
                    }
                }
            }
        },
        Shape::Round => {
            if n <= 3 {
                let r = if n == 1 { 22.0 } else { 19.0 };
                let spacing = if n == 1 { 0.0 } else { 42.0 };
                for i in 0..n {
                    let cx = 90.0 + (i as f32 - (n as f32 - 1.0) * 0.5) * spacing;
                    out.push((cx, 96.0, r));
                }
            } else {
                let rows = split_rows(n);
                for (row, &count) in rows.iter().enumerate() {
                    let cy = if row == 0 { 80.0 } else { 118.0 };
                    for j in 0..count {
                        let cx = 90.0 + (j as f32 - (count as f32 - 1.0) * 0.5) * 42.0;
                        out.push((cx, cy, 14.0));
                    }
                }
            }
        }
        Shape::Wah => {}
    }
    out
}

fn title_plate(shape: Shape, s: &PedalSpec, label: &str) -> String {
    let (x, y, w, h, baseline, size) = match shape {
        Shape::Compact => (27.0, 150.0, 126.0, 26.0, 168.5, 13.0),
        Shape::Round => (38.0, 140.0, 104.0, 22.0, 155.5, 11.5),
        Shape::Wah => (48.0, 184.0, 84.0, 20.0, 198.0, 12.0),
    };
    format!(
        r##"<rect x="{}" y="{}" width="{}" height="{}" rx="4" fill="#000000" fill-opacity="0.30"/>"##,
        f1(x),
        f1(y),
        f1(w),
        f1(h)
    ) + &text_ls(90.0, baseline, size, s.fg, "middle", 1.0, label)
}

fn led_pos(shape: Shape) -> (f32, f32, f32) {
    match shape {
        Shape::Compact => (90.0, 32.0, 6.5),
        Shape::Round => (90.0, 52.0, 6.0),
        Shape::Wah => (90.0, 24.0, 5.5),
    }
}

fn render_knobs(out: &mut String, id: PedalId, s: &PedalSpec, shape: Shape, params: &[f32]) {
    let specs = id.params();
    let positions = knob_layout(specs.len(), shape);
    // Captions only fit comfortably under one to three large knobs.
    let single_row = positions.len() <= 3 && matches!(shape, Shape::Compact | Shape::Round);
    for (i, &(cx, cy, r)) in positions.iter().enumerate() {
        let raw = params.get(i).copied().unwrap_or(specs[i].default);
        let value = canon01(raw);
        let look = KnobLook {
            pointer: AMBER,
            tick: s.fg,
            highlight: false,
        };
        // Single-row layouts have room for per-knob parameter captions.
        if single_row {
            let label_y = if shape == Shape::Round {
                cy + r + 11.0
            } else {
                cy + r + 12.0
            };
            out.push_str(&text_ls(
                cx,
                label_y,
                7.5,
                s.fg,
                "middle",
                0.4,
                specs[i].label,
            ));
        }
        out.push_str(&knob(cx, cy, r, value, &look));
    }
}

fn render_wah(out: &mut String, id: PedalId, s: &PedalSpec, params: &[f32]) {
    let specs = id.params();
    let values: Vec<f32> = specs
        .iter()
        .enumerate()
        .map(|(i, sp)| canon01(params.get(i).copied().unwrap_or(sp.default)))
        .collect();
    let tilt = (values.first().copied().unwrap_or(0.5) - 0.5) * 14.0;

    // Pivot screws either side of the treadle.
    out.push_str(
        r##"<circle cx="36" cy="102" r="3.2" fill="#3a3f4d" stroke="#0b0c0f" stroke-width="1"/><circle cx="144" cy="102" r="3.2" fill="#3a3f4d" stroke="#0b0c0f" stroke-width="1"/>"##,
    );
    // Treadle plate tilts with the first parameter (frequency / heel-toe position).
    out.push_str(&format!(
        r##"<g id="treadle" transform="rotate({:.1} 90 102)"><ellipse cx="92" cy="169" rx="38" ry="5" fill="#000000" fill-opacity="0.35"/><rect x="48" y="39" width="84" height="126" rx="8" fill="#262932" stroke="#3f4454" stroke-width="1.5"/><line x1="58" y1="42" x2="122" y2="42" stroke="#ffffff" stroke-opacity="0.12" stroke-width="1"/>"##,
        f1(tilt)
    ));
    for y in [60.0, 79.0, 98.0, 117.0, 136.0] {
        out.push_str(&format!(
            r##"<line x1="62" y1="{}" x2="118" y2="{}" stroke="#4c5264" stroke-width="2.5" stroke-linecap="round"/>"##,
            f1(y),
            f1(y)
        ));
    }
    out.push_str("</g>");

    out.push_str(&title_plate(Shape::Wah, s, id.short_name()));
    let summary: Vec<String> = values.iter().map(|v| format!("{:.1}", v * 10.0)).collect();
    out.push_str(&mono(90.0, 217.0, 7.5, s.fg, "middle", &summary.join(" ")));
}

/// Build the SVG for a stompbox.
///
/// - `active`: true = engaged (LED lit, full color); false = bypassed (dimmed,
///   LED dark).
/// - `params`: normalized `0.0..=1.0` values in `id.params()` order; missing
///   entries fall back to each parameter's default, non-finite values to zero.
pub fn pedal_svg(id: PedalId, active: bool, params: &[f32]) -> String {
    let s = spec(id);
    let shape = s.shape;
    let mut out = String::with_capacity(4500);

    out.push_str(&svg_open(W, H, ""));
    out.push_str(&body_svg(&s, s.bg, "#ffffff", 0.28));

    // Subtle top sheen for the flat housings.
    match shape {
        Shape::Compact => out.push_str(
            r##"<line x1="24" y1="18" x2="156" y2="18" stroke="#ffffff" stroke-opacity="0.10" stroke-width="1.5" stroke-linecap="round"/>"##,
        ),
        Shape::Round => out.push_str(
            r##"<path d="M32 72 A70 70 0 0 1 104 36" fill="none" stroke="#ffffff" stroke-opacity="0.12" stroke-width="2" stroke-linecap="round"/>"##,
        ),
        Shape::Wah => out.push_str(
            r##"<line x1="46" y1="18" x2="134" y2="18" stroke="#ffffff" stroke-opacity="0.10" stroke-width="1.5" stroke-linecap="round"/>"##,
        ),
    }

    if shape == Shape::Wah {
        render_wah(&mut out, id, &s, params);
    } else {
        render_knobs(&mut out, id, &s, shape, params);
        out.push_str(&title_plate(shape, &s, id.short_name()));
        let (fx, fy, fr) = match shape {
            Shape::Round => (90.0, 184.0, 12.0),
            _ => (90.0, 200.0, 13.0),
        };
        out.push_str(&footswitch(fx, fy, fr));
    }

    // Bypassed pedals are colour-dimmed under a dark veil; the LED is drawn
    // afterwards so it stays visibly off.
    if !active {
        out.push_str(&bypass_veil(shape));
    }

    let (lx, ly, lr) = led_pos(shape);
    out.push_str(&jewel(lx, ly, lr, active, "#ff3b30"));

    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_pedals_have_valid_svg_and_are_distinct() {
        let mut seen = Vec::new();
        for id in PedalId::ALL {
            let svg = pedal_svg(id, true, &id.default_params());
            assert!(svg.starts_with("<svg "), "{id:?} missing <svg");
            assert!(svg.ends_with("</svg>"), "{id:?} missing closing tag");
            assert!(svg.contains(r#"width="180.0""#));
            assert!(svg.contains(r#"height="230.0""#));
            assert!(svg.contains(r#"viewBox="0 0 180.0 230.0""#));
            assert!(svg.contains(id.short_name()), "{id:?} missing title");
            assert!(!seen.contains(&svg), "{id:?} duplicates another pedal");
            seen.push(svg);
        }
        assert_eq!(seen.len(), 12);
    }

    #[test]
    fn shapes_distinguish_fuzz_and_wah() {
        let fuzz = pedal_svg(PedalId::Fuzz, true, &PedalId::Fuzz.default_params());
        assert!(fuzz.contains(r#"data-shape="round""#));
        assert!(fuzz.contains(r#"cx="90" cy="115" r="88""#));

        let wah = pedal_svg(PedalId::Wah, true, &PedalId::Wah.default_params());
        assert!(wah.contains(r#"data-shape="wah""#));
        assert!(wah.contains(r#"id="treadle""#));

        let ts = pedal_svg(
            PedalId::TubeScreamer,
            true,
            &PedalId::TubeScreamer.default_params(),
        );
        assert!(ts.contains(r#"data-shape="compact""#));
    }

    #[test]
    fn active_state_and_params_change_output() {
        let on = pedal_svg(PedalId::Delay, true, &PedalId::Delay.default_params());
        let off = pedal_svg(PedalId::Delay, false, &PedalId::Delay.default_params());
        assert_ne!(on, off);
        assert!(on.contains(r##"fill="#ff3b30""##), "LED lit when active");
        assert!(
            !off.contains(r##"fill="#ff3b30""##),
            "LED dark when bypassed"
        );

        let mut p = PedalId::Delay.default_params();
        let base = pedal_svg(PedalId::Delay, true, &p);
        p[0] = 0.9;
        assert_ne!(base, pedal_svg(PedalId::Delay, true, &p));

        // Wah treadle tilts with its first parameter.
        let w0 = pedal_svg(PedalId::Wah, true, &[0.0, 0.5, 0.5, 0.9]);
        let w1 = pedal_svg(PedalId::Wah, true, &[1.0, 0.5, 0.5, 0.9]);
        assert_ne!(w0, w1);
        assert!(w0.contains(r#"id="treadle""#));
    }

    #[test]
    fn non_finite_and_short_param_slices_are_safe() {
        let defaults = pedal_svg(PedalId::Fuzz, true, &PedalId::Fuzz.default_params());
        assert_eq!(defaults, pedal_svg(PedalId::Fuzz, true, &[]));

        let bad = [f32::NAN, f32::INFINITY, -5.0, 12.0];
        for id in PedalId::ALL {
            let svg = pedal_svg(id, false, &bad);
            assert!(svg.starts_with("<svg "));
            assert!(!svg.contains("NaN"));
            assert!(!svg.contains("inf"));
        }
    }
}
