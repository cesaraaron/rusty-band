//! `rusty-band` — terminal-first golden-era guitar rig and multitrack DAW.
//!
//! Thin CLI/TUI shell: all state, audio and DSP live in the UI-agnostic crates.

use anyhow::Result;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use rb_daw::StudioController;
use rb_tui::{App, GraphicsMode, HardwareGraphics};
use std::io::{self, Stdout};
use std::path::PathBuf;
use std::time::Duration;

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    /// Enter the alternate screen and enable mouse reporting. Raw mode must
    /// already be enabled by the caller.
    fn enter_screen() -> Result<Self> {
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            DisableMouseCapture,
            LeaveAlternateScreen
        );
        let _ = self.terminal.show_cursor();
    }
}

fn print_help() {
    println!(
        "rusty-band {version} — golden-era guitar rig & multitrack DAW

USAGE:
    rusty-band [OPTIONS]

OPTIONS:
    --headless                  Run without opening audio devices (UI still interactive)
    --graphics=<MODE>           auto | kitty-direct | halfblocks | ascii (default: auto)
    --no-graphics               Alias for --graphics=ascii
    --project <PATH>            Load a portable .rband project at startup
    --export <PATH>             Render the current (empty/default) session to WAV and exit
    -h, --help                  Show this help
    -V, --version               Print version

MOUSE:
    Click transport/tabs/buttons/pedals/overlay rows · drag amp knobs, cab controls,
    pedal params and mixer faders · mouse wheel adjusts controls and scrolls lists.

KEY BINDINGS (press K in the app for the full list):
    1/2/3 Studio · Rig Focus · Mixer      Space play/pause
    R record dry DI take                  I import backing (WAV/MP3/FLAC)
    L loop toggle                         P preset browser
    T tuner · C calibration · A pedals    K help · S / F2 Audio Setup
    M amp picker · N cab picker           B toggle Amp/Cab focus
    [ ] move selected pedal in chain      D toggle bypass
    +/- adjust selected control           Y cycle theme (Rust/Slate)
    Q / Ctrl+C quit
",
        version = env!("CARGO_PKG_VERSION")
    );
}

enum Cli {
    Help,
    Version,
    Run {
        headless: bool,
        graphics: GraphicsMode,
        project: Option<PathBuf>,
        export: Option<PathBuf>,
    },
}

fn parse_args() -> Result<Cli> {
    let mut headless = false;
    let mut graphics = GraphicsMode::Auto;
    let mut project = None;
    let mut export = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Cli::Help),
            "-V" | "--version" => return Ok(Cli::Version),
            "--headless" => headless = true,
            "--no-graphics" => graphics = GraphicsMode::Ascii,
            "--graphics" => {
                let value = it
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--graphics requires a mode"))?;
                graphics = GraphicsMode::parse(&value).ok_or_else(|| {
                    anyhow::anyhow!(
                        "invalid --graphics mode '{value}' (expected auto|kitty-direct|halfblocks|ascii)"
                    )
                })?;
            }
            "--project" => {
                let p = it
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--project requires a path"))?;
                project = Some(PathBuf::from(p));
            }
            "--export" => {
                let p = it
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("--export requires a path"))?;
                export = Some(PathBuf::from(p));
            }
            other => {
                if let Some(value) = other.strip_prefix("--graphics=") {
                    graphics = GraphicsMode::parse(value).ok_or_else(|| {
                        anyhow::anyhow!(
                            "invalid --graphics mode '{value}' (expected auto|kitty-direct|halfblocks|ascii)"
                        )
                    })?;
                } else {
                    anyhow::bail!("unknown argument: {other} (try --help)");
                }
            }
        }
    }
    Ok(Cli::Run {
        headless,
        graphics,
        project,
        export,
    })
}

fn main() -> Result<()> {
    match parse_args()? {
        Cli::Help => {
            print_help();
            Ok(())
        }
        Cli::Version => {
            println!("rusty-band {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Cli::Run {
            headless,
            graphics,
            project,
            export,
        } => {
            let mut controller = if headless {
                StudioController::headless(48_000)
            } else {
                StudioController::new()
            };
            if let Some(path) = project
                && let Err(e) = controller.load_project_file(&path)
            {
                controller.status = format!("Project load failed: {e}");
            }
            if let Some(path) = export {
                match controller.export_file(&path) {
                    Ok(rep) => println!(
                        "Exported {} ({} frames @ {} Hz)",
                        rep.path.display(),
                        rep.frames,
                        rep.sample_rate
                    ),
                    Err(e) => {
                        eprintln!("Export failed: {e}");
                        std::process::exit(1);
                    }
                }
                Ok(())
            } else {
                run_tui(controller, graphics, !headless)
            }
        }
    }
}

fn drain_input_events() {
    // Discard any stale key/terminal-query events before entering the loop.
    while matches!(event::poll(Duration::from_millis(0)), Ok(true)) {
        let _ = event::read();
    }
}

fn run_tui(mut controller: StudioController, mode: GraphicsMode, auto_setup: bool) -> Result<()> {
    enable_raw_mode()?;
    let setup = (|| -> Result<(TerminalGuard, Option<HardwareGraphics>)> {
        drain_input_events();
        let graphics = HardwareGraphics::from_mode(mode);
        drain_input_events();
        let guard = TerminalGuard::enter_screen()?;
        Ok((guard, graphics))
    })();
    let (mut guard, graphics) = match setup {
        Ok(v) => v,
        Err(e) => {
            let _ = disable_raw_mode();
            return Err(e);
        }
    };
    let mut app = App::new();
    let gfx_status = match &graphics {
        Some(g) => format!("Graphics: {}", g.protocol_name()),
        None => "Graphics: ASCII fallback".into(),
    };
    controller.status = gfx_status.clone();
    app.graphics = graphics;
    if auto_setup && controller.needs_audio_setup() {
        app.open_device_setup(&mut controller);
        controller.status = format!("{gfx_status} · Audio setup: choose devices, Enter to connect");
    }
    let tick = Duration::from_millis(33);
    loop {
        let snap = controller.snapshot();
        let devices = controller.devices.clone();
        guard
            .terminal
            .draw(|frame| app.draw(frame, &snap, &devices))?;
        // Kitty direct placements are emitted after Ratatui flushes its cell
        // diff, at exact cell coordinates, with no Unicode placeholder glyphs.
        app.flush_graphics(&mut io::stdout())?;
        if event::poll(tick)? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    app.on_key(key, &mut controller);
                }
                Event::Mouse(mouse) => {
                    app.on_mouse(mouse, &mut controller);
                }
                Event::Resize(_, _) => {}
                _ => {}
            }
        }
        if app.should_quit || controller.should_quit() {
            break;
        }
    }
    let _ = app.clear_graphics_screen(&mut io::stdout());
    Ok(())
}
