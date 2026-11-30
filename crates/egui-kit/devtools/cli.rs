//! Send one inspector command to a running egui application.
use std::{
    env,
    error::Error,
    io::{self, Write},
    process::ExitCode,
};

use egui_kit::devtools::{Command, request};

const USAGE: &str = "egui-devtools IP:PORT <list | find TARGET | focus | hit X Y | click TARGET | key KEY | text TEXT | screenshot PATH | trace DURATION (e.g. 5s or 500ms)>";

/// Reports a failed invocation to stderr. Example: unknown command -> exit status 1.
fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Parses arguments and emits JSON or writes a PNG. Example: screenshot modal.png -> modal.png.
fn execute() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if matches!(args.as_slice(), [help] if help == "--help" || help == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let [addr, name, rest @ ..] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let (command, output) = match (name.as_str(), rest) {
        ("list", []) => (Command::List, None),
        ("find", [target]) => (
            Command::Find {
                target: target.clone(),
            },
            None,
        ),
        ("focus", []) => (Command::Focus, None),
        ("hit", [x, y]) => (
            Command::Hit {
                x: coordinate(x)?,
                y: coordinate(y)?,
            },
            None,
        ),
        ("click", [target]) => (
            Command::Click {
                target: target.clone(),
            },
            None,
        ),
        ("key", [key]) => (Command::Key { key: key.clone() }, None),
        ("text", [text]) => (Command::Text { text: text.clone() }, None),
        ("screenshot", [path]) => (Command::Screenshot, Some(path)),
        ("trace", [duration]) => (
            Command::Trace {
                duration_ms: duration_ms(duration)?,
            },
            None,
        ),
        _ => return Err(USAGE.into()),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let data = runtime.block_on(request(addr.parse()?, &command))?;
    if let Some(path) = output {
        std::fs::write(path, data)?;
    } else {
        let mut stdout = io::stdout().lock();
        stdout.write_all(&data)?;
        stdout.write_all(b"\n")?;
    }
    Ok(())
}

/// Parse a whole number of milliseconds or seconds. Example: "5s" -> 5000.
fn duration_ms(value: &str) -> Result<std::num::NonZeroU32, Box<dyn Error>> {
    let (digits, scale) = if let Some(digits) = value.strip_suffix("ms") {
        (digits, 1)
    } else if let Some(digits) = value.strip_suffix('s') {
        (digits, 1000)
    } else {
        return Err("trace duration requires ms or s, e.g. 500ms or 5s".into());
    };
    digits
        .parse::<u32>()?
        .checked_mul(scale)
        .and_then(std::num::NonZeroU32::new)
        .ok_or_else(|| "trace duration must be between 1 and 4294967295 milliseconds".into())
}

/// Parses a viewport coordinate. Example: "40.5" -> 40.5 logical points.
fn coordinate(arg: &str) -> Result<f32, Box<dyn Error>> {
    let point: f32 = arg.parse()?;
    if point.is_finite() {
        Ok(point)
    } else {
        Err("coordinates must be finite".into())
    }
}
