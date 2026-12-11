//! UniFFI bindings to sokki-core for frontends written in other languages, such as the macOS
//! input method in Swift. The types here mirror the core's so that transport concerns (strings
//! for chars, `u32` for `usize`, flat errors) stay out of sokki-core.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sokki_core::Paths;
use sokki_core::config::ConfigError;

uniffi::setup_scaffolding!();

#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// The character the keyboard layout produced, as one Unicode scalar value.
    Char {
        text: String,
    },
    Space,
    Enter,
    Backspace,
    Delete,
    Escape,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    F {
        number: u8,
    },
}

#[derive(uniffi::Record, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub mods: Modifiers,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    Hiragana,
    Katakana,
    HankakuKatakana,
    Ascii,
    ZenkakuAscii,
}

/// What the frontend does after a key: insert `commit`, then let the application see the key
/// when `handled` is false.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub handled: bool,
    pub commit: String,
}

/// Everything a frontend draws for a session, the core's `View`.
#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub mode: InputMode,
    /// Marked text, markers such as `▽` and `▼` included. Empty when nothing is being composed.
    pub preedit: Vec<PreeditSpan>,
    /// Caret position in Unicode scalar values from the start of the preedit.
    pub cursor: u32,
    pub candidates: Option<CandidateList>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct PreeditSpan {
    pub text: String,
    pub style: SpanStyle,
}

#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanStyle {
    Input,
    Converted,
    Focused,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq, Eq)]
pub struct CandidateList {
    pub items: Vec<String>,
    /// The key that picks each of `items`, from `candidate_labels` in the config.
    pub labels: Vec<String>,
    /// Index into `items` of the selected candidate.
    pub selected: u32,
    pub page: u32,
    pub pages: u32,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum EngineError {
    /// The XDG environment, `config.toml`, or the kana rule file is unusable.
    #[error("{message}")]
    Config { message: String },
    /// `system.dict` is missing or unreadable. `sokki dict build` writes it.
    #[error("{message}")]
    Dictionary { message: String },
    /// `history.tsv` or `user-dict` could not be read or written.
    #[error("{message}")]
    UserData { message: String },
}

/// The dictionaries, tables, and learning history, shared by every session in the process.
#[derive(uniffi::Object)]
pub struct SokkiEngine(Arc<sokki_core::Engine>);

#[uniffi::export]
impl SokkiEngine {
    /// Loads from the XDG paths, as the `sokki` command does.
    #[uniffi::constructor]
    pub fn new() -> Result<Self, EngineError> {
        let paths = Paths::from_env().map_err(config_error)?;
        Self::load(&paths)
    }

    /// Loads from explicit directories instead of the XDG ones, for tests. Only
    /// `sokki dict build` uses the cache directory, so none is given.
    #[uniffi::constructor]
    pub fn with_dirs(config_dir: String, data_dir: String) -> Result<Self, EngineError> {
        Self::load(&Paths {
            config_dir: config_dir.into(),
            data_dir: data_dir.into(),
            cache_dir: Default::default(),
        })
    }

    /// Writes the learning history to `history.tsv`, and the user dictionary to `user-dict`
    /// when a registration or a forgetting changed it. Each file it writes gets this engine's
    /// changes on top of what is on disk now, so a save keeps what another process saved.
    pub fn save(&self) -> Result<(), EngineError> {
        self.0.converter.save().map_err(|e| EngineError::UserData {
            message: format!("saving: {e}"),
        })
    }
}

impl SokkiEngine {
    fn load(paths: &Paths) -> Result<Self, EngineError> {
        use sokki_core::session::EngineError as E;
        let engine = sokki_core::Engine::load(paths).map_err(|e| match e {
            E::Config(e) => config_error(e),
            E::Dict { .. } => EngineError::Dictionary {
                message: e.to_string(),
            },
            E::UserData { .. } => EngineError::UserData {
                message: e.to_string(),
            },
        })?;
        Ok(SokkiEngine(Arc::new(engine)))
    }
}

fn config_error(e: ConfigError) -> EngineError {
    EngineError::Config {
        message: e.to_string(),
    }
}

/// Input state for one text field.
#[derive(uniffi::Object)]
pub struct SokkiSession(Mutex<sokki_core::Session>);

#[uniffi::export]
impl SokkiSession {
    #[uniffi::constructor]
    pub fn new(engine: Arc<SokkiEngine>) -> Self {
        SokkiSession(Mutex::new(sokki_core::Session::new(Arc::clone(&engine.0))))
    }

    /// Feeds one key. A `Char` that is not exactly one Unicode scalar value is not handled.
    pub fn handle_key(&self, event: KeyEvent) -> Response {
        match core_key_event(event) {
            Some(ev) => self.session().handle_key(ev).into(),
            None => Response {
                handled: false,
                commit: String::new(),
            },
        }
    }

    pub fn view(&self) -> Snapshot {
        self.session().view().into()
    }

    pub fn mode(&self) -> InputMode {
        self.session().mode().into()
    }

    /// Commits any composition, then switches mode.
    pub fn set_mode(&self, mode: InputMode) -> Response {
        self.session().set_mode(mode.into()).into()
    }

    /// Commits whatever is being composed, as when the text field loses focus.
    pub fn flush(&self) -> Response {
        self.session().flush().into()
    }

    /// Forgets the left context. Call it when the IME becomes active.
    pub fn reset_context(&self) {
        self.session().reset_context()
    }
}

impl SokkiSession {
    fn session(&self) -> MutexGuard<'_, sokki_core::Session> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn core_key_event(event: KeyEvent) -> Option<sokki_core::KeyEvent> {
    use sokki_core::Key as K;
    let key = match event.key {
        Key::Char { text } => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => K::Char(c),
                _ => return None,
            }
        }
        Key::Space => K::Space,
        Key::Enter => K::Enter,
        Key::Backspace => K::Backspace,
        Key::Delete => K::Delete,
        Key::Escape => K::Escape,
        Key::Tab => K::Tab,
        Key::Left => K::Left,
        Key::Right => K::Right,
        Key::Up => K::Up,
        Key::Down => K::Down,
        Key::Home => K::Home,
        Key::End => K::End,
        Key::PageUp => K::PageUp,
        Key::PageDown => K::PageDown,
        Key::F { number } => K::F(number),
    };
    let Modifiers {
        shift,
        ctrl,
        alt,
        cmd,
    } = event.mods;
    Some(sokki_core::KeyEvent {
        key,
        mods: sokki_core::Modifiers {
            shift,
            ctrl,
            alt,
            cmd,
        },
    })
}

impl From<sokki_core::InputMode> for InputMode {
    fn from(mode: sokki_core::InputMode) -> Self {
        use sokki_core::InputMode as M;
        match mode {
            M::Hiragana => InputMode::Hiragana,
            M::Katakana => InputMode::Katakana,
            M::HankakuKatakana => InputMode::HankakuKatakana,
            M::Ascii => InputMode::Ascii,
            M::ZenkakuAscii => InputMode::ZenkakuAscii,
        }
    }
}

impl From<InputMode> for sokki_core::InputMode {
    fn from(mode: InputMode) -> Self {
        use sokki_core::InputMode as M;
        match mode {
            InputMode::Hiragana => M::Hiragana,
            InputMode::Katakana => M::Katakana,
            InputMode::HankakuKatakana => M::HankakuKatakana,
            InputMode::Ascii => M::Ascii,
            InputMode::ZenkakuAscii => M::ZenkakuAscii,
        }
    }
}

impl From<sokki_core::Response> for Response {
    fn from(r: sokki_core::Response) -> Self {
        Response {
            handled: r.handled,
            commit: r.commit,
        }
    }
}

impl From<sokki_core::View> for Snapshot {
    fn from(view: sokki_core::View) -> Self {
        Snapshot {
            mode: view.mode.into(),
            preedit: view.preedit.into_iter().map(Into::into).collect(),
            cursor: view.cursor as u32,
            candidates: view.candidates.map(Into::into),
        }
    }
}

impl From<sokki_core::PreeditSpan> for PreeditSpan {
    fn from(span: sokki_core::PreeditSpan) -> Self {
        use sokki_core::SpanStyle as S;
        PreeditSpan {
            text: span.text,
            style: match span.style {
                S::Input => SpanStyle::Input,
                S::Converted => SpanStyle::Converted,
                S::Focused => SpanStyle::Focused,
            },
        }
    }
}

impl From<sokki_core::CandidateList> for CandidateList {
    fn from(list: sokki_core::CandidateList) -> Self {
        CandidateList {
            items: list.items,
            labels: list.labels,
            selected: list.selected as u32,
            page: list.page as u32,
            pages: list.pages as u32,
        }
    }
}

#[cfg(test)]
mod tests;
