use jiff::civil::DateTime;

pub(crate) fn local_now() -> DateTime {
    jiff::ZonedDateTime::now().datetime()
}
