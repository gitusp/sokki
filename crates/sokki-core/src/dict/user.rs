use std::collections::BTreeMap;
use std::path::Path;

use super::write_atomic;

const CODING: &str = ";; -*- mode: fundamental; coding: utf-8 -*-";
const ARI: &str = ";; okuri-ari entries.";
const NASI: &str = ";; okuri-nasi entries.";

/// The words the user registered, in `user-dict`, an SKK-JISYO file in UTF-8. Candidates stay
/// as the file writes them, so that a save gives them back unchanged, and are read on lookup.
#[derive(Clone, Debug, Default)]
pub struct UserDict {
    ari: BTreeMap<String, Vec<String>>,
    nasi: BTreeMap<String, Vec<String>>,
    unsaved: bool,
}

impl UserDict {
    /// Reads `user-dict`. A missing file is an empty dictionary. Entries before the first
    /// marker line are okuri-nasi, and lines that are not entries are skipped.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(UserDict::default()),
            Err(e) => Err(e),
        }
    }

    fn parse(text: &str) -> Self {
        let mut dict = UserDict::default();
        let mut ari = false;
        for line in text.lines() {
            match line.trim_end() {
                ARI => ari = true,
                NASI => ari = false,
                line => {
                    let Some((key, words)) =
                        line.split_once(" /").filter(|(k, _)| !k.contains(' '))
                    else {
                        continue;
                    };
                    let table = if ari { &mut dict.ari } else { &mut dict.nasi };
                    let words = words.split('/').filter(|w| !w.is_empty());
                    table
                        .entry(key.to_string())
                        .or_default()
                        .extend(words.map(String::from));
                }
            }
        }
        dict
    }

    /// The okuri-nasi words for `key`, a reading in hiragana or an abbrev text, newest first.
    pub fn words(&self, key: &str) -> Vec<String> {
        decoded(self.nasi.get(key))
    }

    /// The okuri-ari words for `key`, the stem in hiragana and the okurigana's consonant as
    /// ほげr, newest first. Words in a `[る/.../]` block, for one okurigana only, are left out.
    pub fn okuri_words(&self, key: &str) -> Vec<String> {
        decoded(self.ari.get(key))
    }

    /// Puts `word` first among the okuri-nasi words for `key`. A word already there moves, as
    /// written.
    pub fn register(&mut self, key: &str, word: &str) {
        put_first(self.nasi.entry(key.to_string()).or_default(), word);
        self.unsaved = true;
    }

    /// Puts `word` first among the okuri-ari words for `key`, as `register` does.
    pub fn register_okuri(&mut self, key: &str, word: &str) {
        put_first(self.ari.entry(key.to_string()).or_default(), word);
        self.unsaved = true;
    }

    /// Removes every candidate for `key` that reads as `word`, among the okuri-nasi words, and
    /// `key` when no candidate is left.
    pub fn remove(&mut self, key: &str, word: &str) {
        self.unsaved |= remove(&mut self.nasi, key, word);
    }

    /// Removes `word` among the okuri-ari words for `key`, as `remove` does. A `[る/.../]` block
    /// stays.
    pub fn remove_okuri(&mut self, key: &str, word: &str) {
        self.unsaved |= remove(&mut self.ari, key, word);
    }

    /// Writes the whole dictionary, sorted by reading, when a registration or a removal changed
    /// it since it was read or last written. Until then the file keeps what anyone else wrote to
    /// it.
    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        if !self.unsaved {
            return Ok(());
        }
        let mut text = format!("{CODING}\n{ARI}\n");
        push_entries(&mut text, &self.ari);
        text.push_str(NASI);
        text.push('\n');
        push_entries(&mut text, &self.nasi);
        write_atomic(path, text.as_bytes())?;
        self.unsaved = false;
        Ok(())
    }
}

fn decoded(candidates: Option<&Vec<String>>) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in plain(candidates.map_or(&[][..], Vec::as_slice)).filter_map(|(_, c)| read(c)) {
        if !word.is_empty() && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

fn put_first(candidates: &mut Vec<String>, word: &str) {
    let at = plain(candidates).find(|(_, c)| read(c).as_deref() == Some(word));
    let candidate = match at.map(|(at, _)| at) {
        Some(at) => candidates.remove(at),
        None => write(word),
    };
    candidates.insert(0, candidate);
}

fn remove(table: &mut BTreeMap<String, Vec<String>>, key: &str, word: &str) -> bool {
    let Some(candidates) = table.get_mut(key) else {
        return false;
    };
    let places: Vec<usize> = plain(candidates)
        .filter(|(_, c)| read(c).as_deref() == Some(word))
        .map(|(at, _)| at)
        .collect();
    for &at in places.iter().rev() {
        candidates.remove(at);
    }
    if candidates.is_empty() {
        table.remove(key);
    }
    !places.is_empty()
}

/// The candidates outside SKK's `[okurigana/.../]` blocks, with their places.
fn plain(candidates: &[String]) -> impl Iterator<Item = (usize, &String)> {
    let mut block = false;
    candidates.iter().enumerate().filter(move |(_, c)| {
        let inside = block || c.starts_with('[');
        block = inside && c.as_str() != "]";
        !inside
    })
}

fn push_entries(text: &mut String, table: &BTreeMap<String, Vec<String>>) {
    for (key, candidates) in table.iter().filter(|(_, c)| !c.is_empty()) {
        text.push_str(&format!("{key} /{}/\n", candidates.join("/")));
    }
}

/// `word` as an SKK-JISYO candidate. A word that the line format would misread, with a `/` or
/// a `;`, or a leading `(` or `[`, goes in a `(concat "...")`.
fn write(word: &str) -> String {
    if !word.contains(['/', ';']) && !word.starts_with(['(', '[']) {
        return word.to_string();
    }
    let mut out = String::from("(concat \"");
    for c in word.chars() {
        match c {
            '/' => out.push_str("\\057"),
            ';' => out.push_str("\\073"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out.push_str("\")");
    out
}

/// The word an SKK-JISYO candidate stands for: without its `;annotation`, and with a
/// `(concat "...")` evaluated. None for any other Lisp, which sokki does not run, and for a
/// word with a control character.
fn read(candidate: &str) -> Option<String> {
    let text = candidate
        .split_once(';')
        .map_or(candidate, |(text, _)| text);
    let word = match text.strip_prefix("(concat") {
        Some(args) => concat(args.strip_suffix(')')?)?,
        None if text.starts_with('(') => return None,
        None => text.to_string(),
    };
    (!word.contains(char::is_control)).then_some(word)
}

fn concat(args: &str) -> Option<String> {
    fn push(bytes: &mut Vec<u8>, c: char) {
        bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }
    let mut bytes: Vec<u8> = Vec::new();
    let mut chars = args.chars().peekable();
    while let Some(open) = chars.find(|c| !c.is_whitespace()) {
        if open != '"' {
            return None;
        }
        loop {
            match chars.next()? {
                '"' => break,
                '\\' => {
                    let c = chars.next()?;
                    let Some(mut code) = c.to_digit(8) else {
                        push(&mut bytes, c);
                        continue;
                    };
                    for _ in 0..2 {
                        let Some(digit) = chars.peek().and_then(|d| d.to_digit(8)) else {
                            break;
                        };
                        code = code * 8 + digit;
                        chars.next();
                    }
                    bytes.push(u8::try_from(code).ok()?);
                }
                c => push(&mut bytes, c),
            }
        }
    }
    String::from_utf8(bytes).ok()
}
