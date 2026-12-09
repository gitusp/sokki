use crate::convert::{Candidate, Context, Request, Segment};
use crate::kana::{Fed, Rule, chars};
use crate::key::{Key, KeyEvent};
use crate::view::{CandidateList, PreeditSpan, SpanStyle, View};

use super::{Engine, InputMode, Response};

#[derive(Debug)]
pub(super) enum State {
    Idle { romaji: String },
    Composing(Composing),
    Converting(Converting),
}

impl Default for State {
    fn default() -> Self {
        State::Idle {
            romaji: String::new(),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Composing {
    kana: String,
    romaji: String,
    okuri: Okuri,
}

#[derive(Debug, Default)]
enum Okuri {
    #[default]
    None,
    Pending,
    Kana(String),
}

#[derive(Debug)]
pub(super) struct Converting {
    reading: String,
    okuri: Option<usize>,
    segments: Vec<SegmentState>,
    focus: usize,
    window: bool,
    trailing_romaji: String,
}

#[derive(Debug)]
struct SegmentState {
    segment: Segment,
    selected: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Hiragana,
    Katakana,
    Hankaku,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mods {
    None,
    Shift,
    Ctrl,
    Other,
}

fn split(ev: KeyEvent) -> (Key, Mods) {
    let m = ev.mods;
    let shift = m.shift && !matches!(ev.key, Key::Char(_));
    let mods = match (m.alt || m.cmd, m.ctrl, shift) {
        (true, _, _) | (false, true, true) => Mods::Other,
        (false, true, false) => Mods::Ctrl,
        (false, false, true) => Mods::Shift,
        (false, false, false) => Mods::None,
    };
    match (ev.key, mods) {
        (Key::Char(c), Mods::Ctrl) => (Key::Char(c.to_ascii_lowercase()), mods),
        (key, _) => (key, mods),
    }
}

fn printable(ev: KeyEvent) -> Option<char> {
    match split(ev) {
        (Key::Char(c), Mods::None) if !c.is_control() => Some(c),
        (Key::Space, Mods::None | Mods::Shift) => Some(' '),
        _ => None,
    }
}

pub(super) struct Step<'a> {
    engine: &'a Engine,
    mode: &'a mut InputMode,
    context: &'a mut Context,
    pub(super) out: Response,
}

impl<'a> Step<'a> {
    pub(super) fn new(
        engine: &'a Engine,
        mode: &'a mut InputMode,
        context: &'a mut Context,
    ) -> Self {
        Step {
            engine,
            mode,
            context,
            out: Response {
                handled: true,
                commit: String::new(),
            },
        }
    }

    pub(super) fn key(&mut self, state: State, ev: KeyEvent) -> State {
        match *self.mode {
            InputMode::Ascii => self.ascii(ev),
            InputMode::ZenkakuAscii => self.zenkaku(ev),
            _ => match state {
                State::Idle { romaji } => self.idle(romaji, ev),
                State::Composing(c) => self.composing(c, ev),
                State::Converting(v) => self.converting(v, ev),
            },
        }
    }

    pub(super) fn flush(&mut self, state: State) {
        match state {
            State::Idle { mut romaji } => self.flush_romaji(&mut romaji),
            State::Composing(c) => self.commit_composing(c, self.form()),
            State::Converting(mut v) => {
                self.commit_conversion(&v);
                self.flush_romaji(&mut v.trailing_romaji);
            }
        }
    }

    fn ascii(&mut self, ev: KeyEvent) -> State {
        match split(ev) {
            (Key::Char('j'), Mods::Ctrl) => *self.mode = InputMode::Hiragana,
            _ => self.pass(ev),
        }
        State::default()
    }

    fn zenkaku(&mut self, ev: KeyEvent) -> State {
        match split(ev) {
            (Key::Char('j'), Mods::Ctrl) => *self.mode = InputMode::Hiragana,
            (Key::Char(c), Mods::None) if c.is_ascii_graphic() => {
                self.commit_direct(&chars::to_zenkaku_ascii(c).to_string())
            }
            (Key::Space, Mods::None) => self.commit_direct("\u{3000}"),
            _ => self.pass(ev),
        }
        State::default()
    }

    fn idle(&mut self, mut romaji: String, ev: KeyEvent) -> State {
        match split(ev) {
            (Key::Char(c), Mods::None) if self.romaji_takes(&romaji, c) => {
                self.feed_idle(&mut romaji, c)
            }
            (Key::Char('q'), Mods::None) => {
                self.flush_romaji(&mut romaji);
                *self.mode = match *self.mode {
                    InputMode::Hiragana => InputMode::Katakana,
                    _ => InputMode::Hiragana,
                };
            }
            (Key::Char('q'), Mods::Ctrl) => {
                self.flush_romaji(&mut romaji);
                *self.mode = match *self.mode {
                    InputMode::HankakuKatakana => InputMode::Hiragana,
                    _ => InputMode::HankakuKatakana,
                };
            }
            (Key::Char('l'), Mods::None) => {
                self.flush_romaji(&mut romaji);
                *self.mode = InputMode::Ascii;
            }
            (Key::Char('L'), Mods::None) => {
                self.flush_romaji(&mut romaji);
                *self.mode = InputMode::ZenkakuAscii;
            }
            (Key::Char('j'), Mods::Ctrl) => self.flush_romaji(&mut romaji),
            (Key::Backspace, Mods::None) if !romaji.is_empty() => {
                romaji.pop();
            }
            (Key::Char(c), Mods::None) if !c.is_control() => match self.shifted(c) {
                Some(base) => {
                    self.flush_romaji(&mut romaji);
                    return self.feed_composing(Composing::default(), base);
                }
                None => self.feed_idle(&mut romaji, c),
            },
            _ => {
                self.flush_romaji(&mut romaji);
                self.pass(ev);
            }
        }
        State::Idle { romaji }
    }

    fn composing(&mut self, mut c: Composing, ev: KeyEvent) -> State {
        let form = self.form();
        match split(ev) {
            (Key::Char(ch), Mods::None) if self.romaji_takes(&c.romaji, ch) => {
                return self.feed_composing(c, ch);
            }
            (Key::Char('q'), Mods::None) => {
                let other = match form {
                    Form::Katakana => Form::Hiragana,
                    _ => Form::Katakana,
                };
                self.commit_composing(c, other);
            }
            (Key::Char('q'), Mods::Ctrl) => self.commit_composing(c, Form::Hankaku),
            (Key::Char('l'), Mods::None) => {
                self.commit_composing(c, form);
                *self.mode = InputMode::Ascii;
            }
            (Key::Char('L'), Mods::None) => {
                self.commit_composing(c, form);
                *self.mode = InputMode::ZenkakuAscii;
            }
            (Key::Enter, Mods::None) | (Key::Char('j'), Mods::Ctrl) => {
                self.commit_composing(c, form)
            }
            (Key::Escape, Mods::None) | (Key::Char('g'), Mods::Ctrl) => {}
            (Key::Space, Mods::None | Mods::Shift) => {
                self.flush_composing(&mut c);
                return self.convert(c);
            }
            (Key::Backspace, Mods::None) => return c.backspace(),
            (Key::Left | Key::Right | Key::Up | Key::Down, _) => return State::Composing(c),
            (Key::Char(ch), Mods::None) if !ch.is_control() => {
                return match self.shifted(ch) {
                    Some(base) if !c.kana.is_empty() && matches!(c.okuri, Okuri::None) => {
                        self.start_okuri(c, base)
                    }
                    Some(base) => self.feed_composing(c, base),
                    None => self.feed_composing(c, ch),
                };
            }
            _ => {
                self.commit_composing(c, form);
                self.pass(ev);
            }
        }
        State::default()
    }

    fn converting(&mut self, mut v: Converting, ev: KeyEvent) -> State {
        let page_size = self.engine.config.page_size;
        match split(ev) {
            (Key::Space, Mods::None) | (Key::Down, Mods::None) => v.step(1),
            (Key::Space, Mods::Shift) | (Key::Up, Mods::None) | (Key::Char('x'), Mods::None) => {
                v.step(-1)
            }
            (Key::Left, Mods::None) => v.move_focus(-1),
            (Key::Right, Mods::None) => v.move_focus(1),
            (Key::Left, Mods::Shift) => self.resize(&mut v, -1),
            (Key::Right, Mods::Shift) => self.resize(&mut v, 1),
            (Key::Char(d @ '1'..='9'), Mods::None) if v.window => {
                v.pick(d as usize - '1' as usize, page_size)
            }
            (Key::PageDown, Mods::None) => v.turn_page(1, page_size),
            (Key::PageUp, Mods::None) => v.turn_page(-1, page_size),
            (Key::F(6), Mods::None) => v.select_form(Form::Hiragana),
            (Key::F(7), Mods::None) => v.select_form(Form::Katakana),
            (Key::F(8), Mods::None) => v.select_form(Form::Hankaku),
            (Key::Enter, Mods::None) | (Key::Char('j'), Mods::Ctrl) => {
                self.commit_conversion(&v);
                return State::Idle {
                    romaji: v.trailing_romaji,
                };
            }
            (Key::Escape, Mods::None) | (Key::Char('g'), Mods::Ctrl) if v.window => {
                v.window = false
            }
            (Key::Escape, Mods::None)
            | (Key::Char('g'), Mods::Ctrl)
            | (Key::Backspace, Mods::None) => {
                return State::Composing(v.into_composing());
            }
            _ => {
                self.commit_conversion(&v);
                return self.idle(v.trailing_romaji, ev);
            }
        }
        State::Converting(v)
    }

    fn start_okuri(&mut self, mut c: Composing, base: char) -> State {
        let kana = &self.engine.kana;
        let typed = format!("{}{base}", c.romaji);
        if let Some((rule, at)) = kana.get(&typed).and_then(|r| Some((r, r.okuri?))) {
            c.kana.push_str(&rule.hira[..at]);
            c.okuri = Okuri::Pending;
            c.push(&rule.hira[at..]);
            c.romaji.clone_from(&rule.remain);
            return self.convert(c);
        }
        if !kana.continues(&c.romaji, base) {
            self.flush_composing(&mut c);
        }
        c.okuri = Okuri::Pending;
        self.feed_composing(c, base)
    }

    fn feed_composing(&mut self, mut c: Composing, ch: char) -> State {
        for fed in self.engine.kana.feed(&mut c.romaji, ch) {
            match fed {
                Fed::Kana(rule) => c.push(&rule.hira),
                Fed::Raw(raw) => c.push(raw.encode_utf8(&mut [0; 4])),
            }
        }
        match c.okuri {
            Okuri::Kana(_) => self.convert(c),
            Okuri::None | Okuri::Pending => State::Composing(c),
        }
    }

    fn convert(&mut self, c: Composing) -> State {
        let Composing {
            kana: mut reading,
            romaji,
            okuri,
        } = c;
        let okuri_at = match okuri {
            Okuri::Kana(okuri) => {
                let at = reading.chars().count();
                reading.push_str(&okuri);
                Some(at)
            }
            Okuri::None | Okuri::Pending => None,
        };
        if reading.is_empty() {
            return State::default();
        }
        let segments = self.engine.converter.convert(&Request {
            reading: &reading,
            from: 0,
            first_end: None,
            okuri: okuri_at,
            left: self.context.left(),
        });
        State::Converting(Converting {
            reading,
            okuri: okuri_at,
            segments: segments.into_iter().map(SegmentState::new).collect(),
            focus: 0,
            window: false,
            trailing_romaji: romaji,
        })
    }

    fn resize(&mut self, v: &mut Converting, delta: isize) {
        let len = v.reading.chars().count();
        let segment = &v.segments[v.focus].segment;
        let start = segment.start;
        let Some(end) = segment
            .end
            .checked_add_signed(delta)
            .filter(|&end| end > start && end <= len)
        else {
            return;
        };
        let left = match v.focus.checked_sub(1) {
            Some(prev) => v.segments[prev].candidate().as_left(),
            None => self.context.left(),
        };
        let fresh = self.engine.converter.convert(&Request {
            reading: &v.reading,
            from: start,
            first_end: Some(end),
            okuri: v.okuri,
            left,
        });
        v.segments.truncate(v.focus);
        v.segments.extend(fresh.into_iter().map(SegmentState::new));
        v.window = false;
    }

    fn feed_idle(&mut self, romaji: &mut String, c: char) {
        let form = self.form();
        let text: String = self
            .engine
            .kana
            .feed(romaji, c)
            .into_iter()
            .map(|fed| match fed {
                Fed::Kana(rule) => form.of_rule(rule).to_string(),
                Fed::Raw(raw) => raw.to_string(),
            })
            .collect();
        self.commit_direct(&text);
    }

    fn flush_romaji(&mut self, romaji: &mut String) {
        if let Some(rule) = self.engine.kana.flush(romaji) {
            let text = self.form().of_rule(rule);
            self.commit_direct(text);
        }
    }

    fn flush_composing(&self, c: &mut Composing) {
        if let Some(rule) = self.engine.kana.flush(&mut c.romaji) {
            c.push(&rule.hira);
        }
    }

    fn commit_composing(&mut self, mut c: Composing, form: Form) {
        self.flush_composing(&mut c);
        let mut text = c.kana;
        if let Okuri::Kana(okuri) = c.okuri {
            text.push_str(&okuri);
        }
        self.commit_direct(&form.convert(&text));
    }

    fn commit_conversion(&mut self, v: &Converting) {
        let chosen: Vec<(&str, &Candidate)> = v
            .segments
            .iter()
            .map(|s| (v.segment_reading(&s.segment), s.candidate()))
            .collect();
        self.engine.converter.commit(self.context, &chosen);
        for (_, candidate) in chosen {
            self.out.commit.push_str(&candidate.surface);
        }
    }

    fn commit_direct(&mut self, text: &str) {
        if !text.is_empty() {
            self.out.commit.push_str(text);
            self.engine.converter.commit_direct(self.context, text);
        }
    }

    fn pass(&mut self, ev: KeyEvent) {
        self.out.handled = false;
        match printable(ev) {
            Some(c) => self
                .engine
                .converter
                .commit_direct(self.context, c.encode_utf8(&mut [0; 4])),
            None => self.context.reset(),
        }
    }

    fn shifted(&self, c: char) -> Option<char> {
        if c.is_ascii_uppercase() {
            Some(c.to_ascii_lowercase())
        } else {
            self.engine.kana.shift_alias(c)
        }
    }

    fn romaji_takes(&self, romaji: &str, c: char) -> bool {
        !romaji.is_empty() && self.engine.kana.continues(romaji, c)
    }

    fn form(&self) -> Form {
        Form::of(*self.mode)
    }
}

impl Form {
    fn of(mode: InputMode) -> Form {
        match mode {
            InputMode::Katakana => Form::Katakana,
            InputMode::HankakuKatakana => Form::Hankaku,
            _ => Form::Hiragana,
        }
    }

    fn convert(self, hira: &str) -> String {
        match self {
            Form::Hiragana => hira.to_string(),
            Form::Katakana => chars::hira_to_kata(hira),
            Form::Hankaku => chars::to_hankaku_kana(hira),
        }
    }

    fn of_rule(self, rule: &Rule) -> &str {
        match self {
            Form::Hiragana => &rule.hira,
            Form::Katakana => &rule.kata,
            Form::Hankaku => &rule.hankaku,
        }
    }
}

impl Composing {
    fn push(&mut self, text: &str) {
        match &mut self.okuri {
            Okuri::None => self.kana.push_str(text),
            Okuri::Pending if text.is_empty() => {}
            Okuri::Pending => self.okuri = Okuri::Kana(text.to_string()),
            Okuri::Kana(okuri) => okuri.push_str(text),
        }
    }

    fn backspace(mut self) -> State {
        if self.romaji.pop().is_none() {
            match &mut self.okuri {
                Okuri::None => {
                    self.kana.pop();
                }
                Okuri::Pending => {}
                Okuri::Kana(okuri) => {
                    okuri.pop();
                    if okuri.is_empty() {
                        self.okuri = Okuri::Pending;
                    }
                }
            }
        }
        if self.romaji.is_empty() && matches!(self.okuri, Okuri::Pending) {
            self.okuri = Okuri::None;
        }
        match self.okuri {
            Okuri::None if self.kana.is_empty() && self.romaji.is_empty() => State::default(),
            _ => State::Composing(self),
        }
    }
}

impl SegmentState {
    fn new(segment: Segment) -> Self {
        SegmentState {
            segment,
            selected: 0,
        }
    }

    fn candidate(&self) -> &Candidate {
        &self.segment.candidates[self.selected]
    }
}

impl Converting {
    fn segment_reading(&self, segment: &Segment) -> &str {
        char_slice(&self.reading, segment.start, segment.end)
    }

    fn focused(&mut self) -> &mut SegmentState {
        &mut self.segments[self.focus]
    }

    fn step(&mut self, delta: isize) {
        let seg = self.focused();
        let count = seg.segment.candidates.len() as isize;
        seg.selected = (seg.selected as isize + delta).rem_euclid(count) as usize;
        self.window = true;
    }

    fn move_focus(&mut self, delta: isize) {
        self.focus = self
            .focus
            .saturating_add_signed(delta)
            .min(self.segments.len() - 1);
        self.window = false;
    }

    fn pick(&mut self, index: usize, page_size: usize) {
        let seg = self.focused();
        let chosen = seg.selected / page_size * page_size + index;
        if chosen < seg.segment.candidates.len() {
            seg.selected = chosen;
            self.window = false;
        }
    }

    fn turn_page(&mut self, delta: isize, page_size: usize) {
        let seg = self.focused();
        let pages = seg.segment.candidates.len().div_ceil(page_size);
        let page = seg.selected / page_size;
        let next = page.saturating_add_signed(delta).min(pages - 1);
        if next != page {
            seg.selected = next * page_size;
        }
        self.window = true;
    }

    fn select_form(&mut self, form: Form) {
        let segment = &self.segments[self.focus].segment;
        let reading = self.segment_reading(segment);
        let surface = form.convert(reading);
        let katakana = chars::hira_to_kata(reading);
        let seg = &mut self.segments[self.focus];
        let candidates = &mut seg.segment.candidates;
        seg.selected = match candidates.iter().position(|c| c.surface == surface) {
            Some(i) => i,
            None => {
                let template = candidates
                    .iter()
                    .find(|c| c.surface == katakana)
                    .unwrap_or(&candidates[seg.selected]);
                let synthesized = Candidate {
                    surface,
                    ..template.clone()
                };
                candidates.push(synthesized);
                candidates.len() - 1
            }
        };
        self.window = false;
    }

    fn into_composing(self) -> Composing {
        let (kana, okuri) = match self.okuri {
            Some(at) => {
                let stem = char_slice(&self.reading, 0, at).len();
                (
                    self.reading[..stem].to_string(),
                    Okuri::Kana(self.reading[stem..].to_string()),
                )
            }
            None => (self.reading, Okuri::None),
        };
        Composing {
            kana,
            romaji: self.trailing_romaji,
            okuri,
        }
    }

    fn candidate_list(&self, page_size: usize) -> CandidateList {
        let seg = &self.segments[self.focus];
        let candidates = &seg.segment.candidates;
        let page = seg.selected / page_size;
        let first = page * page_size;
        let last = (first + page_size).min(candidates.len());
        CandidateList {
            items: candidates[first..last]
                .iter()
                .map(|c| c.surface.clone())
                .collect(),
            selected: seg.selected - first,
            page,
            pages: candidates.len().div_ceil(page_size),
        }
    }
}

impl State {
    pub(super) fn view(&self, mode: InputMode, page_size: usize) -> View {
        let form = Form::of(mode);
        let input = |text: String| PreeditSpan {
            text,
            style: SpanStyle::Input,
        };
        let (preedit, cursor, candidates) = match self {
            State::Idle { romaji } if romaji.is_empty() => (Vec::new(), 0, None),
            State::Idle { romaji } => (vec![input(romaji.clone())], romaji.chars().count(), None),
            State::Composing(c) => {
                let mut text = format!("▽{}", form.convert(&c.kana));
                match &c.okuri {
                    Okuri::None => {}
                    Okuri::Pending => text.push('*'),
                    Okuri::Kana(okuri) => {
                        text.push('*');
                        text.push_str(&form.convert(okuri));
                    }
                }
                text.push_str(&c.romaji);
                let cursor = text.chars().count();
                (vec![input(text)], cursor, None)
            }
            State::Converting(v) => {
                let mut spans = vec![input("▼".into())];
                let mut cursor = 1;
                for (i, seg) in v.segments.iter().enumerate() {
                    let text = seg.candidate().surface.clone();
                    if i <= v.focus {
                        cursor += text.chars().count();
                    }
                    let style = if i == v.focus {
                        SpanStyle::Focused
                    } else {
                        SpanStyle::Converted
                    };
                    spans.push(PreeditSpan { text, style });
                }
                if !v.trailing_romaji.is_empty() {
                    spans.push(input(v.trailing_romaji.clone()));
                }
                let candidates = v.window.then(|| v.candidate_list(page_size));
                (spans, cursor, candidates)
            }
        };
        View {
            mode,
            preedit,
            cursor,
            candidates,
        }
    }
}

fn char_slice(s: &str, start: usize, end: usize) -> &str {
    let byte = |n: usize| s.char_indices().nth(n).map_or(s.len(), |(i, _)| i);
    &s[byte(start)..byte(end)]
}
