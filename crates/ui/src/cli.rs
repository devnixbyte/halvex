//! The command line, which is also how niri keybinds drive a running instance.
//!
//! A running instance listens on a Unix socket in `$XDG_RUNTIME_DIR/halvex/`; a second
//! invocation writes its command there and exits.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Stop,
    Pause,
    Open,
    Library,
    Settings,
    Region,
    Screenshot,
    Quit,
}

impl Command {
    pub const ALL: [Command; 9] = [
        Command::Toggle,
        Command::Stop,
        Command::Pause,
        Command::Open,
        Command::Library,
        Command::Settings,
        Command::Region,
        Command::Screenshot,
        Command::Quit,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Command::Toggle => "toggle",
            Command::Stop => "stop",
            Command::Pause => "pause",
            Command::Open => "open",
            Command::Library => "library",
            Command::Settings => "settings",
            Command::Region => "region",
            Command::Screenshot => "screenshot",
            Command::Quit => "quit",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Cli {
    pub command: Option<Command>,
    /// Start without showing the window (autostart).
    pub background: bool,
}

const HELP: &str = "Usage: halvex [COMMAND] [--background]

Commands:
  toggle      start or stop recording
  stop        stop recording
  pause       pause or resume
  open        show the window
  library     show the recordings
  settings    show the settings
  region      select a region and record it
  screenshot  take a screenshot
  quit        stop any recording and exit";

pub fn parse(args: impl Iterator<Item = String>) -> Result<Cli, String> {
    let mut cli = Cli::default();
    for arg in args {
        match arg.as_str() {
            "--background" => cli.background = true,
            "--help" | "-h" => return Err(HELP.into()),
            "--version" => return Err(format!("halvex {}", env!("CARGO_PKG_VERSION"))),
            name => {
                cli.command = Some(
                    Command::from_name(name)
                        .ok_or_else(|| format!("unknown argument '{name}'\n\n{HELP}"))?,
                );
            }
        }
    }
    Ok(cli)
}

/// Where the control socket and status file live: `$XDG_RUNTIME_DIR/halvex`, or the folder in
/// `HALVEX_RUNTIME_DIR` when set, so a second copy (a test run, say) never talks to the one you use.
pub fn runtime_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("HALVEX_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("halvex"))
}

fn socket_path() -> Option<PathBuf> {
    Some(runtime_dir()?.join("ctl.sock"))
}

/// If an instance is already running, hands it the command and returns true.
pub fn forward(cli: &Cli) -> bool {
    let Some(path) = socket_path() else { return false };
    let Ok(mut stream) = UnixStream::connect(&path) else {
        return false;
    };
    // A plain background start must not raise the running window.
    let command = match (cli.command, cli.background) {
        (None, true) => return true,
        (None, false) => Command::Open,
        (Some(c), _) => c,
    };
    if let Err(e) = writeln!(stream, "{}", command.name()) {
        eprintln!("could not reach the running Halvex: {e}");
    }
    true
}

/// Starts listening for commands from other invocations. `deliver` runs on a background thread.
pub fn serve(deliver: impl Fn(Command) + Send + 'static) {
    let Some(path) = socket_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Nobody answered in `forward`, so any file left here is stale.
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("commands from other invocations will not work: {e}");
            return;
        }
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(stream).read_line(&mut line).is_ok() {
                if let Some(command) = Command::from_name(line.trim()) {
                    deliver(command);
                }
            }
        }
    });
}

pub fn stop_serving() {
    if let Some(path) = socket_path() {
        let _ = std::fs::remove_file(path);
    }
}
