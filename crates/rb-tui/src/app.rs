//! Application state, frame composition and graphics flush lifecycle.
//!
//! The UI is strictly unidirectional: every edit becomes an [`AppCommand`] sent
//! to `rb_daw::StudioController`; rendering consumes the immutable
//! [`EngineSnapshot`]. Keyboard handling lives in `keys.rs`, mouse drag/click
//! dispatch in `mouse.rs`.

use crate::graphics::HardwareGraphics;
use crate::hit::{HitMap, HitTarget};
use crate::overlays::device::DeviceView;
use crate::overlays::prompt::PromptKind;
use crate::theme::{Theme, ThemeKind};
use crate::views::mixer::{self, MixerField};
use crate::views::{rig_focus, studio, top_bar};
use crate::widgets::hardware::HardwareFocus;
use crossterm::event::{KeyEvent, MouseEvent};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::Paragraph;
use rb_audio::DeviceInfo;
use rb_daw::StudioController;
use rb_types::{AmpId, CabId, EngineSnapshot, PedalId, StageId, ViewId};
use std::io::{self, Write};

/// Active modal overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Presets,
    AmpPicker,
    CabPicker,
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
    pub amp_cursor: usize,
    pub cab_cursor: usize,
    pub device_view: DeviceView,
    pub pedal_cursor: usize,
    pub help_scroll: usize,
    pub mixer_field: MixerField,
    pub prompt_text: String,
    pub graphics: Option<HardwareGraphics>,
    pub hit_map: HitMap,
    pub should_quit: bool,
    pub(crate) drag_target: Option<HitTarget>,
    pub(crate) drag_row: u16,
    pub(crate) drag_col: u16,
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
            amp_cursor: 0,
            cab_cursor: 0,
            device_view: DeviceView::default(),
            pedal_cursor: 0,
            help_scroll: 0,
            mixer_field: MixerField::Fader,
            prompt_text: String::new(),
            graphics: None,
            hit_map: HitMap::new(),
            should_quit: false,
            drag_target: None,
            drag_row: 0,
            drag_col: 0,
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
        self.hit_map.clear();
        if let Some(g) = self.graphics.as_mut() {
            g.begin_frame();
        }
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
        top_bar::render(frame, chunks[0], snap, &theme, self.view, &mut self.hit_map);
        let body = chunks[1];
        let view = self.view;
        // Halfblocks are ordinary cells and render safely under modals; Kitty
        // direct placements are suppressed while a modal is open so text can
        // never overlap terminal-side images.
        let allow_under_overlay = self
            .graphics
            .as_ref()
            .is_some_and(|g| g.draws_under_overlays());
        let mut graphics = if self.overlay.is_some() && !allow_under_overlay {
            None
        } else {
            self.graphics.as_mut()
        };
        let hit = &mut self.hit_map;
        match view {
            ViewId::Studio => studio::render(
                frame,
                body,
                snap,
                &theme,
                self.selected_stage,
                self.hardware_focus,
                self.selected_knob,
                self.selected_cab_field,
                graphics.as_deref_mut(),
                hit,
            ),
            ViewId::RigFocus => rig_focus::render(
                frame,
                body,
                snap,
                &theme,
                self.selected_stage,
                self.hardware_focus,
                self.selected_knob,
                self.selected_cab_field,
                self.selected_param,
                graphics.as_deref_mut(),
                hit,
            ),
            ViewId::Mixer => {
                let _ = graphics;
                let rect = Rect {
                    x: body.x + 1,
                    y: body.y,
                    width: body.width.saturating_sub(2),
                    height: body.height,
                };
                mixer::render(frame, rect, snap, &theme, self.mixer_field, hit);
            }
        }
        let footer = footer_text(self.view, &snap.status_message);
        frame.render_widget(
            Paragraph::new(footer).style(Style::default().fg(theme.dim).bg(theme.surface)),
            chunks[2],
        );
        if let Some(ov) = self.overlay {
            let hit = &mut self.hit_map;
            match ov {
                Overlay::Presets => crate::overlays::presets::render(
                    frame,
                    area,
                    snap,
                    &theme,
                    self.preset_cursor,
                    hit,
                ),
                Overlay::AmpPicker => crate::overlays::amp_picker::render(
                    frame,
                    area,
                    snap,
                    &theme,
                    self.amp_cursor,
                    hit,
                ),
                Overlay::CabPicker => crate::overlays::cab_picker::render(
                    frame,
                    area,
                    snap,
                    &theme,
                    self.cab_cursor,
                    hit,
                ),
                Overlay::Tuner => crate::overlays::tuner::render(frame, area, snap, &theme, hit),
                Overlay::Calibration => {
                    crate::overlays::calibration::render(frame, area, snap, &theme, hit)
                }
                Overlay::DeviceSetup => crate::overlays::device::render(
                    frame,
                    area,
                    snap,
                    &theme,
                    &self.device_view,
                    devices,
                    hit,
                ),
                Overlay::AddPedal => crate::overlays::add_pedal::render(
                    frame,
                    area,
                    snap,
                    &theme,
                    self.pedal_cursor,
                    hit,
                ),
                Overlay::Help => {
                    crate::overlays::help::render(frame, area, &theme, self.help_scroll, hit)
                }
                Overlay::Prompt(kind) => crate::overlays::prompt::render(
                    frame,
                    area,
                    &theme,
                    kind,
                    &self.prompt_text,
                    hit,
                ),
            }
        }
    }

    /// Emit Kitty-direct placements (and clears) after Ratatui has flushed.
    pub fn flush_graphics(&mut self, out: &mut impl Write) -> io::Result<()> {
        if let Some(g) = self.graphics.as_mut() {
            g.flush_post_draw(out)?;
        }
        Ok(())
    }

    /// Clear any Kitty placements before restoring the terminal on exit.
    pub fn clear_graphics_screen(&mut self, out: &mut impl Write) -> io::Result<()> {
        if let Some(g) = self.graphics.as_mut() {
            g.emit_clear(out)?;
        }
        Ok(())
    }

    pub(crate) fn open_presets(&mut self, snap: &EngineSnapshot) {
        self.preset_cursor = snap
            .preset_names
            .iter()
            .position(|n| *n == snap.preset_name)
            .unwrap_or(0);
        self.overlay = Some(Overlay::Presets);
    }

    pub(crate) fn open_amp_picker(&mut self, snap: &EngineSnapshot) {
        self.amp_cursor = AmpId::ALL
            .iter()
            .position(|a| *a == snap.rig.amp)
            .unwrap_or(0);
        self.overlay = Some(Overlay::AmpPicker);
    }

    pub(crate) fn open_cab_picker(&mut self, snap: &EngineSnapshot) {
        self.cab_cursor = CabId::ALL
            .iter()
            .position(|c| *c == snap.rig.cab)
            .unwrap_or(0);
        self.overlay = Some(Overlay::CabPicker);
    }

    pub(crate) fn open_add_pedal(&mut self, snap: &EngineSnapshot) {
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

    pub(crate) fn open_prompt(&mut self, kind: PromptKind, text: String) {
        self.prompt_text = text;
        self.overlay = Some(Overlay::Prompt(kind));
    }

    pub(crate) fn close_overlay(&mut self, ctrl: &mut StudioController) {
        if matches!(self.overlay, Some(Overlay::Tuner)) {
            ctrl.set_tuner_active(false);
        }
        self.overlay = None;
        self.drag_target = None;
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

    /// Confirm the pending Audio Setup selection (Enter key or mouse click).
    pub(crate) fn confirm_device_setup(&mut self, ctrl: &mut StudioController) {
        let devices = ctrl.devices.clone();
        let mut view = self.device_view;
        view.clamp(&devices);
        if let (Some(inp), Some(out)) = (
            devices.inputs.get(view.input_idx),
            devices.outputs.get(view.output_idx),
        ) {
            let max_ch = inp.channels.max(1);
            let channel = view.channel.min(max_ch - 1);
            ctrl.handle(rb_types::AppCommand::SelectAudioDevices {
                input: inp.name.clone(),
                channel,
                output: out.clone(),
            });
            if ctrl.needs_audio_setup() {
                self.device_view = view;
            } else {
                self.overlay = None;
            }
        }
    }

    pub fn on_key(&mut self, key: KeyEvent, ctrl: &mut StudioController) {
        crate::keys::on_key(self, key, ctrl);
    }

    pub fn on_mouse(&mut self, mouse: MouseEvent, ctrl: &mut StudioController) {
        crate::mouse::on_mouse(self, mouse, ctrl);
    }
}

fn footer_text(view: ViewId, status: &str) -> String {
    let keys = match view {
        ViewId::Studio => {
            "Space play · R rec · I import · P presets · A pedals · M/N amp/cab · S audio · K help · Q quit"
        }
        ViewId::RigFocus => {
            "click ◀/▶ · D bypass · ←/→ stage · drag params/knobs · M/N amp/cab · S audio · K help"
        }
        ViewId::Mixer => {
            "↑/↓ track · ←/→ field · +/- value · M mute · S solo · R rec · drag faders · S audio · 1/2/3"
        }
    };
    let status = if status.is_empty() { "" } else { status };
    format!(" {keys}   │ {status}")
}
