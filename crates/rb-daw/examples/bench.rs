//! Real-time budget benchmark: 64-sample blocks at 48 kHz (1.333 ms budget)
//! through the full rig (5 active pedals + 8x oversampled amp + cab IR) and a
//! 4-track timeline mix. Run in release for meaningful numbers:
//! `cargo run --release -p rb-daw --example bench`

use rb_audio::player::{PlayerTrack, PlayerVoice, Transport};
use rb_dsp::chain::DspChain;
use rb_types::{AmpId, CabId, PedalId, RigConfig, StageId, TrackId, TrackKind};
use std::time::Instant;

fn main() {
    let sr = 48_000.0f32;
    let block = 64usize;
    let blocks = 2000usize;
    let mut rig = RigConfig {
        amp: AmpId::Plexi,
        amp_knobs: AmpId::Plexi.default_knobs(),
        cab: CabId::Marshall,
        ..RigConfig::default()
    };
    for id in [
        PedalId::Fuzz,
        PedalId::TubeScreamer,
        PedalId::Chorus,
        PedalId::Delay,
        PedalId::Reverb,
    ] {
        if let Some(slot) = rig.chain.slot_mut(StageId::Pedal(id)) {
            slot.bypassed = false;
        }
    }
    rig.sanitize();
    let mut chain = DspChain::new(sr, &rig);
    let mut player = PlayerVoice::new(sr);
    for i in 0..4u64 {
        let frames = 48_000usize;
        let data: Vec<f32> = (0..frames)
            .map(|n| (n as f32 * 0.05 + i as f32).sin() * 0.2)
            .collect();
        let track = PlayerTrack {
            l: data.clone(),
            r: data,
            start: 0,
        };
        let kind = if i == 0 {
            TrackKind::Guitar
        } else {
            TrackKind::Backing
        };
        let _ = player.install(TrackId(i + 1), kind, track, 0.8, false, 0.0, false);
    }
    let transport = Transport {
        playing: true,
        loop_enabled: true,
        loop_start: 0,
        loop_end: 48_000,
        ..Transport::default()
    };
    let mut phase = 0.0f32;
    // Warm up caches / code paths.
    for _ in 0..64 {
        for _ in 0..block {
            let _ = chain.process((phase).sin() * 0.2, &rig);
            let _ = player.next_frame(&transport);
            phase += 0.07;
        }
    }
    let start = Instant::now();
    let mut acc = 0.0f32;
    for _ in 0..blocks {
        for _ in 0..block {
            let x = phase.sin() * 0.2;
            phase += 0.07;
            let (l, r) = chain.process(x, &rig);
            let f = player.next_frame(&transport);
            acc += l + r + f.take + f.backing_l + f.backing_r;
        }
    }
    let elapsed = start.elapsed();
    let ms_per_block = elapsed.as_secs_f64() * 1000.0 / blocks as f64;
    let budget_ms = block as f64 / sr as f64 * 1000.0;
    let cpu_pct = ms_per_block / budget_ms * 100.0;
    println!(
        "64-frame block @ 48 kHz: {:.3} ms/block (budget {:.3} ms) = {:.1}% of one CPU core",
        ms_per_block, budget_ms, cpu_pct
    );
    println!("sink={acc:.4} (prevents dead-code elimination)");
    if cpu_pct > 20.0 {
        println!("WARN: above the 20% target (run with --release)");
    } else {
        println!("PASS: under the 20% real-time CPU target");
    }
}
