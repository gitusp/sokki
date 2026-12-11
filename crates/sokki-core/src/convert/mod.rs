mod grammar;
mod history;
mod lattice;
mod learn;
mod rank;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

pub use history::History;

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::dict::{PosId, SystemDict, UserDict};
use crate::kana::chars;
use grammar::Grammar;
use lattice::{End, Frame, INFINITE, Kana, Lattice, Node};
use learn::Lookup;
use rank::{Filling, K_WORD, Tier};

const UNKNOWN_COST: i32 = 10_000;
const MAX_CANDIDATES: usize = 50;
const REGISTERED_COST: i32 = 7200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub surface: String,
    /// Right id of the last word, used to connect to the next bunsetsu.
    pub rid: PosId,
}

/// One bunsetsu of a conversion. `start..end` are char offsets into the reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub start: usize,
    pub end: usize,
    /// Best first, never empty, and at most 50. The reading's plain hiragana and katakana appear
    /// here only as the first candidate or as a word the user registered.
    pub candidates: Vec<Candidate>,
    /// The reading in hiragana, with the right id of the best path that spells it, or else of
    /// the best path.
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

/// Committed text to the left of the caret, as the converter understands it: the surface and
/// right id of its last bunsetsu. The default is the start of text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    bunsetsu: String,
    rid: PosId,
}

impl Context {
    pub fn new(bunsetsu: &str, rid: PosId) -> Self {
        Context {
            bunsetsu: bunsetsu.to_string(),
            rid,
        }
    }

    pub fn left(&self) -> Left<'_> {
        Left {
            text: &self.bunsetsu,
            rid: self.rid,
        }
    }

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
    /// Char offset where SKK okurigana starts. The reading stops at its first kana. The words
    /// keep the okurigana as kana.
    pub okuri: Option<usize>,
    pub left: Left<'a>,
}

/// One committed segment of a kana conversion.
pub struct Committed<'a> {
    pub reading: &'a str,
    /// Char offset in `reading` where SKK okurigana starts, when it starts inside the segment.
    pub okuri: Option<usize>,
    pub candidate: &'a Candidate,
}

/// A bunsetsu and the word chosen for it, as learning keeps them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taught<'a> {
    Kana {
        reading: &'a str,
        /// Char offset in `reading` where SKK okurigana starts, when it starts inside it.
        okuri: Option<usize>,
        surface: &'a str,
    },
    Abbrev {
        text: &'a str,
        surface: &'a str,
    },
}

impl<'a> Taught<'a> {
    fn surface(&self) -> &'a str {
        match *self {
            Taught::Kana { surface, .. } | Taught::Abbrev { surface, .. } => surface,
        }
    }
}

pub struct Converter {
    dict: SystemDict,
    grammar: Grammar,
    history: Mutex<History>,
    user_dict: Mutex<UserDict>,
    files: Option<Files>,
}

/// Where `Converter::save` writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    pub history: PathBuf,
    pub user_dict: PathBuf,
}

enum Plan {
    Whole(Vec<Filling>),
    Ends(Vec<usize>),
}

impl Converter {
    /// The bunsetsu of a format 1 history are learned again here, oldest first, each as a
    /// commit of its own. With no `files`, `save` writes nothing.
    pub fn new(
        dict: SystemDict,
        mut history: History,
        user_dict: UserDict,
        files: Option<Files>,
    ) -> Self {
        let grammar = Grammar::new(&dict);
        for legacy in history.take_legacy() {
            let unit = Taught::Kana {
                reading: &legacy.reading,
                okuri: None,
                surface: &legacy.surface,
            };
            learn::learn_commit(
                &mut history,
                &grammar,
                &dict,
                &legacy.prev,
                &[unit],
                legacy.stamp,
            );
        }
        Converter {
            grammar,
            dict,
            history: Mutex::new(history),
            user_dict: Mutex::new(user_dict),
            files,
        }
    }

    pub fn dict(&self) -> &SystemDict {
        &self.dict
    }

    fn history(&self) -> MutexGuard<'_, History> {
        self.history.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn user_dict(&self) -> MutexGuard<'_, UserDict> {
        self.user_dict
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Segments `reading[from..]` into bunsetsu and ranks candidates for each one, using the
    /// left context and the learning history.
    ///
    /// A reading the user marked off whole is one bunsetsu when a word the user registered or
    /// SKK-JISYO.L lists for it is among its candidates. Its candidates go by tier: the user's
    /// words, then SKK-JISYO.L's, then the rest by cost, then the kana typed. A bunsetsu in the
    /// middle of a sentence goes by cost alone.
    pub fn convert(&self, req: &Request) -> Vec<Segment> {
        let history = self.history();
        self.solve(req, Some(&history))
    }

    fn solve(&self, req: &Request, history: Option<&History>) -> Vec<Segment> {
        let reading = req.reading;
        let at = char_starts(reading);
        let len = at.len() - 1;
        let from = req.from;
        if from >= len {
            return Vec::new();
        }
        let sub = |x: usize, y: usize| &reading[at[x]..at[y]];
        let first_end = req.first_end.filter(|&e| e > from && e <= len);
        let okuri = req.okuri.filter(|&o| o < len);
        let cut = first_end.filter(|&e| e < len);
        let marked_whole = from == 0 && cut.is_none();
        let reseg = history
            .filter(|_| marked_whole && okuri.is_none() && first_end.is_none())
            .and_then(|h| h.reseg(reading));
        let one_unit = marked_whole
            && (okuri.is_some() || first_end.is_some() || reseg.is_some_and(|r| r.len() == 1));
        let parts = self.registered_parts(reading, &at, from, okuri);
        let lattice = self.lattice(req, &at, okuri, cut, &parts);

        let listed = match okuri {
            None if marked_whole => self.dict.skk_words(reading),
            _ => Vec::new(),
        };
        let registered: Vec<String> = parts
            .iter()
            .filter(|p| marked_whole && p.start == 0 && p.end == len)
            .filter(|p| p.okuri_ari == okuri.is_some())
            .map(|p| p.surface.clone())
            .collect();
        let registered_tier = match okuri {
            None => Tier::Word,
            Some(_) => Tier::Fallback,
        };
        let unit = |any_inside: bool| {
            let mut fillings = lattice.fillings(0, len, any_inside);
            let rid = self.dict.unknown_id();
            if okuri.is_none() {
                rank::add_unspelled_words(&mut fillings, &listed, reading, rid);
            }
            rank::add_registered_words(&mut fillings, &registered, reading, rid);
            if let Some(history) = history {
                let lookup = Lookup {
                    history,
                    grammar: &self.grammar,
                    dict: &self.dict,
                    reading,
                    okuri,
                    context: req.left.text,
                    unit: true,
                };
                lookup.apply(&mut fillings, self.dict.unknown_id());
            }
            rank::order_unit(&mut fillings, &listed, &registered, registered_tier);
            fillings
        };
        let path_ends = |path: &[usize]| -> Vec<usize> {
            let mut ends = Vec::new();
            for (i, &k) in path.iter().enumerate() {
                let end = lattice.node(k).end;
                let last = i + 1 == path.len() || lattice.boundary(k, path[i + 1]);
                if last && first_end.is_none_or(|e| end >= e) {
                    ends.push(end);
                }
            }
            ends
        };

        let plan = match reseg {
            Some(ends) if ends.len() > 1 => Plan::Ends(ends.to_vec()),
            _ if !marked_whole => Plan::Ends(path_ends(&lattice.best_path().0)),
            _ => {
                let word_spans_reading = lattice.spans(0, len)
                    || !listed.is_empty()
                    || history.is_some_and(|h| !h.nasi(reading).is_empty());
                let mut whole = unit(one_unit || word_spans_reading);
                let has_word = whole.first().is_some_and(|f| f.tier <= Tier::WordInflected);
                if !one_unit && word_spans_reading && !has_word {
                    whole = unit(false);
                }
                if one_unit || has_word {
                    Plan::Whole(whole)
                } else {
                    let mut split = lattice.best_path();
                    if !split.0.windows(2).any(|w| lattice.boundary(w[0], w[1])) {
                        split = lattice.best_split_path();
                    }
                    let whole_cost = whole
                        .iter()
                        .filter(|f| f.one_bunsetsu)
                        .map(|f| f.unit_cost)
                        .min()
                        .unwrap_or(INFINITE);
                    if !whole.is_empty() && whole_cost <= split.1 + K_WORD {
                        Plan::Whole(whole)
                    } else if split.0.is_empty() {
                        Plan::Ends(path_ends(&lattice.best_path().0))
                    } else {
                        Plan::Ends(path_ends(&split.0))
                    }
                }
            }
        };

        let mut segments: Vec<(usize, usize, Vec<Filling>)> = Vec::new();
        match plan {
            Plan::Whole(fillings) => segments.push((0, len, fillings)),
            Plan::Ends(ends) => {
                let mut start = from;
                let mut context = req.left.text.to_string();
                for end in ends {
                    let any_inside = reseg.is_some() || (first_end.is_some() && start == from);
                    let mut fillings = lattice.fillings(start, end, any_inside);
                    if let Some(history) = history {
                        let lookup = Lookup {
                            history,
                            grammar: &self.grammar,
                            dict: &self.dict,
                            reading: sub(start, end),
                            okuri: None,
                            context: &context,
                            unit: false,
                        };
                        lookup.apply(&mut fillings, self.dict.unknown_id());
                        rank::sort(&mut fillings);
                    }
                    if let Some(f) = fillings.first() {
                        context.clone_from(&f.surface);
                    }
                    segments.push((start, end, fillings));
                    start = end;
                }
            }
        }
        segments
            .into_iter()
            .map(|(start, end, fillings)| {
                self.segment(start, end, sub(start, end), fillings, &registered)
            })
            .collect()
    }

    fn registered_parts(
        &self,
        reading: &str,
        at: &[usize],
        from: usize,
        okuri: Option<usize>,
    ) -> Vec<Registered> {
        let user_dict = self.user_dict();
        let len = at.len() - 1;
        let sub = |x: usize, y: usize| &reading[at[x]..at[y]];
        let mut parts = Vec::new();
        for x in from..len {
            for y in x + 1..=len {
                parts.extend(
                    user_dict
                        .words(sub(x, y))
                        .into_iter()
                        .map(|surface| Registered {
                            start: x,
                            end: y,
                            surface,
                            okuri_ari: false,
                        }),
                );
            }
            let Some(k) = okuri.filter(|&k| x < k && k < len) else {
                continue;
            };
            let Some(kana) = sub(k, k + 1).chars().next() else {
                continue;
            };
            let tail = sub(k, len);
            let words = user_dict.okuri_words(&okuri_key(sub(x, k), kana));
            parts.extend(words.into_iter().map(|word| Registered {
                start: x,
                end: len,
                surface: word + tail,
                okuri_ari: true,
            }));
        }
        parts
    }

    fn lattice<'a>(
        &'a self,
        req: &Request<'a>,
        at: &[usize],
        okuri: Option<usize>,
        cut: Option<usize>,
        registered: &'a [Registered],
    ) -> Lattice<'a> {
        let reading = req.reading;
        let len = at.len() - 1;
        let sub = |x: usize, y: usize| &reading[at[x]..at[y]];
        let char_at = |byte: usize| at.binary_search(&byte).ok();
        let crosses_cut = |x: usize, y: usize| cut.is_some_and(|c| x < c && c < y);
        let keeps_okuri = |x: usize, y: usize, surface: &str, lid: PosId| match okuri {
            None => true,
            Some(k) if y <= k => true,
            Some(k) if x >= k => surface == sub(x, y) && self.grammar.okuri(lid),
            Some(k) => surface.len() > sub(k, y).len() && surface.ends_with(sub(k, y)),
        };
        let noun = self.dict.unknown_id();
        let mut nodes: Vec<Node<'a>> = Vec::new();
        for x in req.from..len {
            let first = nodes.len();
            let mine = registered.iter().filter(|p| p.start == x);
            let has_mine = mine.clone().next().is_some();
            let mut cheapest_noun: HashMap<usize, i32> = HashMap::new();
            self.dict.for_each_prefix(&reading[at[x]..], |bytes, e| {
                let Some(y) = char_at(at[x] + bytes) else {
                    return;
                };
                if has_mine && e.lid == noun && e.rid == noun {
                    let cost = cheapest_noun.entry(y).or_insert(e.cost.into());
                    *cost = (*cost).min(e.cost.into());
                }
                if !crosses_cut(x, y) && keeps_okuri(x, y, e.surface, e.lid) {
                    nodes.push(word(x, y, e.lid, e.rid, e.cost.into(), e.surface));
                }
            });
            let undercut_noun = |y: usize| cheapest_noun.get(&y).map_or(REGISTERED_COST, |c| c - 1);
            for p in mine.clone().filter(|p| !p.okuri_ari) {
                if !crosses_cut(x, p.end) && keeps_okuri(x, p.end, &p.surface, noun) {
                    nodes.push(word(x, p.end, noun, noun, undercut_noun(p.end), &p.surface));
                }
            }
            if let Some(k) = okuri.filter(|_| !crosses_cut(x, len)) {
                let mut open: Vec<Node<'a>> = Vec::new();
                let mut index: HashMap<(&'a str, PosId), usize> = HashMap::new();
                let mut put = |surface: &'a str, lid: PosId, rid: PosId, cost: i32| {
                    let node = Node {
                        runs_on: true,
                        ..word(x, len, lid, rid, cost, surface)
                    };
                    match index.get(&(surface, lid)) {
                        Some(&i) if cost < open[i].cost => open[i] = node,
                        Some(_) => {}
                        None => {
                            index.insert((surface, lid), open.len());
                            open.push(node);
                        }
                    }
                };
                if x >= k {
                    let kana = sub(x, len);
                    self.grammar
                        .for_each_ending(kana, |lid, rid, cost| put(kana, lid, rid, cost));
                } else {
                    self.dict.for_each_extension(sub(x, len), 3, |rest, e| {
                        let Some(surface) = e.surface.strip_suffix(rest) else {
                            return;
                        };
                        if !surface.is_empty() && keeps_okuri(x, len, surface, e.lid) {
                            put(surface, e.lid, e.rid, e.cost.into());
                        }
                    });
                    for p in mine.filter(|p| p.okuri_ari) {
                        if keeps_okuri(x, len, &p.surface, noun) {
                            put(&p.surface, noun, noun, undercut_noun(len));
                        }
                    }
                }
                nodes.append(&mut open);
            }
            let unknown = self.dict.unknown_id();
            nodes.push(word(
                x,
                x + 1,
                unknown,
                unknown,
                UNKNOWN_COST,
                sub(x, x + 1),
            ));
            for node in &mut nodes[first..] {
                node.kana = Kana::of(node.surface, sub(node.start, node.end));
            }
        }
        let frame = Frame {
            from: req.from,
            len,
            left: req.left.rid,
            end: if okuri.is_some() {
                End::Okurigana
            } else {
                End::Bunsetsu
            },
            cut,
            stem_end: okuri.unwrap_or(len),
        };
        Lattice::new(&self.dict, &self.grammar, frame, nodes)
    }

    fn segment(
        &self,
        start: usize,
        end: usize,
        reading: &str,
        fillings: Vec<Filling>,
        registered: &[String],
    ) -> Segment {
        let katakana = chars::hira_to_kata(reading);
        let best_rid = fillings.first().map_or(self.dict.unknown_id(), |f| f.rid);
        let form = |surface: &str| Candidate {
            surface: surface.to_string(),
            rid: fillings
                .iter()
                .find(|f| f.surface == surface)
                .map_or(best_rid, |f| f.rid),
        };
        let (hiragana, katakana) = (form(reading), form(&katakana));
        let mut candidates: Vec<Candidate> = fillings
            .into_iter()
            .enumerate()
            .filter(|(i, f)| {
                *i == 0
                    || registered.contains(&f.surface)
                    || (f.surface != hiragana.surface && f.surface != katakana.surface)
            })
            .take(MAX_CANDIDATES)
            .map(|(_, f)| Candidate {
                surface: f.surface,
                rid: f.rid,
            })
            .collect();
        if candidates.is_empty() {
            candidates.push(hiragana.clone());
        }
        Segment {
            start,
            end,
            candidates,
            hiragana,
            katakana,
        }
    }

    /// Converts an abbrev `text` as one bunsetsu. The candidates are the words the user
    /// registered for `text`, newest first, then SKK-JISYO.L's words for `text`, then for
    /// `text` in lowercase, then `text` as typed and in full width. A word committed for `text`
    /// comes first: one committed after the bunsetsu `left` first, then the newest.
    pub fn convert_abbrev(&self, text: &str, left: Left) -> Segment {
        let lower = text.to_ascii_lowercase();
        let full: String = text.chars().map(chars::to_zenkaku_ascii).collect();
        let registered = self.user_dict().words(text);
        let mut surfaces: Vec<&str> = registered.iter().map(String::as_str).collect();
        surfaces.extend(self.dict.skk_words(text));
        if lower != text {
            surfaces.extend(self.dict.skk_words(&lower));
        }
        surfaces.extend([text, full.as_str()]);
        let unknown = self.dict.unknown_id();
        let candidate = |surface: &str| Candidate {
            surface: surface.to_string(),
            rid: unknown,
        };
        let mut candidates: Vec<Candidate> = Vec::new();
        for surface in surfaces {
            if candidates.iter().all(|c| c.surface != surface) {
                candidates.push(candidate(surface));
            }
        }
        let history = self.history();
        candidates.sort_by_cached_key(|c| {
            Reverse(learn::abbrev_rank(&history, text, &c.surface, left.text))
        });
        Segment {
            start: 0,
            end: text.chars().count(),
            candidates,
            hiragana: candidate(text),
            katakana: candidate(text),
        }
    }

    /// Learns the committed segments of a kana conversion and advances `ctx` past them. When no
    /// segment has okurigana and the bunsetsu ends are not the ones the converter gives with
    /// no learning, the reading comes back with these ends next time.
    pub fn commit(&self, ctx: &mut Context, segments: &[Committed]) {
        let Some(last) = segments.last() else {
            return;
        };
        let mut history = self.history();
        let stamp = history.next_stamp();
        let units: Vec<Taught> = segments
            .iter()
            .map(|s| Taught::Kana {
                reading: s.reading,
                okuri: s.okuri,
                surface: &s.candidate.surface,
            })
            .collect();
        learn::learn_commit(
            &mut history,
            &self.grammar,
            &self.dict,
            &ctx.bunsetsu,
            &units,
            stamp,
        );
        if segments.iter().all(|s| s.okuri.is_none()) {
            let reading: String = segments.iter().map(|s| s.reading).collect();
            let ends: Vec<usize> = segments
                .iter()
                .scan(0, |end, s| {
                    *end += s.reading.chars().count();
                    Some(*end)
                })
                .collect();
            let plain = self.solve(
                &Request {
                    reading: &reading,
                    from: 0,
                    first_end: None,
                    okuri: None,
                    left: ctx.left(),
                },
                None,
            );
            let moved = plain.iter().map(|s| s.end).ne(ends.iter().copied());
            history.set_reseg(&reading, moved.then_some(ends), stamp);
        }
        ctx.bunsetsu.clone_from(&last.candidate.surface);
        ctx.rid = last.candidate.rid;
    }

    /// Learns the candidate committed for an abbrev `text` and advances `ctx` past it. SKK keeps
    /// abbrev as okuri-nasi, keyed by the text.
    pub fn commit_abbrev(&self, ctx: &mut Context, text: &str, chosen: &Candidate) {
        let mut history = self.history();
        let stamp = history.next_stamp();
        let unit = Taught::Abbrev {
            text,
            surface: &chosen.surface,
        };
        learn::learn_commit(
            &mut history,
            &self.grammar,
            &self.dict,
            &ctx.bunsetsu,
            &[unit],
            stamp,
        );
        ctx.bunsetsu.clone_from(&chosen.surface);
        ctx.rid = chosen.rid;
    }

    /// Advances `ctx` past text the user typed without converting, such as kana or ASCII.
    pub fn commit_direct(&self, ctx: &mut Context, text: &str) {
        if text.is_empty() {
            return;
        }
        if !text.chars().all(chars::is_kana) {
            ctx.bunsetsu = text.to_string();
            ctx.rid = 0;
            return;
        }
        let reading = chars::kata_to_hira(text);
        let at = char_starts(&reading);
        let text_at = char_starts(text);
        let len = at.len() - 1;
        let mut nodes: Vec<Node> = Vec::new();
        for x in 0..len {
            let first = nodes.len();
            self.dict.for_each_prefix(&reading[at[x]..], |bytes, e| {
                let Ok(y) = at.binary_search(&(at[x] + bytes)) else {
                    return;
                };
                if e.surface == &text[text_at[x]..text_at[y]] {
                    nodes.push(word(x, y, e.lid, e.rid, e.cost.into(), e.surface));
                }
            });
            if nodes.len() == first {
                let unknown = self.dict.unknown_id();
                let surface = &text[text_at[x]..text_at[x + 1]];
                nodes.push(word(x, x + 1, unknown, unknown, UNKNOWN_COST, surface));
            }
        }
        let frame = Frame {
            from: 0,
            len,
            left: ctx.rid,
            end: End::Bunsetsu,
            cut: None,
            stem_end: len,
        };
        let lattice = Lattice::new(&self.dict, &self.grammar, frame, nodes);
        let (path, _) = lattice.best_path();
        let first = lattice.node(path[0]);
        let mut joins = !ctx.bunsetsu.is_empty() && !self.dict.is_boundary(ctx.rid, first.lid);
        let mut last_start = 0;
        for pair in path.windows(2) {
            if lattice.boundary(pair[0], pair[1]) {
                joins = false;
                last_start = lattice.node(pair[1]).start;
            }
        }
        if joins {
            ctx.bunsetsu.push_str(text);
        } else {
            ctx.bunsetsu = text[text_at[last_start]..].to_string();
        }
        ctx.rid = lattice.node(*path.last().unwrap()).rid;
    }

    /// Registers `word` for `key`, a reading in hiragana or an abbrev text, in the user
    /// dictionary, and gives the candidate it is. It is not learned: the commit that follows
    /// learns it as any other. An empty word registers nothing.
    pub fn register(&self, key: &str, word: &str) -> Option<Candidate> {
        if word.is_empty() {
            return None;
        }
        self.user_dict().register(key, word);
        Some(self.registered(word.to_string()))
    }

    /// Registers `word` for `reading` with okurigana from char `okuri` on, as SKK's okuri-ari
    /// entry: the stem and the consonant of the okurigana, as ほげr for ほげる. `word` stands for
    /// the stem, so okurigana typed at its end is dropped once: 歩解る registers 歩解. The
    /// candidate it gives ends with the okurigana. With no stem, no okurigana, or no word left,
    /// it registers nothing.
    pub fn register_okuri(&self, reading: &str, okuri: usize, word: &str) -> Option<Candidate> {
        let (key, okurigana) = split_okuri(reading, okuri)?;
        let word = word.strip_suffix(okurigana).unwrap_or(word);
        if word.is_empty() {
            return None;
        }
        self.user_dict().register_okuri(&key, word);
        Some(self.registered(format!("{word}{okurigana}")))
    }

    fn registered(&self, surface: String) -> Candidate {
        Candidate {
            surface,
            rid: self.dict.unknown_id(),
        }
    }

    /// Whether sokki keeps anything to forget for `what`: its word in the user dictionary, or an
    /// entry that committing it alone writes, after any bunsetsu.
    pub fn remembers(&self, what: &Taught) -> bool {
        let registered = match Registration::of(what) {
            Some(Registration::Nasi { key, word }) => self.user_dict().words(key).contains(&word),
            Some(Registration::Ari { key, word }) => {
                self.user_dict().okuri_words(&key).contains(&word)
            }
            None => false,
        };
        let lessons = learn::lessons(&self.grammar, &self.dict, what, true);
        let history = self.history();
        registered || lessons.iter().any(|lesson| history.knows(lesson))
    }

    /// Forgets `what`, as SKK's purge does: removes its word from the user dictionary, and every
    /// entry that committing it alone writes, after any bunsetsu. A word the dictionaries give
    /// stays a candidate, in its place before learning. `save` writes the change.
    pub fn forget(&self, what: &Taught) {
        match Registration::of(what) {
            Some(Registration::Nasi { key, word }) => self.user_dict().remove(key, &word),
            Some(Registration::Ari { key, word }) => self.user_dict().remove_okuri(&key, &word),
            None => {}
        }
        let lessons = learn::lessons(&self.grammar, &self.dict, what, true);
        let mut history = self.history();
        for lesson in &lessons {
            history.forget(lesson);
        }
    }

    /// Writes the learning history, and the user dictionary when a registration or a forgetting
    /// changed it. Nothing else writes files.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(files) = &self.files else {
            return Ok(());
        };
        let failed = |path: &Path| {
            let path = path.display().to_string();
            move |e: std::io::Error| std::io::Error::new(e.kind(), format!("{path}: {e}"))
        };
        self.history()
            .save(&files.history)
            .map_err(failed(&files.history))?;
        self.user_dict()
            .save(&files.user_dict)
            .map_err(failed(&files.user_dict))
    }
}

/// SKK's okuri-ari key: the stem and the consonant of the okurigana's first kana.
fn okuri_key(stem: &str, kana: char) -> String {
    let mut key = stem.to_string();
    key.push(grammar::consonant(kana));
    key
}

/// The okuri-ari key of `reading` with okurigana from char `okuri` on, and the okurigana. None
/// with no stem or no okurigana.
fn split_okuri(reading: &str, okuri: usize) -> Option<(String, &str)> {
    let stem = &reading[..reading.char_indices().nth(okuri)?.0];
    let okurigana = &reading[stem.len()..];
    let kana = okurigana.chars().next()?;
    (!stem.is_empty()).then(|| (okuri_key(stem, kana), okurigana))
}

/// Where the user dictionary keeps the word of a bunsetsu: okuri-nasi under its reading or its
/// abbrev text, or okuri-ari under SKK's key with the word of its stem.
enum Registration<'a> {
    Nasi { key: &'a str, word: String },
    Ari { key: String, word: String },
}

impl<'a> Registration<'a> {
    fn of(taught: &Taught<'a>) -> Option<Self> {
        match *taught {
            Taught::Abbrev { text, surface }
            | Taught::Kana {
                reading: text,
                okuri: None,
                surface,
            } => Some(Registration::Nasi {
                key: text,
                word: surface.to_string(),
            }),
            Taught::Kana {
                reading,
                okuri: Some(okuri),
                surface,
            } => {
                let (key, okurigana) = split_okuri(reading, okuri)?;
                let word = surface.strip_suffix(okurigana)?.to_string();
                Some(Registration::Ari { key, word })
            }
        }
    }
}

struct Registered {
    start: usize,
    end: usize,
    surface: String,
    okuri_ari: bool,
}

fn word(start: usize, end: usize, lid: PosId, rid: PosId, cost: i32, surface: &str) -> Node<'_> {
    Node {
        start,
        end,
        lid,
        rid,
        cost,
        surface,
        runs_on: false,
        kana: None,
    }
}

pub(crate) fn char_starts(s: &str) -> Vec<usize> {
    s.char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(s.len()))
        .collect()
}
