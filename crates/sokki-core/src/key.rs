#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// The character the keyboard layout produced, so Shift+k arrives as `Char('K')`.
    Char(char),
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
    F(u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    pub key: Key,
    pub mods: Modifiers,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyParseError {
    #[error("unterminated `<` at byte {0}")]
    Unterminated(usize),
    #[error("unknown key name `{0}`")]
    UnknownKey(String),
}

/// Parses the key notation used by tests and `sokki keys`.
///
/// Plain characters stand for themselves. `<name>` names a special key, with optional
/// `S-`, `C-`, `A-`, `M-` (Shift, Ctrl, Alt, Cmd) prefixes: `<space>`, `<enter>`, `<bs>`,
/// `<del>`, `<esc>`, `<tab>`, `<left>`, `<S-right>`, `<C-g>`, `<f7>`, `<lt>` for `<`.
pub fn parse_keys(notation: &str) -> Result<Vec<KeyEvent>, KeyParseError> {
    let _ = notation;
    todo!()
}
