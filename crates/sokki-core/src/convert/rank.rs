use std::cmp::Reverse;

use super::lattice::{INFINITE, Kana};
use crate::dict::PosId;
use crate::kana::chars;

const K_KANA: i32 = 4000;
const KATA_MARGIN: i32 = 1000;
pub(crate) const K_WORD: i32 = 1000;
const TIER0_SHOWN: usize = 40;
const SKK_ONLY: i32 = 10_000_000;
const REGISTERED: i32 = -SKK_ONLY;

/// Where a candidate of a reading the user marked off as one unit goes. A tier is a rule, not a
/// preference: nothing in a later tier comes before an earlier one, whatever the costs, the
/// context, or the learning say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Tier {
    /// A word the user registered for the reading, newest first, then a word SKK-JISYO.L lists
    /// for it, as SKK would show it.
    Word,
    /// A word SKK-JISYO.L lists that inflects with a kana ending, as 売り. A word without
    /// okurigana comes first.
    WordInflected,
    /// What SKK-JISYO.L does not list, by Mozc's cost: a name only Mozc has, an inflecting
    /// word, or words strung together.
    Fallback,
    /// The kana typed, when a word spells the reading.
    Kana,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rank {
    pub after_same_bunsetsu: bool,
    pub typed_headword: bool,
    pub stamp: u64,
}

pub(crate) struct Filling {
    pub surface: String,
    pub rid: PosId,
    pub cost: i32,
    pub unit_cost: i32,
    pub stem_words: usize,
    pub kana: Option<Kana>,
    pub inflected: bool,
    pub word_cost: i32,
    pub plain_word_cost: i32,
    pub one_bunsetsu: bool,
    pub tier: Tier,
    pub learned: Option<Rank>,
    pub discount: i32,
}

impl Filling {
    pub fn unspelled(surface: String, rid: PosId, cost: i32, kana: Option<Kana>) -> Self {
        Filling {
            surface,
            rid,
            cost,
            unit_cost: cost,
            stem_words: 1,
            kana,
            inflected: false,
            word_cost: INFINITE,
            plain_word_cost: INFINITE,
            one_bunsetsu: true,
            tier: Tier::Fallback,
            learned: None,
            discount: 0,
        }
    }
}

pub(crate) fn sort(fillings: &mut [Filling]) {
    fillings.sort_by_key(|f| (f.tier, Reverse(f.learned), f.cost - f.discount));
}

pub(crate) fn add_unspelled_words(
    fillings: &mut Vec<Filling>,
    listed: &[&str],
    reading: &str,
    rid: PosId,
) {
    let katakana = chars::hira_to_kata(reading);
    for (i, &word) in listed.iter().enumerate() {
        if word != reading && word != katakana && fillings.iter().all(|f| f.surface != word) {
            let cost = SKK_ONLY + i as i32;
            fillings.push(Filling {
                word_cost: cost,
                ..Filling::unspelled(word.to_string(), rid, cost, None)
            });
        }
    }
}

pub(crate) fn add_registered_words(
    fillings: &mut Vec<Filling>,
    registered: &[String],
    reading: &str,
    rid: PosId,
) {
    for word in registered {
        if fillings.iter().all(|f| f.surface != *word) {
            let kana = Kana::of(word, reading);
            fillings.push(Filling::unspelled(word.clone(), rid, REGISTERED, kana));
        }
    }
}

pub(crate) fn order_unit(
    fillings: &mut Vec<Filling>,
    listed: &[&str],
    registered: &[String],
    okuri: bool,
) {
    let hiragana = fillings
        .iter()
        .filter(|f| f.kana == Some(Kana::Hiragana))
        .map(|f| f.cost)
        .min()
        .unwrap_or(INFINITE);
    let word_exists = fillings
        .iter()
        .any(|f| f.stem_words == 1 && f.kana.is_none());
    for f in fillings.iter_mut() {
        if f.stem_words > 1 {
            f.cost += K_WORD;
        }
        // Katakana is the kana typed too when the word is also written in hiragana. A loanword
        // has no such form, so its katakana is a real conversion.
        let as_typed = f.kana == Some(Kana::Hiragana)
            || (f.kana == Some(Kana::Katakana) && hiragana <= f.cost + KATA_MARGIN);
        f.unit_cost = f.cost;
        f.tier = Tier::Fallback;
        if let Some(newer) = registered.iter().position(|w| *w == f.surface) {
            // With okurigana SKK-JISYO.L lists nothing, so a word the user learned there is a
            // fallback too, and stays ahead of a registered word.
            f.tier = if okuri { Tier::Fallback } else { Tier::Word };
            f.cost = REGISTERED + newer as i32;
        } else if f.kana.is_some() && (f.learned.is_some() || f.discount > 0) {
            // Kana the user committed is what was typed, and it is always there.
            f.tier = Tier::Word;
        } else if as_typed {
            if word_exists {
                f.tier = Tier::Kana;
            } else {
                f.cost += K_KANA;
                f.unit_cost += K_KANA;
            }
        } else if listed.contains(&f.surface.as_str()) {
            // A surface that is both, as 売り the noun and 売り the verb, counts as the plain
            // word, at that reading's cost.
            f.tier = if f.inflected && f.plain_word_cost >= INFINITE {
                Tier::WordInflected
            } else {
                Tier::Word
            };
            f.cost = if f.plain_word_cost < INFINITE {
                f.plain_word_cost
            } else {
                f.cost.min(f.word_cost)
            };
        }
    }
    sort(fillings);
    // SKK-JISYO.L lists more than 50 words for some readings (こう has 250), and the fallback
    // must stay on the list, so the listed words give up their tail.
    let mut kept = 0;
    fillings.retain(|f| {
        f.tier > Tier::WordInflected || {
            kept += 1;
            kept <= TIER0_SHOWN
        }
    });
}
