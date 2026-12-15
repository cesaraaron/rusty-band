# rusty-band

**Golden-era guitar rig + multitrack DAW in the terminal.** Built in Rust, terminal-first
(Rex / Kitty Graphics Protocol), with all state, transport, session, presets, assets and DSP
in UI-agnostic crates so a future GPUI or Tauri frontend can drive the exact same engine.

```
┌ rusty-band ────────────────────────────────────────────────────────────────────────────────┐
│ 1 Studio   2 Rig Focus   3 Mixer     Space play   R record   I import   P presets  K help │
│ Hardware-IS-the-Panel · AMP + CAB at matched height · Cab width from real model aspect    │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

## Workspace

| Crate | Role |
| :--- | :--- |
| `crates/rb-types` | Frozen contracts: IDs (`AmpId`, `CabId`, `PedalId`, `StageId`, `TrackId`, `Generation`), `RigConfig`, `SignalChain`, `AppCommand`, `EngineSnapshot`, project ticks helpers. |
| `crates/rb-dsp` | Zero-allocation realtime DSP: 7 amps, 6 cabs + external IR loader, 12 pedals, biquad/tone stack/oversampling/FftConvolver/resampler/tuner/metronome/limiter, dynamic ordered `DspChain` (runtime reorder + bypass declick). |
| `crates/rb-audio` | Real-time audio I/O via `cpal`, lock-free `PlayerVoice` (`MAX_TRACKS = 8`), dry-DI `CaptureRing` + writer worker, input calibration, callback with Program/Monitor buses, `-5 dB` trim and a stereo-linked `-1 dBFS` limiter. |
| `crates/rb-daw` | Control-thread `Session`, offline WAV/MP3/FLAC decoding, portable `.rband` project save/load, offline WAV export (same DSP as live), 7 factory presets, fidelity harness and unified `StudioController`. |
| `crates/rb-assets` | UI-agnostic SVG templates: 7 amps, 6 cabs (+external IR), 12 pedals, with `resvg` → `DynamicImage` rasterizer and bounded LRU cache. |
| `crates/rb-tui` | `ratatui` + `ratatui-image` interface: Studio, Rig Focus, Mixer, overlays, Rust/Slate themes, ASCII fallback, golden `insta` snapshots. |
| `apps/rusty-band` | Thin CLI/TUI binary. |

### Audio architecture highlights

- **No allocations, no locks, no filesystem I/O in the audio callback.** Commands flow through
  `rtrb` rings; meters/transport use atomics; displaced tracks/IRs are returned to the control
  thread for disposal.
- **Program bus** (live guitar + re-amped takes) and **Monitor bus** (backing tracks + metronome)
  are kept separate; backing/click are never captured into a dry DI take.
- **Dry DI capture** happens before pedals/amp/cab so takes can be re-amped live or offline.
- **Separate take rig:** recorded takes are re-amped by their own `DspChain` instance, so
  playing over a take never intermodulates with it inside a nonlinear amp/pedal stage.
- **Channel-count safe output:** the callback always pushes stereo pairs; the output stream
  maps them to mono (`0.5*(L+R)`), stereo (`L,R`) or repeated L/R pairs on 4/8-channel interfaces.
- **8× oversampled amp models**, multi-mic blended cab IRs, `-1 dBFS` output ceiling via a
  stereo-linked lookahead limiter (true-peak detection).
- **Sample-rate safe** across 44.1 / 48 / 96 kHz.

## Quick start

```bash
cargo run --release -p rusty-band            # open the TUI (uses saved audio.toml, or opens Audio Setup)
cargo run --release -p rusty-band -- --headless   # UI without audio devices
cargo run --release -p rusty-band -- --headless --no-graphics   # guaranteed ASCII fallback
cargo run --release -p rusty-band -- --help
cargo test --workspace                       # all unit + snapshot tests
```

CLI options:

| Option | Meaning |
| :--- | :--- |
| `--headless` | Don't open audio devices (UI still works, good for demos/tests) |
| `--no-graphics` | Force the ASCII hardware fallback even in a Kitty-capable terminal |
| `--project <PATH>` | Load a portable `.rband` project at startup |
| `--export <PATH>` | Render the current session to a stereo 32-bit float WAV and exit |

### Audio Setup (first launch)

On first launch (no `~/.config/rusty-band/audio.toml`) rusty-band does **not** open the system
default microphone. It starts headless and automatically opens the **Audio Setup** overlay
(`S` or `F2`): pick Input Device → Input Channel → Output Device with `↑/↓` and `←/→`, then press
`Enter` to safely restart the audio engine with those devices and persist them to
`~/.config/rusty-band/audio.toml`. `r` refreshes the device list; `Esc` cancels.

### Rex / Kitty graphics

In a graphics-capable terminal (Rex/Kitty/Sixel/iTerm2), `App` initializes
`HardwareGraphics`, rasterizes the `rb-assets` SVG for the current amp/cab with `resvg`, and
renders it through `ratatui-image` at the exact terminal-cell rect. Amp and cab always share the
same height and the cab keeps its real-world width (`4x12` wide, `2x12` medium, `1x10` narrow).
In any other terminal (or with `--no-graphics`) the identical layout falls back to a clean
Unicode hardware drawing with knobs, jewel light, speaker cones and a dynamic `SM57` marker.

## Keybindings

| Key | Action |
| :--- | :--- |
| `1` / `2` / `3` | Studio / Rig Focus / Mixer |
| `Tab` | Cycle views |
| `Space` | Play / Pause |
| `R` | Arm / toggle dry DI recording |
| `L` | Loop toggle |
| `I` | Import backing track (WAV/MP3/FLAC) |
| `M` / `S` | Mute / Solo selected track |
| `[` / `]` | Move selected pedal stage before/after Amp+Cab at runtime |
| `D` | Toggle bypass of selected pedal |
| `B` | Toggle Amp/Cab hardware focus |
| `←` / `→` | Select knob/field (Studio/Mixer) or chain stage (Rig Focus) |
| `↑` / `↓` | Select parameter/track (Rig Focus/Mixer) or adjust (Studio) |
| `+` / `-` | Adjust selected control / fader / pan |
| `A` | Add/toggle pedal overlay |
| `T` | Tuner overlay (clean bypass + pitch/spectrum) |
| `C` | Input calibration overlay |
| `P` | Preset browser (`Enter` load, `s` save current as user preset) |
| `K` / `?` | Help overlay |
| `S` / `F2` | Audio Setup overlay (input → channel → output; Enter connects & saves) |
| `Y` | Cycle Rust / Slate theme |
| `E` | Export session mix to WAV (path prompt) |
| `Ctrl+S` | Save current rig as user preset (name prompt) |
| `Q` / `Ctrl+C` | Quit cleanly |

### Mixer controls

`↑/↓` selects a track, `←/→` selects field (`FADER`, `PAN`, `MUTE`, `SOLO`, `REC`, `MASTER`),
`+/-` adjusts/toggles it. The Master strip shows stereo VU, fader, `WIDTH` and limiter GR.

### Calibration overlay

`p` cycles pickup class (Single Coil / P90 / Humbucker), `m`/`Space` starts/stops a ≥2 s
measurement, `t` (`-`/`+`) nudges trim, `Enter` saves the per-device entry to
`~/.config/rusty-band/input-calibration.toml`.

## Presets (Golden Era V1)

1. **AC/DC Back in Black** — Plexi + Marshall 4x12, light TS bite, dry.
2. **Pink Floyd Comfortably Numb** — TS → Big Muff → Hiwatt + WEM 4x12, chorus, digital delay, hall.
3. **Led Zeppelin Stairway** — Supro + 1x10, TS bite, short slap, damped room.
4. **Guns N' Roses Sweet Child** — JCM800 + Marshall 4x12, TS boost, delay/room.
5. **Van Halen Eruption** — Plexi + Marshall 4x12, phaser, echo, room.
6. **The Beatles Abbey Road** — Vox AC30 + Vox 2x12, compressor, chorus, plate.
7. **Eagles Hotel California** — Tweed Deluxe + Tweed 1x12, TS, 200 ms delay, warm hall.

User presets are saved atomically as TOML under `~/.config/rusty-band/presets/`.

## Portable projects (`.rband`)

A project is a portable folder (typically ending in `.rband`) containing `project.json` (versioned
manifest: BPM, loop, full rig snapshot, track metadata) and `audio/track-<id>.wav` stereo float WAV
assets. Asset paths are relative and validated to stay inside the project folder. Save/load is
available through `StudioController::save_project_file` / `load_project_file` and CLI `--project`.

## Offline export & fidelity harness

- `--export out.wav` / `E` uses `rb-daw::export::export_wav`: same `DspChain`, `ticks_to_frames`,
  Program/Monitor bus trim (`-5 dB`) and final limiter (`-1 dBFS`) as the live callback, rendered
  offline to a stereo 32-bit float WAV (atomic temp-file + rename).
- **Fidelity harness** (`cargo run --release -p rb-daw --example fidelity_harness`): renders all 7
  presets over a deterministic synthetic DI plus a `-6 dBFS` backing sine at 48 kHz and checks:
  finite output, DC offset `< -60 dBFS`, True Peak `<= -1.0 dBFS`, and `0.0 dB` limiter gain
  reduction. All 7 pass.
- **Real-time benchmark** (`cargo run --release -p rb-daw --example bench`): full chain
  (5 active pedals + 8× oversampled amp + cab IR) plus a 4-track timeline mix at 64-sample blocks,
  48 kHz. Measured ≈ `0.104 ms/block` = `7.8%` of one CPU core (budget `1.333 ms`, target `< 20%`).

## Quality gates

```bash
cargo fmt --all --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Golden snapshots live in `apps/rusty-band/tests/snapshots/` and are generated with `insta`
(`INSTA_UPDATE=always cargo test -p rusty-band --test snapshots`).

## Reference & lineage

DSP/audio modules were extracted and cleaned from the author's `headroom` engine
(`/Users/cesaraaron/Developer/headroom`): 7 golden-era amps (Plexi, JCM800, Hiwatt, Vox, Supro,
Tweed, Twin), 6 cabs + external IR loader, 12 classic pedals, core primitives, player/capture and
calibration, discarding out-of-era amps/cabs and plugin hosting for V1. See `AGENTS.md` for the
engineering invariants and `docs/TASKS.md` for the completed wave state machine.
