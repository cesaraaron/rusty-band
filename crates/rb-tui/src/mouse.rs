//! Mouse dispatch: left clicks, vertical/horizontal drags and wheel scrolling
//! driven by the per-frame [`crate::hit::HitMap`].

use crate::app::{App, Overlay};
use crate::hit::HitTarget;
use crate::views::mixer::MixerField;
use crate::widgets::hardware::HardwareFocus;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use rb_daw::StudioController;
use rb_types::{AppCommand, StageId};

pub(crate) fn on_mouse(app: &mut App, mouse: MouseEvent, ctrl: &mut StudioController) {
    match mouse.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            let target = app.hit_map.hit_test(mouse.column, mouse.row).copied();
            let Some(target) = target else {
                app.drag_target = None;
                return;
            };
            if app.overlay.is_some() {
                if is_overlay_target(&target) {
                    crate::mouse_overlay::handle_overlay_click(app, target, ctrl);
                }
                app.drag_target = None;
                return;
            }
            handle_click(app, target, mouse, ctrl);
            if is_drag_target(&target) && app.overlay.is_none() {
                app.drag_target = Some(target);
                app.drag_row = mouse.row;
                app.drag_col = mouse.column;
            } else {
                app.drag_target = None;
            }
        }
        MouseEventKind::Drag(MouseButton::Left) => {
            let Some(target) = app.drag_target else {
                return;
            };
            if app.overlay.is_none() {
                let dy = app.drag_row as i32 - mouse.row as i32;
                let dx = mouse.column as i32 - app.drag_col as i32;
                apply_drag(app, target, dy, dx, ctrl);
            }
            app.drag_row = mouse.row;
            app.drag_col = mouse.column;
        }
        MouseEventKind::Up(MouseButton::Left) => {
            app.drag_target = None;
        }
        MouseEventKind::ScrollUp => on_scroll(app, mouse, true, ctrl),
        MouseEventKind::ScrollDown => on_scroll(app, mouse, false, ctrl),
        _ => {}
    }
}

fn is_overlay_target(t: &HitTarget) -> bool {
    matches!(
        t,
        HitTarget::OverlayRow(_) | HitTarget::OverlayConfirm | HitTarget::OverlayBackdrop
    )
}

fn is_drag_target(t: &HitTarget) -> bool {
    matches!(
        t,
        HitTarget::AmpKnob { .. }
            | HitTarget::CabControl { .. }
            | HitTarget::PedalParam { .. }
            | HitTarget::MixerFader { .. }
            | HitTarget::MixerPan { .. }
            | HitTarget::MasterOutput { .. }
            | HitTarget::MasterWidth { .. }
    )
}

fn handle_click(app: &mut App, target: HitTarget, mouse: MouseEvent, ctrl: &mut StudioController) {
    let snap = ctrl.snapshot();
    match target {
        HitTarget::TransportPlay => ctrl.handle(AppCommand::TogglePlay),
        HitTarget::TransportRec => ctrl.handle(AppCommand::ToggleRecord),
        HitTarget::TransportLoop => ctrl.handle(AppCommand::ToggleLoop),
        HitTarget::TransportMetro => ctrl.handle(AppCommand::ToggleMetronome),
        HitTarget::SwitchView(v) => {
            app.view = v;
            ctrl.handle(AppCommand::SetView(v));
        }
        HitTarget::OpenAudioSetup => app.open_device_setup(ctrl),
        HitTarget::OpenPresets => app.open_presets(&snap),
        HitTarget::OpenHelp => {
            app.help_scroll = 0;
            app.overlay = Some(Overlay::Help);
        }
        HitTarget::OpenAmpPicker => app.open_amp_picker(&snap),
        HitTarget::OpenCabPicker => app.open_cab_picker(&snap),
        HitTarget::TrackSelect(id) => ctrl.handle(AppCommand::SelectTrack(id)),
        HitTarget::TrackMute(id) => {
            if let Some(t) = snap.tracks.iter().find(|t| t.id == id) {
                ctrl.handle(AppCommand::TrackMute {
                    track: id,
                    muted: !t.muted,
                });
            }
        }
        HitTarget::TrackSolo(id) => {
            if let Some(t) = snap.tracks.iter().find(|t| t.id == id) {
                ctrl.handle(AppCommand::TrackSolo {
                    track: id,
                    solo: !t.solo,
                });
            }
        }
        HitTarget::TrackArm(id) => {
            if let Some(t) = snap.tracks.iter().find(|t| t.id == id) {
                ctrl.handle(AppCommand::TrackRecordArm {
                    track: id,
                    armed: !t.record_armed,
                });
            }
        }
        HitTarget::TimelineSeek { lane } => {
            let tick = crate::views::studio::seek_tick_for_column(&snap, lane, mouse.column);
            ctrl.handle(AppCommand::SeekTicks(tick));
        }
        HitTarget::AmpKnob { index } => {
            app.selected_knob = index;
            app.hardware_focus = HardwareFocus::Amp;
        }
        HitTarget::CabControl { field } => {
            app.selected_cab_field = field;
            app.hardware_focus = HardwareFocus::Cab;
        }
        HitTarget::PedalToggle(id) => {
            let stage = StageId::Pedal(id);
            app.selected_stage = stage;
            ctrl.handle(AppCommand::ToggleStage(stage));
        }
        HitTarget::PedalSelect(id) => {
            app.selected_stage = StageId::Pedal(id);
            app.selected_param = 0;
        }
        HitTarget::PedalMove { stage, delta } => {
            if matches!(stage, StageId::Pedal(_)) {
                app.selected_stage = stage;
            }
            ctrl.handle(AppCommand::MoveStage { stage, delta });
        }
        HitTarget::PedalParam { pedal, index } => {
            app.selected_stage = StageId::Pedal(pedal);
            app.selected_param = index;
        }
        HitTarget::OpenAddPedal => app.open_add_pedal(&snap),
        HitTarget::MixerFader { track, rail } => {
            ctrl.handle(AppCommand::SelectTrack(track));
            app.mixer_field = MixerField::Fader;
            let gain = value_from_rail(rail, mouse.row, 0.0, 2.0);
            ctrl.handle(AppCommand::TrackGain { track, gain });
        }
        HitTarget::MixerPan { track, bar } => {
            ctrl.handle(AppCommand::SelectTrack(track));
            app.mixer_field = MixerField::Pan;
            let pan = pan_from_bar(bar, mouse.column);
            ctrl.handle(AppCommand::TrackPan { track, pan });
        }
        HitTarget::MasterOutput { rail } => {
            app.mixer_field = MixerField::Master;
            let value = value_from_rail(rail, mouse.row, 0.0, 1.0);
            ctrl.handle(AppCommand::SetMasterOutput(value));
        }
        HitTarget::MasterWidth { bar } => {
            let width = ((mouse.column.saturating_sub(bar.x) as f32)
                / bar.width.saturating_sub(1).max(1) as f32)
                .clamp(0.0, 1.0)
                * 1.5;
            ctrl.handle(AppCommand::SetMasterWidth(width));
        }
        HitTarget::OverlayRow(_) | HitTarget::OverlayConfirm | HitTarget::OverlayBackdrop => {}
    }
}

fn apply_drag(app: &mut App, target: HitTarget, dy: i32, dx: i32, ctrl: &mut StudioController) {
    let snap = ctrl.snapshot();
    let delta_y = dy as f32 * 0.02;
    match target {
        HitTarget::AmpKnob { index } => {
            app.selected_knob = index;
            app.hardware_focus = HardwareFocus::Amp;
            if delta_y != 0.0 {
                let idx = index.min(snap.rig.amp.knob_count().saturating_sub(1));
                let cur = snap.rig.amp_knobs.get(idx).copied().unwrap_or(0.5);
                let value = (cur + delta_y).clamp(0.0, 1.0);
                ctrl.handle(AppCommand::SetAmpKnob { index: idx, value });
            }
        }
        HitTarget::CabControl { field } => {
            app.selected_cab_field = field.min(2);
            app.hardware_focus = HardwareFocus::Cab;
            if delta_y != 0.0 {
                let mut pos = snap.rig.mic_pos;
                let mut blend = snap.rig.mic_blend;
                let mut room = snap.rig.mic_room;
                match app.selected_cab_field {
                    0 => pos = (pos + delta_y).clamp(0.0, 1.0),
                    1 => blend = (blend + delta_y).clamp(0.0, 1.0),
                    _ => room = (room + delta_y).clamp(0.0, 1.0),
                }
                ctrl.handle(AppCommand::SetCabMic { pos, blend, room });
            }
        }
        HitTarget::PedalParam { pedal, index } => {
            app.selected_stage = StageId::Pedal(pedal);
            app.selected_param = index;
            if delta_y != 0.0 {
                let n = pedal.params().len();
                if index < n {
                    let cur = snap
                        .rig
                        .chain
                        .slot(StageId::Pedal(pedal))
                        .and_then(|s| s.params.get(index))
                        .copied()
                        .unwrap_or(0.0);
                    let value = (cur + delta_y).clamp(0.0, 1.0);
                    ctrl.handle(AppCommand::SetStageParam {
                        pedal,
                        index,
                        value,
                    });
                }
            }
        }
        HitTarget::MixerFader { track, .. } => {
            app.mixer_field = MixerField::Fader;
            if delta_y != 0.0
                && let Some(t) = snap.tracks.iter().find(|t| t.id == track)
            {
                let gain = (t.gain + delta_y).clamp(0.0, 2.0);
                ctrl.handle(AppCommand::TrackGain { track, gain });
            }
        }
        HitTarget::MasterOutput { .. } => {
            app.mixer_field = MixerField::Master;
            if delta_y != 0.0 {
                let value = (snap.rig.master_output + delta_y).clamp(0.0, 1.0);
                ctrl.handle(AppCommand::SetMasterOutput(value));
            }
        }
        HitTarget::MixerPan { track, .. } => {
            app.mixer_field = MixerField::Pan;
            let d = dx as f32 * 0.04;
            if d != 0.0
                && let Some(t) = snap.tracks.iter().find(|t| t.id == track)
            {
                let pan = (t.pan + d).clamp(-1.0, 1.0);
                ctrl.handle(AppCommand::TrackPan { track, pan });
            }
        }
        HitTarget::MasterWidth { .. } => {
            let d = dx as f32 * 0.05;
            if d != 0.0 {
                let width = (snap.rig.master_width + d).clamp(0.0, 1.5);
                ctrl.handle(AppCommand::SetMasterWidth(width));
            }
        }
        _ => {}
    }
}

fn on_scroll(app: &mut App, mouse: MouseEvent, up: bool, ctrl: &mut StudioController) {
    if app.overlay.is_some() {
        crate::mouse_overlay::scroll_overlay(app, up, ctrl);
        return;
    }
    let snap = ctrl.snapshot();
    let target = app.hit_map.hit_test(mouse.column, mouse.row).copied();
    let dir = if up { 1.0f32 } else { -1.0f32 };
    match target {
        Some(HitTarget::AmpKnob { index }) => {
            app.selected_knob = index;
            app.hardware_focus = HardwareFocus::Amp;
            let idx = index.min(snap.rig.amp.knob_count().saturating_sub(1));
            let cur = snap.rig.amp_knobs.get(idx).copied().unwrap_or(0.5);
            let value = (cur + dir * 0.05).clamp(0.0, 1.0);
            ctrl.handle(AppCommand::SetAmpKnob { index: idx, value });
        }
        Some(HitTarget::CabControl { field }) => {
            app.selected_cab_field = field.min(2);
            app.hardware_focus = HardwareFocus::Cab;
            let mut pos = snap.rig.mic_pos;
            let mut blend = snap.rig.mic_blend;
            let mut room = snap.rig.mic_room;
            match app.selected_cab_field {
                0 => pos = (pos + dir * 0.05).clamp(0.0, 1.0),
                1 => blend = (blend + dir * 0.05).clamp(0.0, 1.0),
                _ => room = (room + dir * 0.05).clamp(0.0, 1.0),
            }
            ctrl.handle(AppCommand::SetCabMic { pos, blend, room });
        }
        Some(HitTarget::PedalParam { pedal, index }) => {
            app.selected_stage = StageId::Pedal(pedal);
            app.selected_param = index;
            if index < pedal.params().len() {
                let cur = snap
                    .rig
                    .chain
                    .slot(StageId::Pedal(pedal))
                    .and_then(|s| s.params.get(index))
                    .copied()
                    .unwrap_or(0.0);
                let value = (cur + dir * 0.05).clamp(0.0, 1.0);
                ctrl.handle(AppCommand::SetStageParam {
                    pedal,
                    index,
                    value,
                });
            }
        }
        Some(HitTarget::MixerFader { track, .. }) => {
            app.mixer_field = MixerField::Fader;
            if let Some(t) = snap.tracks.iter().find(|t| t.id == track) {
                let gain = (t.gain + dir * 0.05).clamp(0.0, 2.0);
                ctrl.handle(AppCommand::TrackGain { track, gain });
            }
        }
        Some(HitTarget::MixerPan { track, .. }) => {
            app.mixer_field = MixerField::Pan;
            if let Some(t) = snap.tracks.iter().find(|t| t.id == track) {
                let pan = (t.pan + dir * 0.05).clamp(-1.0, 1.0);
                ctrl.handle(AppCommand::TrackPan { track, pan });
            }
        }
        Some(HitTarget::MasterOutput { .. }) => {
            app.mixer_field = MixerField::Master;
            let v = (snap.rig.master_output + dir * 0.05).clamp(0.0, 1.0);
            ctrl.handle(AppCommand::SetMasterOutput(v));
        }
        Some(HitTarget::MasterWidth { .. }) => {
            let v = (snap.rig.master_width + dir * 0.05).clamp(0.0, 1.5);
            ctrl.handle(AppCommand::SetMasterWidth(v));
        }
        _ => {}
    }
}

fn value_from_rail(rail: ratatui::layout::Rect, row: u16, min: f32, max: f32) -> f32 {
    let h = rail.height.saturating_sub(1).max(1) as f32;
    let rel = (row.saturating_sub(rail.y) as f32 / h).clamp(0.0, 1.0);
    let frac = 1.0 - rel;
    min + frac * (max - min)
}

fn pan_from_bar(bar: ratatui::layout::Rect, col: u16) -> f32 {
    let w = bar.width.saturating_sub(1).max(1) as f32;
    let frac = (col.saturating_sub(bar.x) as f32 / w).clamp(0.0, 1.0);
    frac * 2.0 - 1.0
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;
