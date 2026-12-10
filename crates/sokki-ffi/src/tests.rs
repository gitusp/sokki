use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// A data directory holding the mini fixture compiled to `system.dict`, and an empty config dir.
struct Dirs(PathBuf);

impl Dirs {
    fn new(name: &str, with_dict: bool) -> Self {
        let root = std::env::temp_dir().join(format!("sokki-ffi-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(root.join("config")).unwrap();
        if with_dict {
            std::fs::write(root.join("data/system.dict"), mini_dict()).unwrap();
        }
        Dirs(root)
    }

    fn engine(&self) -> Result<SokkiEngine, EngineError> {
        let dir = |d: &str| self.0.join(d).to_string_lossy().into_owned();
        SokkiEngine::with_dirs(dir("config"), dir("data"), dir("cache"))
    }
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mini_dict() -> Vec<u8> {
    let connection: String = include_bytes!("../../sokki-core/testdata/mini/connection.bin")
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]).to_string() + "\n")
        .collect();
    let source = sokki_core::dict::Source {
        id_def: include_str!("../../sokki-core/testdata/mini/id.def").into(),
        connection_single_column: connection,
        dictionaries: vec![include_str!("../../sokki-core/testdata/mini/dictionary.txt").into()],
        segmenter_def: include_str!("../../sokki-core/testdata/mini/segmenter.def").into(),
        boundary_def: include_str!("../../sokki-core/testdata/mini/boundary.def").into(),
        skk_jisyo: include_str!("../../sokki-core/testdata/mini/SKK-JISYO.json").into(),
    };
    let mut bytes = Vec::new();
    sokki_core::dict::build(&source, &mut bytes).unwrap();
    bytes
}

fn key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Modifiers::default(),
    }
}

fn char_key(text: &str) -> KeyEvent {
    key(Key::Char { text: text.into() })
}

/// A client text field with fixed text that counts how often the session reads it.
struct Field {
    around: Option<Surroundings>,
    reads: Arc<AtomicUsize>,
}

impl SurroundingText for Field {
    fn read(&self) -> Option<Surroundings> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.around.clone()
    }
}

fn no_text() -> Box<dyn SurroundingText> {
    Box::new(Field {
        around: None,
        reads: Arc::default(),
    })
}

#[test]
fn the_session_reads_the_client_text_when_a_conversion_starts() {
    let dirs = Dirs::new("surroundings", true);
    let engine = Arc::new(dirs.engine().unwrap());
    let convert = |around: Option<Surroundings>| {
        let reads = Arc::default();
        let field = Field {
            around,
            reads: Arc::clone(&reads),
        };
        let session = SokkiSession::new(Arc::clone(&engine), Box::new(field));
        for c in ["U", "r", "i"] {
            session.handle_key(char_key(c));
        }
        assert_eq!(reads.load(Ordering::Relaxed), 0);
        session.handle_key(key(Key::Space));
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        session.view().preedit[1].text.clone()
    };
    assert_eq!(convert(None), "瓜");
    let before = Surroundings {
        before: "絵を".into(),
        after: String::new(),
    };
    assert_eq!(convert(Some(before)), "売り");
}

#[test]
fn keys_round_trip_to_a_commit() {
    let dirs = Dirs::new("commit", true);
    let session = SokkiSession::new(Arc::new(dirs.engine().unwrap()), no_text());
    for c in ["K", "a", "K"] {
        assert!(session.handle_key(char_key(c)).handled);
    }
    let converting = session.handle_key(char_key("u"));
    assert_eq!(converting.commit, "");
    let view = session.view();
    assert_eq!(view.preedit[0].text, "▼");
    assert_eq!(view.preedit[1].style, SpanStyle::Focused);
    assert_eq!(
        session.handle_key(key(Key::Enter)),
        Response {
            handled: true,
            commit: "書く".into()
        }
    );
    assert!(session.view().preedit.is_empty());
}

#[test]
fn the_candidate_window_reports_its_page() {
    let dirs = Dirs::new("window", true);
    let session = SokkiSession::new(Arc::new(dirs.engine().unwrap()), no_text());
    for c in ["K", "a", "k", "u"] {
        session.handle_key(char_key(c));
    }
    session.handle_key(key(Key::Space));
    session.handle_key(key(Key::Space));
    let list = session
        .view()
        .candidates
        .expect("the second Space opens the window");
    assert!(list.pages >= 1);
    assert!((list.selected as usize) < list.items.len());
}

#[test]
fn modes_cross_the_boundary_both_ways() {
    let dirs = Dirs::new("modes", true);
    let session = SokkiSession::new(Arc::new(dirs.engine().unwrap()), no_text());
    for mode in [
        InputMode::Katakana,
        InputMode::HankakuKatakana,
        InputMode::Ascii,
        InputMode::ZenkakuAscii,
        InputMode::Hiragana,
    ] {
        session.set_mode(mode);
        assert_eq!(session.mode(), mode);
        assert_eq!(session.view().mode, mode);
    }
    session.handle_key(char_key("l"));
    assert_eq!(session.mode(), InputMode::Ascii);
}

#[test]
fn set_mode_commits_the_composition() {
    let dirs = Dirs::new("setmode", true);
    let session = SokkiSession::new(Arc::new(dirs.engine().unwrap()), no_text());
    for c in ["K", "a"] {
        session.handle_key(char_key(c));
    }
    assert_eq!(session.set_mode(InputMode::Ascii).commit, "か");
    assert_eq!(session.flush().commit, "");
}

#[test]
fn a_char_key_must_be_one_scalar_value() {
    let dirs = Dirs::new("scalar", true);
    let session = SokkiSession::new(Arc::new(dirs.engine().unwrap()), no_text());
    for text in ["", "ka", "か\u{3099}"] {
        assert!(!session.handle_key(char_key(text)).handled, "{text:?}");
    }
    assert!(session.view().preedit.is_empty());
}

#[test]
fn a_missing_dictionary_is_a_dictionary_error() {
    let dirs = Dirs::new("nodict", false);
    assert!(matches!(dirs.engine(), Err(EngineError::Dictionary { .. })));
}

#[test]
fn save_history_writes_the_file() {
    let dirs = Dirs::new("history", true);
    let engine = Arc::new(dirs.engine().unwrap());
    let session = SokkiSession::new(Arc::clone(&engine), no_text());
    for c in ["K", "a", "K", "u"] {
        session.handle_key(char_key(c));
    }
    session.handle_key(key(Key::Enter));
    engine.save_history().unwrap();
    let saved = std::fs::read_to_string(dirs.0.join("data/history.tsv")).unwrap();
    assert!(saved.contains("書く"));
}
