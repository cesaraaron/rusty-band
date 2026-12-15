//! Rig configuration and the ordered signal chain (frozen contracts).

use crate::ids::{AmpId, CabId, MAX_AMP_KNOBS, MAX_PEDAL_PARAMS, PedalId, StageId};
use serde::{Deserialize, Serialize};

/// Default mic position: slightly off-centre (0 = edge, 0.5 = neutral, 1 = centre).
pub const DEFAULT_MIC_POS: f32 = 0.4;
pub const DEFAULT_MASTER_WIDTH: f32 = 1.0;
pub const DEFAULT_MASTER_OUTPUT: f32 = 0.5;
/// Program/monitor bus trim in linear gain (`-5 dB`).
pub const MIX_HEADROOM: f32 = 0.562_341_3;

/// One slot of the signal chain. Parameters are normalized `0.0..=1.0` (pedals).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChainSlot {
    pub stage: StageId,
    pub bypassed: bool,
    pub params: [f32; MAX_PEDAL_PARAMS],
}

impl ChainSlot {
    pub fn new(stage: StageId, bypassed: bool, params: [f32; MAX_PEDAL_PARAMS]) -> Self {
        Self {
            stage,
            bypassed,
            params,
        }
    }

    pub fn pedal(id: PedalId, bypassed: bool) -> Self {
        Self {
            stage: StageId::Pedal(id),
            bypassed,
            params: id.default_params(),
        }
    }

    pub fn amp() -> Self {
        Self {
            stage: StageId::Amp,
            bypassed: false,
            params: [0.0; MAX_PEDAL_PARAMS],
        }
    }

    pub fn cab() -> Self {
        Self {
            stage: StageId::Cab,
            bypassed: false,
            params: [0.0; MAX_PEDAL_PARAMS],
        }
    }

    pub fn clamp_params(&mut self) {
        for v in &mut self.params {
            *v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
    }
}

/// Ordered signal chain with the invariant: every stage appears exactly once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SignalChain {
    pub slots: Vec<ChainSlot>,
}

impl Default for SignalChain {
    fn default() -> Self {
        Self::new_default()
    }
}

impl SignalChain {
    /// Default order: pre pedals → Amp → Cab → post pedals.
    pub fn new_default() -> Self {
        let pre = [
            PedalId::NoiseGate,
            PedalId::Wah,
            PedalId::Compressor,
            PedalId::Fuzz,
            PedalId::TubeScreamer,
            PedalId::CleanBoost,
        ];
        let post = [
            PedalId::Phaser,
            PedalId::Flanger,
            PedalId::Chorus,
            PedalId::Rotary,
            PedalId::Delay,
            PedalId::Reverb,
        ];
        let mut slots = Vec::with_capacity(14);
        for id in pre {
            slots.push(ChainSlot::pedal(id, true));
        }
        slots.push(ChainSlot::amp());
        slots.push(ChainSlot::cab());
        for id in post {
            slots.push(ChainSlot::pedal(id, true));
        }
        Self { slots }
    }

    pub fn find(&self, stage: StageId) -> Option<usize> {
        self.slots.iter().position(|s| s.stage == stage)
    }

    pub fn slot(&self, stage: StageId) -> Option<&ChainSlot> {
        self.slots.iter().find(|s| s.stage == stage)
    }

    pub fn slot_mut(&mut self, stage: StageId) -> Option<&mut ChainSlot> {
        self.slots.iter_mut().find(|s| s.stage == stage)
    }

    /// True when the stage is present and not bypassed.
    pub fn is_active(&self, stage: StageId) -> bool {
        self.slot(stage).is_some_and(|s| !s.bypassed)
    }

    /// Toggle bypass for a pedal (Amp/Cab cannot be bypassed).
    pub fn toggle_bypass(&mut self, stage: StageId) -> Option<bool> {
        match stage {
            StageId::Pedal(_) => {
                let slot = self.slot_mut(stage)?;
                slot.bypassed = !slot.bypassed;
                Some(slot.bypassed)
            }
            StageId::Amp | StageId::Cab => None,
        }
    }

    /// Set one normalized parameter on a pedal slot.
    pub fn set_param(&mut self, id: PedalId, index: usize, value: f32) -> bool {
        let Some(slot) = self.slot_mut(StageId::Pedal(id)) else {
            return false;
        };
        if index >= MAX_PEDAL_PARAMS || index >= id.params().len() {
            return false;
        }
        slot.params[index] = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        true
    }

    /// Repair any persisted/incoming chain: drop unknowns/duplicates (Amp/Cab),
    /// append missing stages in default order, clamp params. Keeps Amp before Cab.
    pub fn sanitize(&mut self) {
        let mut seen_pedals = [false; 12];
        let mut seen_amp = false;
        let mut seen_cab = false;
        let mut out = Vec::with_capacity(14);
        for mut slot in self.slots.drain(..) {
            slot.clamp_params();
            match slot.stage {
                StageId::Pedal(id) => {
                    let idx = id as usize;
                    if !seen_pedals[idx] {
                        seen_pedals[idx] = true;
                        out.push(slot);
                    }
                }
                StageId::Amp => {
                    if !seen_amp {
                        seen_amp = true;
                        slot.bypassed = false;
                        out.push(slot);
                    }
                }
                StageId::Cab => {
                    if !seen_cab {
                        seen_cab = true;
                        slot.bypassed = false;
                        out.push(slot);
                    }
                }
            }
        }
        for id in PedalId::ALL {
            if !seen_pedals[id as usize] {
                out.push(ChainSlot::pedal(id, true));
            }
        }
        if !seen_amp {
            out.push(ChainSlot::amp());
        }
        if !seen_cab {
            out.push(ChainSlot::cab());
        }
        // Keep Amp before Cab by moving Cab after Amp if needed.
        if let (Some(ai), Some(ci)) = (
            out.iter().position(|s| s.stage == StageId::Amp),
            out.iter().position(|s| s.stage == StageId::Cab),
        ) && ci < ai
        {
            let cab = out.remove(ci);
            out.push(cab);
        }
        self.slots = out;
    }

    /// Move a pedal stage by `delta` positions (`-1` = earlier, `+1` = later).
    /// Returns true when the order changed. Amp/Cab stay fixed relative to each
    /// other; moving a pedal across them is allowed (pre ↔ post re-patch).
    pub fn move_stage(&mut self, stage: StageId, delta: i32) -> bool {
        if delta == 0 || matches!(stage, StageId::Amp | StageId::Cab) {
            return false;
        }
        let Some(mut idx) = self.find(stage) else {
            return false;
        };
        let n = self.slots.len() as i32;
        let mut moved = false;
        let steps = delta.abs();
        let dir = if delta > 0 { 1 } else { -1 };
        for _ in 0..steps {
            let next = idx as i32 + dir;
            if next < 0 || next >= n {
                break;
            }
            let next = next as usize;
            // Swapping a pedal with a neighbor is always safe; only Amp/Cab swap
            // is rejected (their relative order never changes).
            if matches!(self.slots[next].stage, StageId::Amp | StageId::Cab)
                && matches!(self.slots[idx].stage, StageId::Amp | StageId::Cab)
            {
                break;
            }
            self.slots.swap(idx, next);
            idx = next;
            moved = true;
        }
        moved
    }
}

/// Complete rig configuration persisted with presets and sessions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigConfig {
    pub amp: AmpId,
    /// Normalized `0..=1` knob positions for `amp.controls()` order.
    pub amp_knobs: [f32; MAX_AMP_KNOBS],
    pub cab: CabId,
    pub mic_pos: f32,
    pub mic_blend: f32,
    pub mic_room: f32,
    /// Name/path key of the loaded external IR (when `cab == ExternalIr`).
    pub external_ir: Option<String>,
    pub chain: SignalChain,
    pub master_width: f32,
    pub master_output: f32,
}

impl Default for RigConfig {
    fn default() -> Self {
        Self {
            amp: AmpId::Plexi,
            amp_knobs: AmpId::Plexi.default_knobs(),
            cab: CabId::Marshall,
            mic_pos: DEFAULT_MIC_POS,
            mic_blend: 0.0,
            mic_room: 0.0,
            external_ir: None,
            chain: SignalChain::new_default(),
            master_width: DEFAULT_MASTER_WIDTH,
            master_output: DEFAULT_MASTER_OUTPUT,
        }
    }
}

impl RigConfig {
    /// Clamp all continuous fields and repair the chain.
    pub fn sanitize(&mut self) {
        for v in &mut self.amp_knobs {
            *v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        self.mic_pos = clamp01(self.mic_pos, DEFAULT_MIC_POS);
        self.mic_blend = clamp01(self.mic_blend, 0.0);
        self.mic_room = clamp01(self.mic_room, 0.0);
        self.master_width = if self.master_width.is_finite() {
            self.master_width.clamp(0.0, 1.5)
        } else {
            DEFAULT_MASTER_WIDTH
        };
        self.master_output = clamp01(self.master_output, DEFAULT_MASTER_OUTPUT);
        self.chain.sanitize();
    }

    pub fn set_amp(&mut self, amp: AmpId) {
        if self.amp != amp {
            self.amp = amp;
            self.amp_knobs = amp.default_knobs();
        }
    }

    pub fn set_amp_knob(&mut self, index: usize, value: f32) -> bool {
        if index >= self.amp.knob_count() {
            return false;
        }
        self.amp_knobs[index] = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        true
    }

    pub fn toggle_stage(&mut self, stage: StageId) -> Option<bool> {
        self.chain.toggle_bypass(stage)
    }

    pub fn move_stage(&mut self, stage: StageId, delta: i32) -> bool {
        self.chain.move_stage(stage, delta)
    }
}

fn clamp01(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        fallback
    }
}
