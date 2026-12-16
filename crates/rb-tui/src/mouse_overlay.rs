//! Overlay-specific mouse scrolling and row/confirm clicks.

use crate::app::{App, Overlay};
use crate::hit::HitTarget;
use crate::keys_overlay::confirm_prompt;
use rb_daw::StudioController;
use rb_types::{AmpId, AppCommand, CabId, PedalId, StageId};

pub(crate) fn scroll_overlay(app: &mut App, up: bool, ctrl: &mut StudioController) {
    let snap = ctrl.snapshot();
    let Some(ov) = app.overlay else { return };
    match ov {
        Overlay::Presets => {
            let n = snap.preset_names.len();
            if n > 0 {
                app.preset_cursor = if up {
                    (app.preset_cursor + n - 1) % n
                } else {
                    (app.preset_cursor + 1) % n
                };
            }
        }
        Overlay::AmpPicker => {
            let n = AmpId::ALL.len();
            app.amp_cursor = if up {
                (app.amp_cursor + n - 1) % n
            } else {
                (app.amp_cursor + 1) % n
            };
        }
        Overlay::CabPicker => {
            let n = CabId::ALL.len();
            app.cab_cursor = if up {
                (app.cab_cursor + n - 1) % n
            } else {
                (app.cab_cursor + 1) % n
            };
        }
        Overlay::AddPedal => {
            app.pedal_cursor = if up {
                (app.pedal_cursor + 11) % 12
            } else {
                (app.pedal_cursor + 1) % 12
            };
        }
        Overlay::Help => {
            if up {
                app.help_scroll = app.help_scroll.saturating_sub(1);
            } else {
                app.help_scroll += 1;
            }
        }
        Overlay::DeviceSetup => {
            let devices = ctrl.devices.clone();
            let mut view = app.device_view;
            let total = view.total_rows(&devices);
            if up {
                view.cursor = view.cursor.saturating_sub(1);
            } else if view.cursor + 1 < total {
                view.cursor += 1;
            }
            view.sync_from_cursor(&devices);
            view.clamp(&devices);
            app.device_view = view;
        }
        _ => {}
    }
}

pub(crate) fn handle_overlay_click(app: &mut App, target: HitTarget, ctrl: &mut StudioController) {
    match target {
        HitTarget::OverlayBackdrop => app.close_overlay(ctrl),
        HitTarget::OverlayRow(i) => handle_overlay_row(app, i, ctrl),
        HitTarget::OverlayConfirm => handle_overlay_confirm(app, ctrl),
        _ => {}
    }
}

pub(crate) fn handle_overlay_row(app: &mut App, index: usize, ctrl: &mut StudioController) {
    let snap = ctrl.snapshot();
    let Some(ov) = app.overlay else { return };
    match ov {
        Overlay::Presets => {
            if index < snap.preset_names.len() {
                app.preset_cursor = index;
                ctrl.handle(AppCommand::LoadPresetIndex(index));
                app.overlay = None;
            }
        }
        Overlay::AmpPicker => {
            if index < AmpId::ALL.len() {
                app.amp_cursor = index;
                ctrl.handle(AppCommand::SetAmp(AmpId::ALL[index]));
                app.overlay = None;
            }
        }
        Overlay::CabPicker => {
            if index < CabId::ALL.len() {
                app.cab_cursor = index;
                ctrl.handle(AppCommand::SetCab(CabId::ALL[index]));
                app.overlay = None;
            }
        }
        Overlay::AddPedal => {
            if index < PedalId::ALL.len() {
                app.pedal_cursor = index;
                let id = PedalId::ALL[index];
                app.selected_stage = StageId::Pedal(id);
                ctrl.handle(AppCommand::ToggleStage(StageId::Pedal(id)));
            }
        }
        Overlay::DeviceSetup => {
            let devices = ctrl.devices.clone();
            let mut view = app.device_view;
            if index < view.total_rows(&devices) {
                view.cursor = index;
                view.sync_from_cursor(&devices);
                view.clamp(&devices);
                app.device_view = view;
            }
        }
        _ => {}
    }
}

pub(crate) fn handle_overlay_confirm(app: &mut App, ctrl: &mut StudioController) {
    let snap = ctrl.snapshot();
    let Some(ov) = app.overlay else { return };
    match ov {
        Overlay::Presets => {
            if app.preset_cursor < snap.preset_names.len() {
                ctrl.handle(AppCommand::LoadPresetIndex(app.preset_cursor));
                app.overlay = None;
            }
        }
        Overlay::AmpPicker => {
            let idx = app.amp_cursor.min(AmpId::ALL.len() - 1);
            ctrl.handle(AppCommand::SetAmp(AmpId::ALL[idx]));
            app.overlay = None;
        }
        Overlay::CabPicker => {
            let idx = app.cab_cursor.min(CabId::ALL.len() - 1);
            ctrl.handle(AppCommand::SetCab(CabId::ALL[idx]));
            app.overlay = None;
        }
        Overlay::AddPedal => {
            let id = PedalId::ALL[app.pedal_cursor % PedalId::ALL.len()];
            app.selected_stage = StageId::Pedal(id);
            ctrl.handle(AppCommand::ToggleStage(StageId::Pedal(id)));
        }
        Overlay::DeviceSetup => app.confirm_device_setup(ctrl),
        Overlay::Calibration => ctrl.handle(AppCommand::AcceptCalibration),
        Overlay::Prompt(kind) => confirm_prompt(app, kind, ctrl),
        Overlay::Tuner | Overlay::Help => app.close_overlay(ctrl),
    }
}
