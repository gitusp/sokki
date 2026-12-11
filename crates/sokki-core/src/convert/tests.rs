use super::testing::{TempDir, mini_converter, mini_dict};
use super::*;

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
        .find(|c| c.surface == surface)
        .unwrap_or_else(|| panic!("{surface} is a candidate in {:?}", surfaces(segment)))
}

fn choose(conv: &Converter, ctx: &mut Context, reading: &str, okuri: Option<usize>, surface: &str) {
    let segments = conv.convert(&Request {
        okuri,
        ..request(reading, ctx.left())
    });
    assert_eq!(segments.len(), 1, "{reading} is one bunsetsu");
    let chosen = find(&segments[0], surface).clone();
    conv.commit(ctx, &[(reading, &chosen)]);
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
    for reading in ["わたしのなまえ", "かんじ", "きょうはいいてんきですね"] {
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
fn the_kana_forms_are_dictionary_words_when_the_dictionary_has_them() {
    let conv = mini_converter();
    let reading = "かく";
    let mut words = Vec::new();
    conv.dict().for_each_prefix(reading, |end, e| {
        if end == reading.len() {
            words.push((e.surface, e.lid, e.rid));
        }
    });
    let segment = &conv.convert(&request(reading, START))[0];
    assert_eq!(segment.candidates[0].surface, "書く");
    for form in [&segment.hiragana, &segment.katakana] {
        let word = (form.surface.as_str(), form.lid, form.rid);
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
fn a_span_the_user_sized_comes_back_whole_next_time() {
    let conv = mini_converter();
    let sized = conv.convert(&Request {
        first_end: Some(7),
        ..request("がっこうにいく", START)
    });
    let chosen = [("がっこうにいく", &sized[0].candidates[0])];
    conv.commit(&mut Context::default(), &chosen);
    let next = conv.convert(&request("がっこうにいく", START));
    assert_eq!(tops(&next), [(0, 7, "学校に行く")]);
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
fn okurigana_no_word_can_keep_is_dropped() {
    let conv = mini_converter();
    let segments = conv.convert(&Request {
        okuri: Some(2),
        ..request("がっこう", START)
    });
    assert_eq!(tops(&segments), [(0, 4, "学校")]);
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
    let sized = conv.convert(&Request {
        first_end: Some(2),
        ..request("いいてんき", START)
    });
    assert_eq!(tops(&sized), [(0, 2, "いい"), (2, 5, "天気")]);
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

    let segments = conv.convert(&Request {
        okuri: Some(2),
        ..request("がっこ", START)
    });
    assert_eq!(
        segments.iter().map(surfaces).collect::<Vec<_>>(),
        [["ガッコ"]]
    );
}

#[test]
fn a_bunsetsu_over_the_whole_reading_drops_the_reading_in_kana_for_a_word() {
    let conv = mini_converter();
    for (reading, word) in [("いい", "良い"), ("わた", "綿")] {
        let segments = conv.convert(&request(reading, START));
        assert_eq!(segments.len(), 1, "{reading} is one bunsetsu");
        let list = surfaces(&segments[0]);
        let katakana = crate::kana::chars::hira_to_kata(reading);
        assert_eq!(list[0], word, "{list:?}");
        assert!(
            !list.contains(&reading) && !list.contains(&katakana.as_str()),
            "{list:?}"
        );
    }

    let segments = conv.convert(&request("がっこ", START));
    assert_eq!(
        segments.iter().map(surfaces).collect::<Vec<_>>(),
        [["ガッコ"]]
    );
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
    let list = conv.convert(&request("かんじ", START));
    assert_eq!(
        &surfaces(&list[0])[..2],
        ["幹事", "漢字"],
        "most recent first"
    );
}

#[test]
fn the_same_reading_learns_a_different_choice_after_each_left_bunsetsu() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    choose(&conv, &mut ctx, "え", None, "絵");
    conv.commit_direct(&mut ctx, "を");
    choose(&conv, &mut ctx, "かく", Some(1), "描く");
    ctx.reset();
    choose(&conv, &mut ctx, "てがみ", None, "手紙");
    conv.commit_direct(&mut ctx, "を");
    choose(&conv, &mut ctx, "かく", Some(1), "書く");

    let mut after_picture = Context::default();
    choose(&conv, &mut after_picture, "え", None, "絵");
    conv.commit_direct(&mut after_picture, "を");
    assert_eq!(top(&conv, after_picture.left(), "かく", Some(1)), "描く");
    let mut after_letter = Context::default();
    choose(&conv, &mut after_letter, "てがみ", None, "手紙");
    conv.commit_direct(&mut after_letter, "を");
    assert_eq!(top(&conv, after_letter.left(), "かく", Some(1)), "書く");

    assert_eq!(top(&conv, START, "えをかく", None), "絵を描く");
    assert_eq!(top(&conv, START, "てがみをかく", None), "手紙を書く");
}

#[test]
fn each_committed_bunsetsu_is_the_left_bunsetsu_of_the_next() {
    let conv = mini_converter();
    let segments = conv.convert(&request("えをかく", START));
    let [picture, verb] = &segments[..] else {
        panic!("えをかく is two bunsetsu: {:?}", tops(&segments));
    };
    let picture = &picture.candidates[0];
    let chosen = [("えを", picture), ("かく", find(verb, "描く"))];
    conv.commit(&mut Context::default(), &chosen);
    choose(&conv, &mut Context::default(), "かく", Some(1), "書く");
    assert_eq!(top(&conv, picture.as_left(), "かく", Some(1)), "描く");
}

#[test]
fn learning_survives_a_save_and_load() {
    let dir = TempDir::new();
    let path = dir.path().join("sub").join("history.tsv");
    let conv = Converter::new(mini_dict(), History::default(), Some(path.clone()));
    let left = "tab\tand\nline";
    let mut ctx = Context::default();
    conv.commit_direct(&mut ctx, left);
    choose(&conv, &mut ctx, "かく", Some(1), "描く");
    choose(&conv, &mut Context::default(), "かく", Some(1), "欠く");
    conv.save_history().unwrap();

    let loaded = Converter::new(mini_dict(), History::load(&path).unwrap(), None);
    assert_eq!(top(&loaded, START, "かく", Some(1)), "欠く");
    let mut after = Context::default();
    loaded.commit_direct(&mut after, left);
    assert_eq!(top(&loaded, after.left(), "かく", Some(1)), "描く");
}

#[test]
fn a_missing_history_file_is_an_empty_history() {
    let dir = TempDir::new();
    let history = History::load(&dir.path().join("none.tsv")).unwrap();
    let conv = Converter::new(mini_dict(), history, None);
    assert_eq!(top(&conv, START, "かんじ", None), "感じ");
}

#[test]
fn the_oldest_learning_goes_first_past_the_cap() {
    let mut history = History::with_cap(10);
    let candidate = |surface: &str| Candidate {
        surface: surface.into(),
        lid: 1,
        rid: 1,
        cost: 0,
    };
    for i in 0..11 {
        history.record("", &format!("よみ{i}"), &candidate("x"));
    }
    assert!(history.unigram_used("よみ0", "x").is_none());
    assert!(history.unigram_used("よみ1", "x").is_none());
    assert!(history.unigram_used("よみ10", "x").is_some());
}

#[test]
fn committing_moves_the_context_to_the_last_bunsetsu() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    let segments = conv.convert(&request("わたしのなまえ", START));
    let chosen: Vec<(&str, &Candidate)> = vec![
        ("わたしの", &segments[0].candidates[0]),
        ("なまえ", &segments[1].candidates[0]),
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
