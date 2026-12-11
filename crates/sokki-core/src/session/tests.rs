use std::sync::Arc;

use jiff::civil::{DateTime, date};

use super::*;
use crate::convert::testing::mini_converter;
use crate::key::parse_keys;
use crate::view::{PreeditSpan, SpanStyle};

fn new_years_eve() -> DateTime {
    date(2026, 12, 31).at(15, 4, 0, 0)
}

fn engine(config: Config, kana: KanaTable) -> Engine {
    Engine {
        config,
        kana,
        converter: mini_converter(),
        now: new_years_eve,
    }
}

fn session_on(config: Config, kana: KanaTable) -> Session {
    Session::new(Arc::new(engine(config, kana)))
}

fn session_with(kana: KanaTable) -> Session {
    session_on(Config::default(), kana)
}

fn session() -> Session {
    session_with(KanaTable::builtin())
}

fn session_with_config(text: &str) -> Session {
    let config = Config::parse(text, "config.toml".into()).unwrap();
    session_on(config, KanaTable::builtin())
}

fn type_keys(s: &mut Session, notation: &str) -> String {
    parse_keys(notation)
        .unwrap()
        .into_iter()
        .map(|ev| s.handle_key(ev).commit)
        .collect()
}

fn press(s: &mut Session, notation: &str) -> Response {
    let [ev] = parse_keys(notation).unwrap()[..] else {
        panic!("{notation} is not one key");
    };
    s.handle_key(ev)
}

fn handled(commit: &str) -> Response {
    Response {
        handled: true,
        commit: commit.into(),
    }
}

fn preedit(s: &Session) -> String {
    s.view().preedit.iter().map(|p| p.text.as_str()).collect()
}

fn typed(notation: &str) -> String {
    type_keys(&mut session(), notation)
}

mod idle {
    use super::*;

    #[test]
    fn kana_commits_as_soon_as_romaji_resolves() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "ka"), "か");
        assert_eq!(type_keys(&mut s, "n"), "");
        assert_eq!(preedit(&s), "n");
        assert_eq!(s.view().cursor, 1);
        assert_eq!(type_keys(&mut s, "ji"), "んじ");
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn romaji_rules() {
        assert_eq!(typed("kitte"), "きって");
        assert_eq!(typed("kanji"), "かんじ");
        assert_eq!(typed("konnnichiha"), "こんにちは");
        assert_eq!(typed("kxa"), "ぁ");
        assert_eq!(typed("1-,."), "1ー、。");
    }

    #[test]
    fn katakana_and_halfwidth_modes() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "qkanji"), "カンジ");
        assert_eq!(s.mode(), InputMode::Katakana);
        assert_eq!(type_keys(&mut s, "qa"), "あ");
        assert_eq!(s.mode(), InputMode::Hiragana);
        assert_eq!(type_keys(&mut s, "<C-q>gakkou-"), "ｶﾞｯｺｳｰ");
        assert_eq!(s.mode(), InputMode::HankakuKatakana);
        assert_eq!(type_keys(&mut s, "<C-q>a"), "あ");
    }

    #[test]
    fn mode_keys_commit_pending_romaji_first() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "nq"), "ん");
        assert_eq!(s.mode(), InputMode::Katakana);
        assert_eq!(type_keys(&mut s, "nl"), "ン");
        assert_eq!(s.mode(), InputMode::Ascii);
    }

    #[test]
    fn ascii_mode_passes_keys_until_ctrl_j() {
        let mut s = session();
        assert_eq!(press(&mut s, "l"), handled(""));
        let r = press(&mut s, "a");
        assert!(!r.handled);
        assert_eq!(r.commit, "");
        assert!(!press(&mut s, "K").handled);
        assert!(press(&mut s, "<C-j>").handled);
        assert_eq!(s.mode(), InputMode::Hiragana);
        assert_eq!(type_keys(&mut s, "ka"), "か");
    }

    #[test]
    fn zenkaku_mode_commits_fullwidth_until_ctrl_j() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "La1 !"), "ａ１\u{3000}！");
        assert_eq!(s.mode(), InputMode::ZenkakuAscii);
        assert!(!press(&mut s, "<enter>").handled);
        assert_eq!(type_keys(&mut s, "<C-j>ka"), "か");
    }

    #[test]
    fn ctrl_j_commits_pending_n_and_keeps_the_key() {
        let mut s = session();
        let r = press(&mut s, "n");
        assert_eq!(r.commit, "");
        let r = press(&mut s, "<C-j>");
        assert_eq!(r, handled("ん"));
    }

    #[test]
    fn other_keys_commit_pending_romaji_and_pass() {
        let mut s = session();
        type_keys(&mut s, "n");
        let r = press(&mut s, "<enter>");
        assert_eq!((r.handled, r.commit.as_str()), (false, "ん"));
        type_keys(&mut s, "k");
        let r = press(&mut s, "<space>");
        assert_eq!((r.handled, r.commit.as_str()), (false, ""));
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn backspace_eats_pending_romaji_then_passes() {
        let mut s = session();
        type_keys(&mut s, "ky");
        assert!(press(&mut s, "<bs>").handled);
        assert_eq!(preedit(&s), "k");
        assert!(press(&mut s, "<bs>").handled);
        assert!(!press(&mut s, "<bs>").handled);
    }

    #[test]
    fn a_command_key_that_continues_romaji_is_romaji() {
        let table = KanaTable::parse("#!use-default\ngq,が<okuri>い\n").unwrap();
        let mut s = session_with(table);
        assert_eq!(type_keys(&mut s, "gq"), "がい");
        assert_eq!(s.mode(), InputMode::Hiragana);
    }

    #[test]
    fn set_mode_and_flush_commit_the_composition() {
        let mut s = session();
        type_keys(&mut s, "Kan");
        assert_eq!(s.set_mode(InputMode::Katakana).commit, "かん");
        assert_eq!(s.mode(), InputMode::Katakana);
        type_keys(&mut s, "Kan");
        assert_eq!(s.flush().commit, "カン");
        assert_eq!(preedit(&s), "");
    }
}

mod composing {
    use super::*;

    #[test]
    fn uppercase_starts_composing() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "nKanj"), "ん");
        let view = s.view();
        assert_eq!(
            view.preedit,
            vec![PreeditSpan {
                text: "▽かんj".into(),
                style: SpanStyle::Input
            }]
        );
        assert_eq!(view.cursor, 4);
        assert_eq!(view.candidates, None);
    }

    #[test]
    fn katakana_mode_shows_and_commits_katakana() {
        let mut s = session();
        type_keys(&mut s, "qKanji");
        assert_eq!(preedit(&s), "▽カンジ");
        assert_eq!(type_keys(&mut s, "<enter>"), "カンジ");
    }

    #[test]
    fn enter_and_ctrl_j_commit_the_reading() {
        assert_eq!(typed("Kanji<enter>"), "かんじ");
        assert_eq!(typed("Kan<C-j>"), "かん");
        assert_eq!(typed("<C-q>Gakkou<enter>"), "ｶﾞｯｺｳ");
        let mut s = session();
        assert!(press(&mut s, "K").handled);
        assert!(press(&mut s, "<enter>").handled);
    }

    #[test]
    fn q_commits_in_the_other_kana() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "Kanjiq"), "カンジ");
        assert_eq!(s.mode(), InputMode::Hiragana);
        assert_eq!(type_keys(&mut s, "qKanjiq"), "かんじ");
        assert_eq!(s.mode(), InputMode::Katakana);
    }

    #[test]
    fn ctrl_q_commits_halfwidth() {
        assert_eq!(typed("Kanji<C-q>"), "ｶﾝｼﾞ");
    }

    #[test]
    fn l_and_shift_l_commit_then_switch_mode() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "Kanal"), "かな");
        assert_eq!(s.mode(), InputMode::Ascii);
        let mut s = session();
        assert_eq!(type_keys(&mut s, "KanaLa"), "かなａ");
        assert_eq!(s.mode(), InputMode::ZenkakuAscii);
    }

    #[test]
    fn escape_and_ctrl_g_discard() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "Kana<esc>"), "");
        assert_eq!(preedit(&s), "");
        assert_eq!(type_keys(&mut s, "Kana<C-g>a"), "あ");
    }

    #[test]
    fn shift_q_starts_an_empty_reading() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "nQ"), "ん");
        assert_eq!(preedit(&s), "▽");
        assert_eq!(type_keys(&mut s, "kana<C-j>"), "かな");
    }

    #[test]
    fn shift_q_in_a_reading_commits_it_and_starts_another() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "KanaQ"), "かな");
        assert_eq!(preedit(&s), "▽");
        assert_eq!(type_keys(&mut s, "ki<C-j>"), "き");
    }

    #[test]
    fn backspace_deletes_romaji_then_okurigana_then_reading() {
        let mut s = session();
        type_keys(&mut s, "KakiK");
        assert_eq!(preedit(&s), "▽かき*k");
        type_keys(&mut s, "<bs>");
        assert_eq!(preedit(&s), "▽かき");
        type_keys(&mut s, "<bs>");
        assert_eq!(preedit(&s), "▽か");
        assert!(press(&mut s, "<bs>").handled);
        assert_eq!(preedit(&s), "");
        assert_eq!(type_keys(&mut s, "a"), "あ");
    }

    #[test]
    fn arrows_do_nothing() {
        let mut s = session();
        type_keys(&mut s, "Ka");
        for key in ["<left>", "<right>", "<up>", "<down>", "<S-left>"] {
            assert_eq!(press(&mut s, key), handled(""));
        }
        assert_eq!(preedit(&s), "▽か");
    }

    #[test]
    fn uppercase_with_an_empty_reading_is_lowercase() {
        let mut s = session();
        type_keys(&mut s, "KK");
        assert_eq!(preedit(&s), "▽っk");
        let mut s = session();
        type_keys(&mut s, "NK");
        assert_eq!(preedit(&s), "▽んk");
    }

    #[test]
    fn space_with_nothing_to_convert_returns_to_idle() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "K<space>"), "");
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn a_shift_rule_starts_composing() {
        let table = KanaTable::parse("#!use-default\n+,<shift>;\n;,っ\n").unwrap();
        let mut s = session_with(table);
        type_keys(&mut s, "+");
        assert_eq!(preedit(&s), "▽っ");
    }

    #[test]
    fn other_keys_commit_the_reading_and_pass() {
        let mut s = session();
        type_keys(&mut s, "Kana");
        let r = press(&mut s, "<tab>");
        assert_eq!((r.handled, r.commit.as_str()), (false, "かな"));
    }
}

fn span(text: &str, style: SpanStyle) -> PreeditSpan {
    PreeditSpan {
        text: text.into(),
        style,
    }
}

fn focused_text(s: &Session) -> String {
    let view = s.view();
    let focused = view.preedit.iter().find(|p| p.style == SpanStyle::Focused);
    focused.expect("a focused bunsetsu").text.clone()
}

mod converting {
    use super::*;
    use SpanStyle::{Converted, Focused, Input};

    #[test]
    fn okurigana_converts_at_its_first_kana() {
        let mut s = session();
        type_keys(&mut s, "KaK");
        assert_eq!(preedit(&s), "▽か*k");
        type_keys(&mut s, "u");
        let view = s.view();
        assert_eq!(view.preedit, vec![span("▼", Input), span("書く", Focused)]);
        assert_eq!(view.cursor, 3);
        assert_eq!(view.candidates, None);
        assert_eq!(type_keys(&mut s, "<enter>"), "書く");
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn small_tsu_okurigana_leaves_its_romaji_pending() {
        let mut s = session();
        type_keys(&mut s, "TukaT");
        assert_eq!(preedit(&s), "▽つか*t");
        type_keys(&mut s, "t");
        assert_eq!(
            s.view().preedit,
            vec![span("▼", Input), span("使っ", Focused), span("t", Input)]
        );
        assert_eq!(type_keys(&mut s, "a"), "使った");
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn okurigana_converts_as_a_word_that_goes_on() {
        assert_eq!(typed("OmoTta"), "思った");
    }

    #[test]
    fn okurigana_may_stop_inside_the_inflected_word() {
        assert_eq!(typed("OmoKatta"), "重かった");
        assert_eq!(typed("TakaKatta"), "高かった");
    }

    #[test]
    fn okurigana_may_start_the_next_word() {
        assert_eq!(typed("KiTa<enter>"), "来た");
    }

    #[test]
    fn an_okuri_rule_splits_reading_and_okurigana() {
        let table = KanaTable::parse("#!use-default\ngq,が<okuri>い\n").unwrap();
        let mut s = session_with(table);
        type_keys(&mut s, "NegQ");
        assert_eq!(preedit(&s), "▼願い");
        type_keys(&mut s, "<bs>");
        assert_eq!(preedit(&s), "▽ねが*い");
    }

    #[test]
    fn an_okuri_rule_splits_after_an_empty_reading() {
        let table = KanaTable::parse("#!use-default\nmt,み<okuri>た\n").unwrap();
        let mut s = session_with(table);
        type_keys(&mut s, "MT");
        assert_eq!(preedit(&s), "▼見た");
        type_keys(&mut s, "<bs>");
        assert_eq!(preedit(&s), "▽み*た");
    }

    #[test]
    fn shift_on_the_first_key_of_an_okuri_rule_makes_all_its_kana_okurigana() {
        let table = KanaTable::parse("#!use-default\nkr,か<okuri>る\n").unwrap();
        let mut s = session_with(table.clone());
        type_keys(&mut s, "WaKr<bs>");
        assert_eq!(preedit(&s), "▽わ*かる");
        let mut s = session_with(table);
        type_keys(&mut s, "WakR<bs>");
        assert_eq!(preedit(&s), "▽わか*る");
    }

    #[test]
    fn a_sentence_converts_into_bunsetsu() {
        let mut s = session();
        type_keys(&mut s, "Kyouhaiitenkidesune<space>");
        let view = s.view();
        assert_eq!(
            view.preedit,
            vec![
                span("▼", Input),
                span("今日は", Focused),
                span("いい天気ですね", Converted),
            ]
        );
        assert_eq!(view.cursor, 4);
        assert_eq!(type_keys(&mut s, "<enter>"), "今日はいい天気ですね");
    }

    #[test]
    fn candidate_moves_open_the_window() {
        let mut s = session();
        type_keys(&mut s, "Kanji<space>");
        let first = focused_text(&s);
        assert_eq!(s.view().candidates, None);
        type_keys(&mut s, "<space>");
        let list = s.view().candidates.expect("the window opens");
        assert_eq!((list.page, list.selected), (0, 1));
        assert_eq!(list.items[0], first);
        assert_eq!(focused_text(&s), list.items[1]);
        let moves = [
            ("<down>", 2),
            ("<up>", 1),
            ("<space>", 2),
            ("x", 1),
            ("<S-space>", 0),
        ];
        for (key, selected) in moves {
            type_keys(&mut s, key);
            let list = s.view().candidates.expect("the window stays open");
            assert_eq!(list.selected, selected, "after {key}");
            assert_eq!(focused_text(&s), list.items[selected]);
        }
    }

    #[test]
    fn the_previous_candidate_wraps_to_the_last() {
        let mut s = session();
        type_keys(&mut s, "Kanji<space><up>");
        let list = s.view().candidates.unwrap();
        assert!(list.pages > 1);
        assert_eq!(list.page, list.pages - 1);
        assert_eq!(list.selected, list.items.len() - 1);
        assert_eq!(&focused_text(&s), list.items.last().unwrap());
        type_keys(&mut s, "<down>");
        assert_eq!(s.view().candidates.unwrap().page, 0);
    }

    #[test]
    fn a_digit_in_an_open_window_commits_its_candidate_which_comes_first_next_time() {
        let mut s = session();
        type_keys(&mut s, "Kanji<space><space>");
        let items = s.view().candidates.unwrap().items;
        assert_eq!(type_keys(&mut s, "4"), items[3]);
        assert_eq!(preedit(&s), "");
        assert_eq!(s.view().candidates, None);
        type_keys(&mut s, "Kanji<space>");
        assert_eq!(focused_text(&s), items[3]);
    }

    #[test]
    fn a_digit_moves_to_the_next_bunsetsu_and_commits_in_the_last() {
        let mut s = session();
        type_keys(&mut s, "Kyouhaiitenkidesune<space><space>");
        let first = s.view().candidates.unwrap().items;
        assert_eq!(type_keys(&mut s, "3"), "");
        let view = s.view();
        assert_eq!(view.candidates, None);
        assert_eq!(view.preedit[1].text, first[2]);
        assert_eq!(view.preedit[1].style, Converted);
        assert_eq!(view.preedit[2].text, "いい天気ですね");
        assert_eq!(view.preedit[2].style, Focused);
        type_keys(&mut s, "<space>");
        let last = s.view().candidates.unwrap().items;
        assert_eq!(type_keys(&mut s, "3"), format!("{}{}", first[2], last[2]));
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn a_digit_past_the_last_candidate_does_nothing() {
        let config = Config {
            candidate_labels: "1234567".to_string().try_into().unwrap(),
            ..Config::default()
        };
        let mut s = session_on(config, KanaTable::builtin());
        type_keys(&mut s, "Kanji<space><up>");
        let before = s.view();
        let items = before.candidates.clone().unwrap().items;
        assert_eq!(items.len(), 1);
        assert_eq!(type_keys(&mut s, "2"), "");
        assert_eq!(s.view(), before);
        assert_eq!(type_keys(&mut s, "1"), items[0]);
    }

    #[test]
    fn a_digit_with_the_window_closed_commits() {
        let mut s = session();
        type_keys(&mut s, "Kanji<space>");
        let first = focused_text(&s);
        assert_eq!(type_keys(&mut s, "1"), format!("{first}1"));
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn page_keys_turn_the_window() {
        let config = Config {
            candidate_labels: "12".to_string().try_into().unwrap(),
            ..Config::default()
        };
        let mut s = session_on(config, KanaTable::builtin());
        type_keys(&mut s, "Kanji<space><space>");
        let list = s.view().candidates.unwrap();
        assert_eq!((list.page, list.selected, list.items.len()), (0, 1, 2));
        type_keys(&mut s, "<pagedown>");
        let list = s.view().candidates.unwrap();
        assert_eq!((list.page, list.selected), (1, 0));
        type_keys(&mut s, "<pageup>");
        assert_eq!(s.view().candidates.unwrap().page, 0);
        type_keys(&mut s, "<pagedown>");
        assert_eq!(type_keys(&mut s, "2"), list.items[1]);
    }

    #[test]
    fn arrows_move_focus_and_close_the_window() {
        let mut s = session();
        type_keys(&mut s, "Kyouhaiitenkidesune<space><space>");
        type_keys(&mut s, "<right>");
        let view = s.view();
        assert_eq!(view.candidates, None);
        assert_eq!(view.preedit[2].style, Focused);
        let through_second: usize = view.preedit[..3]
            .iter()
            .map(|p| p.text.chars().count())
            .sum();
        assert_eq!(view.cursor, through_second);
        type_keys(&mut s, "<right><right><right>");
        assert_eq!(s.view().preedit.last().unwrap().style, Focused);
        type_keys(&mut s, "<left><left><left><left>");
        assert_eq!(s.view().preedit[1].style, Focused);
    }

    #[test]
    fn shift_arrows_resize_the_focused_bunsetsu() {
        let mut s = session();
        type_keys(&mut s, "Watashinonamae<space><f6>");
        assert_eq!(focused_text(&s), "わたしの");
        type_keys(&mut s, "<S-left><f6>");
        assert_eq!(focused_text(&s), "わたし");
        type_keys(&mut s, "<right><f6>");
        assert!(focused_text(&s).starts_with('の'));
        type_keys(&mut s, "<left><S-right><S-right><f6>");
        assert_eq!(focused_text(&s), "わたしのな");
    }

    #[test]
    fn resizing_keeps_earlier_choices() {
        let mut s = session();
        type_keys(&mut s, "Watashinonamae<space><f7>");
        type_keys(&mut s, "<right><S-left>");
        assert_eq!(s.view().preedit[1].text, "ワタシノ");
        assert_eq!(s.view().preedit[2].style, Focused);
    }

    #[test]
    fn resizing_stops_at_the_edges() {
        let mut s = session();
        type_keys(&mut s, "E<space><S-left><S-right><f6>");
        assert_eq!(focused_text(&s), "え");
    }

    #[test]
    fn ctrl_keys_resize_move_and_select_as_on_macos() {
        let mut s = session();
        type_keys(&mut s, "Watashinonamae<space><C-i><f6>");
        assert_eq!(focused_text(&s), "わたし");
        type_keys(&mut s, "<C-f><f6>");
        assert!(focused_text(&s).starts_with('の'));
        type_keys(&mut s, "<C-b><C-o><C-o><f6>");
        assert_eq!(focused_text(&s), "わたしのな");

        let mut s = session();
        type_keys(&mut s, "Kanji<space><C-n>");
        assert_eq!(s.view().candidates.unwrap().selected, 1);
        type_keys(&mut s, "<C-p>");
        assert_eq!(s.view().candidates.unwrap().selected, 0);
    }

    #[test]
    fn shift_up_and_down_turn_the_window() {
        let config = Config {
            candidate_labels: "12".to_string().try_into().unwrap(),
            ..Config::default()
        };
        let mut s = session_on(config, KanaTable::builtin());
        type_keys(&mut s, "Kanji<space><space><S-down>");
        assert_eq!(s.view().candidates.unwrap().page, 1);
        type_keys(&mut s, "<S-up>");
        assert_eq!(s.view().candidates.unwrap().page, 0);
    }

    #[test]
    fn function_keys_pick_kana_forms() {
        let mut s = session();
        type_keys(&mut s, "Kanji<space><f7>");
        assert_eq!(focused_text(&s), "カンジ");
        type_keys(&mut s, "<f8>");
        assert_eq!(focused_text(&s), "ｶﾝｼﾞ");
        type_keys(&mut s, "<f6>");
        assert_eq!(focused_text(&s), "かんじ");
        assert_eq!(type_keys(&mut s, "<f8><enter>"), "ｶﾝｼﾞ");
    }

    #[test]
    fn q_toggles_the_focused_segment_between_katakana_and_hiragana() {
        let mut s = session();
        type_keys(&mut s, "Kanji<space>");
        for kana in ["カンジ", "かんじ", "カンジ"] {
            assert_eq!(press(&mut s, "q"), handled(""));
            assert_eq!(focused_text(&s), kana);
        }

        let mut s = session();
        type_keys(&mut s, "qKanji<space>q");
        assert_eq!(focused_text(&s), "カンジ");
    }

    #[test]
    fn q_changes_only_the_focused_segment() {
        let mut s = session();
        type_keys(&mut s, "Watashinonamae<space>");
        let first = s.view().preedit[1].text.clone();
        type_keys(&mut s, "<right>q");
        assert_eq!(s.view().preedit[1].text, first);
        assert_eq!(focused_text(&s), "ナマエ");
        assert_eq!(type_keys(&mut s, "<enter>"), format!("{first}ナマエ"));
    }

    #[test]
    fn a_kana_form_committed_with_a_function_key_comes_first_next_time() {
        let cases = [
            ("Kanji<space>", "<f6>", "かんじ"),
            ("Kanji<space>", "<f7>", "カンジ"),
            ("KaKu", "<f7>", "カク"),
            ("II", "<f6>", "いい"),
        ];
        for (convert, key, kana) in cases {
            let mut s = session();
            type_keys(&mut s, convert);
            assert_ne!(focused_text(&s), kana);
            assert_eq!(type_keys(&mut s, &format!("{key}<enter>")), kana);
            type_keys(&mut s, convert);
            assert_eq!(focused_text(&s), kana, "after {convert}");
        }
    }

    #[test]
    fn escape_closes_the_window_then_returns_to_composing() {
        let mut s = session();
        type_keys(&mut s, "Kanji<space><space><esc>");
        assert_eq!(s.view().candidates, None);
        assert!(preedit(&s).starts_with('▼'));
        type_keys(&mut s, "<C-g>");
        assert_eq!(preedit(&s), "▽かんじ");
        assert_eq!(type_keys(&mut s, "<enter>"), "かんじ");
    }

    #[test]
    fn backspace_returns_to_composing_with_the_okurigana() {
        let mut s = session();
        type_keys(&mut s, "TukaTt<bs>");
        assert_eq!(preedit(&s), "▽つか*っt");
        type_keys(&mut s, "a");
        assert_eq!(preedit(&s), "▼使った");
    }

    #[test]
    fn typing_commits_implicitly() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "KaKuKa"), "書く");
        assert_eq!(preedit(&s), "▽か");
        let mut s = session();
        assert_eq!(type_keys(&mut s, "KaKu."), "書く。");
        let mut s = session();
        assert_eq!(type_keys(&mut s, "KaKul"), "書く");
        assert_eq!(s.mode(), InputMode::Ascii);
    }

    #[test]
    fn other_keys_commit_and_pass() {
        let mut s = session();
        type_keys(&mut s, "KaKu");
        let r = press(&mut s, "<tab>");
        assert_eq!((r.handled, r.commit.as_str()), (false, "書く"));
    }
}

mod convert_triggers {
    use super::*;
    use SpanStyle::{Converted, Focused, Input};

    fn session() -> Session {
        session_with_config("convert_triggers = \"、。\"\n")
    }

    #[test]
    fn with_no_triggers_punctuation_stays_in_the_reading() {
        let mut s = super::session();
        type_keys(&mut s, "Kaki,");
        assert_eq!(preedit(&s), "▽かき、");
    }

    #[test]
    fn a_trigger_converts_the_reading_before_it_and_follows_it() {
        let mut s = session();
        type_keys(&mut s, "Kyouhaiitenkidesune.");
        assert_eq!(
            s.view().preedit,
            vec![
                span("▼", Input),
                span("今日は", Focused),
                span("いい天気ですね", Converted),
                span("。", Input),
            ]
        );
        assert_eq!(type_keys(&mut s, "<enter>"), "今日はいい天気ですね。");
        assert_eq!(type_keys(&mut session(), "Kaki,<C-j>"), "下記、");
    }

    #[test]
    fn typing_on_commits_the_conversion_and_the_trigger_then_the_key() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "Kaki,Ka"), "下記、");
        assert_eq!(preedit(&s), "▽か");
        assert_eq!(type_keys(&mut session(), "Kaki,ka"), "下記、か");
        let mut s = session();
        type_keys(&mut s, "Kaki,");
        assert_eq!(s.flush(), handled("下記、"));
    }

    #[test]
    fn a_digit_in_an_open_window_commits_its_candidate_and_the_trigger() {
        let mut s = session();
        type_keys(&mut s, "Kaki,<space>");
        let items = s.view().candidates.unwrap().items;
        assert_eq!(type_keys(&mut s, "3"), format!("{}、", items[2]));
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn a_trigger_with_no_reading_before_it_stays_in_the_reading() {
        let mut s = session();
        type_keys(&mut s, "Q,");
        assert_eq!(preedit(&s), "▽、");
    }

    #[test]
    fn backspace_and_cancel_return_to_the_reading_without_the_trigger() {
        for key in ["<bs>", "<esc>", "<C-g>"] {
            let mut s = session();
            type_keys(&mut s, &format!("Kaki,{key}"));
            assert_eq!(preedit(&s), "▽かき", "after {key}");
            type_keys(&mut s, ",");
            assert_eq!(preedit(&s), "▼下記、", "after {key}");
        }
    }

    #[test]
    fn a_trigger_is_what_the_kana_table_outputs_not_the_key() {
        let table = KanaTable::parse("#!use-default\n&comma;,&comma;\nz&comma;,、\n").unwrap();
        let config = Config::parse("convert_triggers = \"、\"\n", "config.toml".into()).unwrap();
        let mut s = session_on(config.clone(), table.clone());
        type_keys(&mut s, "Kaki,");
        assert_eq!(preedit(&s), "▽かき,");
        let mut s = session_on(config, table);
        type_keys(&mut s, "Kakiz,");
        assert_eq!(preedit(&s), "▼下記、");
    }

    #[test]
    fn abbrev_does_not_convert_at_a_trigger() {
        let mut s = session_with_config("convert_triggers = \".\"\n");
        type_keys(&mut s, "/node.js");
        assert_eq!(preedit(&s), "▽node.js");
        assert_eq!(type_keys(&mut s, "<enter>"), "node.js");
    }

    #[test]
    fn halfwidth_kana_mode_shows_and_commits_the_trigger_in_halfwidth() {
        let mut s = session();
        type_keys(&mut s, "<C-q>Kaki,");
        assert_eq!(preedit(&s), "▼下記､");
        assert_eq!(type_keys(&mut s, "<enter>"), "下記､");
    }
}

mod abbrev {
    use super::*;
    use SpanStyle::{Focused, Input};

    #[test]
    fn slash_starts_an_abbrev_that_enter_commits_as_typed() {
        let mut s = session();
        assert_eq!(press(&mut s, "/"), handled(""));
        assert_eq!(s.view().preedit, vec![span("▽", Input)]);
        type_keys(&mut s, "abc");
        let view = s.view();
        assert_eq!(view.preedit, vec![span("▽abc", Input)]);
        assert_eq!(view.cursor, 4);
        assert_eq!(press(&mut s, "<enter>"), handled("abc"));
        assert_eq!(preedit(&s), "");
        assert_eq!(type_keys(&mut s, "a"), "あ");
        assert_eq!(typed("/abc<C-j>"), "abc");
    }

    #[test]
    fn uppercase_and_symbols_are_typed_as_is() {
        let mut s = session();
        type_keys(&mut s, "/Hello,World!/1-");
        assert_eq!(preedit(&s), "▽Hello,World!/1-");
        assert_eq!(type_keys(&mut s, "<enter>"), "Hello,World!/1-");
    }

    #[test]
    fn pending_romaji_commits_first_unless_slash_continues_it() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "n/"), "ん");
        assert_eq!(preedit(&s), "▽");
        let mut s = session();
        assert_eq!(type_keys(&mut s, "z/"), "・");
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn ctrl_q_commits_in_full_width() {
        assert_eq!(typed("/abc<C-q>"), "ａｂｃ");
        assert_eq!(typed("/A-1!<C-q>"), "Ａ－１！");
    }

    #[test]
    fn backspace_deletes_back_to_idle() {
        let mut s = session();
        type_keys(&mut s, "/ab<bs>");
        assert_eq!(preedit(&s), "▽a");
        assert_eq!(press(&mut s, "<bs>"), handled(""));
        assert_eq!(preedit(&s), "");
        assert_eq!(type_keys(&mut s, "a"), "あ");
    }

    #[test]
    fn escape_and_ctrl_g_discard() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "/abc<esc>"), "");
        assert_eq!(preedit(&s), "");
        assert_eq!(type_keys(&mut s, "/abc<C-g>a"), "あ");
    }

    #[test]
    fn arrows_do_nothing_and_other_keys_commit_and_pass() {
        let mut s = session();
        type_keys(&mut s, "/abc");
        for key in ["<left>", "<right>", "<up>", "<down>", "<S-left>"] {
            assert_eq!(press(&mut s, key), handled(""));
        }
        assert_eq!(preedit(&s), "▽abc");
        let r = press(&mut s, "<tab>");
        assert_eq!((r.handled, r.commit.as_str()), (false, "abc"));
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn space_with_nothing_to_convert_returns_to_idle() {
        let mut s = session();
        assert_eq!(press(&mut s, "/"), handled(""));
        assert_eq!(press(&mut s, "<space>"), handled(""));
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn katakana_mode_types_and_commits_ascii() {
        let mut s = session();
        type_keys(&mut s, "q/abc");
        assert_eq!(preedit(&s), "▽abc");
        assert_eq!(type_keys(&mut s, "<enter>"), "abc");
        assert_eq!(s.mode(), InputMode::Katakana);
        assert_eq!(type_keys(&mut s, "a"), "ア");
    }

    #[test]
    fn flush_and_set_mode_commit_as_typed() {
        let mut s = session();
        type_keys(&mut s, "/abc");
        assert_eq!(s.flush(), handled("abc"));
        assert_eq!(preedit(&s), "");
        type_keys(&mut s, "/def");
        assert_eq!(s.set_mode(InputMode::Katakana).commit, "def");
        assert_eq!(s.mode(), InputMode::Katakana);
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn space_converts_with_skk_jisyo() {
        let mut s = session();
        type_keys(&mut s, "/import<space>");
        let view = s.view();
        assert_eq!(
            view.preedit,
            vec![span("▼", Input), span("インポート", Focused)]
        );
        assert_eq!(view.cursor, 6);
        assert_eq!(view.candidates, None);
        assert_eq!(type_keys(&mut s, "<enter>"), "インポート");
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn the_window_lists_jisyo_words_then_the_text_as_typed_and_in_full_width() {
        let mut s = session();
        type_keys(&mut s, "/interface<space><space>");
        let list = s.view().candidates.expect("the window opens");
        assert_eq!(
            list.items,
            [
                "インターフェース",
                "インタフェース",
                "界面",
                "interface",
                "ｉｎｔｅｒｆａｃｅ"
            ]
        );
        assert_eq!(list.selected, 1);
    }

    #[test]
    fn a_text_with_no_entry_converts_to_itself() {
        let mut s = session();
        type_keys(&mut s, "/rust<space>");
        assert_eq!(preedit(&s), "▼rust");
        type_keys(&mut s, "<space>");
        assert_eq!(s.view().candidates.unwrap().items, ["rust", "ｒｕｓｔ"]);
    }

    #[test]
    fn a_capitalized_text_finds_its_own_key_then_the_lowercase_one() {
        let mut s = session();
        type_keys(&mut s, "/Import<space>");
        assert_eq!(focused_text(&s), "インポート");
        let mut s = session();
        type_keys(&mut s, "/Windows<space><space>");
        assert_eq!(
            s.view().candidates.unwrap().items,
            [
                "ウィンドウズ",
                "ウインドウズ",
                "windows",
                "Windows",
                "Ｗｉｎｄｏｗｓ"
            ]
        );
    }

    #[test]
    fn a_picked_candidate_comes_first_next_time() {
        let cases = [
            ("/interface<space>", "<space>3", "界面"),
            ("/rust<space>", "<space><enter>", "ｒｕｓｔ"),
        ];
        for (convert, keys, picked) in cases {
            let mut s = session();
            type_keys(&mut s, convert);
            assert_ne!(focused_text(&s), picked);
            assert_eq!(type_keys(&mut s, keys), picked);
            type_keys(&mut s, convert);
            assert_eq!(focused_text(&s), picked, "after {convert}");
        }
        let mut s = session();
        type_keys(&mut s, "/rust<space><space><enter>/rust<space><space>");
        assert_eq!(s.view().candidates.unwrap().items, ["ｒｕｓｔ", "rust"]);
    }

    #[test]
    fn backspace_and_escape_return_to_the_abbrev() {
        let mut s = session();
        type_keys(&mut s, "/import<space><bs>");
        assert_eq!(preedit(&s), "▽import");
        type_keys(&mut s, "<space><space><esc>");
        assert_eq!(s.view().candidates, None);
        assert!(preedit(&s).starts_with('▼'));
        type_keys(&mut s, "<C-g>");
        assert_eq!(preedit(&s), "▽import");
        assert_eq!(type_keys(&mut s, "s<enter>"), "imports");
    }

    #[test]
    fn resize_keys_do_nothing() {
        let mut s = session();
        type_keys(&mut s, "/import<space>");
        let before = s.view();
        for key in ["<S-left>", "<S-right>", "<C-i>", "<C-o>"] {
            assert_eq!(press(&mut s, key), handled(""));
            assert_eq!(s.view(), before, "after {key}");
        }
    }

    #[test]
    fn kana_form_keys_pick_the_text_as_typed() {
        for key in ["<f6>", "<f7>", "<f8>", "q", "qq"] {
            let mut s = session();
            type_keys(&mut s, &format!("/import<space>{key}"));
            assert_eq!(focused_text(&s), "import", "after {key}");
        }
    }

    #[test]
    fn typing_commits_implicitly() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "/import<space>."), "インポート。");
        assert_eq!(type_keys(&mut s, "/import<space>/io"), "インポート");
        assert_eq!(preedit(&s), "▽io");
    }

    #[test]
    fn keymap_tables_rebind_abbrev_keys() {
        let mut s = session_with_config(
            "[keymap.idle]\nstart_abbrev = [\"@\"]\n\n\
             [keymap.abbrev]\ncommit = [\"C-j\"]\ncommit_zenkaku = [\"enter\"]\n",
        );
        assert_eq!(type_keys(&mut s, "@abc<enter>"), "ａｂｃ");
        assert_eq!(type_keys(&mut s, "@abc<C-j>"), "abc");
        assert_eq!(type_keys(&mut s, "/"), "/");
        assert_eq!(preedit(&s), "");
        type_keys(&mut s, "@abc");
        let r = press(&mut s, "<C-q>");
        assert_eq!((r.handled, r.commit.as_str()), (false, "abc"));
    }
}

mod dates {
    use super::*;
    use crate::convert::testing::{TempDir, files, mini_dict};
    use crate::convert::{Converter, History};
    use crate::dict::UserDict;

    fn first_of_march() -> DateTime {
        date(2027, 3, 1).at(9, 5, 0, 0)
    }

    fn session_at(now: fn() -> DateTime, config: &str) -> Session {
        let config = Config::parse(config, "config.toml".into()).unwrap();
        Session::new(Arc::new(Engine {
            now,
            ..engine(config, KanaTable::builtin())
        }))
    }

    fn window(s: &mut Session, abbrev: &str) -> Vec<String> {
        type_keys(s, &format!("/{abbrev}<space><space>"));
        s.view().candidates.expect("the window opens").items
    }

    #[test]
    fn today_lists_the_date_in_each_default_format_before_the_jisyo_words() {
        let mut s = session();
        type_keys(&mut s, "/today<space>");
        assert_eq!(preedit(&s), "▼2026-12-31");
        assert_eq!(
            window(&mut session(), "today"),
            [
                "2026-12-31",
                "2026/12/31",
                "2026年12月31日(木)",
                "トゥデイ",
                "トゥディ",
                "トゥデー",
                "today",
                "ｔｏｄａｙ"
            ]
        );
    }

    #[test]
    fn yesterday_and_tomorrow_cross_the_end_of_a_month_and_of_a_year() {
        assert_eq!(
            window(&mut session(), "tomorrow"),
            [
                "2027-01-01",
                "2027/01/01",
                "2027年1月1日(金)",
                "トゥモロー",
                "tomorrow",
                "ｔｏｍｏｒｒｏｗ"
            ]
        );
        assert_eq!(
            window(&mut session_at(first_of_march, ""), "yesterday"),
            [
                "2027-02-28",
                "2027/02/28",
                "2027年2月28日(日)",
                "イエスタデイ",
                "イエスタディ",
                "yesterday",
                "ｙｅｓｔｅｒｄａｙ"
            ]
        );
    }

    #[test]
    fn now_lists_the_time_in_each_default_format() {
        assert_eq!(
            window(&mut session(), "now"),
            ["15:04", "15時4分", "ナウ", "now", "ｎｏｗ"]
        );
        let mut s = session_at(first_of_march, "");
        assert_eq!(window(&mut s, "now")[..2], ["09:05", "9時5分"]);
    }

    #[test]
    fn the_readings_match_in_any_case() {
        for (text, first) in [("Today", "2026-12-31"), ("NOW", "15:04")] {
            let mut s = session();
            type_keys(&mut s, &format!("/{text}<space>"));
            assert_eq!(focused_text(&s), first);
        }
    }

    #[test]
    fn other_texts_list_no_dates() {
        assert_eq!(window(&mut session(), "todays"), ["todays", "ｔｏｄａｙｓ"]);
    }

    #[test]
    fn the_config_sets_the_formats() {
        let config = "date_formats = [\"%-m/%-d %A\", \"%%a%a\"]\n\
                      time_formats = [\"%p%-I時%M分\", \"%H:%M (100%%)\"]\n";
        let mut s = session_with_config(config);
        assert_eq!(window(&mut s, "yesterday")[..2], ["12/30 水曜日", "%a水"]);
        let mut s = session_with_config(config);
        assert_eq!(window(&mut s, "now")[..2], ["午後3時04分", "15:04 (100%)"]);
        let mut s = session_at(first_of_march, config);
        assert_eq!(window(&mut s, "now")[0], "午前9時05分");
    }

    #[test]
    fn an_empty_list_turns_its_readings_off() {
        let no_dates = "date_formats = []\n";
        assert_eq!(
            window(&mut session_with_config(no_dates), "today"),
            ["トゥデイ", "トゥディ", "トゥデー", "today", "ｔｏｄａｙ"]
        );
        assert_eq!(
            window(&mut session_with_config(no_dates), "now")[0],
            "15:04"
        );
        let no_times = "time_formats = []\n";
        assert_eq!(
            window(&mut session_with_config(no_times), "now"),
            ["ナウ", "now", "ｎｏｗ"]
        );
        assert_eq!(
            window(&mut session_with_config(no_times), "today")[0],
            "2026-12-31"
        );
    }

    #[test]
    fn a_date_that_spells_a_candidate_takes_its_place() {
        let mut s = session_with_config("date_formats = [\"today\"]\n");
        assert_eq!(
            window(&mut s, "today"),
            ["today", "トゥデイ", "トゥディ", "トゥデー", "ｔｏｄａｙ"]
        );
    }

    #[test]
    fn a_committed_date_is_not_learned_and_the_dates_stay_first() {
        let dir = TempDir::new();
        let path = dir.path().join("history.tsv");
        let mut s = Session::new(Arc::new(Engine {
            converter: Converter::new(
                mini_dict(),
                History::default(),
                UserDict::default(),
                Some(files(&path)),
            ),
            ..engine(Config::default(), KanaTable::builtin())
        }));
        let saved = |s: &Session| {
            s.engine.converter.save().unwrap();
            std::fs::read_to_string(&path).unwrap()
        };
        let nothing = saved(&s);
        let fresh = window(&mut s, "today");
        assert_eq!(type_keys(&mut s, "3"), "2026年12月31日(木)");
        assert_eq!(type_keys(&mut s, "/today<space><enter>"), "2026-12-31");
        assert_eq!(saved(&s), nothing);
        assert_eq!(window(&mut s, "today"), fresh);
        assert_eq!(type_keys(&mut s, "7"), "today");
        assert_ne!(saved(&s), nothing);
        assert_eq!(
            window(&mut s, "today"),
            [
                "2026-12-31",
                "2026/12/31",
                "2026年12月31日(木)",
                "today",
                "トゥデイ",
                "トゥディ",
                "トゥデー",
                "ｔｏｄａｙ"
            ]
        );
    }
}

mod keymap {
    use super::*;

    #[test]
    fn a_rebound_action_loses_its_default_keys() {
        let mut s = session_with_config("[keymap.converting]\nnext_candidate = [\"C-n\"]\n");
        type_keys(&mut s, "Kanji<space>");
        assert_eq!(press(&mut s, "<C-n>"), handled(""));
        let list = s.view().candidates.expect("C-n opens the window");
        assert_eq!(list.selected, 1);
        let second = focused_text(&s);
        let r = press(&mut s, "<space>");
        assert_eq!((r.handled, r.commit), (false, second));
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn an_empty_list_unbinds_in_its_context_only() {
        let mut s = session_with_config("[keymap.idle]\nascii_mode = []\n");
        assert_eq!(type_keys(&mut s, "l"), "l");
        assert_eq!(s.mode(), InputMode::Hiragana);
        assert_eq!(type_keys(&mut s, "Kanal"), "かな");
        assert_eq!(s.mode(), InputMode::Ascii);
    }

    #[test]
    fn an_unbound_printable_key_commits_implicitly() {
        let mut s = session_with_config("[keymap.converting]\nprev_candidate = [\"up\"]\n");
        type_keys(&mut s, "Kanji<space>");
        let first = focused_text(&s);
        assert_eq!(type_keys(&mut s, "xa"), format!("{first}ぁ"));
        assert_eq!(preedit(&s), "");
    }

    #[test]
    fn candidate_labels_size_the_page_and_pick_only_from_an_open_window() {
        let mut s = session_with_config("candidate_labels = \"asdfjkl\"\n");
        type_keys(&mut s, "Kanji<space><space><space>");
        let list = s.view().candidates.expect("the window opens");
        assert_eq!(list.items.len(), 7);
        assert_eq!(list.labels, ["a", "s", "d", "f", "j", "k", "l"]);
        assert_eq!(list.selected, 2);
        let mut nine = session();
        type_keys(&mut nine, "Kanji<space><space>");
        let eighth = nine.view().candidates.unwrap().items[7].clone();
        type_keys(&mut s, "<pagedown>");
        assert_eq!(s.view().candidates.unwrap().items[0], eighth);
        type_keys(&mut s, "<pageup><space><space>");
        assert_eq!(s.view().candidates.unwrap().selected, 2);
        assert_eq!(type_keys(&mut s, "s"), list.items[1]);
        assert_eq!(preedit(&s), "");
        type_keys(&mut s, "Kanji<space>");
        assert_eq!(type_keys(&mut s, "s"), list.items[1]);
        assert_eq!(preedit(&s), "s");
    }

    #[test]
    fn hiragana_mode_has_no_default_key_in_idle() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "qn<C-j>"), "ン");
        assert_eq!(s.mode(), InputMode::Katakana);
        let mut s = session_with_config("[keymap.idle]\ncommit = []\nhiragana_mode = [\"C-j\"]\n");
        assert_eq!(type_keys(&mut s, "qn<C-j>"), "ン");
        assert_eq!(s.mode(), InputMode::Hiragana);
    }
}

mod context {
    use super::*;

    fn left(s: &Session) -> String {
        s.context.left().text.to_string()
    }

    #[test]
    fn direct_kana_joins_the_converted_bunsetsu() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "E<space><enter>"), "絵");
        assert_eq!(left(&s), "絵");
        assert_eq!(type_keys(&mut s, "wo"), "を");
        assert_eq!(left(&s), "絵を");
    }

    #[test]
    fn every_direct_commit_moves_the_context() {
        let cases = [
            ("n<C-j>", "ん"),
            ("Wo<enter>", "絵を"),
            ("/abc<enter>", "abc"),
            ("/abc<C-q>", "ａｂｃ"),
            ("/today<space><enter>", "2026-12-31"),
            ("La", "ａ"),
            ("L<space>", "\u{3000}"),
        ];
        for (keys, expected) in cases {
            let mut s = session();
            type_keys(&mut s, "E<space><enter>");
            type_keys(&mut s, keys);
            assert_eq!(left(&s), expected, "after {keys}");
        }
    }

    #[test]
    fn flushing_abbrev_moves_the_context() {
        let mut s = session();
        type_keys(&mut s, "E<space><enter>/abc");
        assert_eq!(s.flush(), handled("abc"));
        assert_eq!(left(&s), "abc");
    }

    #[test]
    fn a_trigger_after_a_conversion_moves_the_context() {
        let mut s = session_with_config("convert_triggers = \"、\"\n");
        assert_eq!(type_keys(&mut s, "Kaki,<enter>"), "下記、");
        assert_eq!(left(&s), "、");
    }

    #[test]
    fn keys_the_application_inserts_extend_the_context() {
        let mut s = session();
        type_keys(&mut s, "l");
        assert!(!press(&mut s, "a").handled);
        assert_eq!(left(&s), "a");
    }

    #[test]
    fn other_passed_keys_reset_the_context() {
        let mut s = session();
        type_keys(&mut s, "E<space><enter>");
        assert!(!press(&mut s, "<enter>").handled);
        assert_eq!(left(&s), "");
        type_keys(&mut s, "E<space><enter>/abc");
        assert!(!press(&mut s, "<tab>").handled);
        assert_eq!(left(&s), "", "abbrev commits, then the tab resets");
    }

    #[test]
    fn the_committed_text_can_change_the_next_conversion() {
        let mut s = session();
        type_keys(&mut s, "Tegami<space><C-j>woKaKu<enter>");
        type_keys(&mut s, "E<space><C-j>woKaKu");
        assert_eq!(focused_text(&s), "書く");
        type_keys(&mut s, "<space>");
        assert_eq!(type_keys(&mut s, "<enter>"), "描く");
        type_keys(&mut s, "E<space><C-j>woKaKu");
        assert_eq!(focused_text(&s), "描く");
        type_keys(&mut s, "<enter>Tegami<space><C-j>woKaKu");
        assert_eq!(focused_text(&s), "書く");
    }

    #[test]
    fn the_committed_text_never_lifts_a_word_out_of_its_tier() {
        let mut s = session();
        type_keys(&mut s, "E<space><C-j>woUri<space>");
        assert_eq!(focused_text(&s), "瓜");
        let mut s = session();
        type_keys(&mut s, "E<space><C-j>woURi");
        assert_eq!(focused_text(&s), "売り");
    }

    #[test]
    fn reset_context_forgets_the_committed_text() {
        let mut s = session();
        type_keys(&mut s, "E<space><C-j>wo");
        s.reset_context();
        type_keys(&mut s, "Uri<space>");
        assert_eq!(focused_text(&s), "瓜");
    }
}

mod registering {
    use super::*;
    use SpanStyle::{Converted, Focused, Input};

    #[test]
    fn ctrl_r_types_a_word_for_the_focused_bunsetsu_inline() {
        let mut s = session();
        type_keys(&mut s, "Sokkiwotsukau<space><S-left>");
        let after = s.view().preedit[2..].to_vec();
        assert!(after.iter().all(|p| p.style == Converted));
        let after_text: String = after.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(press(&mut s, "<C-r>"), handled(""));
        assert_eq!(preedit(&s), format!("▼[そっき: ]{after_text}"));
        assert_eq!(type_keys(&mut s, "lsokki"), "");
        let view = s.view();
        let mut expected = vec![
            span("▼", Input),
            span("[そっき: sokki", Input),
            span("]", Input),
        ];
        expected.extend(after);
        assert_eq!(view.preedit, expected);
        assert_eq!(view.cursor, 12);
        assert_eq!(view.candidates, None);
        assert_eq!((view.mode, s.mode()), (InputMode::Ascii, InputMode::Ascii));
    }

    #[test]
    fn enter_registers_the_word_and_moves_on_as_a_candidate_label_does() {
        let mut s = session();
        type_keys(&mut s, "Sokkiwotsukau<space><S-left><C-r>lsokki");
        assert_eq!(press(&mut s, "<enter>"), handled(""));
        let view = s.view();
        assert_eq!(view.preedit[1], span("sokki", Converted));
        assert_eq!(view.preedit[2].style, Focused);
        assert_eq!(view.candidates, None);
        assert_eq!(s.mode(), InputMode::Hiragana);
        let sentence = type_keys(&mut s, "<enter>");
        assert!(sentence.starts_with("sokki"), "{sentence}");
        type_keys(&mut s, "Sokkiwotsukau<space>");
        assert!(preedit(&s).starts_with("▼sokki"), "{}", preedit(&s));
    }

    #[test]
    fn registering_on_the_last_bunsetsu_commits_and_the_word_comes_first_next_time() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "Kyou<space><C-r>lKYOU<enter>"), "KYOU");
        assert_eq!(preedit(&s), "");
        type_keys(&mut s, "<C-j>Kyou<space>");
        assert_eq!(focused_text(&s), "KYOU");
    }

    #[test]
    fn the_word_is_typed_with_the_input_in_any_mode() {
        let mut s = session();
        assert_eq!(type_keys(&mut s, "Kyou<space><C-r>Guguq<enter>"), "ググ");
        type_keys(&mut s, "Kyou<space><C-r>Kanji<space>");
        let view = s.view();
        assert_eq!(view.preedit[1].text, "[きょう: ");
        assert_eq!(view.preedit[2].text, "▼");
        assert_eq!(view.preedit[3].style, Focused);
        assert_eq!(view.preedit[4].text, "]");
        type_keys(&mut s, "<space>");
        let list = s
            .view()
            .candidates
            .expect("the window inside is the window");
        let chosen = list.items[list.selected].clone();
        assert_eq!(focused_text(&s), chosen);
        type_keys(&mut s, "<enter>no");
        assert_eq!(preedit(&s), format!("▼[きょう: {chosen}の]"));
        assert_eq!(type_keys(&mut s, "<enter>"), format!("{chosen}の"));
    }

    #[test]
    fn keys_the_input_passes_on_delete_cancel_and_type_into_the_word() {
        let mut s = session();
        type_keys(&mut s, "Kyou<space>");
        let before = s.view();
        type_keys(&mut s, "<C-r>labc<bs>");
        assert_eq!(preedit(&s), "▼[きょう: ab]");
        type_keys(&mut s, "<C-j>k");
        assert_eq!(preedit(&s), "▼[きょう: abk]");
        type_keys(&mut s, "<bs><bs>");
        assert_eq!(preedit(&s), "▼[きょう: a]");
        for key in ["<space>", "<left>", "<f6>"] {
            assert_eq!(press(&mut s, key), handled(""), "{key}");
        }
        assert_eq!(preedit(&s), "▼[きょう: a ]");
        assert_eq!(press(&mut s, "<C-g>"), handled(""));
        assert_eq!(s.view(), before);
        type_keys(&mut s, "<C-r>Ka<esc>");
        assert_eq!(preedit(&s), "▼[きょう: ]");
        assert_eq!(press(&mut s, "<esc>"), handled(""));
        assert_eq!(s.view(), before);
        type_keys(&mut s, "<C-r><enter>");
        assert_eq!(s.view(), before);
    }

    #[test]
    fn a_window_open_or_an_abbrev_registers_too() {
        let mut s = session();
        type_keys(&mut s, "Kyou<space><space>");
        assert!(s.view().candidates.is_some());
        type_keys(&mut s, "<C-r>");
        assert_eq!(s.view().candidates, None);
        assert_eq!(type_keys(&mut s, "lKYOU<enter>"), "KYOU");
        type_keys(&mut s, "<C-j>/gh<space><C-r>");
        assert_eq!(preedit(&s), "▼[gh: ]");
        assert_eq!(type_keys(&mut s, "lGitHub<enter>"), "GitHub");
        type_keys(&mut s, "<C-j>/gh<space>");
        assert_eq!(focused_text(&s), "GitHub");
    }

    #[test]
    fn a_word_with_okurigana_registers_its_stem() {
        let mut s = session();
        type_keys(&mut s, "HogeRu<C-r>");
        assert_eq!(preedit(&s), "▼[ほげ*る: ]");
        type_keys(&mut s, "lHOGE<C-j>ru");
        assert_eq!(preedit(&s), "▼[ほげ*る: HOGEる]");
        assert_eq!(type_keys(&mut s, "<enter>"), "HOGEる");
        type_keys(&mut s, "HogeRe");
        assert_eq!(focused_text(&s), "HOGEれ");
        type_keys(&mut s, "<C-r>lHOKE<enter>");
        type_keys(&mut s, "HogeRo");
        assert_eq!(focused_text(&s), "HOKEろ");
    }

    #[test]
    fn a_bunsetsu_of_okurigana_alone_has_nothing_to_register() {
        let mut s = session();
        type_keys(&mut s, "KaKu<S-left><right>");
        let before = s.view();
        assert_eq!(before.preedit.last().unwrap().style, Focused);
        assert_eq!(press(&mut s, "<C-r>"), handled(""));
        assert_eq!(s.view(), before);
    }

    #[test]
    fn q_inside_toggles_a_conversion_and_commits_a_reading_in_katakana() {
        let mut s = session();
        type_keys(&mut s, "Kyou<space><C-r>Kanji<space>q");
        assert_eq!(preedit(&s), "▼[きょう: ▼カンジ]");
        assert_eq!(focused_text(&s), "カンジ");
        assert_eq!(type_keys(&mut s, "<enter>Guguq<enter>"), "カンジググ");
    }

    #[test]
    fn a_registration_nests() {
        let mut s = session();
        type_keys(&mut s, "Kyou<space><C-r>Kanji<space><C-r>");
        assert_eq!(preedit(&s), "▼[きょう: ▼[かんじ: ]]");
        type_keys(&mut s, "lKANJI<enter>");
        assert_eq!(preedit(&s), "▼[きょう: KANJI]");
        assert_eq!(s.mode(), InputMode::Hiragana);
        assert_eq!(type_keys(&mut s, "<enter>"), "KANJI");
        type_keys(&mut s, "Kanji<space>");
        assert_eq!(focused_text(&s), "KANJI");
    }

    #[test]
    fn set_mode_switches_the_word_s_input_and_flush_drops_the_registration() {
        let mut s = session();
        type_keys(&mut s, "Kyou<space>");
        let outer = focused_text(&s);
        type_keys(&mut s, "<C-r>Ka");
        assert_eq!(s.set_mode(InputMode::Katakana), handled(""));
        assert_eq!(preedit(&s), "▼[きょう: か]");
        assert_eq!(s.mode(), InputMode::Katakana);
        assert_eq!(s.view().mode, InputMode::Katakana);
        type_keys(&mut s, "ki");
        assert_eq!(preedit(&s), "▼[きょう: かキ]");
        assert_eq!(s.flush(), handled(&outer));
        assert_eq!(preedit(&s), "");
        assert_eq!(s.mode(), InputMode::Hiragana);
    }
}

mod purging {
    use super::*;
    use crate::convert::testing::{TempDir, files, mini_dict};
    use SpanStyle::{Converted, Focused, Input};

    fn session_saving_in(dir: &TempDir) -> Session {
        let history = dir.path().join("history.tsv");
        let converter = Converter::new(
            mini_dict(),
            History::load(&history).unwrap(),
            UserDict::load(&dir.path().join("user-dict")).unwrap(),
            Some(files(&history)),
        );
        Session::new(Arc::new(Engine {
            converter,
            ..engine(Config::default(), KanaTable::builtin())
        }))
    }

    fn select(s: &mut Session, surface: &str) {
        for _ in 0..50 {
            if focused_text(s) == surface {
                return;
            }
            type_keys(s, "<down>");
        }
        panic!("{surface} is not a candidate");
    }

    fn all_candidates(s: &mut Session) -> Vec<String> {
        type_keys(s, "<down><up>");
        let mut all = Vec::new();
        loop {
            let list = s.view().candidates.expect("the window is open");
            all.extend(list.items);
            if list.page + 1 == list.pages {
                return all;
            }
            type_keys(s, "<pagedown>");
        }
    }

    fn learn_kanji_for_kanji(s: &mut Session) {
        type_keys(s, "Kanji<space>");
        select(s, "幹事");
        type_keys(s, "<enter>");
        s.reset_context();
    }

    #[test]
    fn x_asks_before_forgetting_the_focused_candidate() {
        let mut s = session();
        type_keys(
            &mut s,
            "Sokkiwotsukau<space><S-left><C-r>lsokki<enter><left>",
        );
        assert_eq!(focused_text(&s), "sokki");
        let after = s.view().preedit[2..].to_vec();
        assert!(after.iter().all(|p| p.style == Converted));
        assert_eq!(press(&mut s, "X"), handled(""));
        let view = s.view();
        let prompt = "[削除 そっき: sokki (y/n)]";
        let mut expected = vec![span("▼", Input), span(prompt, Input)];
        expected.extend(after);
        assert_eq!(view.preedit, expected);
        assert_eq!(view.cursor, 1 + prompt.chars().count());
        assert_eq!(view.candidates, None);
        assert_eq!(
            (view.mode, s.mode()),
            (InputMode::Hiragana, InputMode::Hiragana)
        );
    }

    #[test]
    fn y_forgets_and_rebuilds_the_focused_bunsetsu_alone() {
        let mut s = session();
        let mut unregistered = session();
        type_keys(&mut unregistered, "Sokkiwotsukau<space><S-left>");
        type_keys(&mut s, "Sokkiwotsukau<space><S-left><C-r>lsokki<enter>");
        type_keys(&mut s, "<right><down><left><left>");
        assert_eq!(focused_text(&s), "sokki");
        let others = s.view().preedit[2..].to_vec();
        assert_ne!(others, unregistered.view().preedit[2..]);
        type_keys(&mut s, "<down><up>X");
        assert_eq!(press(&mut s, "y"), handled(""));
        let view = s.view();
        assert_eq!(view.preedit[1], unregistered.view().preedit[1]);
        assert_eq!(view.preedit[1].style, Focused);
        assert_eq!(view.preedit[2..], others[..]);
        assert_eq!(view.candidates, None);
        let candidates = all_candidates(&mut s);
        assert!(!candidates.contains(&"sokki".to_string()));
        assert_eq!(candidates, all_candidates(&mut unregistered));
    }

    #[test]
    fn n_esc_and_ctrl_g_go_back_to_the_conversion_as_it_was() {
        let mut s = session();
        learn_kanji_for_kanji(&mut s);
        type_keys(&mut s, "Kanji<space>");
        assert_eq!(focused_text(&s), "幹事");
        for keys in ["", "<down><up>"] {
            type_keys(&mut s, keys);
            let before = s.view();
            for answer in ["n", "<esc>", "<C-g>"] {
                assert_eq!(press(&mut s, "X"), handled(""));
                assert_eq!(preedit(&s), "▼[削除 かんじ: 幹事 (y/n)]");
                assert_eq!(press(&mut s, answer), handled(""), "{answer}");
                assert_eq!(s.view(), before, "{answer}");
            }
        }
    }

    #[test]
    fn every_other_key_is_ignored_while_asking() {
        let mut s = session();
        learn_kanji_for_kanji(&mut s);
        type_keys(&mut s, "Kanji<space>X");
        let asking = s.view();
        for key in [
            "a",
            "Y",
            "N",
            "X",
            "x",
            "q",
            "1",
            "<space>",
            "<enter>",
            "<bs>",
            "<left>",
            "<down>",
            "<S-left>",
            "<pagedown>",
            "<C-r>",
            "<C-j>",
            "<f7>",
            "<tab>",
        ] {
            assert_eq!(press(&mut s, key), handled(""), "{key}");
            assert_eq!(s.view(), asking, "{key}");
        }
        type_keys(&mut s, "n");
        assert_eq!(preedit(&s), "▼幹事");
    }

    #[test]
    fn x_with_nothing_to_forget_does_nothing() {
        let mut s = session();
        learn_kanji_for_kanji(&mut s);
        type_keys(&mut s, "Kanji<space>");
        for keys in ["<down>", "<esc>"] {
            type_keys(&mut s, keys);
            assert_eq!(focused_text(&s), "感じ");
            let before = s.view();
            assert_eq!(press(&mut s, "X"), handled(""));
            assert_eq!(s.view(), before);
        }
        assert_eq!(type_keys(&mut s, "<enter>"), "感じ");
    }

    #[test]
    fn a_learned_word_goes_back_to_its_place_before_learning() {
        let mut s = session();
        let mut unlearned = session();
        type_keys(&mut unlearned, "Kanji<space>");
        learn_kanji_for_kanji(&mut s);
        type_keys(&mut s, "Kanji<space><down><up>");
        assert_eq!(focused_text(&s), "幹事");
        type_keys(&mut s, "Xy");
        assert_eq!(s.view(), unlearned.view());
        let candidates = all_candidates(&mut s);
        assert!(candidates.contains(&"幹事".to_string()));
        assert_eq!(candidates, all_candidates(&mut unlearned));
    }

    #[test]
    fn a_word_learned_alone_survives_forgetting_another_form_of_it() {
        let mut s = session();
        let mut reference = session();
        for s in [&mut s, &mut reference] {
            type_keys(s, "KaKu");
            select(s, "描く");
            type_keys(s, "<enter>");
            s.reset_context();
        }
        type_keys(&mut s, "Tegamiwokaita<space><right>");
        select(&mut s, "描いた");
        type_keys(&mut s, "<enter>");
        s.reset_context();
        type_keys(&mut s, "Tegamiwokaita<space><right>");
        assert_eq!(focused_text(&s), "描いた");
        type_keys(&mut s, "X");
        assert_eq!(preedit(&s), "▼手紙を[削除 かいた: 描いた (y/n)]");
        type_keys(&mut s, "y");
        type_keys(
            &mut reference,
            "Tegamiwokaita<space><right><S-left><S-right>",
        );
        assert_eq!(s.view(), reference.view());
        assert_eq!(all_candidates(&mut s), all_candidates(&mut reference));
        for s in [&mut s, &mut reference] {
            type_keys(s, "<esc><esc><esc>KaKu");
            assert_eq!(focused_text(s), "描く");
        }
    }

    #[test]
    fn a_registered_word_stays_gone_after_a_save_and_a_fresh_load() {
        let dir = TempDir::new();
        let user_dict = dir.path().join("user-dict");
        std::fs::write(&user_dict, "そっき /sokki/\n").unwrap();
        let mut s = session_saving_in(&dir);
        type_keys(&mut s, "Sokki<space>");
        assert_eq!(focused_text(&s), "sokki");
        type_keys(&mut s, "X");
        assert_eq!(preedit(&s), "▼[削除 そっき: sokki (y/n)]");
        type_keys(&mut s, "y");
        assert_ne!(focused_text(&s), "sokki");
        assert!(!all_candidates(&mut s).contains(&"sokki".to_string()));
        assert_eq!(
            std::fs::read_to_string(&user_dict).unwrap(),
            "そっき /sokki/\n"
        );
        assert!(!dir.path().join("history.tsv").exists());
        type_keys(&mut s, "<esc><esc><esc>");
        s.engine.converter.save().unwrap();
        assert!(
            !std::fs::read_to_string(&user_dict)
                .unwrap()
                .contains("sokki")
        );
        let mut s = session_saving_in(&dir);
        type_keys(&mut s, "Sokki<space>");
        assert!(!all_candidates(&mut s).contains(&"sokki".to_string()));
    }

    #[test]
    fn an_abbrev_forgets_its_word_and_keeps_the_dates_first() {
        let mut s = session();
        type_keys(&mut s, "/gh<space><C-r>lGitHub<enter>");
        s.reset_context();
        type_keys(&mut s, "/gh<space>");
        assert_eq!(focused_text(&s), "GitHub");
        type_keys(&mut s, "X");
        assert_eq!(preedit(&s), "▼[削除 gh: GitHub (y/n)]");
        type_keys(&mut s, "y");
        assert_eq!(preedit(&s), "▼gh");
        assert_eq!(all_candidates(&mut s), ["gh", "ｇｈ"]);

        let mut s = session();
        let mut unlearned = session();
        type_keys(&mut unlearned, "/today<space>");
        type_keys(&mut s, "/today<space>");
        select(&mut s, "トゥディ");
        type_keys(&mut s, "<enter>");
        s.reset_context();
        type_keys(&mut s, "/today<space>");
        assert_eq!(focused_text(&s), "2026-12-31");
        let date = s.view();
        assert_eq!(press(&mut s, "X"), handled(""));
        assert_eq!(s.view(), date);
        select(&mut s, "トゥディ");
        type_keys(&mut s, "X");
        assert_eq!(preedit(&s), "▼[削除 today: トゥディ (y/n)]");
        type_keys(&mut s, "y");
        assert_eq!(s.view(), unlearned.view());
        assert_eq!(all_candidates(&mut s), all_candidates(&mut unlearned));
    }

    #[test]
    fn a_word_with_okurigana_forgets_its_stem() {
        let mut s = session();
        let mut unregistered = session();
        type_keys(&mut unregistered, "HogeRu");
        assert_eq!(type_keys(&mut s, "HogeRu<C-r>lHOGE<enter>"), "HOGEる");
        s.reset_context();
        type_keys(&mut s, "HogeRu");
        assert_eq!(focused_text(&s), "HOGEる");
        type_keys(&mut s, "X");
        assert_eq!(preedit(&s), "▼[削除 ほげ*る: HOGEる (y/n)]");
        type_keys(&mut s, "y");
        assert_eq!(s.view(), unregistered.view());
        assert_eq!(all_candidates(&mut s), all_candidates(&mut unregistered));
        type_keys(&mut s, "<esc><esc><esc>HogeRe");
        assert_ne!(focused_text(&s), "HOGEれ");
    }

    #[test]
    fn a_conversion_inside_a_registration_forgets_too() {
        let mut s = session();
        learn_kanji_for_kanji(&mut s);
        type_keys(&mut s, "Kyou<space><C-r>Kanji<space>");
        assert_eq!(preedit(&s), "▼[きょう: ▼幹事]");
        assert_eq!(press(&mut s, "X"), handled(""));
        assert_eq!(preedit(&s), "▼[きょう: ▼[削除 かんじ: 幹事 (y/n)]]");
        assert_eq!(s.view().candidates, None);
        assert_eq!(press(&mut s, "y"), handled(""));
        assert_eq!(preedit(&s), "▼[きょう: ▼感じ]");
    }

    #[test]
    fn flush_commits_the_conversion_and_set_mode_switches_as_from_a_conversion() {
        let mut s = session();
        learn_kanji_for_kanji(&mut s);
        type_keys(&mut s, "Kanji<space>X");
        assert_eq!(s.flush(), handled("幹事"));
        assert_eq!(preedit(&s), "");
        type_keys(&mut s, "Kanji<space>X");
        assert_eq!(s.set_mode(InputMode::Katakana), handled("幹事"));
        assert_eq!(preedit(&s), "");
        assert_eq!(s.mode(), InputMode::Katakana);
    }

    #[test]
    fn keymap_tables_rebind_the_key_and_the_answers() {
        let mut s = session_with_config(
            "[keymap.converting]\npurge = [\"C-d\"]\n\
             [keymap.purging]\ncommit = [\"enter\"]\ncancel = [\"C-g\"]\n",
        );
        learn_kanji_for_kanji(&mut s);
        type_keys(&mut s, "Kanji<space>");
        assert_eq!(type_keys(&mut s, "X"), "幹事");
        assert_eq!(preedit(&s), "▽x");
        type_keys(&mut s, "<esc>Kanji<space><C-d>");
        let asking = s.view();
        assert_ne!(preedit(&s), "▼幹事");
        for key in ["y", "n", "<esc>"] {
            assert_eq!(press(&mut s, key), handled(""), "{key}");
            assert_eq!(s.view(), asking, "{key}");
        }
        type_keys(&mut s, "<C-g>");
        assert_eq!(preedit(&s), "▼幹事");
        type_keys(&mut s, "<C-d><enter>");
        assert_eq!(preedit(&s), "▼感じ");
    }
}
