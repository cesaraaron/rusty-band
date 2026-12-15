//! `rusty-band` — terminal-first golden-era guitar rig and multitrack DAW.
//!
//! Thin CLI/TUI shell: all state, audio and DSP live in the UI-agnostic crates.

use anyhow::Result;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use rb_daw::StudioController;
use rb_tui::App;
use rb_tui::widgets::hardware::HardwareGraphics;
use std::io::{self, Stdout};
use std::path::PathBuf;
use std::time::Duration;

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    /// Enter the alternate screen. Raw mode must already be enabled by the
    /// caller (the graphics capability query runs in raw mode before this).
    fn enter_screen() -> Result<Self> {
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen)?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

fn print_help() {
    println!(
        "rusty-band {version} — golden-era guitar rig & multitrack DAW

USAGE:
    rusty-band [OPTIONS]

OPTIONS:
    --headless          Run without opening audio devices (UI still interactive)
    --no-graphics       Force the ASCII hardware fallback even in Kitty-capable terminals
    --project <PATH>    Load a portable .rband project at startup
    --export <PATH>     Render the current (empty/default) session to WAV and exit
    -h, --help          Show this help
    -V, --version       Print version

KEY BINDINGS (press K in the app for the full list):
    1/2/3 Studio · Rig Focus · Mixer      Space play/pause
    R record dry DI take                  I import backing (WAV/MP3/FLAC)
    L loop toggle                         P preset browser
    T tuner · C calibration · A pedals    K help · S / F2 Audio Setup
    B toggle Amp/Cab focus                [ ] move selected pedal in chain
    D toggle bypass                       +/- adjust selected control
    Y cycle theme (Rust/Slate)            Q / Ctrl+C quit
",
        version = env!("CARGO_PKG_VERSION")
    );
}

enum Cli {
    Help,
    Version,
    Run {
        headless: bool,
        no_graphics: bool,
        project: Option<PathBuf>,
        export: Option<PathBuf>,
    },
}

fn parse_args() -> Result<Cli> {
    let mut headless = false;
    let mut no_graphics = false;
    let mut project = None;
    let mut export = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Cli::Help),
            "-V" | "--version" => return Ok(Cli::Version),
            "--headless" => headless = true,
            "--no-graphics" => no_graphics = true,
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
            other => anyhow::bail!("unknown argument: {other} (try --help)"),
        }
    }
    Ok(Cli::Run {
        headless,
        no_graphics,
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
            no_graphics,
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
                run_tui(controller, no_graphics, !headless)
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

fn run_tui(mut controller: StudioController, no_graphics: bool, auto_setup: bool) -> Result<()> {
    // Raw mode first: Picker::from_query_stdio() writes DA1/Kitty queries and
    // reads responses from stdin; in cooked/canonical mode those responses can
    // be echoed as garbage or time out. Query after raw mode, before entering
    // the alternate screen, then drain stdin again before the event loop.
    enable_raw_mode()?;
    let setup = (|| -> Result<(TerminalGuard, Option<HardwareGraphics>)> {
        drain_input_events();
        let graphics = if no_graphics {
            None
        } else {
            HardwareGraphics::try_new()
        };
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
        // Advance background polls (imports, capture, calibration) before draw.
        let snap = controller.snapshot();
        let devices = controller.devices.clone();
        guard
            .terminal
            .draw(|frame| app.draw(frame, &snap, &devices))?;
        if event::poll(tick)? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    app.on_key(key, &mut controller);
                }
                Event::Resize(_, _) => {}
                _ => {}
            }
        }
        if app.should_quit || controller.should_quit() {
            break;
        }
    }
    Ok(())
}
