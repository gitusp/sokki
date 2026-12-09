mod dict_cmd;
mod input_cmd;

use std::process::ExitCode;

const USAGE: &str = "usage:
  sokki dict build [--mozc <dir>]   download Mozc data and write system.dict
  sokki eval <evaluation.tsv>       score conversions against Mozc's evaluation set
  sokki convert <reading>           print the segments and candidates for a reading
  sokki keys <notation>             feed keys to a session and print commits and the view
  sokki repl                        type into a session in the terminal";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("dict") => dict_cmd::dict(&args[1..]),
        Some("eval") => dict_cmd::eval(&args[1..]),
        Some("convert") => dict_cmd::convert(&args[1..]),
        Some("keys") => input_cmd::keys(&args[1..]),
        Some("repl") => input_cmd::repl(&args[1..]),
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
