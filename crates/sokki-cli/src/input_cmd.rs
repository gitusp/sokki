use std::io::{self, Write};
use std::sync::Arc;

use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::style::{Print, PrintStyledContent, Stylize};
use crossterm::terminal::{self, ClearType};
use crossterm::{cursor, execute, queue};
use sokki_core::key::parse_keys;
use sokki_core::{Engine, InputMode, Key, KeyEvent, Modifiers, Paths, Session, SpanStyle, View};

fn load_engine() -> Result<Engine, String> {
    let paths = Paths::from_env().map_err(|e| e.to_string())?;
    Engine::load(&paths).map_err(|e| e.to_string())
}

/// `sokki keys <notation> [--trace]`: feeds keys to a session and prints what it committed and
/// the view it ends with, or the view after every key with `--trace`.
pub fn keys(args: &[String]) -> Result<(), String> {
    let (notation, trace) = match args {
        [notation] => (notation, false),
        [notation, flag] | [flag, notation] if flag == "--trace" => (notation, true),
        _ => return Err("usage: sokki keys <notation> [--trace]".into()),
    };
    let keys = parse_keys(notation).map_err(|e| e.to_string())?;
    let mut session = Session::new(Arc::new(load_engine()?));
    let mut committed = String::new();
    for ev in keys {
        let response = session.handle_key(ev);
        committed.push_str(&response.commit);
        if trace {
            let mut line = format!("{:<10} {}", ev.to_string(), describe(&session.view()));
            if !response.commit.is_empty() {
                line.push_str(&format!("   commit {:?}", response.commit));
            }
            if !response.handled {
                line.push_str("   passed");
            }
            println!("{line}");
        }
    }
    println!("commit: {committed}");
    println!("view:   {}", describe(&session.view()));
    Ok(())
}

/// One line for a view: the mode, the preedit with the focused bunsetsu in brackets and `|`
/// between other bunsetsu, and the candidate window.
fn describe(view: &View) -> String {
    let mut line = format!("{} ", mode_label(view.mode));
    let mut previous = None;
    for span in &view.preedit {
        match span.style {
            SpanStyle::Focused => line.push_str(&format!("[{}]", span.text)),
            SpanStyle::Converted if previous == Some(SpanStyle::Converted) => {
                line.push_str(&format!("|{}", span.text))
            }
            _ => line.push_str(&span.text),
        }
        previous = Some(span.style);
    }
    if let Some(list) = &view.candidates {
        line.push_str(&format!("  ({}/{})", list.page + 1, list.pages));
        for (i, item) in list.items.iter().enumerate() {
            let label = format!("{}.{item}", i + 1);
            if i == list.selected {
                line.push_str(&format!(" [{label}]"));
            } else {
                line.push_str(&format!(" {label}"));
            }
        }
    }
    line.trim_end().to_string()
}

fn mode_label(mode: InputMode) -> &'static str {
    match mode {
        InputMode::Hiragana => "[あ]",
        InputMode::Katakana => "[ア]",
        InputMode::HankakuKatakana => "[ｱ]",
        InputMode::Ascii => "[A]",
        InputMode::ZenkakuAscii => "[Ａ]",
    }
}

/// `sokki repl`: types into a session in raw mode until Ctrl+C or Ctrl+D, then saves the
/// learning history.
pub fn repl(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: sokki repl".into());
    }
    let engine = Arc::new(load_engine()?);
    let mut session = Session::new(Arc::clone(&engine));
    let text = with_raw_terminal(|out| run(&mut session, out)).map_err(|e| e.to_string())?;
    println!("{text}");
    engine
        .converter
        .save_history()
        .map_err(|e| format!("saving the history: {e}"))
}

/// Runs `f` in raw mode on the alternate screen, restoring the terminal however `f` ends.
fn with_raw_terminal<T>(f: impl FnOnce(&mut io::Stdout) -> io::Result<T>) -> io::Result<T> {
    let mut out = io::stdout();
    terminal::enable_raw_mode()?;
    let enhanced = terminal::supports_keyboard_enhancement().unwrap_or(false);
    execute!(out, terminal::EnterAlternateScreen, cursor::Hide)?;
    if enhanced {
        execute!(
            out,
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )?;
    }
    let result = f(&mut out);
    if enhanced {
        execute!(out, PopKeyboardEnhancementFlags)?;
    }
    execute!(out, cursor::Show, terminal::LeaveAlternateScreen)?;
    terminal::disable_raw_mode()?;
    result
}

/// The key loop. Returns the text typed into the pretend text field.
fn run(session: &mut Session, out: &mut impl Write) -> io::Result<String> {
    let mut text = String::new();
    let mut last = String::new();
    loop {
        draw(out, &text, &session.view(), &last)?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'd'))
        {
            text.push_str(&session.flush().commit);
            return Ok(text);
        }
        let Some(ev) = to_key_event(key) else {
            continue;
        };
        let response = session.handle_key(ev);
        text.push_str(&response.commit);
        last = ev.to_string();
        if !response.handled {
            insert(&mut text, ev);
            last.push_str(" (passed to the text field)");
        }
    }
}

/// What the pretend text field does with a key the session passes on.
fn insert(text: &mut String, ev: KeyEvent) {
    let plain = !(ev.mods.ctrl || ev.mods.alt || ev.mods.cmd);
    match ev.key {
        Key::Char(c) if plain => text.push(c),
        Key::Space if plain => text.push(' '),
        Key::Enter => text.push('\n'),
        Key::Backspace => {
            text.pop();
        }
        _ => {}
    }
}

fn draw(out: &mut impl Write, text: &str, view: &View, last: &str) -> io::Result<()> {
    queue!(
        out,
        terminal::Clear(ClearType::All),
        cursor::MoveTo(0, 0),
        Print("sokki repl. Ctrl+C or Ctrl+D quits.\r\n\r\n"),
        Print(text.replace('\n', "\r\n")),
    )?;
    for span in &view.preedit {
        let content = span.text.as_str();
        match span.style {
            SpanStyle::Input => queue!(out, Print(content))?,
            SpanStyle::Converted => queue!(out, PrintStyledContent(content.underlined()))?,
            SpanStyle::Focused => queue!(out, PrintStyledContent(content.underlined().reverse()))?,
        }
    }
    queue!(out, Print("\r\n\r\n"))?;
    if let Some(list) = &view.candidates {
        for (i, item) in list.items.iter().enumerate() {
            let label = format!("{}.{item}", i + 1);
            if i == list.selected {
                queue!(out, PrintStyledContent(label.reverse()), Print("  "))?;
            } else {
                queue!(out, Print(label), Print("  "))?;
            }
        }
        queue!(out, Print(format!("({}/{})", list.page + 1, list.pages)))?;
    }
    queue!(
        out,
        Print("\r\n"),
        Print(format!("{}  {last}\r\n", mode_label(view.mode))),
    )?;
    out.flush()
}

fn to_key_event(key: event::KeyEvent) -> Option<KeyEvent> {
    let m = key.modifiers;
    let mut mods = Modifiers {
        shift: m.contains(KeyModifiers::SHIFT),
        ctrl: m.contains(KeyModifiers::CONTROL),
        alt: m.contains(KeyModifiers::ALT),
        cmd: m.intersects(KeyModifiers::SUPER | KeyModifiers::META),
    };
    let key = match key.code {
        KeyCode::Char(' ') => Key::Space,
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Enter => Key::Enter,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Esc => Key::Escape,
        KeyCode::Tab => Key::Tab,
        KeyCode::BackTab => {
            mods.shift = true;
            Key::Tab
        }
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::F(n) => Key::F(n),
        _ => return None,
    };
    Some(KeyEvent { key, mods })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sokki_core::{CandidateList, PreeditSpan};

    fn span(text: &str, style: SpanStyle) -> PreeditSpan {
        PreeditSpan {
            text: text.into(),
            style,
        }
    }

    #[test]
    fn describe_marks_focus_bunsetsu_and_the_window() {
        let view = View {
            mode: InputMode::Hiragana,
            preedit: vec![
                span("▼", SpanStyle::Input),
                span("私の", SpanStyle::Converted),
                span("名前", SpanStyle::Converted),
                span("が", SpanStyle::Focused),
                span("t", SpanStyle::Input),
            ],
            cursor: 6,
            candidates: Some(CandidateList {
                items: vec!["が".into(), "蛾".into()],
                selected: 1,
                page: 0,
                pages: 2,
            }),
        };
        assert_eq!(describe(&view), "[あ] ▼私の|名前[が]t  (1/2) 1.が [2.蛾]");
    }

    #[test]
    fn crossterm_keys_map_to_session_keys() {
        let shift_left = event::KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT);
        assert_eq!(to_key_event(shift_left).unwrap().to_string(), "<S-left>");
        let ctrl_j = event::KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL);
        assert_eq!(to_key_event(ctrl_j).unwrap().to_string(), "<C-j>");
        let space = event::KeyEvent::new(KeyCode::Char(' '), KeyModifiers::SHIFT);
        assert_eq!(to_key_event(space).unwrap().to_string(), "<S-space>");
        let upper = event::KeyEvent::new(KeyCode::Char('K'), KeyModifiers::NONE);
        assert_eq!(to_key_event(upper).unwrap().to_string(), "K");
    }
}
