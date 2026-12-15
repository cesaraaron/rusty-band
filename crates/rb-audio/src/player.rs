//! Lock-free multitrack playback voice: mixes up to [`MAX_TRACKS`] decoded stereo
//! tracks against one shared timeline cursor with a loop region.
//!
//! Tracks are decoded/installed off the audio thread. The voice never allocates
//! or frees in `next_frame`; displaced tracks are returned to the control thread.

use crate::calibration::finite_or;
use rb_dsp::core::mixer::{Smoother, stereo_balance};
use rb_types::{TrackId, TrackKind};

/// Maximum concurrent tracks the audio thread can hold (frozen by the plan).
pub const MAX_TRACKS: usize = 8;

/// A decoded, rate-matched track placed on the timeline.
#[derive(Debug)]
pub struct PlayerTrack {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
    /// Timeline frame where the track begins.
    pub start: usize,
}

impl PlayerTrack {
    #[inline]
    pub fn frames(&self) -> usize {
        self.l.len().min(self.r.len())
    }
}

/// One installed track on the audio side.
#[derive(Debug)]
pub struct TrackSlot {
    pub id: TrackId,
    pub kind: TrackKind,
    pub track: PlayerTrack,
    pub gain: f32,
    pub muted: bool,
    pub pan: f32,
    pub solo: bool,
    cur_gain: Smoother,
    cur_pan: Smoother,
    cur_mute: Smoother,
    mute_target: f32,
}

impl TrackSlot {
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: TrackId,
        kind: TrackKind,
        track: PlayerTrack,
        gain: f32,
        muted: bool,
        pan: f32,
        solo: bool,
        sr: f32,
    ) -> Self {
        let gain = finite_or(gain, 1.0).clamp(0.0, 2.0);
        let pan = finite_or(pan, 0.0).clamp(-1.0, 1.0);
        let mute = if muted { 0.0 } else { 1.0 };
        Self {
            id,
            kind,
            track,
            gain,
            muted,
            pan,
            solo,
            cur_gain: Smoother::new(sr, gain),
            cur_pan: Smoother::new(sr, pan),
            cur_mute: Smoother::new(sr, mute),
            mute_target: mute,
        }
    }

    #[inline]
    fn resolved_mute(&self, any_solo: bool) -> f32 {
        if self.muted || (any_solo && !self.solo) {
            0.0
        } else {
            1.0
        }
    }
}

/// Why an install was rejected by the audio slot table.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InstallError {
    Full,
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Full => write!(f, "timeline is full ({} track maximum)", MAX_TRACKS),
        }
    }
}

/// Snapshot of the shared transport, read once per audio callback.
#[derive(Clone, Copy, Default)]
pub struct Transport {
    pub playing: bool,
    pub seek: Option<usize>,
    pub loop_enabled: bool,
    pub loop_start: usize,
    pub loop_end: usize,
}

/// One timeline frame's contribution from the player, split by destination bus.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    /// Sum of unmuted guitar takes (dry DI, to be re-amped on the program bus).
    pub take: f32,
    /// Sum of unmuted backing imports, monitor bus only.
    pub backing_l: f32,
    pub backing_r: f32,
}

/// The audio-thread playback mixer.
pub struct PlayerVoice {
    slots: [Option<TrackSlot>; MAX_TRACKS],
    cursor: usize,
    sr: f32,
    any_solo: bool,
    peaks: [f32; MAX_TRACKS],
}

impl Default for PlayerVoice {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl PlayerVoice {
    pub fn new(sr: f32) -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            cursor: 0,
            sr: sr.max(1.0),
            any_solo: false,
            peaks: [0.0; MAX_TRACKS],
        }
    }

    /// Install a prepared track. Returns the displaced track for off-thread drop;
    /// on full table returns the rejected track back.
    #[allow(clippy::too_many_arguments)]
    pub fn install(
        &mut self,
        id: TrackId,
        kind: TrackKind,
        track: PlayerTrack,
        gain: f32,
        muted: bool,
        pan: f32,
        solo: bool,
    ) -> Result<Option<PlayerTrack>, (InstallError, PlayerTrack)> {
        let slot = TrackSlot::new(id, kind, track, gain, muted, pan, solo, self.sr);
        if let Some(existing) = self
            .slots
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|slot| slot.id == id))
        {
            let old = existing.replace(slot).map(|s| s.track);
            self.refresh_solo();
            return Ok(old);
        }
        if let Some(empty) = self.slots.iter_mut().find(|s| s.is_none()) {
            *empty = Some(slot);
            self.refresh_solo();
            return Ok(None);
        }
        Err((InstallError::Full, slot.track))
    }

    pub fn remove(&mut self, id: TrackId) -> Option<TrackSlot> {
        let idx = self
            .slots
            .iter()
            .position(|s| s.as_ref().is_some_and(|slot| slot.id == id))?;
        let slot = self.slots[idx].take();
        self.refresh_solo();
        slot
    }

    pub fn set_gain(&mut self, id: TrackId, gain: f32) -> bool {
        match self
            .slots
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|slot| slot.id == id))
        {
            Some(Some(slot)) => {
                slot.gain = finite_or(gain, 1.0).clamp(0.0, 2.0);
                true
            }
            _ => false,
        }
    }

    pub fn set_muted(&mut self, id: TrackId, muted: bool) -> bool {
        match self
            .slots
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|slot| slot.id == id))
        {
            Some(Some(slot)) => {
                slot.muted = muted;
                self.refresh_solo();
                true
            }
            _ => false,
        }
    }

    pub fn set_pan(&mut self, id: TrackId, pan: f32) -> bool {
        match self
            .slots
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|slot| slot.id == id))
        {
            Some(Some(slot)) => {
                slot.pan = finite_or(pan, 0.0).clamp(-1.0, 1.0);
                true
            }
            _ => false,
        }
    }

    pub fn set_solo(&mut self, id: TrackId, solo: bool) -> bool {
        match self
            .slots
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|slot| slot.id == id))
        {
            Some(Some(slot)) => {
                slot.solo = solo;
                self.refresh_solo();
                true
            }
            _ => false,
        }
    }

    pub fn any_solo(&self) -> bool {
        self.any_solo
    }

    fn refresh_solo(&mut self) {
        self.any_solo = self.slots.iter().flatten().any(|s| s.solo);
        let any = self.any_solo;
        for slot in self.slots.iter_mut().flatten() {
            slot.mute_target = slot.resolved_mute(any);
        }
    }

    pub fn set_start(&mut self, id: TrackId, start: usize) -> bool {
        match self
            .slots
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|slot| slot.id == id))
        {
            Some(Some(slot)) => {
                slot.track.start = start;
                true
            }
            _ => false,
        }
    }

    pub fn contains(&self, id: TrackId) -> bool {
        self.slots
            .iter()
            .any(|s| s.as_ref().is_some_and(|slot| slot.id == id))
    }

    pub fn track_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    #[inline]
    pub fn begin(&mut self, t: &Transport, guitar_solo: bool) {
        if let Some(pos) = t.seek {
            self.cursor = pos;
        }
        for slot in self.slots.iter_mut().flatten() {
            let any_solo = self.any_solo || (guitar_solo && slot.kind == TrackKind::Backing);
            slot.mute_target = slot.resolved_mute(any_solo);
        }
    }

    pub fn reset_peaks(&mut self) {
        self.peaks = [0.0; MAX_TRACKS];
    }

    pub fn slot_peak(&self, index: usize) -> Option<(TrackId, f32)> {
        self.slots
            .get(index)
            .and_then(|s| s.as_ref())
            .map(|s| (s.id, self.peaks[index]))
    }

    #[inline]
    pub fn next_frame(&mut self, t: &Transport) -> Frame {
        if !t.playing {
            for slot in self.slots.iter_mut().flatten() {
                let _ = slot.cur_gain.process(slot.gain);
                let _ = slot.cur_pan.process(slot.pan);
                let _ = slot.cur_mute.process(slot.mute_target);
            }
            return Frame::default();
        }
        let loop_len = t.loop_end.saturating_sub(t.loop_start);
        let fade = if t.loop_enabled && loop_len > 0 {
            (self.sr as usize / 200).min(loop_len / 4) // ~5 ms
        } else {
            0
        };
        if t.loop_enabled && loop_len > 0 && self.cursor >= t.loop_end {
            self.cursor = t.loop_start;
        }
        let blend = (fade > 0 && self.cursor + fade >= t.loop_end && self.cursor < t.loop_end)
            .then(|| {
                let k = self.cursor + fade - t.loop_end;
                let head = if t.loop_start >= fade {
                    t.loop_start - fade + k
                } else {
                    t.loop_start + k
                };
                (head, (k + 1) as f32 / fade as f32)
            });
        let mut out = Frame::default();
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            let Some(slot) = slot else {
                continue;
            };
            let gain = slot.cur_gain.process(slot.gain);
            let pan = slot.cur_pan.process(slot.pan);
            let mute = slot.cur_mute.process(slot.mute_target);
            let (mut l, mut r) = track_frame(&slot.track, self.cursor);
            if let Some((head_cursor, w)) = blend {
                let (hl, hr) = track_frame(&slot.track, head_cursor);
                l = l * (1.0 - w) + hl * w;
                r = r * (1.0 - w) + hr * w;
            }
            let peak = match slot.kind {
                TrackKind::Guitar => {
                    let x = 0.5 * (l + r) * gain * mute;
                    out.take += x;
                    x.abs()
                }
                TrackKind::Backing => {
                    let (gl, gr) = stereo_balance(pan);
                    let l = l * gain * mute * gl;
                    let r = r * gain * mute * gr;
                    out.backing_l += l;
                    out.backing_r += r;
                    l.abs().max(r.abs())
                }
            };
            if peak > self.peaks[idx] {
                self.peaks[idx] = peak;
            }
        }
        self.cursor = self.cursor.saturating_add(1);
        out
    }
}

#[inline]
fn track_frame(track: &PlayerTrack, cursor: usize) -> (f32, f32) {
    let Some(idx) = cursor.checked_sub(track.start) else {
        return (0.0, 0.0);
    };
    if idx >= track.frames() {
        return (0.0, 0.0);
    }
    (track.l[idx], track.r[idx])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat_track(n: usize, value: f32) -> PlayerTrack {
        PlayerTrack {
            l: vec![value; n],
            r: vec![value; n],
            start: 0,
        }
    }

    fn ramp_track(n: usize) -> PlayerTrack {
        PlayerTrack {
            l: (0..n).map(|i| i as f32).collect(),
            r: (0..n).map(|i| i as f32).collect(),
            start: 0,
        }
    }

    #[test]
    fn stopped_is_silent_and_does_not_advance() {
        let mut v = PlayerVoice::new(48_000.0);
        v.install(
            TrackId(1),
            TrackKind::Backing,
            ramp_track(100),
            1.0,
            false,
            0.0,
            false,
        )
        .unwrap();
        let t = Transport::default();
        for _ in 0..10 {
            let f = v.next_frame(&t);
            assert_eq!((f.take, f.backing_l, f.backing_r), (0.0, 0.0, 0.0));
        }
        assert_eq!(v.cursor(), 0);
    }

    #[test]
    fn seek_and_loop_work() {
        let mut v = PlayerVoice::new(48_000.0);
        v.install(
            TrackId(1),
            TrackKind::Backing,
            ramp_track(100),
            1.0,
            false,
            0.0,
            false,
        )
        .unwrap();
        let t = Transport {
            playing: true,
            seek: Some(10),
            ..Transport::default()
        };
        v.begin(&t, false);
        assert_eq!(v.next_frame(&t).backing_l, 10.0);
        let t = Transport {
            playing: true,
            loop_enabled: true,
            loop_start: 4,
            loop_end: 6,
            ..Transport::default()
        };
        v.begin(&Transport { seek: Some(4), ..t }, false);
        let got: Vec<f32> = (0..5).map(|_| v.next_frame(&t).backing_l).collect();
        assert_eq!(got, vec![4.0, 5.0, 4.0, 5.0, 4.0]);
    }

    #[test]
    fn mute_solo_gain_and_pan_behave() {
        let mut v = PlayerVoice::new(48_000.0);
        v.install(
            TrackId(1),
            TrackKind::Backing,
            flat_track(50_000, 1.0),
            1.0,
            false,
            0.0,
            false,
        )
        .unwrap();
        v.install(
            TrackId(2),
            TrackKind::Backing,
            flat_track(50_000, 1.0),
            1.0,
            false,
            0.0,
            false,
        )
        .unwrap();
        assert!(v.set_muted(TrackId(2), true));
        let t = Transport {
            playing: true,
            ..Transport::default()
        };
        v.begin(&t, false);
        for _ in 0..2400 {
            let _ = v.next_frame(&t);
        }
        let f = v.next_frame(&t);
        assert!((f.backing_l - 1.0).abs() < 1e-4);
        assert!(v.set_muted(TrackId(2), false));
        assert!(v.set_solo(TrackId(1), true));
        for _ in 0..2400 {
            let _ = v.next_frame(&t);
        }
        let f = v.next_frame(&t);
        assert!((f.backing_l - 1.0).abs() < 1e-4);
        assert!(v.set_solo(TrackId(1), false));
        assert!(v.set_gain(TrackId(1), 0.5));
        for _ in 0..2400 {
            let _ = v.next_frame(&t);
        }
        let f = v.next_frame(&t);
        assert!((f.backing_l - 1.5).abs() < 1e-3, "got {}", f.backing_l);
    }

    #[test]
    fn full_table_rejects_install_and_hands_track_back() {
        let mut v = PlayerVoice::new(48_000.0);
        for id in 0..MAX_TRACKS as u64 {
            assert!(
                v.install(
                    TrackId(id),
                    TrackKind::Backing,
                    flat_track(1, 0.0),
                    1.0,
                    false,
                    0.0,
                    false
                )
                .is_ok()
            );
        }
        let err = v.install(
            TrackId(99),
            TrackKind::Backing,
            flat_track(1, 0.0),
            1.0,
            false,
            0.0,
            false,
        );
        assert!(matches!(err, Err((InstallError::Full, _))));
    }

    #[test]
    fn guitar_take_feeds_take_bus_and_remove_returns_slot() {
        let mut v = PlayerVoice::new(48_000.0);
        v.install(
            TrackId(5),
            TrackKind::Guitar,
            flat_track(100, 0.5),
            1.0,
            false,
            0.0,
            false,
        )
        .unwrap();
        let t = Transport {
            playing: true,
            ..Transport::default()
        };
        let f = v.next_frame(&t);
        assert!((f.take - 0.5).abs() < 1e-5);
        assert_eq!(f.backing_l, 0.0);
        assert!(v.remove(TrackId(5)).is_some());
        assert!(!v.contains(TrackId(5)));
    }
}
