mod state;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use crate::config::{Config, ConfigError, Paths};
use crate::convert::{Converter, History};
use crate::dict::SystemDict;
use crate::kana::KanaTable;
use crate::key::KeyEvent;
use crate::view::View;

use state::{State, Step};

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
    #[error("{path}: {source}. {}", .source.remedy())]
    Dict {
        path: PathBuf,
        source: crate::dict::DictError,
    },
    #[error("{path}: {source}")]
    History {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl Engine {
    /// Loads `config.toml`, the kana rule file, `system.dict`, and `history.tsv` from XDG paths.
    pub fn load(paths: &Paths) -> Result<Self, EngineError> {
        let config = Config::load(paths)?;
        let kana = config.load_kana_table(paths)?;
        let dict_path = paths.system_dict();
        let dict = SystemDict::open(&dict_path).map_err(|source| EngineError::Dict {
            path: dict_path,
            source,
        })?;
        let history_path = paths.history_file();
        let history = History::load(&history_path).map_err(|source| EngineError::History {
            path: history_path.clone(),
            source,
        })?;
        Ok(Engine {
            config,
            kana,
            converter: Converter::new(dict, history, Some(history_path)),
        })
    }
}

/// What the frontend does after a key: insert `commit`, then let the application see the key
/// when `handled` is false.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub handled: bool,
    pub commit: String,
}

/// The client's text around the preedit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Surroundings {
    /// Text up to the start of the preedit.
    pub before: String,
    /// Text from the end of the preedit.
    pub after: String,
}

/// The text field a session types into, as the frontend reads it from the client.
pub trait SurroundingText: Send {
    /// The text around the preedit, the preedit itself left out. `None` when the client does
    /// not give its text, which converts like an empty text field.
    ///
    /// The session calls this when a conversion starts, as ▽ turns into ▼. Resizing bunsetsu
    /// and moving the focus within that ▼ keep what it returned.
    fn read(&self) -> Option<Surroundings>;
}

impl<F: Fn() -> Option<Surroundings> + Send> SurroundingText for F {
    fn read(&self) -> Option<Surroundings> {
        self()
    }
}

/// Input state for one text field.
pub struct Session {
    engine: Arc<Engine>,
    text: Box<dyn SurroundingText>,
    mode: InputMode,
    state: State,
}

impl Session {
    pub fn new(engine: Arc<Engine>, text: Box<dyn SurroundingText>) -> Self {
        Session {
            engine,
            text,
            mode: InputMode::default(),
            state: State::default(),
        }
    }

    pub fn handle_key(&mut self, ev: KeyEvent) -> Response {
        let state = std::mem::take(&mut self.state);
        let mut step = Step::new(&self.engine, &*self.text, &mut self.mode);
        self.state = step.key(state, ev);
        step.out
    }

    pub fn view(&self) -> View {
        self.state
            .view(self.mode, &self.engine.config.candidate_labels)
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    /// Switches mode, as from a frontend's mode menu or the JIS kana and eisu keys.
    /// Commits any composition first.
    pub fn set_mode(&mut self, mode: InputMode) -> Response {
        let response = self.flush();
        self.mode = mode;
        response
    }

    /// Commits whatever is being composed, as when the text field loses focus.
    pub fn flush(&mut self) -> Response {
        let state = std::mem::take(&mut self.state);
        let mut step = Step::new(&self.engine, &*self.text, &mut self.mode);
        step.flush(state);
        step.out
    }
}
