mod history;
#[cfg(test)]
pub(crate) mod testing;

pub use history::History;

use std::path::PathBuf;
use std::sync::Mutex;

use crate::dict::{PosId, SystemDict};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub surface: String,
    /// Left id of the first word, used to connect from the previous bunsetsu.
    pub lid: PosId,
    /// Right id of the last word, used to connect to the next bunsetsu.
    pub rid: PosId,
    pub cost: i32,
}

/// One bunsetsu of a conversion. `start..end` are char offsets into the reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub start: usize,
    pub end: usize,
    /// Best first. Never empty: the hiragana and katakana forms of the reading are always present.
    pub candidates: Vec<Candidate>,
}

/// What precedes the text being converted: the last bunsetsu's surface and right id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left<'a> {
    pub text: &'a str,
    pub rid: PosId,
}

/// Committed text to the left of the cursor, as the converter understands it. Owned by a session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    bunsetsu: String,
    rid: PosId,
}

impl Context {
    pub fn left(&self) -> Left<'_> {
        Left {
            text: &self.bunsetsu,
            rid: self.rid,
        }
    }

    /// Forgets the left context, as after a focus change or a cursor jump.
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
    /// Char offset where SKK okurigana starts. The word covering it must keep the okurigana as kana.
    pub okuri: Option<usize>,
    pub left: Left<'a>,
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

    /// Segments `reading[from..]` into bunsetsu and ranks candidates for each one, using the left
    /// context, the neighbouring bunsetsu, and the learning history.
    pub fn convert(&self, req: &Request) -> Vec<Segment> {
        let _ = (req, &self.dict);
        todo!()
    }

    /// Learns the chosen candidates and advances `ctx` past them.
    /// Each pair is a segment's reading and the candidate the user committed for it.
    pub fn commit(&self, ctx: &mut Context, chosen: &[(&str, &Candidate)]) {
        let _ = (ctx, chosen);
        todo!()
    }

    /// Advances `ctx` past text the user typed without converting, such as kana or ASCII.
    pub fn commit_direct(&self, ctx: &mut Context, text: &str) {
        let _ = (ctx, text);
        todo!()
    }

    pub fn save_history(&self) -> std::io::Result<()> {
        let _ = (&self.history, &self.history_path);
        todo!()
    }
}
