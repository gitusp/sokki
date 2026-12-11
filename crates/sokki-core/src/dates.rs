use jiff::ToSpan;
use jiff::civil::{DateTime, datetime};
use jiff::fmt::strtime;

#[derive(Clone, Copy)]
enum When {
    Day(i64),
    Now,
}

const READINGS: [(&str, When); 4] = [
    ("today", When::Day(0)),
    ("yesterday", When::Day(-1)),
    ("tomorrow", When::Day(1)),
    ("now", When::Now),
];

const ANY_DATETIME: DateTime = datetime(2000, 1, 1, 0, 0, 0, 0);

const WEEKDAYS: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];

/// A strftime pattern for a local date and time. `%a` is the weekday as 月 to 日, `%A` as
/// 月曜日 to 日曜日, and `%p` is 午前 or 午後. The other conversions are jiff's.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "String")]
pub struct DateFormat(String);

impl TryFrom<String> for DateFormat {
    type Error = String;

    fn try_from(pattern: String) -> Result<Self, String> {
        match render(&pattern, ANY_DATETIME) {
            Ok(_) => Ok(DateFormat(pattern)),
            Err(e) => Err(format!(
                "{pattern:?} cannot format a local date and time: {e}"
            )),
        }
    }
}

pub(crate) fn default_date_formats() -> Vec<DateFormat> {
    ["%Y-%m-%d", "%Y/%m/%d", "%Y年%-m月%-d日(%a)"]
        .map(|p| DateFormat(p.into()))
        .into()
}

pub(crate) fn default_time_formats() -> Vec<DateFormat> {
    ["%H:%M", "%-H時%-M分"].map(|p| DateFormat(p.into())).into()
}

pub(crate) fn local_now() -> DateTime {
    jiff::ZonedDateTime::now().datetime()
}

/// The dates or times an abbrev `text` names, one per format and in their order. `text`
/// matches a reading in any ASCII case. Any other text names none.
pub(crate) fn candidates(
    date_formats: &[DateFormat],
    time_formats: &[DateFormat],
    text: &str,
    now: DateTime,
) -> Vec<String> {
    let Some(&(_, when)) = READINGS
        .iter()
        .find(|(reading, _)| reading.eq_ignore_ascii_case(text))
    else {
        return Vec::new();
    };
    let (formats, at) = match when {
        When::Day(days) => (date_formats, now.saturating_add(days.days())),
        When::Now => (time_formats, now),
    };
    formats
        .iter()
        .filter_map(|format| render(&format.0, at).ok())
        .collect()
}

fn render(pattern: &str, at: DateTime) -> Result<String, jiff::Error> {
    let weekday = WEEKDAYS[at.weekday().to_monday_zero_offset() as usize];
    let mut jiff_pattern = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            jiff_pattern.push(c);
            continue;
        }
        match chars.next() {
            Some('a') => jiff_pattern.push_str(weekday),
            Some('A') => {
                jiff_pattern.push_str(weekday);
                jiff_pattern.push_str("曜日");
            }
            Some('p') => jiff_pattern.push_str(if at.hour() < 12 { "午前" } else { "午後" }),
            Some(next) => {
                jiff_pattern.push('%');
                jiff_pattern.push(next);
            }
            None => jiff_pattern.push('%'),
        }
    }
    strtime::format(&jiff_pattern, at)
}
