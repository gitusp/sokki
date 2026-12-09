use std::borrow::Cow;

use super::history::History;
use crate::dict::{PosId, SystemDict};

const UNKNOWN_COST: i32 = 20_000;
const UNIGRAM_DISCOUNT: i32 = 3_000;
const BIGRAM_DISCOUNT: i32 = 3_000;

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
    pub text: &'a str,
    pub from: usize,
    pub left_text: &'a str,
}

pub(crate) fn char_starts(s: &str) -> Vec<usize> {
    s.char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(s.len()))
        .collect()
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
        let text_at = char_starts(input.text);
        let len = at.len() - 1;
        debug_assert_eq!(text_at.len(), at.len());
        let mut char_of_byte = vec![usize::MAX; reading.len() + 1];
        for (c, &b) in at.iter().enumerate() {
            char_of_byte[b] = c;
        }

        let mut nodes = Vec::new();
        let push = |node: Node<'a>, nodes: &mut Vec<Node<'a>>| {
            if keep(&node) {
                nodes.push(node);
            }
        };
        for start in input.from..len {
            let first = nodes.len();
            dict.for_each_prefix(&reading[at[start]..], |bytes, e| {
                let cost = i32::from(e.cost);
                let node = Node {
                    start,
                    end: char_of_byte[at[start] + bytes],
                    lid: e.lid,
                    rid: e.rid,
                    cost,
                    base_cost: cost,
                    surface: Cow::Borrowed(e.surface),
                };
                push(node, &mut nodes);
            });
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
                let id = dict.unknown_id();
                let node = Node {
                    start,
                    end: start + 1,
                    lid: id,
                    rid: id,
                    cost: UNKNOWN_COST,
                    base_cost: UNKNOWN_COST,
                    surface: Cow::Borrowed(&input.text[text_at[start]..text_at[start + 1]]),
                };
                push(node, &mut nodes);
            }
        }

        // As Mozc's ApplyPrefixSuffixPenalty: the input should not start or end mid-bunsetsu.
        for node in &mut nodes {
            if node.start == input.from {
                node.cost += dict.prefix_penalty(node.lid);
            }
            if node.end == len {
                node.cost += dict.suffix_penalty(node.rid);
            }
        }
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
            from: input.from,
            len,
        }
    }

    pub fn best_path(&self, dict: &SystemDict, left_rid: PosId) -> Option<Vec<usize>> {
        let nodes = &self.nodes;
        let mut best = vec![INFINITE; nodes.len()];
        let mut back = vec![usize::MAX; nodes.len()];
        for (k, node) in nodes.iter().enumerate() {
            if node.start == self.from {
                best[k] = dict.connection(left_rid, node.lid) + node.cost;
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
            .min_by_key(|&&k| best[k] + dict.connection(nodes[k].rid, 0))?;
        let mut path = vec![k];
        while back[k] != usize::MAX {
            k = back[k];
            path.push(k);
        }
        path.reverse();
        Some(path)
    }
}
