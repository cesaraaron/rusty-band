# rusty-band — TASKS (master state machine)

Update checkboxes only after the gate for that wave passes:
`cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`.

## Ola 0 — Fundación y Contratos Congelados

- [x] T0.1 Workspace `Cargo.toml` (edition 2024, rust 1.96) + 7 crates + app binary.
- [x] T0.2 `AGENTS.md` with strict rules for agents.
- [x] T0.3 `crates/rb-types`: IDs, ParamSpec, RigConfig, SignalChain, AppCommand, EngineSnapshot.
- [x] T0.4 Compilable stubs for all crates; `cargo check --workspace` passes.

## Ola 1 — Fan-Out Masivo de DSP (`rb-dsp`)

- [x] S-DSP-1 `core/{biquad,tonestack,oversample}.rs`
- [x] S-DSP-2 `core/{limiter,mixer}.rs`
- [x] S-DSP-3 `core/{conv,resample}.rs`
- [x] S-DSP-4 `core/{tuner,metronome}.rs`
- [x] Amps trait + 7 amps: `plexi`, `jcm800` (marshall), `hiwatt`, `vox`, `supro`, `tweed`, `twin` (fender)
- [x] Cabs trait + 6 cabs: `marshall`, `wem`, `vox`, `fender`, `supro`, `tweed`
- [x] `cab/ir.rs` + `cab/external.rs` (lock-free external IR loading)
- [x] Pedal trait + 12 pedals: `noise_gate`, `wah`, `compressor`, `fuzz`, `tube_screamer`, `clean_boost`, `phaser`, `flanger`, `chorus`, `rotary`, `delay`, `reverb` (+`spring`)
- [x] Gate: `cargo test -p rb-dsp` green.

## Ola 2 — Cadena, Audio I/O, DAW Core y Assets

- [x] S-CHAIN `rb-dsp/src/chain.rs` dynamic ordered chain (runtime reorder, no alloc, declick)
- [x] S-AUD-1 `rb-audio`: `devices.rs` + `calibration.rs`
- [x] S-AUD-2 `rb-audio`: `player.rs` (lock-free `PlayerVoice`, `MAX_TRACKS = 8`)
- [x] S-AUD-3 `rb-audio`: `capture.rs` (dry DI capture ring + worker)
- [x] S-AUD-4 `rb-audio`: `callback.rs` + `engine.rs` (Program/Monitor buses, trim, limiter)
- [x] S-DAW-1 `rb-daw`: `session.rs` (tracks, project ticks, M/S/R, solo, generations, waveform peaks)
- [x] S-DAW-2 `rb-daw`: `decode.rs` + `project.rs` (WAV/MP3/FLAC decode, `.rband` save/load)
- [x] S-DAW-3 `rb-daw`: `export.rs` (offline bit-accurate WAV render)
- [x] S-DAW-4 `rb-daw`: `presets.rs` (7 golden-era presets) + `controller.rs` (`StudioController`)
- [x] S-SVG-1 `rb-assets`: 7 amp SVG templates
- [x] S-SVG-2 `rb-assets`: 6 cab SVG templates
- [x] S-SVG-3 `rb-assets`: 12 pedal SVG templates
- [x] S-SVG-4 `rb-assets`: `renderer.rs` resvg + LRU cache
- [x] Gate: `cargo test -p rb-dsp -p rb-audio -p rb-daw -p rb-assets` green.

## Ola 3 — Interfaz Terminal Rex (`rb-tui`) + Binario

- [x] S-UI-1 `theme.rs` + `widgets/hardware.rs` (Amp/Cab same height, realistic cab width, ASCII fallback)
- [x] S-UI-2 `views/top_bar.rs` + `app.rs` (transport bar, meters, key/mouse dispatcher)
- [x] S-UI-3 `views/studio.rs` (Timeline + Amp/Cab pair + pedal rail)
- [x] S-UI-4 `views/rig_focus.rs` (interactive signal flow + enlarged Amp/Cab)
- [x] S-UI-5 `views/mixer.rs` (vertical channel strips + Master)
- [x] S-UI-6 `overlays/` (Presets, Tuner, Calibration, Device Setup, Add Pedal, Help)
- [x] S-UI-7 `apps/rusty-band/src/main.rs` + `insta` golden snapshots
- [x] Gate: `cargo test --workspace` + `cargo insta test` green.

## Ola 4 — Verificación, Benchmark y Polish

- [x] T4.1 Offline fidelity harness for 7 presets (finite, DC < -60 dB, TP <= -1.0 dBFS, 0.0 dB limiter GR with -6 dBFS backing)
- [x] T4.2 Real-time benchmark (64-sample block @ 48 kHz, < 20% CPU target in release)
- [x] T4.3 `cargo fmt --check`, clippy clean, `README.md` with Rex usage + keybindings.

## Ola 5 — Rescate TUI Opción A (rb-tui + rusty-band binary)

- [x] T5.1 `graphics.rs`: `--graphics=auto|kitty-direct|halfblocks|ascii`; remove `ratatui-image`; no `U+10EEEE` placeholders; direct PNG placement + post-draw clear; halfblocks 2x truecolor; `examples/rex_gfx_probe.rs`.
- [x] T5.2 `hit.rs`: per-frame `HitMap` (`HitTarget` + last-wins `hit_test`) covering transport, tracks, timeline, hardware knobs/cab controls, pedals, mixer rails/bars, overlay rows/confirm/backdrop.
- [x] T5.3 `overlays/{amp_picker,cab_picker}.rs` + clickable rows in Presets/AddPedal/Device; `M`/`N` shortcuts, `SetAmp`/`SetCab` wired.
- [x] T5.4 Mouse engine in `app.rs`/`mouse.rs` + `EnableMouseCapture`/`DisableMouseCapture`; clicks, vertical drags (`Δy*0.02`), horizontal bars, wheel; responsive top bar (tabs + `[S] Audio` always visible from 80 cols).
- [x] T5.5 Redesigned Studio (compact timeline, hardware + integrated control strips, active-only connected pedal rail), Rig Focus (clickable `[◀]/[▶]`, AMP→CAB block, param bar), Mixer (16–20 col centered strips, draggable faders, L/R VU, pan, GR/width).
- [x] T5.6 Gates: fmt, clippy `-D warnings`, workspace tests, new AmpPicker/CabPicker + view snapshots, live Rex verification.
