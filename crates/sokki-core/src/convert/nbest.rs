use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::Candidate;
use super::lattice::{INFINITE, Lattice};
use crate::dict::{PosId, SystemDict};

/// Distinct surfaces gathered per bunsetsu.
const MAX_CANDIDATES: usize = 50;
/// Partial paths popped per bunsetsu before giving up on more.
const MAX_POPS: usize = 5_000;
// Mozc's CandidateFilter thresholds. A candidate goes when its inner connections cost far more
// than the best candidate's, or when both its cost and its inner connections do.
const MIN_COST: i32 = 100;
const COST_OFFSET: i32 = 6907;
const STRUCTURE_OFFSET: i32 = 3453;
const MIN_STRUCTURE_OFFSET: i32 = 1151;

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

/// A complete path through the bunsetsu.
struct Found {
    /// Full path cost, with `boundary.def` penalties for the bunsetsu's ends.
    rank: i32,
    /// Sum of the connections between the path's words.
    structure: i32,
    candidate: Candidate,
}

/// Distinct surfaces for one bunsetsu, cheapest first. A forward pass gives each node the exact
/// cheapest cost from the left context; A* then walks back from the right end with that as the
/// heuristic, so complete paths come out in cost order. Ranking adds `boundary.def` penalties,
/// and multi-word paths far worse than the best are dropped, as Mozc's CandidateFilter does.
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

    let mut found: Vec<Found> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut pops = 0;
    while let Some(Reverse((total, i))) = queue.pop() {
        pops += 1;
        if pops > MAX_POPS || seen.len() >= MAX_CANDIDATES {
            break;
        }
        let k = partials[i].node;
        if nodes[k].start == span.start {
            let (candidate, structure) = complete(lat, dict, &partials, i);
            let rank =
                total + dict.prefix_penalty(candidate.lid) + dict.suffix_penalty(candidate.rid);
            let path = Found {
                rank,
                structure,
                candidate,
            };
            match seen.get(&path.candidate.surface) {
                Some(&j) if found[j].rank <= rank => {}
                Some(&j) => found[j] = path,
                None => {
                    seen.insert(path.candidate.surface.clone(), found.len());
                    found.push(path);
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

/// The candidate for the complete path that starts at partial `i`, and the path's structure
/// cost. The candidate's cost is the word costs before learning plus the structure cost.
fn complete(lat: &Lattice, dict: &SystemDict, partials: &[Partial], i: usize) -> (Candidate, i32) {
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
    let candidate = Candidate {
        surface,
        lid: first.lid,
        rid,
        cost: words + structure,
    };
    (candidate, structure)
}
