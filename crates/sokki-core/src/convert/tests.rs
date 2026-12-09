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

/// `(start, end, top surface)` per segment.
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

/// Converts `reading` as one bunsetsu and returns its candidate `surface`.
fn candidate(
    conv: &Converter,
    ctx: &Context,
    reading: &str,
    okuri: Option<usize>,
    surface: &str,
) -> Candidate {
    let segments = conv.convert(&Request {
        okuri,
        ..request(reading, ctx.left())
    });
    assert_eq!(segments.len(), 1, "{reading} is one bunsetsu");
    segments[0]
        .candidates
        .iter()
        .find(|c| c.surface == surface)
        .unwrap_or_else(|| panic!("{surface} is a candidate for {reading}"))
        .clone()
}

/// Converts `reading`, commits `surface` for it, and returns the candidate.
fn choose(conv: &Converter, ctx: &mut Context, reading: &str, okuri: Option<usize>, surface: &str) {
    let chosen = candidate(conv, ctx, reading, okuri, surface);
    conv.commit(ctx, &[(reading, &chosen)]);
}

fn top(conv: &Converter, ctx: &Context, reading: &str, okuri: Option<usize>) -> String {
    let segments = conv.convert(&Request {
        okuri,
        ..request(reading, ctx.left())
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
fn every_segment_offers_its_hiragana_and_katakana() {
    let conv = mini_converter();
    let reading = "わたしのなまえ";
    for segment in conv.convert(&request(reading, START)) {
        let kana: String = reading
            .chars()
            .skip(segment.start)
            .take(segment.end - segment.start)
            .collect();
        let list = surfaces(&segment);
        assert!(list.contains(&kana.as_str()), "{list:?}");
        assert!(
            list.contains(&crate::kana::chars::hira_to_kata(&kana).as_str()),
            "{list:?}"
        );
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
    let mut ctx = Context::default();
    let sized = conv.convert(&Request {
        first_end: Some(7),
        ..request("がっこうにいく", START)
    });
    conv.commit(&mut ctx, &[("がっこうにいく", &sized[0].candidates[0])]);
    let next = conv.convert(&request("がっこうにいく", START));
    assert_eq!(tops(&next), [(0, 7, "学校に行く")]);
}

#[test]
fn a_candidate_never_spans_two_bunsetsu() {
    let conv = mini_converter();
    let segments = conv.convert(&request("きょうはいいてんきですね", START));
    let list = surfaces(&segments[1]);
    // いい天気 is one dictionary entry; いい + 転機 has a boundary between the words.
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
    for surface in list.iter().filter(|s| !s.chars().all(is_kana)) {
        assert!(surface.ends_with('く'), "{surface} in {list:?}");
    }
}

#[test]
fn okurigana_no_word_can_keep_is_dropped() {
    let conv = mini_converter();
    let segments = conv.convert(&Request {
        okuri: Some(2),
        ..request("てがみ", START)
    });
    assert_eq!(tops(&segments), [(0, 3, "手紙")]);
}

#[test]
fn choosing_a_lower_candidate_puts_it_first_next_time() {
    let conv = mini_converter();
    let mut ctx = Context::default();
    assert_eq!(top(&conv, &ctx, "かんじ", None), "感じ");
    choose(&conv, &mut ctx, "かんじ", None, "漢字");
    ctx.reset();
    assert_eq!(top(&conv, &ctx, "かんじ", None), "漢字");
    choose(&conv, &mut ctx, "かんじ", None, "幹事");
    ctx.reset();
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
    assert_eq!(top(&conv, &after_picture, "かく", Some(1)), "描く");
    let mut after_letter = Context::default();
    choose(&conv, &mut after_letter, "てがみ", None, "手紙");
    conv.commit_direct(&mut after_letter, "を");
    assert_eq!(top(&conv, &after_letter, "かく", Some(1)), "書く");

    // Inside one conversion, the bunsetsu before is the left context.
    assert_eq!(
        top(&conv, &Context::default(), "えをかく", None),
        "絵を描く"
    );
    assert_eq!(
        top(&conv, &Context::default(), "てがみをかく", None),
        "手紙を書く"
    );
}

#[test]
fn learning_survives_a_save_and_load() {
    let dir = TempDir::new();
    let path = dir.path().join("sub").join("history.tsv");
    let conv = Converter::new(mini_dict(), History::default(), Some(path.clone()));
    // The file is tab-separated, so a left bunsetsu holding a tab and a newline tests escaping.
    let left = "tab\tand\nline";
    let mut ctx = Context::default();
    conv.commit_direct(&mut ctx, left);
    choose(&conv, &mut ctx, "かく", Some(1), "描く");
    ctx.reset();
    choose(&conv, &mut ctx, "かく", Some(1), "欠く");
    conv.save_history().unwrap();

    let loaded = Converter::new(mini_dict(), History::load(&path).unwrap(), None);
    assert_eq!(top(&loaded, &Context::default(), "かく", Some(1)), "欠く");
    let mut after = Context::default();
    loaded.commit_direct(&mut after, left);
    assert_eq!(top(&loaded, &after, "かく", Some(1)), "描く");
}

#[test]
fn commit_saves_the_history_once_the_interval_has_passed() {
    let dir = TempDir::new();
    let path = dir.path().join("history.tsv");
    let conv = Converter::new(mini_dict(), History::default(), Some(path.clone()));
    let mut ctx = Context::default();
    choose(&conv, &mut ctx, "かんじ", None, "漢字");
    assert!(
        !path.exists(),
        "a commit right after loading does not write"
    );

    let backdated = Instant::now().checked_sub(SAVE_INTERVAL).unwrap();
    conv.learning().last_save = backdated;
    choose(&conv, &mut ctx, "かんじ", None, "幹事");
    let loaded = Converter::new(mini_dict(), History::load(&path).unwrap(), None);
    assert_eq!(top(&loaded, &Context::default(), "かんじ", None), "幹事");
}

#[test]
fn a_missing_history_file_is_an_empty_history() {
    let dir = TempDir::new();
    let history = History::load(&dir.path().join("none.tsv")).unwrap();
    let conv = Converter::new(mini_dict(), history, None);
    assert_eq!(top(&conv, &Context::default(), "かんじ", None), "感じ");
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
