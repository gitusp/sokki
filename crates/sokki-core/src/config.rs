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
    /// Candidates shown per page in the candidate window.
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
        let _ = paths;
        todo!()
    }

    /// Reads the kana rule file named by `kana_rule`, or the built-in table when it does not exist.
    pub fn load_kana_table(&self, paths: &Paths) -> Result<crate::KanaTable, ConfigError> {
        let _ = paths;
        todo!()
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

    #[test]
    fn no_home_and_no_variable_is_an_error() {
        assert!(matches!(
            Paths::resolve(None, |_| None),
            Err(ConfigError::NoHome)
        ));
    }
}
