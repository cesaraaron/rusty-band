//! Rig Focus signal-flow editor: `IN ▸ Pre pedals ▸ AMP → CAB ▸ Post pedals
//! ▸ [+ ADD] ▸ OUT` with clickable `[◀] [▶]` move buttons, clickable pedal
//! bodies (select/bypass) and clickable Amp/Cab block (open pickers).

use crate::hit::{HitMap, HitTarget};
use crate::theme::Theme;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use rb_types::{EngineSnapshot, PedalId, StageId};

pub(crate) fn render(
    frame: &mut Frame,
    area: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    selected_stage: StageId,
    hit: &mut HitMap,
) {
    frame
        .buffer_mut()
        .set_style(area, Style::default().bg(theme.surface));
    if area.height < 3 || area.width < 20 {
        return;
    }
    let buf = frame.buffer_mut();
    buf.set_string(
        area.x + 1,
        area.y,
        "RIG FOCUS — SIGNAL FLOW",
        Style::default()
            .fg(theme.accent)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    let hint = "click [◀]/[▶] move · body bypass · amp/cab pick";
    let hint_w = hint.chars().count() as u16;
    if area.width > hint_w + 32 {
        buf.set_string(
            area.right().saturating_sub(hint_w + 1),
            area.y,
            hint,
            Style::default().fg(theme.dim).bg(theme.surface),
        );
    }

    let slots = &snap.rig.chain.slots;
    let amp_pos = snap.rig.chain.find(StageId::Amp).unwrap_or(0);
    let cab_pos = snap.rig.chain.find(StageId::Cab).unwrap_or(amp_pos + 1);
    let pre_start = 0usize;
    let pre_end = amp_pos.min(slots.len());
    let post_start = (cab_pos + 1).min(slots.len());
    let pre_all: Vec<PedalId> = slots[pre_start..pre_end]
        .iter()
        .filter_map(|s| match s.stage {
            StageId::Pedal(id) if !s.bypassed => Some(id),
            _ => None,
        })
        .collect();
    let post_all: Vec<PedalId> = slots[post_start..]
        .iter()
        .filter_map(|s| match s.stage {
            StageId::Pedal(id) if !s.bypassed => Some(id),
            _ => None,
        })
        .collect();

    let max_visible: usize = if area.width >= 150 {
        8
    } else if area.width >= 110 {
        6
    } else if area.width >= 90 {
        5
    } else {
        4
    };
    let half = max_visible.div_ceil(2);
    let (pre_cap, post_cap) = if post_all.is_empty() {
        (max_visible, 0)
    } else if pre_all.is_empty() {
        (0, max_visible)
    } else {
        (half, max_visible - half)
    };
    let mut pre_vis: Vec<PedalId> = pre_all.into_iter().take(pre_cap).collect();
    let mut post_vis: Vec<PedalId> = post_all.into_iter().take(post_cap).collect();

    const IN_W: u16 = 4;
    const AMP_W: u16 = 15;
    const ADD_W: u16 = 9;
    const OUT_W: u16 = 5;
    let fixed = IN_W + AMP_W + ADD_W + OUT_W;
    let mut card_w = 0u16;
    loop {
        let n = pre_vis.len() + post_vis.len();
        if n == 0 {
            break;
        }
        let connectors = n as u16 + 3;
        let usable = area.width.saturating_sub(fixed + connectors);
        let w = usable / n as u16;
        if w >= 9 || n == 1 {
            card_w = w.clamp(7, 14);
            break;
        }
        if post_vis.pop().is_none() {
            pre_vis.pop();
        }
    }
    let n = pre_vis.len() + post_vis.len();
    let connectors = if n == 0 { 3 } else { n as u16 + 3 };
    let total_w = fixed + card_w * n as u16 + connectors;
    let start_x = area.x + area.width.saturating_sub(total_w) / 2;
    let cards_y = area.y + 1;
    let card_h = area.height.saturating_sub(2).max(2);
    let mid_y = cards_y + card_h / 2;

    let mut x = start_x;
    // IN
    put(
        frame,
        x + 1,
        mid_y,
        "IN",
        Style::default()
            .fg(theme.amber)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD),
    );
    x += IN_W;
    draw_connector(frame, x, mid_y, theme);
    x += 1;

    // Pre pedals
    for id in &pre_vis {
        let rect = Rect::new(x, cards_y, card_w, card_h);
        draw_pedal_card(
            frame,
            rect,
            snap,
            *id,
            *id == selected_id(selected_stage),
            theme,
            hit,
        );
        x += card_w;
        draw_connector(frame, x, mid_y, theme);
        x += 1;
    }

    // AMP → CAB block
    let amp_rect = Rect::new(x, cards_y, AMP_W, card_h);
    draw_amp_cab_block(frame, amp_rect, snap, theme, hit);
    x += AMP_W;
    draw_connector(frame, x, mid_y, theme);
    x += 1;

    // Post pedals
    for id in &post_vis {
        let rect = Rect::new(x, cards_y, card_w, card_h);
        draw_pedal_card(
            frame,
            rect,
            snap,
            *id,
            *id == selected_id(selected_stage),
            theme,
            hit,
        );
        x += card_w;
        draw_connector(frame, x, mid_y, theme);
        x += 1;
    }

    // ADD tile
    let add_rect = Rect::new(x, cards_y, ADD_W, card_h);
    draw_add_block(frame, add_rect, theme, hit);
    x += ADD_W;
    draw_connector(frame, x, mid_y, theme);
    x += 1;

    // OUT
    put(
        frame,
        x,
        mid_y,
        "OUT",
        Style::default().fg(theme.dim).bg(theme.surface),
    );

    if area.height >= 4 {
        let info = match selected_stage {
            StageId::Pedal(id) => {
                let slot = snap.rig.chain.slot(selected_stage);
                let bypassed = slot.is_some_and(|s| s.bypassed);
                let specs = id.params();
                let values = specs
                    .iter()
                    .enumerate()
                    .map(|(i, sp)| {
                        format!(
                            "{}:{:.2}",
                            sp.label,
                            slot.and_then(|s| s.params.get(i)).copied().unwrap_or(0.0)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(
                    " {} · {} · {}",
                    id.name(),
                    if bypassed { "BYPASSED" } else { "ACTIVE" },
                    values
                )
            }
            StageId::Amp => format!(" {} · {}", snap.rig.amp.name(), snap.rig.amp.short_name()),
            StageId::Cab => format!(" {} ", snap.rig.cab.name()),
        };
        put(
            frame,
            area.x + 1,
            area.bottom() - 1,
            &truncate(&info, area.width.saturating_sub(2) as usize),
            Style::default().fg(theme.dim).bg(theme.surface),
        );
    }
}

fn selected_id(stage: StageId) -> PedalId {
    match stage {
        StageId::Pedal(id) => id,
        _ => PedalId::NoiseGate,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pedal_card(
    frame: &mut Frame,
    rect: Rect,
    snap: &EngineSnapshot,
    id: PedalId,
    selected: bool,
    theme: &Theme,
    hit: &mut HitMap,
) {
    if rect.width < 4 || rect.height < 2 {
        return;
    }
    let bg = if selected { theme.surface2 } else { theme.bg };
    let border = if selected {
        Style::default()
            .fg(theme.accent)
            .bg(theme.surface)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.border).bg(theme.surface)
    };
    draw_box(frame.buffer_mut(), rect, bg, border);
    let stage = StageId::Pedal(id);
    // Whole card is a bypass toggle first; arrows/name overrides paint on top.
    hit.push(rect, HitTarget::PedalToggle(id));
    let inner_x = rect.x + 1;
    let inner_y = rect.y + 1;
    let inner_w = rect.width.saturating_sub(2);
    if inner_w >= 6 {
        let arrows_y = inner_y;
        let style = Style::default()
            .fg(theme.accent)
            .bg(bg)
            .add_modifier(Modifier::BOLD);
        put(frame, inner_x, arrows_y, "[◀]", style);
        let right_x = if inner_w >= 7 {
            inner_x + 4
        } else {
            inner_x + 3
        };
        if inner_w >= 7 {
            if let Some(c) = frame.buffer_mut().cell_mut((inner_x + 3, arrows_y)) {
                c.set_symbol(" ").set_style(Style::default().bg(bg));
            }
            hit.push(
                Rect::new(inner_x, arrows_y, 3, 1),
                HitTarget::PedalMove { stage, delta: -1 },
            );
        } else {
            hit.push(
                Rect::new(inner_x, arrows_y, 3, 1),
                HitTarget::PedalMove { stage, delta: -1 },
            );
        }
        put(frame, right_x, arrows_y, "[▶]", style);
        hit.push(
            Rect::new(right_x, arrows_y, 3, 1),
            HitTarget::PedalMove { stage, delta: 1 },
        );
    }
    if rect.height >= 3 {
        let name_y = inner_y + 1;
        let name = format!("● {}", id.short_name());
        put(
            frame,
            inner_x,
            name_y,
            &truncate(&name, inner_w as usize),
            if selected {
                Style::default()
                    .fg(theme.amber)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text).bg(bg)
            },
        );
        hit.push(
            Rect::new(inner_x, name_y, inner_w, 1),
            HitTarget::PedalSelect(id),
        );
    }
    if rect.height >= 4 {
        let val_y = inner_y + 2;
        let p0 = snap
            .rig
            .chain
            .slot(stage)
            .and_then(|s| s.params.first().copied())
            .unwrap_or(0.0);
        put(
            frame,
            inner_x,
            val_y,
            &truncate(&format!("p1 {:.2}", p0), inner_w as usize),
            Style::default().fg(theme.dim).bg(bg),
        );
        hit.push(
            Rect::new(inner_x, val_y, inner_w, 1),
            HitTarget::PedalToggle(id),
        );
    }
}

fn draw_amp_cab_block(
    frame: &mut Frame,
    rect: Rect,
    snap: &EngineSnapshot,
    theme: &Theme,
    hit: &mut HitMap,
) {
    if rect.width < 4 || rect.height < 2 {
        return;
    }
    let bg = theme.surface2;
    let border = Style::default()
        .fg(theme.amber)
        .bg(theme.surface)
        .add_modifier(Modifier::BOLD);
    draw_box(frame.buffer_mut(), rect, bg, border);
    let mid = rect.x + rect.width / 2;
    put(
        frame,
        rect.x + 1,
        rect.y + 1,
        &truncate(
            &format!("AMP → {}", snap.rig.amp.short_name()),
            rect.width.saturating_sub(2) as usize,
        ),
        Style::default()
            .fg(theme.amber)
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    );
    if rect.height >= 4 {
        put(
            frame,
            rect.x + 1,
            rect.y + 2,
            &truncate(
                &format!("CAB · {}", snap.rig.cab.short_name()),
                rect.width.saturating_sub(2) as usize,
            ),
            Style::default().fg(theme.text).bg(bg),
        );
        put(
            frame,
            rect.x + 1,
            rect.y + 3,
            "[M]amp/[N]cab",
            Style::default().fg(theme.dim).bg(bg),
        );
    }
    let left = Rect::new(rect.x, rect.y, mid.saturating_sub(rect.x), rect.height);
    let right = Rect::new(mid, rect.y, rect.right().saturating_sub(mid), rect.height);
    hit.push(left, HitTarget::OpenAmpPicker);
    hit.push(right, HitTarget::OpenCabPicker);
}

fn draw_add_block(frame: &mut Frame, rect: Rect, theme: &Theme, hit: &mut HitMap) {
    if rect.width < 4 || rect.height < 2 {
        return;
    }
    let bg = theme.surface2;
    let border = Style::default()
        .fg(theme.accent)
        .bg(theme.surface)
        .add_modifier(Modifier::BOLD);
    draw_box(frame.buffer_mut(), rect, bg, border);
    let label = "+ ADD";
    let lx = rect.x
        + 1
        + rect
            .width
            .saturating_sub(2)
            .saturating_sub(label.len() as u16)
            / 2;
    let ly = rect.y + rect.height / 2;
    put(
        frame,
        lx,
        ly,
        label,
        Style::default()
            .fg(theme.accent)
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    );
    hit.push(rect, HitTarget::OpenAddPedal);
}

fn draw_box(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    bg: ratatui::style::Color,
    border: Style,
) {
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(c) = buf.cell_mut((x, y)) {
                c.set_symbol(" ").set_style(Style::default().bg(bg));
            }
        }
    }
    for x in area.left()..area.right() {
        if let Some(c) = buf.cell_mut((x, area.top())) {
            c.set_symbol("─").set_style(border);
        }
        if let Some(c) = buf.cell_mut((x, area.bottom() - 1)) {
            c.set_symbol("─").set_style(border);
        }
    }
    for y in area.top()..area.bottom() {
        if let Some(c) = buf.cell_mut((area.left(), y)) {
            c.set_symbol("│").set_style(border);
        }
        if let Some(c) = buf.cell_mut((area.right() - 1, y)) {
            c.set_symbol("│").set_style(border);
        }
    }
    if let Some(c) = buf.cell_mut((area.left(), area.top())) {
        c.set_symbol("┌").set_style(border);
    }
    if let Some(c) = buf.cell_mut((area.right() - 1, area.top())) {
        c.set_symbol("┐").set_style(border);
    }
    if let Some(c) = buf.cell_mut((area.left(), area.bottom() - 1)) {
        c.set_symbol("└").set_style(border);
    }
    if let Some(c) = buf.cell_mut((area.right() - 1, area.bottom() - 1)) {
        c.set_symbol("┘").set_style(border);
    }
}

fn draw_connector(frame: &mut Frame, x: u16, y: u16, theme: &Theme) {
    put(
        frame,
        x,
        y,
        "▸",
        Style::default().fg(theme.accent).bg(theme.surface),
    );
}

fn put(frame: &mut Frame, x: u16, y: u16, text: &str, style: Style) {
    frame.buffer_mut().set_string(x, y, text, style);
}

fn truncate(s: &str, max: usize) -> String {
    let max = max.max(1);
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
