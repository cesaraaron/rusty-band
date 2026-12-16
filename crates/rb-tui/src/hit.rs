//! Per-frame hit map: maps terminal cells to clickable/draggable UI targets.
//!
//! Views and overlays call [`HitMap::push`] while drawing; the mouse dispatcher
//! in [`crate::app::App`] queries [`HitMap::hit_test`] for the cell under the
//! cursor. Later registrations win, so modal overlays naturally cover the view
//! underneath.

use ratatui::layout::Rect;
use rb_types::{PedalId, StageId, TrackId, ViewId};

/// A clickable or draggable UI element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitTarget {
    // Top bar / global
    TransportPlay,
    TransportRec,
    TransportLoop,
    TransportMetro,
    SwitchView(ViewId),
    OpenAudioSetup,
    OpenPresets,
    OpenHelp,

    // Studio timeline
    TrackSelect(TrackId),
    TrackMute(TrackId),
    TrackSolo(TrackId),
    TrackArm(TrackId),
    TimelineSeek { lane: Rect },

    // Hardware pair
    OpenAmpPicker,
    OpenCabPicker,
    AmpKnob { index: usize },
    CabControl { field: usize },

    // Pedal board / chain
    PedalToggle(PedalId),
    PedalSelect(PedalId),
    PedalMove { stage: StageId, delta: i32 },
    PedalParam { pedal: PedalId, index: usize },
    OpenAddPedal,

    // Mixer
    MixerFader { track: TrackId, rail: Rect },
    MixerPan { track: TrackId, bar: Rect },
    MasterOutput { rail: Rect },
    MasterWidth { bar: Rect },

    // Overlays
    OverlayRow(usize),
    OverlayConfirm,
    OverlayBackdrop,
}

/// Stack of hit regions for a single rendered frame.
#[derive(Clone, Debug, Default)]
pub struct HitMap {
    entries: Vec<(Rect, HitTarget)>,
}

impl HitMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn push(&mut self, rect: Rect, target: HitTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.entries.push((rect, target));
        }
    }

    /// Number of registered regions (useful for diagnostics/tests).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Return the topmost target containing `(col, row)` (last registered wins).
    pub fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.entries
            .iter()
            .rev()
            .find(|(r, _)| {
                col >= r.x
                    && col < r.x.saturating_add(r.width)
                    && row >= r.y
                    && row < r.y.saturating_add(r.height)
            })
            .map(|(_, t)| t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_returns_topmost_registered_target_inclusive_left_top() {
        let mut hit = HitMap::new();
        let a = HitTarget::TransportPlay;
        let b = HitTarget::TransportRec;
        hit.push(Rect::new(0, 0, 10, 2), a);
        hit.push(Rect::new(5, 0, 5, 2), b);
        assert_eq!(hit.hit_test(0, 0), Some(&a));
        assert_eq!(hit.hit_test(4, 1), Some(&a));
        assert_eq!(hit.hit_test(5, 0), Some(&b));
        assert_eq!(hit.hit_test(9, 1), Some(&b));
        assert_eq!(hit.hit_test(10, 1), None);
        assert_eq!(hit.hit_test(5, 2), None);
    }

    #[test]
    fn zero_sized_rects_are_ignored_and_clear_empties_map() {
        let mut hit = HitMap::new();
        hit.push(Rect::new(1, 1, 0, 4), HitTarget::OverlayConfirm);
        hit.push(Rect::new(1, 1, 4, 0), HitTarget::OverlayBackdrop);
        assert!(hit.is_empty());
        hit.push(Rect::new(1, 1, 2, 2), HitTarget::OpenAmpPicker);
        assert_eq!(hit.len(), 1);
        hit.clear();
        assert!(hit.is_empty());
        assert_eq!(hit.hit_test(1, 1), None);
    }

    #[test]
    fn overlay_registered_after_view_covers_background() {
        let mut hit = HitMap::new();
        let view = HitTarget::SwitchView(ViewId::Mixer);
        hit.push(Rect::new(4, 4, 20, 5), view);
        hit.push(Rect::new(0, 0, 40, 20), HitTarget::OverlayBackdrop);
        hit.push(Rect::new(4, 4, 20, 5), HitTarget::OverlayRow(0));
        assert_eq!(hit.hit_test(10, 5), Some(&HitTarget::OverlayRow(0)));
        assert_eq!(hit.hit_test(1, 1), Some(&HitTarget::OverlayBackdrop));
        assert_eq!(hit.hit_test(39, 19), Some(&HitTarget::OverlayBackdrop));
    }

    #[test]
    fn drag_targets_preserve_rect_payload() {
        let mut hit = HitMap::new();
        let rail = Rect::new(12, 8, 3, 14);
        let tid = TrackId::new(7);
        hit.push(rail, HitTarget::MixerFader { track: tid, rail });
        assert_eq!(
            hit.hit_test(13, 10),
            Some(&HitTarget::MixerFader { track: tid, rail })
        );
        let stage = StageId::Pedal(PedalId::Delay);
        hit.push(
            Rect::new(0, 0, 4, 1),
            HitTarget::PedalMove { stage, delta: -1 },
        );
        assert_eq!(
            hit.hit_test(2, 0),
            Some(&HitTarget::PedalMove { stage, delta: -1 })
        );
    }
}
