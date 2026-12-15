//! Amp head SVG templates (the 7 golden-era models).
//!
//! Canvas: `600 x 250` (2.4:1 head-panel proportion). The tolex chassis carries
//! a grille cloth strip with brand badge, plus a faceplate with PWR/STBY toggles,
//! a jewel lamp (powered state), one live rotary knob per `AmpId::controls()`
//! entry, and input jacks.

use rb_types::AmpId;

use super::{
    ACCENT, AMBER, KnobLook, canon01, f1, jewel, knob, svg_open, text, text_ls, toggle,
};

const W: f32 = 600.0;
const H: f32 = 250.0;

#[derive(Clone, Copy)]
enum Grille {
    Weave,
    Diamond,
}

struct AmpSpec {
    brand: &'static str,
    model: &'static str,
    body: &'static str,
    trim: &'static str,
    panel: &'static str,
    panel_text: &'static str,
    grille: &'static str,
    piping: &'static str,
    led: &'static str,
    grille_style: Grille,
    inputs: usize,
    pointer: &'static str,
    light_panel: bool,
}

fn spec(id: AmpId) -> AmpSpec {
    match id {
        AmpId::Plexi => AmpSpec {
            brand: "MARSHALL",
            model: "1959 SUPER LEAD",
            body: "#161619",
            trim: "#d4a24c",
            panel: "#cfa047",
            panel_text: "#14120e",
            grille: "#221f1c",
            piping: "#e5d5b5",
            led: "#e53935",
            grille_style: Grille::Weave,
            inputs: 4,
            pointer: ACCENT,
            light_panel: true,
        },
        AmpId::Jcm800 => AmpSpec {
            brand: "MARSHALL",
            model: "JCM800 2203",
            body: "#151518",
            trim: "#c79b44",
            panel: "#b88c38",
            panel_text: "#12100c",
            grille: "#1d1b19",
            piping: "#d9ccb2",
            led: "#ff3b30",
            grille_style: Grille::Weave,
            inputs: 2,
            pointer: ACCENT,
            light_panel: true,
        },
        AmpId::Hiwatt => AmpSpec {
            brand: "HIWATT",
            model: "CUSTOM 100 DR103",
            body: "#1a1c21",
            trim: "#d8dce2",
            panel: "#16181d",
            panel_text: "#e6e8ec",
            grille: "#23262e",
            piping: "#e2e6ee",
            led: "#ff9500",
            grille_style: Grille::Weave,
            inputs: 4,
            pointer: AMBER,
            light_panel: false,
        },
        AmpId::Vox => AmpSpec {
            brand: "VOX",
            model: "AC30 TOP BOOST",
            body: "#1d1917",
            trim: "#c8a96e",
            panel: "#5e1b1b",
            panel_text: "#f4e8d1",
            grille: "#3a2b22",
            piping: "#d4b475",
            led: "#ff3b30",
            grille_style: Grille::Diamond,
            inputs: 3,
            pointer: AMBER,
            light_panel: false,
        },
        AmpId::Supro => AmpSpec {
            brand: "SUPRO",
            model: "THUNDERBOLT 1624T",
            body: "#26303d",
            trim: "#c9d4e0",
            panel: "#1b222c",
            panel_text: "#e6edf5",
            grille: "#384454",
            piping: "#d9e2ec",
            led: AMBER,
            grille_style: Grille::Weave,
            inputs: 2,
            pointer: AMBER,
            light_panel: false,
        },
        AmpId::Tweed => AmpSpec {
            brand: "FENDER",
            model: "5E3 TWEED DELUXE",
            body: "#b48a4d",
            trim: "#6e4e23",
            panel: "#cdd3da",
            panel_text: "#17191d",
            grille: "#694a26",
            piping: "#8c6530",
            led: "#e5484d",
            grille_style: Grille::Weave,
            inputs: 4,
            pointer: ACCENT,
            light_panel: true,
        },
        AmpId::Twin => AmpSpec {
            brand: "FENDER",
            model: "TWIN REVERB",
            body: "#151518",
            trim: "#cfd4dc",
            panel: "#15171c",
            panel_text: "#e8e6e1",
            grille: "#2c3038",
            piping: "#cfd4dc",
            led: "#e5484d",
            grille_style: Grille::Diamond,
            inputs: 2,
            pointer: AMBER,
            light_panel: false,
        },
    }
}

fn grille_defs(s: &AmpSpec) -> String {
    match s.grille_style {
        Grille::Weave => format!(
            r##"<pattern id="amp-grille" width="10" height="10" patternUnits="userSpaceOnUse"><rect width="10" height="10" fill="{}"/><path d="M0 0H10M0 5H10" stroke="#ffffff" stroke-opacity="0.055" stroke-width="1"/><path d="M0 0V10M5 0V10" stroke="#000000" stroke-opacity="0.30" stroke-width="1"/></pattern>"##,
            s.grille
        ),
        Grille::Diamond => format!(
            r##"<pattern id="amp-grille" width="14" height="14" patternUnits="userSpaceOnUse"><rect width="14" height="14" fill="{}"/><path d="M7 0L14 7L7 14L0 7Z" fill="none" stroke="{}" stroke-opacity="0.30" stroke-width="1.2"/><circle cx="7" cy="7" r="1.2" fill="{}" fill-opacity="0.45"/></pattern>"##,
            s.grille, s.piping, s.piping
        ),
    }
}

/// Build the SVG for an amp head.
///
/// - `knobs`: normalized `0.0..=1.0` positions in `id.controls()` order; missing
///   entries fall back to each control's default, non-finite values to `0.0`.
/// - `selected_knob`: optional index to highlight (out-of-range is ignored).
/// - `powered`: jewel lamp + switch state.
pub fn amp_svg(id: AmpId, knobs: &[f32], selected_knob: Option<usize>, powered: bool) -> String {
    let s = spec(id);
    let controls = id.controls();
    let n = controls.len();
    let selected = selected_knob.filter(|&i| i < n);
    let mut out = String::with_capacity(6000);

    out.push_str(&svg_open(W, H, &grille_defs(&s)));

    // Tolex chassis.
    out.push_str(&format!(
        r##"<rect x="5" y="5" width="590" height="240" rx="16" fill="{}" stroke="{}" stroke-width="3"/><rect x="9" y="9" width="582" height="232" rx="13" fill="none" stroke="#ffffff" stroke-opacity="0.07" stroke-width="1"/>"##,
        s.body, s.trim
    ));

    // Grille cloth strip.
    out.push_str(&format!(
        r##"<rect x="22" y="20" width="556" height="78" rx="6" fill="url(#amp-grille)" stroke="{}" stroke-width="1.5"/>"##,
        s.piping
    ));
    let model_fill = if s.light_panel { s.panel_text } else { s.piping };
    out.push_str(&text_ls(36.0, 64.0, 8.5, model_fill, "start", 1.0, s.model));
    out.push_str(&text_ls(
        564.0,
        64.0,
        8.0,
        s.piping,
        "end",
        0.8,
        "8x OVERSAMPLED",
    ));
    out.push_str(&format!(
        r##"<rect x="205" y="32" width="190" height="36" rx="4" fill="#0c0c0f" stroke="{}" stroke-width="1.6"/>"##,
        s.trim
    ));
    out.push_str(&text_ls(300.0, 57.0, 20.0, s.trim, "middle", 3.2, s.brand));

    // Faceplate.
    out.push_str(&format!(
        r##"<rect x="22" y="108" width="556" height="126" rx="6" fill="{}" stroke="#000000" stroke-opacity="0.65" stroke-width="1.5"/><line x1="28" y1="111" x2="572" y2="111" stroke="#ffffff" stroke-opacity="0.20" stroke-width="1"/>"##,
        s.panel
    ));

    // Power cluster: PWR, STBY, jewel lamp.
    out.push_str(&toggle(38.0, 124.0, "PWR", powered, s.panel_text));
    out.push_str(&toggle(62.0, 124.0, "STBY", powered, s.panel_text));
    out.push_str(&jewel(94.0, 136.0, 7.0, powered, s.led));
    out.push_str(&format!(
        r##"<line x1="112" y1="118" x2="112" y2="224" stroke="#000000" stroke-opacity="0.28" stroke-width="1"/>"##
    ));

    // Knob field.
    let kx0 = 118.0;
    let kx1 = 526.0;
    let spacing = (kx1 - kx0) / n.max(1) as f32;
    let radius = match n {
        0..=2 => 29.0,
        3..=4 => 26.0,
        5 => 23.0,
        _ => 20.0,
    };
    let label_size = if n >= 6 {
        8.0
    } else if n >= 4 {
        9.5
    } else {
        10.5
    };
    let knob_cy = 176.0;
    let tick = s.panel_text;

    if let Some(sel) = selected {
        let cx = kx0 + spacing * (sel as f32 + 0.5);
        out.push_str(&format!(
            r##"<rect x="{}" y="118" width="{}" height="110" rx="5" fill="{ACCENT}" fill-opacity="0.14" stroke="{ACCENT}" stroke-width="1.2"/>"##,
            f1(cx - spacing * 0.5 + 3.0),
            f1(spacing - 6.0)
        ));
    }

    for (i, ctrl) in controls.iter().enumerate() {
        let raw = knobs.get(i).copied().unwrap_or(ctrl.default);
        let value = canon01(raw);
        let cx = kx0 + spacing * (i as f32 + 0.5);

        out.push_str(&text_ls(
            cx,
            131.0,
            label_size,
            s.panel_text,
            "middle",
            0.6,
            ctrl.label,
        ));
        let look = KnobLook {
            pointer: s.pointer,
            tick,
            highlight: selected == Some(i),
        };
        out.push_str(&knob(cx, knob_cy, radius, value, &look));

        // Numeric readout pill (0..10 scale, one decimal, like a real panel).
        out.push_str(&format!(
            r##"<rect x="{}" y="208" width="34" height="15" rx="3" fill="#0b0c0f" fill-opacity="0.82"/>"##,
            f1(cx - 17.0)
        ));
        out.push_str(&text(
            cx,
            219.0,
            10.0,
            AMBER,
            "middle",
            &format!("{:.1}", value * 10.0),
        ));
    }

    // Input jacks on the right edge.
    out.push_str(&format!(
        r##"<line x1="534" y1="118" x2="534" y2="224" stroke="#000000" stroke-opacity="0.28" stroke-width="1"/>"##
    ));
    let rows = s.inputs.div_ceil(2) as f32;
    let row_step = 19.0;
    let y0 = 168.0 - (rows - 1.0) * row_step * 0.5;
    for i in 0..s.inputs {
        let col = (i % 2) as f32;
        let row = (i / 2) as f32;
        let cx = 547.0 + col * 17.0;
        let cy = y0 + row * row_step;
        out.push_str(&format!(
            r##"<circle cx="{}" cy="{}" r="6" fill="#0b0c0e" stroke="#cfd4dc" stroke-width="2"/><circle cx="{}" cy="{}" r="2" fill="#050608"/>"##,
            f1(cx),
            f1(cy),
            f1(cx),
            f1(cy)
        ));
    }
    out.push_str(&text_ls(556.0, 218.0, 7.0, s.panel_text, "middle", 0.5, "INPUT"));

    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rb_types::MAX_AMP_KNOBS;

    #[test]
    fn all_amps_have_valid_svg_and_are_distinct() {
        let mut seen = Vec::new();
        for id in AmpId::ALL {
            let svg = amp_svg(id, &id.default_knobs(), None, true);
            assert!(svg.starts_with("<svg "), "{id:?} missing <svg");
            assert!(svg.ends_with("</svg>"), "{id:?} missing closing tag");
            assert!(svg.contains(r#"width="600""#));
            assert!(svg.contains(r#"height="250""#));
            assert!(svg.contains(r#"viewBox="0 0 600.0 250.0""#));
            assert!(svg.contains(spec(id).brand));
            for ctrl in id.controls() {
                assert!(svg.contains(ctrl.label), "{id:?} missing {}", ctrl.label);
            }
            assert!(!seen.contains(&svg), "{id:?} duplicates another amp");
            seen.push(svg);
        }
        assert_eq!(seen.len(), AmpId::ALL.len());
    }

    #[test]
    fn knobs_highlight_and_power_change_output() {
        let a = amp_svg(AmpId::Twin, &AmpId::Twin.default_knobs(), None, true);
        let with_sel = amp_svg(AmpId::Twin, &AmpId::Twin.default_knobs(), Some(3), true);
        assert_ne!(a, with_sel);
        assert!(with_sel.contains(r#"stroke="#f08826""#));

        // Out-of-range selection is ignored.
        let oob = amp_svg(AmpId::Twin, &AmpId::Twin.default_knobs(), Some(99), true);
        assert_eq!(a, oob);

        let off = amp_svg(AmpId::Twin, &AmpId::Twin.default_knobs(), None, false);
        assert_ne!(a, off);
        assert!(!off.contains(r##"fill-opacity="0.65""##)); // no jewel highlight
        assert!(a.contains(r##"fill-opacity="0.65""##));

        let mut knobs = AmpId::Twin.default_knobs();
        knobs[0] = 0.1;
        assert_ne!(a, amp_svg(AmpId::Twin, &knobs, None, true));
    }

    #[test]
    fn short_or_non_finite_knob_slices_are_safe() {
        let full = amp_svg(AmpId::Hiwatt, &AmpId::Hiwatt.default_knobs(), None, true);
        let empty = amp_svg(AmpId::Hiwatt, &[], None, true);
        assert_eq!(full, empty, "missing knobs fall back to defaults");

        let mut bad = [f32::NAN; MAX_AMP_KNOBS];
        bad[1] = f32::INFINITY;
        bad[2] = -4.0;
        bad[3] = 9.0;
        let svg = amp_svg(AmpId::Plexi, &bad, Some(0), true);
        assert!(svg.starts_with("<svg "));
        assert!(!svg.contains("NaN"));
        assert!(!svg.contains("inf"));
    }
}
