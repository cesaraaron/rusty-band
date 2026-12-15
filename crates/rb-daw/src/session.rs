//! Session model: tracks, project ticks, M/S/R, solo logic, generation guards
//! and waveform peak cache. Pure control-thread state (no audio thread access).

use rb_types::{
    Generation, PPQ, TrackId, TrackKind, TrackSnapshot, WaveformPeak, frames_to_ticks,
    ticks_to_frames,
};

/// Decoded stereo audio held in memory at the session sample rate.
#[derive(Clone, Debug, Default)]
pub struct TrackData {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

impl TrackData {
    pub fn from_stereo(l: Vec<f32>, r: Vec<f32>) -> Self {
        let n = l.len().min(r.len());
        let mut l = l;
        let mut r = r;
        l.truncate(n);
        r.truncate(n);
        Self { l, r }
    }

    pub fn from_mono(samples: Vec<f32>) -> Self {
        Self {
            l: samples.clone(),
            r: samples,
        }
    }

    pub fn frames(&self) -> usize {
        self.l.len().min(self.r.len())
    }

    #[inline]
    pub fn mono(&self, frame: usize) -> f32 {
        if frame < self.frames() {
            0.5 * (self.l[frame] + self.r[frame])
        } else {
            0.0
        }
    }

    #[inline]
    pub fn stereo(&self, frame: usize) -> (f32, f32) {
        if frame < self.frames() {
            (self.l[frame], self.r[frame])
        } else {
            (0.0, 0.0)
        }
    }
}

/// Compute a downsampled min/max envelope for timeline display.
pub fn compute_peaks(data: &TrackData, buckets: usize) -> Vec<WaveformPeak> {
    let n = data.frames();
    if n == 0 || buckets == 0 {
        return Vec::new();
    }
    let buckets = buckets.min(n);
    let mut out = Vec::with_capacity(buckets);
    for b in 0..buckets {
        let start = b * n / buckets;
        let end = (((b + 1) * n) / buckets).max(start + 1).min(n);
        let mut lo = 0.0f32;
        let mut hi = 0.0f32;
        for i in start..end {
            let s = data.mono(i);
            lo = lo.min(s);
            hi = hi.max(s);
        }
        out.push(WaveformPeak { min: lo, max: hi });
    }
    out
}

/// One session track.
#[derive(Clone, Debug)]
pub struct Track {
    pub id: TrackId,
    pub name: String,
    pub kind: TrackKind,
    pub muted: bool,
    pub solo: bool,
    pub record_armed: bool,
    pub gain: f32,
    pub pan: f32,
    pub start_tick: u64,
    pub generation: Generation,
    pub data: Option<TrackData>,
    pub peaks: Vec<WaveformPeak>,
}

impl Track {
    pub fn frames(&self) -> u64 {
        self.data.as_ref().map_or(0, |d| d.frames() as u64)
    }

    pub fn replace_audio(&mut self, data: Option<TrackData>, generation: Generation) {
        self.peaks = match &data {
            Some(d) => compute_peaks(d, 1024),
            None => Vec::new(),
        };
        self.data = data;
        self.generation = generation;
    }
}

/// Control-thread session / multitrack project state.
#[derive(Clone, Debug)]
pub struct Session {
    pub sample_rate: u32,
    pub bpm: u32,
    pub loop_enabled: bool,
    pub loop_start_tick: u64,
    pub loop_end_tick: u64,
    tracks: Vec<Track>,
    selected: Option<TrackId>,
    next_id: u64,
    next_generation: Generation,
}

impl Session {
    /// Create a fresh session with one empty, record-armed guitar track.
    pub fn new(sample_rate: u32) -> Self {
        let mut s = Self {
            sample_rate: sample_rate.max(1),
            bpm: 120,
            loop_enabled: false,
            loop_start_tick: 0,
            loop_end_tick: 4 * PPQ as u64,
            tracks: Vec::new(),
            selected: None,
            next_id: 1,
            next_generation: Generation::new(1),
        };
        let id = s.add_track(TrackKind::Guitar, "Guitar DI");
        s.set_record_armed(id, true);
        s
    }

    /// Rebuild a session from persisted project metadata.
    pub fn restore(
        sample_rate: u32,
        bpm: u32,
        loop_enabled: bool,
        loop_start_tick: u64,
        loop_end_tick: u64,
        tracks: Vec<Track>,
        selected: Option<TrackId>,
    ) -> Self {
        let max_id = tracks.iter().map(|t| t.id.0).max().unwrap_or(0);
        let max_gen = tracks.iter().map(|t| t.generation.0).max().unwrap_or(0);
        let selected = selected.filter(|id| tracks.iter().any(|t| t.id == *id));
        let selected = selected.or_else(|| tracks.first().map(|t| t.id));
        let mut s = Self {
            sample_rate: sample_rate.max(1),
            bpm: bpm.clamp(40, 240),
            loop_enabled,
            loop_start_tick,
            loop_end_tick,
            tracks,
            selected,
            next_id: max_id + 1,
            next_generation: Generation::new(max_gen + 1),
        };
        for t in &mut s.tracks {
            if let Some(d) = &t.data {
                t.peaks = compute_peaks(d, 1024);
            }
        }
        s
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn tracks_mut(&mut self) -> &mut [Track] {
        &mut self.tracks
    }

    pub fn selected(&self) -> Option<TrackId> {
        self.selected
    }

    pub fn select(&mut self, id: TrackId) -> bool {
        if self.track(id).is_some() {
            self.selected = Some(id);
            true
        } else {
            false
        }
    }

    pub fn track(&self, id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    pub fn track_mut(&mut self, id: TrackId) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }

    pub fn selected_track(&self) -> Option<&Track> {
        self.selected.and_then(|id| self.track(id))
    }

    /// Add a new empty track and select it.
    pub fn add_track(&mut self, kind: TrackKind, name: &str) -> TrackId {
        let id = TrackId::new(self.next_id);
        self.next_id += 1;
        let generation = self.next_generation.bump();
        self.tracks.push(Track {
            id,
            name: name.to_owned(),
            kind,
            muted: false,
            solo: false,
            record_armed: false,
            gain: 1.0,
            pan: 0.0,
            start_tick: 0,
            generation,
            data: None,
            peaks: Vec::new(),
        });
        self.selected = Some(id);
        id
    }

    /// Delete a track; returns it (with its buffers) for off-thread disposal.
    pub fn delete_track(&mut self, id: TrackId) -> Option<Track> {
        let idx = self.tracks.iter().position(|t| t.id == id)?;
        let track = self.tracks.remove(idx);
        if self.selected == Some(id) {
            self.selected = self.tracks.first().map(|t| t.id);
        }
        Some(track)
    }

    /// Assign/replace the audio buffer for a track; bumps its generation.
    pub fn set_track_data(&mut self, id: TrackId, data: Option<TrackData>) -> bool {
        if self.track(id).is_none() {
            return false;
        }
        let generation = self.next_generation.bump();
        if let Some(track) = self.track_mut(id) {
            track.replace_audio(data, generation);
            true
        } else {
            false
        }
    }

    /// Add a decoded backing track starting at tick 0.
    pub fn add_backing(&mut self, name: &str, data: TrackData) -> TrackId {
        let id = self.add_track(TrackKind::Backing, name);
        self.set_track_data(id, Some(data));
        id
    }

    pub fn set_muted(&mut self, id: TrackId, muted: bool) -> bool {
        match self.track_mut(id) {
            Some(t) => {
                t.muted = muted;
                true
            }
            None => false,
        }
    }

    pub fn set_solo(&mut self, id: TrackId, solo: bool) -> bool {
        match self.track_mut(id) {
            Some(t) => {
                t.solo = solo;
                true
            }
            None => false,
        }
    }

    pub fn set_record_armed(&mut self, id: TrackId, armed: bool) -> bool {
        match self.track_mut(id) {
            Some(t) => {
                t.record_armed = armed;
                true
            }
            None => false,
        }
    }

    pub fn set_gain(&mut self, id: TrackId, gain: f32) -> bool {
        let v = if gain.is_finite() {
            gain.clamp(0.0, 2.0)
        } else {
            1.0
        };
        match self.track_mut(id) {
            Some(t) => {
                t.gain = v;
                true
            }
            None => false,
        }
    }

    pub fn set_pan(&mut self, id: TrackId, pan: f32) -> bool {
        let v = if pan.is_finite() {
            pan.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        match self.track_mut(id) {
            Some(t) => {
                t.pan = v;
                true
            }
            None => false,
        }
    }

    pub fn set_start_tick(&mut self, id: TrackId, tick: u64) -> bool {
        match self.track_mut(id) {
            Some(t) => {
                t.start_tick = tick;
                true
            }
            None => false,
        }
    }

    pub fn any_solo(&self) -> bool {
        self.tracks.iter().any(|t| t.solo)
    }

    /// Solo/mute resolved audibility.
    pub fn is_audible(&self, track: &Track) -> bool {
        !track.muted && (!self.any_solo() || track.solo)
    }

    /// Effective linear gain for mixing (0 when muted by mute/solo).
    pub fn effective_gain(&self, track: &Track) -> f32 {
        if self.is_audible(track) {
            track.gain
        } else {
            0.0
        }
    }

    pub fn set_bpm(&mut self, bpm: u32) {
        self.bpm = bpm.clamp(40, 240);
    }

    pub fn set_loop(&mut self, start_tick: u64, end_tick: u64, enabled: bool) {
        let (s, e) = if end_tick > start_tick {
            (start_tick, end_tick)
        } else {
            (start_tick, start_tick + PPQ as u64)
        };
        self.loop_start_tick = s;
        self.loop_end_tick = e;
        self.loop_enabled = enabled;
    }

    pub fn toggle_loop(&mut self) -> bool {
        self.loop_enabled = !self.loop_enabled;
        self.loop_enabled
    }

    /// Length of a track in project ticks at the current BPM.
    pub fn length_ticks(&self, track: &Track) -> u64 {
        frames_to_ticks(track.frames(), self.bpm, self.sample_rate)
    }

    /// Total timeline length in ticks (latest track end).
    pub fn timeline_ticks(&self) -> u64 {
        self.tracks
            .iter()
            .map(|t| t.start_tick + self.length_ticks(t))
            .max()
            .unwrap_or(0)
    }

    /// Start frame of a track at the session sample rate.
    pub fn start_frame(&self, track: &Track) -> u64 {
        ticks_to_frames(track.start_tick, self.bpm, self.sample_rate)
    }

    /// Build immutable UI snapshots of all tracks.
    pub fn snapshots(&self) -> Vec<TrackSnapshot> {
        self.tracks
            .iter()
            .map(|t| TrackSnapshot {
                id: t.id,
                name: t.name.clone(),
                kind: t.kind,
                muted: t.muted,
                solo: t.solo,
                record_armed: t.record_armed,
                gain: t.gain,
                pan: t.pan,
                start_tick: t.start_tick,
                length_ticks: self.length_ticks(t),
                frames: t.frames(),
                generation: t.generation,
                peaks: t.peaks.clone(),
                playing: false,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize) -> TrackData {
        TrackData::from_mono((0..n).map(|i| (i as f32 * 0.05).sin()).collect())
    }

    #[test]
    fn new_session_has_armed_guitar_track() {
        let s = Session::new(48_000);
        assert_eq!(s.tracks().len(), 1);
        let t = &s.tracks()[0];
        assert_eq!(t.kind, TrackKind::Guitar);
        assert!(t.record_armed);
        assert_eq!(s.selected(), Some(t.id));
    }

    #[test]
    fn mute_solo_and_effective_gain() {
        let mut s = Session::new(48_000);
        let a = s.tracks()[0].id;
        let b = s.add_backing("Backing", tone(1000));
        assert_eq!(s.effective_gain(s.track(a).unwrap()), 1.0);
        assert!(s.set_solo(a, true));
        assert_eq!(s.effective_gain(s.track(b).unwrap()), 0.0);
        assert!(s.set_solo(a, false));
        assert_eq!(s.effective_gain(s.track(b).unwrap()), 1.0);
        assert!(s.set_muted(b, true));
        assert_eq!(s.effective_gain(s.track(b).unwrap()), 0.0);
        assert!(s.set_gain(a, 9.0));
        assert_eq!(s.track(a).unwrap().gain, 2.0);
    }

    #[test]
    fn ticks_frames_and_generation_on_replace() {
        let mut s = Session::new(48_000);
        let id = s.tracks()[0].id;
        let before = s.track(id).unwrap().generation;
        assert!(s.set_track_data(id, Some(tone(48_000))));
        let after = s.track(id).unwrap().generation;
        assert_ne!(before, after);
        assert_eq!(s.track(id).unwrap().frames(), 48_000);
        // one second at 120 BPM = 2 beats = 2 * PPQ ticks
        assert_eq!(s.length_ticks(s.track(id).unwrap()), 2 * PPQ as u64);
        s.set_start_tick(id, PPQ as u64);
        assert_eq!(s.start_frame(s.track(id).unwrap()), 24_000);
    }

    #[test]
    fn peaks_are_downsampled_and_bounded() {
        let mut s = Session::new(48_000);
        let id = s.tracks()[0].id;
        s.set_track_data(id, Some(tone(5000)));
        let peaks = &s.track(id).unwrap().peaks;
        assert_eq!(peaks.len(), 1024);
        for p in peaks {
            assert!(p.min.is_finite() && p.max.is_finite());
            assert!(p.min <= p.max);
            assert!(p.min >= -1.0 && p.max <= 1.0);
        }
    }

    #[test]
    fn delete_track_reassigns_selection() {
        let mut s = Session::new(48_000);
        let a = s.tracks()[0].id;
        let b = s.add_backing("B", tone(10));
        assert_eq!(s.selected(), Some(b));
        let removed = s.delete_track(b).unwrap();
        assert_eq!(removed.id, b);
        assert_eq!(s.selected(), Some(a));
        assert!(s.track(b).is_none());
    }
}
