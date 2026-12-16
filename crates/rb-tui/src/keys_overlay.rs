//! Keyboard handling for modal overlays.

use crate::app::{App, Overlay};
use crate::overlays::prompt::PromptKind;
use crossterm::event::{KeyCode, KeyEvent};
use rb_daw::StudioController;
use rb_types::{AmpId, AppCommand, CabId, PedalId, StageId};
use std::path::PathBuf;

pub(crate) fn handle_overlay_key(app: &mut App, key: KeyEvent, ctrl: &mut StudioController) {
    let snap = ctrl.snapshot();
    let Some(ov) = app.overlay else { return };
    match ov {
        Overlay::Presets => match key.code {
            KeyCode::Esc | KeyCode::Char('p') => app.overlay = None,
            KeyCode::Up => {
                if !snap.preset_names.is_empty() {
                    let n = snap.preset_names.len();
                    app.preset_cursor = (app.preset_cursor + n - 1) % n;
                }
            }
            KeyCode::Down => {
                if !snap.preset_names.is_empty() {
                    app.preset_cursor = (app.preset_cursor + 1) % snap.preset_names.len();
                }
            }
            KeyCode::Enter => {
                ctrl.handle(AppCommand::LoadPresetIndex(app.preset_cursor));
                app.overlay = None;
            }
            KeyCode::Char('s') => app.open_prompt(PromptKind::SavePreset, String::new()),
            _ => {}
        },
        Overlay::AmpPicker => match key.code {
            KeyCode::Esc | KeyCode::Char('M') => app.overlay = None,
            KeyCode::Up => {
                app.amp_cursor = (app.amp_cursor + AmpId::ALL.len() - 1) % AmpId::ALL.len();
            }
            KeyCode::Down => app.amp_cursor = (app.amp_cursor + 1) % AmpId::ALL.len(),
            KeyCode::Enter => {
                let amp = AmpId::ALL[app.amp_cursor.min(AmpId::ALL.len() - 1)];
                ctrl.handle(AppCommand::SetAmp(amp));
                app.overlay = None;
            }
            _ => {}
        },
        Overlay::CabPicker => match key.code {
            KeyCode::Esc | KeyCode::Char('N') => app.overlay = None,
            KeyCode::Up => {
                app.cab_cursor = (app.cab_cursor + CabId::ALL.len() - 1) % CabId::ALL.len();
            }
            KeyCode::Down => app.cab_cursor = (app.cab_cursor + 1) % CabId::ALL.len(),
            KeyCode::Enter => {
                let cab = CabId::ALL[app.cab_cursor.min(CabId::ALL.len() - 1)];
                ctrl.handle(AppCommand::SetCab(cab));
                app.overlay = None;
            }
            _ => {}
        },
        Overlay::Tuner => {
            if matches!(
                key.code,
                KeyCode::Esc | KeyCode::Char('t') | KeyCode::Char('q')
            ) {
                app.close_overlay(ctrl);
            }
        }
        Overlay::Calibration => match key.code {
            KeyCode::Esc | KeyCode::Char('c') => app.overlay = None,
            KeyCode::Char('p') => {
                ctrl.handle(AppCommand::SetPickupClass(snap.calibration.pickup.next()));
            }
            KeyCode::Char('m') | KeyCode::Char(' ') => {
                if snap.calibration.measuring {
                    ctrl.handle(AppCommand::StopCalibration);
                } else {
                    ctrl.handle(AppCommand::StartCalibration);
                }
            }
            KeyCode::Char('-') => {
                ctrl.handle(AppCommand::SetInputTrim(snap.calibration.trim_db - 1.0));
            }
            KeyCode::Char('+') | KeyCode::Char('=') => {
                ctrl.handle(AppCommand::SetInputTrim(snap.calibration.trim_db + 1.0));
            }
            KeyCode::Enter => ctrl.handle(AppCommand::AcceptCalibration),
            _ => {}
        },
        Overlay::DeviceSetup => {
            let devices = ctrl.devices.clone();
            let mut view = app.device_view;
            match key.code {
                KeyCode::Esc | KeyCode::F(2) | KeyCode::Char('S') => {
                    app.overlay = None;
                    return;
                }
                KeyCode::Char('r') => {
                    ctrl.handle(AppCommand::RefreshDevices);
                    app.open_device_setup(ctrl);
                    return;
                }
                KeyCode::Up => {
                    view.cursor = view.cursor.saturating_sub(1);
                    view.sync_from_cursor(&devices);
                }
                KeyCode::Down => {
                    let total = view.total_rows(&devices);
                    if view.cursor + 1 < total {
                        view.cursor += 1;
                    }
                    view.sync_from_cursor(&devices);
                }
                KeyCode::Left => {
                    if view.cursor == view.channel_row(&devices) {
                        view.channel = view.channel.saturating_sub(1);
                    }
                }
                KeyCode::Right => {
                    if view.cursor == view.channel_row(&devices) {
                        let max_ch = devices
                            .inputs
                            .get(view.input_idx)
                            .map(|i| i.channels.max(1))
                            .unwrap_or(1);
                        if view.channel + 1 < max_ch {
                            view.channel += 1;
                        }
                    }
                }
                KeyCode::Enter => {
                    app.device_view = view;
                    app.confirm_device_setup(ctrl);
                    return;
                }
                _ => {}
            }
            view.clamp(&devices);
            app.device_view = view;
        }
        Overlay::AddPedal => match key.code {
            KeyCode::Esc | KeyCode::Char('a') => app.overlay = None,
            KeyCode::Up => app.pedal_cursor = (app.pedal_cursor + 11) % 12,
            KeyCode::Down => app.pedal_cursor = (app.pedal_cursor + 1) % 12,
            KeyCode::Enter => {
                let id = PedalId::ALL[app.pedal_cursor % 12];
                app.selected_stage = StageId::Pedal(id);
                ctrl.handle(AppCommand::ToggleStage(StageId::Pedal(id)));
            }
            _ => {}
        },
        Overlay::Help => match key.code {
            KeyCode::Esc | KeyCode::Char('k') | KeyCode::Char('?') => app.overlay = None,
            KeyCode::Up => app.help_scroll = app.help_scroll.saturating_sub(1),
            KeyCode::Down => app.help_scroll += 1,
            _ => {}
        },
        Overlay::Prompt(kind) => match key.code {
            KeyCode::Esc => app.overlay = None,
            KeyCode::Backspace => {
                app.prompt_text.pop();
            }
            KeyCode::Enter => confirm_prompt(app, kind, ctrl),
            KeyCode::Char(ch) if app.prompt_text.len() < 512 => {
                app.prompt_text.push(ch);
            }
            _ => {}
        },
    }
}

/// Confirm the single-line prompt text for the given prompt kind.
pub(crate) fn confirm_prompt(app: &mut App, kind: PromptKind, ctrl: &mut StudioController) {
    let text = app.prompt_text.trim().to_owned();
    app.overlay = None;
    match kind {
        PromptKind::SavePreset => {
            if !text.is_empty() {
                ctrl.handle(AppCommand::SavePreset { name: text });
            }
        }
        PromptKind::ImportPath => {
            if !text.is_empty() {
                ctrl.handle(AppCommand::TrackImport {
                    path: PathBuf::from(text),
                });
            }
        }
        PromptKind::ExportPath => {
            if !text.is_empty() {
                ctrl.handle(AppCommand::ExportWav {
                    path: PathBuf::from(text),
                });
            }
        }
    }
}
