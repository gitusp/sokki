use super::lattice::{Lattice, char_starts};
use super::{Converter, EOS, Left, Right};
use crate::dict::PosId;

/// How many chars of the client's text the analysis reads on each side of a conversion.
const CONTEXT_CHARS: usize = 30;

/// The client's text around a conversion, reduced to what the converter uses. The default is
/// an empty text field: BOS on the left and EOS on the right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    /// Surface of the last bunsetsu before the conversion, the bigram key of its first segment.
    pub left_bunsetsu: String,
    /// Right id of the last word before the conversion.
    pub left_rid: PosId,
    /// The ways the text after the conversion can start.
    pub right: Vec<Right>,
}

impl Default for Context {
    fn default() -> Self {
        Context {
            left_bunsetsu: String::new(),
            left_rid: 0,
            right: EOS.to_vec(),
        }
    }
}

impl Context {
    pub fn left(&self) -> Left<'_> {
        Left {
            text: &self.left_bunsetsu,
            rid: self.left_rid,
        }
    }
}

impl Converter {
    /// Analyzes the client's text around a conversion. `before` ends where the reading starts,
    /// and `after` starts where the reading ends.
    ///
    /// Each side stops at whitespace, line breaks included, and at `CONTEXT_CHARS` chars from
    /// the conversion. Its words are found by surface. The left context is the right id of the
    /// last word and the surface of the last bunsetsu. The right context is every left id the
    /// first word can have, each with the cost of the best parse that starts with it, since
    /// only the conversion's last word can tell which one is right. An empty side stays BOS or
    /// EOS.
    pub fn context(&self, before: &str, after: &str) -> Context {
        let mut ctx = Context::default();
        let before = tail(before);
        if !before.is_empty() {
            let lat = Lattice::of_surfaces(&self.dict, before);
            let path = lat
                .best_path(&self.dict, None, &[])
                .expect("unknown nodes leave no position without a path");
            let nodes = &lat.nodes;
            let last = path
                .windows(2)
                .rposition(|w| self.dict.is_boundary(nodes[w[0]].rid, nodes[w[1]].lid))
                .map_or(0, |i| i + 1);
            let at = char_starts(before);
            ctx.left_bunsetsu = before[at[nodes[path[last]].start]..].to_string();
            ctx.left_rid = nodes[path[path.len() - 1]].rid;
        }
        let after = head(after);
        if !after.is_empty() {
            let lat = Lattice::of_surfaces(&self.dict, after);
            let rest = lat.costs_to_end(&self.dict);
            let mut starts: Vec<Right> = Vec::new();
            for (node, &cost) in lat
                .nodes
                .iter()
                .zip(&rest)
                .take_while(|(n, _)| n.start == 0)
            {
                match starts.iter_mut().find(|s| s.lid == node.lid) {
                    Some(start) => start.cost = start.cost.min(cost),
                    None => starts.push(Right {
                        lid: node.lid,
                        cost,
                    }),
                }
            }
            let cheapest = starts.iter().map(|s| s.cost).min().unwrap_or(0);
            for start in &mut starts {
                start.cost -= cheapest;
            }
            ctx.right = starts;
        }
        ctx
    }
}

/// The end of `text` after its last whitespace, at most `CONTEXT_CHARS` chars long.
fn tail(text: &str) -> &str {
    let line = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    let skip = line.chars().count().saturating_sub(CONTEXT_CHARS);
    let start = line.char_indices().nth(skip).map_or(line.len(), |(b, _)| b);
    &line[start..]
}

/// The start of `text` before its first whitespace, at most `CONTEXT_CHARS` chars long.
fn head(text: &str) -> &str {
    let line = text.split(char::is_whitespace).next().unwrap_or_default();
    let end = line
        .char_indices()
        .nth(CONTEXT_CHARS)
        .map_or(line.len(), |(b, _)| b);
    &line[..end]
}
