use std::fmt;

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

impl From<Key> for KeyEvent {
    fn from(key: Key) -> Self {
        KeyEvent {
            key,
            mods: Modifiers::default(),
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyParseError {
    #[error("unterminated `<` at byte {0}")]
    Unterminated(usize),
    #[error("unknown key name `{0}`")]
    UnknownKey(String),
    #[error("`{0}`: a character carries Shift in its case, so write the shifted character")]
    ShiftedChar(String),
}

const NAMES: &[(&str, Key)] = &[
    ("space", Key::Space),
    ("enter", Key::Enter),
    ("bs", Key::Backspace),
    ("del", Key::Delete),
    ("esc", Key::Escape),
    ("tab", Key::Tab),
    ("left", Key::Left),
    ("right", Key::Right),
    ("up", Key::Up),
    ("down", Key::Down),
    ("home", Key::Home),
    ("end", Key::End),
    ("pageup", Key::PageUp),
    ("pagedown", Key::PageDown),
    ("lt", Key::Char('<')),
];

/// Parses the key notation used by tests and `sokki keys`.
///
/// Plain characters stand for themselves, and a literal space is the Space key. `<name>` names
/// a special key, with optional `S-`, `C-`, `A-`, `M-` (Shift, Ctrl, Alt, Cmd) prefixes:
/// `<space>`, `<enter>`, `<bs>`, `<del>`, `<esc>`, `<tab>`, `<left>`, `<S-right>`, `<C-g>`,
/// `<f7>`, `<lt>` for `<`.
pub fn parse_keys(notation: &str) -> Result<Vec<KeyEvent>, KeyParseError> {
    let mut keys = Vec::new();
    let mut offset = 0;
    while let Some(c) = notation[offset..].chars().next() {
        if c == '<' {
            let len = notation[offset..]
                .find('>')
                .ok_or(KeyParseError::Unterminated(offset))?;
            keys.push(parse_named(&notation[offset + 1..offset + len])?);
            offset += len + 1;
        } else {
            keys.push(KeyEvent::from(if c == ' ' {
                Key::Space
            } else {
                Key::Char(c)
            }));
            offset += c.len_utf8();
        }
    }
    Ok(keys)
}

/// Parses one key as config files write it: the inside of a [`parse_keys`] `<name>`, as in
/// `space`, `C-g`, `S-left`, `f7`, `q`, `lt`. `S-` on a character is an error, because
/// Shift+q arrives as `Q`.
pub fn parse_key(name: &str) -> Result<KeyEvent, KeyParseError> {
    let ev = parse_named(name)?;
    match ev.key {
        Key::Char(_) if ev.mods.shift => Err(KeyParseError::ShiftedChar(name.to_string())),
        _ => Ok(ev),
    }
}

fn parse_named(name: &str) -> Result<KeyEvent, KeyParseError> {
    let mut mods = Modifiers::default();
    let mut base = name;
    while let Some(rest) = strip_modifier(base, &mut mods) {
        base = rest;
    }
    let mut chars = base.chars();
    let key = match (chars.next(), chars.next()) {
        (Some(c), None) => Key::Char(c),
        _ => named_key(&base.to_ascii_lowercase())
            .ok_or_else(|| KeyParseError::UnknownKey(name.to_string()))?,
    };
    Ok(KeyEvent { key, mods })
}

fn strip_modifier<'a>(name: &'a str, mods: &mut Modifiers) -> Option<&'a str> {
    let (prefix, rest) = name.split_at_checked(2)?;
    let flag = match prefix {
        "S-" => &mut mods.shift,
        "C-" => &mut mods.ctrl,
        "A-" => &mut mods.alt,
        "M-" => &mut mods.cmd,
        _ => return None,
    };
    if rest.is_empty() {
        return None;
    }
    *flag = true;
    Some(rest)
}

fn named_key(name: &str) -> Option<Key> {
    if let Some((_, key)) = NAMES.iter().find(|(n, _)| *n == name) {
        return Some(*key);
    }
    let n: u8 = name.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then_some(Key::F(n))
}

/// Writes the event back in [`parse_keys`] notation.
impl fmt::Display for KeyEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.key {
            Key::Char('<') => "lt".to_string(),
            Key::Char(c) => c.to_string(),
            Key::F(n) => format!("f{n}"),
            key => NAMES
                .iter()
                .find(|(_, k)| *k == key)
                .map(|(n, _)| n.to_string())
                .unwrap_or_default(),
        };
        let m = self.mods;
        let prefix: String = [
            (m.shift, "S-"),
            (m.ctrl, "C-"),
            (m.alt, "A-"),
            (m.cmd, "M-"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, p)| *p)
        .collect();
        match self.key {
            Key::Char(c) if prefix.is_empty() && c != '<' => write!(f, "{c}"),
            _ => write!(f, "<{prefix}{name}>"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(key: Key, f: impl FnOnce(&mut Modifiers)) -> KeyEvent {
        let mut mods = Modifiers::default();
        f(&mut mods);
        KeyEvent { key, mods }
    }

    #[test]
    fn plain_characters_stand_for_themselves() {
        assert_eq!(
            parse_keys("Ka ").unwrap(),
            vec![
                Key::Char('K').into(),
                Key::Char('a').into(),
                Key::Space.into()
            ]
        );
    }

    #[test]
    fn named_keys_take_modifier_prefixes() {
        assert_eq!(
            parse_keys("<enter><S-right><C-g><f7><lt><C-S-left><Space>").unwrap(),
            vec![
                Key::Enter.into(),
                ev(Key::Right, |m| m.shift = true),
                ev(Key::Char('g'), |m| m.ctrl = true),
                Key::F(7).into(),
                Key::Char('<').into(),
                ev(Key::Left, |m| {
                    m.ctrl = true;
                    m.shift = true
                }),
                Key::Space.into(),
            ]
        );
    }

    #[test]
    fn a_dash_after_a_prefix_is_the_key() {
        assert_eq!(
            parse_keys("<C-->").unwrap(),
            vec![ev(Key::Char('-'), |m| m.ctrl = true)]
        );
    }

    #[test]
    fn errors_name_the_problem() {
        assert_eq!(parse_keys("ab<enter"), Err(KeyParseError::Unterminated(2)));
        assert_eq!(
            parse_keys("<hyper>"),
            Err(KeyParseError::UnknownKey("hyper".into()))
        );
        assert_eq!(
            parse_keys("<f99>"),
            Err(KeyParseError::UnknownKey("f99".into()))
        );
    }

    #[test]
    fn parse_key_reads_one_name_without_brackets() {
        assert_eq!(parse_key("space"), Ok(Key::Space.into()));
        assert_eq!(parse_key("q"), Ok(Key::Char('q').into()));
        assert_eq!(parse_key("L"), Ok(Key::Char('L').into()));
        assert_eq!(parse_key("lt"), Ok(Key::Char('<').into()));
        assert_eq!(parse_key("f7"), Ok(Key::F(7).into()));
        assert_eq!(parse_key("C-g"), Ok(ev(Key::Char('g'), |m| m.ctrl = true)));
        assert_eq!(parse_key("S-left"), Ok(ev(Key::Left, |m| m.shift = true)));
    }

    #[test]
    fn parse_key_rejects_what_never_arrives() {
        assert_eq!(parse_key(""), Err(KeyParseError::UnknownKey("".into())));
        assert_eq!(
            parse_key("<C-g>"),
            Err(KeyParseError::UnknownKey("<C-g>".into()))
        );
        assert_eq!(
            parse_key("S-q"),
            Err(KeyParseError::ShiftedChar("S-q".into()))
        );
        assert_eq!(
            parse_key("C-S-q"),
            Err(KeyParseError::ShiftedChar("C-S-q".into()))
        );
    }

    #[test]
    fn display_round_trips() {
        let notation = "Ka<space><S-space><C-j><lt><S-left><f8><pagedown>x";
        let keys = parse_keys(notation).unwrap();
        let shown: String = keys.iter().map(ToString::to_string).collect();
        assert_eq!(shown, notation);
    }
}
