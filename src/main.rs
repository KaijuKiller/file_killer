//! file_killer – a terminal file manager.

mod app;
mod config;
mod drives;
mod fs_ops;
mod icons;
mod network;
mod preview;
mod theme;
mod ui;
mod watch;

use app::{Action, App};
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::cursor::{MoveTo, RestorePosition, SavePosition, Show};
use ratatui::crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::Terminal;
use std::io::{self, Stdout, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

type Term = Terminal<CrosstermBackend<Stdout>>;

fn setup() -> io::Result<Term> {
    enable_raw_mode()?;
    let mut out = io::stdout();
    execute!(out, EnterAlternateScreen, EnableMouseCapture)?;
    Terminal::new(CrosstermBackend::new(out))
}

fn restore() {
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture, Show);
}

fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut start: Option<PathBuf> = None;
    for a in args.by_ref() {
        match a.as_str() {
            "-h" | "--help" => {
                println!(
                    "file_killer {}\n\nUsage: file_killer [DIRECTORY]\n\nA terminal file manager. Press F1 inside the program for key bindings.\n\
                     Settings are stored in {}.\nSet FILE_KILLER_IMGCAT=1 (or 0) to force imgcat thumbnails on (or off).",
                    env!("CARGO_PKG_VERSION"),
                    config::Config::path().map(|p| p.display().to_string()).unwrap_or_else(|| "~/.config/file_killer/config.toml".into())
                );
                return Ok(());
            }
            "-V" | "--version" => {
                println!("file_killer {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => start = Some(PathBuf::from(a)),
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let start = match start {
        Some(p) => {
            let p = if p.is_absolute() { p } else { cwd.join(p) };
            if p.is_dir() {
                p
            } else {
                eprintln!("file_killer: {} is not a directory", p.display());
                std::process::exit(1);
            }
        }
        None => cwd,
    };

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        default_hook(info);
    }));

    let mut terminal = setup()?;
    let app = App::new(start);
    let res = run(&mut terminal, app);
    restore();
    res
}

fn draw(terminal: &mut Term, app: &mut App) -> io::Result<()> {
    terminal.draw(|f| ui::draw(f, app))?;
    // Inline image (imgcat protocol): ratatui doesn't know about it, so it is
    // written after the frame. Changing or removing it needs a full repaint.
    let want = app.image_slot.clone();
    if want.as_ref().map(|w| &w.1) != app.drawn_image.as_ref() {
        if app.drawn_image.is_some() {
            terminal.clear()?;
            terminal.draw(|f| ui::draw(f, app))?;
        }
        if let Some((rect, key)) = &want {
            if let Some(preview::ThumbData::Imgcat { payload, .. }) =
                app.thumb.as_ref().filter(|t| &t.key == key).map(|t| &t.data)
            {
                let out = terminal.backend_mut();
                execute!(out, SavePosition, MoveTo(rect.x, rect.y))?;
                out.write_all(payload.as_bytes())?;
                execute!(out, RestorePosition)?;
                out.flush()?;
            }
        }
        app.drawn_image = want.map(|w| w.1);
    }
    Ok(())
}

fn run(terminal: &mut Term, mut app: App) -> io::Result<()> {
    loop {
        app.tick();
        if app.clear_requested {
            app.clear_requested = false;
            app.drawn_image = None;
            terminal.clear()?;
        }
        draw(terminal, &mut app)?;
        if let Some(seq) = app.pending_osc.take() {
            // OSC 52: put text on the system clipboard ("Copy location")
            let out = terminal.backend_mut();
            out.write_all(seq.as_bytes())?;
            out.flush()?;
        }
        if app.should_quit {
            return Ok(());
        }
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        // handle every queued event before redrawing
        loop {
            let action = match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => app.on_key(k),
                Event::Mouse(m) => app.on_mouse(m),
                Event::Resize(..) => {
                    app.clear_requested = true;
                    None
                }
                _ => None,
            };
            if let Some(a) = action {
                run_action(terminal, &mut app, a)?;
            }
            if app.should_quit || !event::poll(Duration::from_millis(0))? {
                break;
            }
        }
    }
}

/// Leave the TUI, run a program in the terminal (shell, editor…), come back.
fn run_action(terminal: &mut Term, app: &mut App, action: Action) -> io::Result<()> {
    match action {
        Action::Run { program, args, cwd } => {
            restore();
            let status = Command::new(&program).args(&args).current_dir(&cwd).status();
            enable_raw_mode()?;
            execute!(io::stdout(), EnterAlternateScreen, EnableMouseCapture)?;
            app.clear_requested = true;
            terminal.clear()?;
            match status {
                Ok(s) if s.success() => {}
                Ok(s) => app.set_error(format!("{program} exited with {s}")),
                Err(e) => app.set_error(format!("{program}: {e}")),
            }
            app.refresh();
        }
    }
    Ok(())
}
