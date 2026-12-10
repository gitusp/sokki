use crate::session::InputMode;

/// Everything a frontend draws for a session. Rebuilt after every key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub mode: InputMode,
    /// Marked text, markers such as `▽` and `▼` included. Empty when nothing is being composed.
    pub preedit: Vec<PreeditSpan>,
    /// Caret position in chars from the start of the preedit.
    pub cursor: usize,
    pub candidates: Option<CandidateList>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreeditSpan {
    pub text: String,
    pub style: SpanStyle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanStyle {
    /// Pending romaji, the `▽` composition, markers, and the `convert_triggers` char after the
    /// last bunsetsu.
    Input,
    /// A converted bunsetsu that does not have focus.
    Converted,
    /// The converted bunsetsu that has focus.
    Focused,
}

/// The candidate window for the focused bunsetsu, one page at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateList {
    /// Candidates on the current page.
    pub items: Vec<String>,
    /// The key that picks each of `items`, from `candidate_labels` in the config.
    pub labels: Vec<String>,
    /// Index into `items` of the selected candidate.
    pub selected: usize,
    pub page: usize,
    pub pages: usize,
}

impl View {
    pub fn preedit_text(&self) -> String {
        self.preedit.iter().map(|s| s.text.as_str()).collect()
    }
}
