pub mod chars;

use std::collections::{HashMap, HashSet};

const BUILTIN: &str = include_str!("builtin.conf");
const OKURI: &str = "<okuri>";
const SHIFT: &str = "<shift>";

/// A romaji-to-kana table in macSKK's `kana-rule.conf` format.
#[derive(Clone, Debug)]
pub struct KanaTable {
    rules: HashMap<String, Rule>,
    /// Every proper prefix of a rule input.
    prefixes: HashSet<String>,
    /// `<shift>` rules: a key and the key it stands for with Shift held.
    shifts: HashMap<char, char>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// Hiragana output with any `<okuri>` marker removed.
    pub hira: String,
    pub kata: String,
    pub hankaku: String,
    /// Romaji left pending after the rule fires, as in `tt,っ,ッ,ｯ,t`.
    pub remain: String,
    /// Byte offset in `hira` where `<okuri>` stood: `gq,が<okuri>い` stores 3.
    pub okuri: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fed<'a> {
    Kana(&'a Rule),
    /// A character that starts no rule, passed through as typed.
    Raw(char),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KanaRuleError {
    #[error("line {line}: {reason}")]
    Malformed { line: usize, reason: String },
}

/// One parsed line of a rule file.
enum Line {
    Rule(String, Rule),
    Shift(char, char),
}

impl KanaTable {
    pub fn builtin() -> Self {
        Self::parse(BUILTIN).expect("the built-in kana table parses")
    }

    /// Parses a rule file. A `#!use-default` line layers the file over [`KanaTable::builtin`].
    pub fn parse(text: &str) -> Result<Self, KanaRuleError> {
        let mut rules = HashMap::new();
        let mut shifts = HashMap::new();
        let mut use_default = false;
        for (i, line) in text.lines().enumerate() {
            if line.trim_end() == "#!use-default" {
                use_default = true;
            } else if !line.starts_with('#') && !line.trim().is_empty() {
                let parsed = parse_line(line).map_err(|reason| KanaRuleError::Malformed {
                    line: i + 1,
                    reason: reason.into(),
                })?;
                match parsed {
                    Line::Rule(input, rule) => rules.insert(input, rule).map(drop),
                    Line::Shift(key, base) => shifts.insert(key, base).map(drop),
                };
            }
        }
        if use_default {
            let base = Self::builtin();
            rules = base.rules.into_iter().chain(rules).collect();
            shifts = base.shifts.into_iter().chain(shifts).collect();
        }
        let prefixes = rules
            .keys()
            .flat_map(|input| {
                input
                    .char_indices()
                    .skip(1)
                    .map(|(i, _)| input[..i].to_string())
            })
            .collect();
        Ok(KanaTable {
            rules,
            prefixes,
            shifts,
        })
    }

    /// The rule whose input is exactly `input`.
    pub fn get(&self, input: &str) -> Option<&Rule> {
        self.rules.get(input)
    }

    /// Resolves a `<shift>` rule: with `+,<shift>;`, `shift_alias('+')` is `Some(';')`.
    pub fn shift_alias(&self, c: char) -> Option<char> {
        self.shifts.get(&c).copied()
    }

    /// True when `pending + c` equals or prefixes some rule input.
    pub fn continues(&self, pending: &str, c: char) -> bool {
        let s = format!("{pending}{c}");
        self.rules.contains_key(&s) || self.prefixes.contains(&s)
    }

    /// Feeds one lowercase input character. `pending` holds the unconverted romaji between calls.
    pub fn feed(&self, pending: &mut String, c: char) -> Vec<Fed<'_>> {
        let s = format!("{pending}{c}");
        if self.prefixes.contains(&s) {
            *pending = s;
            return Vec::new();
        }
        if let Some(rule) = self.rules.get(&s) {
            pending.clone_from(&rule.remain);
            return vec![Fed::Kana(rule)];
        }
        if pending.is_empty() {
            return vec![Fed::Raw(c)];
        }
        let mut out: Vec<Fed> = self.flush(pending).map(Fed::Kana).into_iter().collect();
        out.extend(self.feed(pending, c));
        out
    }

    /// Resolves leftover romaji before a commit or conversion: `n` yields `ん`, a dangling `k` is dropped.
    pub fn flush(&self, pending: &mut String) -> Option<&Rule> {
        let rule = self.rules.get(pending.as_str());
        pending.clear();
        rule
    }
}

fn parse_line(line: &str) -> Result<Line, &'static str> {
    let fields: Vec<String> = line
        .split(',')
        .map(|f| f.replace("&comma;", ",").replace("&sharp;", "#"))
        .collect();
    if !(2..=5).contains(&fields.len()) {
        return Err("expected 2 to 5 comma-separated fields");
    }
    let input = &fields[0];
    if input.is_empty() {
        return Err("the input is empty");
    }
    if let Some(base) = fields[1].strip_prefix(SHIFT) {
        return match (single_char(input), single_char(base)) {
            (Some(key), Some(base)) => Ok(Line::Shift(key, base)),
            _ => Err("`<shift>` maps one key to one key"),
        };
    }
    let (hira, okuri) = split_okuri(&fields[1])?;
    if hira.is_empty() {
        return Err("the hiragana is empty");
    }
    let column = |i: usize, derive: fn(&str) -> String| match fields.get(i) {
        Some(f) if !f.is_empty() => f.replace(OKURI, ""),
        _ => derive(&hira),
    };
    let rule = Rule {
        kata: column(2, chars::hira_to_kata),
        hankaku: column(3, chars::to_hankaku_kana),
        remain: fields.get(4).cloned().unwrap_or_default(),
        hira,
        okuri,
    };
    Ok(Line::Rule(input.clone(), rule))
}

/// Removes the `<okuri>` marker and returns its byte offset.
fn split_okuri(field: &str) -> Result<(String, Option<usize>), &'static str> {
    match field.split_once(OKURI) {
        None => Ok((field.to_string(), None)),
        Some((stem, okuri)) if !stem.is_empty() && !okuri.is_empty() && !okuri.contains(OKURI) => {
            Ok((format!("{stem}{okuri}"), Some(stem.len())))
        }
        Some(_) => Err("`<okuri>` must appear once, between two runs of kana"),
    }
}

fn single_char(s: &str) -> Option<char> {
    let mut chars = s.chars();
    chars.next().filter(|_| chars.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds `romaji` and renders each output: kana as hiragana, raw characters as themselves.
    fn type_romaji(table: &KanaTable, romaji: &str) -> (String, String) {
        let mut pending = String::new();
        let mut out = String::new();
        for c in romaji.chars() {
            for fed in table.feed(&mut pending, c) {
                match fed {
                    Fed::Kana(rule) => out.push_str(&rule.hira),
                    Fed::Raw(c) => out.push(c),
                }
            }
        }
        (out, pending)
    }

    fn typed(romaji: &str) -> String {
        let table = KanaTable::builtin();
        let (mut out, mut pending) = type_romaji(&table, romaji);
        if let Some(rule) = table.flush(&mut pending) {
            out.push_str(&rule.hira);
        }
        out
    }

    #[test]
    fn romaji_becomes_hiragana() {
        assert_eq!(typed("kyouhaiitenkidesune"), "きょうはいいてんきですね");
        assert_eq!(typed("shinchoku"), "しんちょく");
        assert_eq!(typed("tsukattahito"), "つかったひと");
        assert_eq!(typed("vuxyaxtu"), "ゔゃっ");
    }

    #[test]
    fn doubled_consonant_is_small_tsu_and_keeps_the_consonant() {
        let table = KanaTable::builtin();
        assert_eq!(type_romaji(&table, "kk"), ("っ".into(), "k".into()));
        assert_eq!(typed("gakkou"), "がっこう");
        assert_eq!(typed("matcha"), "まっちゃ");
    }

    #[test]
    fn n_resolves_by_what_follows() {
        assert_eq!(typed("kanji"), "かんじ");
        assert_eq!(typed("konnnichiha"), "こんにちは");
        assert_eq!(typed("kan'i"), "かんい");
        assert_eq!(typed("kana"), "かな");
        assert_eq!(typed("hon"), "ほん");
        let table = KanaTable::builtin();
        assert_eq!(type_romaji(&table, "n"), ("".into(), "n".into()));
    }

    #[test]
    fn dangling_romaji_is_dropped() {
        assert_eq!(typed("kxa"), "ぁ");
        assert_eq!(typed("ak"), "あ");
        let table = KanaTable::builtin();
        let mut pending = "ky".to_string();
        assert_eq!(table.flush(&mut pending), None);
        assert_eq!(pending, "");
    }

    #[test]
    fn characters_without_a_rule_pass_through() {
        let table = KanaTable::builtin();
        let mut pending = "k".to_string();
        assert_eq!(table.feed(&mut pending, '1'), vec![Fed::Raw('1')]);
        assert_eq!(pending, "");
    }

    #[test]
    fn builtin_symbols() {
        assert_eq!(typed("-,.[]!?"), "ー、。「」！？");
        assert_eq!(typed("z,z-z.z/z[z]zhzjzkzl"), "‥〜…・『』←↓↑→");
        let table = KanaTable::builtin();
        assert_eq!(table.get("!").unwrap().hankaku, "!");
        assert_eq!(table.get(",").unwrap().hankaku, "､");
    }

    #[test]
    fn omitted_columns_derive_from_hiragana() {
        let table = KanaTable::parse("ga,が\nka,か,カ,,\nvu,ゔ,,ｳ").unwrap();
        let ga = table.get("ga").unwrap();
        assert_eq!((ga.kata.as_str(), ga.hankaku.as_str()), ("ガ", "ｶﾞ"));
        assert_eq!(ga.remain, "");
        assert_eq!(table.get("ka").unwrap().hankaku, "ｶ");
        assert_eq!(table.get("vu").unwrap().kata, "ヴ");
        assert_eq!(table.get("vu").unwrap().hankaku, "ｳ");
    }

    #[test]
    fn fifth_column_stays_pending() {
        let table = KanaTable::parse("tt,っ,ッ,ｯ,t\nta,た").unwrap();
        assert_eq!(type_romaji(&table, "tt"), ("っ".into(), "t".into()));
        assert_eq!(type_romaji(&table, "tta"), ("った".into(), "".into()));
    }

    #[test]
    fn escapes_and_comments() {
        let table = KanaTable::parse(
            "# a comment\n&sharp;,＃\nz&comma;,‥\n&comma;,、\n\nk&comma;,か&comma;",
        )
        .unwrap();
        assert_eq!(table.get("#").unwrap().hira, "＃");
        assert_eq!(table.get("z,").unwrap().hira, "‥");
        assert_eq!(table.get(",").unwrap().hira, "、");
        assert_eq!(table.get("k,").unwrap().hira, "か,");
        assert!(
            table.get("a").is_none(),
            "without #!use-default, no builtin rules"
        );
    }

    #[test]
    fn use_default_layers_over_the_builtin_table() {
        let table = KanaTable::parse("#!use-default\nka,カ\n").unwrap();
        assert_eq!(table.get("ka").unwrap().hira, "カ");
        assert_eq!(table.get("ki").unwrap().hira, "き");
        let (out, _) = type_romaji(&table, "kaki");
        assert_eq!(out, "カき");
    }

    #[test]
    fn okuri_marker_splits_the_output() {
        let table = KanaTable::parse("gq,が<okuri>い\ng,ぐ").unwrap();
        let rule = table.get("gq").unwrap();
        assert_eq!(rule.hira, "がい");
        assert_eq!(rule.kata, "ガイ");
        assert_eq!(rule.okuri, Some("が".len()));
        assert_eq!(type_romaji(&table, "gq").0, "がい");
    }

    #[test]
    fn shift_rules_alias_keys() {
        let table = KanaTable::parse("+,<shift>;\n;,っ").unwrap();
        assert_eq!(table.shift_alias('+'), Some(';'));
        assert_eq!(table.shift_alias(';'), None);
        assert!(table.get("+").is_none());
    }

    #[test]
    fn continues_sees_prefixes_and_whole_inputs() {
        let table = KanaTable::builtin();
        assert!(table.continues("", 'k'));
        assert!(table.continues("k", 'y'));
        assert!(table.continues("k", 'a'));
        assert!(!table.continues("k", 'q'));
        assert!(!table.continues("", 'q'));
    }

    #[test]
    fn malformed_lines_report_their_number() {
        let err = |text: &str| match KanaTable::parse(text) {
            Err(KanaRuleError::Malformed { line, .. }) => line,
            Ok(_) => panic!("{text:?} parsed"),
        };
        assert_eq!(err("a,あ\nb"), 2);
        assert_eq!(err("a,あ,ア,ｱ,,x"), 1);
        assert_eq!(err(",あ"), 1);
        assert_eq!(err("a,"), 1);
        assert_eq!(err("ab,<shift>;"), 1);
        assert_eq!(err("a,<okuri>い"), 1);
        assert_eq!(err("a,あ<okuri>"), 1);
        assert_eq!(err("a,あ<okuri>い<okuri>う"), 1);
    }
}
