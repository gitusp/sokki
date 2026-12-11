mod state;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use jiff::civil::DateTime;

use crate::config::{Config, ConfigError, Paths};
use crate::convert::{Context, Converter, Files, History};
use crate::dates;
use crate::dict::{SystemDict, UserDict};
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

/// State shared by every session in the process.
pub struct Engine {
    pub config: Config,
    pub kana: KanaTable,
    pub converter: Converter,
    /// The local date and time that the abbrev `today`, `yesterday`, `tomorrow` and `now` list.
    pub now: fn() -> DateTime,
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
    #[error("{path}: {source}")]
    UserDict {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl Engine {
    /// Loads `config.toml`, the kana rule file, `system.dict`, `history.tsv`, and `user-dict`
    /// from XDG paths. `Converter::save` writes the last two back.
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
        let user_dict_path = paths.user_dict();
        let user_dict =
            UserDict::load(&user_dict_path).map_err(|source| EngineError::UserDict {
                path: user_dict_path.clone(),
                source,
            })?;
        let files = Files {
            history: history_path,
            user_dict: user_dict_path,
        };
        Ok(Engine {
            config,
            kana,
            converter: Converter::new(dict, history, user_dict, Some(files)),
            now: dates::local_now,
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

/// Input state for one text field.
pub struct Session {
    engine: Arc<Engine>,
    mode: InputMode,
    state: State,
    context: Context,
}

impl Session {
    pub fn new(engine: Arc<Engine>) -> Self {
        Session {
            engine,
            mode: InputMode::default(),
            state: State::default(),
            context: Context::default(),
        }
    }

    pub fn handle_key(&mut self, ev: KeyEvent) -> Response {
        let state = std::mem::take(&mut self.state);
        let mut step = Step::new(&self.engine, &mut self.mode, &mut self.context);
        self.state = step.key(state, ev);
        step.out
    }

    pub fn view(&self) -> View {
        self.state
            .view(self.mode, &self.engine.config.candidate_labels)
    }

    /// The mode keys go in: while registering a word, the mode the word is typed in.
    pub fn mode(&self) -> InputMode {
        self.state.mode(self.mode)
    }

    /// Switches mode, as from a frontend's mode menu or the JIS kana and eisu keys.
    /// Commits any composition first. While registering a word, it switches the mode the word
    /// is typed in, and the composition there joins the word.
    pub fn set_mode(&mut self, mode: InputMode) -> Response {
        let state = std::mem::take(&mut self.state);
        let mut step = Step::new(&self.engine, &mut self.mode, &mut self.context);
        self.state = step.set_mode(state, mode);
        step.out
    }

    /// Commits whatever is being composed, as when the text field loses focus.
    pub fn flush(&mut self) -> Response {
        let state = std::mem::take(&mut self.state);
        let mut step = Step::new(&self.engine, &mut self.mode, &mut self.context);
        step.flush(state);
        step.out
    }

    /// Forgets the left context. The frontend calls it when the IME becomes active, since the
    /// caret may have moved since the last commit.
    pub fn reset_context(&mut self) {
        self.context.reset();
    }
}
