/// Distance from a hiragana code point to its katakana counterpart.
const KATA_OFFSET: u32 = 0x60;

/// Katakana for hiragana, including `ゔ`, `ゕ`, `ゖ` and the iteration marks. Other characters pass through.
pub fn hira_to_kata(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ぁ'..='ゖ' | 'ゝ' | 'ゞ' => char::from_u32(c as u32 + KATA_OFFSET).unwrap_or(c),
            _ => c,
        })
        .collect()
}

pub fn kata_to_hira(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ァ'..='ヶ' | 'ヽ' | 'ヾ' => char::from_u32(c as u32 - KATA_OFFSET).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Half-width forms of `ァ` (U+30A1) through `ー` (U+30FC), in code point order.
const HANKAKU: [&str; 92] = [
    "ｧ", "ｱ", "ｨ", "ｲ", "ｩ", "ｳ", "ｪ", "ｴ", "ｫ", "ｵ", // ァ..オ
    "ｶ", "ｶﾞ", "ｷ", "ｷﾞ", "ｸ", "ｸﾞ", "ｹ", "ｹﾞ", "ｺ", "ｺﾞ", // カ..ゴ
    "ｻ", "ｻﾞ", "ｼ", "ｼﾞ", "ｽ", "ｽﾞ", "ｾ", "ｾﾞ", "ｿ", "ｿﾞ", // サ..ゾ
    "ﾀ", "ﾀﾞ", "ﾁ", "ﾁﾞ", "ｯ", "ﾂ", "ﾂﾞ", "ﾃ", "ﾃﾞ", "ﾄ", "ﾄﾞ", // タ..ド
    "ﾅ", "ﾆ", "ﾇ", "ﾈ", "ﾉ", // ナ..ノ
    "ﾊ", "ﾊﾞ", "ﾊﾟ", "ﾋ", "ﾋﾞ", "ﾋﾟ", "ﾌ", "ﾌﾞ", "ﾌﾟ", "ﾍ", "ﾍﾞ", "ﾍﾟ", "ﾎ", "ﾎﾞ", "ﾎﾟ", // ハ..ポ
    "ﾏ", "ﾐ", "ﾑ", "ﾒ", "ﾓ", // マ..モ
    "ｬ", "ﾔ", "ｭ", "ﾕ", "ｮ", "ﾖ", // ャ..ヨ
    "ﾗ", "ﾘ", "ﾙ", "ﾚ", "ﾛ", // ラ..ロ
    "ﾜ", "ﾜ", "ｲ", "ｴ", "ｦ", "ﾝ", "ｳﾞ", "ｶ", "ｹ", // ヮ..ヶ
    "ﾜﾞ", "ｲﾞ", "ｴﾞ", "ｦﾞ", "･", "ｰ", // ヷ..ー
];

/// Converts hiragana or katakana to half-width katakana, splitting voiced marks: `が` becomes `ｶﾞ`.
pub fn to_hankaku_kana(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in hira_to_kata(s).chars() {
        match c {
            'ァ'..='ー' => out.push_str(HANKAKU[(c as u32 - 'ァ' as u32) as usize]),
            '。' => out.push('｡'),
            '「' => out.push('｢'),
            '」' => out.push('｣'),
            '、' => out.push('､'),
            '゛' => out.push('ﾞ'),
            '゜' => out.push('ﾟ'),
            _ => out.push(c),
        }
    }
    out
}

/// Maps printable ASCII to its full-width form. Space maps to U+3000.
pub fn to_zenkaku_ascii(c: char) -> char {
    match c {
        ' ' => '\u{3000}',
        '!'..='~' => char::from_u32(c as u32 + 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiragana_and_katakana_round_trip() {
        let hira = "ぁあがゔゕゖゝゞっー、";
        assert_eq!(hira_to_kata(hira), "ァアガヴヵヶヽヾッー、");
        assert_eq!(kata_to_hira(&hira_to_kata(hira)), hira);
        assert_eq!(kata_to_hira("ヷabc"), "ヷabc");
    }

    #[test]
    fn hankaku_splits_voiced_marks() {
        assert_eq!(to_hankaku_kana("がっこう"), "ｶﾞｯｺｳ");
        assert_eq!(to_hankaku_kana("パーティー"), "ﾊﾟｰﾃｨｰ");
        assert_eq!(to_hankaku_kana("ゔぁ、「を」。ヶ"), "ｳﾞｧ､｢ｦ｣｡ｹ");
        assert_eq!(to_hankaku_kana("ヷヺ・"), "ﾜﾞｦﾞ･");
        assert_eq!(to_hankaku_kana("ん漢1"), "ﾝ漢1");
    }

    #[test]
    fn every_katakana_has_a_halfwidth_form() {
        for c in 'ァ'..='ー' {
            let half = to_hankaku_kana(&c.to_string());
            assert!(
                half.chars().all(|h| ('｡'..='ﾟ').contains(&h)),
                "{c} became {half}"
            );
        }
    }

    #[test]
    fn zenkaku_ascii() {
        assert_eq!(to_zenkaku_ascii('a'), 'ａ');
        assert_eq!(to_zenkaku_ascii('~'), '～');
        assert_eq!(to_zenkaku_ascii('!'), '！');
        assert_eq!(to_zenkaku_ascii(' '), '\u{3000}');
        assert_eq!(to_zenkaku_ascii('あ'), 'あ');
    }
}
