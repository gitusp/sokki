mod context;
mod history;
mod lattice;
mod nbest;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

pub use context::Context;
pub use history::History;

use std::cmp::{Ordering, Reverse};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::dict::{PosId, SystemDict};
use crate::kana::chars;
use lattice::{Input, Lattice, Node, char_starts};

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
    /// Best first, and never empty. The reading's plain hiragana and katakana appear here only
    /// as the first candidate. In a segment that keeps okurigana or spans the whole reading,
    /// they come first only when learned or when no other candidate exists.
    pub candidates: Vec<Candidate>,
    /// The reading in hiragana. It is the dictionary's word when there is one, and otherwise
    /// takes the ids of the best path.
    pub hiragana: Candidate,
    /// The reading in katakana, chosen the same way as `hiragana`.
    pub katakana: Candidate,
}

/// What precedes the text being converted: the last bunsetsu's surface and right id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left<'a> {
    pub text: &'a str,
    pub rid: PosId,
}

/// One way the text after the reading can start: the left id of its first word, and the cost
/// of the rest of that text when it starts with that word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Right {
    pub lid: PosId,
    pub cost: i32,
}

/// Nothing follows the reading.
pub const EOS: &[Right] = &[Right { lid: 0, cost: 0 }];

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
    /// Char offset where SKK okurigana starts. The reading stops at its first kana. The words
    /// keep the okurigana as kana.
    pub okuri: Option<usize>,
    pub left: Left<'a>,
    /// The ways the text after the reading can start. The reading's last word connects to the
    /// cheapest of them.
    pub right: &'a [Right],
}

pub struct Converter {
    dict: SystemDict,
    history: Mutex<History>,
    history_path: Option<PathBuf>,
}

impl Converter {
    pub fn new(dict: SystemDict, history: History, history_path: Option<PathBuf>) -> Self {
        Converter {
            dict,
            history: Mutex::new(history),
            history_path,
        }
    }

    pub fn dict(&self) -> &SystemDict {
        &self.dict
    }

    fn history(&self) -> MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Segments `reading[from..]` into bunsetsu and ranks candidates for each one, using the
    /// context on both sides, the neighbouring bunsetsu, and the learning history.
    pub fn convert(&self, req: &Request) -> Vec<Segment> {
        let history = self.history();
        let at = char_starts(req.reading);
        let len = at.len() - 1;
        if req.from >= len {
            return Vec::new();
        }
        let first_end = req.first_end.filter(|&e| e > req.from && e <= len);
        let reading_ends_bunsetsu = req.okuri.is_none() && req.right == EOS;
        let solve = |okuri: Option<usize>| {
            let input = Input {
                reading: req.reading,
                from: req.from,
                left_text: req.left.text,
                ends_bunsetsu: reading_ends_bunsetsu,
                okuri,
            };
            let lat = Lattice::build(&self.dict, &history, &input, |node| {
                let crosses = |at: usize| node.start < at && at < node.end;
                first_end.is_none_or(|e| !crosses(e))
                    && okuri.is_none_or(|o| keeps_okuri(node, o, req.reading, &at))
            });
            let path = lat.best_path(&self.dict, Some(req.left.rid), req.right)?;
            Some((lat, path, okuri))
        };
        let okuri = req.okuri.filter(|&o| o > req.from && o < len);
        let (lat, path, okuri) = solve(okuri)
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
            let next = bunsetsu.get(i + 1).map(|next| {
                [Right {
                    lid: lat.nodes[next[0]].lid,
                    cost: 0,
                }]
            });
            let whole_reading = start == 0 && end == len;
            let span = nbest::Span {
                start,
                end,
                left_rid: left.rid,
                right: match &next {
                    Some(next) => next,
                    None => req.right,
                },
                reject_inner_boundaries: !(i == 0 && first_end.is_some()),
                ends_bunsetsu: end < len || reading_ends_bunsetsu,
                whole_reading,
            };
            let mut candidates = nbest::candidates(&lat, &self.dict, &span);
            let reading = &req.reading[at[start]..at[end]];
            let [hiragana, katakana] = add_kana(&mut candidates, reading, self.dict.unknown_id());
            if okuri.is_some_and(|o| start < o && o < end) || whole_reading {
                candidates.sort_by_key(|c| {
                    c.surface == hiragana.surface || c.surface == katakana.surface
                });
            }
            rank(&mut candidates, &history, left.text, reading);
            let mut rest = candidates.split_off(1);
            rest.retain(|c| c.surface != hiragana.surface && c.surface != katakana.surface);
            candidates.append(&mut rest);
            segments.push(Segment {
                start,
                end,
                candidates,
                hiragana,
                katakana,
            });
        }
        segments
    }

    /// Converts an abbrev `text` as one bunsetsu. The candidates are SKK-JISYO.L's words for
    /// `text`, then for `text` in lowercase, then `text` as typed and in full width, ranked by
    /// the learning history after `left`.
    pub fn convert_abbrev(&self, text: &str, left: Left) -> Segment {
        let lower = text.to_ascii_lowercase();
        let full: String = text.chars().map(chars::to_zenkaku_ascii).collect();
        let mut surfaces = self.dict.abbrev(text);
        if lower != text {
            surfaces.extend(self.dict.abbrev(&lower));
        }
        surfaces.extend([text, full.as_str()]);
        let unknown = self.dict.unknown_id();
        let candidate = |surface: &str| Candidate {
            surface: surface.to_string(),
            lid: unknown,
            rid: unknown,
            cost: 0,
        };
        let mut candidates: Vec<Candidate> = Vec::new();
        for surface in surfaces {
            if candidates.iter().all(|c| c.surface != surface) {
                candidates.push(candidate(surface));
            }
        }
        rank(&mut candidates, &self.history(), left.text, text);
        Segment {
            start: 0,
            end: text.chars().count(),
            candidates,
            hiragana: candidate(text),
            katakana: candidate(text),
        }
    }

    /// Learns the chosen candidates. Each pair is a segment's reading and the candidate the user
    /// committed for it. `left` is the surface of the bunsetsu before the first segment, the
    /// bigram key for it. It is empty at the start of text.
    pub fn commit(&self, left: &str, chosen: &[(&str, &Candidate)]) {
        let mut history = self.history();
        let mut prev = left;
        for (reading, candidate) in chosen {
            history.record(prev, reading, candidate);
            prev = &candidate.surface;
        }
    }

    pub fn save_history(&self) -> std::io::Result<()> {
        match &self.history_path {
            Some(path) => self.history().save(path),
            None => Ok(()),
        }
    }
}

fn rank(candidates: &mut [Candidate], history: &History, left: &str, reading: &str) {
    candidates.sort_by_cached_key(|c| {
        match (
            history.bigram_used(left, reading, &c.surface),
            history.unigram_used(reading, &c.surface),
        ) {
            (Some(used), _) => (0, Reverse(used)),
            (None, Some(used)) => (1, Reverse(used)),
            (None, None) => (2, Reverse(0)),
        }
    });
}

fn keeps_okuri(node: &Node, okuri: usize, reading: &str, at: &[usize]) -> bool {
    match node.end.cmp(&okuri) {
        Ordering::Less => true,
        Ordering::Equal => ends_like_skk_stem(&node.surface),
        Ordering::Greater => {
            let covered = &reading[at[node.start.max(okuri)]..at[node.end]];
            node.surface.ends_with(covered)
        }
    }
}

fn ends_like_skk_stem(surface: &str) -> bool {
    !surface.ends_with(chars::is_kana)
}

/// Adds the reading's hiragana and katakana to `candidates` when they are missing, and returns
/// both forms.
fn add_kana(candidates: &mut Vec<Candidate>, reading: &str, unknown_id: PosId) -> [Candidate; 2] {
    let template = candidates.first().cloned().unwrap_or(Candidate {
        surface: String::new(),
        lid: unknown_id,
        rid: unknown_id,
        cost: 0,
    });
    [reading.to_string(), chars::hira_to_kata(reading)].map(|surface| {
        match candidates.iter().find(|c| c.surface == surface) {
            Some(found) => found.clone(),
            None => {
                let form = Candidate {
                    surface,
                    ..template.clone()
                };
                candidates.push(form.clone());
                form
            }
        }
    })
}
