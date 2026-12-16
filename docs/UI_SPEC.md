# rusty-band — UI Spec v3 (*Hardware-IS-the-Panel*)

Approved visual reference: [`rusty-band-mockup.html`](rusty-band-mockup.html).
The TUI is implemented with `ratatui` plus a custom graphics engine (`graphics.rs`):
Kitty direct PNG placement (no Unicode placeholders), truecolor halfblocks, or a clean
Unicode/ASCII fallback. All views/overlays register clickable and draggable hit regions
(`hit.rs`) for mouse interaction.

## Design principles

1. **Hardware IS the panel.** No generic boxes around the amp/cab. Amp and cab are
   rendered as hardware at the **same height**; each cab model keeps its own
   realistic aspect ratio/width (4×12 wide, 2×12 medium, 1×10 / 1×12 narrow).
2. **No redundant chain bar.** The `Rig Focus` view is the interactive signal-flow
   editor; Studio stays clean with timeline + hardware pair + compact pedal rail.
3. **Single transport bar** at the top of every view: Play/Pause, Rec, Loop,
   timecode, BPM, metronome toggle, IN / OUT / LIM meters, preset name, view tabs
   (`1 Studio`, `2 Rig Focus`, `3 Mixer`).
4. **No overflow.** Every view must fit a 120×36 terminal (minimum supported);
   degrade gracefully down to 80×24 by hiding secondary labels, never by panic.

## Palette (Rust theme default, Slate alt)

| Token | Rust | Slate |
| :--- | :--- | :--- |
| bg | `#0b0c0f` | `#0a0d12` |
| surface | `#12141a` | `#10151e` |
| surface2 | `#181b22` | `#161d29` |
| border | `#2a2d38` | `#243240` |
| border_accent | `#3d2c1e` | `#274450` |
| accent | `#f08826` | `#5fb3b3` |
| amber | `#f6c453` | `#f2c97d` |
| text | `#e8e6e1` | — |
| dim | `#7f8594` | — |
| muted | `#4b505d` | — |
| green | `#38c172` | — |
| red | `#e5484d` | — |
| yellow | `#f5b942` | — |

## Global top bar

- Left: `rusty-band` wordmark, preset chip, transport buttons `▶/⏸`, `● REC`,
  `↻ LOOP`, timecode `mm:ss.mmm`, `BPM 120`, metronome icon.
- Center/right: compact meters `IN`, `OUT`, `LIM` (horizontal bars + dB readout),
  view tabs `1 Studio` `2 Rig Focus` `3 Mixer`, theme indicator.

## View 1 — Studio

- **Timeline** (top half): track headers on the left (name, M/S/R buttons), shared
  waveform lanes with downsampled peak envelopes, grid lines, loop region highlight,
  playhead. Tracks: backing imports + dry DI takes. Empty state invites `I` import
  and `R` record.
- **Hardware pair** (middle): Amp head (dynamic knob angles + jewel light) and Cab
  (speaker grille, dynamic SM57 mic marker) at the same rendered height; cab width
  from model (`4x12` wide, `2x12` medium, `1x10`/`1x12` narrow). Selected knob row
  underneath shows label/value; `←/→` select knob, `↑/↓` or `+/-` adjust.
- **Pedal rail** (bottom): compact row of stompbox tiles (12 pedals, chord/scroll
  if narrow). LED on/off from bypass; selected tile highlighted. Keys: `A` add/toggle
  pedal, `[` / `]` move selected stage in chain, `D` toggle bypass.

## View 2 — Rig Focus

- Interactive signal flow header:
  `GUITAR IN ▸ Pre ▸ AMP→CAB ▸ Post ▸ OUT`, with pedal slots grouped by their
  actual position relative to Amp/Cab. Selected stage highlighted; `[` / `]` moves
  the selected pedal across Amp/Cab at runtime (live reorder).
- Enlarged Amp/Cab hardware pair below for fine knob editing: per-knob arc/gauge,
  labels in uppercase, values numeric, cab mic position/blend/room controls.
- Bypass indicator per slot; `Enter`/`Space` toggles bypass.

## View 3 — Mixer

- Vertical channel strips for each track plus Master bus.
- Each strip: track name, pan indicator, vertical fader with dB scale, stereo VU
  meter (L/R), M / S / R buttons, record arm dot. Master strip: linked stereo VU,
  fader, limiter GR readout.
- Keys: `↑/↓` select track, `←/→` select field (fader/pan/mute/solo/rec), `+/-`
  adjust, `M` mute, `S` solo, `R` arm.

## Overlays

| Key | Overlay |
| :--- | :--- |
| `P` | Preset browser: 7 factory presets, `↑/↓` select, `Enter` load, `s` save |
| `T` | Tuner: chromatic note, cents needle, spectrum bars (from dry input) |
| `C` | Input Calibration: pickup class, trim dB, live peak, start/stop measure |
| `S` / `F2` | Audio Setup: input device → input channel → output device (`Enter` connects & saves to `audio.toml`) |
| `M` | Amp Picker modal (click row / Enter applies) |
| `N` | Cab Picker modal (click row / Enter applies) |
| `A` | Add / toggle pedal on the board |
| `M` | Amp picker (7 golden-era amps → `SetAmp`) |
| `N` | Cab picker (6 golden-era cabs → `SetCab`) |
| `K` or `?` | Help: full keymap |
| `Esc` | Close overlay (or click outside the modal) |

## Keybindings (global)

| Key | Action |
| :--- | :--- |
| `1` `2` `3` | Studio / Rig Focus / Mixer |
| `Space` | Play / Pause |
| `R` | Record arm/toggle take |
| `L` | Loop toggle |
| `I` | Import backing track |
| `M` / `S` | Mute / Solo selected track |
| `Tab` | Next view / focus cycle |
| `[` `]` | Reorder selected stage in chain |
| `D` | Toggle bypass selected stage |
| `B` | Toggle Amp/Cab focus |
| `-` `+` | Adjust selected control |
| `Q` / `Ctrl+C` | Quit (clean shutdown) |
| `Y` | Cycle theme Rust / Slate |
| `E` | Export session mix to WAV (path prompt) |
| `Ctrl+S` | Save current rig as a user preset (name prompt) |
