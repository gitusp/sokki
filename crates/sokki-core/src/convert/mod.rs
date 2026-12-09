mod history;
mod lattice;
mod nbest;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

pub use history::History;

use std::cmp::Reverse;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::dict::{PosId, SystemDict};
use lattice::{Input, Lattice, Node, char_starts};

/// `commit` writes the history when at least this long has passed since the last write.
const SAVE_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub surface: String,
    /// Left id of the first word, used to connect from the previous bunsetsu.
    pub lid: PosId,
    /// Right id of the last word, used to connect to the next bunsetsu.
    pub rid: PosId,
    /// Word costs plus the connections inside the bunsetsu, before learning discounts.
    pub cost: i32,
}

/// One bunsetsu of a conversion. `start..end` are char offsets into the reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub start: usize,
    pub end: usize,
    /// Best first. Never empty: the hiragana and katakana forms of the reading are always present.
    pub candidates: Vec<Candidate>,
}

/// What precedes the text being converted: the last bunsetsu's surface and right id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left<'a> {
    pub text: &'a str,
    pub rid: PosId,
}

/// Committed text to the left of the cursor, as the converter understands it. Owned by a session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    bunsetsu: String,
    rid: PosId,
}

impl Context {
    pub fn left(&self) -> Left<'_> {
        Left {
            text: &self.bunsetsu,
            rid: self.rid,
        }
    }

    /// Forgets the left context, as after a focus change or a cursor jump.
    pub fn reset(&mut self) {
        *self = Context::default();
    }
}

impl Candidate {
    pub fn as_left(&self) -> Left<'_> {
        Left {
            text: &self.surface,
            rid: self.rid,
        }
    }
}

pub struct Request<'a> {
    /// The whole reading in hiragana.
    pub reading: &'a str,
    /// Char offset where this conversion starts. Segments before it are kept by the caller.
    pub from: usize,
    /// When set, the first returned segment spans exactly `from..first_end`.
    pub first_end: Option<usize>,
    /// Char offset where SKK okurigana starts. The word covering it must keep the okurigana as kana.
    pub okuri: Option<usize>,
    pub left: Left<'a>,
}

pub struct Converter {
    dict: SystemDict,
    learning: Mutex<Learning>,
    history_path: Option<PathBuf>,
}

struct Learning {
    history: History,
    last_save: Instant,
}

impl Converter {
    pub fn new(dict: SystemDict, history: History, history_path: Option<PathBuf>) -> Self {
        Converter {
            dict,
            learning: Mutex::new(Learning {
                history,
                last_save: Instant::now(),
            }),
            history_path,
        }
    }

    pub fn dict(&self) -> &SystemDict {
        &self.dict
    }

    fn learning(&self) -> MutexGuard<'_, Learning> {
        self.learning.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Segments `reading[from..]` into bunsetsu and ranks candidates for each one, using the left
    /// context, the neighbouring bunsetsu, and the learning history.
    pub fn convert(&self, req: &Request) -> Vec<Segment> {
        let learning = self.learning();
        let history = &learning.history;
        let at = char_starts(req.reading);
        let len = at.len() - 1;
        if req.from >= len {
            return Vec::new();
        }
        let first_end = req.first_end.filter(|&e| e > req.from && e <= len);
        let input = Input {
            reading: req.reading,
            text: req.reading,
            from: req.from,
            left_text: req.left.text,
        };
        let solve = |okuri: Option<usize>| {
            let lat = Lattice::build(&self.dict, history, &input, |node| {
                let crosses = |at: usize| node.start < at && at < node.end;
                first_end.is_none_or(|e| !crosses(e))
                    && okuri.is_none_or(|o| keeps_okuri(node, o, len, &req.reading[at[o]..]))
            });
            let path = lat.best_path(&self.dict, req.left.rid)?;
            Some((lat, path))
        };
        let okuri = req.okuri.filter(|&o| o > req.from && o < len);
        let (lat, path) = solve(okuri)
            .or_else(|| solve(None))
            .expect("unknown nodes leave no position without a path");

        let mut bunsetsu: Vec<Vec<usize>> = vec![Vec::new()];
        for (i, &k) in path.iter().enumerate() {
            let node = &lat.nodes[k];
            let cut = i > 0
                && match first_end {
                    Some(e) if node.start <= e => node.start == e,
                    _ => self.dict.is_boundary(lat.nodes[path[i - 1]].rid, node.lid),
                };
            if cut {
                bunsetsu.push(Vec::new());
            }
            bunsetsu.last_mut().unwrap().push(k);
        }

        let mut segments: Vec<Segment> = Vec::with_capacity(bunsetsu.len());
        for (i, ks) in bunsetsu.iter().enumerate() {
            let (start, end) = (lat.nodes[ks[0]].start, lat.nodes[*ks.last().unwrap()].end);
            let left = match segments.last() {
                Some(prev) => prev.candidates[0].as_left(),
                None => req.left,
            };
            let span = nbest::Span {
                start,
                end,
                left_rid: left.rid,
                right_lid: bunsetsu.get(i + 1).map_or(0, |next| lat.nodes[next[0]].lid),
                strict: !(i == 0 && first_end.is_some()),
            };
            let mut candidates = nbest::candidates(&lat, &self.dict, &span);
            let reading = &req.reading[at[start]..at[end]];
            add_kana(&mut candidates, reading, self.dict.unknown_id());
            candidates.sort_by_cached_key(|c| {
                match (
                    history.bigram_used(left.text, reading, &c.surface),
                    history.unigram_used(reading, &c.surface),
                ) {
                    (Some(used), _) => (0, Reverse(used)),
                    (None, Some(used)) => (1, Reverse(used)),
                    (None, None) => (2, Reverse(0)),
                }
            });
            segments.push(Segment {
                start,
                end,
                candidates,
            });
        }
        segments
    }

    /// Learns the chosen candidates and advances `ctx` past them.
    /// Each pair is a segment's reading and the candidate the user committed for it.
    pub fn commit(&self, ctx: &mut Context, chosen: &[(&str, &Candidate)]) {
        let mut learning = self.learning();
        for (reading, candidate) in chosen {
            learning.history.record(&ctx.bunsetsu, reading, candidate);
            ctx.bunsetsu.clone_from(&candidate.surface);
            ctx.rid = candidate.rid;
        }
        let Some(path) = &self.history_path else {
            return;
        };
        if learning.last_save.elapsed() >= SAVE_INTERVAL {
            learning.last_save = Instant::now();
            // A failed write is retried at the next interval, and `save_history` reports it.
            let _ = learning.history.save(path);
        }
    }

    /// Advances `ctx` past text the user typed without converting, such as kana or ASCII.
    ///
    /// Kana is analyzed with nodes whose surface is the kana itself. If it joins the previous
    /// bunsetsu (no boundary between them), it is appended to it, as `を` after `絵` gives
    /// `絵を`. Otherwise its last bunsetsu replaces the context. Other text becomes the context
    /// with right id 0, like the start of input.
    pub fn commit_direct(&self, ctx: &mut Context, text: &str) {
        if text.is_empty() {
            return;
        }
        if !text.chars().all(is_kana) {
            ctx.bunsetsu = text.to_string();
            ctx.rid = 0;
            return;
        }
        let reading = to_hiragana(text);
        let text_at = char_starts(text);
        let input = Input {
            reading: &reading,
            text,
            from: 0,
            left_text: &ctx.bunsetsu,
        };
        let learning = self.learning();
        let lat = Lattice::build(&self.dict, &learning.history, &input, |node| {
            node.surface == text[text_at[node.start]..text_at[node.end]]
        });
        let path = lat
            .best_path(&self.dict, ctx.rid)
            .expect("unknown nodes leave no position without a path");
        let nodes = &lat.nodes;
        let mut joins =
            !ctx.bunsetsu.is_empty() && !self.dict.is_boundary(ctx.rid, nodes[path[0]].lid);
        let mut last_start = 0;
        for pair in path.windows(2) {
            if self
                .dict
                .is_boundary(nodes[pair[0]].rid, nodes[pair[1]].lid)
            {
                joins = false;
                last_start = nodes[pair[1]].start;
            }
        }
        let rid = nodes[*path.last().unwrap()].rid;
        if joins {
            ctx.bunsetsu.push_str(text);
        } else {
            ctx.bunsetsu = text[text_at[last_start]..].to_string();
        }
        ctx.rid = rid;
    }

    pub fn save_history(&self) -> std::io::Result<()> {
        let mut learning = self.learning();
        learning.last_save = Instant::now();
        match &self.history_path {
            Some(path) => learning.history.save(path),
            None => Ok(()),
        }
    }
}

/// Under the okurigana constraint, the only node crossing `okuri` ends the reading and keeps
/// the okurigana as its surface's ending, and no node starts at or after `okuri`.
fn keeps_okuri(node: &Node, okuri: usize, len: usize, okurigana: &str) -> bool {
    node.end <= okuri
        || (node.start < okuri && node.end == len && node.surface.ends_with(okurigana))
}

/// Appends the hiragana and katakana forms of `reading` when no candidate has them. They take
/// the ids and cost of the best candidate, as the same word written in kana.
fn add_kana(candidates: &mut Vec<Candidate>, reading: &str, unknown_id: PosId) {
    let template = candidates.first().cloned().unwrap_or(Candidate {
        surface: String::new(),
        lid: unknown_id,
        rid: unknown_id,
        cost: 0,
    });
    for surface in [reading.to_string(), to_katakana(reading)] {
        if candidates.iter().all(|c| c.surface != surface) {
            candidates.push(Candidate {
                surface,
                ..template.clone()
            });
        }
    }
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}')
}

fn to_katakana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{3041}'..='\u{3096}' | 'ゝ' | 'ゞ' => char::from_u32(c as u32 + 0x60).unwrap(),
            c => c,
        })
        .collect()
}

fn to_hiragana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{30A1}'..='\u{30F6}' | 'ヽ' | 'ヾ' => char::from_u32(c as u32 - 0x60).unwrap(),
            c => c,
        })
        .collect()
}
