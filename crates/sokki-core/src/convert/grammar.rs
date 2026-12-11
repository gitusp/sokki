use std::collections::HashMap;

use super::lattice::INFINITE;
use crate::dict::{PosId, SystemDict};

/// What the converter reads from a POS name in `id.def`.
#[derive(Clone, Default)]
struct Pos {
    /// An inflectional ending or a conjunctive particle: what okurigana can be. A noun's
    /// particle never is.
    okuri: bool,
    inflects: bool,
    /// A particle, an auxiliary, or a suffix or non-content verb or adjective.
    function: bool,
    /// A content verb or adjective, whose dictionary form gives an SKK headword.
    content: bool,
    conjugation: String,
    base_form: bool,
}

/// A kana ending that okurigana can start: one of the dictionary's entries spelled in kana.
struct Ending {
    reading: String,
    lid: PosId,
    rid: PosId,
    cost: i32,
}

/// Tables the converter derives from the dictionary once.
pub(crate) struct Grammar {
    pos: Vec<Pos>,
    endings: HashMap<char, Vec<Ending>>,
    follow: Vec<i32>,
}

impl Grammar {
    pub fn new(dict: &SystemDict) -> Self {
        let pos: Vec<Pos> = (0..dict.pos_count())
            .map(|id| parse_pos(dict.pos_name(id as PosId)))
            .collect();
        let mut followers: HashMap<PosId, i32> = HashMap::new();
        dict.for_each_extension("", 2, |rest, e| {
            if e.surface == rest && pos[usize::from(e.lid)].function {
                let cost = followers.entry(e.lid).or_insert(INFINITE);
                *cost = (*cost).min(e.cost.into());
            }
        });
        let mut followers: Vec<(PosId, i32)> = followers.into_iter().collect();
        followers.sort_unstable();
        let follow = (0..dict.pos_count() as PosId)
            .map(|rid| {
                followers
                    .iter()
                    .map(|&(lid, cost)| dict.connection(rid, lid) + cost)
                    .fold(dict.connection(rid, 0), i32::min)
            })
            .collect();
        let mut endings: HashMap<char, Vec<Ending>> = HashMap::new();
        dict.for_each_extension("", 4, |rest, e| {
            if e.surface == rest && pos[usize::from(e.lid)].okuri {
                let first = rest.chars().next().expect("a key is never empty");
                endings.entry(first).or_default().push(Ending {
                    reading: rest.to_string(),
                    lid: e.lid,
                    rid: e.rid,
                    cost: e.cost.into(),
                });
            }
        });
        Grammar {
            pos,
            endings,
            follow,
        }
    }

    fn pos(&self, id: PosId) -> &Pos {
        &self.pos[usize::from(id)]
    }

    pub fn okuri(&self, id: PosId) -> bool {
        self.pos(id).okuri
    }

    pub fn inflects(&self, id: PosId) -> bool {
        self.pos(id).inflects
    }

    /// The cheapest way for a word whose right id is `rid` to go on after the reading ends:
    /// a kana ending or auxiliary of up to two kana, or nothing.
    pub fn follow(&self, rid: PosId) -> i32 {
        self.follow[usize::from(rid)]
    }

    /// Calls `f(lid, rid, cost)` for each kana ending whose reading goes on from `kana`, the
    /// okurigana typed so far.
    pub fn for_each_ending(&self, kana: &str, mut f: impl FnMut(PosId, PosId, i32)) {
        let Some(first) = kana.chars().next() else {
            return;
        };
        for ending in self.endings.get(&first).into_iter().flatten() {
            if ending.reading.len() > kana.len() && ending.reading.starts_with(kana) {
                f(ending.lid, ending.rid, ending.cost);
            }
        }
    }

    /// The okuri-ari headword and word of the dictionary form of the verb or adjective that
    /// starts `surface`, so that every form of one word shares a headword: 書く, 書け and 書いた
    /// are all かk → 書, 見た is みr → 見. Mozc merges some 五段 rows into one type (呼ん, 読ん
    /// and 死ん are all 五段動詞), so the dictionary form is the one the dictionary has: 呼ぶ,
    /// not 呼む. None when the bunsetsu does not start with such a word in kanji, or when the
    /// word does not inflect into the okurigana, which starts at char `stem` of `reading`: 良ぶ
    /// is not a form of 良い. A 一段 stem in kanji alone is a form, as 見 of 見た.
    pub fn dictionary_head(
        &self,
        dict: &SystemDict,
        reading: &str,
        surface: &str,
        stem: usize,
    ) -> Option<(String, String)> {
        let mut word: Option<(usize, i16, PosId, &str)> = None;
        dict.for_each_prefix(reading, |end, e| {
            let longer =
                word.is_none_or(|(len, cost, ..)| end > len || (end == len && e.cost < cost));
            if self.pos(e.lid).content
                && surface.starts_with(e.surface)
                && !e.surface.chars().all(is_hiragana)
                && longer
            {
                word = Some((end, e.cost, e.lid, e.surface));
            }
        });
        let (end, _, lid, s) = word?;
        let r = &reading[..end];
        let conjugation = &self.pos(lid).conjugation;
        let r_chars = r.chars().count();
        let into_okuri = r_chars > stem
            || (r_chars == stem && !s.chars().any(is_hiragana) && conjugation.starts_with("一段"));
        if !into_okuri {
            return None;
        }
        let mut pick: Option<((bool, i16), String, String)> = None;
        for (fr, fs) in dictionary_forms(r, s) {
            dict.for_each_prefix(&fr, |e_end, e| {
                let pos = self.pos(e.lid);
                if e_end == fr.len() && e.surface == fs && pos.content && pos.base_form {
                    let rank = (&pos.conjugation != conjugation, e.cost);
                    if pick.as_ref().is_none_or(|(best, ..)| rank < *best) {
                        pick = Some((rank, fr.clone(), fs.clone()));
                    }
                }
            });
        }
        let (_, dr, ds) = pick?;
        let (rc, sc): (Vec<char>, Vec<char>) = (dr.chars().collect(), ds.chars().collect());
        let run = sc.iter().rev().take_while(|&&c| is_hiragana(c)).count();
        if run == 0 || run >= rc.len() || rc[rc.len() - run..] != sc[sc.len() - run..] {
            return None;
        }
        let word: String = sc[..sc.len() - run].iter().collect();
        let mut key: String = rc[..rc.len() - run].iter().collect();
        if !surface.starts_with(&word) || !reading.starts_with(&key) {
            return None;
        }
        key.push(consonant(rc[rc.len() - run]));
        Some((key, word))
    }
}

/// What the dictionary form of an inflected word read `r` and spelled `s` can be.
fn dictionary_forms(r: &str, s: &str) -> Vec<(String, String)> {
    let drop_last = |x: &str| {
        let mut chars = x.chars();
        chars.next_back();
        chars.as_str().to_string()
    };
    let mut forms = vec![(r.to_string(), s.to_string())];
    if let Some(last) = s.chars().last().filter(|&c| is_hiragana(c)) {
        // 五段: the last kana inflects in its own row, or in a row whose 音便 it is.
        let base = match last {
            'っ' => "つるうく",
            'ん' => "ぬぶむ",
            'い' => "くぐう",
            'わ' | 'え' | 'お' => "う",
            c => match consonant(c) {
                'k' => "く",
                'g' => "ぐ",
                's' => "す",
                't' => "つ",
                'n' => "ぬ",
                'b' => "ぶ",
                'm' => "む",
                'r' => "る",
                _ => "",
            },
        };
        let (r_stem, s_stem) = (drop_last(r), drop_last(s));
        forms.extend(
            base.chars()
                .map(|x| (format!("{r_stem}{x}"), format!("{s_stem}{x}"))),
        );
    }
    // 一段: the stem, or a form that ends in れ, ろ or よ.
    forms.push((format!("{r}る"), format!("{s}る")));
    // 形容詞: the stem with an ending.
    let endings = [
        ("れ", "る"),
        ("ろ", "る"),
        ("よ", "る"),
        ("かっ", "い"),
        ("かろ", "い"),
        ("けれ", "い"),
        ("く", "い"),
        ("き", "い"),
        ("", "い"),
    ];
    for (ending, base) in endings {
        if let (Some(a), Some(b)) = (r.strip_suffix(ending), s.strip_suffix(ending)) {
            forms.push((format!("{a}{base}"), format!("{b}{base}")));
        }
    }
    forms
}

fn parse_pos(name: &str) -> Pos {
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| name.starts_with(p));
    let field = |i: usize| name.split(',').nth(i).unwrap_or("");
    Pos {
        okuri: starts(&["助動詞", "動詞", "形容詞", "助詞,接続助詞"]),
        inflects: starts(&["動詞", "形容詞", "助動詞"]),
        function: starts(&[
            "助詞",
            "助動詞",
            "動詞,接尾",
            "動詞,非自立",
            "形容詞,接尾",
            "形容詞,非自立",
        ]),
        content: starts(&["動詞,自立", "形容詞,自立"]),
        conjugation: field(4).to_string(),
        base_form: field(5) == "基本形",
    }
}

pub(crate) fn is_hiragana(c: char) -> bool {
    ('ぁ'..='ゖ').contains(&c)
}

/// The letter SKK keys okurigana by: the consonant of the kana's row, or the vowel itself.
/// `っ` is `t` and `ん` is `n`.
pub(crate) fn consonant(c: char) -> char {
    const ROWS: [(char, &str); 19] = [
        ('k', "かきくけこ"),
        ('g', "がぎぐげご"),
        ('s', "さしすせそ"),
        ('z', "ざじずぜぞ"),
        ('t', "たちつてとっ"),
        ('d', "だぢづでど"),
        ('n', "なにぬねのん"),
        ('h', "はひふへほ"),
        ('b', "ばびぶべぼ"),
        ('p', "ぱぴぷぺぽ"),
        ('m', "まみむめも"),
        ('y', "やゆよゃゅょ"),
        ('r', "らりるれろ"),
        ('w', "わをゎ"),
        ('a', "あぁ"),
        ('i', "いぃ"),
        ('u', "うぅゔ"),
        ('e', "えぇ"),
        ('o', "おぉ"),
    ];
    ROWS.iter()
        .find(|(_, row)| row.contains(c))
        .map_or(c, |&(letter, _)| letter)
}
