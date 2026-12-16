//! Keyboard dispatch for global shortcuts and modal overlays.

use crate::app::{App, Overlay};
use crate::overlays::prompt::PromptKind;
use crate::views::mixer::MixerField;
use crate::widgets::hardware::HardwareFocus;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rb_daw::StudioController;
use rb_types::{AppCommand, EngineSnapshot, StageId, ViewId};

pub(crate) fn on_key(app: &mut App, key: KeyEvent, ctrl: &mut StudioController) {
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C'))
    {
        ctrl.handle(AppCommand::Quit);
        app.should_quit = true;
        return;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char('s') | KeyCode::Char('S'))
    {
        app.open_prompt(PromptKind::SavePreset, String::new());
        return;
    }
    if key.code == KeyCode::F(2) {
        app.open_device_setup(ctrl);
        return;
    }
    if app.overlay.is_some() {
        crate::keys_overlay::handle_overlay_key(app, key, ctrl);
        return;
    }
    handle_global_key(app, key, ctrl);
}

fn handle_global_key(app: &mut App, key: KeyEvent, ctrl: &mut StudioController) {
    let snap = ctrl.snapshot();
    match key.code {
        KeyCode::Char('q') | KeyCode::Char('Q') => {
            ctrl.handle(AppCommand::Quit);
            app.should_quit = true;
        }
        KeyCode::Char('1') => {
            app.view = ViewId::Studio;
            ctrl.handle(AppCommand::SetView(ViewId::Studio));
        }
        KeyCode::Char('2') => {
            app.view = ViewId::RigFocus;
            ctrl.handle(AppCommand::SetView(ViewId::RigFocus));
        }
        KeyCode::Char('3') => {
            app.view = ViewId::Mixer;
            ctrl.handle(AppCommand::SetView(ViewId::Mixer));
        }
        KeyCode::Tab => {
            app.view = match app.view {
                ViewId::Studio => ViewId::RigFocus,
                ViewId::RigFocus => ViewId::Mixer,
                ViewId::Mixer => ViewId::Studio,
            };
            ctrl.handle(AppCommand::SetView(app.view));
        }
        KeyCode::Char(' ') => ctrl.handle(AppCommand::TogglePlay),
        KeyCode::Char('r') => ctrl.handle(AppCommand::ToggleRecord),
        KeyCode::Char('l') => ctrl.handle(AppCommand::ToggleLoop),
        KeyCode::Char('i') => app.open_prompt(PromptKind::ImportPath, String::new()),
        KeyCode::Char('e') => app.open_prompt(PromptKind::ExportPath, "rusty-band-mix.wav".into()),
        KeyCode::Char('m') => {
            if let Some(id) = snap.selected_track {
                let muted = snap
                    .tracks
                    .iter()
                    .find(|t| t.id == id)
                    .is_some_and(|t| t.muted);
                ctrl.handle(AppCommand::TrackMute {
                    track: id,
                    muted: !muted,
                });
            }
        }
        KeyCode::Char('s') => {
            if let Some(id) = snap.selected_track {
                let solo = snap
                    .tracks
                    .iter()
                    .find(|t| t.id == id)
                    .is_some_and(|t| t.solo);
                ctrl.handle(AppCommand::TrackSolo {
                    track: id,
                    solo: !solo,
                });
            }
        }
        KeyCode::Char('S') => app.open_device_setup(ctrl),
        KeyCode::Char('M') => app.open_amp_picker(&snap),
        KeyCode::Char('N') => app.open_cab_picker(&snap),
        KeyCode::Char('[') => {
            ctrl.handle(AppCommand::MoveStage {
                stage: app.selected_stage,
                delta: -1,
            });
        }
        KeyCode::Char(']') => {
            ctrl.handle(AppCommand::MoveStage {
                stage: app.selected_stage,
                delta: 1,
            });
        }
        KeyCode::Char('d') => {
            if matches!(app.selected_stage, StageId::Pedal(_)) {
                ctrl.handle(AppCommand::ToggleStage(app.selected_stage));
            }
        }
        KeyCode::Char('b') => toggle_hardware_focus(app),
        KeyCode::Char('a') => app.open_add_pedal(&snap),
        KeyCode::Char('t') => {
            app.overlay = Some(Overlay::Tuner);
            ctrl.set_tuner_active(true);
        }
        KeyCode::Char('c') => app.overlay = Some(Overlay::Calibration),
        KeyCode::Char('p') => app.open_presets(&snap),
        KeyCode::Char('k') | KeyCode::Char('?') => {
            app.help_scroll = 0;
            app.overlay = Some(Overlay::Help);
        }
        KeyCode::Char('y') => app.theme_kind = app.theme_kind.next(),
        KeyCode::Left => on_left(app, &snap, ctrl),
        KeyCode::Right => on_right(app, &snap, ctrl),
        KeyCode::Up => vertical_select(app, &snap, ctrl, -1),
        KeyCode::Down => vertical_select(app, &snap, ctrl, 1),
        KeyCode::Char('+') | KeyCode::Char('=') => adjust(app, 1.0, &snap, ctrl),
        KeyCode::Char('-') | KeyCode::Char('_') => adjust(app, -1.0, &snap, ctrl),
        KeyCode::Enter => {
            if app.view == ViewId::RigFocus && matches!(app.selected_stage, StageId::Pedal(_)) {
                ctrl.handle(AppCommand::ToggleStage(app.selected_stage));
            }
        }
        KeyCode::Esc => {
            app.view = ViewId::Studio;
            ctrl.handle(AppCommand::SetView(ViewId::Studio));
        }
        _ => {}
    }
}

fn toggle_hardware_focus(app: &mut App) {
    app.hardware_focus = match app.hardware_focus {
        HardwareFocus::Amp => HardwareFocus::Cab,
        HardwareFocus::Cab => HardwareFocus::Amp,
    };
}

fn on_left(app: &mut App, snap: &EngineSnapshot, ctrl: &mut StudioController) {
    match app.view {
        ViewId::Mixer => app.mixer_field = app.mixer_field.prev(),
        ViewId::RigFocus => cycle_stage(app, snap, -1),
        ViewId::Studio => match app.hardware_focus {
            HardwareFocus::Amp => {
                let n = snap.rig.amp.knob_count().max(1);
                app.selected_knob = (app.selected_knob + n - 1) % n;
            }
            HardwareFocus::Cab => {
                app.selected_cab_field = (app.selected_cab_field + 2) % 3;
            }
        },
    }
    let _ = ctrl;
}

fn on_right(app: &mut App, snap: &EngineSnapshot, ctrl: &mut StudioController) {
    match app.view {
        ViewId::Mixer => app.mixer_field = app.mixer_field.next(),
        ViewId::RigFocus => cycle_stage(app, snap, 1),
        ViewId::Studio => match app.hardware_focus {
            HardwareFocus::Amp => {
                let n = snap.rig.amp.knob_count().max(1);
                app.selected_knob = (app.selected_knob + 1) % n;
            }
            HardwareFocus::Cab => app.selected_cab_field = (app.selected_cab_field + 1) % 3,
        },
    }
    let _ = ctrl;
}

fn vertical_select(app: &mut App, snap: &EngineSnapshot, ctrl: &mut StudioController, dir: i32) {
    match app.view {
        ViewId::Mixer => {
            let n = snap.tracks.len();
            if n == 0 {
                return;
            }
            let cur = snap
                .selected_track
                .and_then(|id| snap.tracks.iter().position(|t| t.id == id))
                .unwrap_or(0);
            let next = ((cur as i32 + dir) % n as i32 + n as i32) % n as i32;
            if let Some(t) = snap.tracks.get(next as usize) {
                ctrl.handle(AppCommand::SelectTrack(t.id));
            }
        }
        ViewId::Studio => adjust(app, dir as f32, snap, ctrl),
        ViewId::RigFocus => {
            if let StageId::Pedal(id) = app.selected_stage {
                let n = id.params().len().max(1) as i32;
                app.selected_param = (((app.selected_param as i32 + dir) % n + n) % n) as usize;
            } else {
                match app.hardware_focus {
                    HardwareFocus::Amp => {
                        let n = snap.rig.amp.knob_count().max(1) as i32;
                        app.selected_knob =
                            (((app.selected_knob as i32 + dir) % n + n) % n) as usize;
                    }
                    HardwareFocus::Cab => {
                        app.selected_cab_field =
                            (((app.selected_cab_field as i32 + dir) % 3 + 3) % 3) as usize;
                    }
                }
            }
        }
    }
}

fn cycle_stage(app: &mut App, snap: &EngineSnapshot, dir: i32) {
    let stages: Vec<StageId> = snap.rig.chain.slots.iter().map(|s| s.stage).collect();
    if stages.is_empty() {
        return;
    }
    let cur = stages
        .iter()
        .position(|s| *s == app.selected_stage)
        .unwrap_or(0) as i32;
    let n = stages.len() as i32;
    let next = ((cur + dir) % n + n) % n;
    app.selected_stage = stages[next as usize];
    app.selected_param = 0;
    match app.selected_stage {
        StageId::Amp => app.hardware_focus = HardwareFocus::Amp,
        StageId::Cab => app.hardware_focus = HardwareFocus::Cab,
        StageId::Pedal(_) => {}
    }
}

pub(crate) fn adjust(
    app: &mut App,
    steps: f32,
    snap: &EngineSnapshot,
    ctrl: &mut StudioController,
) {
    match app.view {
        ViewId::Studio => match app.hardware_focus {
            HardwareFocus::Amp => adjust_amp_knob(app, steps * 0.05, snap, ctrl),
            HardwareFocus::Cab => adjust_cab(app, steps * 0.05, snap, ctrl),
        },
        ViewId::RigFocus => match app.selected_stage {
            StageId::Pedal(id) => {
                let i = app.selected_param.min(id.params().len().saturating_sub(1));
                let cur = snap
                    .rig
                    .chain
                    .slot(StageId::Pedal(id))
                    .and_then(|s| s.params.get(i))
                    .copied()
                    .unwrap_or(0.0);
                let v = (cur + steps * 0.05).clamp(0.0, 1.0);
                ctrl.handle(AppCommand::SetStageParam {
                    pedal: id,
                    index: i,
                    value: v,
                });
            }
            StageId::Amp => adjust_amp_knob(app, steps * 0.05, snap, ctrl),
            StageId::Cab => adjust_cab(app, steps * 0.05, snap, ctrl),
        },
        ViewId::Mixer => adjust_mixer(app, steps, snap, ctrl),
    }
}

pub(crate) fn adjust_amp_knob(
    app: &mut App,
    delta: f32,
    snap: &EngineSnapshot,
    ctrl: &mut StudioController,
) {
    let n = snap.rig.amp.knob_count().max(1);
    let idx = app.selected_knob.min(n - 1);
    let cur = snap.rig.amp_knobs.get(idx).copied().unwrap_or(0.5);
    let v = (cur + delta).clamp(0.0, 1.0);
    ctrl.handle(AppCommand::SetAmpKnob {
        index: idx,
        value: v,
    });
}

pub(crate) fn adjust_cab(
    app: &mut App,
    delta: f32,
    snap: &EngineSnapshot,
    ctrl: &mut StudioController,
) {
    let mut pos = snap.rig.mic_pos;
    let mut blend = snap.rig.mic_blend;
    let mut room = snap.rig.mic_room;
    match app.selected_cab_field {
        0 => pos = (pos + delta).clamp(0.0, 1.0),
        1 => blend = (blend + delta).clamp(0.0, 1.0),
        _ => room = (room + delta).clamp(0.0, 1.0),
    }
    ctrl.handle(AppCommand::SetCabMic { pos, blend, room });
}

fn adjust_mixer(app: &mut App, steps: f32, snap: &EngineSnapshot, ctrl: &mut StudioController) {
    let Some(id) = snap.selected_track else {
        return;
    };
    let Some(t) = snap.tracks.iter().find(|t| t.id == id) else {
        return;
    };
    match app.mixer_field {
        MixerField::Fader => {
            let v = (t.gain + steps * 0.05).clamp(0.0, 2.0);
            ctrl.handle(AppCommand::TrackGain { track: id, gain: v });
        }
        MixerField::Pan => {
            let v = (t.pan + steps * 0.1).clamp(-1.0, 1.0);
            ctrl.handle(AppCommand::TrackPan { track: id, pan: v });
        }
        MixerField::Mute => ctrl.handle(AppCommand::TrackMute {
            track: id,
            muted: !t.muted,
        }),
        MixerField::Solo => ctrl.handle(AppCommand::TrackSolo {
            track: id,
            solo: !t.solo,
        }),
        MixerField::Rec => ctrl.handle(AppCommand::TrackRecordArm {
            track: id,
            armed: !t.record_armed,
        }),
        MixerField::Master => {
            let v = (snap.rig.master_output + steps * 0.05).clamp(0.0, 1.0);
            ctrl.handle(AppCommand::SetMasterOutput(v));
        }
    }
}
