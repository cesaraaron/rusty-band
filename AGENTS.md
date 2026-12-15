# AGENTS.md — rusty-band

Rules for every agent (human or AI) working in this repository.

## Non-negotiable invariants

1. **No allocations, no locks, no filesystem I/O on the audio thread.** The realtime
   callback (`rb-audio::callback`) may only use preallocated buffers, `rtrb` rings,
   atomics and `rb-dsp` processing. No `Vec::push`, `Box::new`, `String`, `Mutex`,
   `println!`, `dbg!`, or panicking `unwrap`/`expect` in `process` paths.
2. **UI-agnostic core.** `rb-types`, `rb-dsp`, `rb-audio`, `rb-daw` and `rb-assets`
   must never depend on `ratatui`, `crossterm` or terminal state. The frontend sends
   `AppCommand` values and renders `EngineSnapshot` values (unidirectional state);
   live meters flow through lock-free atomics.
3. **Sample-rate safe.** DSP must work at 44.1, 48 and 96 kHz. Any frequency/time
   constant is derived from the runtime sample rate, never hard-coded to 48 kHz.
4. **Finite audio.** No `NaN`/`Inf` may leave any DSP stage. Guard non-finite inputs
   and outputs. Silence in must produce silence out for linear stages, and a bounded
   signal out for nonlinear stages.
5. **Headroom / bus discipline.** Program bus = live guitar + re-amp. Monitor bus =
   backing tracks + metronome, never captured in recordings. Both buses get the
   `-5 dB` trim, then one stereo-linked lookahead limiter at `-1 dBFS`.

## File limits and structure

- Keep every source file **under 500 lines** where practical. Split helpers into
  sibling modules instead of growing a monolith. Files already ported from the
  reference engine that exceed this limit must be split when touched.
- One owner per file. Do not edit files outside your task scope; if a shared
  `mod.rs` needs a new `pub mod`, the orchestrator adds it.
- Each module ships with `#[cfg(test)]` unit tests (minimum 3 for DSP modules),
  covering: finite output, silence → silence (or bounded), finite gain, and
  stability at 44.1/48/96 kHz.
- Public APIs in `rb-types` are **frozen contracts**. Additive changes only; never
  rename or remove fields/variants without updating every crate and its tests.

## Naming and style

- `snake_case` modules/functions, `CamelCase` types, `SCREAMING_SNAKE_CASE` consts.
- Enums that persist use `#[serde(rename_all = "snake_case")]`.
- Internal DSP units are linear floats; user-facing parameters in `RigConfig` are
  normalized `0.0..=1.0` unless a field explicitly says otherwise.
- No `unsafe` unless strictly required and documented.

## Verification (mandatory before completing a task)

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

The wave is not done until all three pass with zero warnings. Commit atomically per
wave with a clear message.

## State tracking

- `docs/TASKS.md` is the master state machine. Mark tasks `[x]` only after the gate
  commands pass.
- `docs/UI_SPEC.md` describes the approved v3 terminal UI (Hardware-IS-the-Panel).
- Reference source for DSP/audio extraction lives in
  `/Users/cesaraaron/Developer/headroom`.
