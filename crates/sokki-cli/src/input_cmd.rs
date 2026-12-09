use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::style::{Print, PrintStyledContent, Stylize};
use crossterm::terminal::{self, ClearType};
use crossterm::{cursor, execute, queue};
use sokki_core::key::parse_keys;
use sokki_core::{
    Engine, InputMode, Key, KeyEvent, Modifiers, Paths, Response, Session, SpanStyle,
    SurroundingText, Surroundings, View,
};

use crate::{paths, take_option, take_switch};

fn load_engine(paths: &Paths) -> Result<Engine, String> {
    Engine::load(paths).map_err(|e| e.to_string())
}

/// The text field that `keys` and `repl` pretend to type into, with the caret between
/// `before` and `after`. The session reads it when a conversion starts.
#[derive(Clone, Default)]
struct Field(Arc<Mutex<Surroundings>>);

impl Field {
    fn new(before: String, after: String) -> Self {
        Field(Arc::new(Mutex::new(Surroundings { before, after })))
    }

    fn text(&self) -> MutexGuard<'_, Surroundings> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Inserts what the session committed at the caret, then what the key itself inserts when
    /// the session passed it to the application.
    fn type_into(&self, response: &Response, ev: KeyEvent) {
        let before = &mut self.text().before;
        before.push_str(&response.commit);
        if !response.handled {
            insert(before, ev);
        }
    }
}

impl SurroundingText for Field {
    fn read(&self) -> Option<Surroundings> {
        Some(self.text().clone())
    }
}

pub fn keys(mut args: Vec<String>) -> Result<(), String> {
    let paths = paths(&mut args)?;
    let trace = take_switch(&mut args, "--trace");
    let before = take_option(&mut args, "--before")?.unwrap_or_default();
    let after = take_option(&mut args, "--after")?.unwrap_or_default();
    let [notation] = &args[..] else {
        return Err(
            "usage: sokki keys [--trace] [--before <text>] [--after <text>] \
                    [--data-dir <dir>] <notation>"
                .into(),
        );
    };
    let keys = parse_keys(notation).map_err(|e| e.to_string())?;
    let field = Field::new(before, after);
    let engine = Arc::new(load_engine(&paths)?);
    let mut session = Session::new(engine, Box::new(field.clone()));
    let mut committed = String::new();
    for ev in keys {
        let response = session.handle_key(ev);
        committed.push_str(&response.commit);
        field.type_into(&response, ev);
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
        for (i, (label, item)) in list.labels.iter().zip(&list.items).enumerate() {
            let label = format!("{label}.{item}");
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

pub fn repl(mut args: Vec<String>) -> Result<(), String> {
    let paths = paths(&mut args)?;
    if !args.is_empty() {
        return Err("usage: sokki repl [--data-dir <dir>]".into());
    }
    let engine = Arc::new(load_engine(&paths)?);
    let field = Field::default();
    let mut session = Session::new(Arc::clone(&engine), Box::new(field.clone()));
    with_raw_terminal(|out| run(&mut session, &field, out)).map_err(|e| e.to_string())?;
    println!("{}", field.text().before);
    engine
        .converter
        .save_history()
        .map_err(|e| format!("saving the history: {e}"))
}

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

/// Types into `field` until Ctrl+C or Ctrl+D. The caret stays at the end of the text.
fn run(session: &mut Session, field: &Field, out: &mut impl Write) -> io::Result<()> {
    let mut last = String::new();
    loop {
        let text = field.text().before.clone();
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
            field.text().before.push_str(&session.flush().commit);
            return Ok(());
        }
        let Some(ev) = to_key_event(key) else {
            continue;
        };
        let response = session.handle_key(ev);
        field.type_into(&response, ev);
        last = ev.to_string();
        if !response.handled {
            last.push_str(" (passed to the text field)");
        }
    }
}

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
        for (i, (label, item)) in list.labels.iter().zip(&list.items).enumerate() {
            let label = format!("{label}.{item}");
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
                labels: vec!["a".into(), "s".into()],
                selected: 1,
                page: 0,
                pages: 2,
            }),
        };
        assert_eq!(describe(&view), "[あ] ▼私の|名前[が]t  (1/2) a.が [s.蛾]");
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
