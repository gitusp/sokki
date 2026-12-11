use std::collections::HashMap;

use super::grammar::{Grammar, is_hiragana};
use super::rank::{Filling, Tier};
use crate::dict::{PosId, SystemDict};
use crate::kana::chars;

pub(crate) const INFINITE: i32 = i32::MAX / 4;
const NONE: usize = usize::MAX;
/// Partial fillings kept at each position, cheapest first.
const BEAM: usize = 40;
const MAX_FILLINGS: usize = 400;

/// A surface that is the reading itself, in hiragana or in katakana. Ordered so that a filling
/// of hiragana and katakana words counts as katakana.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kana {
    Hiragana,
    Katakana,
}

impl Kana {
    pub fn of(surface: &str, reading: &str) -> Option<Kana> {
        if surface == reading {
            Some(Kana::Hiragana)
        } else if surface == chars::hira_to_kata(reading) {
            Some(Kana::Katakana)
        } else {
            None
        }
    }
}

/// A word over the chars `start..end` of the reading.
pub(crate) struct Node<'a> {
    pub start: usize,
    pub end: usize,
    pub lid: PosId,
    pub rid: PosId,
    pub cost: i32,
    pub surface: &'a str,
    /// A word cut at the end of the reading, whose okurigana goes on past it.
    pub open: bool,
    pub kana: Option<Kana>,
}

/// What follows a path that reaches the end of the reading.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// The end of a bunsetsu, before EOS.
    Bunsetsu,
    /// More okurigana, which the user has yet to type.
    Okurigana,
}

/// Where the lattice starts and ends, and what it connects to at each side.
pub(crate) struct Frame {
    pub from: usize,
    pub len: usize,
    pub left: PosId,
    pub end: End,
    /// A bunsetsu boundary the user put there.
    pub cut: Option<usize>,
    /// Where okurigana starts. A word after it is not a word of the reading.
    pub stem_end: usize,
}

struct Partial {
    parent: usize,
    node: usize,
    cost: i32,
    words: usize,
}

pub(crate) struct Lattice<'a> {
    dict: &'a SystemDict,
    grammar: &'a Grammar,
    frame: Frame,
    nodes: Vec<Node<'a>>,
    starts: Vec<Vec<usize>>,
    ends: Vec<Vec<usize>>,
    /// The cheapest cost from the left context through the end of each node.
    fwd: Vec<i32>,
    /// The cheapest cost from the end of each node to the right of the reading.
    bwd: Vec<i32>,
    back: Vec<usize>,
    next: Vec<usize>,
}

impl<'a> Lattice<'a> {
    /// Indexes `nodes` and runs the forward and backward passes. Every node starts at or after
    /// `frame.from` and ends at or before `frame.len`.
    pub fn new(
        dict: &'a SystemDict,
        grammar: &'a Grammar,
        frame: Frame,
        nodes: Vec<Node<'a>>,
    ) -> Self {
        let mut starts = vec![Vec::new(); frame.len + 1];
        let mut ends = vec![Vec::new(); frame.len + 1];
        for (k, node) in nodes.iter().enumerate() {
            starts[node.start].push(k);
            ends[node.end].push(k);
        }
        let m = nodes.len();
        let mut lattice = Lattice {
            dict,
            grammar,
            frame,
            nodes,
            starts,
            ends,
            fwd: vec![INFINITE; m],
            bwd: vec![INFINITE; m],
            back: vec![NONE; m],
            next: vec![NONE; m],
        };
        lattice.forward();
        lattice.backward();
        lattice
    }

    pub fn node(&self, k: usize) -> &Node<'a> {
        &self.nodes[k]
    }

    /// Whether one word covers `s..e`.
    pub fn spans(&self, s: usize, e: usize) -> bool {
        self.starts[s].iter().any(|&k| self.nodes[k].end == e)
    }

    fn left_cost(&self, lid: PosId) -> i32 {
        self.dict.connection(self.frame.left, lid) + self.dict.prefix_penalty(lid)
    }

    fn right_cost(&self, node: &Node) -> i32 {
        match self.frame.end {
            End::Okurigana if node.open => 0,
            End::Okurigana => self.grammar.follow(node.rid),
            End::Bunsetsu => self.dict.connection(node.rid, 0) + self.dict.suffix_penalty(node.rid),
        }
    }

    fn forward(&mut self) {
        for pos in self.frame.from..self.frame.len {
            let mut best_by_rid = Cheapest::default();
            for &p in &self.ends[pos] {
                if self.fwd[p] < INFINITE {
                    best_by_rid.offer(self.nodes[p].rid, self.fwd[p], p);
                }
            }
            let mut by_lid: HashMap<PosId, (i32, usize)> = HashMap::new();
            for &q in &self.starts[pos] {
                let lid = self.nodes[q].lid;
                let (cost, back) = if pos == self.frame.from {
                    (self.left_cost(lid), NONE)
                } else {
                    *by_lid.entry(lid).or_insert_with(|| {
                        best_by_rid.cheapest(|rid| self.dict.connection(rid, lid))
                    })
                };
                self.back[q] = back;
                self.fwd[q] = if cost >= INFINITE {
                    INFINITE
                } else {
                    cost + self.nodes[q].cost
                };
            }
        }
    }

    fn backward(&mut self) {
        for pos in (self.frame.from + 1..=self.frame.len).rev() {
            let mut best_by_lid = Cheapest::default();
            if pos < self.frame.len {
                for &q in &self.starts[pos] {
                    if self.bwd[q] < INFINITE {
                        let node = &self.nodes[q];
                        best_by_lid.offer(node.lid, node.cost + self.bwd[q], q);
                    }
                }
            }
            let mut by_rid: HashMap<PosId, (i32, usize)> = HashMap::new();
            for &p in &self.ends[pos] {
                let rid = self.nodes[p].rid;
                let (cost, next) = if pos == self.frame.len {
                    (self.right_cost(&self.nodes[p]), NONE)
                } else {
                    *by_rid.entry(rid).or_insert_with(|| {
                        best_by_lid.cheapest(|lid| self.dict.connection(rid, lid))
                    })
                };
                self.bwd[p] = cost;
                self.next[p] = next;
            }
        }
    }

    /// Whether a bunsetsu ends between the adjacent nodes `p` and `q`.
    pub fn boundary(&self, p: usize, q: usize) -> bool {
        let (a, b) = (&self.nodes[p], &self.nodes[q]);
        self.frame.cut == Some(a.end) || self.dict.is_boundary(a.rid, b.lid)
    }

    /// The cheapest path, as node indices, and its cost.
    pub fn best_path(&self) -> (Vec<usize>, i32) {
        let mut best = (INFINITE, NONE);
        for &q in &self.starts[self.frame.from] {
            if self.fwd[q] < INFINITE && self.bwd[q] < INFINITE {
                let cost = self.fwd[q] + self.bwd[q];
                if cost < best.0 {
                    best = (cost, q);
                }
            }
        }
        (self.follow_next(best.1), best.0)
    }

    /// The cheapest path with at least one bunsetsu boundary inside the reading. Empty when
    /// there is none.
    pub fn best_split_path(&self) -> (Vec<usize>, i32) {
        let mut best = (INFINITE, NONE, NONE);
        for pos in self.frame.from + 1..self.frame.len {
            for &p in &self.ends[pos] {
                if self.fwd[p] >= INFINITE {
                    continue;
                }
                for &q in &self.starts[pos] {
                    if self.bwd[q] >= INFINITE || !self.boundary(p, q) {
                        continue;
                    }
                    let (a, b) = (&self.nodes[p], &self.nodes[q]);
                    let cost =
                        self.fwd[p] + self.dict.connection(a.rid, b.lid) + b.cost + self.bwd[q];
                    if cost < best.0 {
                        best = (cost, p, q);
                    }
                }
            }
        }
        if best.1 == NONE {
            return (Vec::new(), INFINITE);
        }
        let mut path = Vec::new();
        let mut at = best.1;
        while at != NONE {
            path.push(at);
            at = self.back[at];
        }
        path.reverse();
        path.extend(self.follow_next(best.2));
        (path, best.0)
    }

    fn follow_next(&self, first: usize) -> Vec<usize> {
        let mut path = Vec::new();
        let mut at = first;
        while at != NONE {
            path.push(at);
            at = self.next[at];
        }
        path
    }

    /// Every way to fill `s..e` as one bunsetsu, cheapest first, one per surface. The cost of a
    /// filling is the cost of the cheapest whole path through it. With `any_inside`, a filling
    /// may hold bunsetsu boundaries.
    pub fn fillings(&self, s: usize, e: usize, any_inside: bool) -> Vec<Filling> {
        let mut arena: Vec<Partial> = Vec::new();
        let mut at: Vec<Vec<usize>> = vec![Vec::new(); e - s + 1];
        for &q in &self.starts[s] {
            let node = &self.nodes[q];
            if node.end > e || self.fwd[q] >= INFINITE {
                continue;
            }
            at[node.end - s].push(arena.len());
            arena.push(Partial {
                parent: NONE,
                node: q,
                cost: self.fwd[q],
                words: 1,
            });
        }
        for x in s + 1..e {
            let mut bucket = std::mem::take(&mut at[x - s]);
            bucket.sort_by_key(|&i| arena[i].cost);
            bucket.truncate(BEAM);
            for i in bucket {
                let (cost, words) = (arena[i].cost, arena[i].words);
                let prev_rid = self.nodes[arena[i].node].rid;
                for &q in &self.starts[x] {
                    let node = &self.nodes[q];
                    if node.end > e {
                        continue;
                    }
                    let inside =
                        self.frame.cut == Some(x) || self.dict.is_boundary(prev_rid, node.lid);
                    if inside && !any_inside {
                        continue;
                    }
                    at[node.end - s].push(arena.len());
                    arena.push(Partial {
                        parent: i,
                        node: q,
                        cost: cost + self.dict.connection(prev_rid, node.lid) + node.cost,
                        words: words + usize::from(node.start < self.frame.stem_end),
                    });
                }
            }
        }
        let mut done: Vec<(i32, usize)> = at[e - s]
            .iter()
            .filter(|&&i| self.bwd[arena[i].node] < INFINITE)
            .map(|&i| (arena[i].cost + self.bwd[arena[i].node], i))
            .collect();
        done.sort_unstable();
        done.truncate(MAX_FILLINGS);

        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut out: Vec<Filling> = Vec::new();
        for (cost, i) in done {
            let mut chain = Vec::new();
            let mut a = i;
            while a != NONE {
                chain.push(arena[a].node);
                a = arena[a].parent;
            }
            chain.reverse();
            let surface: String = chain.iter().map(|&k| self.nodes[k].surface).collect();
            let first = &self.nodes[chain[0]];
            let last = &self.nodes[*chain.last().unwrap()];
            let one_bunsetsu = !chain.windows(2).any(|w| self.boundary(w[0], w[1]));
            let inflected = one_bunsetsu
                && chain.iter().enumerate().any(|(j, &k)| {
                    let node = &self.nodes[k];
                    let kana_follows = node.surface.chars().last().is_some_and(is_hiragana)
                        || chain.get(j + 1).is_some_and(|&n| {
                            self.nodes[n]
                                .surface
                                .chars()
                                .next()
                                .is_some_and(is_hiragana)
                        });
                    node.kana.is_none()
                        && (self.grammar.inflects(node.lid) || self.grammar.inflects(node.rid))
                        && kana_follows
                });
            let one_word = chain.len() == 1 && first.kana != Some(Kana::Hiragana);
            let word_cost = if one_word { cost } else { INFINITE };
            let plain = if one_word && !inflected {
                cost
            } else {
                INFINITE
            };
            if let Some(&k) = seen.get(&surface) {
                // The same surface read another way. A candidate is a surface, so it is a word
                // of the reading when any reading of it is.
                out[k].word_cost = out[k].word_cost.min(word_cost);
                out[k].plain = out[k].plain.min(plain);
                continue;
            }
            let kana = chain
                .iter()
                .map(|&k| self.nodes[k].kana)
                .collect::<Option<Vec<Kana>>>()
                .and_then(|forms| forms.into_iter().max());
            seen.insert(surface.clone(), out.len());
            out.push(Filling {
                surface,
                rid: last.rid,
                cost,
                seg: cost,
                words: arena[i].words,
                kana,
                inflected,
                word_cost,
                plain,
                one_bunsetsu,
                tier: Tier::Fallback,
                learned: None,
                discount: 0,
            });
        }
        out
    }
}

/// The cheapest of several costs, one per POS id, in the order the ids were first offered.
#[derive(Default)]
struct Cheapest(Vec<(PosId, i32, usize)>);

impl Cheapest {
    fn offer(&mut self, id: PosId, cost: i32, node: usize) {
        match self.0.iter_mut().find(|(i, ..)| *i == id) {
            Some(entry) if cost < entry.1 => *entry = (id, cost, node),
            Some(_) => {}
            None => self.0.push((id, cost, node)),
        }
    }

    /// The cheapest offered cost plus `connect(id)`, and its node.
    fn cheapest(&self, connect: impl Fn(PosId) -> i32) -> (i32, usize) {
        let mut best = (INFINITE, NONE);
        for &(id, cost, node) in &self.0 {
            let total = cost + connect(id);
            if total < best.0 {
                best = (total, node);
            }
        }
        best
    }
}
