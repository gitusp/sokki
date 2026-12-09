use std::path::Path;

/// A Mozc part-of-speech id from `id.def`. 0 is BOS/EOS.
pub type PosId = u16;

/// The compiled system dictionary (`system.dict`), memory-mapped.
///
/// One file holds the reading index, entries, surfaces, the connection matrix, the bunsetsu
/// boundary table, and the prefix and suffix penalties, all derived from Mozc's OSS data.
pub struct SystemDict {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub lid: PosId,
    pub rid: PosId,
    pub cost: i16,
    pub surface: &'a str,
}

#[derive(Debug, thiserror::Error)]
pub enum DictError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("not a sokki dictionary, or built by an incompatible version")]
    BadFormat,
    #[error("{file} line {line}: {reason}")]
    Source {
        file: String,
        line: usize,
        reason: String,
    },
}

/// Mozc `src/data/dictionary_oss` and `src/data/rules` files, as text.
pub struct MozcSource {
    pub id_def: String,
    pub connection_single_column: String,
    pub dictionaries: Vec<String>,
    pub segmenter_def: String,
    pub boundary_def: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildStats {
    pub entries: usize,
    pub readings: usize,
    pub pos_ids: usize,
}

/// Compiles Mozc sources into the `system.dict` byte format.
pub fn build(src: &MozcSource, out: &mut impl std::io::Write) -> Result<BuildStats, DictError> {
    let _ = (src, out);
    todo!()
}

impl SystemDict {
    pub fn open(path: &Path) -> Result<Self, DictError> {
        let _ = path;
        todo!()
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, DictError> {
        let _ = bytes;
        todo!()
    }

    /// Calls `f(end, entry)` for every entry whose reading is a prefix of `text`, where `end`
    /// is the byte length of that reading.
    pub fn for_each_prefix<'a>(&'a self, text: &str, f: impl FnMut(usize, Entry<'a>)) {
        let _ = (text, f);
        todo!()
    }

    /// Cost of connecting a node whose right id is `rid` to a node whose left id is `lid`.
    pub fn connection(&self, rid: PosId, lid: PosId) -> i32 {
        let _ = (rid, lid);
        todo!()
    }

    /// Whether Mozc's `segmenter.def` puts a bunsetsu boundary between `rid` and `lid`.
    pub fn is_boundary(&self, rid: PosId, lid: PosId) -> bool {
        let _ = (rid, lid);
        todo!()
    }

    /// `boundary.def` PREFIX penalty for a bunsetsu that starts with `lid`.
    pub fn prefix_penalty(&self, lid: PosId) -> i32 {
        let _ = lid;
        todo!()
    }

    /// `boundary.def` SUFFIX penalty for a bunsetsu that ends with `rid`.
    pub fn suffix_penalty(&self, rid: PosId) -> i32 {
        let _ = rid;
        todo!()
    }
}
