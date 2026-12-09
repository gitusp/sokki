use std::sync::Arc;

use crate::config::{Config, ConfigError, Paths};
use crate::convert::{Context, Converter};
use crate::kana::KanaTable;
use crate::key::KeyEvent;
use crate::view::View;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum InputMode {
    #[default]
    Hiragana,
    Katakana,
    HankakuKatakana,
    /// Keys pass through to the application.
    Ascii,
    ZenkakuAscii,
}

/// State shared by every session in the process: tables, the dictionary, and the learning history.
pub struct Engine {
    pub config: Config,
    pub kana: KanaTable,
    pub converter: Converter,
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("{path}: {source}. Run `sokki dict build` first.")]
    Dict {
        path: std::path::PathBuf,
        source: crate::dict::DictError,
    },
}

impl Engine {
    /// Loads `config.toml`, the kana rule file, `system.dict`, and `history.tsv` from XDG paths.
    pub fn load(paths: &Paths) -> Result<Self, EngineError> {
        let _ = paths;
        todo!()
    }
}

/// What the frontend does after a key: insert `commit`, then let the application see the key
/// when `handled` is false.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub handled: bool,
    pub commit: String,
}

/// Input state for one text field.
pub struct Session {
    engine: Arc<Engine>,
    mode: InputMode,
    context: Context,
}

impl Session {
    pub fn new(engine: Arc<Engine>) -> Self {
        Session {
            engine,
            mode: InputMode::default(),
            context: Context::default(),
        }
    }

    pub fn handle_key(&mut self, ev: KeyEvent) -> Response {
        let _ = (ev, &self.engine);
        todo!()
    }

    pub fn view(&self) -> View {
        todo!()
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    /// Switches mode, as from a frontend's mode menu or the JIS kana and eisu keys.
    /// Commits any composition first.
    pub fn set_mode(&mut self, mode: InputMode) -> Response {
        let _ = mode;
        todo!()
    }

    /// Commits whatever is being composed, as when the text field loses focus.
    pub fn flush(&mut self) -> Response {
        todo!()
    }

    /// Forgets the left context, as after the user moves the caret with the mouse.
    pub fn reset_context(&mut self) {
        self.context.reset();
    }
}
