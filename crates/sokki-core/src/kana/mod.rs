pub mod chars;

/// A romaji-to-kana table in macSKK's `kana-rule.conf` format.
#[derive(Clone, Debug)]
pub struct KanaTable {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// Hiragana output with any `<okuri>` marker removed.
    pub hira: String,
    pub kata: String,
    pub hankaku: String,
    /// Romaji left pending after the rule fires, as in `tt,っ,ッ,ｯ,t`.
    pub remain: String,
    /// Byte offset in `hira` where `<okuri>` stood: `gq,が<okuri>い` stores 3.
    pub okuri: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fed<'a> {
    Kana(&'a Rule),
    /// A character that starts no rule, passed through as typed.
    Raw(char),
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KanaRuleError {
    #[error("line {line}: {reason}")]
    Malformed { line: usize, reason: String },
}

impl KanaTable {
    pub fn builtin() -> Self {
        todo!()
    }

    /// Parses a rule file. A `#!use-default` line layers the file over [`KanaTable::builtin`].
    pub fn parse(text: &str) -> Result<Self, KanaRuleError> {
        let _ = text;
        todo!()
    }

    /// Resolves a `<shift>` rule: with `+,<shift>;`, `shift_alias('+')` is `Some(';')`.
    pub fn shift_alias(&self, c: char) -> Option<char> {
        let _ = c;
        todo!()
    }

    /// True when `pending + c` equals or prefixes some rule input.
    pub fn continues(&self, pending: &str, c: char) -> bool {
        let _ = (pending, c);
        todo!()
    }

    /// Feeds one lowercase input character. `pending` holds the unconverted romaji between calls.
    pub fn feed(&self, pending: &mut String, c: char) -> Vec<Fed<'_>> {
        let _ = (pending, c);
        todo!()
    }

    /// Resolves leftover romaji before a commit or conversion: `n` yields `ん`, a dangling `k` is dropped.
    pub fn flush(&self, pending: &mut String) -> Option<&Rule> {
        let _ = pending;
        todo!()
    }
}
