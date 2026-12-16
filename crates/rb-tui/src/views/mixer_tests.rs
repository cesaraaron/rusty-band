//! Mixer view unit tests.

use super::*;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn demo_snap() -> EngineSnapshot {
    EngineSnapshot {
        tracks: vec![TrackSnapshot {
            id: rb_types::TrackId::new(1),
            name: "Guitar DI".into(),
            kind: rb_types::TrackKind::Guitar,
            muted: false,
            solo: false,
            record_armed: true,
            gain: 1.0,
            pan: 0.0,
            start_tick: 0,
            length_ticks: 0,
            frames: 48_000,
            generation: rb_types::Generation::new(1),
            peaks: vec![],
            playing: false,
        }],
        selected_track: Some(rb_types::TrackId::new(1)),
        ..EngineSnapshot::default()
    }
}

#[test]
fn mixer_renders_headless_without_panic_and_registers_hits() {
    let snap = demo_snap();
    let backend = TestBackend::new(100, 30);
    let mut term = Terminal::new(backend).unwrap();
    let theme = Theme::rust();
    let mut hit = HitMap::new();
    term.draw(|f| {
        render(
            f,
            Rect::new(0, 0, 100, 30),
            &snap,
            &theme,
            MixerField::Fader,
            &mut hit,
        )
    })
    .unwrap();
    let buf = term.backend().buffer();
    let mut text = String::new();
    for y in 0..30 {
        for x in 0..100 {
            text.push_str(buf[(x, y)].symbol());
        }
        text.push('\n');
    }
    assert!(text.contains("MASTER"));
    assert!(text.contains("Guitar DI"));
    assert!(hit.len() > 6);
}

#[test]
fn strips_are_narrow_and_centered_not_stretched() {
    let snap = demo_snap();
    let backend = TestBackend::new(160, 30);
    let mut term = Terminal::new(backend).unwrap();
    let theme = Theme::rust();
    let mut hit = HitMap::new();
    term.draw(|f| {
        render(
            f,
            Rect::new(0, 0, 160, 30),
            &snap,
            &theme,
            MixerField::Fader,
            &mut hit,
        )
    })
    .unwrap();
    let buf = term.backend().buffer();
    // Left margin is empty (centered block), not a stretched empty box.
    let left_symbol = buf[(0, 10)].symbol();
    assert!(left_symbol.trim().is_empty() || left_symbol == " ");
    let mut borders = 0usize;
    for x in 0..160 {
        if buf[(x, 0)].symbol() == "┌" {
            borders += 1;
        }
    }
    assert_eq!(borders, 2, "one track strip + one master strip");
}

#[test]
fn field_cycle_is_closed() {
    let mut f = MixerField::Fader;
    for _ in 0..6 {
        f = f.next();
    }
    assert_eq!(f, MixerField::Fader);
    assert_eq!(f.prev(), MixerField::Master);
}
