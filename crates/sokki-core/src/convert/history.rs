use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::Candidate;
use crate::dict::PosId;

/// Most learned pairs, and separately most learned bigrams, kept. Past this the oldest go.
const CAP: usize = 20_000;
const HEADER: &str = "# sokki history 1";

/// The learning history: which surface the user chose for a reading, and after which bunsetsu.
#[derive(Clone, Debug)]
pub struct History {
    /// By reading.
    unigrams: HashMap<String, Vec<Unigram>>,
    /// By reading.
    bigrams: HashMap<String, Vec<Bigram>>,
    unigram_count: usize,
    bigram_count: usize,
    /// Longest learned reading, in chars, so the lattice knows how far to look.
    max_reading_chars: usize,
    /// Milliseconds since the epoch of the latest use. Every use gets a later time than the
    /// last, so recency is a strict order even within one millisecond.
    clock: u64,
    cap: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Unigram {
    pub surface: String,
    pub lid: PosId,
    pub rid: PosId,
    /// The bunsetsu's cost before learning: word costs plus the connections inside it.
    pub cost: i32,
    pub count: u32,
    pub last_used: u64,
}

#[derive(Clone, Debug)]
struct Bigram {
    /// Surface of the bunsetsu before this one.
    prev: String,
    surface: String,
    count: u32,
    last_used: u64,
}

impl Default for History {
    fn default() -> Self {
        History::with_cap(CAP)
    }
}

impl History {
    pub(crate) fn with_cap(cap: usize) -> Self {
        History {
            unigrams: HashMap::new(),
            bigrams: HashMap::new(),
            unigram_count: 0,
            bigram_count: 0,
            max_reading_chars: 0,
            clock: 0,
            cap,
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
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let fields: Vec<String> = line.split('\t').map(unescape).collect();
            let num = |i: usize| fields.get(i).and_then(|f| f.parse::<u64>().ok());
            match (fields.first().map(String::as_str), fields.len()) {
                (Some("u"), 8) => {
                    let (Some(lid), Some(rid), Some(cost), Some(count), Some(last_used)) = (
                        num(3).and_then(|n| PosId::try_from(n).ok()),
                        num(4).and_then(|n| PosId::try_from(n).ok()),
                        fields[5].parse::<i32>().ok(),
                        num(6).and_then(|n| u32::try_from(n).ok()),
                        num(7),
                    ) else {
                        continue;
                    };
                    history.insert_unigram(
                        &fields[1],
                        Unigram {
                            surface: fields[2].clone(),
                            lid,
                            rid,
                            cost,
                            count,
                            last_used,
                        },
                    );
                }
                (Some("b"), 6) => {
                    let (Some(count), Some(last_used)) =
                        (num(4).and_then(|n| u32::try_from(n).ok()), num(5))
                    else {
                        continue;
                    };
                    history.insert_bigram(
                        &fields[2],
                        Bigram {
                            prev: fields[1].clone(),
                            surface: fields[3].clone(),
                            count,
                            last_used,
                        },
                    );
                }
                _ => {}
            }
        }
        history.evict();
        Ok(history)
    }

    /// Writes atomically: a temporary file in the same directory, then a rename.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut text = String::from(HEADER);
        text.push('\n');
        let mut unigrams: Vec<_> = self
            .unigrams
            .iter()
            .flat_map(|(r, us)| us.iter().map(move |u| (r, u)))
            .collect();
        unigrams.sort_by_key(|(_, u)| u.last_used);
        for (reading, u) in unigrams {
            let fields = [
                "u",
                &escape(reading),
                &escape(&u.surface),
                &u.lid.to_string(),
                &u.rid.to_string(),
                &u.cost.to_string(),
                &u.count.to_string(),
                &u.last_used.to_string(),
            ];
            text.push_str(&fields.join("\t"));
            text.push('\n');
        }
        let mut bigrams: Vec<_> = self
            .bigrams
            .iter()
            .flat_map(|(r, bs)| bs.iter().map(move |b| (r, b)))
            .collect();
        bigrams.sort_by_key(|(_, b)| b.last_used);
        for (reading, b) in bigrams {
            let fields = [
                "b",
                &escape(&b.prev),
                &escape(reading),
                &escape(&b.surface),
                &b.count.to_string(),
                &b.last_used.to_string(),
            ];
            text.push_str(&fields.join("\t"));
            text.push('\n');
        }
        write_atomic(path, text.as_bytes())
    }

    /// Learns that the user chose `chosen` for `reading` right after a bunsetsu shown as `prev`.
    pub(crate) fn record(&mut self, prev: &str, reading: &str, chosen: &Candidate) {
        let now = self.tick();
        let found = self
            .unigrams
            .get_mut(reading)
            .and_then(|us| us.iter_mut().find(|u| u.surface == chosen.surface));
        match found {
            Some(u) => {
                u.count += 1;
                u.last_used = now;
            }
            None => self.insert_unigram(
                reading,
                Unigram {
                    surface: chosen.surface.clone(),
                    lid: chosen.lid,
                    rid: chosen.rid,
                    cost: chosen.cost,
                    count: 1,
                    last_used: now,
                },
            ),
        }
        if !prev.is_empty() {
            let found = self.bigrams.get_mut(reading).and_then(|bs| {
                bs.iter_mut()
                    .find(|b| b.prev == prev && b.surface == chosen.surface)
            });
            match found {
                Some(b) => {
                    b.count += 1;
                    b.last_used = now;
                }
                None => self.insert_bigram(
                    reading,
                    Bigram {
                        prev: prev.to_string(),
                        surface: chosen.surface.clone(),
                        count: 1,
                        last_used: now,
                    },
                ),
            }
        }
        self.evict();
    }

    /// Learned pairs for exactly this reading.
    pub(crate) fn unigrams(&self, reading: &str) -> &[Unigram] {
        self.unigrams.get(reading).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn unigram_used(&self, reading: &str, surface: &str) -> Option<u64> {
        self.unigrams(reading)
            .iter()
            .find(|u| u.surface == surface)
            .map(|u| u.last_used)
    }

    pub(crate) fn bigram_used(&self, prev: &str, reading: &str, surface: &str) -> Option<u64> {
        self.bigrams
            .get(reading)?
            .iter()
            .find(|b| b.prev == prev && b.surface == surface)
            .map(|b| b.last_used)
    }

    pub(crate) fn max_reading_chars(&self) -> usize {
        self.max_reading_chars
    }

    fn tick(&mut self) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        self.clock = now.max(self.clock + 1);
        self.clock
    }

    fn insert_unigram(&mut self, reading: &str, u: Unigram) {
        self.clock = self.clock.max(u.last_used);
        self.max_reading_chars = self.max_reading_chars.max(reading.chars().count());
        self.unigrams
            .entry(reading.to_string())
            .or_default()
            .push(u);
        self.unigram_count += 1;
    }

    fn insert_bigram(&mut self, reading: &str, b: Bigram) {
        self.clock = self.clock.max(b.last_used);
        self.bigrams.entry(reading.to_string()).or_default().push(b);
        self.bigram_count += 1;
    }

    fn evict(&mut self) {
        self.unigram_count = evict_oldest(&mut self.unigrams, self.unigram_count, self.cap, |u| {
            u.last_used
        });
        self.bigram_count = evict_oldest(&mut self.bigrams, self.bigram_count, self.cap, |b| {
            b.last_used
        });
    }
}

/// Past `cap` items, drops the oldest down to nine tenths of `cap`, so eviction runs once per
/// many inserts. Returns the new item count.
fn evict_oldest<T>(
    map: &mut HashMap<String, Vec<T>>,
    count: usize,
    cap: usize,
    last_used: impl Fn(&T) -> u64,
) -> usize {
    if count <= cap {
        return count;
    }
    let mut times: Vec<u64> = map.values().flatten().map(&last_used).collect();
    let drop = count - cap * 9 / 10;
    let newest_dropped = *times.select_nth_unstable(drop - 1).1;
    map.retain(|_, items| {
        items.retain(|t| last_used(t) > newest_dropped);
        !items.is_empty()
    });
    map.values().map(Vec::len).sum()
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
