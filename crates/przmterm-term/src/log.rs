//! Plain-text session logs.
//!
//! [`TextLog`] turns the raw byte stream from the remote side into readable
//! lines: escape sequences are dropped, `\r\n` becomes `\n`, backspace erases
//! and a bare `\r` (progress bars, `--More--` prompts) starts the line again.
//! With a [`Stamp`], each line starts with the time its first character
//! arrived.

use std::fmt::Write as _;
use std::time::SystemTime;

use chrono::format::{Item, StrftimeItems};
use vte::{Params, Parser, Perform};

/// The time at the start of each log line: a strftime format, in local
/// time or UTC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    format: String,
    utc: bool,
}

impl Stamp {
    /// A stamp in `format` (strftime codes), or what is wrong with it.
    pub fn new(format: &str, utc: bool) -> Result<Self, String> {
        check_format(format)?;
        Ok(Self {
            format: format.to_string(),
            utc,
        })
    }

    /// `at` as the stamp shows it.
    pub fn format(&self, at: SystemTime) -> String {
        let mut out = String::new();
        // Written, not `to_string`: a code the time cannot fill fails
        // here instead of panicking.
        let written = if self.utc {
            let at: chrono::DateTime<chrono::Utc> = at.into();
            write!(out, "{}", at.format(&self.format))
        } else {
            let at: chrono::DateTime<chrono::Local> = at.into();
            write!(out, "{}", at.format(&self.format))
        };
        if written.is_err() {
            out.clear();
        }
        out
    }
}

/// Whether `format` is a time format chrono can show: not empty, and every
/// `%` code known.
pub fn check_format(format: &str) -> Result<(), String> {
    if format.trim().is_empty() {
        return Err("Empty: give a format such as [%H:%M:%S]".into());
    }
    if StrftimeItems::new(format).any(|item| matches!(item, Item::Error)) {
        return Err("Unknown % code: see the codes listed by (?)".into());
    }
    Ok(())
}

/// Converts terminal output to log text.
pub struct TextLog {
    parser: Parser,
    sink: Sink,
}

#[derive(Default)]
struct Sink {
    line: String,
    out: String,
    carriage_return: bool,
    stamp: Option<Stamp>,
    /// When the line's first character arrived (kept across a bare `\r`).
    line_time: Option<SystemTime>,
    /// When the bytes being read arrived.
    now: Option<SystemTime>,
}

impl Sink {
    fn end_line(&mut self) {
        if let Some(stamp) = &self.stamp {
            let at = self.line_time.or(self.now).unwrap_or_else(SystemTime::now);
            self.out.push_str(&stamp.format(at));
            if !self.line.trim_end().is_empty() {
                self.out.push(' ');
            }
        }
        self.out.push_str(self.line.trim_end());
        self.out.push('\n');
        self.line.clear();
        self.carriage_return = false;
        self.line_time = None;
    }

    /// Something of the line arrived: its time, if it is the first.
    fn started(&mut self) {
        if self.line_time.is_none() {
            self.line_time = self.now;
        }
    }
}

impl Perform for Sink {
    fn print(&mut self, c: char) {
        if self.carriage_return {
            self.line.clear();
            self.carriage_return = false;
        }
        self.started();
        self.line.push(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' => self.end_line(),
            b'\r' => self.carriage_return = true,
            0x08 => {
                self.line.pop();
            }
            b'\t' => {
                self.started();
                self.line.push('\t');
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, _: &Params, _: &[u8], _: bool, action: char) {
        // Erase-in-line after a carriage return is how many devices redraw a line.
        if action == 'K' && self.carriage_return {
            self.line.clear();
        }
    }
}

impl Default for TextLog {
    fn default() -> Self {
        Self::new()
    }
}

impl TextLog {
    pub fn new() -> Self {
        Self::stamped(None)
    }

    /// A log whose lines start with `stamp`'s time, if given.
    pub fn stamped(stamp: Option<Stamp>) -> Self {
        Self {
            parser: Parser::new(),
            sink: Sink {
                stamp,
                ..Sink::default()
            },
        }
    }

    /// Feeds output and returns the lines completed so far.
    pub fn feed(&mut self, bytes: &[u8]) -> String {
        self.feed_at(bytes, SystemTime::now())
    }

    /// [`TextLog::feed`] with the time `bytes` arrived, for the stamps.
    pub fn feed_at(&mut self, bytes: &[u8], at: SystemTime) -> String {
        self.sink.now = Some(at);
        self.parser.advance(&mut self.sink, bytes);
        std::mem::take(&mut self.sink.out)
    }

    /// Returns the unfinished last line, if any (call when the log closes).
    pub fn finish(&mut self) -> String {
        if self.sink.line.is_empty() {
            String::new()
        } else {
            self.sink.end_line();
            std::mem::take(&mut self.sink.out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_escapes_and_normalises_line_ends() {
        let mut log = TextLog::new();
        let out = log.feed(b"\x1b[1;32mok\x1b[0m done\r\nnext");
        assert_eq!(out, "ok done\n");
        assert_eq!(log.feed(b" line\r\n"), "next line\n");
        assert_eq!(log.finish(), "");
    }

    #[test]
    fn carriage_return_and_backspace_overwrite() {
        let mut log = TextLog::new();
        let out = log.feed(b"10%\r20%\r100%\r\nabcX\x08d\r\n");
        assert_eq!(out, "100%\nabcd\n");
    }

    #[test]
    fn more_prompt_erased_by_device_is_dropped() {
        let mut log = TextLog::new();
        let out = log.feed(b"line 1\r\n --More-- \r\x1b[Kline 2\r\n");
        assert_eq!(out, "line 1\nline 2\n");
    }

    #[test]
    fn finish_flushes_partial_line() {
        let mut log = TextLog::new();
        assert_eq!(log.feed(b"router# "), "");
        assert_eq!(log.finish(), "router#\n");
    }

    use std::time::{Duration, UNIX_EPOCH};

    /// 2026-11-28 20:49:03 UTC plus `secs`.
    fn at(secs: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_795_898_943 + secs)
    }

    fn utc_log() -> TextLog {
        TextLog::stamped(Some(Stamp::new("[%H:%M:%S]", true).unwrap()))
    }

    #[test]
    fn each_line_starts_with_its_time() {
        let mut log = utc_log();
        let out = log.feed_at(b"router# show clock\r\n20:49 UTC\r\n", at(0));
        assert_eq!(out, "[20:49:03] router# show clock\n[20:49:03] 20:49 UTC\n");
    }

    #[test]
    fn a_line_split_across_reads_has_the_time_of_its_first_part() {
        let mut log = utc_log();
        assert_eq!(log.feed_at(b"Gigabit", at(0)), "");
        assert_eq!(log.feed_at(b"Ethernet0/1 up", at(5)), "");
        assert_eq!(
            log.feed_at(b"\r\nnext", at(9)),
            "[20:49:03] GigabitEthernet0/1 up\n"
        );
        assert_eq!(log.feed_at(b"\r\n", at(12)), "[20:49:12] next\n");
    }

    #[test]
    fn a_read_ending_on_the_line_end_starts_the_next_line_fresh() {
        let mut log = utc_log();
        assert_eq!(log.feed_at(b"one\n", at(0)), "[20:49:03] one\n");
        assert_eq!(log.feed_at(b"two\r", at(4)), "");
        // \r\n split across reads is one line end.
        assert_eq!(log.feed_at(b"\n", at(8)), "[20:49:07] two\n");
    }

    #[test]
    fn a_bare_carriage_return_keeps_the_line_time() {
        let mut log = utc_log();
        assert_eq!(log.feed_at(b"10%\r", at(0)), "");
        assert_eq!(log.feed_at(b"100%\r\n", at(30)), "[20:49:03] 100%\n");
    }

    #[test]
    fn empty_lines_are_stamped_without_a_trailing_space() {
        let mut log = utc_log();
        let out = log.feed_at(b"a\r\n\r\nb\r\n", at(0));
        assert_eq!(out, "[20:49:03] a\n[20:49:03]\n[20:49:03] b\n");
    }

    #[test]
    fn a_character_cut_between_reads_stays_whole() {
        let mut log = utc_log();
        let bytes = "ação\r\n".as_bytes();
        // "ç" is two bytes: cut between them.
        assert_eq!(log.feed_at(&bytes[..2], at(0)), "");
        assert_eq!(log.feed_at(&bytes[2..], at(1)), "[20:49:03] ação\n");
    }

    #[test]
    fn without_a_stamp_the_text_is_unchanged() {
        let input: &[u8] = b"\x1b[1mok\x1b[0m\r\n\r\n10%\r100%\r\n  \tx\x08y \r\nrouter# ";
        let mut plain = TextLog::new();
        let mut stamped_off = TextLog::stamped(None);
        let a = plain.feed(input) + &plain.finish();
        let b = stamped_off.feed_at(input, at(0)) + &stamped_off.finish();
        assert_eq!(a, b);
        assert_eq!(a, "ok\n\n100%\n  \ty\nrouter#\n");
    }

    #[test]
    fn the_unfinished_line_is_stamped_when_the_log_closes() {
        let mut log = utc_log();
        assert_eq!(log.feed_at(b"router# ", at(2)), "");
        assert_eq!(log.finish(), "[20:49:05] router#\n");
    }

    #[test]
    fn wrong_formats_are_refused() {
        assert!(check_format("[%Y-%m-%d %H:%M:%S]").is_ok());
        assert!(check_format("%Y-%m-%dT%H:%M:%S%.3f%:z").is_ok());
        assert!(check_format("[%Q]").is_err(), "unknown code");
        assert!(check_format("%").is_err(), "lone %");
        assert!(check_format("  ").is_err(), "empty");
        assert!(Stamp::new("%Q", false).is_err());
    }

    #[test]
    fn utc_and_local_time() {
        let utc = Stamp::new("%Y-%m-%d %H:%M:%S %:z", true).unwrap();
        assert_eq!(utc.format(at(0)), "2026-11-28 20:49:03 +00:00");
        let local = Stamp::new("%Y-%m-%d %H:%M:%S %:z", false).unwrap();
        let expected = chrono::DateTime::<chrono::Local>::from(at(0))
            .format("%Y-%m-%d %H:%M:%S %:z")
            .to_string();
        assert_eq!(local.format(at(0)), expected);
    }
}
