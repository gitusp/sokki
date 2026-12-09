use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::Candidate;
use super::lattice::{INFINITE, Lattice};
use crate::dict::{PosId, SystemDict};

/// Distinct surfaces gathered per bunsetsu.
const MAX_CANDIDATES: usize = 50;
/// Partial paths popped per bunsetsu before giving up on more.
const MAX_POPS: usize = 5_000;

/// One bunsetsu `start..end` of a lattice and what surrounds it.
pub(crate) struct Span {
    pub start: usize,
    pub end: usize,
    /// Right id of whatever precedes the bunsetsu.
    pub left_rid: PosId,
    /// Left id of whatever follows it, 0 for EOS.
    pub right_lid: PosId,
    /// Reject paths with a bunsetsu boundary inside. Off for a span the user sized.
    pub strict: bool,
}

/// A path being extended leftward from the end of the span.
struct Partial {
    node: usize,
    /// The partial path to the right of `node`.
    next: Option<usize>,
    /// Cost of everything right of `node`, its connection to the next node included.
    cost: i32,
}

/// Distinct surfaces for one bunsetsu, cheapest first. A forward pass gives each node the exact
/// cheapest cost from the left context; A* then walks back from the right end with that as the
/// heuristic, so complete paths come out in cost order. Ranking adds `boundary.def` penalties.
pub(crate) fn candidates(lat: &Lattice, dict: &SystemDict, span: &Span) -> Vec<Candidate> {
    let nodes = &lat.nodes;
    let inside = |k: usize| nodes[k].start >= span.start && nodes[k].end <= span.end;
    let joins = |p: usize, k: usize| !span.strict || !dict.is_boundary(nodes[p].rid, nodes[k].lid);

    let mut forward = vec![INFINITE; nodes.len()];
    for k in (0..nodes.len()).filter(|&k| inside(k)) {
        let node = &nodes[k];
        if node.start == span.start {
            forward[k] = dict.connection(span.left_rid, node.lid) + node.cost;
            continue;
        }
        for &p in &lat.ending_at[node.start] {
            if inside(p) && forward[p] != INFINITE && joins(p, k) {
                let cost = forward[p] + dict.connection(nodes[p].rid, node.lid) + node.cost;
                forward[k] = forward[k].min(cost);
            }
        }
    }

    let mut partials = Vec::new();
    let mut queue = BinaryHeap::new();
    for &k in &lat.ending_at[span.end] {
        if inside(k) && forward[k] != INFINITE {
            let cost = dict.connection(nodes[k].rid, span.right_lid);
            queue.push(Reverse((forward[k] + cost, partials.len())));
            partials.push(Partial {
                node: k,
                next: None,
                cost,
            });
        }
    }

    let mut found: Vec<(i32, Candidate)> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut pops = 0;
    while let Some(Reverse((total, i))) = queue.pop() {
        pops += 1;
        if pops > MAX_POPS || seen.len() >= MAX_CANDIDATES {
            break;
        }
        let k = partials[i].node;
        if nodes[k].start == span.start {
            let candidate = complete(lat, dict, &partials, i);
            let rank =
                total + dict.prefix_penalty(candidate.lid) + dict.suffix_penalty(candidate.rid);
            match seen.get(&candidate.surface) {
                Some(&j) if found[j].0 <= rank => {}
                Some(&j) => found[j] = (rank, candidate),
                None => {
                    seen.insert(candidate.surface.clone(), found.len());
                    found.push((rank, candidate));
                }
            }
            continue;
        }
        for &p in &lat.ending_at[nodes[k].start] {
            if inside(p) && forward[p] != INFINITE && joins(p, k) {
                let cost =
                    partials[i].cost + nodes[k].cost + dict.connection(nodes[p].rid, nodes[k].lid);
                queue.push(Reverse((forward[p] + cost, partials.len())));
                partials.push(Partial {
                    node: p,
                    next: Some(i),
                    cost,
                });
            }
        }
    }
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, c)| c).collect()
}

/// The candidate for the complete path that starts at partial `i`. Its cost is the word costs
/// before learning plus the connections inside the bunsetsu.
fn complete(lat: &Lattice, dict: &SystemDict, partials: &[Partial], i: usize) -> Candidate {
    let nodes = &lat.nodes;
    let first = &nodes[partials[i].node];
    let mut surface = String::new();
    let mut cost = 0;
    let mut rid = first.rid;
    let mut at = Some(i);
    let mut prev: Option<usize> = None;
    while let Some(j) = at {
        let node = &nodes[partials[j].node];
        if let Some(p) = prev {
            cost += dict.connection(nodes[p].rid, node.lid);
        }
        surface.push_str(&node.surface);
        cost += node.base_cost;
        rid = node.rid;
        prev = Some(partials[j].node);
        at = partials[j].next;
    }
    Candidate {
        surface,
        lid: first.lid,
        rid,
        cost,
    }
}
