//! Dry DI raw-take capture: shared atomic state, an `rtrb` ring filled by the
//! audio callback, and an off-thread worker that writes a mono f32 WAV and
//! returns the finished [`PlayerTrack`].

use crate::player::PlayerTrack;
use rtrb::{Consumer, Producer, RingBuffer};
use std::path::PathBuf;
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CAPTURE_RING_SECONDS: usize = 2;

/// Shared capture flags cloned between the audio callback and the controller.
pub struct CaptureState {
    pub active: AtomicBool,
    pub auto_stop: AtomicBool,
    pub generation: AtomicU64,
    pub start_frame: AtomicU64,
    pub overflowed: AtomicBool,
    pub producer_idle: AtomicBool,
    pub sample_rate: AtomicU32,
}

impl Default for CaptureState {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptureState {
    pub fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            auto_stop: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            start_frame: AtomicU64::new(0),
            overflowed: AtomicBool::new(false),
            producer_idle: AtomicBool::new(true),
            sample_rate: AtomicU32::new(44_100),
        }
    }

    pub fn arm(&self, generation: u64) {
        self.generation.store(generation, Relaxed);
        self.start_frame.store(0, Relaxed);
        self.overflowed.store(false, Relaxed);
        self.auto_stop.store(false, Relaxed);
        self.producer_idle.store(false, Relaxed);
        self.active.store(true, Release);
    }

    pub fn disarm(&self) {
        self.active.store(false, Release);
    }
}

/// Create the dry-sample ring.
pub fn capture_ring(sample_rate: f32) -> (Producer<f32>, Consumer<f32>) {
    let cap = (sample_rate.max(1.0) as usize)
        .saturating_mul(CAPTURE_RING_SECONDS)
        .max(1024);
    RingBuffer::<f32>::new(cap)
}

/// Bucketed min/max waveform feed published while a take records.
pub struct LivePeaks {
    buckets: Vec<(f32, f32)>,
    samples_per_bucket: usize,
    cur_min: f32,
    cur_max: f32,
    cur_count: usize,
}

impl LivePeaks {
    pub fn new(sample_rate: u32) -> Self {
        let samples_per_bucket = (sample_rate as usize / 500).max(1);
        Self {
            buckets: Vec::new(),
            samples_per_bucket,
            cur_min: f32::INFINITY,
            cur_max: f32::NEG_INFINITY,
            cur_count: 0,
        }
    }

    pub fn push(&mut self, sample: f32) {
        self.cur_min = self.cur_min.min(sample);
        self.cur_max = self.cur_max.max(sample);
        self.cur_count += 1;
        if self.cur_count >= self.samples_per_bucket {
            self.buckets.push((self.cur_min, self.cur_max));
            self.cur_min = f32::INFINITY;
            self.cur_max = f32::NEG_INFINITY;
            self.cur_count = 0;
        }
    }

    pub fn peaks(&self) -> &[(f32, f32)] {
        &self.buckets
    }

    pub fn frames(&self) -> usize {
        self.buckets.len() * self.samples_per_bucket + self.cur_count
    }
}

/// A finished capture sent from the writer worker back to the controller.
pub struct CaptureResult {
    pub generation: u64,
    pub path: PathBuf,
    pub frames: usize,
    pub peaks: Vec<(f32, f32)>,
    pub track: Option<PlayerTrack>,
    pub error: Option<String>,
}

/// Commands the controller sends to the writer worker.
pub enum CaptureCommand {
    Begin {
        generation: u64,
        path: PathBuf,
        sample_rate: u32,
        result: Sender<CaptureResult>,
        live: Arc<Mutex<LivePeaks>>,
    },
    End,
    Abort,
}

/// Spawn the writer worker and return the command sender.
pub fn spawn_capture_worker(
    mut consumer: Consumer<f32>,
    capture: Arc<CaptureState>,
) -> Sender<CaptureCommand> {
    let (tx, rx) = mpsc::channel::<CaptureCommand>();
    std::thread::spawn(move || worker_loop(&mut consumer, &rx, &capture));
    tx
}

fn wait_for_producer(capture: &CaptureState) {
    for _ in 0..250 {
        if capture.producer_idle.load(Acquire) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn drain_after_stop(consumer: &mut Consumer<f32>, capture: &CaptureState) {
    wait_for_producer(capture);
    while consumer.pop().is_ok() {}
}

fn worker_loop(
    consumer: &mut Consumer<f32>,
    cmds: &Receiver<CaptureCommand>,
    capture: &CaptureState,
) {
    loop {
        let Ok(cmd) = cmds.recv() else {
            return;
        };
        match cmd {
            CaptureCommand::Begin {
                generation,
                path,
                sample_rate,
                result,
                live,
            } => run_capture(
                consumer,
                cmds,
                capture,
                generation,
                path,
                sample_rate,
                &result,
                &live,
            ),
            CaptureCommand::End | CaptureCommand::Abort => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_capture(
    consumer: &mut Consumer<f32>,
    cmds: &Receiver<CaptureCommand>,
    capture: &CaptureState,
    generation: u64,
    path: PathBuf,
    sample_rate: u32,
    result: &Sender<CaptureResult>,
    live: &Arc<Mutex<LivePeaks>>,
) {
    let mut reply = CaptureResult {
        generation,
        path: path.clone(),
        frames: 0,
        peaks: Vec::new(),
        track: None,
        error: None,
    };

    if let Some(parent) = path.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        reply.error = Some(format!("creating capture dir {}: {e}", parent.display()));
        let _ = result.send(reply);
        return;
    }

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let writer = match hound::WavWriter::create(&path, spec) {
        Ok(w) => w,
        Err(e) => {
            reply.error = Some(format!("creating capture file {}: {e}", path.display()));
            let _ = result.send(reply);
            return;
        }
    };
    let mut writer = Some(writer);
    let mut samples: Vec<f32> = Vec::new();
    let mut aborted = false;
    loop {
        {
            let mut live = live.lock().unwrap_or_else(|e| e.into_inner());
            while let Ok(s) = consumer.pop() {
                if let Some(w) = writer.as_mut()
                    && w.write_sample(s).is_err()
                {
                    reply.error = Some("writing capture samples failed".to_owned());
                    aborted = true;
                    break;
                }
                live.push(s);
                samples.push(s);
            }
        }
        if aborted {
            break;
        }
        match cmds.try_recv() {
            Ok(CaptureCommand::End) => {
                wait_for_producer(capture);
                let mut live = live.lock().unwrap_or_else(|e| e.into_inner());
                while let Ok(s) = consumer.pop() {
                    if let Some(w) = writer.as_mut()
                        && w.write_sample(s).is_err()
                    {
                        reply.error = Some("writing capture samples failed".to_owned());
                        break;
                    }
                    live.push(s);
                    samples.push(s);
                }
                break;
            }
            Ok(CaptureCommand::Abort) => {
                drain_after_stop(consumer, capture);
                aborted = true;
                break;
            }
            Ok(CaptureCommand::Begin { result: late, .. }) => drop(late),
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(1)),
            Err(TryRecvError::Disconnected) => {
                aborted = true;
                break;
            }
        }
    }

    if let Some(w) = writer.take()
        && let Err(e) = w.finalize()
        && reply.error.is_none()
    {
        reply.error = Some(format!("finalizing capture file: {e}"));
    }
    if aborted || reply.error.is_some() {
        let _ = std::fs::remove_file(&path);
        let _ = result.send(reply);
        return;
    }
    reply.frames = samples.len();
    if samples.is_empty() {
        let _ = std::fs::remove_file(&path);
        let _ = result.send(reply);
        return;
    }
    let l = samples.clone();
    let track = PlayerTrack {
        r: samples,
        start: 0,
        l,
    };
    reply.peaks = peaks(&track, peak_buckets(reply.frames, sample_rate as f32));
    reply.track = Some(track);
    let _ = result.send(reply);
}

/// Number of waveform buckets to display for `frames`.
pub fn peak_buckets(frames: usize, sample_rate: f32) -> usize {
    let per_bucket = (sample_rate / 500.0).max(1.0);
    ((frames as f32 / per_bucket).round() as usize).clamp(2_048, 262_144)
}

/// Peak envelope over `buckets` buckets: `(min, max)` of the mono sum per bucket.
pub fn peaks(track: &PlayerTrack, buckets: usize) -> Vec<(f32, f32)> {
    let n = track.frames();
    if n == 0 || buckets == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(buckets);
    for b in 0..buckets {
        let start = b * n / buckets;
        let end = (((b + 1) * n) / buckets).max(start + 1).min(n);
        let (mut lo, mut hi) = (0.0f32, 0.0f32);
        for i in start..end {
            let s = 0.5 * (track.l[i] + track.r[i]);
            lo = lo.min(s);
            hi = hi.max(s);
        }
        out.push((lo, hi));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rusty-band-capture-test-{name}.wav"))
    }

    #[test]
    fn writer_captures_and_finalizes_a_take() {
        let (mut producer, consumer) = capture_ring(48_000.0);
        let tx = spawn_capture_worker(consumer, Arc::new(CaptureState::new()));
        let (result_tx, result_rx) = mpsc::channel();
        let path = temp_path("ok");
        let _ = std::fs::remove_file(&path);
        tx.send(CaptureCommand::Begin {
            generation: 7,
            path: path.clone(),
            sample_rate: 48_000,
            result: result_tx,
            live: Arc::new(Mutex::new(LivePeaks::new(48_000))),
        })
        .ok();
        for i in 0..1000 {
            let _ = producer.push((i as f32 / 1000.0).sin());
        }
        tx.send(CaptureCommand::End).ok();
        let res = result_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("worker must reply");
        assert!(res.error.is_none(), "unexpected error: {:?}", res.error);
        assert_eq!(res.frames, 1000);
        assert!(res.track.is_some());
        assert!(path.exists());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn abort_removes_the_partial_file() {
        let (mut producer, consumer) = capture_ring(48_000.0);
        let tx = spawn_capture_worker(consumer, Arc::new(CaptureState::new()));
        let (result_tx, result_rx) = mpsc::channel();
        let path = temp_path("abort");
        let _ = std::fs::remove_file(&path);
        tx.send(CaptureCommand::Begin {
            generation: 8,
            path: path.clone(),
            sample_rate: 48_000,
            result: result_tx,
            live: Arc::new(Mutex::new(LivePeaks::new(48_000))),
        })
        .ok();
        for _ in 0..100 {
            let _ = producer.push(0.1);
        }
        tx.send(CaptureCommand::Abort).ok();
        let res = result_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("worker must reply");
        assert!(res.track.is_none());
        assert!(!path.exists());
    }

    #[test]
    fn capture_state_arm_disarm_ordering() {
        let s = CaptureState::new();
        s.arm(42);
        assert!(s.active.load(Relaxed));
        assert_eq!(s.generation.load(Relaxed), 42);
        s.disarm();
        assert!(!s.active.load(Relaxed));
    }
}
