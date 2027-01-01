//! Terminal emulation for PrzmTerm.
//!
//! [`Terminal`] feeds raw bytes from a transport through the `vte` escape
//! sequence parser into a [`Screen`]: a grid of styled cells with a cursor,
//! a scrollback buffer and an alternate screen. Replies the remote side asks
//! for (cursor position reports, device attributes) are queued and collected
//! with [`Terminal::take_output`].
//!
//! Coverage: VT100/VT220/xterm cursor movement, erase, insert/delete, scroll
//! regions, SGR with 16/256/truecolor, the alternate screen, DECCKM and
//! bracketed paste flags, wide (CJK, emoji) characters and the DEC Special
//! Graphics line-drawing charset.
//!
//! Lines are addressed two ways: viewport rows (`0..rows()`, shifted by the
//! scrollback [display offset](Screen::display_offset)) and combined indices
//! (`0..total_lines()`: scrollback first, then the screen) for selections.

/// Backtracking steps a regular expression may take on one piece of the
/// remote's text before it gives up there (no match): a highlighting rule,
/// trigger or search that backtracks badly cannot stall the terminal.
pub const BACKTRACK_LIMIT: usize = 100_000;

/// A regular expression to run on text from the remote: highlighting,
/// triggers and search, with [`BACKTRACK_LIMIT`].
pub fn remote_regex(pattern: &str) -> Result<fancy_regex::Regex, fancy_regex::Error> {
    fancy_regex::RegexBuilder::new(pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
}

pub mod highlight;
mod history;
pub mod log;
pub mod plain;
pub mod search;
pub mod triggers;

use std::borrow::Cow;
use std::collections::VecDeque;

use unicode_width::UnicodeWidthChar;
use vte::{Params, Parser, Perform};

/// Default number of lines kept in scrollback.
pub const DEFAULT_SCROLLBACK: usize = 10_000;

/// A cell colour as the remote side requested it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Color {
    /// The theme's default foreground or background.
    #[default]
    Default,
    /// One of the 256 xterm palette entries.
    Indexed(u8),
    /// 24-bit truecolor.
    Rgb(u8, u8, u8),
}

impl Color {
    /// Resolves the colour to RGB, using `default` for [`Color::Default`].
    pub fn to_rgb(self, default: [u8; 3]) -> [u8; 3] {
        match self {
            Color::Default => default,
            Color::Indexed(i) => xterm_rgb(i),
            Color::Rgb(r, g, b) => [r, g, b],
        }
    }
}

/// RGB value of an xterm 256-colour palette entry.
pub fn xterm_rgb(index: u8) -> [u8; 3] {
    const BASE: [[u8; 3]; 16] = [
        [0, 0, 0],
        [205, 0, 0],
        [0, 205, 0],
        [205, 205, 0],
        [0, 0, 238],
        [205, 0, 205],
        [0, 205, 205],
        [229, 229, 229],
        [127, 127, 127],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [92, 92, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    match index {
        0..=15 => BASE[index as usize],
        16..=231 => {
            let n = index - 16;
            let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
            [level(n / 36), level((n / 6) % 6), level(n % 6)]
        }
        232..=255 => {
            let v = 8 + (index - 232) * 10;
            [v, v, v]
        }
    }
}

/// Graphic rendition of a cell (SGR state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
}

/// One character cell of the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub style: Style,
    /// [`Cell::WIDE`], [`Cell::SPACER`], [`Cell::WRAPPED`].
    pub flags: u8,
}

impl Cell {
    /// First half of a double-width character.
    pub const WIDE: u8 = 1;
    /// Second half of a double-width character; holds no text of its own.
    pub const SPACER: u8 = 2;
    /// Last cell of a line that continues on the next one (soft wrap).
    pub const WRAPPED: u8 = 4;

    pub fn is_wide(&self) -> bool {
        self.flags & Self::WIDE != 0
    }

    pub fn is_spacer(&self) -> bool {
        self.flags & Self::SPACER != 0
    }

    pub fn is_wrapped(&self) -> bool {
        self.flags & Self::WRAPPED != 0
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            style: Style::default(),
            flags: 0,
        }
    }
}

/// Character set designated to G0 or G1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Charset {
    #[default]
    Ascii,
    /// DEC Special Graphics: `q` is `─`, `x` is `│`, `l` is `┌` …
    DecGraphics,
}

/// Maps a character through the DEC Special Graphics set.
fn dec_graphics(c: char) -> char {
    match c {
        '_' => ' ',
        '`' => '◆',
        'a' => '▒',
        'b' => '␉',
        'c' => '␌',
        'd' => '␍',
        'e' => '␊',
        'f' => '°',
        'g' => '±',
        'h' => '␤',
        'i' => '␋',
        'j' => '┘',
        'k' => '┐',
        'l' => '┌',
        'm' => '└',
        'n' => '┼',
        'o' => '⎺',
        'p' => '⎻',
        'q' => '─',
        'r' => '⎼',
        's' => '⎽',
        't' => '├',
        'u' => '┤',
        'v' => '┴',
        'w' => '┬',
        'x' => '│',
        'y' => '≤',
        'z' => '≥',
        '{' => 'π',
        '|' => '≠',
        '}' => '£',
        '~' => '·',
        other => other,
    }
}

/// Cursor position, zero-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cursor {
    pub row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Default)]
struct Saved {
    cursor: Cursor,
    pen: Style,
    charsets: [Charset; 2],
    gl: usize,
}

#[derive(Debug, Clone)]
struct Primary {
    lines: Vec<Vec<Cell>>,
    saved: Saved,
}

/// Makes `lines` `rows` tall, returning the lines taken off the top.
///
/// Shorter, blank rows below the cursor go first (they are not text), then
/// lines above the cursor, which the caller keeps as history, then rows
/// below it; taller, blank rows are added below.
fn fit_rows(
    lines: &mut Vec<Vec<Cell>>,
    cursor_row: &mut usize,
    rows: usize,
    cols: usize,
) -> Vec<Vec<Cell>> {
    while lines.len() > rows
        && lines.len() > *cursor_row + 1
        && lines
            .last()
            .is_some_and(|l| l.iter().all(|c| *c == Cell::default()))
    {
        lines.pop();
    }
    let above = lines.len().saturating_sub(rows).min(*cursor_row);
    let gone: Vec<_> = lines.drain(..above).collect();
    *cursor_row -= above;
    lines.truncate(rows);
    lines.resize(rows, vec![Cell::default(); cols]);
    *cursor_row = (*cursor_row).min(rows - 1);
    gone
}

/// The visible grid plus everything that shapes how bytes land on it.
#[derive(Debug, Clone)]
pub struct Screen {
    cols: usize,
    rows: usize,
    lines: Vec<Vec<Cell>>,
    /// Kept compact ([`history::Packed`]): unpacked a line at a time.
    scrollback: VecDeque<history::Packed>,
    scrollback_limit: usize,
    cursor: Cursor,
    saved: Saved,
    pen: Style,
    wrap_pending: bool,
    autowrap: bool,
    cursor_visible: bool,
    app_cursor_keys: bool,
    bracketed_paste: bool,
    scroll_top: usize,
    scroll_bottom: usize,
    primary: Option<Primary>,
    title: String,
    bell: bool,
    output: Vec<u8>,
    charsets: [Charset; 2],
    /// Which of G0/G1 is active (SI/SO).
    gl: usize,
    /// How many lines the viewport is scrolled back into history.
    display_offset: usize,
    /// Lines ever dropped from the front of the scrollback.
    history_base: u64,
    /// Times the history was written anew (re-wrapped to a new size, or a
    /// reset): what was worked out over it no longer holds.
    rewrites: u64,
    /// The last lines of history that a shorter screen pushed there, and
    /// that a taller one takes back: showing and hiding a panel leaves the
    /// text where it was. Anything else written to the history ends it.
    pushed_by_resize: usize,
    /// Tab stops, by column: every 8 until set or cleared (HTS, TBC).
    tabs: Vec<bool>,
    /// Insert mode (IRM, `CSI 4 h`): printing shifts the rest of the line.
    insert_mode: bool,
    /// The last character printed, for REP (`CSI n b`), while nothing else
    /// came after it.
    last_char: Option<char>,
}

/// A row coming out of [`Screen::reflow`]: a line of history kept as it
/// was, or one wrapped anew.
enum Row {
    Packed(history::Packed),
    Cells(Vec<Cell>),
}

/// Where [`Screen::reflow`] puts the rows it makes: the last `rows` of
/// them kept aside for the screen, those before them packed into the new
/// history (as many as it holds).
struct Rewrap {
    cols: usize,
    rows: usize,
    limit: usize,
    history: VecDeque<history::Packed>,
    /// Lines dropped from the front of the history, over its limit.
    dropped: u64,
    tail: VecDeque<Row>,
    /// Rows made so far.
    total: usize,
    /// The physical row before went on in this one.
    joining: bool,
}

impl Rewrap {
    fn new(cols: usize, rows: usize, limit: usize) -> Self {
        Self {
            cols,
            rows,
            limit,
            history: VecDeque::new(),
            dropped: 0,
            tail: VecDeque::new(),
            total: 0,
            joining: false,
        }
    }

    fn push(&mut self, row: Row) {
        self.tail.push_back(row);
        self.total += 1;
        while self.tail.len() > self.rows {
            if let Some(row) = self.tail.pop_front() {
                self.keep(row);
            }
        }
    }

    /// A row into the history, as `push_scrollback` keeps one.
    fn keep(&mut self, row: Row) {
        if self.limit == 0 {
            return;
        }
        let packed = match row {
            Row::Packed(p) => p,
            Row::Cells(mut cells) => {
                let end = cells
                    .iter()
                    .rposition(|c| *c != Cell::default())
                    .map_or(0, |p| p + 1);
                cells.truncate(end);
                history::Packed::new(&cells)
            }
        };
        if self.history.len() == self.limit {
            self.history.pop_front();
            self.dropped += 1;
        }
        self.history.push_back(packed);
    }

    /// Wraps a logical line at the width, the cursor `cursor` cells into
    /// it if it is there. Gives where the cursor ends up (row made, column).
    fn logical(&mut self, mut line: Vec<Cell>, cursor: Option<usize>) -> Option<(usize, usize)> {
        let cols = self.cols;
        // Trailing blanks go, except up to the cursor.
        let keep = cursor.unwrap_or(0);
        let end = line
            .iter()
            .rposition(|c| *c != Cell::default())
            .map_or(0, |p| p + 1)
            .max(keep.min(line.len()));
        line.truncate(end);
        let start = self.total;
        let mut row: Vec<Cell> = Vec::with_capacity(cols);
        for cell in line {
            // A wide character never splits across rows.
            let need = if cell.is_wide() { 2 } else { 1 };
            if row.len() + need > cols && !row.is_empty() {
                row.resize(cols, Cell::default());
                row[cols - 1].flags |= Cell::WRAPPED;
                self.push(Row::Cells(std::mem::replace(
                    &mut row,
                    Vec::with_capacity(cols),
                )));
            }
            row.push(cell);
        }
        row.resize(cols, Cell::default());
        self.push(Row::Cells(row));
        let at = cursor?;
        let r = at / cols;
        while self.total < start + r + 1 {
            self.push(Row::Cells(vec![Cell::default(); cols]));
        }
        Some((start + r, at % cols))
    }

    fn finish(self) -> (VecDeque<history::Packed>, u64, VecDeque<Row>) {
        (self.history, self.dropped, self.tail)
    }
}

/// Tab stops every 8 columns.
fn default_tabs(cols: usize) -> Vec<bool> {
    (0..cols).map(|c| c > 0 && c % 8 == 0).collect()
}

impl Screen {
    fn new(cols: usize, rows: usize, scrollback_limit: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Self {
            cols,
            rows,
            lines: vec![vec![Cell::default(); cols]; rows],
            scrollback: VecDeque::new(),
            scrollback_limit,
            cursor: Cursor::default(),
            saved: Saved::default(),
            pen: Style::default(),
            wrap_pending: false,
            autowrap: true,
            cursor_visible: true,
            app_cursor_keys: false,
            bracketed_paste: false,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            primary: None,
            title: String::new(),
            bell: false,
            output: Vec::new(),
            charsets: [Charset::Ascii; 2],
            gl: 0,
            display_offset: 0,
            history_base: 0,
            rewrites: 0,
            pushed_by_resize: 0,
            tabs: default_tabs(cols),
            insert_mode: false,
            last_char: None,
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Cells of a visible row. Panics if `row >= rows()`.
    pub fn line(&self, row: usize) -> &[Cell] {
        &self.lines[row]
    }

    /// Text of a visible row with trailing blanks removed.
    pub fn line_text(&self, row: usize) -> String {
        cells_text(&self.lines[row])
    }

    /// All visible rows as text, one per line.
    pub fn text(&self) -> String {
        (0..self.rows)
            .map(|r| self.line_text(r))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    /// The cursor's whole row, as shown.
    pub fn cursor_row_text(&self) -> String {
        cells_text(&self.lines[self.cursor.row])
    }

    /// The cursor's row up to the cursor: the prompt that typing answers.
    pub fn text_before_cursor(&self) -> String {
        let line = &self.lines[self.cursor.row];
        cells_text(&line[..self.cursor.col.min(line.len())])
    }

    pub fn cursor_visible(&self) -> bool {
        self.cursor_visible
    }

    /// Window title set by the remote side (OSC 0 / OSC 2).
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Whether arrow keys must be sent in application mode (`ESC O A`).
    pub fn app_cursor_keys(&self) -> bool {
        self.app_cursor_keys
    }

    /// Whether pasted text must be wrapped in `ESC [200~` … `ESC [201~`.
    pub fn bracketed_paste(&self) -> bool {
        self.bracketed_paste
    }

    pub fn in_alt_screen(&self) -> bool {
        self.primary.is_some()
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    /// A scrollback line, 0 = oldest. History lines stop at their last
    /// character: shorter than the screen is wide. Unpacked anew each time.
    pub fn scrollback_line(&self, index: usize) -> Option<Cow<'_, [Cell]>> {
        self.scrollback.get(index).map(|l| Cow::Owned(l.cells()))
    }

    /// Lines the viewport is scrolled back into history (0 = live).
    pub fn display_offset(&self) -> usize {
        self.display_offset
    }

    /// Scrolls the viewport: positive `delta` goes back into history.
    /// Does nothing on the alternate screen, which has no history.
    pub fn scroll_display(&mut self, delta: isize) {
        if self.primary.is_some() {
            return;
        }
        let max = self.scrollback.len() as isize;
        self.display_offset = (self.display_offset as isize + delta).clamp(0, max) as usize;
    }

    /// Returns the viewport to the live screen.
    pub fn reset_display(&mut self) {
        self.display_offset = 0;
    }

    /// *Clear Scrollback*: the history above the screen goes, as for
    /// `ESC [ 3 J`; the screen stays.
    pub fn clear_scrollback(&mut self) {
        self.erase_display(3);
    }

    /// *Clear Screen*: the screen is emptied but for the cursor's line (the
    /// prompt being typed), which goes to the top with the cursor where it
    /// was in it; the history stays. Not while a full-screen program draws
    /// on the alternate screen (it would draw it all again): false then.
    pub fn clear_screen(&mut self) -> bool {
        if self.in_alt_screen() {
            return false;
        }
        let blank = self.blank_line();
        let kept = std::mem::replace(&mut self.lines[self.cursor.row], blank.clone());
        for line in &mut self.lines {
            *line = blank.clone();
        }
        self.lines[0] = kept;
        self.cursor.row = 0;
        self.display_offset = 0;
        true
    }

    /// Cells of a viewport row, taking the display offset into account; a
    /// row of history stops at its last character (and is unpacked).
    pub fn view_line(&self, row: usize) -> Cow<'_, [Cell]> {
        let off = self.display_offset;
        if row < off {
            Cow::Owned(self.scrollback[self.scrollback.len() - off + row].cells())
        } else {
            Cow::Borrowed(&self.lines[row - off])
        }
    }

    /// Scrollback plus screen lines.
    pub fn total_lines(&self) -> usize {
        self.scrollback.len() + self.rows
    }

    /// Combined index of a viewport row.
    pub fn view_row_index(&self, row: usize) -> usize {
        self.scrollback.len() - self.display_offset + row
    }

    /// A line by combined index: scrollback first, then the screen. One of
    /// history stops at its last character (and is unpacked).
    pub fn line_at(&self, index: usize) -> Option<Cow<'_, [Cell]>> {
        let sb = self.scrollback.len();
        if index < sb {
            self.scrollback.get(index).map(|l| Cow::Owned(l.cells()))
        } else {
            self.lines
                .get(index - sb)
                .map(|l| Cow::Borrowed(l.as_slice()))
        }
    }

    /// Whether the line at combined `index` goes on in the next (soft
    /// wrap); history is not unpacked to tell.
    pub fn line_wraps(&self, index: usize) -> bool {
        let sb = self.scrollback.len();
        if index < sb {
            self.scrollback[index].wraps()
        } else {
            self.lines
                .get(index - sb)
                .and_then(|l| l.last())
                .is_some_and(Cell::is_wrapped)
        }
    }

    /// Lines ever dropped from the front of the scrollback. A combined index
    /// plus this value stays the same line while history scrolls away.
    pub fn history_base(&self) -> u64 {
        self.history_base
    }

    /// Changes when the history is written anew (re-wrapped to a new size,
    /// or a reset), so work kept over it is done again.
    pub fn rewrites(&self) -> u64 {
        self.rewrites
    }

    /// Text between two combined `(line, col)` positions, inclusive and in
    /// either order. Soft-wrapped lines are joined without a line break.
    pub fn text_range(&self, a: (usize, usize), b: (usize, usize)) -> String {
        let (start, end) = if a <= b { (a, b) } else { (b, a) };
        let mut out = String::new();
        for index in start.0..=end.0 {
            let Some(line) = self.line_at(index) else {
                break;
            };
            let from = if index == start.0 { start.1 } else { 0 };
            let to = if index == end.0 {
                (end.1 + 1).min(line.len())
            } else {
                line.len()
            };
            let mut text: String = line[from.min(to)..to]
                .iter()
                .filter(|c| !c.is_spacer())
                .map(|c| c.ch)
                .collect();
            let wrapped = index != end.0 && line.last().is_some_and(Cell::is_wrapped);
            if !wrapped {
                text.truncate(text.trim_end().len());
            }
            out.push_str(&text);
            if index != end.0 && !wrapped {
                out.push('\n');
            }
        }
        out
    }

    /// Returns `true` once after the remote side rang the bell.
    pub fn take_bell(&mut self) -> bool {
        std::mem::take(&mut self.bell)
    }

    fn blank_cell(&self) -> Cell {
        Cell {
            ch: ' ',
            style: Style {
                bg: self.pen.bg,
                ..Style::default()
            },
            flags: 0,
        }
    }

    fn blank_line(&self) -> Vec<Cell> {
        vec![self.blank_cell(); self.cols]
    }

    fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.rewrites += 1;
        // Stops set stay; new columns get the default ones.
        let old = self.tabs.len();
        self.tabs.resize(cols, false);
        for (c, stop) in self.tabs.iter_mut().enumerate().skip(old) {
            *stop = c % 8 == 0;
        }
        // A new width re-wraps the text (as other terminals do), so lines cut
        // by a narrower pane come back whole when it widens again. Full-screen
        // programs redraw themselves instead.
        if cols != self.cols && self.primary.is_none() {
            self.reflow(cols, rows);
            return;
        }
        for line in &mut self.lines {
            line.resize(cols, Cell::default());
        }
        // History lines are kept short (see `push_scrollback`): only one
        // longer than the new width is cut (narrower, a full-screen program
        // drawing: it is not re-wrapped).
        if cols < self.cols {
            for line in &mut self.scrollback {
                if line.len() > cols {
                    let mut cells = line.cells();
                    cells.truncate(cols);
                    *line = history::Packed::new(&cells);
                }
            }
        }
        if let Some(primary) = &mut self.primary {
            // A full-screen program is drawing: it redraws itself, and the
            // shell's screen under it keeps its text for when it ends.
            fit_rows(&mut self.lines, &mut self.cursor.row, rows, cols);
            for line in &mut primary.lines {
                line.resize(cols, Cell::default());
            }
            let gone = fit_rows(
                &mut primary.lines,
                &mut primary.saved.cursor.row,
                rows,
                cols,
            );
            let kept = self.pushed_by_resize;
            for line in gone {
                self.push_scrollback(line);
            }
            self.pushed_by_resize = kept;
        } else if rows < self.lines.len() {
            let gone = fit_rows(&mut self.lines, &mut self.cursor.row, rows, cols);
            let kept = self.pushed_by_resize;
            let pushed = if self.scrollback_limit == 0 {
                0
            } else {
                gone.len()
            };
            for line in gone {
                self.push_scrollback(line);
            }
            self.pushed_by_resize = (kept + pushed).min(self.scrollback.len());
        } else {
            // Taller: first the lines a shorter screen pushed into history,
            // then blank rows below.
            let back = self
                .pushed_by_resize
                .min(rows - self.lines.len())
                .min(self.scrollback.len());
            for _ in 0..back {
                let mut line = self
                    .scrollback
                    .pop_back()
                    .map(|p| p.cells())
                    .unwrap_or_default();
                line.resize(cols, Cell::default());
                self.lines.insert(0, line);
            }
            self.pushed_by_resize -= back;
            self.cursor.row += back;
            self.lines.resize(rows, vec![Cell::default(); cols]);
        }
        self.cols = cols;
        self.rows = rows;
        self.display_offset = 0;
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.cursor.row = self.cursor.row.min(rows - 1);
        self.cursor.col = self.cursor.col.min(cols - 1);
        self.wrap_pending = false;
    }

    /// Re-wraps scrollback and screen to `cols`, keeping the cursor on the
    /// same character.
    ///
    /// A line at a time, history kept packed: a line of it that did not
    /// wrap and fits the new width stays as it is, not unpacked (most of a
    /// long log), and nothing holds all of it unpacked at once.
    fn reflow(&mut self, cols: usize, rows: usize) {
        let history = std::mem::take(&mut self.scrollback);
        let screen = std::mem::take(&mut self.lines);
        let cursor_at = history.len() + self.cursor.row;
        let cursor_offset = self.cursor.col + usize::from(self.wrap_pending);
        // Blank rows below the cursor are not content: they come back as
        // the screen's empty rows.
        let used = screen
            .iter()
            .rposition(|l| l.iter().any(|c| *c != Cell::default()))
            .map_or(0, |i| i + 1)
            .max(self.cursor.row + 1)
            .min(screen.len());
        let mut out = Rewrap::new(cols, rows, self.scrollback_limit);
        // The logical line being put together (physical rows joined where
        // they soft-wrapped), and where the cursor is in it.
        let mut current: Vec<Cell> = Vec::new();
        let mut cursor_in: Option<usize> = None;
        let mut new_cursor = (0usize, 0usize);
        let mut step = |mut line: Vec<Cell>, i: usize, out: &mut Rewrap| {
            let wrapped = line.last().is_some_and(Cell::is_wrapped);
            if let Some(last) = line.last_mut() {
                last.flags &= !Cell::WRAPPED;
            }
            if i == cursor_at {
                cursor_in = Some(current.len() + cursor_offset);
            }
            current.extend(line);
            if !wrapped
                && let Some(at) = out.logical(std::mem::take(&mut current), cursor_in.take())
            {
                new_cursor = at;
            }
        };
        let base = history.len();
        for (i, packed) in history.into_iter().enumerate() {
            if !out.joining && !packed.wraps() && packed.len() <= cols && i != cursor_at {
                out.push(Row::Packed(packed));
                continue;
            }
            out.joining = packed.wraps();
            step(packed.cells(), i, &mut out);
        }
        for (j, line) in screen.into_iter().take(used).enumerate() {
            out.joining = line.last().is_some_and(Cell::is_wrapped);
            step(line, base + j, &mut out);
        }
        if !current.is_empty()
            && let Some(at) = out.logical(current, cursor_in)
        {
            new_cursor = at;
        }
        if out.total == 0 {
            out.push(Row::Cells(vec![Cell::default(); cols]));
        }
        // The screen is the last rows, down to the cursor's.
        let top = out.total.saturating_sub(rows);
        let (history, dropped, tail) = out.finish();
        let mut screen: Vec<Vec<Cell>> = tail
            .into_iter()
            .map(|row| {
                let mut cells = match row {
                    Row::Packed(p) => p.cells(),
                    Row::Cells(c) => c,
                };
                cells.resize(cols, Cell::default());
                cells
            })
            .collect();
        screen.resize(rows, vec![Cell::default(); cols]);
        self.cols = cols;
        self.rows = rows;
        self.lines = screen;
        self.scrollback = history;
        self.history_base += dropped;
        self.pushed_by_resize = 0;
        self.cursor.row = new_cursor.0.saturating_sub(top).min(rows - 1);
        self.cursor.col = new_cursor.1.min(cols - 1);
        self.display_offset = 0;
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.wrap_pending = false;
    }

    /// Keeps at most `limit` lines of history from now on, dropping the
    /// oldest ones if there are more.
    pub fn set_scrollback_limit(&mut self, limit: usize) {
        while self.scrollback.len() > limit {
            self.scrollback.pop_front();
            self.history_base += 1;
        }
        self.display_offset = self.display_offset.min(self.scrollback.len());
        self.scrollback_limit = limit;
    }

    fn push_scrollback(&mut self, mut line: Vec<Cell>) {
        self.pushed_by_resize = 0;
        if self.scrollback_limit == 0 {
            return;
        }
        // Kept only as far as its last character: a line of history is
        // mostly blank, and the whole width of 20-byte cells made a long
        // history take gigabytes (and searching it slow). A blank with a
        // colour, or the mark of a line going on in the next, is kept.
        let end = line
            .iter()
            .rposition(|c| *c != Cell::default())
            .map_or(0, |p| p + 1);
        line.truncate(end);
        if self.scrollback.len() == self.scrollback_limit {
            self.scrollback.pop_front();
            self.history_base += 1;
        }
        self.scrollback.push_back(history::Packed::new(&line));
        // Keep a scrolled-back view on the same lines while output continues.
        if self.display_offset > 0 {
            self.display_offset = (self.display_offset + 1).min(self.scrollback.len());
        }
    }

    fn put_char(&mut self, ch: char) {
        let ch = match self.charsets[self.gl] {
            Charset::DecGraphics => dec_graphics(ch),
            Charset::Ascii => ch,
        };
        let mut width = ch.width().unwrap_or(1);
        if width == 0 {
            // Combining marks are not stored yet.
            return;
        }
        if self.cols < 2 {
            width = 1;
        }
        if self.wrap_pending {
            self.wrap_line();
        }
        if width == 2 && self.cursor.col + 1 >= self.cols {
            // No room for both halves: wrap first, as xterm does.
            if self.autowrap {
                let Cursor { row, col } = self.cursor;
                self.unlink_wide(row, col);
                self.lines[row][col] = self.blank_cell();
                self.wrap_line();
            } else {
                width = 1;
            }
        }
        if self.insert_mode {
            self.insert_chars(width);
        }
        let pen = self.pen;
        let Cursor { row, col } = self.cursor;
        self.unlink_wide(row, col);
        if width == 2 {
            self.unlink_wide(row, col + 1);
            self.lines[row][col] = Cell {
                ch,
                style: pen,
                flags: Cell::WIDE,
            };
            self.lines[row][col + 1] = Cell {
                ch: ' ',
                style: pen,
                flags: Cell::SPACER,
            };
        } else {
            self.lines[row][col] = Cell {
                ch,
                style: pen,
                flags: 0,
            };
        }
        let next = col + width;
        if next >= self.cols {
            self.cursor.col = self.cols - 1;
            self.wrap_pending = self.autowrap;
        } else {
            self.cursor.col = next;
        }
    }

    /// Moves to the next line after the last column, marking the soft wrap.
    fn wrap_line(&mut self) {
        let row = self.cursor.row;
        let last = self.cols - 1;
        self.lines[row][last].flags |= Cell::WRAPPED;
        self.cursor.col = 0;
        self.linefeed();
        self.wrap_pending = false;
    }

    /// Before overwriting `(row, col)`, clears the other half of a wide character.
    fn unlink_wide(&mut self, row: usize, col: usize) {
        let cell = self.lines[row][col];
        if cell.is_spacer() && col > 0 {
            let style = self.lines[row][col - 1].style;
            self.lines[row][col - 1] = Cell {
                ch: ' ',
                style,
                flags: 0,
            };
        } else if cell.is_wide() && col + 1 < self.cols {
            let style = self.lines[row][col + 1].style;
            self.lines[row][col + 1] = Cell {
                ch: ' ',
                style,
                flags: 0,
            };
        }
    }

    fn linefeed(&mut self) {
        if self.cursor.row == self.scroll_bottom {
            self.scroll_up(1);
        } else if self.cursor.row + 1 < self.rows {
            self.cursor.row += 1;
        }
    }

    fn reverse_index(&mut self) {
        if self.cursor.row == self.scroll_top {
            self.scroll_down(1);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
        }
    }

    fn scroll_up(&mut self, n: usize) {
        let n = n.min(self.scroll_bottom - self.scroll_top + 1);
        for _ in 0..n {
            let line = self.lines.remove(self.scroll_top);
            if self.scroll_top == 0 && self.primary.is_none() {
                self.push_scrollback(line);
            }
            let blank = self.blank_line();
            self.lines.insert(self.scroll_bottom, blank);
        }
    }

    fn scroll_down(&mut self, n: usize) {
        let n = n.min(self.scroll_bottom - self.scroll_top + 1);
        for _ in 0..n {
            self.lines.remove(self.scroll_bottom);
            let blank = self.blank_line();
            self.lines.insert(self.scroll_top, blank);
        }
    }

    fn move_to(&mut self, row: usize, col: usize) {
        self.cursor.row = row.min(self.rows - 1);
        self.cursor.col = col.min(self.cols - 1);
        self.wrap_pending = false;
    }

    fn erase_cells(&mut self, row: usize, from: usize, to: usize) {
        let blank = self.blank_cell();
        let to = to.min(self.cols);
        for cell in &mut self.lines[row][from.min(to)..to] {
            *cell = blank;
        }
    }

    fn erase_display(&mut self, mode: usize) {
        let Cursor { row, col } = self.cursor;
        match mode {
            0 => {
                self.erase_cells(row, col, self.cols);
                for r in row + 1..self.rows {
                    self.erase_cells(r, 0, self.cols);
                }
            }
            1 => {
                for r in 0..row {
                    self.erase_cells(r, 0, self.cols);
                }
                self.erase_cells(row, 0, col + 1);
            }
            2 => {
                for r in 0..self.rows {
                    self.erase_cells(r, 0, self.cols);
                }
            }
            3 => {
                self.history_base += self.scrollback.len() as u64;
                self.scrollback.clear();
                self.pushed_by_resize = 0;
                self.display_offset = 0;
            }
            _ => {}
        }
    }

    fn erase_line(&mut self, mode: usize) {
        let Cursor { row, col } = self.cursor;
        match mode {
            0 => self.erase_cells(row, col, self.cols),
            1 => self.erase_cells(row, 0, col + 1),
            2 => self.erase_cells(row, 0, self.cols),
            _ => {}
        }
    }

    fn insert_lines(&mut self, n: usize) {
        let row = self.cursor.row;
        if row < self.scroll_top || row > self.scroll_bottom {
            return;
        }
        for _ in 0..n.min(self.scroll_bottom - row + 1) {
            self.lines.remove(self.scroll_bottom);
            let blank = self.blank_line();
            self.lines.insert(row, blank);
        }
        self.cursor.col = 0;
    }

    fn delete_lines(&mut self, n: usize) {
        let row = self.cursor.row;
        if row < self.scroll_top || row > self.scroll_bottom {
            return;
        }
        for _ in 0..n.min(self.scroll_bottom - row + 1) {
            self.lines.remove(row);
            let blank = self.blank_line();
            self.lines.insert(self.scroll_bottom, blank);
        }
        self.cursor.col = 0;
    }

    /// The next tab stop to the right, or the last column (HT, CHT).
    fn tab_forward(&mut self, n: usize) {
        let mut col = self.cursor.col;
        for _ in 0..n {
            col = (col + 1..self.cols)
                .find(|&c| self.tabs[c])
                .unwrap_or(self.cols - 1);
        }
        self.cursor.col = col;
        self.wrap_pending = false;
    }

    /// The previous tab stop, or the first column (CBT, `CSI Z`).
    fn tab_back(&mut self, n: usize) {
        let mut col = self.cursor.col;
        for _ in 0..n {
            col = (0..col).rev().find(|&c| self.tabs[c]).unwrap_or(0);
        }
        self.cursor.col = col;
        self.wrap_pending = false;
    }

    fn insert_chars(&mut self, n: usize) {
        let Cursor { row, col } = self.cursor;
        let blank = self.blank_cell();
        let line = &mut self.lines[row];
        for _ in 0..n.min(self.cols - col) {
            line.pop();
            line.insert(col, blank);
        }
    }

    fn delete_chars(&mut self, n: usize) {
        let Cursor { row, col } = self.cursor;
        let blank = self.blank_cell();
        let line = &mut self.lines[row];
        for _ in 0..n.min(self.cols - col) {
            line.remove(col);
            line.push(blank);
        }
    }

    fn save_cursor(&mut self) {
        self.saved = Saved {
            cursor: self.cursor,
            pen: self.pen,
            charsets: self.charsets,
            gl: self.gl,
        };
    }

    fn restore_cursor(&mut self) {
        let Saved {
            cursor,
            pen,
            charsets,
            gl,
        } = self.saved.clone();
        self.pen = pen;
        self.charsets = charsets;
        self.gl = gl;
        self.move_to(cursor.row, cursor.col);
    }

    /// What a VT100 does when the 80/132 column mode is set (DECCOLM),
    /// but the width, which stays the window's: the screen is cleared, the
    /// scroll margins reset and the cursor goes home. On the main screen
    /// its lines go into the history first, as on a new page. A device that
    /// sets 80 columns as it starts writes on a clean screen, not over (or,
    /// in insert mode, among) what was there.
    fn column_mode(&mut self) {
        if self.primary.is_none() {
            let used = (0..self.rows)
                .rev()
                .find(|&r| self.lines[r].iter().any(|c| c.ch != ' '));
            if let Some(last) = used {
                for r in 0..=last {
                    let line = self.lines[r].clone();
                    self.push_scrollback(line);
                }
            }
        }
        for r in 0..self.rows {
            self.erase_cells(r, 0, self.cols);
        }
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
        self.move_to(0, 0);
    }

    fn enter_alt_screen(&mut self) {
        if self.primary.is_some() {
            return;
        }
        self.save_cursor();
        let blank = vec![vec![Cell::default(); self.cols]; self.rows];
        let lines = std::mem::replace(&mut self.lines, blank);
        self.primary = Some(Primary {
            lines,
            saved: self.saved.clone(),
        });
    }

    fn leave_alt_screen(&mut self) {
        if let Some(primary) = self.primary.take() {
            self.lines = primary.lines;
            self.saved = primary.saved;
            self.restore_cursor();
        }
    }

    /// Back to the normal screen with every mode at its default, keeping
    /// what is shown and the history: what a program left set (the scroll
    /// region, application keys, the alternate screen…) no longer applies.
    fn reset_modes(&mut self) {
        self.leave_alt_screen();
        self.pen = Style::default();
        self.wrap_pending = false;
        self.autowrap = true;
        self.cursor_visible = true;
        self.app_cursor_keys = false;
        self.bracketed_paste = false;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
        self.charsets = [Charset::Ascii; 2];
        self.gl = 0;
        self.saved = Saved::default();
        self.tabs = default_tabs(self.cols);
        self.insert_mode = false;
        self.last_char = None;
        self.display_offset = 0;
    }

    fn reset(&mut self) {
        let fresh = Screen::new(self.cols, self.rows, self.scrollback_limit);
        let scrollback = std::mem::take(&mut self.scrollback);
        let rewrites = self.rewrites + 1;
        *self = fresh;
        self.scrollback = scrollback;
        self.rewrites = rewrites;
    }

    fn set_mode(&mut self, params: &[u16], private: bool, on: bool) {
        for &mode in params {
            match (private, mode) {
                (true, 1) => self.app_cursor_keys = on,
                (true, 7) => self.autowrap = on,
                (true, 25) => self.cursor_visible = on,
                (true, 47 | 1047 | 1049) => {
                    if on {
                        self.enter_alt_screen();
                    } else {
                        self.leave_alt_screen();
                    }
                }
                (true, 2004) => self.bracketed_paste = on,
                // 132 or 80 columns: the width stays the window's.
                (true, 3) => self.column_mode(),
                (false, 4) => self.insert_mode = on,
                (private, mode) => unsupported(&format!(
                    "mode {}{mode} {}",
                    if private { "?" } else { "" },
                    if on { "set" } else { "reset" }
                )),
            }
        }
    }

    fn sgr(&mut self, params: &Params) {
        let groups: Vec<&[u16]> = params.iter().collect();
        if groups.is_empty() {
            self.pen = Style::default();
            return;
        }
        let mut i = 0;
        while i < groups.len() {
            let group = groups[i];
            // vte gives every group a first number; not taken on trust.
            let code = group.first().copied().unwrap_or(0);
            match code {
                0 => self.pen = Style::default(),
                1 => self.pen.bold = true,
                2 => self.pen.dim = true,
                3 => self.pen.italic = true,
                4 => self.pen.underline = true,
                7 => self.pen.reverse = true,
                22 => {
                    self.pen.bold = false;
                    self.pen.dim = false;
                }
                23 => self.pen.italic = false,
                24 => self.pen.underline = false,
                27 => self.pen.reverse = false,
                30..=37 => self.pen.fg = Color::Indexed((code - 30) as u8),
                39 => self.pen.fg = Color::Default,
                40..=47 => self.pen.bg = Color::Indexed((code - 40) as u8),
                49 => self.pen.bg = Color::Default,
                90..=97 => self.pen.fg = Color::Indexed((code - 90 + 8) as u8),
                100..=107 => self.pen.bg = Color::Indexed((code - 100 + 8) as u8),
                38 | 48 => {
                    // Colon form keeps the colour in one group (38:2:r:g:b);
                    // semicolon form spreads it over the following groups.
                    let (spec, used): (Vec<u16>, usize) = if group.len() > 1 {
                        (group[1..].to_vec(), 0)
                    } else {
                        let rest: Vec<u16> = groups[i + 1..]
                            .iter()
                            .map(|g| g.first().copied().unwrap_or(0))
                            .collect();
                        let used = match rest.first() {
                            Some(5) => 2,
                            Some(2) => 4,
                            _ => 0,
                        };
                        (rest, used)
                    };
                    let color = match spec.as_slice() {
                        [5, n, ..] => Some(Color::Indexed(*n as u8)),
                        // Colon form may carry a colour-space id: 38:2::r:g:b.
                        [2, _, r, g, b] if group.len() > 1 => {
                            Some(Color::Rgb(*r as u8, *g as u8, *b as u8))
                        }
                        [2, r, g, b, ..] => Some(Color::Rgb(*r as u8, *g as u8, *b as u8)),
                        _ => None,
                    };
                    if let Some(color) = color {
                        if code == 38 {
                            self.pen.fg = color;
                        } else {
                            self.pen.bg = color;
                        }
                    }
                    i += used.min(groups.len() - i - 1);
                }
                _ => {}
            }
            i += 1;
        }
    }
}

fn cells_text(cells: impl AsRef<[Cell]>) -> String {
    let text: String = cells.as_ref().iter().map(|c| c.ch).collect();
    text.trim_end().to_string()
}

impl Perform for Screen {
    fn print(&mut self, c: char) {
        self.put_char(c);
        self.last_char = Some(c);
    }

    fn execute(&mut self, byte: u8) {
        self.last_char = None;
        match byte {
            0x07 => self.bell = true,
            0x08 => {
                self.cursor.col = self.cursor.col.saturating_sub(1);
                self.wrap_pending = false;
            }
            0x09 => self.tab_forward(1),
            0x0A..=0x0C => {
                self.linefeed();
                self.wrap_pending = false;
            }
            0x0E => self.gl = 1,
            0x0F => self.gl = 0,
            0x0D => {
                self.cursor.col = 0;
                self.wrap_pending = false;
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore {
            return;
        }
        let private = intermediates.first() == Some(&b'?');
        // A group without a number counts as missing (the default).
        let raw: Vec<u16> = params
            .iter()
            .map(|g| g.first().copied().unwrap_or(0))
            .collect();
        // Missing or zero parameters mean "use the default".
        let arg = |i: usize, default: usize| -> usize {
            match raw.get(i) {
                Some(&v) if v != 0 => v as usize,
                _ => default,
            }
        };
        let Cursor { row, col } = self.cursor;
        let last_char = self.last_char.take();
        match (action, private) {
            ('A', false) => self.move_to(row.saturating_sub(arg(0, 1)), col),
            ('B' | 'e', false) => self.move_to(row + arg(0, 1), col),
            ('C' | 'a', false) => self.move_to(row, col + arg(0, 1)),
            ('D', false) => self.move_to(row, col.saturating_sub(arg(0, 1))),
            ('E', false) => self.move_to(row + arg(0, 1), 0),
            ('F', false) => self.move_to(row.saturating_sub(arg(0, 1)), 0),
            ('G' | '`', false) => self.move_to(row, arg(0, 1) - 1),
            ('d', false) => self.move_to(arg(0, 1) - 1, col),
            ('H' | 'f', false) => self.move_to(arg(0, 1) - 1, arg(1, 1) - 1),
            ('J', _) => self.erase_display(raw.first().copied().unwrap_or(0) as usize),
            ('K', _) => self.erase_line(raw.first().copied().unwrap_or(0) as usize),
            ('L', false) => self.insert_lines(arg(0, 1)),
            ('M', false) => self.delete_lines(arg(0, 1)),
            ('@', false) => self.insert_chars(arg(0, 1)),
            ('P', false) => self.delete_chars(arg(0, 1)),
            ('X', false) => self.erase_cells(row, col, col + arg(0, 1)),
            ('I', false) => self.tab_forward(arg(0, 1)),
            ('Z', false) => self.tab_back(arg(0, 1)),
            ('g', false) => match raw.first().copied().unwrap_or(0) {
                0 => self.tabs[col] = false,
                3 => self.tabs.fill(false),
                _ => {}
            },
            // REP: the last character again, no more than a screenful.
            ('b', false) => {
                if let Some(c) = last_char {
                    for _ in 0..arg(0, 1).min(self.cols * self.rows) {
                        self.put_char(c);
                    }
                    self.last_char = Some(c);
                }
            }
            ('S', false) => self.scroll_up(arg(0, 1)),
            ('T', false) => self.scroll_down(arg(0, 1)),
            ('m', false) => self.sgr(params),
            ('r', false) => {
                let top = arg(0, 1) - 1;
                let bottom = arg(1, self.rows).min(self.rows) - 1;
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                    self.move_to(0, 0);
                }
            }
            ('s', false) => self.save_cursor(),
            ('u', false) => self.restore_cursor(),
            ('h', _) => self.set_mode(&raw, private, true),
            ('l', _) => self.set_mode(&raw, private, false),
            ('n', false) => match arg(0, 0) {
                5 => self.output.extend_from_slice(b"\x1b[0n"),
                6 => {
                    let reply = format!("\x1b[{};{}R", row + 1, col + 1);
                    self.output.extend_from_slice(reply.as_bytes());
                }
                _ => {}
            },
            ('c', false) if intermediates.is_empty() && arg(0, 0) == 0 => {
                // Primary device attributes: VT100 with advanced video option.
                self.output.extend_from_slice(b"\x1b[?1;2c");
            }
            _ => unsupported(&format!(
                "CSI {}{action}",
                String::from_utf8_lossy(intermediates)
            )),
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore {
            return;
        }
        if let [designator] = intermediates {
            let slot = match designator {
                b'(' => 0,
                b')' => 1,
                _ => return,
            };
            self.charsets[slot] = match byte {
                b'0' => Charset::DecGraphics,
                _ => Charset::Ascii,
            };
            return;
        }
        if !intermediates.is_empty() {
            return;
        }
        self.last_char = None;
        match byte {
            b'7' => self.save_cursor(),
            b'H' => {
                let col = self.cursor.col;
                self.tabs[col] = true;
            }
            b'8' => self.restore_cursor(),
            b'D' => self.linefeed(),
            b'E' => {
                self.cursor.col = 0;
                self.linefeed();
            }
            b'M' => self.reverse_index(),
            b'c' => self.reset(),
            _ => unsupported(&format!("ESC {}", byte as char)),
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        if let [kind, title, ..] = params
            && matches!(*kind, b"0" | b"2")
        {
            self.title = String::from_utf8_lossy(title).into_owned();
        }
    }
}

/// A terminal: escape-sequence parser plus the screen it draws on.
pub struct Terminal {
    parser: Parser,
    screen: Screen,
    /// Counts changes to what is held (output, resizing), so work done on
    /// the contents can tell when it is out of date.
    generation: u64,
}

impl Terminal {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self::with_scrollback(cols, rows, DEFAULT_SCROLLBACK)
    }

    pub fn with_scrollback(cols: usize, rows: usize, scrollback_limit: usize) -> Self {
        Self {
            parser: Parser::new(),
            screen: Screen::new(cols, rows, scrollback_limit),
            generation: 0,
        }
    }

    /// Feeds bytes received from the remote side.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.screen, bytes);
        self.generation += 1;
    }

    /// See [`Screen::set_scrollback_limit`].
    pub fn set_scrollback_limit(&mut self, limit: usize) {
        self.screen.set_scrollback_limit(limit);
        self.generation += 1;
    }

    /// Changes with every change to the contents.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn screen_mut(&mut self) -> &mut Screen {
        &mut self.screen
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.screen.resize(cols, rows);
        self.generation += 1;
    }

    /// *Reset terminal*: the normal screen, every mode at its default and
    /// a half-read escape sequence dropped; the text shown and the history
    /// stay. Nothing is sent to the other side.
    pub fn reset(&mut self) {
        self.parser = Parser::new();
        self.screen.reset_modes();
        self.generation += 1;
    }

    /// See [`Screen::clear_scrollback`]. Nothing is sent to the other side.
    pub fn clear_scrollback(&mut self) {
        self.screen.clear_scrollback();
        self.generation += 1;
    }

    /// See [`Screen::clear_screen`]. Nothing is sent to the other side.
    pub fn clear_screen(&mut self) -> bool {
        let cleared = self.screen.clear_screen();
        if cleared {
            self.generation += 1;
        }
        cleared
    }

    /// Bytes the terminal must send back to the remote side (DSR, DA replies).
    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.screen.output)
    }
}

/// A sequence this terminal does not act on, written to the detailed log
/// once per kind (a program may send it on every redraw).
fn unsupported(what: &str) {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let seen = SEEN.get_or_init(Mutex::default);
    let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() < 200 && seen.insert(what.to_string()) {
        tracing::debug!("not supported: {what}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_regex_that_backtracks_badly_gives_up() {
        // A backreference makes fancy-regex backtrack: exponential here.
        let re = remote_regex(r"(a|aa)+\1c").unwrap();
        let line = "a".repeat(40);
        let started = std::time::Instant::now();
        assert!(re.is_match(&line).is_err(), "stopped, not matched");
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        // Ordinary rules are not affected.
        let ok = remote_regex(r"(?i)\berror\b").unwrap();
        assert_eq!(ok.is_match("Link ERROR on port 3").ok(), Some(true));
    }

    #[test]
    fn a_smaller_history_drops_the_oldest_lines() {
        let mut t = Terminal::with_scrollback(10, 2, 100);
        t.feed(b"1\r\n2\r\n3\r\n4\r\n5");
        assert_eq!(t.screen().scrollback_len(), 3);
        let base = t.screen().history_base();
        t.set_scrollback_limit(1);
        let s = t.screen();
        assert_eq!(s.scrollback_len(), 1);
        assert_eq!(s.history_base(), base + 2);
        assert_eq!(s.line_at(0).unwrap()[0].ch, '3');
    }

    fn row_text(t: &Terminal, row: usize) -> String {
        t.screen()
            .line(row)
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn narrowing_and_widening_brings_lines_back() {
        let mut t = term(20, 4, "abcdefghijklmnop\r\n$ ");
        t.resize(8, 4);
        assert_eq!(row_text(&t, 0), "abcdefgh");
        assert_eq!(row_text(&t, 1), "ijklmnop");
        assert_eq!(row_text(&t, 2), "$");
        assert_eq!((t.screen().cursor().row, t.screen().cursor().col), (2, 2));
        t.resize(20, 4);
        assert_eq!(row_text(&t, 0), "abcdefghijklmnop");
        assert_eq!(row_text(&t, 1), "$");
        assert_eq!((t.screen().cursor().row, t.screen().cursor().col), (1, 2));
        // What is typed next lands after the prompt.
        t.feed(b"ls");
        assert_eq!(row_text(&t, 1), "$ ls");
    }

    #[test]
    fn history_lines_stop_at_their_last_character() {
        let mut t = Terminal::with_scrollback(200, 2, 100);
        // Plain text; a blank coloured to the edge; a line that wraps.
        t.feed(b"short\r\n\x1b[44m\x1b[K\x1b[0mblue\r\n");
        t.feed(&[b'x'; 250]);
        t.feed(b"\r\nlast\r\n\r\n");
        let s = t.screen();
        assert_eq!(s.scrollback_line(0).unwrap().len(), 5);
        // The coloured blanks go to the edge, so the line keeps its width.
        assert_eq!(s.scrollback_line(1).unwrap().len(), 200);
        // The row that goes on in the next keeps its mark, at the edge.
        let wrapped = s.scrollback_line(2).unwrap();
        assert_eq!(wrapped.len(), 200);
        assert!(wrapped.last().unwrap().is_wrapped());
        assert_eq!(s.scrollback_line(3).unwrap().len(), 50);
        // Copying the history reads as before.
        let text = s.text_range((0, 0), (4, 199));
        assert_eq!(text, format!("short\nblue\n{}\nlast", "x".repeat(250)));
        // A narrower and a wider screen: the text comes back the same.
        t.resize(80, 2);
        t.resize(200, 2);
        let s = t.screen();
        let n = s.total_lines();
        let text = s.text_range((0, 0), (n - 1, 199));
        assert!(
            text.starts_with(&format!("short\nblue\n{}\nlast", "x".repeat(250))),
            "{text:?}"
        );
    }

    /// History, screen and cursor after re-wrapping.
    type Reflowed = (Vec<Vec<Cell>>, Vec<Vec<Cell>>, (usize, usize));

    /// Re-wrapping as it was done before history was packed: everything
    /// unpacked at once. The packed one, a line at a time, must come out
    /// the same.
    fn reflow_as_before(
        physical: Vec<Vec<Cell>>,
        (cursor_at, cursor_offset): (usize, usize),
        (cols, rows, limit): (usize, usize, usize),
    ) -> Reflowed {
        let mut logical: Vec<Vec<Cell>> = Vec::new();
        let mut cursor = (0usize, 0usize);
        let mut current: Vec<Cell> = Vec::new();
        let used = physical
            .iter()
            .rposition(|l| l.iter().any(|c| *c != Cell::default()))
            .map_or(0, |i| i + 1)
            .max(cursor_at + 1)
            .min(physical.len());
        for (i, mut line) in physical.into_iter().take(used).enumerate() {
            let wrapped = line.last().is_some_and(Cell::is_wrapped);
            if let Some(last) = line.last_mut() {
                last.flags &= !Cell::WRAPPED;
            }
            if i == cursor_at {
                cursor = (logical.len(), current.len() + cursor_offset);
            }
            current.extend(line);
            if !wrapped {
                logical.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            logical.push(current);
        }
        for (i, line) in logical.iter_mut().enumerate() {
            let keep = if i == cursor.0 { cursor.1 } else { 0 };
            let end = line
                .iter()
                .rposition(|c| *c != Cell::default())
                .map_or(0, |p| p + 1)
                .max(keep.min(line.len()));
            line.truncate(end);
        }
        let mut out: Vec<Vec<Cell>> = Vec::new();
        let mut new_cursor = (0usize, 0usize);
        for (i, line) in logical.into_iter().enumerate() {
            let start = out.len();
            let mut row: Vec<Cell> = Vec::new();
            for cell in line {
                let need = if cell.is_wide() { 2 } else { 1 };
                if row.len() + need > cols && !row.is_empty() {
                    row.resize(cols, Cell::default());
                    row[cols - 1].flags |= Cell::WRAPPED;
                    out.push(std::mem::take(&mut row));
                }
                row.push(cell);
            }
            row.resize(cols, Cell::default());
            out.push(row);
            if i == cursor.0 {
                let r = cursor.1 / cols;
                while out.len() < start + r + 1 {
                    out.push(vec![Cell::default(); cols]);
                }
                new_cursor = (start + r, cursor.1 % cols);
            }
        }
        if out.is_empty() {
            out.push(vec![Cell::default(); cols]);
        }
        let end = out.len().max(new_cursor.0 + 1);
        let top = end.saturating_sub(rows);
        let mut screen = out.split_off(top);
        screen.resize(rows, vec![Cell::default(); cols]);
        let history: Vec<Vec<Cell>> = out
            .into_iter()
            .map(|mut l| {
                let end = l
                    .iter()
                    .rposition(|c| *c != Cell::default())
                    .map_or(0, |p| p + 1);
                l.truncate(end);
                l
            })
            .collect();
        let skip = history.len().saturating_sub(limit);
        let history = history.into_iter().skip(skip).collect();
        let cursor = (
            new_cursor.0.saturating_sub(top).min(rows - 1),
            new_cursor.1.min(cols - 1),
        );
        (history, screen, cursor)
    }

    /// Text of every kind (colours, wide characters, long lines, blank
    /// ones), re-wrapped to one width after another: the same as before.
    #[test]
    fn reflow_of_packed_history_matches_the_unpacked_one() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for round in 0..60 {
            let limit = [5, 50, 1000][round % 3];
            let mut t =
                Terminal::with_scrollback(20 + next(60) as usize, 4 + next(10) as usize, limit);
            for _ in 0..(20 + next(200)) {
                let mut line = String::new();
                for _ in 0..next(140) {
                    match next(12) {
                        0 => line.push_str("\x1b[31m"),
                        1 => line.push_str("\x1b[0m"),
                        2 => line.push('日'),
                        3 => line.push(' '),
                        4 => line.push_str("\x1b[44m "),
                        _ => line.push((b'a' + next(26) as u8) as char),
                    }
                }
                t.feed(line.as_bytes());
                t.feed(if next(5) == 0 { b"\r\n\r\n" } else { b"\r\n" });
            }
            // The cursor partway along a line, sometimes.
            if next(2) == 0 {
                t.feed(b"prompt$ some typing");
            }
            for _ in 0..4 {
                let s = t.screen();
                let physical: Vec<Vec<Cell>> = (0..s.total_lines())
                    .map(|i| s.line_at(i).unwrap().into_owned())
                    .collect();
                let cursor = (
                    s.scrollback_len() + s.cursor.row,
                    s.cursor.col + usize::from(s.wrap_pending),
                );
                // A new width (only then is it re-wrapped).
                let mut cols = s.cols;
                while cols == s.cols {
                    cols = 10 + next(90) as usize;
                }
                let rows = 3 + next(12) as usize;
                let (history, screen, at) = reflow_as_before(physical, cursor, (cols, rows, limit));
                t.resize(cols, rows);
                let s = t.screen();
                let got: Vec<Vec<Cell>> = (0..s.scrollback_len())
                    .map(|i| s.scrollback_line(i).unwrap().into_owned())
                    .collect();
                if got != history {
                    let show = |l: &[Vec<Cell>]| -> Vec<String> {
                        l.iter()
                            .map(|c| {
                                format!(
                                    "{}{}",
                                    cells_text(c),
                                    if c.last().is_some_and(Cell::is_wrapped) {
                                        "↩"
                                    } else {
                                        ""
                                    }
                                )
                            })
                            .collect()
                    };
                    let first = got.iter().zip(&history).position(|(a, b)| a != b);
                    panic!(
                        "history, round {round}, {cols}x{rows}: {} lines vs {}, first differing {first:?}\n got {:?}\nwant {:?}",
                        got.len(),
                        history.len(),
                        first.map(|i| show(&got[i.saturating_sub(1)..(i + 2).min(got.len())])),
                        first.map(|i| show(
                            &history[i.saturating_sub(1)..(i + 2).min(history.len())]
                        )),
                    );
                }
                assert_eq!(s.lines, screen, "screen, round {round}, {cols}x{rows}");
                assert_eq!((s.cursor.row, s.cursor.col), at, "cursor, round {round}");
            }
        }
    }

    #[test]
    fn reflow_moves_overflow_into_scrollback() {
        let mut t = term(10, 3, "1234567890abcdefghij\r\nline2\r\n$ ");
        t.resize(5, 3);
        // 4 rows for the long line, 1 each for the others: 2 go to history.
        assert_eq!(t.screen().scrollback_len(), 3);
        assert_eq!(row_text(&t, 2), "$");
        t.resize(10, 3);
        assert_eq!(t.screen().scrollback_len(), 1, "as before: 4 rows, 3 shown");
        assert_eq!(row_text(&t, 0), "abcdefghij");
        assert_eq!(row_text(&t, 1), "line2");
        assert_eq!(row_text(&t, 2), "$");
    }

    fn term(cols: usize, rows: usize, input: &str) -> Terminal {
        let mut t = Terminal::with_scrollback(cols, rows, 100);
        t.feed(input.as_bytes());
        t
    }

    #[test]
    fn prints_and_moves_with_cr_lf() {
        let t = term(10, 3, "ab\r\ncd");
        assert_eq!(t.screen().line_text(0), "ab");
        assert_eq!(t.screen().line_text(1), "cd");
        assert_eq!(t.screen().cursor(), Cursor { row: 1, col: 2 });
    }

    #[test]
    fn tab_stops_forward_and_back() {
        // HT and CHT go to the next stop, CBT (`CSI Z`) to the previous one.
        let t = term(40, 2, "ab\tc\x1b[2Id");
        assert_eq!(t.screen().line_text(0), "ab      c               d");
        let t = term(40, 2, "\x1b[1;20H\x1b[Zx\x1b[2Zy");
        assert_eq!(t.screen().line_text(0), "        y       x");
        // HTS sets a stop, TBC clears one or all.
        let t = term(40, 2, "\x1b[1;4H\x1bH\r\tx");
        assert_eq!(t.screen().line_text(0), "   x");
        let t = term(40, 2, "\x1b[1;4H\x1bH\x1b[g\r\ty");
        assert_eq!(
            t.screen().line_text(0),
            "        y",
            "the cleared stop is skipped"
        );
        let t = term(40, 2, "\x1b[3g\tz");
        assert_eq!(t.screen().cursor().col, 40 - 1, "no stops: the last column");
    }

    #[test]
    fn nano_erasing_with_back_tabs() {
        // What nano 8.1 (through ncurses) sent while a domain was erased with
        // Backspace: some steps go back to a tab stop with CBT (`CSI Z`)
        // instead of BS. Without CBT the line came out garbled.
        let mut t = Terminal::new(184, 53);
        t.feed(b"\x1b[6;5Hserver_name repo.sample.net.br;");
        t.feed(
            b"\x1b[6;35H \x08\x08 \x08\x1b[Z \x1b[Z\x08 \x08\x08 \x08\x08 \x08\x08 \x08\x08 \x08\
              \x08 \x08\x08 \x08\x1b[Z \x1b[Z\x08 \x08\x08 \x08\r\x1b[51d\x1b[K\x1b[6;22H \x08\x08 \
              \x08\x08 \x08\x08 \x08\x08 \x08\x1b[Z \x1b[Z\r",
        );
        assert_eq!(t.screen().line_text(5), "    server_name");
    }

    #[test]
    fn reset_undoes_what_a_program_left_set() {
        let mut t = term(20, 6, "shell$ ");
        // A full-screen program's start, cut short: alternate screen, a
        // scroll region, application keys, insert mode, half a sequence.
        t.feed(b"\x1b[?1049h\x1b[2;3r\x1b[?1h\x1b[4h\x1b[?25l\x1b(0nano\x1b[1;");
        t.reset();
        let s = t.screen();
        assert!(!s.in_alt_screen());
        assert!(!s.app_cursor_keys());
        assert!(s.cursor_visible());
        assert_eq!(s.line_text(0), "shell$", "the normal screen's text stays");
        t.feed(b"ab\x1b[1;1Hx\r\n1\n2\n3\n4\n5\n6");
        let s = t.screen();
        assert_eq!(s.line_text(0), "1", "the whole screen scrolls again");
        assert!(s.scrollback_len() > 0);
        assert_eq!(
            s.scrollback_line(0).map(|l| l[0].ch),
            Some('x'),
            "no insert, plain text"
        );
    }

    #[test]
    fn insert_mode_shifts_the_line() {
        let t = term(10, 2, "abcdef\x1b[1;3H\x1b[4hXY\x1b[4lZ");
        assert_eq!(t.screen().line_text(0), "abXYZdef");
        let t = term(6, 2, "abcdef\x1b[1;1H\x1b[4hXY");
        assert_eq!(
            t.screen().line_text(0),
            "XYabcd",
            "what is pushed past the edge is lost"
        );
    }

    #[test]
    fn repeats_the_last_character() {
        let t = term(20, 2, "a-\x1b[5bb");
        assert_eq!(t.screen().line_text(0), "a------b");
        // Not after a control character or another sequence.
        let t = term(20, 2, "a\r\x1b[3bb\x1b[1C\x1b[3b");
        assert_eq!(t.screen().line_text(0), "b");
    }

    #[test]
    fn wraps_at_last_column() {
        let t = term(4, 3, "abcdef");
        assert_eq!(t.screen().line_text(0), "abcd");
        assert_eq!(t.screen().line_text(1), "ef");
    }

    #[test]
    fn last_column_waits_before_wrapping() {
        let t = term(4, 3, "abcd\r\nx");
        assert_eq!(t.screen().line_text(0), "abcd");
        assert_eq!(t.screen().line_text(1), "x");
    }

    #[test]
    fn scrolls_into_bounded_scrollback() {
        let mut t = Terminal::with_scrollback(5, 2, 2);
        t.feed(b"1\r\n2\r\n3\r\n4\r\n5");
        let s = t.screen();
        assert_eq!(s.text(), "4\n5");
        assert_eq!(s.scrollback_len(), 2);
        assert_eq!(cells_text(s.scrollback_line(0).unwrap()), "2");
        assert_eq!(cells_text(s.scrollback_line(1).unwrap()), "3");
    }

    #[test]
    fn text_before_the_cursor_is_the_prompt() {
        let mut t = Terminal::new(80, 24);
        t.feed(b"login ok\r\nPassword: ");
        assert_eq!(t.screen().text_before_cursor(), "Password:");
        t.feed(b"\r\nrouter# show run");
        assert_eq!(t.screen().text_before_cursor(), "router# show run");
        t.feed(b"\x1b[9D");
        assert_eq!(t.screen().text_before_cursor(), "router#");
    }

    #[test]
    fn cursor_position_and_erase() {
        let t = term(5, 3, "aaaaa\r\nbbbbb\r\nccccc\x1b[2;3H\x1b[K");
        assert_eq!(t.screen().text(), "aaaaa\nbb\nccccc");
        let t = term(5, 3, "aaaaa\r\nbbbbb\x1b[2J");
        assert_eq!(t.screen().text(), "\n\n");
    }

    #[test]
    fn insert_and_delete_characters() {
        let t = term(6, 1, "abcdef\x1b[1;2H\x1b[2P");
        assert_eq!(t.screen().line_text(0), "adef");
        let t = term(6, 1, "abcdef\x1b[1;2H\x1b[2@");
        assert_eq!(t.screen().line_text(0), "a  bcd");
    }

    #[test]
    fn scroll_region_keeps_lines_outside() {
        let t = term(3, 4, "top\r\nr1\r\nr2\r\nbot\x1b[2;3r\x1b[3;1H\n");
        assert_eq!(t.screen().text(), "top\nr2\n\nbot");
        assert_eq!(t.screen().scrollback_len(), 0);
    }

    #[test]
    fn sgr_colours_and_attributes() {
        let t = term(
            10,
            1,
            "\x1b[1;31ma\x1b[38;5;196mb\x1b[38;2;1;2;3;48;5;4mc\x1b[0;7md",
        );
        let line = t.screen().line(0);
        assert_eq!(line[0].style.fg, Color::Indexed(1));
        assert!(line[0].style.bold);
        assert_eq!(line[1].style.fg, Color::Indexed(196));
        assert_eq!(line[2].style.fg, Color::Rgb(1, 2, 3));
        assert_eq!(line[2].style.bg, Color::Indexed(4));
        assert_eq!(line[3].style.fg, Color::Default);
        assert!(line[3].style.reverse && !line[3].style.bold);
    }

    #[test]
    fn sgr_colon_form() {
        let t = term(10, 1, "\x1b[38:2::10:20:30ma\x1b[48:5:9mb");
        let line = t.screen().line(0);
        assert_eq!(line[0].style.fg, Color::Rgb(10, 20, 30));
        assert_eq!(line[1].style.bg, Color::Indexed(9));
    }

    #[test]
    fn osc_sets_title() {
        let t = term(10, 1, "\x1b]0;router-01\x07");
        assert_eq!(t.screen().title(), "router-01");
    }

    #[test]
    fn answers_cursor_position_and_device_attributes() {
        let mut t = term(10, 5, "\x1b[3;4H\x1b[6n\x1b[c");
        assert_eq!(t.take_output(), b"\x1b[3;4R\x1b[?1;2c");
        assert!(t.take_output().is_empty());
    }

    #[test]
    fn alternate_screen_restores_primary() {
        let mut t = term(10, 2, "shell$ ");
        t.feed(b"\x1b[?1049h\x1b[Hvim");
        assert!(t.screen().in_alt_screen());
        assert_eq!(t.screen().line_text(0), "vim");
        t.feed(b"\x1b[?1049l");
        assert!(!t.screen().in_alt_screen());
        assert_eq!(t.screen().line_text(0), "shell$");
        assert_eq!(t.screen().cursor(), Cursor { row: 0, col: 7 });
    }

    #[test]
    fn mode_flags() {
        let t = term(10, 2, "\x1b[?1h\x1b[?2004h\x1b[?25l");
        assert!(t.screen().app_cursor_keys());
        assert!(t.screen().bracketed_paste());
        assert!(!t.screen().cursor_visible());
    }

    #[test]
    fn shrinking_moves_top_lines_to_scrollback() {
        let mut t = term(5, 4, "a\r\nb\r\nc\r\nd");
        t.resize(3, 2);
        assert_eq!(t.screen().text(), "c\nd");
        assert_eq!(t.screen().scrollback_len(), 2);
        assert_eq!(t.screen().cursor(), Cursor { row: 1, col: 1 });
    }

    #[test]
    fn shrinking_drops_blank_rows_before_text() {
        // A banner and a prompt at the top: a panel shown below takes
        // the empty rows, not the banner.
        let mut t = term(10, 6, "banner\r\nline\r\n$ ");
        t.resize(10, 4);
        assert_eq!(t.screen().scrollback_len(), 0);
        assert_eq!(t.screen().line_text(0), "banner");
        assert_eq!(t.screen().cursor(), Cursor { row: 2, col: 2 });
    }

    #[test]
    fn showing_and_hiding_a_panel_leaves_the_text_in_place() {
        let mut t = term(10, 4, "a\r\nb\r\nc\r\nd\r\n$ ");
        let before = (
            t.screen().text(),
            t.screen().scrollback_len(),
            t.screen().cursor(),
        );
        for _ in 0..3 {
            t.resize(10, 2);
            assert_eq!(t.screen().text(), "d\n$");
            t.resize(10, 4);
            assert_eq!(
                (
                    t.screen().text(),
                    t.screen().scrollback_len(),
                    t.screen().cursor()
                ),
                before
            );
        }
        // Blank rows below a short screen the same, over and over.
        let mut t = term(10, 6, "banner\r\n$ ");
        for _ in 0..3 {
            t.resize(10, 3);
            t.resize(10, 6);
        }
        assert_eq!(t.screen().scrollback_len(), 0);
        assert_eq!(t.screen().line_text(0), "banner");
        assert_eq!(t.screen().cursor(), Cursor { row: 1, col: 2 });
    }

    #[test]
    fn a_taller_screen_takes_back_only_what_resizing_pushed() {
        // History written by the program stays history.
        let mut t = term(10, 3, "a\r\nb\r\nc\r\nd\r\n$ ");
        assert_eq!(t.screen().scrollback_len(), 2);
        t.resize(10, 5);
        assert_eq!(t.screen().scrollback_len(), 2);
        assert_eq!(t.screen().cursor().row, 2);
        // Output after a shrink ends what a taller screen takes back.
        t.resize(10, 2);
        assert_eq!(t.screen().scrollback_len(), 3);
        t.feed(b"\r\nx");
        t.resize(10, 4);
        assert_eq!(t.screen().scrollback_len(), 4);
        assert_eq!(t.screen().line_text(1), "x");
    }

    #[test]
    fn wide_characters_take_two_cells() {
        let t = term(6, 2, "a日b");
        let line = t.screen().line(0);
        assert!(line[1].is_wide() && line[2].is_spacer());
        assert_eq!(line[3].ch, 'b');
        assert_eq!(t.screen().cursor().col, 4);
        assert_eq!(t.screen().text_range((0, 0), (0, 5)), "a日b");
    }

    #[test]
    fn wide_character_at_last_column_wraps() {
        let t = term(4, 2, "abc日");
        assert_eq!(t.screen().line_text(0), "abc");
        assert_eq!(t.screen().line(1)[0].ch, '日');
        assert!(t.screen().line(0)[3].is_wrapped());
    }

    #[test]
    fn overwriting_half_a_wide_character_clears_it() {
        let t = term(6, 1, "日本\x1b[1;2Hx");
        let line = t.screen().line(0);
        assert_eq!(line[0].ch, ' ');
        assert!(!line[0].is_wide());
        assert_eq!(line[1].ch, 'x');
        assert!(line[2].is_wide());
    }

    #[test]
    fn dec_line_drawing() {
        let t = term(10, 2, "\x1b(0lqqk\x1b(B ok\r\n\x1b)0\x0ex\x0fx");
        assert_eq!(t.screen().line_text(0), "┌──┐ ok");
        assert_eq!(t.screen().line_text(1), "│x");
    }

    #[test]
    fn the_column_mode_starts_a_new_page() {
        // A banner, then a device's start-up: margins, origin, autowrap,
        // new line mode off, insert mode on, 80 columns.
        let mut t = Terminal::with_scrollback(20, 6, 100);
        t.feed(b"banner one\r\nbanner two\r\n$ telnet olt\r\n");
        t.feed(b"\x1b[;r\x1b[?6l\x1b[?7l\x1b[20l\x1b[4h\x1b[?3l\r\n< \r\n\n   ALARM\r\n");
        let s = t.screen();
        // On a clean screen, nothing written over or among the old text…
        assert_eq!(s.line_text(0), "");
        assert_eq!(s.line_text(1), "<");
        assert_eq!(s.line_text(3), "   ALARM");
        // …which is in the history, in order.
        assert_eq!(s.cols(), 20);
        let history: Vec<String> = (0..s.scrollback_len())
            .map(|i| cells_text(s.scrollback_line(i).unwrap()))
            .collect();
        assert_eq!(history, ["banner one", "banner two", "$ telnet olt"]);
    }

    #[test]
    fn scrollback_viewport_stays_anchored() {
        let mut t = Terminal::with_scrollback(4, 2, 100);
        t.feed(b"1\r\n2\r\n3\r\n4");
        t.screen_mut().scroll_display(2);
        let s = t.screen();
        assert_eq!(s.display_offset(), 2);
        assert_eq!(cells_text(s.view_line(0)), "1");
        assert_eq!(cells_text(s.view_line(1)), "2");
        t.feed(b"\r\n5");
        assert_eq!(cells_text(t.screen().view_line(0)), "1");
        t.screen_mut().scroll_display(-100);
        assert_eq!(t.screen().display_offset(), 0);
        assert_eq!(cells_text(t.screen().view_line(1)), "5");
        t.screen_mut().scroll_display(100);
        assert_eq!(t.screen().display_offset(), 3);
    }

    #[test]
    fn text_range_joins_soft_wraps_only() {
        let t = term(4, 4, "abcdef\r\nxy  ");
        let s = t.screen();
        assert_eq!(s.text_range((0, 0), (2, 3)), "abcdef\nxy");
        assert_eq!(s.text_range((2, 1), (0, 2)), "cdef\nxy");
    }

    #[test]
    fn clear_scrollback_drops_the_history_and_keeps_the_screen() {
        let mut t = Terminal::new(10, 3);
        t.feed(b"a\r\nb\r\nc\r\nd\r\ne");
        assert_eq!(t.screen().scrollback_len(), 2);
        let base = t.screen().history_base();
        let generation = t.generation();
        t.clear_scrollback();
        let s = t.screen();
        assert_eq!(s.scrollback_len(), 0);
        assert_eq!(s.history_base(), base + 2, "marks follow");
        assert_eq!(s.text(), "c\nd\ne");
        assert!(t.generation() > generation, "searches look again");
    }

    #[test]
    fn clear_screen_keeps_the_cursor_line_at_the_top() {
        let mut t = Terminal::new(12, 4);
        t.feed(b"x\r\nout 1\r\nout 2\r\nout 3\r\n$ ls -l");
        assert_eq!(t.screen().scrollback_len(), 1);
        let col = t.screen().cursor().col;
        assert!(t.clear_screen());
        let s = t.screen();
        assert_eq!(
            s.text(),
            "$ ls -l\n\n\n",
            "the prompt on top, the rest empty"
        );
        assert_eq!((s.cursor().row, s.cursor().col), (0, col));
        assert_eq!(s.scrollback_len(), 1, "the history stays");
        // Typing goes on where it was.
        t.feed(b"a\r\nnext");
        assert_eq!(t.screen().text(), "$ ls -la\nnext\n\n");

        // Both: clear screen then scrollback.
        t.clear_scrollback();
        assert_eq!(t.screen().scrollback_len(), 0);

        // A full-screen program draws over it: left alone.
        t.feed(b"\x1b[?1049hvim");
        let before = t.screen().text();
        assert!(!t.clear_screen());
        assert_eq!(t.screen().text(), before);
    }

    #[test]
    fn history_base_counts_dropped_lines() {
        let mut t = Terminal::with_scrollback(4, 1, 2);
        t.feed(b"1\r\n2\r\n3\r\n4\r\n5");
        assert_eq!(t.screen().scrollback_len(), 2);
        assert_eq!(t.screen().history_base(), 2);
        t.feed(b"\x1b[3J");
        assert_eq!(t.screen().history_base(), 4);
    }

    #[test]
    fn xterm_palette() {
        assert_eq!(xterm_rgb(1), [205, 0, 0]);
        assert_eq!(xterm_rgb(16), [0, 0, 0]);
        assert_eq!(xterm_rgb(196), [255, 0, 0]);
        assert_eq!(xterm_rgb(231), [255, 255, 255]);
        assert_eq!(xterm_rgb(232), [8, 8, 8]);
        assert_eq!(Color::Default.to_rgb([1, 2, 3]), [1, 2, 3]);
    }
}
