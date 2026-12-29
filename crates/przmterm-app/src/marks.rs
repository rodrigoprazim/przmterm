//! What a pane marks in its text: the session's own highlights (set for
//! this session only, while it is open) and the matches of a search.
//!
//! Both are painted over everything else, the program's own colours
//! included: a highlight is there to be seen.

use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use przmterm_core::keywords::{Keyword, KeywordSet, format_color};
use przmterm_term::search::{self, Hit, Pattern};
use przmterm_term::{Screen, Terminal};

/// Marker colours (neon, to stand out in a log), in the order new
/// highlights take them.
pub const COLORS: [(&str, [u8; 3]); 8] = [
    ("Yellow", [0xff, 0xf0, 0x1f]),
    ("Green", [0x39, 0xff, 0x14]),
    ("Cyan", [0x00, 0xf0, 0xff]),
    ("Pink", [0xff, 0x2e, 0xb4]),
    ("Orange", [0xff, 0x8c, 0x1a]),
    ("Purple", [0xbc, 0x13, 0xfe]),
    ("Red", [0xff, 0x31, 0x31]),
    ("Blue", [0x1f, 0x51, 0xff]),
];

/// The matches of a search, and the one being looked at.
pub const FOUND: [u8; 3] = [0x8a, 0x6d, 0x1f];
pub const FOUND_CURRENT: [u8; 3] = [0xff, 0x9f, 0x1c];

/// New output and the screen are searched again at most this often while
/// output comes in (at once in tests).
const REFRESH: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 300 });
/// Time a frame gives to the history not searched yet, so a new search of
/// a long history never holds the window up.
const BUDGET: Duration = Duration::from_millis(6);
/// The same for a count of every match, asked for and waited on: more, and
/// still a frame the window keeps up with.
const COUNT_BUDGET: Duration = Duration::from_millis(12);
/// Rows of history searched in one go, before the time is looked at.
const CHUNK: usize = 2_000;
/// The most matches kept, the newest: more is shown as `19999+`, as an
/// editor does. Nobody steps through more one by one, and every frame goes
/// through those kept.
pub const MOST_FOUND: usize = 19_999;

/// Something found at a row: the row (a combined index as found), and how
/// it follows when older history goes.
trait AtRow {
    fn row(&self) -> usize;
    /// The history above it lost `by` rows.
    fn up(&mut self, by: usize);
}

impl AtRow for Hit {
    fn row(&self) -> usize {
        self.start.0
    }

    fn up(&mut self, by: usize) {
        self.start.0 -= by;
        self.end.0 -= by;
        // A line whose first rows went keeps what is left of it.
        self.line = self.line.start.saturating_sub(by)..self.line.end - by;
    }
}

/// How many matches a row holds, for a count of them all.
#[derive(Debug, Clone, Copy)]
struct RowCount {
    row: usize,
    n: usize,
}

impl AtRow for RowCount {
    fn row(&self) -> usize {
        self.row
    }

    fn up(&mut self, by: usize) {
        self.row -= by;
    }
}

/// A highlight on the scroll bar: its row and colour.
#[derive(Debug, Clone, Copy)]
struct Tick {
    row: usize,
    color: [u8; 3],
}

impl AtRow for Tick {
    fn row(&self) -> usize {
        self.row
    }

    fn up(&mut self, by: usize) {
        self.row -= by;
    }
}

/// What is found in the whole history, kept: rows that left the screen do
/// not change, so as output comes in only they and the screen are searched,
/// and a new search goes through the older history a few milliseconds a
/// frame, newest first. Searching the whole history again at each key or
/// each burst of output stalled the window when the history was long.
struct Scan<T> {
    started: bool,
    /// The history base the rows are counted from.
    base: u64,
    /// [`Screen::rewrites`] when it started: a new one starts it over.
    rewrites: u64,
    /// The history rows searched: `low..high`, each the start of a line.
    low: usize,
    high: usize,
    /// What is in `low..high`, in order.
    history: VecDeque<T>,
    /// What is from `high` on (the screen, and a line that runs onto it),
    /// found again when the contents change.
    screen: Vec<T>,
    /// The contents the screen part was found in, and when.
    generation: u64,
    at: Option<Instant>,
    /// Older matches were left out (past `most`): rows below this held
    /// some.
    left_out_to: usize,
    /// The most kept: [`MOST_FOUND`], or no limit for a count.
    most: usize,
    /// Time a frame gives to the older history.
    budget: Duration,
    /// The history rows there were to search when it started.
    to_search: usize,
}

impl<T> Default for Scan<T> {
    fn default() -> Self {
        Self {
            started: false,
            base: 0,
            rewrites: 0,
            low: 0,
            high: 0,
            history: VecDeque::new(),
            screen: Vec::new(),
            generation: 0,
            at: None,
            left_out_to: 0,
            most: MOST_FOUND,
            budget: BUDGET,
            to_search: 0,
        }
    }
}

impl<T: AtRow> Scan<T> {
    /// Whether the whole history has been searched.
    fn complete(&self) -> bool {
        self.started && self.low == 0
    }

    /// How much of the older history is searched, from 0 to 1.
    fn progress(&self) -> f32 {
        if !self.started {
            return 0.0;
        }
        if self.to_search == 0 {
            return 1.0;
        }
        1.0 - self.low.min(self.to_search) as f32 / self.to_search as f32
    }

    /// Whether older matches were left out, past [`MOST_FOUND`].
    fn left_out(&self) -> bool {
        self.left_out_to > 0
    }

    /// Leaves out the oldest kept beyond the most.
    fn keep_newest(&mut self) {
        while self.len() > self.most {
            let Some(t) = self.history.pop_front() else {
                break;
            };
            self.left_out_to = self.left_out_to.max(t.row() + 1);
        }
    }

    fn len(&self) -> usize {
        self.history.len() + self.screen.len()
    }

    fn get(&self, i: usize) -> Option<&T> {
        match i.checked_sub(self.history.len()) {
            None => self.history.get(i),
            Some(i) => self.screen.get(i),
        }
    }

    fn iter(&self) -> impl Iterator<Item = &T> {
        self.history.iter().chain(&self.screen)
    }

    /// Brings it up to date with `find`, which gives what is in the lines
    /// that touch some rows, in order. A repaint is asked for while there is
    /// more to do.
    fn refresh(
        &mut self,
        term: &Terminal,
        ctx: &eframe::egui::Context,
        find: impl Fn(&Screen, Range<usize>) -> Vec<T>,
    ) {
        let screen = term.screen();
        let fresh = !self.started
            || self.rewrites != screen.rewrites()
            || screen.history_base() < self.base;
        if fresh {
            let top = search::line_start(screen, screen.scrollback_len());
            *self = Self {
                started: true,
                base: screen.history_base(),
                rewrites: screen.rewrites(),
                low: top,
                high: top,
                most: self.most,
                budget: self.budget,
                to_search: top,
                ..Self::default()
            };
        }
        // The oldest history went: what was found in it goes too.
        let gone = (screen.history_base() - self.base) as usize;
        if gone > 0 {
            self.base = screen.history_base();
            while self.history.front().is_some_and(|t| t.row() < gone) {
                self.history.pop_front();
            }
            for t in &mut self.history {
                t.up(gone);
            }
            self.low = self.low.saturating_sub(gone);
            self.high = self.high.saturating_sub(gone);
            self.left_out_to = self.left_out_to.saturating_sub(gone);
        }
        // Rows that left the screen, and the screen: when the contents
        // changed, at most every REFRESH.
        if fresh || gone > 0 || self.generation != term.generation() {
            let wait = self
                .at
                .map_or(Duration::ZERO, |at| REFRESH.saturating_sub(at.elapsed()));
            if !fresh && gone == 0 && !wait.is_zero() {
                ctx.request_repaint_after(wait);
            } else {
                let top = search::line_start(screen, screen.scrollback_len()).max(self.high);
                if top > self.high {
                    self.history.extend(find(screen, self.high..top));
                    self.high = top;
                }
                self.screen = find(screen, self.high..screen.total_lines());
                self.keep_newest();
                self.generation = term.generation();
                self.at = Some(Instant::now());
            }
        }
        // The older history, newest first, a few milliseconds a frame.
        let until = Instant::now() + self.budget;
        while self.low > 0 && Instant::now() < until {
            let from = search::line_start(screen, self.low.saturating_sub(CHUNK));
            for t in find(screen, from..self.low).into_iter().rev() {
                if self.len() < self.most {
                    self.history.push_front(t);
                } else {
                    // Full: what is older is left out, and not looked for.
                    self.left_out_to = self.left_out_to.max(t.row() + 1);
                    self.low = 0;
                }
            }
            if self.low > 0 {
                self.low = from;
            }
        }
        if self.low > 0 {
            ctx.request_repaint();
        }
    }
}

/// Text that reads on `bg`: near black on light colours, white on dark.
pub fn contrast([r, g, b]: [u8; 3]) -> [u8; 3] {
    let lum = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if lum > 140.0 {
        [0x14, 0x14, 0x14]
    } else {
        [0xff, 0xff, 0xff]
    }
}

/// One highlight of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub text: String,
    pub regex: bool,
    pub match_case: bool,
    pub color: [u8; 3],
    /// The whole line, not only the text.
    pub whole_line: bool,
    pub on: bool,
    /// Mark the tab when the text turns up while it is not looked at.
    pub alert: bool,
}

impl Rule {
    pub fn new(text: &str, regex: bool, match_case: bool, color: [u8; 3]) -> Rule {
        Rule {
            text: text.to_string(),
            regex,
            match_case,
            color,
            whole_line: false,
            on: true,
            alert: true,
        }
    }
}

/// A session's highlights, compiled.
#[derive(Default)]
pub struct Highlights {
    rules: Vec<Rule>,
    compiled: Vec<Result<Option<Pattern>, String>>,
    /// Changes with every change, so work done with them can tell.
    version: u64,
}

impl Highlights {
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    pub fn set(&mut self, rules: Vec<Rule>) {
        if rules == self.rules {
            return;
        }
        self.compiled = rules
            .iter()
            .map(|r| Pattern::new(&r.text, r.regex, r.match_case))
            .collect();
        self.rules = rules;
        self.version += 1;
    }

    pub fn add(&mut self, rule: Rule) {
        let mut rules = self.rules.clone();
        rules.push(rule);
        self.set(rules);
    }

    /// Why rule `i` cannot be used (a regular expression that does not
    /// compile).
    pub fn error(&self, i: usize) -> Option<&str> {
        self.compiled.get(i)?.as_ref().err().map(String::as_str)
    }

    /// The rules switched on that can be used.
    pub fn active(&self) -> impl Iterator<Item = (&Rule, &Pattern)> {
        self.rules
            .iter()
            .zip(&self.compiled)
            .filter(|(r, _)| r.on)
            .filter_map(|(r, p)| Some((r, p.as_ref().ok()?.as_ref()?)))
    }

    /// How many are switched on and usable.
    pub fn count(&self) -> usize {
        self.active().count()
    }

    /// The colour a new highlight takes: the first not in use.
    pub fn next_color(&self) -> [u8; 3] {
        COLORS
            .iter()
            .map(|(_, c)| *c)
            .find(|c| !self.rules.iter().any(|r| r.color == *c))
            .unwrap_or(COLORS[self.rules.len() % COLORS.len()].1)
    }

    fn alerting(&self) -> bool {
        self.active().any(|(r, _)| r.alert)
    }
}

/// Cells to paint: a combined row index, its columns (inclusive; `MAX`
/// to the end) and the colours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paint {
    pub index: usize,
    pub cols: (usize, usize),
    pub bg: [u8; 3],
    pub fg: [u8; 3],
}

/// The paint of the highlights on the rows `rows`: whole lines first, so
/// marked text shows on a marked line.
pub fn highlight_paints(
    screen: &Screen,
    highlights: &Highlights,
    rows: std::ops::Range<usize>,
) -> Vec<Paint> {
    let mut lines = Vec::new();
    let mut texts = Vec::new();
    for (rule, pattern) in highlights.active() {
        let fg = contrast(rule.color);
        let mut last_line = None;
        for hit in search::search(screen, pattern, rows.clone()) {
            if rule.whole_line {
                if last_line == Some(hit.line.start) {
                    continue;
                }
                last_line = Some(hit.line.start);
                for index in hit.line.clone() {
                    if rows.contains(&index) {
                        lines.push(Paint {
                            index,
                            cols: (0, usize::MAX),
                            bg: rule.color,
                            fg,
                        });
                    }
                }
            } else {
                for index in hit.start.0..=hit.end.0 {
                    if let (true, Some(cols)) = (rows.contains(&index), hit.cols_in(index)) {
                        texts.push(Paint {
                            index,
                            cols,
                            bg: rule.color,
                            fg,
                        });
                    }
                }
            }
        }
    }
    lines.extend(texts);
    lines
}

/// Cells framed: a combined row index and its columns (inclusive).
pub type Frame = (usize, (usize, usize));

/// The matches of a search in one pane.
#[derive(Default)]
pub struct Found {
    pattern: Option<Rc<Pattern>>,
    hits: Scan<Hit>,
    /// All the matches counted, when asked for: past the most kept.
    count: Option<Scan<RowCount>>,
    /// The match looked at: its line (with the history base) and column.
    current: Option<(u64, usize)>,
}

impl Found {
    pub fn searching(&self) -> bool {
        self.pattern.is_some()
    }

    /// Searches for `pattern` from now on (`None`: stops).
    pub fn set_pattern(&mut self, pattern: Option<Rc<Pattern>>) {
        let same = match (&self.pattern, &pattern) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.pattern = pattern;
            self.hits = Scan::default();
            self.count = None;
            self.current = None;
        }
    }

    /// Counts every match in the history, past the most kept; it keeps
    /// count as output comes in, until the search changes.
    pub fn count_all(&mut self) {
        if self.pattern.is_some() && self.count.is_none() {
            self.count = Some(Scan {
                most: usize::MAX,
                budget: COUNT_BUDGET,
                ..Scan::default()
            });
        }
    }

    /// Stops counting.
    pub fn stop_count(&mut self) {
        self.count = None;
    }

    /// How far a count has gone, from 0 to 1 (none: not counting).
    pub fn count_progress(&self) -> Option<f32> {
        self.count.as_ref().map(Scan::progress)
    }

    /// The count of every match: `None` if not asked for, `Some(None)`
    /// while counting.
    pub fn counted(&self) -> Option<Option<usize>> {
        let count = self.count.as_ref()?;
        Some(count.complete().then(|| count.iter().map(|c| c.n).sum()))
    }

    /// Brings the matches up to date (see [`Scan`]).
    pub fn refresh(&mut self, term: &Terminal, ctx: &eframe::egui::Context) {
        let Some(pattern) = &self.pattern else {
            return;
        };
        self.hits.refresh(term, ctx, |screen, rows| {
            search::search(screen, pattern, rows)
        });
        if let Some(count) = &mut self.count {
            count.refresh(term, ctx, |screen, rows| {
                let mut rows_found: Vec<RowCount> = Vec::new();
                for hit in search::search(screen, pattern, rows) {
                    match rows_found.last_mut() {
                        Some(last) if last.row == hit.start.0 => last.n += 1,
                        _ => rows_found.push(RowCount {
                            row: hit.start.0,
                            n: 1,
                        }),
                    }
                }
                rows_found
            });
        }
    }

    /// Whether the whole history has been searched yet.
    pub fn complete(&self) -> bool {
        self.pattern.is_none() || self.hits.complete()
    }

    /// Whether there are more matches than those kept: the newest
    /// [`MOST_FOUND`] are, the older ones left out.
    pub fn left_out(&self) -> bool {
        self.pattern.is_some() && self.hits.left_out()
    }

    /// How far the history moved since the hits were found.
    fn shift(&self, screen: &Screen) -> usize {
        screen.history_base().saturating_sub(self.hits.base) as usize
    }

    /// The hits as of now: (row of the start, the hit as found).
    pub fn hits<'a>(&'a self, screen: &Screen) -> impl Iterator<Item = (usize, &'a Hit)> + 'a {
        let shift = self.shift(screen);
        self.hits
            .iter()
            .filter_map(move |h| Some((h.start.0.checked_sub(shift)?, h)))
    }

    pub fn len(&self) -> usize {
        self.hits.len()
    }

    /// Which hit is the current one.
    pub fn current(&self) -> Option<usize> {
        let (line, col) = self.current?;
        let base = self.hits.base;
        self.hits
            .iter()
            .position(|h| base + h.start.0 as u64 == line && h.start.1 == col)
    }

    /// Makes hit `i` the current one (`None`: none here).
    pub fn set_current(&mut self, i: Option<usize>) {
        self.current = i
            .and_then(|i| self.hits.get(i))
            .map(|h| (self.hits.base + h.start.0 as u64, h.start.1));
    }

    /// The paint of the matches on the rows `rows`; the current one also
    /// as a frame: its first row and columns.
    pub fn paints(
        &self,
        screen: &Screen,
        rows: std::ops::Range<usize>,
    ) -> (Vec<Paint>, Vec<Frame>) {
        let shift = self.shift(screen);
        let current = self.current();
        let mut paints = Vec::new();
        let mut frame = Vec::new();
        for (i, hit) in self.hits.iter().enumerate() {
            let is_current = current == Some(i);
            let bg = if is_current { FOUND_CURRENT } else { FOUND };
            for index in hit.start.0..=hit.end.0 {
                let Some(now) = index.checked_sub(shift) else {
                    continue;
                };
                if !rows.contains(&now) {
                    continue;
                }
                if let Some(cols) = hit.cols_in(index) {
                    paints.push(Paint {
                        index: now,
                        cols,
                        bg,
                        fg: contrast(bg),
                    });
                    if is_current {
                        frame.push((now, cols));
                    }
                }
            }
        }
        (paints, frame)
    }

    /// The row the current hit starts on, as of now.
    pub fn current_row(&self, screen: &Screen) -> Option<usize> {
        let hit = self.hits.get(self.current()?)?;
        hit.start.0.checked_sub(self.shift(screen))
    }
}

/// Everything a pane marks.
#[derive(Default)]
pub struct Marks {
    pub highlights: Highlights,
    pub found: Found,
    /// Highlights in the whole history, for the scroll bar.
    ticks: Scan<Tick>,
    /// The highlights the ticks were worked out for.
    ticks_for: u64,
}

impl Marks {
    /// Brings the search and the scroll bar's marks up to date.
    pub fn refresh(&mut self, term: &Terminal, ctx: &eframe::egui::Context) {
        self.found.refresh(term, ctx);
        if self.ticks_for != self.highlights.version {
            self.ticks = Scan::default();
            self.ticks_for = self.highlights.version;
        }
        if self.highlights.count() == 0 {
            return;
        }
        let highlights = &self.highlights;
        self.ticks.refresh(term, ctx, |screen, rows| {
            let mut ticks = Vec::new();
            for (rule, pattern) in highlights.active() {
                let mut last = None;
                for hit in search::search(screen, pattern, rows.clone()) {
                    if last != Some(hit.start.0) {
                        last = Some(hit.start.0);
                        ticks.push(Tick {
                            row: hit.start.0,
                            color: rule.color,
                        });
                    }
                }
            }
            ticks.sort_by_key(|t| t.row);
            ticks
        });
    }

    /// Where the scroll bar marks something: row (as of now) and colour.
    pub fn ticks(&self, screen: &Screen) -> Vec<(usize, [u8; 3])> {
        let shift = screen.history_base().saturating_sub(self.ticks.base) as usize;
        let mut out: Vec<(usize, [u8; 3])> = if self.highlights.count() == 0 {
            Vec::new()
        } else {
            self.ticks
                .iter()
                .filter_map(|t| Some((t.row.checked_sub(shift)?, t.color)))
                .collect()
        };
        out.extend(self.found.hits(screen).map(|(row, _)| (row, FOUND_CURRENT)));
        out
    }
}

/// Watches the output for highlights that should mark the tab.
#[derive(Default)]
pub struct Watch {
    /// The line coming in, not ended yet.
    partial: String,
    /// Chars of it already looked at.
    tested: usize,
}

/// Longest unfinished line kept.
const PARTIAL_MAX: usize = 8192;

impl Watch {
    /// Whether output should be turned into text for [`Watch::feed`].
    pub fn wanted(highlights: &Highlights) -> bool {
        highlights.alerting()
    }

    /// Looks at more output (plain text); returns the colour of an alerting
    /// highlight that turned up in it.
    pub fn feed(&mut self, text: &str, highlights: &Highlights) -> Option<[u8; 3]> {
        let mut found = None;
        let check = |line: &str, after: usize, found: &mut Option<[u8; 3]>| {
            if found.is_some() || line.is_empty() {
                return;
            }
            *found = highlights
                .active()
                .find(|(r, p)| r.alert && p.matches_after(line, after))
                .map(|(r, _)| r.color);
        };
        for c in text.chars() {
            if c == '\n' || c == '\r' || self.partial.len() >= PARTIAL_MAX {
                check(&self.partial, self.tested, &mut found);
                self.partial.clear();
                self.tested = 0;
                if c == '\n' || c == '\r' {
                    continue;
                }
            }
            self.partial.push(c);
        }
        check(&self.partial, self.tested, &mut found);
        self.tested = self.partial.chars().count();
        found
    }
}

/// The highlights as a keyword set, to use them in other sessions too:
/// text becomes a regular expression (it matches anywhere, as here), the
/// colour the background.
pub fn to_keyword_set(rules: &[Rule]) -> KeywordSet {
    let rules = rules
        .iter()
        .filter(|r| !r.text.is_empty())
        .map(|r| {
            let mut re = if r.regex {
                r.text.clone()
            } else {
                fancy_regex::escape(&r.text).into_owned()
            };
            if r.whole_line {
                re = format!(".*(?:{re}).*");
            }
            if r.match_case {
                re = format!("(?-i:{re})");
            }
            Keyword {
                regex: re,
                color: Some(format_color(contrast(r.color))),
                background: Some(format_color(r.color)),
                ..Keyword::default()
            }
        })
        .collect();
    KeywordSet {
        match_case: false,
        rules,
        ..KeywordSet::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The matches as rows and columns, as of now.
    fn found(f: &Found, term: &Terminal) -> Vec<(usize, usize)> {
        f.hits(term.screen())
            .map(|(row, h)| (row, h.start.1))
            .collect()
    }

    /// What a search of the whole history gives.
    fn full(term: &Terminal, p: &Pattern) -> Vec<(usize, usize)> {
        let s = term.screen();
        search::search(s, p, 0..s.total_lines())
            .iter()
            .map(|h| (h.start.0, h.start.1))
            .collect()
    }

    /// Refreshes until the whole history is searched.
    fn settle(f: &mut Found, term: &Terminal, ctx: &eframe::egui::Context) {
        f.refresh(term, ctx);
        while !f.complete() {
            f.refresh(term, ctx);
        }
    }

    #[test]
    fn the_kept_search_matches_a_search_of_the_whole_history() {
        let ctx = eframe::egui::Context::default();
        let p = Pattern::new("err", false, false).unwrap().unwrap();
        // A history that drops its oldest lines, and lines that wrap.
        let mut term = Terminal::with_scrollback(12, 4, 300);
        let mut f = Found::default();
        f.set_pattern(Some(Rc::new(p.clone())));
        for i in 0..900 {
            let line = match i % 7 {
                0 => format!("{i} error here\r\n"),
                3 => format!("{i} a long line that wraps and has an ERR in it\r\n"),
                5 => format!("{i} no match"),
                _ => format!("{i} ok\r\n"),
            };
            term.feed(line.as_bytes());
            if i % 13 == 0 {
                settle(&mut f, &term, &ctx);
                assert_eq!(found(&f, &term), full(&term, &p), "after line {i}");
            }
        }
        settle(&mut f, &term, &ctx);
        assert_eq!(found(&f, &term), full(&term, &p));

        // A new width re-wraps the history: searched again.
        term.resize(7, 4);
        settle(&mut f, &term, &ctx);
        assert_eq!(found(&f, &term), full(&term, &p));

        // Cleared history: only the screen is left.
        term.clear_scrollback();
        settle(&mut f, &term, &ctx);
        assert_eq!(found(&f, &term), full(&term, &p));
    }

    #[test]
    fn the_newest_matches_are_kept_and_the_older_left_out() {
        let ctx = eframe::egui::Context::default();
        let mut term = Terminal::with_scrollback(30, 4, 128_000);
        for i in 0..30_000 {
            term.feed(format!("line {i} error\r\n").as_bytes());
        }
        let p = Pattern::new("error", false, false).unwrap().unwrap();
        let mut f = Found::default();
        f.set_pattern(Some(Rc::new(p.clone())));
        settle(&mut f, &term, &ctx);
        let all = full(&term, &p);
        assert_eq!(f.len(), MOST_FOUND);
        assert!(f.left_out());
        assert_eq!(found(&f, &term), all[all.len() - MOST_FOUND..]);

        // New output: still the newest, the oldest kept making room.
        for i in 0..500 {
            term.feed(format!("more {i} error\r\n").as_bytes());
        }
        settle(&mut f, &term, &ctx);
        let all = full(&term, &p);
        assert_eq!(found(&f, &term), all[all.len() - MOST_FOUND..]);
        assert!(f.left_out());

        // The history cleared: nothing is left out any more.
        term.clear_scrollback();
        settle(&mut f, &term, &ctx);
        assert!(!f.left_out());
        assert_eq!(found(&f, &term), full(&term, &p));

        // Few matches: all kept, none left out.
        let mut term = Terminal::with_scrollback(30, 4, 1000);
        for i in 0..900 {
            term.feed(format!("line {i}{}\r\n", if i % 9 == 0 { " error" } else { "" }).as_bytes());
        }
        let mut f = Found::default();
        f.set_pattern(Some(Rc::new(p.clone())));
        settle(&mut f, &term, &ctx);
        assert!(!f.left_out());
        assert_eq!(found(&f, &term), full(&term, &p));
    }

    #[test]
    fn a_count_of_every_match_goes_past_the_most_kept_and_keeps_up() {
        let ctx = eframe::egui::Context::default();
        // Two matches a line, and a history that drops its oldest lines.
        let mut term = Terminal::with_scrollback(30, 4, 20_000);
        for i in 0..25_000 {
            term.feed(format!("{i} error error\r\n").as_bytes());
        }
        let p = Pattern::new("error", false, false).unwrap().unwrap();
        let mut f = Found::default();
        f.set_pattern(Some(Rc::new(p.clone())));
        assert_eq!(f.counted(), None, "not asked for");
        f.count_all();
        f.refresh(&term, &ctx);
        while f.counted() == Some(None) {
            f.refresh(&term, &ctx);
        }
        assert!(f.left_out());
        assert_eq!(f.counted(), Some(Some(full(&term, &p).len())));
        for i in 0..3_000 {
            term.feed(format!("more {i} error\r\n").as_bytes());
        }
        settle(&mut f, &term, &ctx);
        while f.counted() == Some(None) {
            f.refresh(&term, &ctx);
        }
        assert_eq!(f.counted(), Some(Some(full(&term, &p).len())));
        // Another search: not counted until asked again.
        f.set_pattern(Some(Rc::new(
            Pattern::new("more", false, false).unwrap().unwrap(),
        )));
        assert_eq!(f.counted(), None);
    }

    #[test]
    fn a_new_search_of_a_long_history_is_done_a_piece_at_a_time() {
        let ctx = eframe::egui::Context::default();
        let mut term = Terminal::with_scrollback(40, 5, 128_000);
        for i in 0..100_000 {
            term.feed(format!("line {i} with error\r\n").as_bytes());
        }
        let p = Pattern::new("error", false, false).unwrap().unwrap();
        let mut f = Found::default();
        f.set_pattern(Some(Rc::new(p.clone())));
        let start = Instant::now();
        f.refresh(&term, &ctx);
        let first = start.elapsed();
        // One frame's share: the screen and the newest history at least.
        assert!(
            !f.complete(),
            "a hundred thousand lines take more than one frame"
        );
        assert!(first < Duration::from_millis(200), "{first:?}");
        assert!(f.len() > 0);
        settle(&mut f, &term, &ctx);
        let all = full(&term, &p);
        assert_eq!(found(&f, &term), all[all.len() - MOST_FOUND..]);
    }

    fn highlights(rules: Vec<Rule>) -> Highlights {
        let mut h = Highlights::default();
        h.set(rules);
        h
    }

    #[test]
    fn paints_text_and_whole_lines() {
        let mut t = Terminal::new(20, 3);
        t.feed(b"ok\r\nlink down here\r\nok");
        let mut line = Rule::new("down", false, false, [255, 0, 0]);
        line.whole_line = true;
        let word = Rule::new("here", false, false, [0, 0, 255]);
        let h = highlights(vec![line, word]);
        let s = t.screen();
        let paints = highlight_paints(s, &h, 0..s.total_lines());
        let row = s.scrollback_len() + 1;
        assert_eq!(
            paints,
            [
                Paint {
                    index: row,
                    cols: (0, usize::MAX),
                    bg: [255, 0, 0],
                    fg: [255, 255, 255],
                },
                Paint {
                    index: row,
                    cols: (10, 13),
                    bg: [0, 0, 255],
                    fg: [255, 255, 255],
                },
            ]
        );
    }

    #[test]
    fn rules_off_or_broken_paint_nothing() {
        let mut off = Rule::new("x", false, false, COLORS[0].1);
        off.on = false;
        let broken = Rule::new("(x", true, false, [1, 2, 3]);
        let h = highlights(vec![off, broken]);
        assert_eq!(h.count(), 0);
        assert!(h.error(1).is_some());
        assert_eq!(h.next_color(), COLORS[1].1, "the first colour is taken");
    }

    #[test]
    fn found_follows_the_history() {
        let ctx = eframe::egui::Context::default();
        let mut t = Terminal::with_scrollback(20, 2, 2);
        t.feed(b"a err\r\nb\r\nc err");
        let mut found = Found::default();
        let p = Rc::new(Pattern::new("err", false, false).unwrap().unwrap());
        found.set_pattern(Some(p));
        found.refresh(&t, &ctx);
        assert_eq!(found.len(), 2);
        found.set_current(Some(1));
        assert_eq!(found.current(), Some(1));
        let row = found.current_row(t.screen()).unwrap();
        assert_eq!(t.screen().line_at(row).unwrap()[2].ch, 'e');
    }

    #[test]
    fn alerts_once_per_new_match() {
        let h = highlights(vec![Rule::new("FAIL", false, false, [9, 9, 9])]);
        let mut w = Watch::default();
        assert_eq!(w.feed("all good\r\n", &h), None);
        assert_eq!(w.feed("job fa", &h), None);
        assert_eq!(w.feed("iled", &h), Some([9, 9, 9]), "split across reads");
        assert_eq!(w.feed(" again", &h), None, "the same match");
        assert_eq!(w.feed("\r\n", &h), None);
        let mut off = h.rules()[0].clone();
        off.alert = false;
        let h = highlights(vec![off]);
        assert!(!Watch::wanted(&h));
    }

    #[test]
    fn exports_a_keyword_set_that_matches_the_same() {
        let mut line = Rule::new("a.b", false, true, [0xf2, 0xc9, 0x4c]);
        line.whole_line = true;
        let set = to_keyword_set(&[line]);
        assert_eq!(set.rules[0].regex, r"(?-i:.*(?:a\.b).*)");
        assert_eq!(set.rules[0].background.as_deref(), Some("#f2c94c"));
        let (h, problems) = przmterm_term::highlight::Highlighter::new(&set);
        assert!(problems.is_empty());
        assert_eq!(h.spans("x a.b y").len(), 1);
        assert!(h.spans("x A.B y").is_empty(), "matches case");
        assert!(h.spans("x axb y").is_empty(), "the dot is a dot");
    }
}
