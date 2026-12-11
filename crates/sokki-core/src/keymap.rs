use std::collections::{BTreeMap, HashMap, HashSet};

use crate::key::{Key, KeyEvent, KeyParseError, Modifiers, parse_key};

/// The default bindings, in the format of `config.toml`'s `[keymap.<context>]` tables.
/// Each table lists every action its context accepts, with `[]` for one that has no key.
const DEFAULTS: &str = include_str!("keymap.toml");

/// Where a key arrives. Each context binds keys separately.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    /// A kana mode with no `▽` or `▼`.
    Idle,
    Ascii,
    Zenkaku,
    /// A `▽` of kana.
    Composing,
    /// A `▽` of abbrev, which takes characters as typed.
    Abbrev,
    /// `▼`, of kana or of abbrev.
    Converting,
    /// Registering a word, for the keys the input inside the registration does not take.
    Registering,
    /// `▼` asking whether to forget its focused candidate.
    Purging,
}

/// A command a key triggers. `docs/design.md` describes each one per context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    KatakanaToggle,
    HankakuToggle,
    AsciiMode,
    ZenkakuMode,
    HiraganaMode,
    /// Starts an empty `▽`, as SKK's `Q`. In `▽`, commits the reading first.
    StartComposing,
    /// Starts an empty abbrev `▽`, as SKK's `/`.
    StartAbbrev,
    Convert,
    Commit,
    /// Commits `▽` in katakana, or in hiragana from katakana mode.
    CommitOtherKana,
    CommitHankaku,
    /// Commits an abbrev `▽` in full-width ASCII.
    CommitZenkaku,
    CommitThenAscii,
    CommitThenZenkaku,
    DeleteBack,
    Cancel,
    NextCandidate,
    PrevCandidate,
    FocusPrev,
    FocusNext,
    ShrinkSegment,
    ExtendSegment,
    NextPage,
    PrevPage,
    ToHiragana,
    ToKatakana,
    ToHankaku,
    /// Picks the focused segment's katakana, or its hiragana when the katakana is selected.
    ToggleKana,
    BackToComposing,
    /// Starts registering a word for the focused bunsetsu's reading, as SKK does past the last
    /// candidate.
    Register,
    /// Asks to forget the focused candidate: the word the user registered and what sokki
    /// learned, as SKK's `X`.
    Purge,
}

/// `[keymap.<context>]` tables as written: context name, then action name, then keys.
pub type Tables = BTreeMap<String, BTreeMap<String, Vec<String>>>;

/// Which action each key triggers in each context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymap {
    bindings: HashMap<(Context, KeyEvent), Action>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeymapError {
    #[error("[keymap.{context}]: unknown context")]
    UnknownContext { context: String },
    #[error("[keymap.{context}]: unknown action `{action}`")]
    UnknownAction { context: String, action: String },
    #[error("[keymap.{context}]: `{action}` does not apply in this context")]
    InvalidAction { context: String, action: String },
    #[error("[keymap.{context}] {action}: {source}")]
    BadKey {
        context: String,
        action: String,
        source: KeyParseError,
    },
    #[error("[keymap.{context}]: `{key}` is bound to both `{first}` and `{second}`")]
    Conflict {
        context: String,
        key: String,
        first: String,
        second: String,
    },
}

impl Keymap {
    /// Layers `overrides` over the defaults. An entry replaces the default keys of its action
    /// in its context, and `[]` unbinds the action there.
    pub fn with_overrides(overrides: &Tables) -> Result<Self, KeymapError> {
        let mut tables = default_tables();
        for (context, actions) in overrides {
            let accepted = tables
                .get_mut(context)
                .ok_or_else(|| KeymapError::UnknownContext {
                    context: context.clone(),
                })?;
            for (action, keys) in actions {
                let slot = accepted.get_mut(action).ok_or_else(|| {
                    let (context, action) = (context.clone(), action.clone());
                    match parse_name::<Action>(&action) {
                        Some(_) => KeymapError::InvalidAction { context, action },
                        None => KeymapError::UnknownAction { context, action },
                    }
                })?;
                slot.clone_from(keys);
            }
        }
        compile(&tables)
    }

    pub fn action(&self, context: Context, ev: KeyEvent) -> Option<Action> {
        self.bindings.get(&(context, normalize(ev))).copied()
    }
}

impl Default for Keymap {
    fn default() -> Self {
        Self::with_overrides(&Tables::new()).expect("keymap.toml compiles")
    }
}

/// Keys that pick from an open candidate window, one per candidate on a page: 1 to 9
/// distinct printable characters.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "String")]
pub struct CandidateLabels(Vec<char>);

impl CandidateLabels {
    pub fn page_size(&self) -> usize {
        self.0.len()
    }

    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        self.0.iter().copied()
    }
}

impl Default for CandidateLabels {
    fn default() -> Self {
        CandidateLabels("123456789".chars().collect())
    }
}

impl TryFrom<String> for CandidateLabels {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let labels: Vec<char> = text.chars().collect();
        let distinct: HashSet<char> = labels.iter().copied().collect();
        let printable = labels.iter().all(|c| !c.is_control() && !c.is_whitespace());
        if (1..=9).contains(&labels.len()) && distinct.len() == labels.len() && printable {
            Ok(CandidateLabels(labels))
        } else {
            Err(format!(
                "candidate_labels must be 1 to 9 distinct printable characters, not {text:?}"
            ))
        }
    }
}

/// Folds an event into the form that bindings are written in. A character carries Shift in
/// its case, so Shift is dropped, and Ctrl with a letter is the lowercase letter.
pub(crate) fn normalize(ev: KeyEvent) -> KeyEvent {
    match ev.key {
        Key::Char(c) => KeyEvent {
            key: Key::Char(if ev.mods.ctrl {
                c.to_ascii_lowercase()
            } else {
                c
            }),
            mods: Modifiers {
                shift: false,
                ..ev.mods
            },
        },
        _ => ev,
    }
}

fn default_tables() -> Tables {
    #[derive(serde::Deserialize)]
    struct Defaults {
        keymap: Tables,
    }
    toml::from_str::<Defaults>(DEFAULTS)
        .expect("keymap.toml parses")
        .keymap
}

fn compile(tables: &Tables) -> Result<Keymap, KeymapError> {
    let mut bindings = HashMap::new();
    for (context_name, actions) in tables {
        let context = parse_name(context_name).ok_or_else(|| KeymapError::UnknownContext {
            context: context_name.clone(),
        })?;
        let mut owners: HashMap<KeyEvent, &String> = HashMap::new();
        for (action_name, keys) in actions {
            let action = parse_name(action_name).ok_or_else(|| KeymapError::UnknownAction {
                context: context_name.clone(),
                action: action_name.clone(),
            })?;
            for key in keys {
                let ev = parse_key(key).map_err(|source| KeymapError::BadKey {
                    context: context_name.clone(),
                    action: action_name.clone(),
                    source,
                })?;
                let ev = normalize(ev);
                let owner = owners.insert(ev, action_name);
                if let Some(first) = owner.filter(|first| *first != action_name) {
                    return Err(KeymapError::Conflict {
                        context: context_name.clone(),
                        key: key.clone(),
                        first: first.clone(),
                        second: action_name.clone(),
                    });
                }
                bindings.insert((context, ev), action);
            }
        }
    }
    Ok(Keymap { bindings })
}

fn parse_name<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    use serde::de::IntoDeserializer;
    let de: serde::de::value::StrDeserializer<'_, serde::de::value::Error> =
        name.into_deserializer();
    T::deserialize(de).ok()
}
