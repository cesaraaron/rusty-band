//! Golden snapshots for the three main views and every overlay, rendered to a
//! deterministic 120x36 TestBackend (ASCII hardware fallback).

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use rb_audio::devices::{DeviceInfo, InputInfo};
use rb_daw::StudioController;
use rb_daw::session::TrackData;
use rb_tui::app::{App, Overlay};
use rb_tui::overlays::prompt::PromptKind;
use rb_tui::{GraphicsMode, HardwareGraphics};

const W: u16 = 120;
const H: u16 = 36;

fn demo() -> (StudioController, DeviceInfo) {
    let mut ctrl = StudioController::headless(48_000);
    ctrl.handle(rb_types::AppCommand::LoadPreset(
        "AC/DC Back in Black".into(),
    ));
    ctrl.handle(rb_types::AppCommand::SetBpm(120));
    // Add synthetic backing audio (1.5 s) and a dry guitar take (0.8 s).
    let backing: Vec<f32> = (0..72_000)
        .map(|i| {
            let t = i as f32 / 48_000.0;
            (t * 2.0 * std::f32::consts::PI * 110.0).sin() * 0.25 * (t * 3.0).sin().abs()
        })
        .collect();
    let bid = ctrl
        .session
        .add_backing("Backing — Demo Jam", TrackData::from_mono(backing));
    ctrl.session.set_gain(bid, 0.7);
    ctrl.session.set_pan(bid, -0.15);
    let gid = ctrl.session.tracks()[0].id;
    let gtr: Vec<f32> = (0..38_400)
        .map(|i| {
            let t = i as f32 / 48_000.0;
            (t * 2.0 * std::f32::consts::PI * 220.0).sin() * 0.5 * (1.0 - (t * 2.2).fract() * 0.8)
        })
        .collect();
    ctrl.session
        .set_track_data(gid, Some(TrackData::from_mono(gtr)));
    ctrl.session.set_gain(gid, 1.0);
    ctrl.session.select(gid);
    ctrl.handle(rb_types::AppCommand::SetLoop {
        start_tick: 0,
        end_tick: 7680,
    });
    ctrl.handle(rb_types::AppCommand::ToggleLoop);
    ctrl.handle(rb_types::AppCommand::SeekTicks(1920));
    ctrl.status = "Ready".into();
    let devices = DeviceInfo {
        inputs: vec![InputInfo {
            name: "Test Input".into(),
            channels: 2,
        }],
        outputs: vec!["Test Output".into()],
    };
    (ctrl, devices)
}

fn render(app: &mut App, snap: &rb_types::EngineSnapshot, devices: &DeviceInfo) -> String {
    let backend = TestBackend::new(W, H);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| app.draw(f, snap, devices)).unwrap();
    let buf = term.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..H {
        for x in 0..W {
            out.push_str(buf[(x, y)].symbol());
        }
        if y + 1 < H {
            out.push('\n');
        }
    }
    out
}

fn normalized_snap(ctrl: &mut StudioController) -> rb_types::EngineSnapshot {
    let mut snap = ctrl.snapshot();
    snap.input_device = "Test Input".into();
    snap.output_device = "Test Output".into();
    snap.status_message = "Ready".into();
    snap
}

#[test]
fn studio_view_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    let snap = normalized_snap(&mut ctrl);
    let rendered = render(&mut app, &snap, &devices);
    insta::assert_snapshot!("studio", rendered);
}

#[test]
fn rig_focus_view_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.view = rb_types::ViewId::RigFocus;
    app.selected_stage = rb_types::StageId::Amp;
    app.hardware_focus = rb_tui::HardwareFocus::Amp;
    app.selected_knob = 0;
    let snap = normalized_snap(&mut ctrl);
    let rendered = render(&mut app, &snap, &devices);
    insta::assert_snapshot!("rig_focus", rendered);
}

#[test]
fn mixer_view_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.view = rb_types::ViewId::Mixer;
    let snap = normalized_snap(&mut ctrl);
    let rendered = render(&mut app, &snap, &devices);
    insta::assert_snapshot!("mixer", rendered);
}

#[test]
fn presets_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::Presets);
    app.preset_cursor = 0;
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_presets", render(&mut app, &snap, &devices));
}

#[test]
fn tuner_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::Tuner);
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_tuner", render(&mut app, &snap, &devices));
}

#[test]
fn calibration_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::Calibration);
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_calibration", render(&mut app, &snap, &devices));
}

#[test]
fn add_pedal_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::AddPedal);
    app.pedal_cursor = 4;
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_add_pedal", render(&mut app, &snap, &devices));
}

#[test]
fn help_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::Help);
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_help", render(&mut app, &snap, &devices));
}

#[test]
fn device_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::DeviceSetup);
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_device", render(&mut app, &snap, &devices));
}

#[test]
fn prompt_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::Prompt(PromptKind::ExportPath));
    app.prompt_text = "rusty-band-mix.wav".into();
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_prompt", render(&mut app, &snap, &devices));
}

#[test]
fn amp_picker_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::AmpPicker);
    app.amp_cursor = 1;
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_amp_picker", render(&mut app, &snap, &devices));
}

#[test]
fn cab_picker_overlay_snapshot() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.overlay = Some(Overlay::CabPicker);
    app.cab_cursor = 2;
    let snap = normalized_snap(&mut ctrl);
    insta::assert_snapshot!("overlay_cab_picker", render(&mut app, &snap, &devices));
}

#[test]
fn all_views_at_80x24_keep_tabs_and_audio_visible_without_placeholders() {
    for view in [
        rb_types::ViewId::Studio,
        rb_types::ViewId::RigFocus,
        rb_types::ViewId::Mixer,
    ] {
        let (mut ctrl, devices) = demo();
        let mut app = App::new();
        app.view = view;
        let snap = normalized_snap(&mut ctrl);
        let backend = TestBackend::new(80, 24);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| app.draw(f, &snap, &devices)).unwrap();
        let buf = term.backend().buffer().clone();
        let mut text = String::new();
        for y in 0..24 {
            for x in 0..80 {
                let sym = buf[(x, y)].symbol();
                assert!(
                    !sym.contains('\u{10EEEE}'),
                    "placeholder glyph leaked in {view:?}"
                );
                text.push_str(sym);
            }
            text.push('\n');
        }
        assert!(text.contains("[1 Studio]"), "{view:?} missing tab 1");
        assert!(text.contains("[2 Rig Focus]"), "{view:?} missing tab 2");
        assert!(text.contains("[3 Mixer]"), "{view:?} missing tab 3");
        assert!(text.contains("[S] Audio"), "{view:?} missing audio button");
    }
}

#[test]
fn halfblocks_graphics_draws_truecolor_cells_without_placeholder_glyphs() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.graphics = HardwareGraphics::from_mode(GraphicsMode::Halfblocks);
    let snap = normalized_snap(&mut ctrl);
    let backend = TestBackend::new(W, H);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| app.draw(f, &snap, &devices)).unwrap();
    let buf = term.backend().buffer();
    let mut blocks = 0usize;
    for y in 0..H {
        for x in 0..W {
            let sym = buf[(x, y)].symbol();
            assert!(!sym.contains('\u{10EEEE}'));
            if sym == "▀" {
                blocks += 1;
            }
        }
    }
    assert!(
        blocks > 100,
        "expected halfblocks hardware cells, got {blocks}"
    );
}

#[test]
fn kitty_direct_flushes_direct_placements_and_clears_when_modal_opens() {
    let (mut ctrl, devices) = demo();
    let mut app = App::new();
    app.graphics = HardwareGraphics::from_mode(GraphicsMode::KittyDirect);
    let snap = normalized_snap(&mut ctrl);
    let backend = TestBackend::new(W, H);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| app.draw(f, &snap, &devices)).unwrap();
    let mut out = Vec::new();
    app.flush_graphics(&mut out).unwrap();
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("\x1b_Ga=T,f=100,t=d,i="));
    assert!(!text.contains('\u{10EEEE}'));
    // Opening a modal suppresses Kitty images and clears placements post-draw.
    app.overlay = Some(Overlay::Presets);
    let snap = normalized_snap(&mut ctrl);
    term.draw(|f| app.draw(f, &snap, &devices)).unwrap();
    let mut clear = Vec::new();
    app.flush_graphics(&mut clear).unwrap();
    assert_eq!(String::from_utf8_lossy(&clear), "\x1b_Ga=d,d=a,q=2\x1b\\");
}
