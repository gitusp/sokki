//! One store and one rule for learning. Every commit, whether the user marked the bunsetsu off
//! or the converter cut it, is kept the way an SKK personal dictionary keeps it. A learned word
//! comes first in its tier where the user marked the reading off, or after the same bunsetsu
//! it was committed after. Elsewhere it is a discount on the cost.

use super::grammar::{Grammar, consonant, is_hiragana};
use super::history::{History, Learned, Okuri};
use super::lattice::Kana;
use super::rank::{Filling, Rank};
use crate::dict::{PosId, SystemDict};
use crate::kana::chars;

/// The discount of an entry with the same headword and the same first okurigana kana.
const SAME_FORM_DISCOUNT: i32 = 900;
/// The discount of an entry with the same headword and another okurigana kana, as かk → 書
/// from 書く met as 書け.
const OTHER_FORM_DISCOUNT: i32 = 350;
/// The percent of the discount an entry keeps when its headword has a newer entry.
const OLDER_PERCENT: i32 = 50;

/// A bunsetsu read as an okuri-ari entry: the run of hiragana that ends its surface is the
/// okurigana, when the reading ends with it and something is left. きが/気が is きg → 気, and
/// かいた/書いた is かi → 書. Any other bunsetsu is okuri-nasi: き → 木, そのご → その後.
pub(crate) struct AriUnit {
    pub key: String,
    pub word: String,
    pub kana: char,
    /// Where the okurigana starts in the reading, in chars.
    pub stem: usize,
}

pub(crate) fn ari_unit(reading: &str, surface: &str) -> Option<AriUnit> {
    let (rc, sc): (Vec<char>, Vec<char>) = (reading.chars().collect(), surface.chars().collect());
    let kana = |c: &char| is_hiragana(*c) || ('ァ'..='ヺ').contains(c) || *c == 'ー';
    let run = sc.iter().rev().take_while(|&&c| is_hiragana(c)).count();
    let okurigana = run > 0
        && run < rc.len()
        && !sc.iter().all(kana)
        && rc[rc.len() - run..] == sc[sc.len() - run..];
    if !okurigana {
        return None;
    }
    let stem = rc.len() - run;
    let mut key: String = rc[..stem].iter().collect();
    key.push(consonant(rc[stem]));
    Some(AriUnit {
        key,
        word: sc[..sc.len() - run].iter().collect(),
        kana: rc[stem],
        stem,
    })
}

/// The stem of `surface` when it ends with the okurigana `tail`, which a form committed in
/// katakana spells in katakana.
fn stem_of<'a>(surface: &'a str, tail: &str) -> Option<&'a str> {
    surface
        .strip_suffix(tail)
        .or_else(|| surface.strip_suffix(chars::hira_to_kata(tail).as_str()))
}

/// One committed bunsetsu: its reading, where okurigana starts in it, and its surface.
pub(crate) struct Unit<'a> {
    pub reading: &'a str,
    pub okuri: Option<usize>,
    pub surface: &'a str,
}

/// Keeps the bunsetsu of one commit, which came after the bunsetsu `prev`. A bunsetsu typed
/// with okurigana is kept okuri-ari, as SKK keeps it. Any other is kept as `ari_unit` reads
/// it. A single bunsetsu is also kept okuri-nasi under its whole reading, as SKK keeps a ▽
/// without okurigana. Okuri-ari entries are also kept under the headword of the word's
/// dictionary form.
pub(crate) fn learn_commit(
    history: &mut History,
    grammar: &Grammar,
    dict: &SystemDict,
    prev: &str,
    units: &[Unit],
    stamp: u64,
) {
    let single = units.len() == 1;
    let mut prev = prev.to_string();
    for unit in units {
        let (r, s) = (unit.reading, unit.surface);
        let rc: Vec<char> = r.chars().collect();
        let ari = match unit.okuri.filter(|&k| k < rc.len()) {
            Some(k) => {
                let tail: String = rc[k..].iter().collect();
                stem_of(s, &tail).map(|stem| {
                    let mut key: String = rc[..k].iter().collect();
                    key.push(consonant(rc[k]));
                    (key, stem.to_string(), rc[k], k)
                })
            }
            None => {
                let ari = ari_unit(r, s);
                if single || ari.is_none() {
                    history.put_nasi(r, s, &prev, stamp);
                }
                ari.map(|a| (a.key, a.word, a.kana, a.stem))
            }
        };
        if let Some((key, word, kana, stem)) = ari {
            let typed = || Okuri {
                kana,
                head: key.clone(),
            };
            if let Some((head, head_word)) = grammar
                .dictionary_head(dict, r, s, stem)
                .filter(|(head, _)| *head != key)
            {
                history.put_ari(&head, &head_word, &prev, typed(), stamp);
            }
            history.put_ari(&key, &word, &prev, typed(), stamp);
        }
        prev = s.to_string();
    }
}

/// What the entries of one headword say about `word`: a rank that puts it first, and the
/// largest discount of the entries that do not.
struct Judge<'a> {
    /// The bunsetsu before the one being converted.
    context: &'a str,
}

impl Judge<'_> {
    fn judge(
        &self,
        entries: &[Learned],
        word: &str,
        kana: Option<char>,
        marked: bool,
        head: &str,
    ) -> (Option<Rank>, i32) {
        let newest = entries.iter().map(|e| e.stamp).max();
        let (mut rank, mut discount) = (None, 0);
        for e in entries.iter().filter(|e| e.word == word) {
            let after_same_bunsetsu = !self.context.is_empty() && e.prev == self.context;
            let typed_headword = e.okuri.as_ref().is_none_or(|o| o.head == head);
            if (marked && typed_headword) || after_same_bunsetsu {
                rank = rank.max(Some(Rank {
                    after_same_bunsetsu,
                    typed_headword,
                    stamp: e.stamp,
                }));
            } else {
                let full = if e.okuri.as_ref().map(|o| o.kana) == kana {
                    SAME_FORM_DISCOUNT
                } else {
                    OTHER_FORM_DISCOUNT
                };
                let d = if Some(e.stamp) == newest {
                    full
                } else {
                    full * OLDER_PERCENT / 100
                };
                discount = discount.max(d);
            }
        }
        (rank, discount)
    }
}

/// The rank of `word` among the abbrev entries of `text`, which the user always marks off.
pub(crate) fn abbrev_rank(
    history: &History,
    text: &str,
    word: &str,
    context: &str,
) -> Option<Rank> {
    let judge = Judge { context };
    judge.judge(history.nasi(text), word, None, true, text).0
}

/// Where a conversion's fillings meet the history.
pub(crate) struct Lookup<'a> {
    pub history: &'a History,
    pub grammar: &'a Grammar,
    pub dict: &'a SystemDict,
    pub reading: &'a str,
    pub okuri: Option<usize>,
    /// The bunsetsu before this one.
    pub context: &'a str,
    /// The user marked the reading off as this one bunsetsu.
    pub unit: bool,
}

impl Lookup<'_> {
    /// Marks each filling with what the history says about it. Learning never moves a bunsetsu
    /// end. In a unit, kana the user committed becomes a filling even when no path spells it.
    pub fn apply(&self, fillings: &mut Vec<Filling>, rid: PosId) {
        let history = self.history;
        if history.is_empty() {
            return;
        }
        let judge = Judge {
            context: self.context,
        };
        let rc: Vec<char> = self.reading.chars().collect();
        let okuri_key = self.okuri.map(|k| {
            let mut key: String = rc[..k].iter().collect();
            key.push(consonant(rc[k]));
            (key, rc[k..].iter().collect::<String>())
        });
        let best = |a: (Option<Rank>, i32), b: (Option<Rank>, i32)| (a.0.max(b.0), a.1.max(b.1));
        for f in fillings.iter_mut() {
            let mut got = (None, 0);
            match &okuri_key {
                Some((key, tail)) => {
                    // With one okurigana kana typed, 厚か is 厚かましい (あつk) or 厚かった
                    // (あつi), so the dictionary form's headword counts too.
                    let stem = stem_of(&f.surface, tail).filter(|_| history.has_okuri_ari());
                    if let Some(stem) = stem {
                        let kana = tail.chars().next();
                        let heads = std::iter::once((key.clone(), stem.to_string())).chain(
                            self.grammar.dictionary_head(
                                self.dict,
                                self.reading,
                                &f.surface,
                                self.okuri.unwrap_or(0),
                            ),
                        );
                        for (k, word) in heads {
                            got = best(got, judge.judge(history.ari(&k), &word, kana, true, key));
                        }
                    }
                }
                None => match ari_unit(self.reading, &f.surface) {
                    None => {
                        let entries = history.nasi(self.reading);
                        got = judge.judge(entries, &f.surface, None, self.unit, self.reading);
                    }
                    Some(a) => {
                        let dictionary_head = history.has_okuri_ari().then(|| {
                            self.grammar.dictionary_head(
                                self.dict,
                                self.reading,
                                &f.surface,
                                a.stem,
                            )
                        });
                        let heads = std::iter::once((a.key.clone(), a.word.clone()))
                            .chain(dictionary_head.flatten());
                        for (k, word) in heads {
                            let entries = history.ari(&k);
                            got = best(
                                got,
                                judge.judge(entries, &word, Some(a.kana), false, &a.key),
                            );
                        }
                        if self.unit {
                            let entries = history.nasi(self.reading);
                            let g = judge.judge(entries, &f.surface, None, true, self.reading);
                            got = best(got, g);
                        }
                    }
                },
            }
            (f.learned, f.discount) = got;
        }
        if !self.unit {
            return;
        }
        let (entries, tail, head) = match &okuri_key {
            Some((key, tail)) => (history.ari(key), tail.as_str(), key.as_str()),
            None => (history.nasi(self.reading), "", self.reading),
        };
        let cost = fillings.first().map_or(0, |f| f.cost);
        let mut committed_kana: Vec<Filling> = Vec::new();
        for e in entries {
            let forms = [tail.to_string(), chars::hira_to_kata(tail)];
            let Some((full, kana)) = forms.iter().find_map(|tail| {
                let full = format!("{}{tail}", e.word);
                Kana::of(&full, self.reading).map(|kana| (full, kana))
            }) else {
                continue;
            };
            let spelled = |f: &Filling| f.surface == full;
            if fillings.iter().any(spelled) || committed_kana.iter().any(spelled) {
                continue;
            }
            let (learned, discount) =
                judge.judge(entries, &e.word, tail.chars().next(), true, head);
            committed_kana.push(Filling {
                learned,
                discount,
                ..Filling::unspelled(full, rid, cost, Some(kana))
            });
        }
        fillings.append(&mut committed_kana);
    }
}
