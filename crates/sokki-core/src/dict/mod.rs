mod build;
#[cfg(test)]
mod tests;

pub use build::build;

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

/// A Mozc part-of-speech id from `id.def`. 0 is BOS/EOS.
pub type PosId = u16;

// `system.dict` layout. All integers are little-endian.
//
// header: magic, version u32, POS id count u32, unknown-word POS id u32, padding u32,
//         then one (offset u64, length u64) pair per section, in `Section` order.
// index:     fst::Map from reading to (first entry << 16 | entry count)
// entries:   ENTRY_LEN-byte records (lid u16, rid u16, cost i16, surface length u16,
//            surface offset u32), sorted by reading, then cost
// surfaces:  UTF-8 surface bytes
// matrix:    i16 connection costs, rid-major
// boundary:  one bit per (rid, lid), rid-major, set when segmenter.def puts a boundary there
// penalties: (prefix u16, suffix u16) per POS id, from boundary.def
const MAGIC: &[u8; 8] = b"SOKKIDIC";
const VERSION: u32 = 1;
const SECTIONS: usize = 6;
const HEADER_LEN: usize = 24 + SECTIONS * 16;
const ENTRY_LEN: usize = 12;

#[derive(Clone, Copy)]
enum Section {
    Index,
    Entries,
    Surfaces,
    Matrix,
    Boundary,
    Penalties,
}

/// The compiled system dictionary (`system.dict`), memory-mapped.
///
/// One file holds the reading index, entries, surfaces, the connection matrix, the bunsetsu
/// boundary table, and the prefix and suffix penalties, all derived from Mozc's OSS data.
pub struct SystemDict {
    bytes: Arc<Bytes>,
    index: fst::raw::Fst<SectionBytes>,
    entries: Range<usize>,
    surfaces: Range<usize>,
    matrix: Range<usize>,
    boundary: Range<usize>,
    penalties: Range<usize>,
    pos_count: usize,
    unknown_id: PosId,
}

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

enum Bytes {
    Mapped(memmap2::Mmap),
    Owned(Vec<u8>),
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        match self {
            Bytes::Mapped(m) => m,
            Bytes::Owned(v) => v,
        }
    }
}

/// One section of the file, owned so that `fst` can hold it.
struct SectionBytes {
    bytes: Arc<Bytes>,
    range: Range<usize>,
}

impl AsRef<[u8]> for SectionBytes {
    fn as_ref(&self) -> &[u8] {
        &self.bytes.as_ref().as_ref()[self.range.clone()]
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

impl SystemDict {
    pub fn open(path: &Path) -> Result<Self, DictError> {
        let file = std::fs::File::open(path)?;
        // SAFETY: `sokki dict build` replaces the file by renaming, never by writing in place,
        // so the mapped bytes do not change under us.
        let map = unsafe { memmap2::Mmap::map(&file)? };
        Self::parse(Bytes::Mapped(map))
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, DictError> {
        Self::parse(Bytes::Owned(bytes))
    }

    fn parse(bytes: Bytes) -> Result<Self, DictError> {
        let b = bytes.as_ref();
        if b.len() < HEADER_LEN || &b[..8] != MAGIC || u32_at(b, 8) != VERSION {
            return Err(DictError::BadFormat);
        }
        let pos_count = u32_at(b, 12) as usize;
        let unknown_id = u32_at(b, 16) as usize;
        let section = |s: Section| -> Result<Range<usize>, DictError> {
            let at = 24 + s as usize * 16;
            let start = usize::try_from(u64_at(b, at)).map_err(|_| DictError::BadFormat)?;
            let len = usize::try_from(u64_at(b, at + 8)).map_err(|_| DictError::BadFormat)?;
            match start.checked_add(len) {
                Some(end) if end <= b.len() => Ok(start..end),
                _ => Err(DictError::BadFormat),
            }
        };
        let index = section(Section::Index)?;
        let entries = section(Section::Entries)?;
        let surfaces = section(Section::Surfaces)?;
        let matrix = section(Section::Matrix)?;
        let boundary = section(Section::Boundary)?;
        let penalties = section(Section::Penalties)?;
        let cells = pos_count * pos_count;
        if pos_count == 0
            || pos_count > usize::from(PosId::MAX)
            || unknown_id >= pos_count
            || entries.len() % ENTRY_LEN != 0
            || matrix.len() != cells * 2
            || boundary.len() != cells.div_ceil(8)
            || penalties.len() != pos_count * 4
        {
            return Err(DictError::BadFormat);
        }
        let bytes = Arc::new(bytes);
        let index = fst::raw::Fst::new(SectionBytes {
            bytes: bytes.clone(),
            range: index,
        })
        .map_err(|_| DictError::BadFormat)?;
        Ok(SystemDict {
            bytes,
            index,
            entries,
            surfaces,
            matrix,
            boundary,
            penalties,
            pos_count,
            unknown_id: unknown_id as PosId,
        })
    }

    fn data(&self) -> &[u8] {
        self.bytes.as_ref().as_ref()
    }

    /// Calls `f(end, entry)` for every entry whose reading is a prefix of `text`, where `end`
    /// is the byte length of that reading.
    pub fn for_each_prefix<'a>(&'a self, text: &str, mut f: impl FnMut(usize, Entry<'a>)) {
        let fst = &self.index;
        let mut node = fst.root();
        let mut out = fst::raw::Output::zero();
        for (i, &byte) in text.as_bytes().iter().enumerate() {
            let Some(t) = node.find_input(byte) else {
                return;
            };
            let t = node.transition(t);
            out = out.cat(t.out);
            node = fst.node(t.addr);
            if node.is_final() {
                let packed = out.cat(node.final_output()).value();
                self.for_each_entry(packed, |e| f(i + 1, e));
            }
        }
    }

    /// Entries are checked as they are read, so a damaged file loses entries instead of panicking.
    fn for_each_entry<'a>(&'a self, packed: u64, mut f: impl FnMut(Entry<'a>)) {
        let data = self.data();
        let entries = &data[self.entries.clone()];
        let surfaces = &data[self.surfaces.clone()];
        let first = (packed >> 16) as usize;
        let count = (packed & 0xffff) as usize;
        for k in first..first + count {
            let Some(rec) = entries.get(k * ENTRY_LEN..(k + 1) * ENTRY_LEN) else {
                return;
            };
            let len = u16_at(rec, 6) as usize;
            let off = u32_at(rec, 8) as usize;
            let Some(surface) = surfaces
                .get(off..off + len)
                .and_then(|s| std::str::from_utf8(s).ok())
            else {
                continue;
            };
            let (lid, rid) = (u16_at(rec, 0), u16_at(rec, 2));
            if usize::from(lid) >= self.pos_count || usize::from(rid) >= self.pos_count {
                continue;
            }
            f(Entry {
                lid,
                rid,
                cost: u16_at(rec, 4) as i16,
                surface,
            });
        }
    }

    /// An id outside this dictionary, as from a history learned with another build, is read as
    /// BOS/EOS.
    fn id(&self, id: PosId) -> usize {
        if usize::from(id) < self.pos_count {
            usize::from(id)
        } else {
            0
        }
    }

    /// Cost of connecting a node whose right id is `rid` to a node whose left id is `lid`.
    pub fn connection(&self, rid: PosId, lid: PosId) -> i32 {
        let cell = self.id(rid) * self.pos_count + self.id(lid);
        u16_at(self.data(), self.matrix.start + cell * 2) as i16 as i32
    }

    /// Whether Mozc's `segmenter.def` puts a bunsetsu boundary between `rid` and `lid`.
    pub fn is_boundary(&self, rid: PosId, lid: PosId) -> bool {
        let cell = self.id(rid) * self.pos_count + self.id(lid);
        self.data()[self.boundary.start + cell / 8] & (1 << (cell % 8)) != 0
    }

    /// `boundary.def` PREFIX penalty for a bunsetsu that starts with `lid`.
    pub fn prefix_penalty(&self, lid: PosId) -> i32 {
        u16_at(self.data(), self.penalties.start + self.id(lid) * 4).into()
    }

    /// `boundary.def` SUFFIX penalty for a bunsetsu that ends with `rid`.
    pub fn suffix_penalty(&self, rid: PosId) -> i32 {
        u16_at(self.data(), self.penalties.start + self.id(rid) * 4 + 2).into()
    }

    /// The POS id given to characters no entry covers: Mozc's generic noun.
    pub fn unknown_id(&self) -> PosId {
        self.unknown_id
    }
}
