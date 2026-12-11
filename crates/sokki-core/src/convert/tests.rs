use super::testing::{TempDir, files, mini_converter, mini_dict, mini_source};
use super::*;
use crate::dict::UserDict;

fn request<'a>(reading: &'a str, left: Left<'a>) -> Request<'a> {
    Request {
        reading,
        from: 0,
        first_end: None,
        okuri: None,
        left,
    }
}

const START: Left<'static> = Left { text: "", rid: 0 };

fn tops(segments: &[Segment]) -> Vec<(usize, usize, &str)> {
    segments
        .iter()
        .map(|s| (s.start, s.end, s.candidates[0].surface.as_str()))
        .collect()
}

fn surfaces(segment: &Segment) -> Vec<&str> {
    segment
        .candidates
        .iter()
        .map(|c| c.surface.as_str())
        .collect()
}

fn find<'a>(segment: &'a Segment, surface: &str) -> &'a Candidate {
    segment
        .candidates
        .iter()
        .chain([&segment.hiragana, &segment.katakana])
        .find(|c| c.surface == surface)
        .unwrap_or_else(|| panic!("{surface} is a candidate in {:?}", surfaces(segment)))
}

fn choose(conv: &Converter, ctx: &mut Context, reading: &str, okuri: Option<usize>, surface: &str) {
    let segments = conv.convert(&Request {
        okuri,
        ..request(reading, ctx.left())
    });
    assert_eq!(segments.len(), 1, "{reading} is one bunsetsu");
    let candidate = find(&segments[0], surface).clone();
    let chosen = Committed {
        reading,
        okuri,
        candidate: &candidate,
    };
    conv.commit(ctx, &[chosen]);
}

fn commit_sentence(conv: &Converter, ctx: &mut Context, bunsetsu: &[(&str, &str)]) {
    let reading: String = bunsetsu.iter().map(|(r, _)| *r).collect();
    let mut chosen: Vec<Candidate> = Vec::new();
    let mut start = 0;
    for (r, surface) in bunsetsu {
        let end = start + r.chars().count();
        let left = chosen.last().map_or(ctx.left(), Candidate::as_left);
        let segments = conv.convert(&Request {
            from: start,
            first_end: Some(end),
            ..request(&reading, left)
        });
        chosen.push(find(&segments[0], surface).clone());
        start = end;
    }
    let committed: Vec<Committed> = bunsetsu
        .iter()
        .zip(&chosen)
        .map(|((reading, _), candidate)| Committed {
            reading,
            okuri: None,
            candidate,
        })
        .collect();
    conv.commit(ctx, &committed);
}

fn after(conv: &Converter, reading: &str, surface: &str, kana: &str) -> Context {
    let mut ctx = Context::default();
    choose(conv, &mut ctx, reading, None, surface);
    conv.commit_direct(&mut ctx, kana);
    ctx
}

fn top(conv: &Converter, left: Left, reading: &str, okuri: Option<usize>) -> String {
    let segments = conv.convert(&Request {
        okuri,
        ..request(reading, left)
    });
    segments
        .iter()
        .map(|s| s.candidates[0].surface.as_str())
        .collect()
}

#[test]
fn one_converter_serves_sessions_on_any_thread() {
    fn shareable<T: Send + Sync>() {}
    shareable::<Converter>();
}

#[test]
fn a_sentence_splits_into_bunsetsu_with_the_best_surface_first() {
    let conv = mini_converter();
    type Bunsetsu = (usize, usize, &'static str);
    let cases: [(&str, &[Bunsetsu]); 4] = [
        (
            "きょうはいいてんきですね",
            &[(0, 4, "今日は"), (4, 12, "いい天気ですね")],
        ),
        ("わたしのなまえ", &[(0, 4, "私の"), (4, 7, "名前")]),
        ("がっこうにいく", &[(0, 5, "学校に"), (5, 7, "行く")]),
        ("にほんごにゅうりょく", &[(0, 4, "日本語"), (4, 10, "入力")]),
    ];
    for (reading, expected) in cases {
        assert_eq!(
            tops(&conv.convert(&request(reading, START))),
            expected,
            "{reading}"
        );
    }
}

#[test]
fn only_the_best_candidate_spells_the_reading_in_kana() {
    let conv = mini_converter();
    for reading in [
        "わたしのなまえ",
        "かんじ",
        "きょうはいいてんきですね",
        "こと",
    ] {
        for segment in conv.convert(&request(reading, START)) {
            let kana: String = reading
                .chars()
                .skip(segment.start)
                .take(segment.end - segment.start)
                .collect();
            let forms = [kana.clone(), crate::kana::chars::hira_to_kata(&kana)];
            let rest = &surfaces(&segment)[1..];
            assert!(
                rest.iter().all(|s| !forms.contains(&s.to_string())),
                "{rest:?}"
            );
        }
    }
}

#[test]
fn the_kana_forms_connect_as_the_dictionary_word_spelled_that_way() {
    let conv = mini_converter();
    let reading = "かく";
    let mut words = Vec::new();
    conv.dict().for_each_prefix(reading, |end, e| {
        if end == reading.len() {
            words.push((e.surface, e.rid));
        }
    });
    let segment = &conv.convert(&request(reading, START))[0];
    for form in [&segment.hiragana, &segment.katakana] {
        let word = (form.surface.as_str(), form.rid);
        assert!(words.contains(&word), "{word:?} is not in {words:?}");
    }
}

#[test]
fn characters_without_entries_still_convert_to_themselves() {
    let conv = mini_converter();
    let segments = conv.convert(&request("ゔ。", START));
    let joined: String = segments
        .iter()
        .map(|s| s.candidates[0].surface.as_str())
        .collect();
    assert_eq!(joined, "ゔ。");
}

#[test]
fn conversion_starts_at_from_and_first_end_fixes_the_first_span() {
    let conv = mini_converter();
    let reading = "きょうはいいてんきですね";
    let shrunk = conv.convert(&Request {
        first_end: Some(3),
        ..request(reading, START)
    });
    assert_eq!(&tops(&shrunk)[..1], &[(0, 3, "今日")]);
    assert_eq!(shrunk.last().unwrap().end, 12);

    let rest = conv.convert(&Request {
        from: 4,
        first_end: Some(6),
        ..request(reading, START)
    });
    assert_eq!((rest[0].start, rest[0].end), (4, 6));
    assert_eq!(rest[1].start, 6);
    assert!(surfaces(&rest[0]).contains(&"良い"));

    let to_the_end = conv.convert(&Request {
        from: 4,
        first_end: Some(12),
        ..request(reading, START)
    });
    assert_eq!(tops(&to_the_end), [(4, 12, "いい天気ですね")]);

    let past_end = conv.convert(&Request {
        from: 12,
        ..request(reading, START)
    });
    assert!(past_end.is_empty());
}

#[test]
fn a_span_the_user_sized_may_hold_several_bunsetsu() {
    let conv = mini_converter();
    let whole = conv.convert(&Request {
        first_end: Some(7),
        ..request("がっこうにいく", START)
    });
    assert_eq!(tops(&whole), [(0, 7, "学校に行く")]);
}

#[test]
fn bunsetsu_the_user_resized_come_back_with_the_same_ends() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    commit_sentence(&conv, &mut ctx, &[("がっこうにいく", "学校に行く")]);
    let next = conv.convert(&request("がっこうにいく", START));
    assert_eq!(tops(&next), [(0, 7, "学校に行く")]);

    commit_sentence(&conv, &mut ctx, &[("きょう", "今日"), ("は", "は")]);
    let next = conv.convert(&request("きょうは", START));
    assert_eq!(tops(&next), [(0, 3, "今日"), (3, 4, "は")]);
}

#[test]
fn a_candidate_never_spans_two_bunsetsu() {
    let conv = mini_converter();
    let segments = conv.convert(&request("きょうはいいてんきですね", START));
    let list = surfaces(&segments[1]);
    assert!(list.contains(&"良い天気ですね"), "{list:?}");
    assert!(!list.contains(&"いい転機ですね"), "{list:?}");
}

#[test]
fn okurigana_stays_kana_at_the_end_of_the_word() {
    let conv = mini_converter();
    let segments = conv.convert(&Request {
        okuri: Some(1),
        ..request("かく", START)
    });
    assert_eq!(segments.len(), 1);
    let list = surfaces(&segments[0]);
    assert_eq!(list[0], "書く");
    assert!(list.contains(&"描く"));
    assert!(!list.contains(&"核"));
    let kana = |c: char| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ');
    for surface in list.iter().filter(|s| !s.chars().all(kana)) {
        assert!(surface.ends_with('く'), "{surface} in {list:?}");
    }
}

#[test]
fn a_word_cut_at_the_reading_end_is_a_candidate_only_with_okurigana() {
    let conv = mini_converter();
    assert_eq!(top(&conv, START, "おもか", Some(2)), "重か");
    for segment in conv.convert(&request("おもか", START)) {
        let list = surfaces(&segment);
        assert!(!list.contains(&"重か"), "{list:?}");
    }
}

#[test]
fn okurigana_drops_the_reading_in_kana_when_a_word_keeps_the_okurigana() {
    let conv = mini_converter();
    let segments = conv.convert(&Request {
        okuri: Some(1),
        ..request("いい", START)
    });
    let list = surfaces(&segments[0]);
    assert_eq!(list[0], "良い");
    assert!(
        !list.contains(&"いい") && !list.contains(&"イイ"),
        "{list:?}"
    );
}

#[test]
fn a_reading_marked_off_whole_drops_its_kana_for_a_word() {
    let conv = mini_converter();
    for (reading, word) in [("こと", "事"), ("いい", "良い")] {
        let list = listed(&conv, START, reading, None);
        let katakana = crate::kana::chars::hira_to_kata(reading);
        assert_eq!(list[0], word, "{list:?}");
        assert!(
            !list.contains(&reading.to_string()) && !list.contains(&katakana),
            "{list:?}"
        );
    }
}

#[test]
fn okurigana_resized_into_its_own_bunsetsu_stays_kana() {
    let conv = mini_converter();
    let segments = conv.convert(&Request {
        first_end: Some(2),
        okuri: Some(2),
        ..request("おもか", START)
    });
    assert_eq!(
        segments
            .iter()
            .map(|s| (s.start, s.end))
            .collect::<Vec<_>>(),
        [(0, 2), (2, 3)]
    );
    assert_eq!(segments[1].candidates[0].surface, "か");
}

#[test]
fn choosing_a_lower_candidate_puts_it_first_next_time() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    assert_eq!(top(&conv, START, "かんじ", None), "感じ");
    choose(&conv, &mut ctx, "かんじ", None, "漢字");
    ctx.reset();
    assert_eq!(top(&conv, START, "かんじ", None), "漢字");
    choose(&conv, &mut ctx, "かんじ", None, "幹事");
    assert_eq!(
        &listed(&conv, START, "かんじ", None)[..2],
        ["幹事", "漢字"],
        "most recent first"
    );
}

#[test]
fn learning_never_lifts_a_word_out_of_its_tier() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    choose(&conv, &mut ctx, "ます", None, "増す");
    let list = listed(&conv, START, "ます", None);
    assert_eq!(list[0], "鱒");
    let words = conv.dict().skk_words("ます");
    let first_fallback = list.iter().find(|s| !words.contains(&s.as_str()));
    assert_eq!(first_fallback.map(String::as_str), Some("増す"), "{list:?}");

    choose(&conv, &mut ctx, "きょうは", None, "今日は");
    choose(&conv, &mut ctx, "きょうは", None, "今日は");
    assert_eq!(
        &listed(&conv, START, "きょうは", None)[..2],
        ["教派", "今日は"]
    );
}

#[test]
fn a_word_learned_alone_does_not_split_a_longer_word() {
    let conv = mini_converter();
    choose(&conv, &mut Context::default(), "ほう", None, "方");
    assert_eq!(top(&conv, START, "ほうほう", None), "方法");
}

#[test]
fn a_reading_marked_off_puts_its_learned_word_first_after_any_bunsetsu() {
    let conv = mini_converter();
    let mut today = after(&conv, "きょう", "今日", "の");
    choose(&conv, &mut today, "かんじ", None, "幹事");
    let tomorrow = after(&conv, "あした", "明日", "の");
    assert_eq!(top(&conv, tomorrow.left(), "かんじ", None), "幹事");

    let conv = mini_converter();
    choose(&conv, &mut Context::default(), "かく", Some(1), "書く");
    assert_eq!(top(&conv, START, "かけ", Some(1)), "書け");
    let phone = after(&conv, "でんわ", "電話", "を");
    assert_eq!(top(&conv, phone.left(), "かけ", Some(1)), "書け");
}

#[test]
fn the_same_headword_learns_a_different_choice_after_each_left_bunsetsu() {
    let conv = mini_converter();
    let mut letter = after(&conv, "てがみ", "手紙", "を");
    let mut phone = after(&conv, "でんわ", "電話", "を");
    choose(&conv, &mut letter.clone(), "かく", Some(1), "書く");
    choose(&conv, &mut phone.clone(), "かける", Some(1), "掛ける");
    assert_eq!(top(&conv, letter.left(), "かけ", Some(1)), "書け");
    assert_eq!(top(&conv, phone.left(), "かけ", Some(1)), "掛け");

    let conv = mini_converter();
    let picture = after(&conv, "え", "絵", "を");
    letter = after(&conv, "てがみ", "手紙", "を");
    choose(&conv, &mut picture.clone(), "かく", Some(1), "描く");
    choose(&conv, &mut letter.clone(), "かく", Some(1), "書く");
    assert_eq!(top(&conv, picture.left(), "かく", Some(1)), "描く");
    assert_eq!(top(&conv, letter.left(), "かく", Some(1)), "書く");
    assert_eq!(top(&conv, START, "えをかく", None), "絵を描く");
    assert_eq!(top(&conv, START, "てがみをかく", None), "手紙を書く");
    phone = after(&conv, "でんわ", "電話", "を");
    assert_eq!(
        top(&conv, phone.left(), "かく", Some(1)),
        "書く",
        "the newest"
    );
}

#[test]
fn okurigana_learns_apart_from_the_reading_alone() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    choose(&conv, &mut ctx, "き", None, "木");
    choose(&conv, &mut ctx, "きが", Some(1), "気が");
    assert_eq!(top(&conv, START, "き", None), "木");
    assert_eq!(top(&conv, START, "きが", Some(1)), "気が");
}

#[test]
fn a_sentence_teaches_every_form_of_its_verb_after_the_same_bunsetsu() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    assert_eq!(top(&conv, START, "かけ", Some(1)), "掛け");
    commit_sentence(
        &conv,
        &mut ctx,
        &[("てがみを", "手紙を"), ("かいた", "書いた")],
    );
    let letter = after(&conv, "てがみ", "手紙", "を");
    assert_eq!(top(&conv, letter.left(), "かけ", Some(1)), "書け");
    assert_eq!(
        &listed(&conv, START, "かけ", Some(1))[..2],
        ["掛け", "書け"]
    );
}

#[test]
fn each_committed_bunsetsu_is_the_left_bunsetsu_of_the_next() {
    let conv = mini_converter();
    commit_sentence(
        &conv,
        &mut Context::default(),
        &[("えを", "絵を"), ("かく", "描く")],
    );
    choose(&conv, &mut Context::default(), "かく", Some(1), "書く");
    let picture = after(&conv, "え", "絵", "を");
    assert_eq!(top(&conv, picture.left(), "かく", Some(1)), "描く");
}

#[test]
fn an_abbrev_learns_its_word_after_each_left_bunsetsu() {
    let conv = mini_converter();
    let windows = |ctx: &Context| conv.convert_abbrev("windows", ctx.left());
    let mut ctx = Context::default();
    let first = windows(&ctx).candidates[0].clone();
    assert_eq!(first.surface, "ウインドウズ");
    let second = windows(&ctx).candidates[1].clone();
    conv.commit_abbrev(&mut ctx, "windows", &second);
    assert_eq!(ctx.left(), second.as_left());
    let mut picture = after(&conv, "え", "絵", "を");
    conv.commit_abbrev(&mut picture.clone(), "windows", &first);
    assert_eq!(windows(&picture).candidates[0], first);
    assert_eq!(
        windows(&Context::default()).candidates[0],
        first,
        "the newest"
    );
    picture = after(&conv, "かく", "核", "の");
    assert_eq!(windows(&picture).candidates[0], first);
}

#[test]
fn learning_survives_a_save_and_load() {
    let dir = TempDir::new();
    let path = dir.path().join("sub").join("history.tsv");
    let conv = Converter::new(
        mini_dict(),
        History::default(),
        UserDict::default(),
        Some(files(&path)),
    );
    let left = "tab\tand\nline";
    let mut ctx = Context::default();
    conv.commit_direct(&mut ctx, left);
    choose(&conv, &mut ctx, "かく", Some(1), "描く");
    choose(&conv, &mut Context::default(), "かく", Some(1), "欠く");
    choose(&conv, &mut Context::default(), "かんじ", None, "幹事");
    commit_sentence(
        &conv,
        &mut Context::default(),
        &[("きょう", "今日"), ("は", "は")],
    );
    conv.commit_abbrev(
        &mut Context::default(),
        "windows",
        &Candidate {
            surface: "windows".into(),
            rid: 0,
        },
    );
    conv.save().unwrap();

    let loaded = Converter::new(
        mini_dict(),
        History::load(&path).unwrap(),
        UserDict::default(),
        None,
    );
    assert_eq!(top(&loaded, START, "かく", Some(1)), "欠く");
    let mut after_left = Context::default();
    loaded.commit_direct(&mut after_left, left);
    assert_eq!(top(&loaded, after_left.left(), "かく", Some(1)), "描く");
    assert_eq!(top(&loaded, START, "かんじ", None), "幹事");
    assert_eq!(
        tops(&loaded.convert(&request("きょうは", START))),
        [(0, 3, "今日"), (3, 4, "は")]
    );
    let abbrev = loaded.convert_abbrev("windows", START);
    assert_eq!(abbrev.candidates[0].surface, "windows");
}

const FORMAT_1: &str = "# sokki history 1
u\tかく\t書く\t1\t1\t5000\t3\t100
b\t絵を\tかく\t書く\t2\t100
u\tかく\t描く\t1\t1\t5000\t1\t200
u\tかんじ\t幹事\t1\t1\t5000\t1\t300
u\twindows\twindows\t1\t1\t5000\t1\t400
";

#[test]
fn a_format_1_history_is_learned_again_with_the_bunsetsu_before_each_choice() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    std::fs::write(&path, FORMAT_1).unwrap();
    let conv = Converter::new(
        mini_dict(),
        History::load(&path).unwrap(),
        UserDict::default(),
        None,
    );
    let picture = after(&conv, "え", "絵", "を");
    assert_eq!(top(&conv, picture.left(), "かく", Some(1)), "書く");
    assert_eq!(top(&conv, START, "かく", Some(1)), "描く", "the newest");
    assert_eq!(top(&conv, START, "かんじ", None), "幹事");
    let abbrev = conv.convert_abbrev("windows", START);
    assert_eq!(abbrev.candidates[0].surface, "windows");
}

#[test]
fn the_first_save_after_a_migration_keeps_the_format_1_file() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    let backup = dir.path().join("history.tsv.v1.bak");
    std::fs::write(&path, FORMAT_1).unwrap();
    let conv = Converter::new(
        mini_dict(),
        History::load(&path).unwrap(),
        UserDict::default(),
        Some(files(&path)),
    );
    conv.save().unwrap();
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), FORMAT_1);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.starts_with("# sokki history 2\n"), "{saved}");

    choose(&conv, &mut Context::default(), "かんじ", None, "漢字");
    conv.save().unwrap();
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), FORMAT_1);
    let loaded = Converter::new(
        mini_dict(),
        History::load(&path).unwrap(),
        UserDict::default(),
        None,
    );
    assert_eq!(top(&loaded, START, "かんじ", None), "漢字");
    let picture = after(&loaded, "え", "絵", "を");
    assert_eq!(top(&loaded, picture.left(), "かく", Some(1)), "書く");
}

#[test]
fn a_migration_never_overwrites_a_backup() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    let backup = dir.path().join("history.tsv.v1.bak");
    std::fs::write(&path, FORMAT_1).unwrap();
    std::fs::write(&backup, "an older backup\n").unwrap();
    let conv = Converter::new(
        mini_dict(),
        History::load(&path).unwrap(),
        UserDict::default(),
        Some(files(&path)),
    );
    conv.save().unwrap();
    assert_eq!(
        std::fs::read_to_string(&backup).unwrap(),
        "an older backup\n"
    );
}

#[test]
fn a_format_2_history_saves_without_a_backup() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    let conv = Converter::new(
        mini_dict(),
        History::default(),
        UserDict::default(),
        Some(files(&path)),
    );
    choose(&conv, &mut Context::default(), "かんじ", None, "幹事");
    conv.save().unwrap();
    let conv = Converter::new(
        mini_dict(),
        History::load(&path).unwrap(),
        UserDict::default(),
        Some(files(&path)),
    );
    conv.save().unwrap();
    assert!(!dir.path().join("history.tsv.v1.bak").exists());
}

#[test]
fn a_missing_history_file_is_an_empty_history() {
    let dir = TempDir::new();
    let history = History::load(&dir.path().join("none.tsv")).unwrap();
    let conv = Converter::new(mini_dict(), history, UserDict::default(), None);
    assert_eq!(top(&conv, START, "かんじ", None), "感じ");
}

#[test]
fn save_writes_the_user_dictionary_after_a_registration() {
    let dir = TempDir::new();
    let history = dir.path().join("history.tsv");
    let user_dict = dir.path().join("user-dict");
    let conv = Converter::new(
        mini_dict(),
        History::default(),
        UserDict::default(),
        Some(files(&history)),
    );
    conv.save().unwrap();
    assert!(history.exists());
    assert!(!user_dict.exists());
    conv.register("てがみ", "letter");
    conv.register("gh", "GitHub");
    conv.save().unwrap();
    let saved = UserDict::load(&user_dict).unwrap();
    assert_eq!(saved.words("てがみ"), ["letter"]);
    assert_eq!(saved.words("gh"), ["GitHub"]);
}

#[test]
fn a_dictionary_row_with_a_control_character_is_not_offered() {
    let mut src = mini_source();
    src.dictionaries
        .push("かんじ\t213\t213\t0\t漢\u{1b}[2J字\n".into());
    let mut bytes = Vec::new();
    crate::dict::build(&src, &mut bytes).unwrap();
    let dict = SystemDict::from_bytes(bytes).unwrap();
    let conv = Converter::new(dict, History::default(), UserDict::default(), None);
    let segments = conv.convert(&request("かんじ", START));
    let offered = surfaces(&segments[0]);
    assert!(
        !offered.iter().any(|s| s.contains(char::is_control)),
        "{offered:?}"
    );
    assert!(offered.contains(&"漢字"), "{offered:?}");
}

#[test]
fn saved_files_are_readable_by_the_user_alone() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    let history = dir.path().join("history.tsv");
    let user_dict = dir.path().join("user-dict");
    let conv = Converter::new(
        mini_dict(),
        History::default(),
        UserDict::default(),
        Some(files(&history)),
    );
    let modes = || {
        [&history, &user_dict].map(|path| {
            format!(
                "{:o}",
                std::fs::metadata(path).unwrap().permissions().mode() & 0o777
            )
        })
    };
    conv.register("てがみ", "letter");
    conv.save().unwrap();
    assert_eq!(modes(), ["600", "600"]);
    for path in [&history, &user_dict] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    conv.register("gh", "GitHub");
    conv.save().unwrap();
    assert_eq!(modes(), ["600", "600"]);
}

#[test]
fn a_word_registered_with_okurigana_saves_under_the_stem_and_its_consonant() {
    let dir = TempDir::new();
    let history = dir.path().join("history.tsv");
    let conv = Converter::new(
        mini_dict(),
        History::default(),
        UserDict::default(),
        Some(files(&history)),
    );
    conv.register_okuri("ほげる", 2, "歩解");
    conv.register_okuri("ほげった", 2, "歩解");
    conv.save().unwrap();
    let saved = UserDict::load(&dir.path().join("user-dict")).unwrap();
    assert_eq!(saved.okuri_words("ほげr"), ["歩解"]);
    assert_eq!(saved.okuri_words("ほげt"), ["歩解"]);
    assert!(saved.words("ほげ").is_empty());
}

fn open(history: &Path) -> Converter {
    let files = files(history);
    Converter::new(
        mini_dict(),
        History::load(&files.history).unwrap(),
        UserDict::load(&files.user_dict).unwrap(),
        Some(files),
    )
}

#[test]
fn a_save_keeps_what_another_converter_on_the_same_files_learned() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    let learner = open(&path);
    let idle = open(&path);
    choose(&learner, &mut Context::default(), "かんじ", None, "幹事");
    learner.save().unwrap();
    idle.save().unwrap();
    assert_eq!(top(&open(&path), START, "かんじ", None), "幹事");
}

#[test]
fn two_converters_on_the_same_files_keep_each_others_learning() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    let first = open(&path);
    let second = open(&path);
    choose(&first, &mut Context::default(), "かんじ", None, "幹事");
    choose(&second, &mut Context::default(), "かく", Some(1), "欠く");
    first.save().unwrap();
    second.save().unwrap();
    let loaded = open(&path);
    assert_eq!(top(&loaded, START, "かんじ", None), "幹事");
    assert_eq!(top(&loaded, START, "かく", Some(1)), "欠く");
}

#[test]
fn a_save_never_brings_back_what_another_converter_forgot() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    let learner = open(&path);
    choose(&learner, &mut Context::default(), "かんじ", None, "幹事");
    learner.save().unwrap();
    let forgetter = open(&path);
    let idle = open(&path);
    forgetter.forget(&Taught::Kana {
        reading: "かんじ",
        okuri: None,
        surface: "幹事",
    });
    forgetter.save().unwrap();
    idle.save().unwrap();
    assert_eq!(top(&open(&path), START, "かんじ", None), "感じ");
}

#[test]
fn words_two_converters_on_the_same_files_registered_both_load() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    let first = open(&path);
    let second = open(&path);
    first.register("gh", "GitHub");
    second.register("ime", "sokki");
    first.save().unwrap();
    second.save().unwrap();
    let loaded = open(&path);
    let abbrev = |text: &str| loaded.convert_abbrev(text, START).candidates[0].clone();
    assert_eq!(abbrev("gh").surface, "GitHub");
    assert_eq!(abbrev("ime").surface, "sokki");
}

#[test]
fn the_oldest_learning_goes_first_past_the_cap() {
    let conv = Converter::new(
        mini_dict(),
        History::with_cap(10),
        UserDict::default(),
        None,
    );
    let full_width = |text: &str| conv.convert_abbrev(text, START).candidates[1].clone();
    for i in 0..11 {
        let text = format!("a{i}");
        conv.commit_abbrev(&mut Context::default(), &text, &full_width(&text));
    }
    let first = |text: &str| {
        conv.convert_abbrev(text, START).candidates[0]
            .surface
            .clone()
    };
    assert_eq!(first("a0"), "a0");
    assert_eq!(first("a1"), "a1");
    assert_eq!(first("a10"), "ａ１０");
}

#[test]
fn a_forgotten_entry_leaves_room_under_the_cap() {
    let conv = Converter::new(
        mini_dict(),
        History::with_cap(10),
        UserDict::default(),
        None,
    );
    let learn = |text: &str| {
        let full_width = conv.convert_abbrev(text, START).candidates[1].clone();
        conv.commit_abbrev(&mut Context::default(), text, &full_width);
    };
    for i in 0..10 {
        learn(&format!("a{i}"));
    }
    conv.forget(&Taught::Abbrev {
        text: "a0",
        surface: "ａ０",
    });
    learn("a10");
    let first = |text: &str| {
        conv.convert_abbrev(text, START).candidates[0]
            .surface
            .clone()
    };
    assert_eq!(first("a0"), "a0");
    assert_eq!(first("a1"), "ａ１");
    assert_eq!(first("a10"), "ａ１０");
}

#[test]
fn forgetting_drops_what_a_bunsetsu_taught_after_every_bunsetsu() {
    let conv = mini_converter();
    let kanji = Taught::Kana {
        reading: "かんじ",
        okuri: None,
        surface: "幹事",
    };
    assert!(!conv.remembers(&kanji));
    let mut today = after(&conv, "きょう", "今日", "の");
    choose(&conv, &mut today, "かんじ", None, "幹事");
    choose(&conv, &mut Context::default(), "かんじ", None, "幹事");
    commit_sentence(
        &conv,
        &mut Context::default(),
        &[("かんじ", "幹事"), ("を", "を")],
    );
    choose(&conv, &mut Context::default(), "かんじ", None, "漢字");
    assert!(conv.remembers(&kanji));
    conv.forget(&kanji);
    assert!(!conv.remembers(&kanji));
    today = after(&conv, "きょう", "今日", "の");
    assert_eq!(top(&conv, today.left(), "かんじ", None), "漢字");
    let list = listed(&conv, START, "かんじ", None);
    let unlearned = listed(&mini_converter(), START, "かんじ", None);
    assert_eq!(position(&list, "幹事"), position(&unlearned, "幹事"));
}

#[test]
fn committing_moves_the_context_to_the_last_bunsetsu() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    let segments = conv.convert(&request("わたしのなまえ", START));
    let chosen = [
        Committed {
            reading: "わたしの",
            okuri: None,
            candidate: &segments[0].candidates[0],
        },
        Committed {
            reading: "なまえ",
            okuri: None,
            candidate: &segments[1].candidates[0],
        },
    ];
    conv.commit(&mut ctx, &chosen);
    assert_eq!(ctx.left(), segments[1].candidates[0].as_left());
}

#[test]
fn kana_typed_directly_joins_the_bunsetsu_it_attaches_to() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    choose(&conv, &mut ctx, "え", None, "絵");
    conv.commit_direct(&mut ctx, "を");
    assert_eq!(ctx.left().text, "絵を");

    choose(&conv, &mut ctx, "え", None, "絵");
    conv.commit_direct(&mut ctx, "いく");
    assert_eq!(ctx.left().text, "いく", "a verb starts a new bunsetsu");

    conv.commit_direct(&mut ctx, "abc");
    assert_eq!(
        ctx.left(),
        Left {
            text: "abc",
            rid: 0
        }
    );

    conv.commit_direct(&mut ctx, "");
    assert_eq!(ctx.left().text, "abc");
}

#[test]
fn katakana_typed_directly_keeps_its_own_surface() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    conv.commit_direct(&mut ctx, "テ");
    assert_eq!(ctx.left().text, "テ");
}

#[test]
fn a_word_over_the_whole_bunsetsu_comes_before_a_shorter_word_and_a_particle() {
    let conv = mini_converter();
    let kono = &conv.convert(&request("この", START))[0].hiragana;
    assert_eq!(top(&conv, START, "なに", None), "何");
    assert_eq!(
        top(&conv, kono.as_left(), "なに", None),
        "何",
        "名に is a cheaper path after この"
    );
    assert_eq!(top(&conv, START, "この", None), "此の");
}

fn listed(conv: &Converter, left: Left, reading: &str, okuri: Option<usize>) -> Vec<String> {
    let segments = conv.convert(&Request {
        okuri,
        ..request(reading, left)
    });
    assert_eq!(segments.len(), 1, "{reading} is one bunsetsu");
    surfaces(&segments[0])
        .into_iter()
        .map(String::from)
        .collect()
}

fn position(list: &[String], surface: &str) -> usize {
    list.iter()
        .position(|s| s == surface)
        .unwrap_or_else(|| panic!("{surface} is a candidate in {list:?}"))
}

#[test]
fn a_reading_marked_off_whole_puts_the_words_skk_jisyo_lists_first() {
    let conv = mini_converter();
    let cases: [(&str, &[&str]); 6] = [
        ("ます", &["鱒"]),
        ("きょうは", &["教派"]),
        ("うすい", &["雨水", "臼井", "碓氷"]),
        ("なに", &["何"]),
        ("こと", &["事"]),
        ("この", &["此の"]),
    ];
    for (reading, head) in cases {
        let list = listed(&conv, START, reading, None);
        assert_eq!(&list[..head.len()], head, "{reading}");
    }
}

#[test]
fn what_skk_jisyo_does_not_list_comes_after_every_word_it_lists() {
    let conv = mini_converter();
    let list = listed(&conv, START, "ます", None);
    let words = conv.dict().skk_words("ます");
    let fallback = position(&list, "増す");
    for word in list.iter().filter(|s| words.contains(&s.as_str())) {
        assert!(
            position(&list, word) < fallback,
            "{word} before 増す in {list:?}"
        );
    }
    assert_eq!(
        listed(&conv, START, "きょうは", None)[1],
        "今日は",
        "a word and a particle are a fallback too"
    );
}

#[test]
fn a_reading_skk_jisyo_does_not_list_goes_by_cost() {
    let conv = mini_converter();
    assert_eq!(top(&conv, START, "あつい", None), "暑い");
    assert_eq!(top(&conv, START, "かめら", None), "カメラ");
}

#[test]
fn okurigana_converts_the_inflecting_word() {
    let conv = mini_converter();
    let cases = [
        ("ます", 1, "増す"),
        ("できる", 2, "出来る"),
        ("おもか", 2, "重か"),
        ("おもっ", 2, "思っ"),
    ];
    for (reading, okuri, word) in cases {
        assert_eq!(top(&conv, START, reading, Some(okuri)), word, "{reading}");
    }
}

#[test]
fn the_left_bunsetsu_reorders_a_tier_but_never_crosses_one() {
    let conv = mini_converter();
    let picture = conv.convert(&request("えを", START));
    let after_picture = find(&picture[0], "絵を").as_left();
    assert_eq!(top(&conv, after_picture, "うり", None), "瓜");
    assert_eq!(top(&conv, after_picture, "うり", Some(1)), "売り");
}

#[test]
fn a_registered_word_comes_before_every_word_skk_jisyo_lists() {
    let conv = mini_converter();
    conv.register("てがみ", "letter");
    assert_eq!(
        &listed(&conv, START, "てがみ", None)[..2],
        ["letter", "手紙"]
    );
    let picture = conv.convert(&request("えを", START));
    let after_picture = find(&picture[0], "絵を").as_left();
    assert_eq!(top(&conv, after_picture, "てがみ", None), "letter");
}

#[test]
fn registered_kana_is_a_word_too() {
    let conv = mini_converter();
    conv.register("かんじ", "カンジ");
    assert_eq!(top(&conv, START, "かんじ", None), "カンジ");
    conv.register("ぐぐ", "ググ");
    assert_eq!(listed(&conv, START, "ぐぐ", None)[0], "ググ");
}

#[test]
fn the_newest_registered_word_comes_first() {
    let conv = mini_converter();
    conv.register("かんじ", "寛治");
    conv.register("かんじ", "カンジ");
    assert_eq!(
        &listed(&conv, START, "かんじ", None)[..2],
        ["カンジ", "寛治"]
    );
    conv.register("かんじ", "寛治");
    assert_eq!(
        &listed(&conv, START, "かんじ", None)[..2],
        ["寛治", "カンジ"]
    );
}

#[test]
fn a_word_learned_for_the_reading_comes_before_a_registered_one() {
    let conv = mini_converter();
    conv.register("かんじ", "カンジ");
    choose(&conv, &mut Context::default(), "かんじ", None, "漢字");
    assert_eq!(
        &listed(&conv, START, "かんじ", None)[..2],
        ["漢字", "カンジ"]
    );
    choose(&conv, &mut Context::default(), "かんじ", None, "カンジ");
    assert_eq!(
        &listed(&conv, START, "かんじ", None)[..2],
        ["カンジ", "漢字"]
    );
}

#[test]
fn a_registered_word_is_not_a_word_with_okurigana() {
    let conv = mini_converter();
    conv.register("かく", "KAKU");
    assert_eq!(top(&conv, START, "かく", None), "KAKU");
    let with_okurigana = listed(&conv, START, "かく", Some(1));
    assert_eq!(with_okurigana[0], "書く");
    assert!(!with_okurigana.contains(&"KAKU".to_string()));
}

#[test]
fn a_registered_abbrev_word_comes_first_until_another_is_learned() {
    let conv = mini_converter();
    conv.register("interface", "IF");
    let abbrev = conv.convert_abbrev("interface", START);
    assert_eq!(
        surfaces(&abbrev),
        [
            "IF",
            "インターフェース",
            "インタフェース",
            "界面",
            "interface",
            "ｉｎｔｅｒｆａｃｅ"
        ]
    );
    conv.commit_abbrev(&mut Context::default(), "interface", &abbrev.candidates[3]);
    let abbrev = conv.convert_abbrev("interface", START);
    assert_eq!(&surfaces(&abbrev)[..2], ["界面", "IF"]);
    conv.register("rust", "Rust");
    assert_eq!(
        surfaces(&conv.convert_abbrev("rust", START)),
        ["Rust", "rust", "ｒｕｓｔ"]
    );
}

#[test]
fn a_word_registered_for_a_reading_no_entry_has_converts_in_a_sentence() {
    let conv = mini_converter();
    conv.register("そっき", "sokki");
    let segments = conv.convert(&request("そっきをつかう", START));
    assert_eq!(tops(&segments)[0], (0, 4, "sokkiを"));
    let segments = conv.convert(&request("えをそっきでかく", START));
    assert_eq!(tops(&segments)[1], (2, 6, "sokkiで"));
}

#[test]
fn a_registered_word_takes_the_place_of_a_noun_read_the_same() {
    let conv = mini_converter();
    conv.register("かく", "KAKU");
    let segments = conv.convert(&request("かくのぶんれつ", START));
    assert_eq!(segments[0].candidates[0].surface, "KAKUの");
}

#[test]
fn a_registered_word_gives_way_in_a_sentence_to_a_word_of_another_kind() {
    let conv = mini_converter();
    let sentence = "きょうはいいてんきですね";
    let before = top(&conv, START, sentence, None);
    conv.register("きょう", "KYOU");
    assert_eq!(top(&conv, START, sentence, None), before);
    assert_eq!(listed(&conv, START, "きょう", None)[0], "KYOU");
}

#[test]
fn a_registered_word_never_crosses_the_bunsetsu_the_user_sized() {
    let conv = mini_converter();
    conv.register("そっき", "sokki");
    assert!(top(&conv, START, "そっきをつかう", None).starts_with("sokki"));
    let sized = conv.convert(&Request {
        first_end: Some(2),
        ..request("そっきをつかう", START)
    });
    assert_eq!(sized[0].end, 2);
    assert!(sized.iter().all(|s| !surfaces(s).contains(&"sokki")));
}

#[test]
fn a_word_registered_with_okurigana_comes_first_with_any_kana_of_its_consonant() {
    let conv = mini_converter();
    conv.register_okuri("ほげる", 2, "歩解");
    assert_eq!(listed(&conv, START, "ほげる", Some(2))[0], "歩解る");
    assert_eq!(listed(&conv, START, "ほげれ", Some(2))[0], "歩解れ");
    let other_consonant = listed(&conv, START, "ほげった", Some(2));
    assert!(!other_consonant.iter().any(|s| s.starts_with("歩解")));
    let without_okurigana = conv.convert(&request("ほげる", START));
    assert!(
        without_okurigana
            .iter()
            .all(|s| !surfaces(s).contains(&"歩解る"))
    );
}

#[test]
fn a_word_registered_with_okurigana_comes_first_until_another_is_learned() {
    let conv = mini_converter();
    assert_eq!(listed(&conv, START, "かく", Some(1))[0], "書く");
    conv.register_okuri("かく", 1, "画");
    assert_eq!(
        &listed(&conv, START, "かく", Some(1))[..2],
        ["画く", "書く"]
    );
    choose(&conv, &mut Context::default(), "かく", Some(1), "書く");
    assert_eq!(
        &listed(&conv, START, "かく", Some(1))[..2],
        ["書く", "画く"]
    );
}

#[test]
fn a_word_registered_with_okurigana_ends_a_sentence_typed_with_okurigana() {
    let conv = mini_converter();
    conv.register_okuri("ほげる", 2, "歩解");
    assert_eq!(top(&conv, START, "きょうはほげる", Some(6)), "今日は歩解る");
}
