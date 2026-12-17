//! Several sessions and folders picked at once in the session list, while
//! it is unlocked: a click picks one, Ctrl+click (⌘ on macOS) adds or
//! takes one away, Shift+click picks the rows between the last one picked
//! and this one, in the order the list shows them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// How a row was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// A plain click: this one only.
    Only,
    /// Ctrl or ⌘: added or taken away.
    Toggle,
    /// Shift: from the last one picked to this one.
    Range,
}

impl How {
    pub fn from(modifiers: eframe::egui::Modifiers) -> Self {
        if modifiers.shift {
            How::Range
        } else if modifiers.command {
            How::Toggle
        } else {
            How::Only
        }
    }
}

#[derive(Default, Debug)]
pub struct Picks {
    set: BTreeSet<PathBuf>,
    /// Where a Shift+click range starts.
    anchor: Option<PathBuf>,
}

impl Picks {
    /// `order`: the rows as the list shows them, folders and sessions.
    pub fn click(&mut self, path: &Path, how: How, order: &[PathBuf]) {
        match how {
            How::Only => {
                self.set.clear();
                self.set.insert(path.to_path_buf());
                self.anchor = Some(path.to_path_buf());
            }
            How::Toggle => {
                if !self.set.remove(path) {
                    self.set.insert(path.to_path_buf());
                }
                self.anchor = Some(path.to_path_buf());
            }
            How::Range => {
                let at = |p: &Path| order.iter().position(|o| o == p);
                match (self.anchor.as_deref().and_then(at), at(path)) {
                    (Some(a), Some(b)) => {
                        let (from, to) = (a.min(b), a.max(b));
                        self.set = order[from..=to].iter().cloned().collect();
                    }
                    // Nothing to start from: this one only.
                    _ => self.click(path, How::Only, order),
                }
            }
        }
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.set.contains(path)
    }

    pub fn len(&self) -> usize {
        self.set.len()
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    pub fn clear(&mut self) {
        self.set.clear();
        self.anchor = None;
    }

    /// Keeps only the picks `keep` says.
    pub fn retain(&mut self, mut keep: impl FnMut(&Path) -> bool) {
        self.set.retain(|p| keep(p));
        if self
            .anchor
            .as_deref()
            .is_some_and(|a| !self.set.contains(a))
        {
            self.anchor = None;
        }
    }

    /// The picks that are not inside a picked folder: what to delete or
    /// move (the rest goes with its folder).
    pub fn top(&self) -> Vec<PathBuf> {
        self.set
            .iter()
            .filter(|p| {
                !self
                    .set
                    .iter()
                    .any(|other| other != *p && p.starts_with(other))
            })
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Vec<PathBuf> {
        ["a", "a/x.toml", "a/y.toml", "b", "c.toml"]
            .iter()
            .map(PathBuf::from)
            .collect()
    }

    fn picked(p: &Picks) -> Vec<&str> {
        p.set.iter().map(|p| p.to_str().unwrap()).collect()
    }

    #[test]
    fn a_click_picks_one_and_ctrl_adds_or_takes_away() {
        let order = order();
        let mut p = Picks::default();
        p.click(Path::new("b"), How::Only, &order);
        p.click(Path::new("c.toml"), How::Toggle, &order);
        assert_eq!(picked(&p), ["b", "c.toml"]);
        p.click(Path::new("b"), How::Toggle, &order);
        assert_eq!(picked(&p), ["c.toml"]);
        p.click(Path::new("a"), How::Only, &order);
        assert_eq!(picked(&p), ["a"]);
    }

    #[test]
    fn shift_picks_the_rows_between_either_way() {
        let order = order();
        let mut p = Picks::default();
        p.click(Path::new("b"), How::Only, &order);
        p.click(Path::new("a/x.toml"), How::Range, &order);
        assert_eq!(picked(&p), ["a/x.toml", "a/y.toml", "b"]);
        // From the same start, the other way: the range is replaced.
        p.click(Path::new("c.toml"), How::Range, &order);
        assert_eq!(picked(&p), ["b", "c.toml"]);
        // With nothing to start from, Shift picks the one.
        let mut q = Picks::default();
        q.click(Path::new("a"), How::Range, &order);
        assert_eq!(picked(&q), ["a"]);
    }

    #[test]
    fn what_is_inside_a_picked_folder_goes_with_it() {
        let order = order();
        let mut p = Picks::default();
        p.click(Path::new("a"), How::Only, &order);
        p.click(Path::new("a/x.toml"), How::Toggle, &order);
        p.click(Path::new("c.toml"), How::Toggle, &order);
        assert_eq!(p.top(), [PathBuf::from("a"), PathBuf::from("c.toml")]);
        p.retain(|path| path != Path::new("a"));
        assert_eq!(
            p.top(),
            [PathBuf::from("a/x.toml"), PathBuf::from("c.toml")]
        );
        p.clear();
        assert!(p.is_empty());
    }
}
