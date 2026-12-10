use std::borrow::Cow;

use super::Right;
use super::history::History;
use crate::dict::{Entry, PosId, SystemDict};

const UNKNOWN_COST: i32 = 20_000;
const UNIGRAM_DISCOUNT: i32 = 3_000;
const BIGRAM_DISCOUNT: i32 = 3_000;
/// Mozc splits an inflected word right after the kana it inflects with, as 重かっ, so one char
/// covers it.
const MAX_OVERHANG: usize = 1;

pub(crate) const INFINITE: i32 = i32::MAX / 2;

#[derive(Clone, Debug)]
pub(crate) struct Node<'a> {
    pub start: usize,
    pub end: usize,
    pub lid: PosId,
    pub rid: PosId,
    pub cost: i32,
    pub base_cost: i32,
    pub surface: Cow<'a, str>,
}

pub(crate) struct Lattice<'a> {
    pub nodes: Vec<Node<'a>>,
    pub ending_at: Vec<Vec<usize>>,
    pub from: usize,
    pub len: usize,
}

pub(crate) struct Input<'a> {
    pub reading: &'a str,
    pub from: usize,
    pub left_text: &'a str,
    pub ends_bunsetsu: bool,
    pub okuri: Option<usize>,
}

pub(crate) fn char_starts(s: &str) -> Vec<usize> {
    s.char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(s.len()))
        .collect()
}

/// The cost of ending a path on a word with right id `rid`: the cheapest connection to one of
/// the ways `right` says the following text can start, plus that way's cost. An empty `right`
/// costs nothing.
pub(crate) fn connect_right(dict: &SystemDict, rid: PosId, right: &[Right]) -> i32 {
    right
        .iter()
        .map(|next| dict.connection(rid, next.lid) + next.cost)
        .min()
        .unwrap_or(0)
}

/// The char offset of each byte offset in `at`, the output of `char_starts`.
fn char_of_byte(at: &[usize]) -> Vec<usize> {
    let mut chars = vec![usize::MAX; at.last().map_or(0, |&len| len + 1)];
    for (c, &b) in at.iter().enumerate() {
        chars[b] = c;
    }
    chars
}

impl<'a> Node<'a> {
    fn word(start: usize, end: usize, e: Entry<'a>) -> Self {
        let cost = i32::from(e.cost);
        Node {
            start,
            end,
            lid: e.lid,
            rid: e.rid,
            cost,
            base_cost: cost,
            surface: Cow::Borrowed(e.surface),
        }
    }

    /// A one-char node for a char that starts no dictionary word, so that a path always exists.
    fn unknown(dict: &SystemDict, start: usize, surface: &'a str) -> Self {
        let id = dict.unknown_id();
        Node {
            start,
            end: start + 1,
            lid: id,
            rid: id,
            cost: UNKNOWN_COST,
            base_cost: UNKNOWN_COST,
            surface: Cow::Borrowed(surface),
        }
    }
}

impl<'a> Lattice<'a> {
    pub fn build(
        dict: &'a SystemDict,
        history: &History,
        input: &Input<'a>,
        keep: impl Fn(&Node) -> bool,
    ) -> Self {
        let reading = input.reading;
        let at = char_starts(reading);
        let len = at.len() - 1;
        let char_of_byte = char_of_byte(&at);

        let mut nodes = Vec::new();
        let push = |node: Node<'a>, nodes: &mut Vec<Node<'a>>| {
            if keep(&node) {
                nodes.push(node);
            }
        };
        for start in input.from..len {
            let first = nodes.len();
            dict.for_each_prefix(&reading[at[start]..], |bytes, e| {
                let end = char_of_byte[at[start] + bytes];
                push(Node::word(start, end, e), &mut nodes);
            });
            let uncut_word_crosses_okuri =
                |o: usize| start < o && nodes[first..].iter().any(|node| node.end == len);
            if input.okuri.is_some_and(|o| !uncut_word_crosses_okuri(o)) {
                dict.for_each_extension(&reading[at[start]..], MAX_OVERHANG, |rest, e| {
                    if let Some(surface) = e.surface.strip_suffix(rest) {
                        let node = Node {
                            surface: Cow::Borrowed(surface),
                            ..Node::word(start, len, e)
                        };
                        push(node, &mut nodes);
                    }
                });
            }
            let last = len.min(start + history.max_reading_chars());
            for end in start + 1..=last {
                let span = &reading[at[start]..at[end]];
                for u in history.unigrams(span) {
                    let mut cost = u.cost - UNIGRAM_DISCOUNT;
                    if start == input.from
                        && history
                            .bigram_used(input.left_text, span, &u.surface)
                            .is_some()
                    {
                        cost -= BIGRAM_DISCOUNT;
                    }
                    let node = Node {
                        start,
                        end,
                        lid: u.lid,
                        rid: u.rid,
                        cost,
                        base_cost: u.cost,
                        surface: Cow::Owned(u.surface.clone()),
                    };
                    push(node, &mut nodes);
                }
            }
            if nodes.len() == first {
                let surface = &reading[at[start]..at[start + 1]];
                push(Node::unknown(dict, start, surface), &mut nodes);
            }
        }

        // As Mozc's ApplyPrefixSuffixPenalty: the input should not start or end mid-bunsetsu.
        for node in &mut nodes {
            if node.start == input.from {
                node.cost += dict.prefix_penalty(node.lid);
            }
            if node.end == len && input.ends_bunsetsu {
                node.cost += dict.suffix_penalty(node.rid);
            }
        }
        Lattice::index(nodes, input.from, len)
    }

    /// Words whose surfaces spell `text`, for analyzing the client's text around a conversion.
    /// A char that starts no word gets an unknown-word node, as in a reading lattice.
    pub fn of_surfaces(dict: &'a SystemDict, text: &'a str) -> Self {
        let at = char_starts(text);
        let len = at.len() - 1;
        let char_of_byte = char_of_byte(&at);
        let mut nodes = Vec::new();
        for start in 0..len {
            let first = nodes.len();
            dict.for_each_surface_prefix(&text[at[start]..], |bytes, e| {
                nodes.push(Node::word(start, char_of_byte[at[start] + bytes], e));
            });
            if nodes.len() == first {
                let surface = &text[at[start]..at[start + 1]];
                nodes.push(Node::unknown(dict, start, surface));
            }
        }
        Lattice::index(nodes, 0, len)
    }

    fn index(nodes: Vec<Node<'a>>, from: usize, len: usize) -> Self {
        debug_assert!(
            nodes.is_sorted_by_key(|node| node.start),
            "best_path and nbest's forward pass visit nodes in start order"
        );
        let mut ending_at = vec![Vec::new(); len + 1];
        for (k, node) in nodes.iter().enumerate() {
            ending_at[node.end].push(k);
        }
        Lattice {
            nodes,
            ending_at,
            from,
            len,
        }
    }

    /// For each node, the cost of the cheapest path from it to the end, its own cost included.
    /// Nothing is charged past the end.
    pub fn costs_to_end(&self, dict: &SystemDict) -> Vec<i32> {
        let nodes = &self.nodes;
        let mut rest = vec![INFINITE; nodes.len()];
        for k in (0..nodes.len()).rev() {
            let node = &nodes[k];
            let first = nodes.partition_point(|n| n.start < node.end);
            let next = (first..nodes.len())
                .take_while(|&n| nodes[n].start == node.end)
                .map(|n| dict.connection(node.rid, nodes[n].lid) + rest[n])
                .min();
            rest[k] = match next {
                Some(cost) => node.cost + cost,
                None if node.end == self.len => node.cost,
                None => INFINITE,
            };
        }
        rest
    }

    /// The cheapest path from `from` to the end. `left` is the right id of what comes before,
    /// 0 for BOS. `right` is what comes after, as `connect_right` takes it. `None` and an empty
    /// `right` add no cost on their side, for text cut out of a longer text.
    pub fn best_path(
        &self,
        dict: &SystemDict,
        left: Option<PosId>,
        right: &[Right],
    ) -> Option<Vec<usize>> {
        let nodes = &self.nodes;
        let mut best = vec![INFINITE; nodes.len()];
        let mut back = vec![usize::MAX; nodes.len()];
        for (k, node) in nodes.iter().enumerate() {
            if node.start == self.from {
                best[k] = left.map_or(0, |rid| dict.connection(rid, node.lid)) + node.cost;
                continue;
            }
            for &p in &self.ending_at[node.start] {
                if best[p] == INFINITE {
                    continue;
                }
                let cost = best[p] + dict.connection(nodes[p].rid, node.lid) + node.cost;
                if cost < best[k] {
                    best[k] = cost;
                    back[k] = p;
                }
            }
        }
        let mut k = *self.ending_at[self.len]
            .iter()
            .filter(|&&k| best[k] != INFINITE)
            .min_by_key(|&&k| best[k] + connect_right(dict, nodes[k].rid, right))?;
        let mut path = vec![k];
        while back[k] != usize::MAX {
            k = back[k];
            path.push(k);
        }
        path.reverse();
        Some(path)
    }
}
