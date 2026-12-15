use std::collections::{BinaryHeap, HashMap};

use super::grammar::{Grammar, is_hiragana};
use super::rank::{Filling, Tier};
use crate::dict::{PosId, SystemDict};
use crate::kana::chars;

pub(crate) const INFINITE: i32 = i32::MAX / 4;
const NONE: usize = usize::MAX;
const BEAM: usize = 40;
const MAX_FILLINGS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    /// Words that are all the kana typed are katakana when any of them is.
    fn of_words(words: impl IntoIterator<Item = Option<Kana>>) -> Option<Kana> {
        let mut all = None;
        for kana in words {
            all = match (all, kana?) {
                (Some(Kana::Katakana), _) | (_, Kana::Katakana) => Some(Kana::Katakana),
                _ => Some(Kana::Hiragana),
            };
        }
        all
    }
}

pub(crate) struct Node<'a> {
    pub start: usize,
    pub end: usize,
    pub lid: PosId,
    pub rid: PosId,
    pub cost: i32,
    pub surface: &'a str,
    pub runs_on: bool,
    pub kana: Option<Kana>,
}

pub(crate) struct Frame {
    pub from: usize,
    pub len: usize,
    pub left: PosId,
    pub cut: Option<usize>,
    pub okuri: Option<usize>,
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
struct Partial {
    cost: i32,
    insertion_order: usize,
    parent: usize,
    node: usize,
    stem_words: usize,
}

pub(crate) struct Lattice<'a> {
    dict: &'a SystemDict,
    grammar: &'a Grammar,
    frame: Frame,
    nodes: Vec<Node<'a>>,
    starts: Vec<Vec<usize>>,
    ends: Vec<Vec<usize>>,
    fwd: Vec<i32>,
    bwd: Vec<i32>,
    back: Vec<usize>,
    next: Vec<usize>,
}

impl<'a> Lattice<'a> {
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
        debug_assert!(starts[frame.from..frame.len].iter().all(|s| !s.is_empty()));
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

    pub fn spans(&self, s: usize, e: usize) -> bool {
        self.starts[s].iter().any(|&k| self.nodes[k].end == e)
    }

    fn left_cost(&self, lid: PosId) -> i32 {
        self.dict.connection(self.frame.left, lid) + self.dict.prefix_penalty(lid)
    }

    fn right_cost(&self, node: &Node) -> i32 {
        match self.frame.okuri {
            Some(_) if node.runs_on => 0,
            Some(_) => self.grammar.follow(node.rid),
            None => self.dict.connection(node.rid, 0) + self.dict.suffix_penalty(node.rid),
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
                    let node = &self.nodes[q];
                    best_by_lid.offer(node.lid, node.cost + self.bwd[q], q);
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

    pub fn boundary(&self, p: usize, q: usize) -> bool {
        let (a, b) = (&self.nodes[p], &self.nodes[q]);
        self.frame.cut == Some(a.end) || self.dict.is_boundary(a.rid, b.lid)
    }

    pub fn best_path(&self) -> (Vec<usize>, i32) {
        let mut best = (INFINITE, NONE);
        for &q in &self.starts[self.frame.from] {
            if self.fwd[q] < INFINITE {
                let cost = self.fwd[q] + self.bwd[q];
                if cost < best.0 {
                    best = (cost, q);
                }
            }
        }
        (self.follow_next(best.1), best.0)
    }

    pub fn best_split_path(&self) -> (Vec<usize>, i32) {
        let mut best = (INFINITE, NONE, NONE);
        for pos in self.frame.from + 1..self.frame.len {
            for &p in &self.ends[pos] {
                if self.fwd[p] >= INFINITE {
                    continue;
                }
                for &q in &self.starts[pos] {
                    if !self.boundary(p, q) {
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

    pub fn fillings(&self, s: usize, e: usize, any_inside: bool) -> Vec<Filling> {
        let mut arena = Vec::new();
        let mut at = vec![BinaryHeap::new(); e - s + 1];
        let mut insertion_order = 0;
        let mut offer =
            |at: &mut [BinaryHeap<Partial>], parent, q: usize, mut cost: i32, stem_words| {
                let end = self.nodes[q].end;
                let bucket = &mut at[end - s];
                let limit = if end == e {
                    cost += self.bwd[q];
                    MAX_FILLINGS
                } else {
                    BEAM
                };
                insertion_order += 1;
                let path = Partial {
                    cost,
                    insertion_order,
                    parent,
                    node: q,
                    stem_words,
                };
                if bucket.len() < limit {
                    bucket.push(path);
                } else if path < *bucket.peek().unwrap() {
                    *bucket.peek_mut().unwrap() = path;
                }
            };
        let ordered = |bucket: BinaryHeap<Partial>| {
            let mut paths = bucket.into_vec();
            paths.sort_unstable();
            paths
        };
        for &q in &self.starts[s] {
            let node = &self.nodes[q];
            if node.end > e || self.fwd[q] >= INFINITE {
                continue;
            }
            offer(&mut at, NONE, q, self.fwd[q], 1);
        }
        for x in s + 1..e {
            let bucket = std::mem::take(&mut at[x - s]);
            for path in ordered(bucket) {
                let i = arena.len();
                arena.push((path.node, path.parent));
                let prev_rid = self.nodes[path.node].rid;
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
                    offer(
                        &mut at,
                        i,
                        q,
                        path.cost + self.dict.connection(prev_rid, node.lid) + node.cost,
                        path.stem_words
                            + usize::from(self.frame.okuri.is_none_or(|k| node.start < k)),
                    );
                }
            }
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut out: Vec<Filling> = Vec::new();
        let mut chain = Vec::new();
        for path in ordered(at.pop().unwrap()) {
            let cost = path.cost;
            chain.clear();
            chain.push(path.node);
            let mut a = path.parent;
            while a != NONE {
                let (node, parent) = arena[a];
                chain.push(node);
                a = parent;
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
            let plain_word_cost = if one_word && !inflected {
                cost
            } else {
                INFINITE
            };
            if let Some(&k) = seen.get(&surface) {
                out[k].word_cost = out[k].word_cost.min(word_cost);
                out[k].plain_word_cost = out[k].plain_word_cost.min(plain_word_cost);
                continue;
            }
            let kana = Kana::of_words(chain.iter().map(|&k| self.nodes[k].kana));
            seen.insert(surface.clone(), out.len());
            out.push(Filling {
                surface,
                rid: last.rid,
                cost,
                unit_cost: cost,
                stem_words: path.stem_words,
                kana,
                inflected,
                word_cost,
                plain_word_cost,
                one_bunsetsu,
                tier: Tier::Fallback,
                learned: None,
                discount: 0,
            });
        }
        out
    }
}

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
