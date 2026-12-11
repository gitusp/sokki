use std::cmp::Reverse;

use super::lattice::{INFINITE, Kana};
use crate::dict::PosId;
use crate::kana::chars;

/// Added to the reading left as the kana typed, where no tier decides it.
const K_KANA: i32 = 4000;
/// Katakana counts as the kana typed unless it is this much cheaper than hiragana.
const KATA_MARGIN: i32 = 1000;
/// Added to a filling of the whole reading that is more than one word.
pub(crate) const K_WORD: i32 = 1000;
/// The words SKK-JISYO.L lists that stay on the list. The rest of the 50 are for the fallback.
const TIER0_SHOWN: usize = 40;
/// The cost of a word SKK-JISYO.L lists that Mozc does not have: after the ones Mozc has, in
/// SKK-JISYO.L's order.
const SKK_ONLY: i32 = 10_000_000;

/// Where a candidate of a reading the user marked off as one unit goes. A tier is a rule, not a
/// preference: nothing in a later tier comes before an earlier one, whatever the costs, the
/// context, or the learning say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Tier {
    /// A word SKK-JISYO.L lists for the reading, as SKK would show it.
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

/// How a learned entry puts its word first. An entry met only through its word's dictionary
/// form comes after one typed with the headword typed now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Rank {
    pub after_same_bunsetsu: bool,
    pub typed_headword: bool,
    pub stamp: u64,
}

/// A candidate in progress: a surface over one bunsetsu, with what ranks it.
pub(crate) struct Filling {
    pub surface: String,
    pub rid: PosId,
    /// The cost of the cheapest whole path through this surface, then the tier's adjustments.
    pub cost: i32,
    /// The cost that decides between one bunsetsu and a split.
    pub seg: i32,
    /// The words of the stem.
    pub words: usize,
    pub kana: Option<Kana>,
    /// One bunsetsu with a converted verb or adjective that ends in kana.
    pub inflected: bool,
    /// The cost of this surface as one word, or `INFINITE`.
    pub word_cost: i32,
    /// The cost of this surface as one word that is not an inflected form, or `INFINITE`.
    pub plain: i32,
    pub one_bunsetsu: bool,
    pub tier: Tier,
    /// A learned entry that puts it first in its tier.
    pub learned: Option<Rank>,
    /// What a learned entry takes off the cost.
    pub discount: i32,
}

impl Filling {
    /// A surface that no path of the lattice spells.
    pub fn unspelled(surface: String, rid: PosId, cost: i32, kana: Option<Kana>) -> Self {
        Filling {
            surface,
            rid,
            cost,
            seg: cost,
            words: 1,
            kana,
            inflected: false,
            word_cost: INFINITE,
            plain: INFINITE,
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

/// Adds the words in `listed`, SKK-JISYO.L's words for `reading`, that no filling spells.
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

/// Gives each filling of a reading the user marked off as one unit its tier, and sorts them.
/// `listed` holds SKK-JISYO.L's words for the reading, and is empty with okurigana.
pub(crate) fn order_unit(fillings: &mut Vec<Filling>, listed: &[&str]) {
    let hiragana = fillings
        .iter()
        .filter(|f| f.kana == Some(Kana::Hiragana))
        .map(|f| f.cost)
        .min()
        .unwrap_or(INFINITE);
    // The kana typed goes last only when one word spells the reading, or its stem.
    let word_exists = fillings.iter().any(|f| f.words == 1 && f.kana.is_none());
    for f in fillings.iter_mut() {
        if f.words > 1 {
            f.cost += K_WORD;
        }
        // Katakana is the kana typed too when the word is also written in hiragana. A loanword
        // has no such form, so its katakana is a real conversion.
        let as_typed = f.kana == Some(Kana::Hiragana)
            || (f.kana == Some(Kana::Katakana) && hiragana <= f.cost + KATA_MARGIN);
        f.seg = f.cost;
        f.tier = Tier::Fallback;
        if f.kana.is_some() && (f.learned.is_some() || f.discount > 0) {
            // Kana the user committed is what was typed, and it is always there.
            f.tier = Tier::Word;
        } else if as_typed {
            if word_exists {
                f.tier = Tier::Kana;
            } else {
                f.cost += K_KANA;
                f.seg += K_KANA;
            }
        } else if listed.contains(&f.surface.as_str()) {
            // A surface that is both, as 売り the noun and 売り the verb, counts as the plain
            // word, at that reading's cost.
            f.tier = if f.inflected && f.plain >= INFINITE {
                Tier::WordInflected
            } else {
                Tier::Word
            };
            f.cost = if f.plain < INFINITE {
                f.plain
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
