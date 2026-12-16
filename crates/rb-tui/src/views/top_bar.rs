//! Single global transport bar rendered at the top of every view.
//!
//! Responsive from 80 columns upward: the right-aligned view tabs
//! `[1 Studio] [2 Rig Focus] [3 Mixer]` and the `[S] Audio` button are always
//! visible (never clipped); the preset chip truncates adaptively and secondary
//! readouts (BPM/metronome/dB values) appear only when space permits.

use crate::hit::{HitMap, HitTarget};
use crate::theme::{Theme, amp_to_meter, meter_bar};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use rb_types::{EngineSnapshot, ViewId};

/// Format project ticks as `mm:ss.mmm` using BPM and PPQ.
pub fn format_timecode(ticks: u64, bpm: u32) -> String {
    let bpm = bpm.max(1) as f64;
    let secs = ticks as f64 * 60.0 / (rb_types::PPQ as f64 * bpm);
    let total_ms = (secs * 1000.0).round().max(0.0) as u64;
    let mins = total_ms / 60_000;
    let s = (total_ms / 1000) % 60;
    let ms = total_ms % 1000;
    format!("{mins:02}:{s:02}.{ms:03}")
}

fn tw(s: &str) -> u16 {
    Span::raw(s).width() as u16
}

fn put(frame: &mut Frame, x: u16, y: u16, text: &str, style: Style) -> u16 {
    let w = tw(text);
    frame.buffer_mut().set_string(x, y, text, style);
    w
}

fn put_clipped(frame: &mut Frame, x: u16, y: u16, max_w: u16, text: &str, style: Style) -> u16 {
    let max = max_w as usize;
    if max == 0 {
        return 0;
    }
    let s = truncate(text, max);
    let w = tw(&s);
    frame.buffer_mut().set_string(x, y, &s, style);
    w
}

/// Render the top bar (2 lines high) and register every button in `hit`.
pub fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    view: ViewId,
    hit: &mut HitMap,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let bg = Style::default().bg(theme.surface).fg(theme.text);
    frame.buffer_mut().set_style(area, bg);
    let row1 = area.y;
    let row2 = area.y + 1.min(area.height.saturating_sub(1));

    let tabs = [
        (ViewId::Studio, "[1 Studio]"),
        (ViewId::RigFocus, "[2 Rig Focus]"),
        (ViewId::Mixer, "[3 Mixer]"),
    ];
    let tabs_w: u16 = tabs.iter().map(|(_, l)| tw(l)).sum::<u16>() + tabs.len() as u16 - 1;
    let tabs_x = area
        .right()
        .saturating_sub(tabs_w)
        .max(area.x.saturating_add(18));

    // ── Row 1: brand · preset · transport · timecode · (BPM/METRO) · tabs ──
    let content_end = tabs_x.saturating_sub(1);
    let brand = " rusty-band ";
    let brand_w = tw(brand);
    let brand_style = Style::default()
        .fg(theme.bg)
        .bg(theme.accent)
        .add_modifier(Modifier::BOLD);
    put(frame, area.x, row1, brand, brand_style);
    let preset_x = area.x.saturating_add(brand_w).saturating_add(1);
    let avail = content_end.saturating_sub(preset_x);

    let full = avail >= 34 + 26;
    let (play_label, play_on) = if snap.playing {
        (if full { "[▶ PLAY]" } else { "[▶]" }, true)
    } else {
        (if full { "[⏸ PAUSE]" } else { "[⏸]" }, false)
    };
    let rec_label = if full { "[● REC]" } else { "[●]" };
    let loop_label = if full { "[↻ LOOP]" } else { "[↻]" };
    let transport_w = tw(play_label) + 1 + tw(rec_label) + 1 + tw(loop_label);

    let timecode = format_timecode(snap.playhead_tick, snap.bpm);
    let tc_w = tw(&timecode);
    let min_preset = 6u16;
    let fixed = transport_w + 1 + tc_w;
    let bpm_txt = format!("♩ {} BPM", snap.bpm);
    let metro_txt = if snap.metronome {
        "▶ METRO"
    } else {
        "▷ METRO"
    };
    let extra_w = 1 + tw(&bpm_txt) + 1 + tw(metro_txt);
    let show_extra = avail >= fixed + extra_w + min_preset;
    let used_extra = if show_extra { extra_w } else { 0 };
    let timecode_x = content_end.saturating_sub(tc_w + used_extra);
    let transport_x = timecode_x.saturating_sub(1 + transport_w);
    let transport_x = transport_x.max(preset_x);

    // Preset chip adapts to the gap left between the brand and transport.
    let preset_style = Style::default()
        .fg(theme.amber)
        .add_modifier(Modifier::BOLD);
    if transport_x > preset_x + 1 {
        let w = transport_x.saturating_sub(1).saturating_sub(preset_x);
        if w >= 2 {
            put_clipped(
                frame,
                preset_x,
                row1,
                w,
                &format!("✦ {}", snap.preset_name),
                preset_style,
            );
        }
    }

    let mut tx = transport_x;
    let play_style = if play_on {
        Style::default()
            .fg(theme.green)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.dim)
    };
    let pw = put(frame, tx, row1, play_label, play_style);
    hit.push(Rect::new(tx, row1, pw, 1), HitTarget::TransportPlay);
    tx = tx.saturating_add(pw + 1);
    let rec_style = if snap.recording {
        theme.rec()
    } else {
        Style::default().fg(theme.muted)
    };
    let rw = put(frame, tx, row1, rec_label, rec_style);
    hit.push(Rect::new(tx, row1, rw, 1), HitTarget::TransportRec);
    tx = tx.saturating_add(rw + 1);
    let loop_style = if snap.loop_enabled {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.muted)
    };
    let lw = put(frame, tx, row1, loop_label, loop_style);
    hit.push(Rect::new(tx, row1, lw, 1), HitTarget::TransportLoop);

    put(
        frame,
        timecode_x,
        row1,
        &timecode,
        Style::default()
            .fg(theme.amber)
            .add_modifier(Modifier::BOLD),
    );
    if show_extra {
        let ex = timecode_x.saturating_add(tc_w).saturating_add(1);
        let bw = put(frame, ex, row1, &bpm_txt, Style::default().fg(theme.dim));
        let mx = ex.saturating_add(bw).saturating_add(1);
        let mstyle = if snap.metronome {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.muted)
        };
        let mw = put(frame, mx, row1, metro_txt, mstyle);
        hit.push(Rect::new(mx, row1, mw, 1), HitTarget::TransportMetro);
    }

    // Tabs are anchored on the right and always rendered in full.
    let mut tab_x = tabs_x;
    for (id, label) in tabs {
        let style = if id == view {
            Style::default()
                .fg(theme.bg)
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.dim)
        };
        let w = put(frame, tab_x, row1, label, style);
        hit.push(Rect::new(tab_x, row1, w, 1), HitTarget::SwitchView(id));
        tab_x = tab_x.saturating_add(w + 1);
    }

    // ── Row 2: IN/OUT/LIM meters + right-aligned action buttons ──
    if area.height >= 2 {
        let buttons: [(&str, HitTarget); 4] = [
            ("[S] Audio", HitTarget::OpenAudioSetup),
            ("[P] Presets", HitTarget::OpenPresets),
            ("[M] Amp", HitTarget::OpenAmpPicker),
            ("[N] Cab", HitTarget::OpenCabPicker),
        ];
        let buttons_w: u16 =
            buttons.iter().map(|(l, _)| tw(l)).sum::<u16>() + buttons.len() as u16 - 1;
        let buttons_x = area.right().saturating_sub(buttons_w).max(area.x);
        let meter_right = buttons_x.saturating_sub(1);

        let lv = &snap.levels;
        let mut x = area.x.saturating_add(1);
        let show_db = meter_right.saturating_sub(x) >= 58;
        let bar_w = if show_db { 8 } else { 4 };
        let label_style = Style::default().fg(theme.dim);
        let in_m = amp_to_meter(lv.input);
        let out_m = amp_to_meter(lv.output);
        x = x.saturating_add(put_clipped(
            frame,
            x,
            row2,
            meter_right.saturating_sub(x),
            "IN ",
            label_style,
        ));
        let bar = meter_bar(in_m, bar_w as usize);
        x = x.saturating_add(put_clipped(
            frame,
            x,
            row2,
            meter_right.saturating_sub(x),
            &bar,
            theme.meters(in_m),
        ));
        if show_db {
            let s = format!(" {:>5.1}dB ", db(lv.input));
            x = x.saturating_add(put_clipped(
                frame,
                x,
                row2,
                meter_right.saturating_sub(x),
                &s,
                Style::default().fg(theme.text),
            ));
        } else {
            x = x.saturating_add(2);
        }
        x = x.saturating_add(put_clipped(
            frame,
            x,
            row2,
            meter_right.saturating_sub(x),
            "OUT ",
            label_style,
        ));
        let out_bar = meter_bar(out_m, bar_w as usize);
        x = x.saturating_add(put_clipped(
            frame,
            x,
            row2,
            meter_right.saturating_sub(x),
            &out_bar,
            theme.meters(out_m),
        ));
        if show_db {
            let s = format!(" {:>5.1}dB ", db(lv.output));
            x = x.saturating_add(put_clipped(
                frame,
                x,
                row2,
                meter_right.saturating_sub(x),
                &s,
                Style::default().fg(theme.text),
            ));
        } else {
            x = x.saturating_add(2);
        }
        let gr = lv.limiter_gr_db;
        let lim_style = if gr < -0.05 || lv.limiting > 0.2 {
            Style::default().fg(theme.red).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.green)
        };
        let lim = format!("{:>5.1}dB {}", gr, if gr < -0.05 { "●" } else { "○" });
        x = x.saturating_add(put_clipped(
            frame,
            x,
            row2,
            meter_right.saturating_sub(x),
            "LIM ",
            label_style,
        ));
        let _ = x.saturating_add(put_clipped(
            frame,
            x,
            row2,
            meter_right.saturating_sub(x),
            &lim,
            lim_style,
        ));

        let mut bx = buttons_x;
        for (label, target) in buttons {
            let style = Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD);
            let w = put_clipped(
                frame,
                bx,
                row2,
                area.right().saturating_sub(bx),
                label,
                style,
            );
            hit.push(Rect::new(bx, row2, w, 1), target);
            bx = bx.saturating_add(w + 1);
        }
    }
}

fn db(amp: f32) -> f32 {
    if amp.is_finite() && amp > 1e-6 {
        20.0 * amp.log10()
    } else {
        -120.0
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else if max <= 1 {
        "…".into()
    } else {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn row_text(term: &Terminal<TestBackend>, y: u16, w: u16) -> String {
        let buf = term.backend().buffer();
        (0..w).map(|x| buf[(x, y)].symbol().to_owned()).collect()
    }

    #[test]
    fn timecode_formats_at_120_bpm() {
        assert_eq!(format_timecode(1920, 120), "00:01.000");
        assert_eq!(format_timecode(0, 120), "00:00.000");
    }

    #[test]
    fn top_bar_renders_without_panic_at_80x24() {
        let backend = TestBackend::new(80, 24);
        let mut term = Terminal::new(backend).unwrap();
        let snap = EngineSnapshot::default();
        let theme = Theme::rust();
        let mut hit = HitMap::new();
        term.draw(|f| {
            render(
                f,
                Rect::new(0, 0, 80, 2),
                &snap,
                &theme,
                ViewId::Studio,
                &mut hit,
            )
        })
        .unwrap();
        let r1 = row_text(&term, 0, 80);
        let r2 = row_text(&term, 1, 80);
        assert!(r1.contains("rusty-band"));
        assert!(r1.contains("[1 Studio]"));
        assert!(r1.contains("[2 Rig Focus]"));
        assert!(r1.contains("[3 Mixer]"));
        assert!(r2.contains("[S] Audio"), "row2 was: {r2}");
        assert!(r2.contains("[P] Presets"));
        assert!(r2.contains("[M] Amp"));
        assert!(r2.contains("[N] Cab"));
        assert!(!hit.is_empty());
    }

    #[test]
    fn tabs_and_audio_buttons_are_hit_testable_at_80_and_120() {
        for width in [80u16, 100, 120, 180] {
            let backend = TestBackend::new(width, 24);
            let mut term = Terminal::new(backend).unwrap();
            let snap = EngineSnapshot::default();
            let theme = Theme::rust();
            let mut hit = HitMap::new();
            term.draw(|f| {
                render(
                    f,
                    Rect::new(0, 0, width, 2),
                    &snap,
                    &theme,
                    ViewId::Studio,
                    &mut hit,
                )
            })
            .unwrap();
            assert_eq!(
                hit.hit_test(width - 2, 0),
                Some(&HitTarget::SwitchView(ViewId::Mixer))
            );
            let row2 = row_text(&term, 1, width);
            let audio_byte = row2.find("[S] Audio").expect("audio visible");
            let audio_x = row2[..audio_byte].chars().count() as u16;
            assert_eq!(
                hit.hit_test(audio_x + 1, 1),
                Some(&HitTarget::OpenAudioSetup)
            );
        }
    }
}
