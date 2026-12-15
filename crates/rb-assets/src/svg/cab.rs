//! Cabinet SVG templates (6 golden-era cabs + the external IR slot).
//!
//! Canvas: height `250`, width `250 * CabId::aspect_width()` so the TUI can
//! render every cab at the same pixel height as the amp while preserving each
//! model's realistic width (4x12 wide, 2x12 medium, 1x10/1x12 narrow).
//! The grille carries the speaker array (or the IR display for `ExternalIr`)
//! and a dynamic SM57 marker driven by `mic_pos` (`0` = edge, `1` = centre).

use rb_types::CabId;

use super::{ACCENT, AMBER, canon01, f1, svg_open, text, text_ls};

const H: f32 = 250.0;

#[derive(Clone, Copy)]
struct CabSpec {
    body: &'static str,
    grille: &'static str,
    piping: &'static str,
    cone: &'static str,
    /// Speaker count; `0` renders the external-IR display instead.
    speakers: usize,
    /// Relative cone size (1x10 is smaller than 1x12).
    scale: f32,
}

fn spec(id: CabId) -> CabSpec {
    match id {
        CabId::Marshall => CabSpec {
            body: "#161619",
            grille: "#26221e",
            piping: "#e5d5b5",
            cone: "#2b3d2d",
            speakers: 4,
            scale: 1.0,
        },
        CabId::Wem => CabSpec {
            body: "#191b21",
            grille: "#252831",
            piping: "#d2d7e0",
            cone: "#323644",
            speakers: 4,
            scale: 1.0,
        },
        CabId::Vox => CabSpec {
            body: "#1d1917",
            grille: "#3b2b22",
            piping: "#d4b475",
            cone: "#28456c",
            speakers: 2,
            scale: 1.0,
        },
        CabId::Fender => CabSpec {
            body: "#151518",
            grille: "#2b2e36",
            piping: "#cfd4dc",
            cone: "#39414d",
            speakers: 2,
            scale: 1.0,
        },
        CabId::Supro => CabSpec {
            body: "#26303d",
            grille: "#384454",
            piping: "#d9e2ec",
            cone: "#2c323b",
            speakers: 1,
            scale: 0.88,
        },
        CabId::Tweed => CabSpec {
            body: "#b48a4d",
            grille: "#694a26",
            piping: "#8c6530",
            cone: "#3a2d20",
            speakers: 1,
            scale: 1.0,
        },
        CabId::ExternalIr => CabSpec {
            body: "#141820",
            grille: "#1b2230",
            piping: "#5fb3b3",
            cone: "#2a6f7a",
            speakers: 0,
            scale: 1.0,
        },
    }
}

fn cloth_defs(s: &CabSpec, id: CabId) -> String {
    let step = match id {
        CabId::Vox | CabId::Tweed => 7,
        CabId::ExternalIr => 12,
        _ => 8,
    };
    let half = step / 2;
    format!(
        r##"<pattern id="cab-cloth" width="{step}" height="{step}" patternUnits="userSpaceOnUse"><rect width="{step}" height="{step}" fill="{}"/><path d="M0 0H{step}M0 {half}H{step}" stroke="#ffffff" stroke-opacity="0.055" stroke-width="1"/><path d="M0 0V{step}M{half} 0V{step}" stroke="#000000" stroke-opacity="0.32" stroke-width="1"/></pattern>"##,
        s.grille
    )
}

fn speaker(cx: f32, cy: f32, r: f32, cone: &str) -> String {
    format!(
        concat!(
            r##"<circle class="speaker" cx="{cx}" cy="{cy}" r="{r}" fill="#0e1014" stroke="#000000" stroke-opacity="0.8" stroke-width="2"/>"##,
            r##"<circle cx="{cx}" cy="{cy}" r="{r88}" fill="#191c22" stroke="{pipe}" stroke-opacity="0.45" stroke-width="1.5"/>"##,
            r##"<circle cx="{cx}" cy="{cy}" r="{r82}" fill="{cone}" fill-opacity="0.92" stroke="#000000" stroke-opacity="0.45" stroke-width="1.5"/>"##,
            r##"<circle cx="{cx}" cy="{cy}" r="{r56}" fill="none" stroke="#000000" stroke-opacity="0.35" stroke-width="1.5"/>"##,
            r##"<circle cx="{cx}" cy="{cy}" r="{r46}" fill="none" stroke="#ffffff" stroke-opacity="0.07" stroke-width="1.2"/>"##,
            r##"<circle cx="{cx}" cy="{cy}" r="{r25}" fill="#13151a" stroke="#454a57" stroke-width="1.2"/>"##,
            r##"<circle cx="{hx}" cy="{hy}" r="{hr}" fill="#ffffff" fill-opacity="0.06"/>"##
        ),
        cx = f1(cx),
        cy = f1(cy),
        r = f1(r),
        r88 = f1(r * 0.88),
        r82 = f1(r * 0.82),
        r56 = f1(r * 0.56),
        r46 = f1(r * 0.46),
        r25 = f1(r * 0.25),
        hx = f1(cx - r * 0.1),
        hy = f1(cy - r * 0.1),
        hr = f1(r * 0.18),
        pipe = "#c9ced8",
        cone = cone
    )
}

fn mic_marker(x: f32, y: f32) -> String {
    format!(
        r##"<g id="mic-marker" transform="translate({x} {y}) rotate(-24)"><ellipse cx="2" cy="6" rx="11" ry="3.5" fill="#000000" fill-opacity="0.45"/><rect x="-6" y="-26" width="18" height="14" rx="4" fill="#3a3d46" stroke="#111111" stroke-width="1"/><rect x="-6" y="-14" width="18" height="26" rx="5" fill="#e6e4df" stroke="#111111" stroke-width="1.2"/><rect x="-6" y="-3" width="18" height="5" fill="{ACCENT}"/><rect x="-2" y="10" width="10" height="16" rx="3" fill="#23262e" stroke="#111111" stroke-width="1"/></g>"##,
        x = f1(x),
        y = f1(y)
    )
}

/// Build the SVG for a cabinet (or the external-IR slot).
///
/// `mic_pos` is normalized `0.0..=1.0` (`0` = speaker edge, `0.5` = neutral,
/// `1` = centre); non-finite values collapse to `0.0`.
pub fn cab_svg(id: CabId, mic_pos: f32) -> String {
    let s = spec(id);
    let w = H * id.aspect_width();
    let mp = canon01(mic_pos);
    let mut out = String::with_capacity(5000);

    out.push_str(&svg_open(w, H, &cloth_defs(&s, id)));

    // Tolex cabinet with piping.
    out.push_str(&format!(
        r##"<rect x="4" y="4" width="{}" height="242" rx="14" fill="{}" stroke="{}" stroke-width="2.5"/><rect x="8" y="8" width="{}" height="234" rx="11" fill="none" stroke="#ffffff" stroke-opacity="0.07" stroke-width="1"/>"##,
        f1(w - 8.0),
        s.body,
        s.piping,
        f1(w - 16.0)
    ));

    // Grille cloth face.
    let gx = 18.0;
    let gy = 20.0;
    let gw = w - 36.0;
    let gh = 170.0;
    out.push_str(&format!(
        r##"<rect x="{}" y="{}" width="{}" height="{}" rx="6" fill="url(#cab-cloth)" stroke="{}" stroke-width="1.5"/>"##,
        f1(gx),
        f1(gy),
        f1(gw),
        f1(gh),
        s.piping
    ));

    // Speaker area (below the badge strip).
    let area_top = gy + 24.0;
    let area_h = gh - 30.0;

    let mut mic_x = None;
    let mut mic_y = None;

    if s.speakers == 0 {
        // External IR: a scope screen with an impulse-response decay trace.
        let sx = gx + 22.0;
        let sy = area_top + 4.0;
        let sw = gw - 44.0;
        let sh = area_h - 12.0;
        out.push_str(&format!(
            r##"<rect x="{}" y="{}" width="{}" height="{}" rx="6" fill="#0c1016" stroke="{}" stroke-opacity="0.7" stroke-width="1.5"/>"##,
            f1(sx),
            f1(sy),
            f1(sw),
            f1(sh),
            s.piping
        ));
        for i in 1..4 {
            let y = sy + sh * i as f32 / 4.0;
            out.push_str(&format!(
                r##"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#ffffff" stroke-opacity="0.07" stroke-width="1"/>"##,
                f1(sx + 6.0),
                f1(y),
                f1(sx + sw - 6.0),
                f1(y)
            ));
        }
        for i in 1..5 {
            let x = sx + sw * i as f32 / 5.0;
            out.push_str(&format!(
                r##"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#ffffff" stroke-opacity="0.05" stroke-width="1"/>"##,
                f1(x),
                f1(sy + 6.0),
                f1(x),
                f1(sy + sh - 16.0)
            ));
        }
        let cy = sy + (sh - 16.0) * 0.52;
        let bars = 26;
        let x0 = sx + 12.0;
        let span = sw - 24.0;
        let max_amp = (sh - 30.0) * 0.5;
        for i in 0..bars {
            let t = i as f32;
            let env = (-0.17 * (t - 2.0).max(0.0)).exp();
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            let amp = if i == 2 {
                max_amp
            } else {
                max_amp * 0.82 * env * sign
            };
            let x = x0 + span * (i as f32 + 0.5) / bars as f32;
            out.push_str(&format!(
                r##"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{}" stroke-width="2" stroke-linecap="round"/>"##,
                f1(x),
                f1(cy - amp),
                f1(x),
                f1(cy - amp * 0.25),
                if i == 2 { AMBER } else { s.piping }
            ));
        }
        // Probe cursor driven by mic_pos.
        let px = sx + 14.0 + mp * (sw - 28.0);
        out.push_str(&format!(
            r##"<line id="ir-probe" x1="{}" y1="{}" x2="{}" y2="{}" stroke="{ACCENT}" stroke-width="2"/><circle cx="{}" cy="{}" r="4" fill="{ACCENT}" stroke="#0b0c0f" stroke-width="1.5"/>"##,
            f1(px),
            f1(sy + 8.0),
            f1(px),
            f1(sy + sh - 18.0),
            f1(px),
            f1(sy + 8.0)
        ));
        out.push_str(&text_ls(
            sx + sw * 0.5,
            sy + sh - 6.0,
            7.5,
            s.piping,
            "middle",
            1.0,
            "IMPULSE RESPONSE",
        ));
    } else {
        let (cols, rows) = match s.speakers {
            4 => (2usize, 2usize),
            2 => (2, 1),
            _ => (1, 1),
        };
        let cell_w = gw / cols as f32;
        let cell_h = area_h / rows as f32;
        let r = 0.46 * cell_w.min(cell_h) * s.scale;
        let mut centers = Vec::with_capacity(s.speakers);
        for r_i in 0..rows {
            for c_i in 0..cols {
                let cx = gx + cell_w * (c_i as f32 + 0.5);
                let cy = area_top + cell_h * (r_i as f32 + 0.5);
                centers.push((cx, cy));
                out.push_str(&speaker(cx, cy, r, s.cone));
            }
        }
        // Anchor the mic on the last speaker (bottom-right for 4x12, right for
        // 2x12, the single cone for 1x10 / 1x12).
        if let Some(&(ax, ay)) = centers.last() {
            mic_x = Some(ax + (0.5 - mp) * r * 0.95);
            mic_y = Some(ay + r * 0.32);
        }
    }

    // Brand badge (overlays the top of the grille).
    let bw = (gw - 60.0).clamp(96.0, 144.0);
    let bx = (w - bw) * 0.5;
    out.push_str(&format!(
        r##"<rect x="{}" y="25" width="{}" height="22" rx="3" fill="#0f1014" fill-opacity="0.92" stroke="{}" stroke-opacity="0.6" stroke-width="1"/>"##,
        f1(bx),
        f1(bw),
        s.piping
    ));
    out.push_str(&text_ls(
        w * 0.5,
        40.5,
        10.0,
        s.piping,
        "middle",
        1.0,
        id.short_name(),
    ));

    if let (Some(mx), Some(my)) = (mic_x, mic_y) {
        out.push_str(&mic_marker(mx, my));
    }

    // Bottom control bezel: mic model, position readout and position bar.
    let bx0 = 18.0;
    let by0 = 196.0;
    let bw0 = w - 36.0;
    out.push_str(&format!(
        r##"<rect x="{}" y="{}" width="{}" height="42" rx="4" fill="#0d0e12" stroke="#ffffff" stroke-opacity="0.12" stroke-width="1"/>"##,
        f1(bx0),
        f1(by0),
        f1(bw0)
    ));
    let cap = if s.speakers == 0 {
        "IR PROBE"
    } else {
        "SM57 MIC"
    };
    out.push_str(&text_ls(
        bx0 + 10.0,
        by0 + 16.0,
        8.5,
        s.piping,
        "start",
        0.7,
        cap,
    ));
    out.push_str(&text(
        bx0 + bw0 - 10.0,
        by0 + 16.0,
        9.5,
        AMBER,
        "end",
        &format!("{:.1}", mp * 10.0),
    ));
    let track_x = bx0 + 10.0;
    let track_w = bw0 - 20.0;
    let track_y = by0 + 24.0;
    let track_h = 7.0;
    out.push_str(&format!(
        r##"<rect x="{}" y="{}" width="{}" height="{}" rx="3.5" fill="#1c2029" stroke="#000000" stroke-opacity="0.5" stroke-width="1"/>"##,
        f1(track_x),
        f1(track_y),
        f1(track_w),
        f1(track_h)
    ));
    let dot_x = track_x + 3.5 + mp * (track_w - 7.0);
    out.push_str(&format!(
        r##"<circle cx="{}" cy="{}" r="5" fill="{ACCENT}" stroke="#0b0c0f" stroke-width="1.5"/>"##,
        f1(dot_x),
        f1(track_y + track_h * 0.5)
    ));

    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_cabs() -> Vec<CabId> {
        let mut v = CabId::ALL.to_vec();
        v.push(CabId::ExternalIr);
        v
    }

    #[test]
    fn all_cabs_have_valid_svg_and_distinct_output() {
        let mut seen = Vec::new();
        for id in all_cabs() {
            let svg = cab_svg(id, 0.4);
            assert!(svg.starts_with("<svg "), "{id:?} missing <svg");
            assert!(svg.ends_with("</svg>"), "{id:?} missing closing tag");
            let expected_w = 250.0 * id.aspect_width();
            let width_attr = format!(r#"width="{}""#, f1(expected_w));
            assert!(svg.contains(&width_attr), "{id:?} missing {width_attr}");
            assert!(svg.contains(r#"height="250.0""#));
            assert!(svg.contains(r#"viewBox="0 0 "#));
            assert!(svg.contains(id.short_name()));
            assert!(!seen.contains(&svg), "{id:?} duplicates another cab");
            seen.push(svg);
        }
        assert_eq!(seen.len(), 7);
    }

    #[test]
    fn speaker_counts_match_cab_models() {
        let expected = [
            (CabId::Marshall, 4),
            (CabId::Wem, 4),
            (CabId::Vox, 2),
            (CabId::Fender, 2),
            (CabId::Supro, 1),
            (CabId::Tweed, 1),
            (CabId::ExternalIr, 0),
        ];
        for (id, n) in expected {
            let svg = cab_svg(id, 0.5);
            assert_eq!(svg.matches(r#"class="speaker""#).count(), n, "{id:?}");
        }
        assert!(cab_svg(CabId::ExternalIr, 0.5).contains("IMPULSE RESPONSE"));
        assert!(cab_svg(CabId::Marshall, 0.5).contains(r#"id="mic-marker""#));
    }

    #[test]
    fn mic_pos_moves_marker_and_handles_extremes() {
        let edge = cab_svg(CabId::Marshall, 0.0);
        let mid = cab_svg(CabId::Marshall, 0.5);
        let centre = cab_svg(CabId::Marshall, 1.0);
        assert_ne!(edge, mid);
        assert_ne!(mid, centre);
        assert_ne!(edge, centre);
        assert!(edge.contains(r#"class="speaker""#));

        // Out-of-range clamps to 0/1; NaN collapses to 0 without panicking.
        assert_eq!(cab_svg(CabId::Vox, -2.0), cab_svg(CabId::Vox, 0.0));
        assert_eq!(cab_svg(CabId::Vox, 9.0), cab_svg(CabId::Vox, 1.0));
        let nan = cab_svg(CabId::Vox, f32::NAN);
        assert_eq!(nan, cab_svg(CabId::Vox, 0.0));
        assert!(!nan.contains("NaN"));
    }
}
