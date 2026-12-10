use super::*;
use crate::convert::testing::{TempDir, mini_dict};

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
            abbrev_keys: 1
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
        assert_eq!(dict.abbrev("kaku"), ["核", "カク"]);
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
fn surface_search_finds_the_cheapest_entry_per_pos_whatever_its_reading() {
    let mut src = source();
    src.dictionaries
        .push("さね\t1\t1\t3500\t核\nかく\t2\t2\t7000\t核\nかくい\t1\t1\t9000\t核\n".into());
    let dict = SystemDict::from_bytes(compile(&src).0).unwrap();
    let mut found = Vec::new();
    dict.for_each_surface_prefix("核を書く", |end, e| {
        found.push((end, e.surface, e.lid, e.rid, e.cost))
    });
    assert_eq!(
        found,
        [(3, "核", NOUN, NOUN, 3500), (3, "核", CASE, CASE, 7000)]
    );
    let mut verbs = Vec::new();
    dict.for_each_surface_prefix("書くか", |end, e| verbs.push((end, e.surface)));
    assert_eq!(verbs, [(6, "書く")]);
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
fn abbrev_keys_are_printable_ascii_without_number_templates() {
    let dict = mini_dict();
    assert_eq!(dict.abbrev("import"), ["インポート"]);
    assert_eq!(
        dict.abbrev("interface"),
        ["インターフェース", "インタフェース", "界面"]
    );
    assert!(dict.abbrev("#f").is_empty(), "`#` marks a number template");
    assert!(dict.abbrev("あい").is_empty(), "the key is not ASCII");
}

#[test]
fn lisp_candidates_are_dropped_with_keys_they_leave_empty() {
    let dict = mini_dict();
    assert_eq!(dict.abbrev("io"), ["入出力"]);
    assert!(dict.abbrev("lisp").is_empty());
}

#[test]
fn abbrev_lookup_wants_the_whole_key_in_its_case() {
    let dict = mini_dict();
    assert_eq!(dict.abbrev("Windows"), ["ウィンドウズ"]);
    assert!(dict.abbrev("Import").is_empty());
    assert!(dict.abbrev("impor").is_empty());
    assert!(dict.abbrev("imports").is_empty());
}
