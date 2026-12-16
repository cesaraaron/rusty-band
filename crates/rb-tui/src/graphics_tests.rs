//! Unit tests for the terminal graphics engine.

use super::*;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

#[test]
fn modes_parse_and_ascii_maps_to_none() {
    assert_eq!(GraphicsMode::parse("auto"), Some(GraphicsMode::Auto));
    assert_eq!(
        GraphicsMode::parse("kitty-direct"),
        Some(GraphicsMode::KittyDirect)
    );
    assert_eq!(
        GraphicsMode::parse("HALFBLOCKS"),
        Some(GraphicsMode::Halfblocks)
    );
    assert_eq!(GraphicsMode::parse("ascii"), Some(GraphicsMode::Ascii));
    assert_eq!(GraphicsMode::parse("bogus"), None);
    assert!(HardwareGraphics::from_mode(GraphicsMode::Ascii).is_none());
    let auto = HardwareGraphics::from_mode(GraphicsMode::Auto).unwrap();
    assert_eq!(auto.protocol_name(), "HALFBLOCKS");
    assert!(auto.draws_under_overlays());
}

#[test]
fn halfblocks_renders_truecolor_upper_half_blocks_without_placeholder_glyphs() {
    let mut g = HardwareGraphics::from_mode(GraphicsMode::Halfblocks).unwrap();
    let backend = TestBackend::new(40, 14);
    let mut term = Terminal::new(backend).unwrap();
    let theme = Theme::rust();
    let knobs = AmpId::Plexi.default_knobs();
    term.draw(|f| {
        g.draw_amp(
            f,
            Rect::new(1, 1, 14, 6),
            AmpId::Plexi,
            &knobs,
            0,
            true,
            true,
            &theme,
        );
    })
    .unwrap();
    let buf = term.backend().buffer();
    let mut blocks = 0usize;
    for y in 1..7 {
        for x in 1..15 {
            let cell = &buf[(x, y)];
            assert_ne!(cell.symbol(), "\u{10EEEE}");
            if cell.symbol() == "▀" {
                blocks += 1;
                assert!(matches!(cell.fg, Color::Rgb(..)));
                assert!(matches!(cell.bg, Color::Rgb(..)));
            }
        }
    }
    assert_eq!(blocks, 14 * 6);
    assert_eq!(g.renderer.cache_len(), 1);
    // Re-rendering the same state reuses the cached raster.
    term.draw(|f| {
        g.draw_amp(
            f,
            Rect::new(1, 1, 14, 6),
            AmpId::Plexi,
            &knobs,
            0,
            true,
            true,
            &theme,
        );
    })
    .unwrap();
    assert_eq!(g.renderer.cache_len(), 1);
}

#[test]
fn kitty_direct_emits_direct_png_without_unicode_placeholders_and_clears_stale_placements() {
    let mut g = HardwareGraphics::from_mode(GraphicsMode::KittyDirect).unwrap();
    assert!(!g.draws_under_overlays());
    let backend = TestBackend::new(40, 14);
    let mut term = Terminal::new(backend).unwrap();
    let theme = Theme::rust();
    let knobs = AmpId::Jcm800.default_knobs();
    term.draw(|f| {
        g.begin_frame();
        g.draw_amp(
            f,
            Rect::new(2, 2, 12, 4),
            AmpId::Jcm800,
            &knobs,
            1,
            true,
            true,
            &theme,
        );
    })
    .unwrap();
    let mut out = Vec::new();
    g.flush_post_draw(&mut out).unwrap();
    let text = String::from_utf8_lossy(&out);
    assert!(text.contains("\x1b_Ga=T,f=100,t=d,i="));
    assert!(text.contains("c=12,r=4,q=2;"));
    assert!(text.contains("\x1b[3;3H"));
    assert!(!text.contains('\u{10EEEE}'));
    // Identical frame does not re-emit anything.
    let mut again = Vec::new();
    term.draw(|f| {
        g.begin_frame();
        g.draw_amp(
            f,
            Rect::new(2, 2, 12, 4),
            AmpId::Jcm800,
            &knobs,
            1,
            true,
            true,
            &theme,
        );
    })
    .unwrap();
    g.flush_post_draw(&mut again).unwrap();
    assert!(again.is_empty());
    // Modal/none frame clears all placements.
    g.begin_frame();
    let mut clear = Vec::new();
    g.flush_post_draw(&mut clear).unwrap();
    assert_eq!(String::from_utf8_lossy(&clear), "\x1b_Ga=d,d=a,q=2\x1b\\");
}

#[test]
fn base64_matches_rfc4648_vectors() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
}
