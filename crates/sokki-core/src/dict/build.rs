use std::collections::{BTreeMap, HashMap};
use std::io::Write;

use regex::Regex;

use super::{
    ABBREV_LEN, BuildStats, DictError, ENTRY_LEN, HEADER_LEN, MAGIC, PosId, SECTIONS, Source,
    VERSION,
};

const UNKNOWN_POS: &str = "名詞,一般,*,*,*,*,*";
const SKK_JISYO: &str = "SKK-JISYO.L.json";

struct Word<'s> {
    reading: &'s str,
    lid: PosId,
    rid: PosId,
    cost: i16,
    surface: &'s str,
}

#[derive(Default)]
struct Surfaces<'s> {
    bytes: Vec<u8>,
    at: HashMap<&'s str, u32>,
}

impl<'s> Surfaces<'s> {
    fn intern(&mut self, surface: &'s str) -> u32 {
        *self.at.entry(surface).or_insert_with(|| {
            let off = self.bytes.len() as u32;
            self.bytes.extend_from_slice(surface.as_bytes());
            off
        })
    }
}

fn source_error(file: &str, line: usize, reason: impl Into<String>) -> DictError {
    DictError::Source {
        file: file.to_string(),
        line,
        reason: reason.into(),
    }
}

/// Compiles Mozc's sources and SKK-JISYO.L into the `system.dict` byte format.
pub fn build(src: &Source, out: &mut impl Write) -> Result<BuildStats, DictError> {
    let names = parse_id_def(&src.id_def)?;
    let unknown_id = names
        .iter()
        .position(|&name| name == UNKNOWN_POS)
        .ok_or_else(|| source_error("id.def", 0, format!("no {UNKNOWN_POS}")))?;
    let matrix = parse_matrix(&src.connection_single_column, names.len())?;
    let boundary = boundary_table(&src.segmenter_def, &names)?;
    let penalties = penalty_table(&src.boundary_def, &names)?;
    let abbrevs = parse_abbrevs(&src.skk_jisyo)?;

    let mut words = parse_dictionaries(&src.dictionaries, names.len())?;
    words.sort_unstable_by(|a, b| {
        (a.reading, a.cost, a.surface, a.lid, a.rid)
            .cmp(&(b.reading, b.cost, b.surface, b.lid, b.rid))
    });

    let mut index = fst::MapBuilder::memory();
    let mut entries = Vec::with_capacity(words.len() * ENTRY_LEN);
    let mut surfaces = Surfaces::default();
    let mut readings = 0;
    for group in words.chunk_by(|a, b| a.reading == b.reading) {
        let reading = group[0].reading;
        let too_many =
            || source_error("dictionaries", 0, format!("too many entries for {reading}"));
        let count = u16::try_from(group.len()).map_err(|_| too_many())?;
        let first = (entries.len() / ENTRY_LEN) as u64;
        index
            .insert(reading, first << 16 | u64::from(count))
            .map_err(std::io::Error::other)?;
        for w in group {
            let len = u16::try_from(w.surface.len()).map_err(|_| too_many())?;
            let off = surfaces.intern(w.surface);
            entries.extend_from_slice(&w.lid.to_le_bytes());
            entries.extend_from_slice(&w.rid.to_le_bytes());
            entries.extend_from_slice(&w.cost.to_le_bytes());
            entries.extend_from_slice(&len.to_le_bytes());
            entries.extend_from_slice(&off.to_le_bytes());
        }
        readings += 1;
    }
    let index = index.into_inner().map_err(std::io::Error::other)?;
    let (surface_index, surface_entries) = surface_index(&words)?;
    let (abbrev_index, abbrev_entries) = abbrev_index(&abbrevs, &mut surfaces)?;

    let sections: [&[u8]; SECTIONS] = [
        &index,
        &entries,
        &surfaces.bytes,
        &matrix,
        &boundary,
        &penalties,
        &surface_index,
        &surface_entries,
        &abbrev_index,
        &abbrev_entries,
    ];
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&VERSION.to_le_bytes());
    header.extend_from_slice(&(names.len() as u32).to_le_bytes());
    header.extend_from_slice(&(unknown_id as u32).to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes());
    let mut offset = HEADER_LEN;
    for s in sections {
        header.extend_from_slice(&(offset as u64).to_le_bytes());
        header.extend_from_slice(&(s.len() as u64).to_le_bytes());
        offset += s.len().next_multiple_of(8);
    }
    out.write_all(&header)?;
    for s in sections {
        out.write_all(s)?;
        out.write_all(&[0; 8][..s.len().next_multiple_of(8) - s.len()])?;
    }
    Ok(BuildStats {
        entries: words.len(),
        readings,
        pos_ids: names.len(),
        abbrev_keys: abbrevs.len(),
    })
}

/// The surface fst and the entry numbers it points into. `words[k]` is entry `k`. Each surface
/// keeps the cheapest entry for each (lid, rid), cheapest first.
fn surface_index(words: &[Word]) -> Result<(Vec<u8>, Vec<u8>), DictError> {
    let mut order: Vec<u32> = (0..words.len() as u32).collect();
    order.sort_unstable_by_key(|&k| {
        let w = &words[k as usize];
        (w.surface, w.cost, w.lid, w.rid, k)
    });
    let mut index = fst::MapBuilder::memory();
    let mut numbers = Vec::new();
    for group in order.chunk_by(|&a, &b| words[a as usize].surface == words[b as usize].surface) {
        let surface = words[group[0] as usize].surface;
        let first = (numbers.len() / 4) as u64;
        let mut kept: Vec<(PosId, PosId)> = Vec::new();
        for &k in group {
            let w = &words[k as usize];
            if !kept.contains(&(w.lid, w.rid)) {
                kept.push((w.lid, w.rid));
                numbers.extend_from_slice(&k.to_le_bytes());
            }
        }
        let count = u16::try_from(kept.len()).map_err(|_| {
            source_error("dictionaries", 0, format!("too many entries for {surface}"))
        })?;
        index
            .insert(surface, first << 16 | u64::from(count))
            .map_err(std::io::Error::other)?;
    }
    Ok((index.into_inner().map_err(std::io::Error::other)?, numbers))
}

fn abbrev_index<'s>(
    abbrevs: &'s [(String, Vec<String>)],
    surfaces: &mut Surfaces<'s>,
) -> Result<(Vec<u8>, Vec<u8>), DictError> {
    let mut index = fst::MapBuilder::memory();
    let mut records = Vec::new();
    for (key, candidates) in abbrevs {
        let first = (records.len() / ABBREV_LEN) as u64;
        let count = u16::try_from(candidates.len())
            .map_err(|_| source_error(SKK_JISYO, 0, format!("too many candidates for {key}")))?;
        for candidate in candidates {
            records.extend_from_slice(&surfaces.intern(candidate).to_le_bytes());
            records.extend_from_slice(&(candidate.len() as u32).to_le_bytes());
        }
        index
            .insert(key, first << 16 | u64::from(count))
            .map_err(std::io::Error::other)?;
    }
    Ok((index.into_inner().map_err(std::io::Error::other)?, records))
}

fn parse_abbrevs(text: &str) -> Result<Vec<(String, Vec<String>)>, DictError> {
    #[derive(serde::Deserialize)]
    struct Jisyo {
        okuri_nasi: BTreeMap<String, Vec<String>>,
    }
    let jisyo: Jisyo =
        serde_json::from_str(text).map_err(|e| source_error(SKK_JISYO, e.line(), e.to_string()))?;
    let abbrev_key =
        |key: &str| !key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic() && b != b'#');
    Ok(jisyo
        .okuri_nasi
        .into_iter()
        .filter(|(key, _)| abbrev_key(key))
        .filter_map(|(key, mut candidates)| {
            candidates.retain(|c| !c.is_empty() && !c.starts_with('('));
            (!candidates.is_empty()).then_some((key, candidates))
        })
        .collect())
}

fn parse_id_def(text: &str) -> Result<Vec<&str>, DictError> {
    let mut names = Vec::new();
    for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty()) {
        let bad = |reason: &str| source_error("id.def", i + 1, reason);
        let (id, name) = line
            .split_once(' ')
            .ok_or_else(|| bad("expected `id name`"))?;
        if id.parse::<usize>().ok() != Some(names.len()) {
            return Err(bad("ids must count up from 0"));
        }
        names.push(name);
    }
    if names.is_empty() || names.len() > usize::from(PosId::MAX) {
        return Err(source_error("id.def", 0, "bad number of ids"));
    }
    Ok(names)
}

/// The size `n`, then `n * n` costs, with the cost for (`rid`, `lid`) at `rid * n + lid`.
fn parse_matrix(text: &str, n: usize) -> Result<Vec<u8>, DictError> {
    const FILE: &str = "connection_single_column.txt";
    let mut lines = text.lines().enumerate().filter(|(_, l)| !l.is_empty());
    let size = lines
        .next()
        .and_then(|(_, l)| l.trim().parse::<usize>().ok());
    if size != Some(n) {
        return Err(source_error(
            FILE,
            1,
            format!("size must be {n}, the id count"),
        ));
    }
    let mut out = Vec::with_capacity(n * n * 2);
    for (i, line) in lines {
        let cost: i16 = line
            .trim()
            .parse()
            .map_err(|_| source_error(FILE, i + 1, "bad cost"))?;
        out.extend_from_slice(&cost.to_le_bytes());
    }
    if out.len() != n * n * 2 {
        return Err(source_error(FILE, 0, format!("expected {} costs", n * n)));
    }
    out[..2].copy_from_slice(&0i16.to_le_bytes());
    Ok(out)
}

/// Lines are `reading\tlid\trid\tcost\tsurface`. Lines with a sixth field are Mozc's spelling
/// corrections (`SPELLING_CORRECTION`), which map misspelled readings and are skipped.
fn parse_dictionaries(texts: &[String], n: usize) -> Result<Vec<Word<'_>>, DictError> {
    let mut words = Vec::new();
    for (k, text) in texts.iter().enumerate() {
        let file = format!("dictionary{k:02}.txt");
        for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.is_empty()) {
            let bad = |reason: &str| source_error(&file, i + 1, reason);
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.len() {
                5 => {}
                6 => continue,
                _ => return Err(bad("expected 5 tab-separated fields")),
            }
            let id = |s: &str| s.parse::<PosId>().ok().filter(|&id| usize::from(id) < n);
            let (Some(lid), Some(rid)) = (id(fields[1]), id(fields[2])) else {
                return Err(bad("POS id out of range"));
            };
            let cost = fields[3].parse().map_err(|_| bad("bad cost"))?;
            if fields[0].is_empty() || fields[4].is_empty() {
                return Err(bad("empty reading or surface"));
            }
            words.push(Word {
                reading: fields[0],
                lid,
                rid,
                cost,
                surface: fields[4],
            });
        }
    }
    Ok(words)
}

fn rule_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|(i, l)| (i + 1, l))
}

fn python_match(file: &str, line: usize, regexp: &str) -> Result<Regex, DictError> {
    Regex::new(&format!("^(?:{regexp})")).map_err(|e| source_error(file, line, e.to_string()))
}

/// Bit `rid * n + lid` is set when `segmenter.def` puts a bunsetsu boundary between a node with
/// right id `rid` and a node with left id `lid`. Follows Mozc's `gen_segmenter_code.py`: the
/// first rule whose left pattern matches the `rid` POS and whose right pattern matches the `lid`
/// POS decides, no match means a boundary, and BOS/EOS on either side is always a boundary.
fn boundary_table(text: &str, names: &[&str]) -> Result<Vec<u8>, DictError> {
    const FILE: &str = "segmenter.def";
    let n = names.len();
    let mut results = Vec::new();
    let mut sides = Vec::new();
    for (line, rule) in rule_lines(text) {
        let fields: Vec<&str> = rule.split_whitespace().collect();
        let [left, right, result] = fields[..] else {
            return Err(source_error(FILE, line, "expected `left right true|false`"));
        };
        results.push(match result.to_ascii_lowercase().as_str() {
            "true" => true,
            "false" => false,
            _ => return Err(source_error(FILE, line, "result must be true or false")),
        });
        let side = |pattern: &str| match pattern {
            "*" => Ok(None),
            p => python_match(FILE, line, &p.replace('*', "[^,]+")).map(Some),
        };
        sides.push((side(left)?, side(right)?));
    }

    let words = results.len().div_ceil(64).max(1);
    let mut left = vec![0u64; n * words];
    let mut right = vec![0u64; n * words];
    for (k, (l, r)) in sides.iter().enumerate() {
        for (id, name) in names.iter().enumerate() {
            let bit = 1u64 << (k % 64);
            if l.as_ref().is_none_or(|re| re.is_match(name)) {
                left[id * words + k / 64] |= bit;
            }
            if r.as_ref().is_none_or(|re| re.is_match(name)) {
                right[id * words + k / 64] |= bit;
            }
        }
    }

    let mut bits = vec![0u8; (n * n).div_ceil(8)];
    for rid in 0..n {
        let l = &left[rid * words..(rid + 1) * words];
        for lid in 0..n {
            let r = &right[lid * words..(lid + 1) * words];
            let first_rule = l
                .iter()
                .zip(r)
                .enumerate()
                .find(|(_, (a, b))| *a & *b != 0)
                .map(|(w, (a, b))| w * 64 + (a & b).trailing_zeros() as usize);
            let boundary = rid == 0 || lid == 0 || first_rule.is_none_or(|k| results[k]);
            if boundary {
                let cell = rid * n + lid;
                bits[cell / 8] |= 1 << (cell % 8);
            }
        }
    }
    Ok(bits)
}

/// `(prefix u16, suffix u16)` little-endian per id. Follows Mozc's `gen_boundary_data.py`: the
/// first PREFIX (or SUFFIX) rule whose pattern matches the POS name gives the penalty, else 0.
fn penalty_table(text: &str, names: &[&str]) -> Result<Vec<u8>, DictError> {
    const FILE: &str = "boundary.def";
    let mut prefix = Vec::new();
    let mut suffix = Vec::new();
    for (line, rule) in rule_lines(text) {
        let fields: Vec<&str> = rule.split_whitespace().collect();
        let [label, pattern, cost] = fields[..] else {
            return Err(source_error(
                FILE,
                line,
                "expected `PREFIX|SUFFIX pattern cost`",
            ));
        };
        let cost: u16 = cost
            .parse()
            .map_err(|_| source_error(FILE, line, "bad cost"))?;
        let mut regexp = format!("^{}", pattern.replace('*', "[^,]+"));
        if !regexp.ends_with(',') {
            regexp.push_str("(?:,|$)");
        }
        let rule = (python_match(FILE, line, &regexp)?, cost);
        match label {
            "PREFIX" => prefix.push(rule),
            "SUFFIX" => suffix.push(rule),
            _ => return Err(source_error(FILE, line, "label must be PREFIX or SUFFIX")),
        }
    }
    let first = |rules: &[(Regex, u16)], name: &str| {
        rules
            .iter()
            .find(|(re, _)| re.is_match(name))
            .map_or(0, |&(_, cost)| cost)
    };
    let mut out = Vec::with_capacity(names.len() * 4);
    for name in names {
        out.extend_from_slice(&first(&prefix, name).to_le_bytes());
        out.extend_from_slice(&first(&suffix, name).to_le_bytes());
    }
    Ok(out)
}
