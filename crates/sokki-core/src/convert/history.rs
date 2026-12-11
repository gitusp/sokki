use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::dict::{lock, write_atomic};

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
    legacy: Vec<Legacy>,
    from_v1: bool,
    changes: Vec<Change>,
}

#[derive(Clone, Debug)]
enum Change {
    Learn {
        lesson: Lesson,
        prev: String,
        stamp: u64,
    },
    Forget(Lesson),
    Reseg {
        reading: String,
        ends: Option<Vec<usize>>,
        stamp: u64,
    },
}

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
    pub prev: String,
    pub okuri: Option<Okuri>,
    pub stamp: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Okuri {
    /// The first okurigana kana, as く of 書く.
    pub kana: char,
    /// The headword it was typed with. 書いた is kept under かk too, with the headword かi.
    pub head: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lesson {
    pub key: String,
    pub word: String,
    pub okuri: Option<Okuri>,
}

impl Lesson {
    fn is(&self, learned: &Learned) -> bool {
        learned.word == self.word && learned.okuri == self.okuri
    }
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
            changes: Vec::new(),
        }
    }

    /// Reads `history.tsv`. A missing file is an empty history. Lines that do not parse are
    /// skipped, so a damaged file loses those entries rather than all learning.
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
                    let lesson = Lesson {
                        key: fields[1].clone(),
                        word: fields[2].clone(),
                        okuri: None,
                    };
                    history.apply(Change::Learn {
                        lesson,
                        prev: fields[3].clone(),
                        stamp,
                    });
                }
                (Some("a"), 7, Some(stamp)) => {
                    let mut kana = fields[4].chars();
                    let (Some(first), None) = (kana.next(), kana.next()) else {
                        continue;
                    };
                    let lesson = Lesson {
                        key: fields[1].clone(),
                        word: fields[2].clone(),
                        okuri: Some(Okuri {
                            kana: first,
                            head: fields[5].clone(),
                        }),
                    };
                    history.apply(Change::Learn {
                        lesson,
                        prev: fields[3].clone(),
                        stamp,
                    });
                }
                (Some("r"), 4, Some(stamp)) => {
                    if let Some(ends) = parse_ends(&fields[1], &fields[2]) {
                        history.apply(Change::Reseg {
                            reading: fields[1].clone(),
                            ends: Some(ends),
                            stamp,
                        });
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

    pub(crate) fn take_legacy(&mut self) -> Vec<Legacy> {
        std::mem::take(&mut self.legacy)
    }

    /// Writes `history.tsv` as it is on disk now, with what this history learned, forgot and
    /// resegmented since it was read or last saved applied in order. What another process saved
    /// stays, and this history holds it from then on. A lock on `history.tsv.lock` keeps other
    /// saves out from the read to the write. The write is atomic: a temporary file in the same
    /// directory, then a rename. A format 1 file is first copied to `history.tsv.v1.bak`,
    /// unless a backup is already there.
    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        let _lock = lock(path)?;
        let mut history = History::load(path)?;
        if history.from_v1 {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(".v1.bak");
            let backup = path.with_file_name(name);
            if !backup.exists() {
                std::fs::copy(path, &backup)?;
            }
        }
        history.cap = self.cap;
        for change in &self.changes {
            history.apply(change.clone());
        }
        history.write(path)?;
        history.last_stamp = history.last_stamp.max(self.last_stamp);
        history.legacy.clear();
        *self = history;
        Ok(())
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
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

    pub(crate) fn learn(&mut self, lesson: Lesson, prev: &str, stamp: u64) {
        self.record(Change::Learn {
            lesson,
            prev: prev.to_string(),
            stamp,
        });
    }

    pub(crate) fn knows(&self, lesson: &Lesson) -> bool {
        let entries = match lesson.okuri {
            Some(_) => self.ari(&lesson.key),
            None => self.nasi(&lesson.key),
        };
        entries.iter().any(|e| lesson.is(e))
    }

    pub(crate) fn forget(&mut self, lesson: &Lesson) {
        self.record(Change::Forget(lesson.clone()));
    }

    pub(crate) fn set_reseg(&mut self, reading: &str, ends: Option<Vec<usize>>, stamp: u64) {
        self.record(Change::Reseg {
            reading: reading.to_string(),
            ends,
            stamp,
        });
    }

    fn record(&mut self, change: Change) {
        self.apply(change.clone());
        self.changes.push(change);
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::Learn {
                lesson,
                prev,
                stamp,
            } => {
                self.last_stamp = self.last_stamp.max(stamp);
                let Lesson { key, word, okuri } = lesson;
                let learned = Learned {
                    word,
                    prev,
                    okuri,
                    stamp,
                };
                let map = self.table(learned.okuri.is_some());
                let entries = map.entry(key).or_default();
                let before = entries.len();
                entries.retain(|e| {
                    !(e.word == learned.word && e.prev == learned.prev && e.okuri == learned.okuri)
                });
                let dropped = before - entries.len();
                entries.push(learned);
                self.count = self.count + 1 - dropped;
            }
            Change::Forget(lesson) => {
                let map = self.table(lesson.okuri.is_some());
                let Some(entries) = map.get_mut(&lesson.key) else {
                    return;
                };
                let before = entries.len();
                entries.retain(|e| !lesson.is(e));
                let dropped = before - entries.len();
                if entries.is_empty() {
                    map.remove(&lesson.key);
                }
                self.count -= dropped;
            }
            Change::Reseg {
                reading,
                ends,
                stamp,
            } => {
                self.last_stamp = self.last_stamp.max(stamp);
                let old = match ends {
                    Some(ends) => self.resegs.insert(reading.clone(), Reseg { ends, stamp }),
                    None => self.resegs.remove(&reading),
                };
                self.count = self.count + usize::from(self.resegs.contains_key(&reading))
                    - usize::from(old.is_some());
            }
        }
        self.evict();
    }

    fn table(&mut self, okuri_ari: bool) -> &mut HashMap<String, Vec<Learned>> {
        if okuri_ari {
            &mut self.ari
        } else {
            &mut self.nasi
        }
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
