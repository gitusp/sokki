use super::*;
use crate::convert::testing::{TempDir, mini_dict, mini_source};

const NAMES: [&str; 5] = [
    "BOS/EOS,*,*,*,*,*,*",
    "名詞,一般,*,*,*,*,*",
    "助詞,格助詞,一般,*,*,*,を",
    "動詞,自立,*,*,五段・カ行イ音便,基本形,*",
    "助詞,終助詞,*,*,*,*,ね",
];
const NOUN: PosId = 1;
const CASE: PosId = 2;
const VERB: PosId = 3;
const FINAL: PosId = 4;

fn source() -> Source {
    let n = NAMES.len();
    let mut connection = format!("{n}\n");
    for rid in 0..n {
        for lid in 0..n {
            connection += &format!("{}\n", 100 * rid + lid + 1);
        }
    }
    Source {
        id_def: NAMES
            .iter()
            .enumerate()
            .map(|(i, name)| format!("{i} {name}\n"))
            .collect(),
        connection_single_column: connection,
        dictionaries: vec![
            "かく\t3\t3\t5000\t書く\nかく\t1\t1\t4000\t核\nか\t1\t1\t6000\t蚊\n".into(),
            "かくご\t1\t1\t3000\t覚悟\nを\t2\t2\t100\tを\nかくごう\t1\t1\t1\t書く合\tSPELLING_CORRECTION\n"
                .into(),
        ],
        segmenter_def: "# comment\n\
                        名詞 助詞,格助詞 false\n\
                        * 助詞 true\n\
                        動詞 * false\n"
            .into(),
        boundary_def: "PREFIX 助詞,格助詞 3000\n\
                       PREFIX 助詞 100\n\
                       PREFIX 名詞,一 500\n\
                       SUFFIX 動詞,自立,*,*,*,基本形 50\n"
            .into(),
        skk_jisyo: r#"{"okuri_nasi": {"kaku": ["核", "カク"]}}"#.into(),
    }
}

fn compile(src: &Source) -> (Vec<u8>, BuildStats) {
    let mut bytes = Vec::new();
    let stats = build(src, &mut bytes).unwrap();
    (bytes, stats)
}

fn prefixes(dict: &SystemDict, text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    dict.for_each_prefix(text, |end, e| found.push((end, e.surface.to_string())));
    found
}

#[test]
fn a_built_file_opens_from_disk_and_from_memory_alike() {
    let (bytes, stats) = compile(&source());
    assert_eq!(
        stats,
        BuildStats {
            entries: 5,
            readings: 4,
            pos_ids: 5,
            skk_keys: 1
        }
    );
    let dir = TempDir::new();
    let path = dir.path().join("system.dict");
    std::fs::write(&path, &bytes).unwrap();
    let mapped = SystemDict::open(&path).unwrap();
    let owned = SystemDict::from_bytes(bytes).unwrap();
    for dict in [&mapped, &owned] {
        assert_eq!(prefixes(dict, "かくご").len(), 4);
        assert_eq!(dict.connection(VERB, CASE), 303);
        assert!(!dict.is_boundary(NOUN, CASE));
        assert_eq!(dict.prefix_penalty(CASE), 3000);
        assert_eq!(dict.skk_words("kaku"), ["核", "カク"]);
        assert_eq!(dict.pos_name(VERB), NAMES[3]);
    }
}

#[test]
fn prefix_search_finds_every_reading_that_starts_the_text_cheapest_first() {
    let dict = SystemDict::from_bytes(compile(&source()).0).unwrap();
    let found = prefixes(&dict, "かくごを");
    let expected = [(3, "蚊"), (6, "核"), (6, "書く"), (9, "覚悟")];
    assert_eq!(
        found,
        expected.map(|(end, s)| (end, s.to_string())).to_vec()
    );
    assert!(prefixes(&dict, "んか").is_empty());
    assert!(prefixes(&dict, "").is_empty());
}

#[test]
fn spelling_corrections_are_left_out() {
    let dict = SystemDict::from_bytes(compile(&source()).0).unwrap();
    assert!(
        prefixes(&dict, "かくごう")
            .iter()
            .all(|(_, s)| s != "書く合")
    );
}

#[test]
fn connection_costs_are_indexed_right_id_first() {
    let dict = SystemDict::from_bytes(compile(&source()).0).unwrap();
    assert_eq!(dict.connection(VERB, CASE), 303);
    assert_eq!(dict.connection(CASE, VERB), 204);
    assert_eq!(dict.connection(NOUN, 0), 101);
    assert_eq!(dict.connection(0, 0), 0, "BOS to EOS is forced to 0");
}

#[test]
fn the_first_matching_segmenter_rule_decides_and_no_match_is_a_boundary() {
    let dict = SystemDict::from_bytes(compile(&source()).0).unwrap();
    assert!(!dict.is_boundary(NOUN, CASE), "rule 1");
    assert!(dict.is_boundary(NOUN, FINAL), "rule 2: rule 1 wants 格助詞");
    assert!(dict.is_boundary(VERB, CASE), "rule 2 comes before rule 3");
    assert!(!dict.is_boundary(VERB, NOUN), "rule 3");
    assert!(dict.is_boundary(NOUN, VERB), "no rule matches");
    assert!(dict.is_boundary(VERB, 0), "EOS beats rule 3");
    assert!(dict.is_boundary(0, CASE), "BOS");
}

#[test]
fn the_first_matching_penalty_rule_applies_and_patterns_match_whole_fields() {
    let dict = SystemDict::from_bytes(compile(&source()).0).unwrap();
    assert_eq!(dict.prefix_penalty(CASE), 3000);
    assert_eq!(dict.prefix_penalty(FINAL), 100);
    assert_eq!(
        dict.prefix_penalty(NOUN),
        0,
        "名詞,一 does not match 名詞,一般"
    );
    assert_eq!(dict.suffix_penalty(VERB), 50);
    assert_eq!(dict.suffix_penalty(NOUN), 0);
}

#[test]
fn bad_sources_name_the_file_and_line() {
    let mut src = source();
    src.dictionaries[1] = "かく\t1\t1\t1\t核\nかく\t9\t1\t1\t核\n".into();
    match build(&src, &mut Vec::new()) {
        Err(DictError::Source { file, line, .. }) => {
            assert_eq!((file.as_str(), line), ("dictionary01.txt", 2));
        }
        other => panic!("expected a source error, got {other:?}"),
    }
}

#[test]
fn a_bad_skk_jisyo_names_the_file_and_line() {
    let mut src = source();
    src.skk_jisyo = "{\n\"okuri_nasi\": {\"kaku\": [1]}\n}".into();
    match build(&src, &mut Vec::new()) {
        Err(DictError::Source { file, line, .. }) => {
            assert_eq!((file.as_str(), line), ("SKK-JISYO.L.json", 2));
        }
        other => panic!("expected a source error, got {other:?}"),
    }
}

#[test]
fn other_bytes_are_not_a_dictionary() {
    let (bytes, _) = compile(&source());
    assert!(matches!(
        SystemDict::from_bytes(b"not a dictionary".to_vec()),
        Err(DictError::BadFormat)
    ));
    assert!(matches!(
        SystemDict::from_bytes(bytes[..bytes.len() / 2].to_vec()),
        Err(DictError::BadFormat)
    ));
}

#[test]
fn verify_finds_a_flipped_byte_in_either_index() {
    let mut bytes = Vec::new();
    build(&mini_source(), &mut bytes).unwrap();
    SystemDict::from_bytes(bytes.clone())
        .unwrap()
        .verify()
        .unwrap();
    for section in [Section::Index, Section::SkkIndex] {
        let at = 24 + section as usize * 16;
        let middle = u64_at(&bytes, at) + u64_at(&bytes, at + 8) / 2;
        let mut flipped = bytes.clone();
        flipped[middle as usize] ^= 0x01;
        let dict = SystemDict::from_bytes(flipped).unwrap();
        assert!(matches!(dict.verify(), Err(DictError::BadFormat)));
    }
}

#[test]
fn a_dictionary_of_another_format_asks_for_a_rebuild() {
    let (mut bytes, _) = compile(&source());
    bytes[8..12].copy_from_slice(&1u32.to_le_bytes());
    let err = SystemDict::from_bytes(bytes)
        .err()
        .expect("format 1 does not open");
    assert!(matches!(err, DictError::Version { found: 1 }), "{err:?}");
    assert_eq!(err.remedy(), "Rebuild it with `sokki dict build`.");
}

#[test]
fn the_mini_fixture_compiles_and_finds_real_words() {
    let dict = mini_dict();
    let found = prefixes(&dict, "きょうはいい");
    assert!(found.contains(&(9, "今日".to_string())), "{found:?}");
    assert!(found.contains(&(3, "木".to_string())), "{found:?}");
}

#[test]
fn skk_keys_are_readings_and_abbrev_texts_without_number_templates() {
    let dict = mini_dict();
    assert_eq!(dict.skk_words("import"), ["インポート"]);
    assert_eq!(
        dict.skk_words("interface"),
        ["インターフェース", "インタフェース", "界面"]
    );
    assert_eq!(dict.skk_words("あい"), ["愛"]);
    assert!(
        dict.skk_words("#f").is_empty(),
        "`#` marks a number template"
    );
}

#[test]
fn lisp_empty_and_repeated_candidates_are_dropped_with_keys_they_leave_empty() {
    let mut src = source();
    src.skk_jisyo = r#"{"okuri_nasi": {"io": ["(concat \"I\\057O\")", "入出力", "", "入出力"],
                                       "lisp": ["(skk-version)"]}}"#
        .into();
    let (bytes, stats) = compile(&src);
    let dict = SystemDict::from_bytes(bytes).unwrap();
    assert_eq!(dict.skk_words("io"), ["入出力"]);
    assert!(dict.skk_words("lisp").is_empty());
    assert_eq!(stats.skk_keys, 1);
}

#[test]
fn skk_candidates_with_a_control_character_are_dropped() {
    let mut src = source();
    src.skk_jisyo = r#"{"okuri_nasi": {"cls": ["\u001b[2J", "消去"]}}"#.into();
    let dict = SystemDict::from_bytes(compile(&src).0).unwrap();
    assert_eq!(dict.skk_words("cls"), ["消去"]);
}

#[test]
fn skk_lookup_wants_the_whole_key_in_its_case() {
    let dict = mini_dict();
    assert_eq!(dict.skk_words("Windows"), ["ウィンドウズ"]);
    assert!(dict.skk_words("Import").is_empty());
    assert!(dict.skk_words("impor").is_empty());
    assert!(dict.skk_words("imports").is_empty());
}

#[test]
fn every_pos_id_keeps_its_id_def_name() {
    let dict = SystemDict::from_bytes(compile(&source()).0).unwrap();
    for (id, name) in NAMES.iter().enumerate() {
        assert_eq!(dict.pos_name(id as PosId), *name);
    }
}

mod user_dict {
    use super::*;

    const WRITTEN: &str = r#";; -*- mode: fundamental; coding: utf-8 -*-
;; okuri-ari entries.
かk /書/[く/書/]/
;; okuri-nasi entries.
;; a comment
そっき /sokki;the IME/速記/sokki/
すら /(concat "a\057b\073c")/(concat "q\"\\")/(skk-version)/(concat "x" " y")/
いお /(concat "I\057O")/
"#;

    fn dict_with(dir: &TempDir, text: &str) -> (std::path::PathBuf, UserDict) {
        let path = dir.path().join("user-dict");
        std::fs::write(&path, text).unwrap();
        let dict = UserDict::load(&path).unwrap();
        (path, dict)
    }

    #[test]
    fn a_missing_file_is_an_empty_dictionary() {
        let dir = TempDir::new();
        let dict = UserDict::load(&dir.path().join("user-dict")).unwrap();
        assert!(dict.words("そっき").is_empty());
    }

    #[test]
    fn words_drop_annotations_repeats_and_lisp_but_read_concat() {
        let dir = TempDir::new();
        let (_, dict) = dict_with(&dir, WRITTEN);
        assert_eq!(dict.words("そっき"), ["sokki", "速記"]);
        assert_eq!(dict.words("すら"), ["a/b;c", "q\"\\", "x y"]);
        assert_eq!(dict.words("いお"), ["I/O"]);
        assert!(dict.words("かk").is_empty());
        assert!(dict.words("そ").is_empty());
    }

    #[test]
    fn okuri_ari_words_leave_out_the_blocks_for_one_okurigana() {
        let dir = TempDir::new();
        let (_, dict) = dict_with(&dir, ";; okuri-ari entries.\nかk /書/[く/描/]/欠/\n");
        assert_eq!(dict.okuri_words("かk"), ["書", "欠"]);
        assert!(dict.okuri_words("か").is_empty());
        assert!(dict.words("かk").is_empty());
    }

    #[test]
    fn an_okuri_ari_registration_goes_first_and_saves_under_okuri_ari() {
        let dir = TempDir::new();
        let (path, mut dict) = dict_with(&dir, WRITTEN);
        dict.register_okuri("ほげr", "歩解");
        dict.register_okuri("かk", "掻");
        dict.register_okuri("かk", "書");
        assert_eq!(dict.okuri_words("ほげr"), ["歩解"]);
        assert_eq!(dict.okuri_words("かk"), ["書", "掻"]);
        assert!(dict.words("ほげr").is_empty());
        dict.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(
            saved.contains(
                "\n;; okuri-ari entries.\nかk /書/掻/[く/書/]/\nほげr /歩解/\n;; okuri-nasi entries.\n"
            ),
            "{saved}"
        );
    }

    #[test]
    fn entries_before_a_marker_are_okuri_nasi() {
        let dir = TempDir::new();
        let (_, dict) = dict_with(&dir, "ぐぐ /ググ/\n");
        assert_eq!(dict.words("ぐぐ"), ["ググ"]);
    }

    #[test]
    fn a_word_with_a_control_character_is_not_a_word() {
        let dir = TempDir::new();
        let (_, dict) = dict_with(&dir, r#"くりあ /(concat "\033[2J")/消去/"#);
        assert_eq!(dict.words("くりあ"), ["消去"]);
    }

    #[test]
    fn a_key_that_starts_with_a_semicolon_survives_a_save() {
        let dir = TempDir::new();
        let path = dir.path().join("user-dict");
        let mut dict = UserDict::load(&path).unwrap();
        dict.register(";sig", "Signature");
        dict.save(&path).unwrap();
        assert_eq!(UserDict::load(&path).unwrap().words(";sig"), ["Signature"]);
    }

    #[test]
    fn a_line_whose_key_has_a_space_is_a_comment() {
        let dir = TempDir::new();
        let (_, dict) = dict_with(&dir, ";; a /b/\n;; see /usr/share/skk/\n");
        assert!(dict.words(";; a").is_empty());
        assert!(dict.words(";; see").is_empty());
    }

    #[test]
    fn a_registered_word_comes_first_and_one_already_there_moves() {
        let dir = TempDir::new();
        let (_, mut dict) = dict_with(&dir, WRITTEN);
        dict.register("ぐぐ", "ググ");
        dict.register("ぐぐ", "Google");
        assert_eq!(dict.words("ぐぐ"), ["Google", "ググ"]);
        dict.register("そっき", "速記");
        assert_eq!(dict.words("そっき"), ["速記", "sokki"]);
        dict.register("そっき", "sokki");
        assert_eq!(dict.words("そっき"), ["sokki", "速記"]);
    }

    #[test]
    fn a_save_writes_every_entry_sorted_by_reading_as_the_file_wrote_it() {
        let dir = TempDir::new();
        let (path, mut dict) = dict_with(&dir, WRITTEN);
        dict.register("ぐぐ", "ググ");
        dict.register("すら", "速記");
        dict.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            saved,
            r#";; -*- mode: fundamental; coding: utf-8 -*-
;; okuri-ari entries.
かk /書/[く/書/]/
;; okuri-nasi entries.
いお /(concat "I\057O")/
ぐぐ /ググ/
すら /速記/(concat "a\057b\073c")/(concat "q\"\\")/(skk-version)/(concat "x" " y")/
そっき /sokki;the IME/速記/sokki/
"#
        );
        let loaded = UserDict::load(&path).unwrap();
        assert_eq!(loaded.words("ぐぐ"), ["ググ"]);
        assert_eq!(loaded.words("すら"), ["速記", "a/b;c", "q\"\\", "x y"]);
    }

    #[test]
    fn a_word_the_line_format_would_misread_is_saved_in_concat() {
        let dir = TempDir::new();
        let path = dir.path().join("sub").join("user-dict");
        let mut dict = UserDict::load(&path).unwrap();
        let words = ["a/b", "x;y", "(note)", "c:\\d \"e\""];
        for word in words.iter().rev() {
            dict.register("ためし", word);
        }
        dict.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(
            saved.contains(
                r#"ためし /(concat "a\057b")/(concat "x\073y")/(concat "(note)")/c:\d "e"/"#
            ),
            "{saved}"
        );
        let loaded = UserDict::load(&path).unwrap();
        assert_eq!(loaded.words("ためし"), words);
    }

    #[test]
    fn a_word_that_opens_like_an_okurigana_block_stays_a_word() {
        let dir = TempDir::new();
        let path = dir.path().join("user-dict");
        let mut dict = UserDict::load(&path).unwrap();
        dict.register("wip", "作業中");
        dict.register("wip", "[WIP]");
        dict.register("wip", "[WIP]");
        assert_eq!(dict.words("wip"), ["[WIP]", "作業中"]);
        dict.save(&path).unwrap();
        assert_eq!(
            UserDict::load(&path).unwrap().words("wip"),
            ["[WIP]", "作業中"]
        );
    }

    #[test]
    fn a_removal_takes_every_candidate_that_reads_as_the_word() {
        let dir = TempDir::new();
        let (path, mut dict) = dict_with(&dir, WRITTEN);
        dict.remove("そっき", "sokki");
        assert_eq!(dict.words("そっき"), ["速記"]);
        dict.remove("すら", "a/b;c");
        assert_eq!(dict.words("すら"), ["q\"\\", "x y"]);
        dict.remove("いお", "I/O");
        assert!(dict.words("いお").is_empty());
        dict.remove_okuri("かk", "書");
        assert!(dict.okuri_words("かk").is_empty());
        dict.save(&path).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#";; -*- mode: fundamental; coding: utf-8 -*-
;; okuri-ari entries.
かk /[く/書/]/
;; okuri-nasi entries.
すら /(concat "q\"\\")/(skk-version)/(concat "x" " y")/
そっき /速記/
"#
        );
    }

    #[test]
    fn a_save_leaves_the_file_alone_until_a_removal_finds_its_word() {
        let dir = TempDir::new();
        let (path, mut dict) = dict_with(&dir, WRITTEN);
        dict.remove("そっき", "速");
        dict.remove("ぐぐ", "ググ");
        dict.remove_okuri("そっき", "sokki");
        dict.save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), WRITTEN);
        dict.remove("いお", "I/O");
        dict.save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("いお"));
    }

    #[test]
    fn a_save_leaves_the_file_alone_until_a_registration() {
        let dir = TempDir::new();
        let (path, mut dict) = dict_with(&dir, WRITTEN);
        dict.save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), WRITTEN);
        std::fs::write(&path, "edited by hand\n").unwrap();
        dict.save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "edited by hand\n");
        dict.register("ぐぐ", "ググ");
        dict.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("\nぐぐ /ググ/\n"), "{saved}");
        let missing = dir.path().join("never-registered");
        UserDict::load(&missing).unwrap().save(&missing).unwrap();
        assert!(!missing.exists());
    }
}
