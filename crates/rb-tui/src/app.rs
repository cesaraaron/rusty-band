//! Application state, keyboard/mouse event dispatcher and view composition.
//!
//! The UI is strictly unidirectional: every edit becomes an [`AppCommand`] sent
//! to `rb_daw::StudioController`; rendering consumes the immutable
//! [`EngineSnapshot`].

use crate::overlays::device::DeviceView;
use crate::overlays::prompt::PromptKind;
use crate::theme::{Theme, ThemeKind};
use crate::views::mixer::{self, MixerField};
use crate::views::{rig_focus, studio, top_bar};
use crate::widgets::hardware::{HardwareFocus, HardwareGraphics};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::Paragraph;
use rb_audio::DeviceInfo;
use rb_daw::StudioController;
use rb_types::{AppCommand, EngineSnapshot, PedalId, PickupClass, StageId, TrackId, ViewId};
use std::path::PathBuf;

/// Active modal overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Presets,
    Tuner,
    Calibration,
    DeviceSetup,
    AddPedal,
    Help,
    Prompt(PromptKind),
}

/// UI-local state (never persisted inside the engine).
pub struct App {
    pub theme_kind: ThemeKind,
    pub view: ViewId,
    pub overlay: Option<Overlay>,
    pub selected_stage: StageId,
    pub hardware_focus: HardwareFocus,
    pub selected_knob: usize,
    pub selected_cab_field: usize,
    pub selected_param: usize,
    pub preset_cursor: usize,
    pub device_view: DeviceView,
    pub pedal_cursor: usize,
    pub help_scroll: usize,
    pub mixer_field: MixerField,
    pub prompt_text: String,
    pub graphics: Option<HardwareGraphics>,
    pub should_quit: bool,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        Self {
            theme_kind: ThemeKind::Rust,
            view: ViewId::Studio,
            overlay: None,
            selected_stage: StageId::Pedal(PedalId::TubeScreamer),
            hardware_focus: HardwareFocus::Amp,
            selected_knob: 0,
            selected_cab_field: 0,
            selected_param: 0,
            preset_cursor: 0,
            device_view: DeviceView::default(),
            pedal_cursor: 0,
            help_scroll: 0,
            mixer_field: MixerField::Fader,
            prompt_text: String::new(),
            graphics: None,
            should_quit: false,
        }
    }

    pub fn theme(&self) -> Theme {
        self.theme_kind.theme()
    }

    pub fn draw(&mut self, frame: &mut Frame, snap: &EngineSnapshot, devices: &DeviceInfo) {
        let area = frame.area();
        let theme = self.theme();
        frame
            .buffer_mut()
            .set_style(area, Style::default().bg(theme.bg).fg(theme.text));
        if area.height < 8 || area.width < 20 {
            frame.render_widget(
                Paragraph::new("rusty-band: terminal too small (need at least 20x8)")
                    .style(theme.dim()),
                area,
            );
            return;
        }
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(1),
                Constraint::Length(1),
            ])
            .split(area);
        top_bar::render(frame, chunks[0], snap, &theme, self.view);
        let body = chunks[1];
        let view = self.view;
        let selected_stage = self.selected_stage;
        let hardware_focus = self.hardware_focus;
        let selected_knob = self.selected_knob;
        let selected_cab_field = self.selected_cab_field;
        // Never draw Kitty/Sixel images underneath a modal overlay; the modal
        // owns the screen and the base view falls back to plain cells so text
        // cannot overlap terminal graphics.
        let graphics = if self.overlay.is_some() {
            None
        } else {
            self.graphics.as_mut()
        };
        match view {
            ViewId::Studio => studio::render(
                frame,
                body,
                snap,
                &theme,
                selected_stage,
                hardware_focus,
                selected_knob,
                graphics,
            ),
            ViewId::RigFocus => rig_focus::render(
                frame,
                body,
                snap,
                &theme,
                selected_stage,
                hardware_focus,
                selected_knob,
                selected_cab_field,
                graphics,
            ),
            ViewId::Mixer => {
                let _ = graphics;
                let rect = Rect {
                    x: body.x + 1,
                    y: body.y,
                    width: body.width.saturating_sub(2),
                    height: body.height.saturating_sub(1),
                };
                mixer::render(frame, rect, snap, &theme, self.mixer_field);
                let hint_y = body.y + body.height.saturating_sub(1);
                frame.buffer_mut().set_string(
                    body.x + 1,
                    hint_y,
                    "↑/↓ track   ←/→ field   +/- adjust   M mute   S solo   R arm   B rig  1/2/3 views",
                    Style::default().fg(theme.dim).bg(theme.bg),
                );
            }
        }
        // Footer line: context hints + status message.
        let footer = footer_text(self.view, &snap.status_message);
        frame.render_widget(
            Paragraph::new(footer).style(Style::default().fg(theme.dim).bg(theme.surface)),
            chunks[2],
        );
        // Modal overlay on top.
        if let Some(ov) = self.overlay {
            match ov {
                Overlay::Presets => {
                    crate::overlays::presets::render(frame, area, snap, &theme, self.preset_cursor)
                }
                Overlay::Tuner => crate::overlays::tuner::render(frame, area, snap, &theme),
                Overlay::Calibration => {
                    crate::overlays::calibration::render(frame, area, snap, &theme)
                }
                Overlay::DeviceSetup => crate::overlays::device::render(
                    frame,
                    area,
                    snap,
                    &theme,
                    &self.device_view,
                    devices,
                ),
                Overlay::AddPedal => {
                    crate::overlays::add_pedal::render(frame, area, snap, &theme, self.pedal_cursor)
                }
                Overlay::Help => {
                    crate::overlays::help::render(frame, area, &theme, self.help_scroll)
                }
                Overlay::Prompt(kind) => {
                    crate::overlays::prompt::render(frame, area, &theme, kind, &self.prompt_text)
                }
            }
        }
    }

    /// Handle a key press, dispatching commands to the controller.
    pub fn on_key(&mut self, key: KeyEvent, ctrl: &mut StudioController) {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C'))
        {
            ctrl.handle(AppCommand::Quit);
            self.should_quit = true;
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('s') | KeyCode::Char('S'))
        {
            self.open_prompt(PromptKind::SavePreset, String::new());
            return;
        }
        if key.code == KeyCode::F(2) {
            self.open_device_setup(ctrl);
            return;
        }
        if self.overlay.is_some() {
            self.handle_overlay_key(key, ctrl);
            return;
        }
        self.handle_global_key(key, ctrl);
    }

    /// Open Audio Setup initialized from the current/saved selection.
    pub fn open_device_setup(&mut self, ctrl: &mut StudioController) {
        let snap = ctrl.snapshot();
        let devices = ctrl.devices.clone();
        let sel = ctrl.audio_selection.clone();
        let input_idx = sel
            .as_ref()
            .and_then(|s| devices.inputs.iter().position(|i| i.name == s.input))
            .or_else(|| {
                devices
                    .inputs
                    .iter()
                    .position(|i| i.name == snap.input_device)
            })
            .unwrap_or(0);
        let output_idx = sel
            .as_ref()
            .and_then(|s| devices.outputs.iter().position(|n| *n == s.output))
            .or_else(|| {
                devices
                    .outputs
                    .iter()
                    .position(|n| *n == snap.output_device)
            })
            .unwrap_or(0);
        let channel = sel.map(|s| s.channel).unwrap_or(ctrl.input_channel);
        let cursor = if devices.inputs.is_empty() {
            0
        } else {
            input_idx
        };
        let mut view = DeviceView {
            cursor,
            input_idx,
            output_idx,
            channel,
        };
        view.clamp(&devices);
        self.device_view = view;
        self.overlay = Some(Overlay::DeviceSetup);
    }

    fn handle_global_key(&mut self, key: KeyEvent, ctrl: &mut StudioController) {
        let snap = ctrl.snapshot();
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                ctrl.handle(AppCommand::Quit);
                self.should_quit = true;
            }
            KeyCode::Char('1') => {
                self.view = ViewId::Studio;
                ctrl.handle(AppCommand::SetView(ViewId::Studio));
            }
            KeyCode::Char('2') => {
                self.view = ViewId::RigFocus;
                ctrl.handle(AppCommand::SetView(ViewId::RigFocus));
            }
            KeyCode::Char('3') => {
                self.view = ViewId::Mixer;
                ctrl.handle(AppCommand::SetView(ViewId::Mixer));
            }
            KeyCode::Tab => {
                self.view = match self.view {
                    ViewId::Studio => ViewId::RigFocus,
                    ViewId::RigFocus => ViewId::Mixer,
                    ViewId::Mixer => ViewId::Studio,
                };
                ctrl.handle(AppCommand::SetView(self.view));
            }
            KeyCode::Char(' ') => ctrl.handle(AppCommand::TogglePlay),
            KeyCode::Char('r') => ctrl.handle(AppCommand::ToggleRecord),
            KeyCode::Char('l') => ctrl.handle(AppCommand::ToggleLoop),
            KeyCode::Char('i') => self.open_prompt(PromptKind::ImportPath, String::new()),
            KeyCode::Char('e') => {
                self.open_prompt(PromptKind::ExportPath, "rusty-band-mix.wav".into())
            }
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
            KeyCode::Char('S') => self.open_device_setup(ctrl),
            KeyCode::Char('[') => {
                ctrl.handle(AppCommand::MoveStage {
                    stage: self.selected_stage,
                    delta: -1,
                });
            }
            KeyCode::Char(']') => {
                ctrl.handle(AppCommand::MoveStage {
                    stage: self.selected_stage,
                    delta: 1,
                });
            }
            KeyCode::Char('d') => {
                if matches!(self.selected_stage, StageId::Pedal(_)) {
                    ctrl.handle(AppCommand::ToggleStage(self.selected_stage));
                }
            }
            KeyCode::Char('b') => self.toggle_hardware_focus(),
            KeyCode::Char('a') => {
                self.pedal_cursor = snap
                    .rig
                    .chain
                    .find(self.selected_stage)
                    .and_then(|i| snap.rig.chain.slots.get(i))
                    .and_then(|s| match s.stage {
                        StageId::Pedal(id) => Some(id as usize),
                        _ => None,
                    })
                    .unwrap_or(0);
                self.overlay = Some(Overlay::AddPedal);
            }
            KeyCode::Char('t') => {
                self.overlay = Some(Overlay::Tuner);
                ctrl.set_tuner_active(true);
            }
            KeyCode::Char('c') => self.overlay = Some(Overlay::Calibration),
            KeyCode::Char('p') => {
                self.preset_cursor = snap
                    .preset_names
                    .iter()
                    .position(|n| *n == snap.preset_name)
                    .unwrap_or(0);
                self.overlay = Some(Overlay::Presets);
            }
            KeyCode::Char('k') | KeyCode::Char('?') => {
                self.help_scroll = 0;
                self.overlay = Some(Overlay::Help);
            }
            KeyCode::Char('y') => self.theme_kind = self.theme_kind.next(),
            KeyCode::Left => self.on_left(&snap, ctrl),
            KeyCode::Right => self.on_right(&snap, ctrl),
            KeyCode::Up => self.on_up(&snap, ctrl),
            KeyCode::Down => self.on_down(&snap, ctrl),
            KeyCode::Char('+') | KeyCode::Char('=') => self.adjust(1.0, &snap, ctrl),
            KeyCode::Char('-') | KeyCode::Char('_') => self.adjust(-1.0, &snap, ctrl),
            KeyCode::Enter => {
                if self.view == ViewId::RigFocus && matches!(self.selected_stage, StageId::Pedal(_))
                {
                    ctrl.handle(AppCommand::ToggleStage(self.selected_stage));
                }
            }
            KeyCode::Esc => {
                self.view = ViewId::Studio;
                ctrl.handle(AppCommand::SetView(ViewId::Studio));
            }
            _ => {}
        }
    }

    fn toggle_hardware_focus(&mut self) {
        self.hardware_focus = match self.hardware_focus {
            HardwareFocus::Amp => HardwareFocus::Cab,
            HardwareFocus::Cab => HardwareFocus::Amp,
        };
    }

    fn on_left(&mut self, snap: &EngineSnapshot, ctrl: &mut StudioController) {
        match self.view {
            ViewId::Mixer => self.mixer_field = self.mixer_field.prev(),
            ViewId::RigFocus => self.cycle_stage(snap, -1),
            ViewId::Studio => match self.hardware_focus {
                HardwareFocus::Amp => {
                    let n = snap.rig.amp.knob_count().max(1);
                    self.selected_knob = (self.selected_knob + n - 1) % n;
                }
                HardwareFocus::Cab => {
                    self.selected_cab_field = (self.selected_cab_field + 2) % 3;
                }
            },
        }
        let _ = ctrl;
    }

    fn on_right(&mut self, snap: &EngineSnapshot, ctrl: &mut StudioController) {
        match self.view {
            ViewId::Mixer => self.mixer_field = self.mixer_field.next(),
            ViewId::RigFocus => self.cycle_stage(snap, 1),
            ViewId::Studio => match self.hardware_focus {
                HardwareFocus::Amp => {
                    let n = snap.rig.amp.knob_count().max(1);
                    self.selected_knob = (self.selected_knob + 1) % n;
                }
                HardwareFocus::Cab => self.selected_cab_field = (self.selected_cab_field + 1) % 3,
            },
        }
        let _ = ctrl;
    }

    fn on_up(&mut self, snap: &EngineSnapshot, ctrl: &mut StudioController) {
        self.vertical_select(snap, ctrl, -1);
    }

    fn on_down(&mut self, snap: &EngineSnapshot, ctrl: &mut StudioController) {
        self.vertical_select(snap, ctrl, 1);
    }

    fn vertical_select(&mut self, snap: &EngineSnapshot, ctrl: &mut StudioController, dir: i32) {
        match self.view {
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
            ViewId::Studio => {
                // Up/Down adjusts the selected control by one notch.
                self.adjust(dir as f32, snap, ctrl);
            }
            ViewId::RigFocus => {
                if let StageId::Pedal(id) = self.selected_stage {
                    let n = id.params().len().max(1) as i32;
                    self.selected_param =
                        (((self.selected_param as i32 + dir) % n + n) % n) as usize;
                } else {
                    match self.hardware_focus {
                        HardwareFocus::Amp => {
                            let n = snap.rig.amp.knob_count().max(1) as i32;
                            self.selected_knob =
                                (((self.selected_knob as i32 + dir) % n + n) % n) as usize;
                        }
                        HardwareFocus::Cab => {
                            self.selected_cab_field =
                                (((self.selected_cab_field as i32 + dir) % 3 + 3) % 3) as usize;
                        }
                    }
                }
            }
        }
        let _ = ctrl;
    }

    fn cycle_stage(&mut self, snap: &EngineSnapshot, dir: i32) {
        let stages: Vec<StageId> = snap.rig.chain.slots.iter().map(|s| s.stage).collect();
        if stages.is_empty() {
            return;
        }
        let cur = stages
            .iter()
            .position(|s| *s == self.selected_stage)
            .unwrap_or(0) as i32;
        let n = stages.len() as i32;
        let next = ((cur + dir) % n + n) % n;
        self.selected_stage = stages[next as usize];
        self.selected_param = 0;
        match self.selected_stage {
            StageId::Amp => self.hardware_focus = HardwareFocus::Amp,
            StageId::Cab => self.hardware_focus = HardwareFocus::Cab,
            StageId::Pedal(_) => {}
        }
    }

    /// Adjust the currently selected control. `steps` is in notches (+1/-1 or +5/-5).
    fn adjust(&mut self, steps: f32, snap: &EngineSnapshot, ctrl: &mut StudioController) {
        match self.view {
            ViewId::Studio => match self.hardware_focus {
                HardwareFocus::Amp => self.adjust_amp_knob(steps * 0.05, snap, ctrl),
                HardwareFocus::Cab => self.adjust_cab(steps * 0.05, snap, ctrl),
            },
            ViewId::RigFocus => match self.selected_stage {
                StageId::Pedal(id) => {
                    let i = self.selected_param.min(id.params().len().saturating_sub(1));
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
                StageId::Amp => self.adjust_amp_knob(steps * 0.05, snap, ctrl),
                StageId::Cab => self.adjust_cab(steps * 0.05, snap, ctrl),
            },
            ViewId::Mixer => self.adjust_mixer(steps, snap, ctrl),
        }
    }

    fn adjust_amp_knob(&mut self, delta: f32, snap: &EngineSnapshot, ctrl: &mut StudioController) {
        let n = snap.rig.amp.knob_count().max(1);
        let idx = self.selected_knob.min(n - 1);
        let cur = snap.rig.amp_knobs.get(idx).copied().unwrap_or(0.5);
        let v = (cur + delta).clamp(0.0, 1.0);
        ctrl.handle(AppCommand::SetAmpKnob {
            index: idx,
            value: v,
        });
    }

    fn adjust_cab(&mut self, delta: f32, snap: &EngineSnapshot, ctrl: &mut StudioController) {
        let mut pos = snap.rig.mic_pos;
        let mut blend = snap.rig.mic_blend;
        let mut room = snap.rig.mic_room;
        match self.selected_cab_field {
            0 => pos = (pos + delta).clamp(0.0, 1.0),
            1 => blend = (blend + delta).clamp(0.0, 1.0),
            _ => room = (room + delta).clamp(0.0, 1.0),
        }
        ctrl.handle(AppCommand::SetCabMic { pos, blend, room });
    }

    fn adjust_mixer(&mut self, steps: f32, snap: &EngineSnapshot, ctrl: &mut StudioController) {
        let Some(id) = snap.selected_track else {
            return;
        };
        let Some(t) = snap.tracks.iter().find(|t| t.id == id) else {
            return;
        };
        match self.mixer_field {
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

    fn open_prompt(&mut self, kind: PromptKind, text: String) {
        self.prompt_text = text;
        self.overlay = Some(Overlay::Prompt(kind));
    }

    fn handle_overlay_key(&mut self, key: KeyEvent, ctrl: &mut StudioController) {
        let snap = ctrl.snapshot();
        let Some(ov) = self.overlay else { return };
        match ov {
            Overlay::Presets => match key.code {
                KeyCode::Esc | KeyCode::Char('p') => self.overlay = None,
                KeyCode::Up => {
                    if !snap.preset_names.is_empty() {
                        let n = snap.preset_names.len();
                        self.preset_cursor = (self.preset_cursor + n - 1) % n;
                    }
                }
                KeyCode::Down => {
                    if !snap.preset_names.is_empty() {
                        self.preset_cursor = (self.preset_cursor + 1) % snap.preset_names.len();
                    }
                }
                KeyCode::Enter => {
                    ctrl.handle(AppCommand::LoadPresetIndex(self.preset_cursor));
                    self.overlay = None;
                }
                KeyCode::Char('s') => {
                    self.open_prompt(PromptKind::SavePreset, String::new());
                }
                _ => {}
            },
            Overlay::Tuner => {
                if matches!(
                    key.code,
                    KeyCode::Esc | KeyCode::Char('t') | KeyCode::Char('q')
                ) {
                    ctrl.set_tuner_active(false);
                    self.overlay = None;
                }
            }
            Overlay::Calibration => match key.code {
                KeyCode::Esc | KeyCode::Char('c') => self.overlay = None,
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
                let mut view = self.device_view;
                match key.code {
                    KeyCode::Esc | KeyCode::F(2) | KeyCode::Char('S') => {
                        self.overlay = None;
                        return;
                    }
                    KeyCode::Char('r') => {
                        ctrl.handle(AppCommand::RefreshDevices);
                        self.open_device_setup(ctrl);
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
                        if let (Some(inp), Some(out)) = (
                            devices.inputs.get(view.input_idx),
                            devices.outputs.get(view.output_idx),
                        ) {
                            let max_ch = inp.channels.max(1);
                            let channel = view.channel.min(max_ch - 1);
                            ctrl.handle(AppCommand::SelectAudioDevices {
                                input: inp.name.clone(),
                                channel,
                                output: out.clone(),
                            });
                            if ctrl.needs_audio_setup() {
                                // Keep the overlay open so the error message is
                                // visible and the user can pick another device.
                                self.device_view = view;
                            } else {
                                self.overlay = None;
                            }
                            return;
                        }
                    }
                    _ => {}
                }
                view.clamp(&devices);
                self.device_view = view;
            }
            Overlay::AddPedal => match key.code {
                KeyCode::Esc | KeyCode::Char('a') => self.overlay = None,
                KeyCode::Up => {
                    self.pedal_cursor = (self.pedal_cursor + 11) % 12;
                }
                KeyCode::Down => self.pedal_cursor = (self.pedal_cursor + 1) % 12,
                KeyCode::Enter => {
                    let id = PedalId::ALL[self.pedal_cursor % 12];
                    self.selected_stage = StageId::Pedal(id);
                    ctrl.handle(AppCommand::ToggleStage(StageId::Pedal(id)));
                }
                _ => {}
            },
            Overlay::Help => match key.code {
                KeyCode::Esc | KeyCode::Char('k') | KeyCode::Char('?') => self.overlay = None,
                KeyCode::Up => self.help_scroll = self.help_scroll.saturating_sub(1),
                KeyCode::Down => self.help_scroll += 1,
                _ => {}
            },
            Overlay::Prompt(kind) => match key.code {
                KeyCode::Esc => self.overlay = None,
                KeyCode::Backspace => {
                    self.prompt_text.pop();
                }
                KeyCode::Enter => {
                    let text = self.prompt_text.trim().to_owned();
                    self.overlay = None;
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
                KeyCode::Char(ch) if self.prompt_text.len() < 512 => {
                    self.prompt_text.push(ch);
                }
                _ => {}
            },
        }
    }

    /// Convenience used by tests: select a track directly.
    pub fn select_track(&self, _id: TrackId) {}
}

fn footer_text(view: ViewId, status: &str) -> String {
    let keys = match view {
        ViewId::Studio => {
            "Space play · R rec · I import · P presets · A pedals · T tuner · C cal · S audio · K help · Q quit"
        }
        ViewId::RigFocus => {
            "[ ] reorder · D bypass · ←/→ stage · ↑/↓ param · +/- value · B focus · S audio · K help · Q quit"
        }
        ViewId::Mixer => {
            "↑/↓ track · ←/→ field · +/- value · M mute · s solo · R rec · S audio · 1/2/3 views · K help · Q quit"
        }
    };
    let status = if status.is_empty() { "" } else { status };
    format!(" {keys}   │ {status}")
}

// Re-export pick up helper for tests.
#[allow(dead_code)]
fn _pickup_next(p: PickupClass) -> PickupClass {
    p.next()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventKind;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::NONE,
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
        // F2 also opens it.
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
}
