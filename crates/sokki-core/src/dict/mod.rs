mod build;
#[cfg(test)]
mod tests;
mod user;

pub use build::build;
pub use user::UserDict;

use std::io::Write;
use std::ops::Range;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;

use fst::automaton::{Automaton, Str};
use fst::{IntoStreamer, Streamer};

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
// skk index: fst::Map from an SKK-JISYO.L okuri_nasi key to (first << 16 | count) into the
//            skk entries
// skk entries: SKK_LEN-byte records (surface offset u32, surface length u32), one per
//              candidate, in SKK-JISYO.L's order. The surfaces are in the surfaces section.
// pos names: the id.def name of each POS id, in id order, each ended by a newline
const MAGIC: &[u8; 8] = b"SOKKIDIC";
const VERSION: u32 = 5;
const SECTIONS: usize = 9;
const HEADER_LEN: usize = 24 + SECTIONS * 16;
const ENTRY_LEN: usize = 12;
const SKK_LEN: usize = 8;

#[derive(Clone, Copy)]
enum Section {
    Index,
    Entries,
    Surfaces,
    Matrix,
    Boundary,
    Penalties,
    SkkIndex,
    SkkEntries,
    PosNames,
}

/// The compiled system dictionary (`system.dict`), memory-mapped.
pub struct SystemDict {
    bytes: Arc<Bytes>,
    index: fst::raw::Fst<SectionBytes>,
    skk_index: fst::raw::Fst<SectionBytes>,
    skk_entries: Range<usize>,
    pos_names: Vec<Range<usize>>,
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
    #[error("not a sokki dictionary")]
    BadFormat,
    #[error("built for dictionary format {found}, but this sokki reads format {VERSION}")]
    Version { found: u32 },
    #[error("{file} line {line}: {reason}")]
    Source {
        file: String,
        line: usize,
        reason: String,
    },
}

impl DictError {
    /// The sentence that tells the user how to get a dictionary that opens.
    pub fn remedy(&self) -> &'static str {
        match self {
            DictError::Version { .. } => "Rebuild it with `sokki dict build`.",
            _ => "Run `sokki dict build` first.",
        }
    }
}

/// The files `system.dict` is compiled from, as text: Mozc's `src/data/dictionary_oss` and
/// `src/data/rules` files.
pub struct Source {
    pub id_def: String,
    pub connection_single_column: String,
    pub dictionaries: Vec<String>,
    pub segmenter_def: String,
    pub boundary_def: String,
    /// SKK-JISYO.L in the JSON form of skk-dev/dict. The dictionary keeps its `okuri_nasi`
    /// entries whose key has no `#`, which marks a number template, and drops candidates that
    /// are empty, start with `(`, which are Lisp, or hold a control character.
    pub skk_jisyo: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildStats {
    pub entries: usize,
    pub readings: usize,
    pub pos_ids: usize,
    pub skk_keys: usize,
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

fn run(packed: u64) -> Range<usize> {
    let first = (packed >> 16) as usize;
    first..first + (packed & 0xffff) as usize
}

struct MaxChars(usize);

impl Automaton for MaxChars {
    type State = usize;

    fn start(&self) -> usize {
        0
    }

    fn is_match(&self, _: &usize) -> bool {
        true
    }

    fn can_match(&self, &chars: &usize) -> bool {
        chars <= self.0
    }

    fn accept(&self, &chars: &usize, byte: u8) -> usize {
        let starts_char = byte & 0xc0 != 0x80;
        chars + usize::from(starts_char)
    }
}

/// Calls `f(end, range)` for every key of `fst` that is a prefix of `text`, where `end` is the
/// key's byte length and `range` is the run its value `first << 16 | count` packs.
fn for_each_key_prefix(
    fst: &fst::raw::Fst<SectionBytes>,
    text: &str,
    mut f: impl FnMut(usize, Range<usize>),
) {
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
            f(i + 1, run(out.cat(node.final_output()).value()));
        }
    }
}

fn name_ranges(b: &[u8], names: Range<usize>) -> Result<Vec<Range<usize>>, DictError> {
    let mut ranges = Vec::new();
    let mut start = names.start;
    for (i, &byte) in b[names.clone()].iter().enumerate() {
        if byte == b'\n' {
            let end = names.start + i;
            std::str::from_utf8(&b[start..end]).map_err(|_| DictError::BadFormat)?;
            ranges.push(start..end);
            start = end + 1;
        }
    }
    if start != names.end {
        return Err(DictError::BadFormat);
    }
    Ok(ranges)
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
        if b.len() < 12 || &b[..8] != MAGIC {
            return Err(DictError::BadFormat);
        }
        match u32_at(b, 8) {
            VERSION if b.len() >= HEADER_LEN => {}
            VERSION => return Err(DictError::BadFormat),
            found => return Err(DictError::Version { found }),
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
        let skk_index = section(Section::SkkIndex)?;
        let skk_entries = section(Section::SkkEntries)?;
        let pos_names = name_ranges(b, section(Section::PosNames)?)?;
        let cells = pos_count * pos_count;
        if pos_count == 0
            || pos_count > usize::from(PosId::MAX)
            || unknown_id >= pos_count
            || entries.len() % ENTRY_LEN != 0
            || matrix.len() != cells * 2
            || boundary.len() != cells.div_ceil(8)
            || penalties.len() != pos_count * 4
            || skk_entries.len() % SKK_LEN != 0
            || pos_names.len() != pos_count
        {
            return Err(DictError::BadFormat);
        }
        let bytes = Arc::new(bytes);
        let fst = |range: Range<usize>| {
            fst::raw::Fst::new(SectionBytes {
                bytes: bytes.clone(),
                range,
            })
            .map_err(|_| DictError::BadFormat)
        };
        let index = fst(index)?;
        let skk_index = fst(skk_index)?;
        Ok(SystemDict {
            bytes,
            index,
            skk_index,
            skk_entries,
            pos_names,
            entries,
            surfaces,
            matrix,
            boundary,
            penalties,
            pos_count,
            unknown_id: unknown_id as PosId,
        })
    }

    /// Checks the checksums of the two indexes. Opening does not check them, so a corrupt index
    /// opens and only lookups go wrong.
    pub fn verify(&self) -> Result<(), DictError> {
        self.index.verify().map_err(|_| DictError::BadFormat)?;
        self.skk_index.verify().map_err(|_| DictError::BadFormat)
    }

    fn data(&self) -> &[u8] {
        self.bytes.as_ref().as_ref()
    }

    /// Calls `f(end, entry)` for every entry whose reading is a prefix of `text`, where `end`
    /// is the byte length of that reading.
    pub fn for_each_prefix<'a>(&'a self, text: &str, mut f: impl FnMut(usize, Entry<'a>)) {
        for_each_key_prefix(&self.index, text, |end, run| {
            run.filter_map(|k| self.entry(k)).for_each(|e| f(end, e));
        });
    }

    /// Calls `f(rest, entry)` for every entry whose reading is `prefix` followed by a
    /// non-empty `rest` of at most `max_rest` chars.
    pub fn for_each_extension<'a>(
        &'a self,
        prefix: &str,
        max_rest: usize,
        mut f: impl FnMut(&str, Entry<'a>),
    ) {
        let bound = MaxChars(prefix.chars().count() + max_rest);
        let mut keys = self
            .index
            .search(Str::new(prefix).starts_with().intersection(bound))
            .into_stream();
        while let Some((key, out)) = keys.next() {
            let Some(rest) = key
                .get(prefix.len()..)
                .filter(|rest| !rest.is_empty())
                .and_then(|rest| std::str::from_utf8(rest).ok())
            else {
                continue;
            };
            run(out.value())
                .filter_map(|k| self.entry(k))
                .for_each(|e| f(rest, e));
        }
    }

    /// SKK-JISYO.L's `okuri_nasi` candidates for `key`, a reading in hiragana or an abbrev
    /// text, in the dictionary's order. Empty when no key equals `key`.
    pub fn skk_words(&self, key: &str) -> Vec<&str> {
        let Some(packed) = self.skk_index.get(key) else {
            return Vec::new();
        };
        let records = &self.data()[self.skk_entries.clone()];
        run(packed.value())
            .filter_map(|i| records.get(i * SKK_LEN..(i + 1) * SKK_LEN))
            .filter_map(|rec| self.surface(u32_at(rec, 0) as usize, u32_at(rec, 4) as usize))
            .collect()
    }

    fn entry(&self, k: usize) -> Option<Entry<'_>> {
        let rec = self.data()[self.entries.clone()].get(k * ENTRY_LEN..(k + 1) * ENTRY_LEN)?;
        let (lid, rid) = (u16_at(rec, 0), u16_at(rec, 2));
        if usize::from(lid) >= self.pos_count || usize::from(rid) >= self.pos_count {
            return None;
        }
        Some(Entry {
            lid,
            rid,
            cost: u16_at(rec, 4) as i16,
            surface: self.surface(u32_at(rec, 8) as usize, u16_at(rec, 6) as usize)?,
        })
    }

    fn surface(&self, off: usize, len: usize) -> Option<&str> {
        let bytes = self.data()[self.surfaces.clone()].get(off..off + len)?;
        std::str::from_utf8(bytes).ok()
    }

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

    /// The `id.def` name of `id`, as `動詞,自立,*,*,五段・カ行イ音便,連用タ接続,*`.
    pub fn pos_name(&self, id: PosId) -> &str {
        let range = self.pos_names[self.id(id)].clone();
        std::str::from_utf8(&self.data()[range]).unwrap_or_default()
    }

    pub fn pos_count(&self) -> usize {
        self.pos_count
    }

    /// The POS id given to characters no entry covers: Mozc's generic noun.
    pub fn unknown_id(&self) -> PosId {
        self.unknown_id
    }
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = dir.join(name);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

pub(crate) fn lock(path: &Path) -> std::io::Result<std::fs::File> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    let lock = path.with_file_name(name);
    std::fs::create_dir_all(lock.parent().unwrap_or(Path::new(".")))?;
    let file = std::fs::File::options()
        .create(true)
        .append(true)
        .open(lock)?;
    file.lock()?;
    Ok(file)
}
