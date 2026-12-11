use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const CAP: usize = 20_000;
const EVICT_DOWN_TO_PERCENT: usize = 90;
const HEADER: &str = "# sokki history 2";

/// What the user committed, kept as an SKK personal dictionary keeps it. Okuri-nasi entries go
/// under the reading. Okuri-ari entries go under the stem's reading and the consonant of the
/// first okurigana kana. The store also keeps the bunsetsu ends of each reading the user
/// resegmented.
#[derive(Clone, Debug)]
pub struct History {
    nasi: HashMap<String, Vec<Learned>>,
    ari: HashMap<String, Vec<Learned>>,
    resegs: HashMap<String, Reseg>,
    count: usize,
    last_stamp: u64,
    cap: usize,
    /// The bunsetsu a format 1 file holds, oldest first, for the converter to learn again.
    legacy: Vec<Legacy>,
    /// Read from a format 1 file, which the first save keeps as a backup.
    from_v1: bool,
}

/// A bunsetsu that a format 1 file holds: a reading, the surface chosen for it, and the
/// bunsetsu before it, which is empty when the file kept none.
#[derive(Clone, Debug)]
pub(crate) struct Legacy {
    pub prev: String,
    pub reading: String,
    pub surface: String,
    pub stamp: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Learned {
    pub word: String,
    /// The surface of the bunsetsu it was committed after. Empty at the start of text.
    pub prev: String,
    pub okuri: Option<Okuri>,
    pub stamp: u64,
}

/// What an okuri-ari entry was typed with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Okuri {
    /// The first okurigana kana, as く of 書く.
    pub kana: char,
    /// The headword it was typed with. 書いた is kept under かk too, with the headword かi.
    pub head: String,
}

#[derive(Clone, Debug)]
struct Reseg {
    ends: Vec<usize>,
    stamp: u64,
}

impl Default for History {
    fn default() -> Self {
        History::with_cap(CAP)
    }
}

impl History {
    pub(crate) fn with_cap(cap: usize) -> Self {
        History {
            nasi: HashMap::new(),
            ari: HashMap::new(),
            resegs: HashMap::new(),
            count: 0,
            last_stamp: 0,
            cap,
            legacy: Vec::new(),
            from_v1: false,
        }
    }

    /// Reads `history.tsv`. A missing file is an empty history. Lines that do not parse are
    /// skipped, so a damaged file loses those entries rather than all learning. A format 1
    /// file's bunsetsu are kept for `take_legacy`.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(History::default()),
            Err(e) => return Err(e),
        };
        let mut history = History::default();
        let mut unigrams: Vec<Legacy> = Vec::new();
        let mut bigrams: Vec<Legacy> = Vec::new();
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let fields: Vec<String> = line.split('\t').map(unescape).collect();
            let stamp = fields.last().and_then(|f| f.parse::<u64>().ok());
            match (fields.first().map(String::as_str), fields.len(), stamp) {
                (Some("u"), 8, Some(stamp)) => unigrams.push(Legacy {
                    prev: String::new(),
                    reading: fields[1].clone(),
                    surface: fields[2].clone(),
                    stamp,
                }),
                (Some("b"), 6, Some(stamp)) => bigrams.push(Legacy {
                    prev: fields[1].clone(),
                    reading: fields[2].clone(),
                    surface: fields[3].clone(),
                    stamp,
                }),
                (Some("n"), 5, Some(stamp)) => {
                    history.put_nasi(&fields[1], &fields[2], &fields[3], stamp);
                }
                (Some("a"), 7, Some(stamp)) => {
                    let mut kana = fields[4].chars();
                    let (Some(first), None) = (kana.next(), kana.next()) else {
                        continue;
                    };
                    let okuri = Okuri {
                        kana: first,
                        head: fields[5].clone(),
                    };
                    history.put_ari(&fields[1], &fields[2], &fields[3], okuri, stamp);
                }
                (Some("r"), 4, Some(stamp)) => {
                    if let Some(ends) = parse_ends(&fields[1], &fields[2]) {
                        history.set_reseg(&fields[1], Some(ends), stamp);
                    }
                }
                _ => {}
            }
        }
        history.from_v1 = !unigrams.is_empty() || !bigrams.is_empty();
        // Format 1 kept the last use of a surface twice: once for the reading, and once more
        // with the bunsetsu before it, at the same time.
        let paired: HashSet<(u64, &str, &str)> = bigrams
            .iter()
            .map(|b| (b.stamp, b.reading.as_str(), b.surface.as_str()))
            .collect();
        unigrams.retain(|u| !paired.contains(&(u.stamp, u.reading.as_str(), u.surface.as_str())));
        let mut legacy = bigrams;
        legacy.append(&mut unigrams);
        legacy.sort_by_key(|l| l.stamp);
        history.legacy = legacy;
        Ok(history)
    }

    /// The bunsetsu a format 1 file holds, oldest first. They come out once.
    pub(crate) fn take_legacy(&mut self) -> Vec<Legacy> {
        std::mem::take(&mut self.legacy)
    }

    /// Writes atomically: a temporary file in the same directory, then a rename. A history read
    /// from a format 1 file first copies that file to `history.tsv.v1.bak`, unless a backup
    /// is already there.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if self.from_v1 {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(".v1.bak");
            let backup = path.with_file_name(name);
            if !backup.exists() && path.exists() {
                std::fs::copy(path, &backup)?;
            }
        }
        let mut lines: Vec<(u64, String)> = Vec::with_capacity(self.count);
        for (key, entries) in &self.nasi {
            for e in entries {
                let fields = ["n", key, &e.word, &e.prev, &e.stamp.to_string()];
                lines.push((e.stamp, join(&fields)));
            }
        }
        for (key, entries) in &self.ari {
            for e in entries {
                let Some(okuri) = &e.okuri else { continue };
                let kana = okuri.kana.to_string();
                let stamp = e.stamp.to_string();
                let fields = ["a", key, &e.word, &e.prev, &kana, &okuri.head, &stamp];
                lines.push((e.stamp, join(&fields)));
            }
        }
        for (reading, reseg) in &self.resegs {
            let ends: Vec<String> = reseg.ends.iter().map(usize::to_string).collect();
            let fields = ["r", reading, &ends.join(","), &reseg.stamp.to_string()];
            lines.push((reseg.stamp, join(&fields)));
        }
        lines.sort_unstable();
        let mut text = String::from(HEADER);
        text.push('\n');
        for (_, line) in lines {
            text.push_str(&line);
            text.push('\n');
        }
        write_atomic(path, text.as_bytes())
    }

    /// A stamp later than every stamp the history holds: the time in milliseconds, or one
    /// more than the last stamp when the clock is behind.
    pub(crate) fn next_stamp(&mut self) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        self.last_stamp = now.max(self.last_stamp + 1);
        self.last_stamp
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.nasi.is_empty() && self.ari.is_empty()
    }

    pub(crate) fn has_okuri_ari(&self) -> bool {
        !self.ari.is_empty()
    }

    pub(crate) fn nasi(&self, key: &str) -> &[Learned] {
        self.nasi.get(key).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn ari(&self, key: &str) -> &[Learned] {
        self.ari.get(key).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn reseg(&self, reading: &str) -> Option<&[usize]> {
        self.resegs.get(reading).map(|r| r.ends.as_slice())
    }

    pub(crate) fn put_nasi(&mut self, key: &str, word: &str, prev: &str, stamp: u64) {
        let learned = Learned {
            word: word.to_string(),
            prev: prev.to_string(),
            okuri: None,
            stamp,
        };
        self.put(Table::Nasi, key, learned);
    }

    pub(crate) fn put_ari(&mut self, key: &str, word: &str, prev: &str, okuri: Okuri, stamp: u64) {
        let learned = Learned {
            word: word.to_string(),
            prev: prev.to_string(),
            okuri: Some(okuri),
            stamp,
        };
        self.put(Table::Ari, key, learned);
    }

    /// Keeps `learned` under `key` as the newest entry of its kind: one entry per word,
    /// bunsetsu before, and okurigana typed.
    fn put(&mut self, table: Table, key: &str, learned: Learned) {
        self.last_stamp = self.last_stamp.max(learned.stamp);
        let map = match table {
            Table::Nasi => &mut self.nasi,
            Table::Ari => &mut self.ari,
        };
        let entries = map.entry(key.to_string()).or_default();
        let before = entries.len();
        entries.retain(|e| {
            !(e.word == learned.word && e.prev == learned.prev && e.okuri == learned.okuri)
        });
        self.count -= before - entries.len();
        entries.push(learned);
        self.count += 1;
        self.evict();
    }

    /// Keeps `ends` as the bunsetsu ends of `reading`, or forgets them with `None`.
    pub(crate) fn set_reseg(&mut self, reading: &str, ends: Option<Vec<usize>>, stamp: u64) {
        self.last_stamp = self.last_stamp.max(stamp);
        let old = match ends {
            Some(ends) => self
                .resegs
                .insert(reading.to_string(), Reseg { ends, stamp }),
            None => self.resegs.remove(reading),
        };
        self.count = self.count + usize::from(self.resegs.contains_key(reading))
            - usize::from(old.is_some());
        self.evict();
    }

    fn evict(&mut self) {
        if self.count <= self.cap {
            return;
        }
        let mut stamps: Vec<u64> = self
            .nasi
            .values()
            .chain(self.ari.values())
            .flatten()
            .map(|e| e.stamp)
            .chain(self.resegs.values().map(|r| r.stamp))
            .collect();
        let drop = self.count - self.cap * EVICT_DOWN_TO_PERCENT / 100;
        let newest_dropped = *stamps.select_nth_unstable(drop - 1).1;
        for map in [&mut self.nasi, &mut self.ari] {
            map.retain(|_, entries| {
                entries.retain(|e| e.stamp > newest_dropped);
                !entries.is_empty()
            });
        }
        self.resegs.retain(|_, r| r.stamp > newest_dropped);
        self.count = self
            .nasi
            .values()
            .chain(self.ari.values())
            .map(Vec::len)
            .sum::<usize>()
            + self.resegs.len();
    }
}

#[derive(Clone, Copy)]
enum Table {
    Nasi,
    Ari,
}

/// Bunsetsu ends of `reading` as `history.tsv` writes them: char offsets, ascending, comma
/// separated, the last at the end of the reading.
fn parse_ends(reading: &str, text: &str) -> Option<Vec<usize>> {
    let ends: Vec<usize> = text
        .split(',')
        .map(|n| n.parse().ok())
        .collect::<Option<_>>()?;
    let ascending = ends.first().is_some_and(|&e| e > 0) && ends.is_sorted_by(|a, b| a < b);
    (ascending && ends.last() == Some(&reading.chars().count())).then_some(ends)
}

fn join(fields: &[&str]) -> String {
    let escaped: Vec<String> = fields.iter().map(|f| escape(f)).collect();
    escaped.join("\t")
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = dir.join(name);
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}
