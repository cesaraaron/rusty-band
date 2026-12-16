//! Mouse dispatch unit tests.

use super::*;
use crate::views::mixer::MixerField;
use crossterm::event::KeyModifiers;
use ratatui::layout::Rect;
use rb_audio::devices::DeviceInfo;
use rb_types::AmpId;

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn click_transport_and_tabs_changes_view_and_playback() {
    let mut ctrl = StudioController::headless(48_000);
    let mut app = App::new();
    app.hit_map
        .push(Rect::new(1, 0, 5, 1), HitTarget::TransportPlay);
    app.hit_map.push(
        Rect::new(10, 0, 8, 1),
        HitTarget::SwitchView(rb_types::ViewId::Mixer),
    );
    app.on_mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), 2, 0),
        &mut ctrl,
    );
    assert!(ctrl.snapshot().playing);
    app.on_mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), 11, 0),
        &mut ctrl,
    );
    assert_eq!(app.view, rb_types::ViewId::Mixer);
}

#[test]
fn vertical_drag_adjusts_amp_knob_smoothly() {
    let mut ctrl = StudioController::headless(48_000);
    let mut app = App::new();
    app.hit_map
        .push(Rect::new(4, 4, 3, 2), HitTarget::AmpKnob { index: 2 });
    let before = ctrl.rig.amp_knobs[2];
    app.on_mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), 5, 5),
        &mut ctrl,
    );
    assert_eq!(app.selected_knob, 2);
    app.on_mouse(
        mouse(MouseEventKind::Drag(MouseButton::Left), 5, 2),
        &mut ctrl,
    );
    // 3 rows up => +0.06
    assert!((ctrl.rig.amp_knobs[2] - (before + 0.06).min(1.0)).abs() < 1e-4);
    app.on_mouse(
        mouse(MouseEventKind::Up(MouseButton::Left), 5, 2),
        &mut ctrl,
    );
    app.on_mouse(
        mouse(MouseEventKind::Drag(MouseButton::Left), 5, 0),
        &mut ctrl,
    );
    assert!((ctrl.rig.amp_knobs[2] - (before + 0.06).min(1.0)).abs() < 1e-4);
}

#[test]
fn scroll_over_knob_and_amp_picker_rows_work() {
    let mut ctrl = StudioController::headless(48_000);
    let mut app = App::new();
    app.hit_map
        .push(Rect::new(4, 4, 3, 2), HitTarget::AmpKnob { index: 0 });
    let before = ctrl.rig.amp_knobs[0];
    app.on_mouse(mouse(MouseEventKind::ScrollUp, 5, 5), &mut ctrl);
    assert!(ctrl.rig.amp_knobs[0] > before);

    // Open amp picker, draw to populate rows, click row for JCM800 (index 1).
    let snap = ctrl.snapshot();
    app.open_amp_picker(&snap);
    let devices = DeviceInfo::default();
    let backend = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 34)).unwrap();
    let mut term = backend;
    term.draw(|f| app.draw(f, &snap, &devices)).unwrap();
    let mut coord = None;
    for y in 0..34 {
        for x in 0..100 {
            if app.hit_map.hit_test(x, y) == Some(&HitTarget::OverlayRow(1)) {
                coord = Some((x, y));
                break;
            }
        }
        if coord.is_some() {
            break;
        }
    }
    let (x, y) = coord.expect("amp picker row 1 hit rect");
    app.on_mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), x, y),
        &mut ctrl,
    );
    assert_eq!(ctrl.rig.amp, AmpId::Jcm800);
    assert!(app.overlay.is_none());
}

#[test]
fn mixer_fader_click_and_drag_adjust_gain_and_master_width() {
    let mut ctrl = StudioController::headless(48_000);
    let tid = ctrl.session.tracks()[0].id;
    let mut app = App::new();
    app.mixer_field = MixerField::Fader;
    let rail = Rect::new(10, 4, 3, 11);
    app.hit_map
        .push(rail, HitTarget::MixerFader { track: tid, rail });
    // Click near top of rail => high gain (~2.0).
    app.on_mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), 11, 4),
        &mut ctrl,
    );
    assert!(ctrl.session.tracks()[0].gain > 1.8);
    // Drag down 5 rows => -0.10.
    let g_before = ctrl.session.tracks()[0].gain;
    app.on_mouse(
        mouse(MouseEventKind::Drag(MouseButton::Left), 11, 9),
        &mut ctrl,
    );
    assert!((ctrl.session.tracks()[0].gain - (g_before - 0.10).max(0.0)).abs() < 1e-4);
    // Master width click on bar right edge.
    let bar = Rect::new(50, 10, 11, 1);
    app.hit_map.push(bar, HitTarget::MasterWidth { bar });
    app.on_mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), 60, 10),
        &mut ctrl,
    );
    assert!(ctrl.rig.master_width > 1.3);
}

#[test]
fn overlay_backdrop_click_closes_modal() {
    let mut ctrl = StudioController::headless(48_000);
    let mut app = App::new();
    app.overlay = Some(Overlay::Help);
    app.hit_map
        .push(Rect::new(0, 0, 5, 5), HitTarget::OverlayBackdrop);
    app.on_mouse(
        mouse(MouseEventKind::Down(MouseButton::Left), 1, 1),
        &mut ctrl,
    );
    assert!(app.overlay.is_none());
}
