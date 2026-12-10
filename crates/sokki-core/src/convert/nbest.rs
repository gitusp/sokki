use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::lattice::{INFINITE, Lattice, Node, connect_right};
use super::{Candidate, Right};
use crate::dict::{PosId, SystemDict};

const MAX_CANDIDATES: usize = 50;
const MAX_POPS: usize = 5_000;
// Mozc's CandidateFilter thresholds.
const MIN_COST: i32 = 100;
const COST_OFFSET: i32 = 6907;
const STRUCTURE_OFFSET: i32 = 3453;
const MIN_STRUCTURE_OFFSET: i32 = 1151;
/// Added to the rank of a candidate of two or more words in a bunsetsu over the whole reading,
/// so that one word for the whole reading comes before a shorter word and a particle: 何 before
/// 名に, 此の before 子の.
const SPLIT_PENALTY: i32 = 1000;

pub(crate) struct Span<'a> {
    pub start: usize,
    pub end: usize,
    pub left_rid: PosId,
    pub right: &'a [Right],
    pub reject_inner_boundaries: bool,
    pub ends_bunsetsu: bool,
    pub whole_reading: bool,
}

impl Span<'_> {
    fn contains(&self, node: &Node) -> bool {
        node.start >= self.start && node.end <= self.end
    }

    fn joins(&self, dict: &SystemDict, left: &Node, right: &Node) -> bool {
        !self.reject_inner_boundaries || !dict.is_boundary(left.rid, right.lid)
    }
}

struct Partial {
    node: usize,
    next: Option<usize>,
    cost: i32,
}

struct Found {
    rank: i32,
    structure: i32,
    candidate: Candidate,
}

pub(crate) fn candidates(lat: &Lattice, dict: &SystemDict, span: &Span) -> Vec<Candidate> {
    let forward = forward_costs(lat, dict, span);
    let mut found = backward_search(lat, dict, span, &forward);
    found.sort_by_key(|f| f.rank);
    let Some(top) = found.first() else {
        return Vec::new();
    };
    let (top_rank, top_structure) = (top.rank.max(MIN_COST), top.structure.max(MIN_COST));
    found
        .into_iter()
        .filter(|f| {
            f.structure <= top_structure.max(MIN_STRUCTURE_OFFSET) + STRUCTURE_OFFSET
                && (f.rank <= top_rank + COST_OFFSET
                    || f.structure <= top_structure + MIN_STRUCTURE_OFFSET)
        })
        .map(|f| f.candidate)
        .collect()
}

fn forward_costs(lat: &Lattice, dict: &SystemDict, span: &Span) -> Vec<i32> {
    let nodes = &lat.nodes;
    let mut forward = vec![INFINITE; nodes.len()];
    for (k, node) in nodes.iter().enumerate() {
        if !span.contains(node) {
            continue;
        }
        if node.start == span.start {
            forward[k] = dict.connection(span.left_rid, node.lid) + node.cost;
            continue;
        }
        for &p in &lat.ending_at[node.start] {
            let prev = &nodes[p];
            if span.contains(prev) && forward[p] != INFINITE && span.joins(dict, prev, node) {
                let cost = forward[p] + dict.connection(prev.rid, node.lid) + node.cost;
                forward[k] = forward[k].min(cost);
            }
        }
    }
    forward
}

fn backward_search(lat: &Lattice, dict: &SystemDict, span: &Span, forward: &[i32]) -> Vec<Found> {
    let nodes = &lat.nodes;
    let mut partials = Vec::new();
    let mut queue = BinaryHeap::new();
    for &k in &lat.ending_at[span.end] {
        if span.contains(&nodes[k]) && forward[k] != INFINITE {
            let cost = connect_right(dict, nodes[k].rid, span.right);
            queue.push(Reverse((forward[k] + cost, partials.len())));
            partials.push(Partial {
                node: k,
                next: None,
                cost,
            });
        }
    }

    let mut found: Vec<Found> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut pops = 0;
    while let Some(Reverse((total, i))) = queue.pop() {
        pops += 1;
        if pops > MAX_POPS || seen.len() >= MAX_CANDIDATES {
            break;
        }
        let k = partials[i].node;
        let node = &nodes[k];
        if node.start == span.start {
            let path = complete(lat, dict, span, &partials, i, total);
            match seen.get(&path.candidate.surface) {
                Some(&j) if found[j].rank <= path.rank => {}
                Some(&j) => found[j] = path,
                None => {
                    seen.insert(path.candidate.surface.clone(), found.len());
                    found.push(path);
                }
            }
            continue;
        }
        for &p in &lat.ending_at[node.start] {
            let prev = &nodes[p];
            if span.contains(prev) && forward[p] != INFINITE && span.joins(dict, prev, node) {
                let cost = partials[i].cost + node.cost + dict.connection(prev.rid, node.lid);
                queue.push(Reverse((forward[p] + cost, partials.len())));
                partials.push(Partial {
                    node: p,
                    next: Some(i),
                    cost,
                });
            }
        }
    }
    found
}

fn complete(
    lat: &Lattice,
    dict: &SystemDict,
    span: &Span,
    partials: &[Partial],
    i: usize,
    total: i32,
) -> Found {
    let nodes = &lat.nodes;
    let first = &nodes[partials[i].node];
    let mut surface = String::new();
    let mut words = 0;
    let mut structure = 0;
    let mut rid = first.rid;
    let mut at = Some(i);
    let mut prev: Option<usize> = None;
    while let Some(j) = at {
        let node = &nodes[partials[j].node];
        if let Some(p) = prev {
            structure += dict.connection(nodes[p].rid, node.lid);
        }
        surface.push_str(&node.surface);
        words += node.base_cost;
        rid = node.rid;
        prev = Some(partials[j].node);
        at = partials[j].next;
    }
    let suffix = if span.ends_bunsetsu {
        dict.suffix_penalty(rid)
    } else {
        0
    };
    let split = if span.whole_reading && partials[i].next.is_some() {
        SPLIT_PENALTY
    } else {
        0
    };
    Found {
        rank: total + dict.prefix_penalty(first.lid) + suffix + split,
        structure,
        candidate: Candidate {
            surface,
            lid: first.lid,
            rid,
            cost: words + structure,
        },
    }
}
