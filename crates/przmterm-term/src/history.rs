//! Lines of history kept compact: their text, and where the style changes.
//!
//! A line on the screen is a row of [`Cell`]s, 20 bytes each. Kept that way,
//! 128,000 lines of a log took 260 MB for 13 MB of text (and the allocator's
//! leftovers about as much again). A [`Packed`] line keeps the characters
//! as UTF-8 and one [`Run`] per stretch of cells styled alike, none at all
//! for a plain line: about a tenth. It is unpacked only to be drawn,
//! searched or copied, a line at a time.

use crate::{Cell, Style};

/// A line of history: one character per cell (a wide character's second
/// half too), and the runs of cells styled alike. No runs: all plain
/// ([`Style::default`], no flags).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Packed {
    text: Box<str>,
    runs: Box<[Run]>,
}

/// Cells in a row with the same style and flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Run {
    cells: u32,
    style: Style,
    flags: u8,
}

impl Packed {
    /// Packs `cells` (a line of history, already cut after its last
    /// character).
    pub(crate) fn new(cells: &[Cell]) -> Self {
        let text: String = cells.iter().map(|c| c.ch).collect();
        let mut runs: Vec<Run> = Vec::new();
        for cell in cells {
            match runs.last_mut() {
                Some(run) if run.style == cell.style && run.flags == cell.flags => run.cells += 1,
                _ => runs.push(Run {
                    cells: 1,
                    style: cell.style,
                    flags: cell.flags,
                }),
            }
        }
        // A plain line needs no runs.
        if let [run] = runs.as_slice()
            && run.style == Style::default()
            && run.flags == 0
        {
            runs.clear();
        }
        Self {
            text: text.into_boxed_str(),
            runs: runs.into_boxed_slice(),
        }
    }

    /// The cells back.
    pub(crate) fn cells(&self) -> Vec<Cell> {
        let mut cells = Vec::with_capacity(self.len());
        let mut chars = self.text.chars();
        if self.runs.is_empty() {
            cells.extend(chars.map(|ch| Cell {
                ch,
                ..Cell::default()
            }));
            return cells;
        }
        for run in &self.runs {
            for ch in chars.by_ref().take(run.cells as usize) {
                cells.push(Cell {
                    ch,
                    style: run.style,
                    flags: run.flags,
                });
            }
        }
        cells
    }

    /// How many cells.
    pub(crate) fn len(&self) -> usize {
        if self.runs.is_empty() {
            self.text.chars().count()
        } else {
            self.runs.iter().map(|r| r.cells as usize).sum()
        }
    }

    /// Whether it goes on in the next line (its last cell soft-wraps).
    pub(crate) fn wraps(&self) -> bool {
        self.runs
            .last()
            .is_some_and(|r| r.flags & Cell::WRAPPED != 0)
    }

    /// The heap it takes, roughly: for tests and measuring.
    #[cfg(test)]
    pub(crate) fn heap(&self) -> usize {
        self.text.len() + self.runs.len() * std::mem::size_of::<Run>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

    fn plain(text: &str) -> Vec<Cell> {
        text.chars()
            .map(|ch| Cell {
                ch,
                ..Cell::default()
            })
            .collect()
    }

    #[test]
    fn a_plain_line_keeps_its_text_only() {
        let cells = plain("Dec 31 14:02:12 host systemd[1]: Started session-12.scope.");
        let packed = Packed::new(&cells);
        assert!(packed.runs.is_empty());
        assert_eq!(packed.cells(), cells);
        assert_eq!(packed.len(), cells.len());
        assert!(!packed.wraps());
        assert_eq!(packed.heap(), cells.len());
        assert_eq!(Packed::new(&[]).cells(), Vec::<Cell>::new());
    }

    #[test]
    fn styles_wide_characters_and_wraps_come_back() {
        let mut cells = plain("ok 日 error");
        let red = Style {
            fg: Color::Indexed(1),
            bold: true,
            ..Style::default()
        };
        for cell in &mut cells[5..] {
            cell.style = red;
        }
        // 日 takes two cells: itself and a spacer.
        cells[3].flags = Cell::WIDE;
        cells.insert(
            4,
            Cell {
                ch: ' ',
                flags: Cell::SPACER,
                ..Cell::default()
            },
        );
        let last = cells.len() - 1;
        cells[last].flags |= Cell::WRAPPED;
        let packed = Packed::new(&cells);
        assert_eq!(packed.cells(), cells);
        assert_eq!(packed.len(), cells.len());
        assert!(packed.wraps());
        // Smaller than the cells, even with a run every few of them.
        assert!(packed.heap() < cells.len() * std::mem::size_of::<Cell>());
    }
}
