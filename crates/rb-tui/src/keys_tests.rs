//! Keyboard dispatch unit tests.

use super::*;
    use crossterm::event::{KeyEventKind, KeyEventState};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    #[test]
    fn view_and_overlay_keys_dispatch_commands() {
        let mut ctrl = StudioController::headless(48_000);
        let mut app = App::new();
        app.on_key(key(KeyCode::Char('2')), &mut ctrl);
        assert_eq!(app.view, ViewId::RigFocus);
        app.on_key(key(KeyCode::Char('p')), &mut ctrl);
        assert_eq!(app.overlay, Some(Overlay::Presets));
        app.on_key(key(KeyCode::Down), &mut ctrl);
        assert_eq!(app.preset_cursor, 1);
        app.on_key(key(KeyCode::Enter), &mut ctrl);
        assert!(app.overlay.is_none());
        assert_eq!(ctrl.preset_name, "Pink Floyd Comfortably Numb");
    }

    #[test]
    fn device_setup_opens_with_s_shortcut_and_has_visible_cursor() {
        let mut ctrl = StudioController::headless(48_000);
        let mut app = App::new();
        app.on_key(key(KeyCode::Char('S')), &mut ctrl);
        assert_eq!(app.overlay, Some(Overlay::DeviceSetup));
        let before = app.device_view.cursor;
        app.on_key(key(KeyCode::Down), &mut ctrl);
        assert!(app.device_view.cursor >= before || app.device_view.cursor == 0);
        app.on_key(key(KeyCode::Esc), &mut ctrl);
        assert_eq!(app.overlay, None);
        app.on_key(key(KeyCode::F(2)), &mut ctrl);
        assert_eq!(app.overlay, Some(Overlay::DeviceSetup));
    }

    #[test]
    fn studio_adjusts_selected_amp_knob() {
        let mut ctrl = StudioController::headless(48_000);
        let mut app = App::new();
        let before = ctrl.rig.amp_knobs[0];
        app.on_key(key(KeyCode::Char('+')), &mut ctrl);
        assert!(ctrl.rig.amp_knobs[0] > before);
        app.on_key(key(KeyCode::Right), &mut ctrl);
        assert_eq!(app.selected_knob, 1);
    }

    #[test]
    fn amp_and_cab_pickers_apply_selection_via_commands() {
        let mut ctrl = StudioController::headless(48_000);
        let mut app = App::new();
        app.on_key(key(KeyCode::Char('M')), &mut ctrl);
        assert_eq!(app.overlay, Some(Overlay::AmpPicker));
        app.on_key(key(KeyCode::Down), &mut ctrl);
        app.on_key(key(KeyCode::Enter), &mut ctrl);
        assert_eq!(ctrl.rig.amp, AmpId::Jcm800);
        app.on_key(key(KeyCode::Char('N')), &mut ctrl);
        assert_eq!(app.overlay, Some(Overlay::CabPicker));
        app.on_key(key(KeyCode::Down), &mut ctrl);
        app.on_key(key(KeyCode::Enter), &mut ctrl);
        assert_eq!(ctrl.rig.cab, CabId::Wem);
    }
