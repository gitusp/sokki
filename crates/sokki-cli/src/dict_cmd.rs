use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sokki_core::dict::{self, Source, SystemDict};
use sokki_core::{Converter, History, Left, Paths, Request, Segment, UserDict};

use crate::{paths, take_option, take_switch};

const MOZC_COMMIT: &str = "2b9916deb8204f121a91e6ddad7bf88f0567d706";
const SKK_DICT_COMMIT: &str = "0a164e6b990c5eb5b59eb7d8789f08865dc2f644";
const SKK_JISYO: &str = "SKK-JISYO.L.json";
const DICTIONARIES: usize = 10;
const FILES: [(&str, &str); 14] = [
    ("dictionary_oss", "id.def"),
    ("dictionary_oss", "connection_single_column.txt"),
    ("dictionary_oss", "dictionary00.txt"),
    ("dictionary_oss", "dictionary01.txt"),
    ("dictionary_oss", "dictionary02.txt"),
    ("dictionary_oss", "dictionary03.txt"),
    ("dictionary_oss", "dictionary04.txt"),
    ("dictionary_oss", "dictionary05.txt"),
    ("dictionary_oss", "dictionary06.txt"),
    ("dictionary_oss", "dictionary07.txt"),
    ("dictionary_oss", "dictionary08.txt"),
    ("dictionary_oss", "dictionary09.txt"),
    ("rules", "segmenter.def"),
    ("rules", "boundary.def"),
];

fn io_error(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

pub fn dict(mut args: Vec<String>) -> Result<(), String> {
    let paths = paths(&mut args)?;
    let mozc = take_option(&mut args, "--mozc")?;
    match args.as_slice() {
        [cmd] if cmd == "build" => {}
        [cmd] if cmd == "check" && mozc.is_none() => {
            open_dict(&paths)?
                .verify()
                .map_err(dict_error(&paths.system_dict()))?;
            println!("{}: ok", paths.system_dict().display());
            return Ok(());
        }
        _ => {
            return Err("usage: sokki dict build [--mozc <dir>] [--data-dir <dir>]
       sokki dict check [--data-dir <dir>]"
                .into());
        }
    }
    let dir = match mozc {
        Some(dir) => PathBuf::from(dir),
        None => download(&paths.cache_dir.join(format!("mozc-{MOZC_COMMIT}")))?,
    };
    let skk = fetch(
        &format!(
            "https://raw.githubusercontent.com/skk-dev/dict/{SKK_DICT_COMMIT}/json/{SKK_JISYO}"
        ),
        &paths.cache_dir.join(format!("skk-dict-{SKK_DICT_COMMIT}")),
        SKK_JISYO,
    )?;

    let started = Instant::now();
    let src = read_source(&dir, &skk)?;
    let out = paths.system_dict();
    std::fs::create_dir_all(&paths.data_dir).map_err(io_error(&paths.data_dir))?;
    let tmp = out.with_extension(format!("dict.{}.tmp", std::process::id()));
    let write = || -> Result<dict::BuildStats, String> {
        let mut w = BufWriter::new(File::create(&tmp).map_err(io_error(&tmp))?);
        let stats = dict::build(&src, &mut w).map_err(|e| e.to_string())?;
        let file = w.into_inner().map_err(|e| io_error(&tmp)(e.into_error()))?;
        file.sync_all().map_err(io_error(&tmp))?;
        std::fs::rename(&tmp, &out).map_err(io_error(&out))?;
        Ok(stats)
    };
    let stats = write().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    let size = std::fs::metadata(&out).map_err(io_error(&out))?.len();
    println!(
        "wrote {}: {} entries, {} readings, {} POS ids, {} SKK-JISYO.L keys, {:.1} MB, in {:.2} s",
        out.display(),
        stats.entries,
        stats.readings,
        stats.pos_ids,
        stats.skk_keys,
        size as f64 / 1e6,
        started.elapsed().as_secs_f64(),
    );
    Ok(())
}

fn download(dir: &Path) -> Result<PathBuf, String> {
    for (sub, name) in FILES {
        let url = format!(
            "https://raw.githubusercontent.com/google/mozc/{MOZC_COMMIT}/src/data/{sub}/{name}"
        );
        fetch(&url, dir, name)?;
    }
    Ok(dir.to_path_buf())
}

fn fetch(url: &str, dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = dir.join(name);
    if path.exists() {
        return Ok(path);
    }
    std::fs::create_dir_all(dir).map_err(io_error(dir))?;
    eprintln!("downloading {url}");
    let mut response = ureq::get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    let mut file = File::create(&part).map_err(io_error(&part))?;
    std::io::copy(&mut response.body_mut().as_reader(), &mut file)
        .map_err(|e| format!("{url}: {e}"))?;
    file.sync_all().map_err(io_error(&part))?;
    std::fs::rename(&part, &path).map_err(io_error(&path))?;
    Ok(path)
}

fn read_source(dir: &Path, skk_jisyo: &Path) -> Result<Source, String> {
    let read = |sub: &str, name: &str| {
        let flat = dir.join(name);
        let path = if flat.exists() {
            flat
        } else {
            dir.join("src/data").join(sub).join(name)
        };
        std::fs::read_to_string(&path).map_err(io_error(&path))
    };
    let mut dictionaries = Vec::with_capacity(DICTIONARIES);
    for k in 0..DICTIONARIES {
        dictionaries.push(read("dictionary_oss", &format!("dictionary{k:02}.txt"))?);
    }
    Ok(Source {
        id_def: read("dictionary_oss", "id.def")?,
        connection_single_column: read("dictionary_oss", "connection_single_column.txt")?,
        dictionaries,
        segmenter_def: read("rules", "segmenter.def")?,
        boundary_def: read("rules", "boundary.def")?,
        skk_jisyo: std::fs::read_to_string(skk_jisyo).map_err(io_error(skk_jisyo))?,
    })
}

fn dict_error(path: &Path) -> impl Fn(dict::DictError) -> String + '_ {
    move |e| format!("{}: {e}. {}", path.display(), e.remedy())
}

fn open_dict(paths: &Paths) -> Result<SystemDict, String> {
    let path = paths.system_dict();
    SystemDict::open(&path).map_err(dict_error(&path))
}

fn convert_from_start(converter: &Converter, reading: &str) -> Vec<Segment> {
    converter.convert(&Request {
        reading,
        from: 0,
        first_end: None,
        okuri: None,
        left: Left { text: "", rid: 0 },
    })
}

fn fault_in_dictionary(converter: &Converter, rows: &[(&str, &str)]) {
    for (input, _) in rows {
        convert_from_start(converter, input);
    }
}

fn top_surface(segments: &[Segment]) -> String {
    segments
        .iter()
        .map(|s| s.candidates[0].surface.as_str())
        .collect()
}

pub fn convert(mut args: Vec<String>) -> Result<(), String> {
    let paths = paths(&mut args)?;
    let [reading] = &args[..] else {
        return Err("usage: sokki convert [--data-dir <dir>] <reading>".into());
    };
    let history_path = paths.history_file();
    let history = History::load(&history_path).map_err(io_error(&history_path))?;
    let user_dict_path = paths.user_dict();
    let user_dict = UserDict::load(&user_dict_path).map_err(io_error(&user_dict_path))?;
    let converter = Converter::new(open_dict(&paths)?, history, user_dict, None);
    let segments = convert_from_start(&converter, reading);
    println!("{}", top_surface(&segments));
    let chars: Vec<char> = reading.chars().collect();
    for segment in &segments {
        let kana: String = chars[segment.start..segment.end].iter().collect();
        let candidates: Vec<&str> = segment
            .candidates
            .iter()
            .take(10)
            .map(|c| c.surface.as_str())
            .collect();
        println!("  {kana}: {}", candidates.join(" "));
    }
    Ok(())
}

pub fn eval(mut args: Vec<String>) -> Result<(), String> {
    let paths = paths(&mut args)?;
    let all = take_switch(&mut args, "--all");
    let [tsv] = &args[..] else {
        return Err("usage: sokki eval [--all] [--data-dir <dir>] <evaluation.tsv>".into());
    };
    let text = std::fs::read_to_string(tsv).map_err(io_error(Path::new(tsv)))?;
    let rows: Vec<(&str, &str)> = text
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|f| f.len() >= 5 && f[0] == "OK:" && f[3] == "Conversion Expected")
        .map(|f| (f[1], f[4]))
        .collect();
    if rows.is_empty() {
        return Err(format!("{tsv}: no `OK:` rows with `Conversion Expected`"));
    }

    let started = Instant::now();
    let dict = open_dict(&paths)?;
    let load = started.elapsed();
    let converter = Converter::new(dict, History::default(), UserDict::default(), None);
    fault_in_dictionary(&converter, &rows);
    let mut times = Vec::with_capacity(rows.len());
    let mut failures = Vec::new();
    for (input, expected) in &rows {
        let started = Instant::now();
        let segments = convert_from_start(&converter, input);
        times.push(started.elapsed());
        let got = top_surface(&segments);
        if got != *expected {
            let shown: Vec<&str> = segments
                .iter()
                .map(|s| s.candidates[0].surface.as_str())
                .collect();
            failures.push((input, expected, shown.join("|")));
        }
    }
    times.sort();
    let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    let passed = rows.len() - failures.len();
    println!(
        "{passed}/{} passed ({:.1}%)",
        rows.len(),
        100.0 * passed as f64 / rows.len() as f64
    );
    println!(
        "dictionary load {:.0} us; convert p50 {:.0} us, p99 {:.0} us, max {:.0} us over {} inputs",
        us(load),
        us(at(0.5)),
        us(at(0.99)),
        us(*times.last().unwrap()),
        times.len(),
    );
    let shown = if all { failures.len() } else { 20 };
    if !failures.is_empty() {
        println!("failures (input, expected, got with bunsetsu marked):");
    }
    let mut out = std::io::stdout().lock();
    for (input, expected, got) in failures.iter().take(shown) {
        writeln!(out, "  {input}\t{expected}\t{got}").map_err(|e| e.to_string())?;
    }
    Ok(())
}
