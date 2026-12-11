use std::path::PathBuf;

use crate::dates::{self, DateFormat};
use crate::keymap::{self, CandidateLabels, Keymap, KeymapError};

/// XDG base directories for sokki. Each variable is honored only when it holds an absolute
/// path, and the fallbacks are the XDG defaults on every OS, macOS included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// `$XDG_CONFIG_HOME/sokki`, falling back to `~/.config/sokki`.
    pub config_dir: PathBuf,
    /// `$XDG_DATA_HOME/sokki`, falling back to `~/.local/share/sokki`.
    pub data_dir: PathBuf,
    /// `$XDG_CACHE_HOME/sokki`, falling back to `~/.cache/sokki`.
    pub cache_dir: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("neither the XDG variable nor HOME is set")]
    NoHome,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    Toml {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{path}: {source}")]
    KanaRule {
        path: PathBuf,
        source: crate::kana::KanaRuleError,
    },
    #[error("{path}: {source}")]
    Keymap {
        path: PathBuf,
        source: Box<KeymapError>,
    },
}

impl Paths {
    pub fn from_env() -> Result<Self, ConfigError> {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Self::resolve(var("HOME"), var)
    }

    fn resolve(
        home: Option<PathBuf>,
        var: impl Fn(&str) -> Option<PathBuf>,
    ) -> Result<Self, ConfigError> {
        let base = |name: &str, fallback: &str| {
            var(name)
                .filter(|p| p.is_absolute())
                .or_else(|| home.as_ref().map(|h| h.join(fallback)))
                .map(|p| p.join("sokki"))
                .ok_or(ConfigError::NoHome)
        };
        Ok(Paths {
            config_dir: base("XDG_CONFIG_HOME", ".config")?,
            data_dir: base("XDG_DATA_HOME", ".local/share")?,
            cache_dir: base("XDG_CACHE_HOME", ".cache")?,
        })
    }

    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    pub fn system_dict(&self) -> PathBuf {
        self.data_dir.join("system.dict")
    }

    pub fn history_file(&self) -> PathBuf {
        self.data_dir.join("history.tsv")
    }

    pub fn user_dict(&self) -> PathBuf {
        self.data_dir.join("user-dict")
    }
}

/// Settings from `config.toml`, with defaults for what the file leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// File name of a kana rule file in the config directory, `kana-rule.conf` by default.
    /// The built-in table is used when the file does not exist.
    pub kana_rule: String,
    /// Keys that pick from the candidate window, `123456789` by default. Their count is the
    /// number of candidates on a page.
    pub candidate_labels: CandidateLabels,
    /// Characters that convert the kana `▽` as soon as the kana table puts one at the end of
    /// the reading with some reading before it, as `、` or `。`. The character follows the
    /// conversion and is not part of the reading. Empty by default, which turns this off.
    pub convert_triggers: String,
    /// Patterns for the date that the abbrev `today`, `yesterday` and `tomorrow` list first.
    /// `%Y-%m-%d`, `%Y/%m/%d` and `%Y年%-m月%-d日(%a)` by default. Empty turns them off.
    pub date_formats: Vec<DateFormat>,
    /// Patterns for the time that the abbrev `now` lists first. `%H:%M` and `%-H時%-M分` by
    /// default. Empty turns it off.
    pub time_formats: Vec<DateFormat>,
    /// The bindings in `keymap.toml` with the file's `[keymap.<context>]` tables over them.
    pub keymap: Keymap,
}

/// `config.toml` as written. Every field is optional.
#[derive(serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ConfigFile {
    kana_rule: String,
    candidate_labels: CandidateLabels,
    convert_triggers: String,
    date_formats: Vec<DateFormat>,
    time_formats: Vec<DateFormat>,
    keymap: keymap::Tables,
}

impl Default for ConfigFile {
    fn default() -> Self {
        ConfigFile {
            kana_rule: "kana-rule.conf".into(),
            candidate_labels: CandidateLabels::default(),
            convert_triggers: String::new(),
            date_formats: dates::default_date_formats(),
            time_formats: dates::default_time_formats(),
            keymap: keymap::Tables::new(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let file = ConfigFile::default();
        Config {
            kana_rule: file.kana_rule,
            candidate_labels: file.candidate_labels,
            convert_triggers: file.convert_triggers,
            date_formats: file.date_formats,
            time_formats: file.time_formats,
            keymap: Keymap::default(),
        }
    }
}

impl Config {
    /// Reads `config.toml`, or returns the defaults when it does not exist.
    pub fn load(paths: &Paths) -> Result<Self, ConfigError> {
        let path = paths.config_file();
        match read_optional(&path)? {
            None => Ok(Config::default()),
            Some(text) => Config::parse(&text, path),
        }
    }

    /// Parses the text of `config.toml`. `path` names the file in errors.
    pub(crate) fn parse(text: &str, path: PathBuf) -> Result<Self, ConfigError> {
        let file: ConfigFile = match toml::from_str(text) {
            Ok(file) => file,
            Err(source) => return Err(ConfigError::Toml { path, source }),
        };
        let keymap =
            Keymap::with_overrides(&file.keymap).map_err(|source| ConfigError::Keymap {
                path,
                source: Box::new(source),
            })?;
        Ok(Config {
            kana_rule: file.kana_rule,
            candidate_labels: file.candidate_labels,
            convert_triggers: file.convert_triggers,
            date_formats: file.date_formats,
            time_formats: file.time_formats,
            keymap,
        })
    }

    /// Reads the kana rule file named by `kana_rule`, or the built-in table when it does not exist.
    pub fn load_kana_table(&self, paths: &Paths) -> Result<crate::KanaTable, ConfigError> {
        let path = paths.config_dir.join(&self.kana_rule);
        match read_optional(&path)? {
            None => Ok(crate::KanaTable::builtin()),
            Some(text) => crate::KanaTable::parse(&text)
                .map_err(|source| ConfigError::KanaRule { path, source }),
        }
    }
}

fn read_optional(path: &std::path::Path) -> Result<Option<String>, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ConfigError::Io {
            path: path.to_path_buf(),
            source,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key::KeyParseError;

    #[test]
    fn xdg_variables_win_only_when_absolute() {
        let paths = Paths::resolve(Some("/home/u".into()), |name| match name {
            "XDG_CONFIG_HOME" => Some("/xdg/config".into()),
            "XDG_DATA_HOME" => Some("relative/data".into()),
            _ => None,
        })
        .unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/xdg/config/sokki"));
        assert_eq!(paths.data_dir, PathBuf::from("/home/u/.local/share/sokki"));
        assert_eq!(paths.cache_dir, PathBuf::from("/home/u/.cache/sokki"));
    }

    fn config_dir_with(name: &str, files: &[(&str, &str)]) -> Paths {
        let root = std::env::temp_dir().join(format!("sokki-config-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for (file, text) in files {
            std::fs::write(root.join(file), text).unwrap();
        }
        Paths {
            config_dir: root.clone(),
            data_dir: root.clone(),
            cache_dir: root,
        }
    }

    #[test]
    fn missing_files_mean_defaults() {
        let paths = config_dir_with("missing", &[]);
        let config = Config::load(&paths).unwrap();
        assert_eq!(config, Config::default());
        let table = config.load_kana_table(&paths).unwrap();
        assert_eq!(table.get("ka").unwrap().hira, "か");
    }

    #[test]
    fn config_file_overrides_some_fields() {
        let paths = config_dir_with(
            "partial",
            &[
                ("config.toml", "kana_rule = \"azik.conf\"\n"),
                ("azik.conf", "ka,カ\n"),
            ],
        );
        let config = Config::load(&paths).unwrap();
        assert_eq!(config.kana_rule, "azik.conf");
        assert_eq!(config.candidate_labels, CandidateLabels::default());
        let table = config.load_kana_table(&paths).unwrap();
        assert_eq!(table.get("ka").unwrap().hira, "カ");
        assert!(table.get("ki").is_none());
    }

    #[test]
    fn convert_triggers_are_off_unless_the_file_names_them() {
        assert_eq!(Config::default().convert_triggers, "");
        let paths = config_dir_with(
            "triggers",
            &[("config.toml", "convert_triggers = \"、。\"\n")],
        );
        assert_eq!(Config::load(&paths).unwrap().convert_triggers, "、。");
    }

    #[test]
    fn bad_config_files_are_errors() {
        let unknown = config_dir_with("unknown", &[("config.toml", "colour = 1\n")]);
        assert!(matches!(
            Config::load(&unknown),
            Err(ConfigError::Toml { .. })
        ));
        for (name, labels) in [
            ("none", ""),
            ("ten", "1234567890"),
            ("twice", "aba"),
            ("blank", "a b"),
        ] {
            let paths = config_dir_with(
                name,
                &[("config.toml", &format!("candidate_labels = {labels:?}\n"))],
            );
            assert!(
                matches!(Config::load(&paths), Err(ConfigError::Toml { .. })),
                "{labels:?}"
            );
        }
        let five = config_dir_with("five", &[("config.toml", "candidate_labels = \"asdfg\"\n")]);
        assert_eq!(Config::load(&five).unwrap().candidate_labels.page_size(), 5);
    }

    #[test]
    fn date_and_time_formats_default_to_iso_slashes_and_japanese() {
        let written = "date_formats = [\"%Y-%m-%d\", \"%Y/%m/%d\", \"%Y年%-m月%-d日(%a)\"]\n\
                       time_formats = [\"%H:%M\", \"%-H時%-M分\"]\n";
        let config = Config::parse(written, "config.toml".into()).unwrap();
        assert_eq!(config, Config::default());
    }

    #[test]
    fn a_format_that_cannot_render_a_local_date_and_time_is_an_error() {
        for (key, pattern) in [
            ("date_formats", "%Y-%m-%d %z"),
            ("date_formats", "%K"),
            ("date_formats", "%Y%"),
            ("time_formats", "%H:%M %Z"),
            ("time_formats", "%s"),
        ] {
            let text = format!("{key} = [\"%Y\", {pattern:?}]\n");
            match Config::parse(&text, "config.toml".into()) {
                Err(e @ ConfigError::Toml { .. }) => {
                    assert!(e.to_string().contains(pattern), "{e}")
                }
                other => panic!("{pattern}: expected a TOML error, got {other:?}"),
            }
        }
    }

    fn keymap_error(name: &str, config: &str) -> KeymapError {
        let paths = config_dir_with(name, &[("config.toml", config)]);
        match Config::load(&paths) {
            Err(ConfigError::Keymap { path, source }) => {
                assert_eq!(path, paths.config_file());
                *source
            }
            other => panic!("expected a keymap error, got {other:?}"),
        }
    }

    #[test]
    fn keymap_entries_must_name_a_context_and_an_action_it_accepts() {
        assert_eq!(
            keymap_error("context", "[keymap.visual]\ncommit = [\"enter\"]\n"),
            KeymapError::UnknownContext {
                context: "visual".into()
            }
        );
        assert_eq!(
            keymap_error("action", "[keymap.idle]\nlaunch = [\"q\"]\n"),
            KeymapError::UnknownAction {
                context: "idle".into(),
                action: "launch".into()
            }
        );
        assert_eq!(
            keymap_error("invalid", "[keymap.ascii]\nconvert = [\"space\"]\n"),
            KeymapError::InvalidAction {
                context: "ascii".into(),
                action: "convert".into()
            }
        );
    }

    #[test]
    fn registering_has_its_own_keys() {
        use crate::key::parse_key;
        use crate::keymap::{Action, Context};
        let keymap = Keymap::default();
        let action = |context, key| keymap.action(context, parse_key(key).unwrap());
        assert_eq!(action(Context::Converting, "C-r"), Some(Action::Register));
        assert_eq!(action(Context::Registering, "enter"), Some(Action::Commit));
        assert_eq!(action(Context::Registering, "C-g"), Some(Action::Cancel));
        assert_eq!(action(Context::Registering, "bs"), Some(Action::DeleteBack));
        assert_eq!(action(Context::Registering, "space"), None);
        assert_eq!(
            keymap_error(
                "registering",
                "[keymap.registering]\nregister = [\"C-r\"]\n"
            ),
            KeymapError::InvalidAction {
                context: "registering".into(),
                action: "register".into()
            }
        );
        let moved = config_dir_with(
            "registering-moved",
            &[("config.toml", "[keymap.registering]\ncommit = [\"C-j\"]\n")],
        );
        let keymap = Config::load(&moved).unwrap().keymap;
        let ctrl_j = parse_key("C-j").unwrap();
        assert_eq!(
            keymap.action(Context::Registering, ctrl_j),
            Some(Action::Commit)
        );
    }

    #[test]
    fn purging_has_its_own_keys() {
        use crate::key::parse_key;
        use crate::keymap::{Action, Context};
        let keymap = Keymap::default();
        let action = |context, key| keymap.action(context, parse_key(key).unwrap());
        assert_eq!(action(Context::Converting, "X"), Some(Action::Purge));
        assert_eq!(
            action(Context::Converting, "x"),
            Some(Action::PrevCandidate)
        );
        assert_eq!(action(Context::Purging, "y"), Some(Action::Commit));
        for key in ["n", "esc", "C-g"] {
            assert_eq!(action(Context::Purging, key), Some(Action::Cancel), "{key}");
        }
        assert_eq!(action(Context::Purging, "enter"), None);
        assert_eq!(action(Context::Purging, "X"), None);
        assert_eq!(
            keymap_error("purging", "[keymap.purging]\npurge = [\"X\"]\n"),
            KeymapError::InvalidAction {
                context: "purging".into(),
                action: "purge".into()
            }
        );
        let moved = config_dir_with(
            "purging-moved",
            &[(
                "config.toml",
                "[keymap.converting]\npurge = [\"C-d\"]\n\
                 [keymap.purging]\ncommit = [\"enter\"]\ncancel = [\"C-g\"]\n",
            )],
        );
        let keymap = Config::load(&moved).unwrap().keymap;
        let action = |context, key| keymap.action(context, parse_key(key).unwrap());
        assert_eq!(action(Context::Converting, "C-d"), Some(Action::Purge));
        assert_eq!(action(Context::Converting, "X"), None);
        assert_eq!(action(Context::Purging, "enter"), Some(Action::Commit));
        assert_eq!(action(Context::Purging, "C-g"), Some(Action::Cancel));
        assert_eq!(action(Context::Purging, "y"), None);
        assert_eq!(action(Context::Purging, "n"), None);
    }

    #[test]
    fn keymap_keys_must_parse() {
        assert_eq!(
            keymap_error("key", "[keymap.converting]\nnext_candidate = [\"hyper\"]\n"),
            KeymapError::BadKey {
                context: "converting".into(),
                action: "next_candidate".into(),
                source: KeyParseError::UnknownKey("hyper".into()),
            }
        );
        assert_eq!(
            keymap_error(
                "shifted",
                "[keymap.converting]\nnext_candidate = [\"S-n\"]\n"
            ),
            KeymapError::BadKey {
                context: "converting".into(),
                action: "next_candidate".into(),
                source: KeyParseError::ShiftedChar("S-n".into()),
            }
        );
    }

    #[test]
    fn a_key_bound_to_two_actions_in_one_context_is_an_error() {
        assert_eq!(
            keymap_error("conflict", "[keymap.converting]\ncommit = [\"space\"]\n"),
            KeymapError::Conflict {
                context: "converting".into(),
                key: "space".into(),
                first: "commit".into(),
                second: "next_candidate".into(),
            }
        );
        let moved = config_dir_with(
            "moved",
            &[(
                "config.toml",
                "[keymap.converting]\ncommit = [\"space\"]\nnext_candidate = [\"C-n\"]\n",
            )],
        );
        assert!(Config::load(&moved).is_ok());
    }

    #[test]
    fn bad_kana_rules_are_errors() {
        let paths = config_dir_with("badrule", &[("kana-rule.conf", "ka\n")]);
        let err = Config::default().load_kana_table(&paths).unwrap_err();
        assert!(matches!(err, ConfigError::KanaRule { .. }));
    }

    #[test]
    fn no_home_and_no_variable_is_an_error() {
        assert!(matches!(
            Paths::resolve(None, |_| None),
            Err(ConfigError::NoHome)
        ));
    }
}
