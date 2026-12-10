mod dict_cmd;
mod input_cmd;

use std::process::ExitCode;

use sokki_core::Paths;

const USAGE: &str = "usage:
  sokki dict build [--mozc <dir>]   download Mozc data and SKK-JISYO.L, write system.dict
  sokki dict check                  check that this sokki can read system.dict
  sokki eval <evaluation.tsv>       score conversions against Mozc's evaluation set
  sokki convert <reading>           print the segments and candidates for a reading
  sokki keys <notation>             feed keys to a session and print commits and the view
  sokki repl                        type into a session in the terminal

convert and keys take --before <text> and --after <text>: the text on either side of the
caret, as a text field would give it.
Every command takes --data-dir <dir> to read system.dict and history.tsv from <dir>
instead of $XDG_DATA_HOME/sokki.";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let command = if args.is_empty() {
        String::new()
    } else {
        args.remove(0)
    };
    let result = match command.as_str() {
        "dict" => dict_cmd::dict(args),
        "eval" => dict_cmd::eval(args),
        "convert" => dict_cmd::convert(args),
        "keys" => input_cmd::keys(args),
        "repl" => input_cmd::repl(args),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// Removes `<name> <value>` from `args` and returns the value.
fn take_option(args: &mut Vec<String>, name: &str) -> Result<Option<String>, String> {
    let Some(at) = args.iter().position(|a| a == name) else {
        return Ok(None);
    };
    if at + 1 == args.len() {
        return Err(format!("{name} needs a value"));
    }
    let value = args.remove(at + 1);
    args.remove(at);
    Ok(Some(value))
}

/// Removes `name` from `args` and says whether it was there.
fn take_switch(args: &mut Vec<String>, name: &str) -> bool {
    let at = args.iter().position(|a| a == name);
    at.map(|at| args.remove(at)).is_some()
}

/// The XDG paths, with the data directory replaced by `--data-dir <dir>` from `args`.
fn paths(args: &mut Vec<String>) -> Result<Paths, String> {
    let mut paths = Paths::from_env().map_err(|e| e.to_string())?;
    if let Some(dir) = take_option(args, "--data-dir")? {
        paths.data_dir = dir.into();
    }
    Ok(paths)
}
