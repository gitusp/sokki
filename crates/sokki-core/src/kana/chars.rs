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

/// Whether `c` is hiragana, katakana, the long vowel mark, or a kana iteration mark.
pub fn is_kana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ' | 'ゝ' | 'ゞ' | 'ァ'..='ヺ' | 'ー' | 'ヽ' | 'ヾ')
}

pub fn kata_to_hira(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ァ'..='ヶ' | 'ヽ' | 'ヾ' => char::from_u32(c as u32 - KATA_OFFSET).unwrap_or(c),
            _ => c,
        })
        .collect()
}

const HANKAKU: [(char, &str); 92] = [
    ('ァ', "ｧ"),
    ('ア', "ｱ"),
    ('ィ', "ｨ"),
    ('イ', "ｲ"),
    ('ゥ', "ｩ"),
    ('ウ', "ｳ"),
    ('ェ', "ｪ"),
    ('エ', "ｴ"),
    ('ォ', "ｫ"),
    ('オ', "ｵ"),
    ('カ', "ｶ"),
    ('ガ', "ｶﾞ"),
    ('キ', "ｷ"),
    ('ギ', "ｷﾞ"),
    ('ク', "ｸ"),
    ('グ', "ｸﾞ"),
    ('ケ', "ｹ"),
    ('ゲ', "ｹﾞ"),
    ('コ', "ｺ"),
    ('ゴ', "ｺﾞ"),
    ('サ', "ｻ"),
    ('ザ', "ｻﾞ"),
    ('シ', "ｼ"),
    ('ジ', "ｼﾞ"),
    ('ス', "ｽ"),
    ('ズ', "ｽﾞ"),
    ('セ', "ｾ"),
    ('ゼ', "ｾﾞ"),
    ('ソ', "ｿ"),
    ('ゾ', "ｿﾞ"),
    ('タ', "ﾀ"),
    ('ダ', "ﾀﾞ"),
    ('チ', "ﾁ"),
    ('ヂ', "ﾁﾞ"),
    ('ッ', "ｯ"),
    ('ツ', "ﾂ"),
    ('ヅ', "ﾂﾞ"),
    ('テ', "ﾃ"),
    ('デ', "ﾃﾞ"),
    ('ト', "ﾄ"),
    ('ド', "ﾄﾞ"),
    ('ナ', "ﾅ"),
    ('ニ', "ﾆ"),
    ('ヌ', "ﾇ"),
    ('ネ', "ﾈ"),
    ('ノ', "ﾉ"),
    ('ハ', "ﾊ"),
    ('バ', "ﾊﾞ"),
    ('パ', "ﾊﾟ"),
    ('ヒ', "ﾋ"),
    ('ビ', "ﾋﾞ"),
    ('ピ', "ﾋﾟ"),
    ('フ', "ﾌ"),
    ('ブ', "ﾌﾞ"),
    ('プ', "ﾌﾟ"),
    ('ヘ', "ﾍ"),
    ('ベ', "ﾍﾞ"),
    ('ペ', "ﾍﾟ"),
    ('ホ', "ﾎ"),
    ('ボ', "ﾎﾞ"),
    ('ポ', "ﾎﾟ"),
    ('マ', "ﾏ"),
    ('ミ', "ﾐ"),
    ('ム', "ﾑ"),
    ('メ', "ﾒ"),
    ('モ', "ﾓ"),
    ('ャ', "ｬ"),
    ('ヤ', "ﾔ"),
    ('ュ', "ｭ"),
    ('ユ', "ﾕ"),
    ('ョ', "ｮ"),
    ('ヨ', "ﾖ"),
    ('ラ', "ﾗ"),
    ('リ', "ﾘ"),
    ('ル', "ﾙ"),
    ('レ', "ﾚ"),
    ('ロ', "ﾛ"),
    ('ヮ', "ﾜ"),
    ('ワ', "ﾜ"),
    ('ヰ', "ｲ"),
    ('ヱ', "ｴ"),
    ('ヲ', "ｦ"),
    ('ン', "ﾝ"),
    ('ヴ', "ｳﾞ"),
    ('ヵ', "ｶ"),
    ('ヶ', "ｹ"),
    ('ヷ', "ﾜﾞ"),
    ('ヸ', "ｲﾞ"),
    ('ヹ', "ｴﾞ"),
    ('ヺ', "ｦﾞ"),
    ('・', "･"),
    ('ー', "ｰ"),
];

const _: () = {
    let mut i = 0;
    while i < HANKAKU.len() {
        assert!(HANKAKU[i].0 as u32 == 'ァ' as u32 + i as u32);
        i += 1;
    }
};

/// Converts hiragana or katakana to half-width katakana, splitting voiced marks: `が` becomes `ｶﾞ`.
pub fn to_hankaku_kana(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in hira_to_kata(s).chars() {
        match c {
            'ァ'..='ー' => out.push_str(HANKAKU[(c as u32 - 'ァ' as u32) as usize].1),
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
