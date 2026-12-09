use std::path::PathBuf;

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
}

/// `config.toml`. Every field is optional in the file.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// File name of a kana rule file in the config directory, `kana-rule.conf` by default.
    /// The built-in table is used when the file does not exist.
    pub kana_rule: String,
    /// Candidates shown per page in the candidate window, 1 to 9 so that a digit picks each.
    #[serde(deserialize_with = "page_size")]
    pub page_size: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            kana_rule: "kana-rule.conf".into(),
            page_size: 9,
        }
    }
}

impl Config {
    /// Reads `config.toml`, or returns the defaults when it does not exist.
    pub fn load(paths: &Paths) -> Result<Self, ConfigError> {
        let path = paths.config_file();
        match read_optional(&path)? {
            None => Ok(Config::default()),
            Some(text) => {
                toml::from_str(&text).map_err(|source| ConfigError::Toml { path, source })
            }
        }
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

fn page_size<'de, D: serde::Deserializer<'de>>(de: D) -> Result<usize, D::Error> {
    let n = <usize as serde::Deserialize>::deserialize(de)?;
    if (1..=9).contains(&n) {
        Ok(n)
    } else {
        Err(serde::de::Error::custom("page_size must be 1 to 9"))
    }
}

/// Reads a file, treating a missing file as `None`.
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

    /// Paths whose config directory is a fresh temporary directory holding `files`.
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
        assert_eq!(config.page_size, 9);
        let table = config.load_kana_table(&paths).unwrap();
        assert_eq!(table.get("ka").unwrap().hira, "カ");
        assert!(table.get("ki").is_none());
    }

    #[test]
    fn bad_config_files_are_errors() {
        let unknown = config_dir_with("unknown", &[("config.toml", "colour = 1\n")]);
        assert!(matches!(
            Config::load(&unknown),
            Err(ConfigError::Toml { .. })
        ));
        let zero = config_dir_with("zero", &[("config.toml", "page_size = 0\n")]);
        assert!(matches!(Config::load(&zero), Err(ConfigError::Toml { .. })));
        let ten = config_dir_with("ten", &[("config.toml", "page_size = 10\n")]);
        assert!(matches!(Config::load(&ten), Err(ConfigError::Toml { .. })));
        let five = config_dir_with("five", &[("config.toml", "page_size = 5\n")]);
        assert_eq!(Config::load(&five).unwrap().page_size, 5);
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
