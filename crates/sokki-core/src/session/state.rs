use crate::convert::{Candidate, Committed, Context, Request, Segment, Taught};
use crate::dates;
use crate::kana::{Fed, Rule, chars};
use crate::key::{Key, KeyEvent};
use crate::keymap::{self, Action, CandidateLabels};
use crate::view::{CandidateList, PreeditSpan, SpanStyle, View};

use super::{Engine, InputMode, Response};

#[derive(Debug)]
pub(super) enum State {
    Idle {
        romaji: String,
    },
    Composing(Composing),
    /// SKK's abbrev `▽`: the text as typed.
    Abbrev(String),
    Converting(Converting),
    /// SKK's "Really purge?": the `▼` asking whether to forget its focused candidate.
    Purging(Converting),
    Registering(Box<Registering>),
}

#[derive(Debug)]
pub(super) struct Registering {
    outer: Converting,
    word: String,
    inner: State,
    mode: InputMode,
    context: Context,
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
    source: Source,
    segments: Vec<SegmentState>,
    focus: usize,
    window: bool,
    trailing_romaji: String,
    trigger: Option<char>,
}

#[derive(Clone, Copy, Debug)]
enum Source {
    Kana { okuri: Option<usize> },
    Abbrev { leading_dates: usize },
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

/// A character typed with no Ctrl, Alt, or Cmd. Its case carries Shift.
fn plain_char(ev: KeyEvent) -> Option<char> {
    match keymap::normalize(ev) {
        KeyEvent {
            key: Key::Char(c),
            mods,
        } if mods == Default::default() && !c.is_control() => Some(c),
        _ => None,
    }
}

fn inserted_char(ev: KeyEvent) -> Option<char> {
    let m = ev.mods;
    match ev.key {
        Key::Space if !(m.ctrl || m.alt || m.cmd) => Some(' '),
        _ => plain_char(ev),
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
        match (state, *self.mode) {
            (State::Registering(r), _) => self.registering(r, ev),
            (_, InputMode::Ascii) => self.ascii(ev),
            (_, InputMode::ZenkakuAscii) => self.zenkaku(ev),
            (State::Idle { romaji }, _) => self.idle(romaji, ev),
            (State::Composing(c), _) => self.composing(c, ev),
            (State::Abbrev(text), _) => self.abbrev(text, ev),
            (State::Converting(v), _) => self.converting(v, ev),
            (State::Purging(v), _) => self.purging(v, ev),
        }
    }

    pub(super) fn flush(&mut self, state: State) {
        match state {
            State::Idle { mut romaji } => self.flush_romaji(&mut romaji),
            State::Composing(c) => self.commit_composing(c, self.form()),
            State::Abbrev(text) => self.commit_direct(&text),
            State::Converting(mut v) | State::Purging(mut v) => {
                self.commit_conversion(&v);
                self.flush_romaji(&mut v.trailing_romaji);
            }
            State::Registering(r) => self.flush(State::Converting(r.outer)),
        }
    }

    pub(super) fn set_mode(&mut self, state: State, mode: InputMode) -> State {
        match state {
            State::Registering(mut r) => {
                let inner = std::mem::take(&mut r.inner);
                let mut step = Step::new(self.engine, &mut r.mode, &mut r.context);
                let inner = step.set_mode(inner, mode);
                let commit = step.out.commit;
                r.inner = inner;
                r.word.push_str(&commit);
                State::Registering(r)
            }
            state => {
                self.flush(state);
                *self.mode = mode;
                State::default()
            }
        }
    }

    fn ascii(&mut self, ev: KeyEvent) -> State {
        match self.action(keymap::Context::Ascii, ev) {
            Some(Action::HiraganaMode) => *self.mode = InputMode::Hiragana,
            _ => self.pass(ev),
        }
        State::default()
    }

    fn zenkaku(&mut self, ev: KeyEvent) -> State {
        match self.action(keymap::Context::Zenkaku, ev) {
            Some(Action::HiraganaMode) => *self.mode = InputMode::Hiragana,
            _ => match plain_char(ev) {
                Some(c) if c.is_ascii_graphic() => {
                    self.commit_direct(&chars::to_zenkaku_ascii(c).to_string())
                }
                _ if ev == KeyEvent::from(Key::Space) => self.commit_direct("\u{3000}"),
                _ => self.pass(ev),
            },
        }
        State::default()
    }

    fn idle(&mut self, mut romaji: String, ev: KeyEvent) -> State {
        let typed = plain_char(ev);
        if let Some(c) = typed.filter(|&c| self.romaji_takes(&romaji, c)) {
            self.feed_idle(&mut romaji, c);
            return State::Idle { romaji };
        }
        match self.action(keymap::Context::Idle, ev) {
            Some(Action::KatakanaToggle) => {
                self.flush_romaji(&mut romaji);
                *self.mode = match *self.mode {
                    InputMode::Hiragana => InputMode::Katakana,
                    _ => InputMode::Hiragana,
                };
            }
            Some(Action::HankakuToggle) => {
                self.flush_romaji(&mut romaji);
                *self.mode = match *self.mode {
                    InputMode::HankakuKatakana => InputMode::Hiragana,
                    _ => InputMode::HankakuKatakana,
                };
            }
            Some(Action::AsciiMode) => {
                self.flush_romaji(&mut romaji);
                *self.mode = InputMode::Ascii;
            }
            Some(Action::ZenkakuMode) => {
                self.flush_romaji(&mut romaji);
                *self.mode = InputMode::ZenkakuAscii;
            }
            Some(Action::HiraganaMode) => {
                self.flush_romaji(&mut romaji);
                *self.mode = InputMode::Hiragana;
            }
            Some(Action::StartComposing) => {
                self.flush_romaji(&mut romaji);
                return State::Composing(Composing::default());
            }
            Some(Action::StartAbbrev) => {
                self.flush_romaji(&mut romaji);
                return State::Abbrev(String::new());
            }
            Some(Action::Commit) => self.flush_romaji(&mut romaji),
            Some(Action::DeleteBack) => {
                if romaji.pop().is_none() {
                    self.pass(ev);
                }
            }
            _ => match typed {
                Some(c) => match self.shifted(c) {
                    Some(base) => {
                        self.flush_romaji(&mut romaji);
                        return self.feed_composing(Composing::default(), base);
                    }
                    None => self.feed_idle(&mut romaji, c),
                },
                None => {
                    self.flush_romaji(&mut romaji);
                    self.pass(ev);
                }
            },
        }
        State::Idle { romaji }
    }

    fn composing(&mut self, mut c: Composing, ev: KeyEvent) -> State {
        let form = self.form();
        let typed = plain_char(ev);
        if let Some(ch) = typed.filter(|&ch| self.romaji_takes(&c.romaji, ch)) {
            return self.feed_composing(c, ch);
        }
        // A shifted key whose base continues the romaji is okuri, as `Q` in `NegQ` with a `gq`
        // rule, even when `Q` has a binding. macSKK lets the kana rule win the same way.
        let okuri_continues = typed
            .and_then(|ch| self.shifted(ch))
            .is_some_and(|base| self.romaji_takes(&c.romaji, base));
        let action = if okuri_continues {
            None
        } else {
            self.action(keymap::Context::Composing, ev)
        };
        match action {
            Some(Action::CommitOtherKana) => {
                let other = match form {
                    Form::Katakana => Form::Hiragana,
                    _ => Form::Katakana,
                };
                self.commit_composing(c, other);
            }
            Some(Action::CommitHankaku) => self.commit_composing(c, Form::Hankaku),
            Some(Action::CommitThenAscii) => {
                self.commit_composing(c, form);
                *self.mode = InputMode::Ascii;
            }
            Some(Action::CommitThenZenkaku) => {
                self.commit_composing(c, form);
                *self.mode = InputMode::ZenkakuAscii;
            }
            Some(Action::StartComposing) if matches!(c.okuri, Okuri::None) => {
                self.commit_composing(c, form);
                return State::Composing(Composing::default());
            }
            Some(Action::StartComposing) => {
                c.romaji.clear();
                return State::Composing(c);
            }
            Some(Action::Commit) => self.commit_composing(c, form),
            Some(Action::Cancel) => {}
            Some(Action::Convert) => {
                self.flush_composing(&mut c);
                return self.convert(c);
            }
            Some(Action::DeleteBack) => return c.backspace(),
            _ => match typed {
                Some(ch) => {
                    return match self.shifted(ch) {
                        Some(base) if matches!(c.okuri, Okuri::None) => self.start_okuri(c, base),
                        Some(base) => self.feed_composing(c, base),
                        None => self.feed_composing(c, ch),
                    };
                }
                None if matches!(ev.key, Key::Left | Key::Right | Key::Up | Key::Down) => {
                    return State::Composing(c);
                }
                None => {
                    self.commit_composing(c, form);
                    self.pass(ev);
                }
            },
        }
        State::default()
    }

    fn abbrev(&mut self, mut text: String, ev: KeyEvent) -> State {
        match self.action(keymap::Context::Abbrev, ev) {
            Some(Action::Convert) => return self.start_abbrev_conversion(text),
            Some(Action::Commit) => self.commit_direct(&text),
            Some(Action::CommitZenkaku) => {
                let full: String = text.chars().map(chars::to_zenkaku_ascii).collect();
                self.commit_direct(&full);
            }
            Some(Action::DeleteBack) => {
                text.pop();
                if !text.is_empty() {
                    return State::Abbrev(text);
                }
            }
            Some(Action::Cancel) => {}
            _ => match plain_char(ev) {
                Some(c) => {
                    text.push(c);
                    return State::Abbrev(text);
                }
                None if matches!(ev.key, Key::Left | Key::Right | Key::Up | Key::Down) => {
                    return State::Abbrev(text);
                }
                None => {
                    self.commit_direct(&text);
                    self.pass(ev);
                }
            },
        }
        State::default()
    }

    fn converting(&mut self, mut v: Converting, ev: KeyEvent) -> State {
        let labels = &self.engine.config.candidate_labels;
        let page_size = labels.page_size();
        let label = plain_char(ev).and_then(|c| labels.chars().position(|label| label == c));
        if let Some(index) = label.filter(|_| v.window) {
            if !v.try_pick(index, page_size) {
                return State::Converting(v);
            }
            return self.next_or_commit(v);
        }
        match self.action(keymap::Context::Converting, ev) {
            Some(Action::NextCandidate) => v.step(1),
            Some(Action::PrevCandidate) => v.step(-1),
            Some(Action::FocusPrev) => v.move_focus(-1),
            Some(Action::FocusNext) => v.move_focus(1),
            Some(Action::ShrinkSegment) => self.resize(&mut v, -1),
            Some(Action::ExtendSegment) => self.resize(&mut v, 1),
            Some(Action::NextPage) => v.turn_page(1, page_size),
            Some(Action::PrevPage) => v.turn_page(-1, page_size),
            Some(Action::ToHiragana) => v.select_form(Form::Hiragana),
            Some(Action::ToKatakana) => v.select_form(Form::Katakana),
            Some(Action::ToHankaku) => v.select_form(Form::Hankaku),
            Some(Action::ToggleKana) => v.toggle_kana(),
            Some(Action::Commit) => {
                self.commit_conversion(&v);
                return State::Idle {
                    romaji: v.trailing_romaji,
                };
            }
            Some(Action::Cancel) if v.window => v.window = false,
            Some(Action::Cancel | Action::BackToComposing) => return v.into_composing(),
            Some(Action::Register) => return self.start_registering(v),
            Some(Action::Purge) => return self.start_purging(v),
            _ => {
                self.commit_conversion(&v);
                return self.idle(v.trailing_romaji, ev);
            }
        }
        State::Converting(v)
    }

    fn next_or_commit(&mut self, mut v: Converting) -> State {
        if v.focus + 1 < v.segments.len() {
            v.move_focus(1);
            return State::Converting(v);
        }
        self.commit_conversion(&v);
        State::Idle {
            romaji: v.trailing_romaji,
        }
    }

    fn start_registering(&mut self, v: Converting) -> State {
        if !v.has_stem(&v.segments[v.focus].segment) {
            return State::Converting(v);
        }
        State::Registering(Box::new(Registering {
            outer: v,
            word: String::new(),
            inner: State::default(),
            mode: *self.mode,
            context: Context::default(),
        }))
    }

    fn registering(&mut self, mut r: Box<Registering>, ev: KeyEvent) -> State {
        let inner = std::mem::take(&mut r.inner);
        let mut step = Step::new(self.engine, &mut r.mode, &mut r.context);
        let inner = step.key(inner, ev);
        let Response { handled, commit } = step.out;
        r.inner = inner;
        r.word.push_str(&commit);
        if handled {
            return State::Registering(r);
        }
        match self.action(keymap::Context::Registering, ev) {
            Some(Action::Commit) => self.register(*r),
            Some(Action::Cancel) => State::Converting(r.outer),
            Some(Action::DeleteBack) => {
                r.word.pop();
                State::Registering(r)
            }
            _ => {
                r.word.extend(inserted_char(ev));
                State::Registering(r)
            }
        }
    }

    fn register(&mut self, r: Registering) -> State {
        let Registering {
            mut outer, word, ..
        } = r;
        let converter = &self.engine.converter;
        let segment = &outer.segments[outer.focus].segment;
        let reading = outer.segment_reading(segment);
        let chosen = match outer.okuri_in(segment) {
            Some(at) => converter.register_okuri(reading, at, &word),
            None => converter.register(reading, &word),
        };
        let Some(chosen) = chosen else {
            return State::Converting(outer);
        };
        outer.select(chosen);
        self.next_or_commit(outer)
    }

    fn start_purging(&self, v: Converting) -> State {
        if self.engine.converter.remembers(&v.taught()) {
            State::Purging(v)
        } else {
            State::Converting(v)
        }
    }

    fn purging(&mut self, v: Converting, ev: KeyEvent) -> State {
        match self.action(keymap::Context::Purging, ev) {
            Some(Action::Commit) => self.purge(v),
            Some(Action::Cancel) => State::Converting(v),
            _ => State::Purging(v),
        }
    }

    fn purge(&mut self, mut v: Converting) -> State {
        self.engine.converter.forget(&v.taught());
        let Source::Kana { okuri } = v.source else {
            return self.start_abbrev_conversion(v.reading);
        };
        let end = v.segments[v.focus].segment.end;
        let mut fresh = self.reconvert(&v, end, okuri);
        v.segments[v.focus] = SegmentState::new(fresh.swap_remove(0));
        v.window = false;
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
        if c.kana.is_empty() {
            return self.feed_composing(c, base);
        }
        if !kana.continues(&c.romaji, base) {
            self.flush_composing(&mut c);
        }
        c.okuri = Okuri::Pending;
        self.feed_composing(c, base)
    }

    fn feed_composing(&mut self, mut c: Composing, ch: char) -> State {
        let fed_from = c.kana.len();
        for fed in self.engine.kana.feed(&mut c.romaji, ch) {
            match fed {
                Fed::Kana(rule) => c.push(&rule.hira),
                Fed::Raw(raw) => c.push(raw.encode_utf8(&mut [0; 4])),
            }
        }
        let triggers = &self.engine.config.convert_triggers;
        match c.okuri {
            Okuri::Kana(_) => self.convert(c),
            Okuri::None => match c.kana[fed_from..].chars().next_back() {
                Some(t) if triggers.contains(t) && c.kana.len() > t.len_utf8() => {
                    c.kana.pop();
                    self.start_conversion(c.kana, None, c.romaji, Some(t))
                }
                _ => State::Composing(c),
            },
            Okuri::Pending => State::Composing(c),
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
        self.start_conversion(reading, okuri_at, romaji, None)
    }

    fn start_conversion(
        &mut self,
        reading: String,
        okuri: Option<usize>,
        trailing_romaji: String,
        trigger: Option<char>,
    ) -> State {
        if reading.is_empty() {
            return State::default();
        }
        let segments = self.engine.converter.convert(&Request {
            reading: &reading,
            from: 0,
            first_end: None,
            okuri,
            left: self.context.left(),
        });
        State::Converting(Converting::new(
            reading,
            Source::Kana { okuri },
            segments,
            trailing_romaji,
            trigger,
        ))
    }

    fn start_abbrev_conversion(&mut self, text: String) -> State {
        if text.is_empty() {
            return State::default();
        }
        let Engine {
            config,
            converter,
            now,
            ..
        } = self.engine;
        let dates = dates::candidates(&config.date_formats, &config.time_formats, &text, now());
        let mut segment = converter.convert_abbrev(&text, self.context.left());
        segment.candidates.retain(|c| !dates.contains(&c.surface));
        let rid = segment.hiragana.rid;
        let source = Source::Abbrev {
            leading_dates: dates.len(),
        };
        let dated = dates.into_iter().map(|surface| Candidate { surface, rid });
        segment.candidates.splice(0..0, dated);
        State::Converting(Converting::new(
            text,
            source,
            vec![segment],
            String::new(),
            None,
        ))
    }

    fn resize(&mut self, v: &mut Converting, delta: isize) {
        let Source::Kana { okuri } = v.source else {
            return;
        };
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
        let fresh = self.reconvert(v, end, okuri);
        v.segments.truncate(v.focus);
        v.segments.extend(fresh.into_iter().map(SegmentState::new));
        v.window = false;
    }

    /// Converts the reading again from the focused bunsetsu's start, with its first bunsetsu
    /// ending at `end`, after the bunsetsu before it as selected.
    fn reconvert(&self, v: &Converting, end: usize, okuri: Option<usize>) -> Vec<Segment> {
        let left = match v.focus.checked_sub(1) {
            Some(prev) => v.segments[prev].candidate().as_left(),
            None => self.context.left(),
        };
        self.engine.converter.convert(&Request {
            reading: &v.reading,
            from: v.segments[v.focus].segment.start,
            first_end: Some(end),
            okuri,
            left,
        })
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
        let converter = &self.engine.converter;
        match v.source {
            Source::Kana { .. } => {
                let chosen: Vec<Committed> = v
                    .segments
                    .iter()
                    .map(|s| Committed {
                        reading: v.segment_reading(&s.segment),
                        okuri: v.okuri_in(&s.segment),
                        candidate: s.candidate(),
                    })
                    .collect();
                converter.commit(self.context, &chosen);
            }
            Source::Abbrev { leading_dates } => {
                let segment = &v.segments[0];
                if segment.selected < leading_dates {
                    converter.commit_direct(self.context, &segment.candidate().surface);
                } else {
                    converter.commit_abbrev(self.context, &v.reading, segment.candidate());
                }
            }
        }
        for s in &v.segments {
            self.out.commit.push_str(&s.candidate().surface);
        }
        if let Some(t) = v.trigger {
            let trigger = self.form().convert(&t.to_string());
            self.commit_direct(&trigger);
        }
    }

    fn commit_direct(&mut self, text: &str) {
        self.out.commit.push_str(text);
        self.engine.converter.commit_direct(self.context, text);
    }

    fn pass(&mut self, ev: KeyEvent) {
        self.out.handled = false;
        match inserted_char(ev) {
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

    fn action(&self, context: keymap::Context, ev: KeyEvent) -> Option<Action> {
        self.engine.config.keymap.action(context, ev)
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
    fn new(
        reading: String,
        source: Source,
        segments: Vec<Segment>,
        trailing_romaji: String,
        trigger: Option<char>,
    ) -> Self {
        Converting {
            reading,
            source,
            segments: segments.into_iter().map(SegmentState::new).collect(),
            focus: 0,
            window: false,
            trailing_romaji,
            trigger,
        }
    }

    fn segment_reading(&self, segment: &Segment) -> &str {
        char_slice(&self.reading, segment.start, segment.end)
    }

    fn okuri_in(&self, segment: &Segment) -> Option<usize> {
        let Source::Kana { okuri } = self.source else {
            return None;
        };
        okuri
            .filter(|&at| segment.start < at && at < segment.end)
            .map(|at| at - segment.start)
    }

    fn taught(&self) -> Taught<'_> {
        let seg = &self.segments[self.focus];
        let surface = &seg.candidate().surface;
        match self.source {
            Source::Kana { .. } => Taught::Kana {
                reading: self.segment_reading(&seg.segment),
                okuri: self.okuri_in(&seg.segment),
                surface,
            },
            Source::Abbrev { .. } => Taught::Abbrev {
                text: &self.reading,
                surface,
            },
        }
    }

    fn has_stem(&self, segment: &Segment) -> bool {
        !matches!(self.source, Source::Kana { okuri: Some(at) } if segment.start >= at)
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

    fn try_pick(&mut self, index: usize, page_size: usize) -> bool {
        let seg = self.focused();
        let chosen = seg.selected / page_size * page_size + index;
        let found = chosen < seg.segment.candidates.len();
        if found {
            seg.selected = chosen;
        }
        found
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
        let Segment {
            hiragana, katakana, ..
        } = &self.segments[self.focus].segment;
        let chosen = match form {
            Form::Hiragana => hiragana.clone(),
            Form::Katakana => katakana.clone(),
            Form::Hankaku => Candidate {
                surface: form.convert(&hiragana.surface),
                ..katakana.clone()
            },
        };
        self.select(chosen);
    }

    fn select(&mut self, chosen: Candidate) {
        let seg = &mut self.segments[self.focus];
        let candidates = &mut seg.segment.candidates;
        seg.selected = match candidates.iter().position(|c| c.surface == chosen.surface) {
            Some(i) => i,
            None => {
                candidates.push(chosen);
                candidates.len() - 1
            }
        };
        self.window = false;
    }

    fn toggle_kana(&mut self) {
        let seg = &self.segments[self.focus];
        let form = if seg.candidate().surface == seg.segment.katakana.surface {
            Form::Hiragana
        } else {
            Form::Katakana
        };
        self.select_form(form);
    }

    fn into_composing(self) -> State {
        let (kana, okuri) = match self.source {
            Source::Abbrev { .. } => return State::Abbrev(self.reading),
            Source::Kana { okuri: Some(at) } => {
                let stem = char_slice(&self.reading, 0, at).len();
                (
                    self.reading[..stem].to_string(),
                    Okuri::Kana(self.reading[stem..].to_string()),
                )
            }
            Source::Kana { okuri: None } => (self.reading, Okuri::None),
        };
        State::Composing(Composing {
            kana,
            romaji: self.trailing_romaji,
            okuri,
        })
    }

    fn preedit(
        &self,
        form: Form,
        focused: Vec<PreeditSpan>,
        cursor_in_focused: usize,
    ) -> (Vec<PreeditSpan>, usize) {
        let input = |text: String| PreeditSpan {
            text,
            style: SpanStyle::Input,
        };
        let converted = |seg: &SegmentState| PreeditSpan {
            text: seg.candidate().surface.clone(),
            style: SpanStyle::Converted,
        };
        let mut spans = vec![input("▼".into())];
        spans.extend(self.segments[..self.focus].iter().map(converted));
        let before: usize = spans.iter().map(|s| s.text.chars().count()).sum();
        spans.extend(focused);
        spans.extend(self.segments[self.focus + 1..].iter().map(converted));
        if let Some(t) = self.trigger {
            spans.push(input(form.convert(&t.to_string())));
        }
        if !self.trailing_romaji.is_empty() {
            spans.push(input(self.trailing_romaji.clone()));
        }
        (spans, before + cursor_in_focused)
    }

    fn focused_reading(&self, form: Form) -> String {
        let segment = &self.segments[self.focus].segment;
        let reading = self.segment_reading(segment);
        match (self.source, self.okuri_in(segment)) {
            (Source::Abbrev { .. }, _) => reading.to_string(),
            (Source::Kana { .. }, None) => form.convert(reading),
            (Source::Kana { .. }, Some(at)) => {
                let stem = char_slice(reading, 0, at);
                let okurigana = &reading[stem.len()..];
                format!("{}*{}", form.convert(stem), form.convert(okurigana))
            }
        }
    }

    fn candidate_list(&self, labels: &CandidateLabels) -> CandidateList {
        let page_size = labels.page_size();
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
            labels: labels
                .chars()
                .take(last - first)
                .map(String::from)
                .collect(),
            selected: seg.selected - first,
            page,
            pages: candidates.len().div_ceil(page_size),
        }
    }
}

impl State {
    pub(super) fn view(&self, mode: InputMode, labels: &CandidateLabels) -> View {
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
            State::Abbrev(text) => {
                let text = format!("▽{text}");
                let cursor = text.chars().count();
                (vec![input(text)], cursor, None)
            }
            State::Converting(v) => {
                let text = v.segments[v.focus].candidate().surface.clone();
                let width = text.chars().count();
                let focused = PreeditSpan {
                    text,
                    style: SpanStyle::Focused,
                };
                let (spans, cursor) = v.preedit(form, vec![focused], width);
                (spans, cursor, v.window.then(|| v.candidate_list(labels)))
            }
            State::Purging(v) => {
                let surface = &v.segments[v.focus].candidate().surface;
                let prompt = format!("[削除 {}: {surface} (y/n)]", v.focused_reading(form));
                let width = prompt.chars().count();
                let (spans, cursor) = v.preedit(form, vec![input(prompt)], width);
                (spans, cursor, None)
            }
            State::Registering(r) => {
                let inner = r.inner.view(r.mode, labels);
                let prompt = format!("[{}: {}", r.outer.focused_reading(form), r.word);
                let width = prompt.chars().count() + inner.cursor;
                let mut focused = vec![input(prompt)];
                focused.extend(inner.preedit);
                focused.push(input("]".into()));
                let (preedit, cursor) = r.outer.preedit(form, focused, width);
                return View {
                    mode: inner.mode,
                    preedit,
                    cursor,
                    candidates: inner.candidates,
                };
            }
        };
        View {
            mode,
            preedit,
            cursor,
            candidates,
        }
    }

    pub(super) fn mode(&self, outer: InputMode) -> InputMode {
        match self {
            State::Registering(r) => r.inner.mode(r.mode),
            _ => outer,
        }
    }
}

fn char_slice(s: &str, start: usize, end: usize) -> &str {
    let byte = |n: usize| s.char_indices().nth(n).map_or(s.len(), |(i, _)| i);
    &s[byte(start)..byte(end)]
}
