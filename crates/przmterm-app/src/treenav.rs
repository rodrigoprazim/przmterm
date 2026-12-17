//! Moving through the session list or the script list with the keyboard,
//! while its search has the keys: the arrows mark a row (a folder or an
//! item), Right and Left open and close a folder, Enter opens the item (or
//! opens or closes the folder). Typing in the search marks the first match.

use eframe::egui;
use std::path::PathBuf;

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Folder(PathBuf),
    /// A session or a script.
    Item(PathBuf),
}

/// What Right, Left or Enter asks of the marked folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Open,
    Close,
    Toggle,
}

#[derive(Default)]
pub struct TreeNav {
    /// The marked row.
    mark: Option<Row>,
    /// The rows shown at the last frame, in order: what the arrows move
    /// through.
    order: Vec<Row>,
    /// The rows shown in this frame so far.
    shown: Vec<Row>,
    /// The search's text at the last frame: a new one marks its first
    /// match.
    filter: String,
    /// This frame: the list has the keys (its search does), so the mark
    /// shows.
    active: bool,
    fold: Option<Fold>,
    enter: bool,
    /// The mark moved: it is scrolled into view.
    scroll: bool,
}

impl TreeNav {
    /// Takes the list's keys, before its search box sees them, when the
    /// search has the keyboard (`active`). `filter` is the search's text.
    pub fn keys(&mut self, ui: &egui::Ui, active: bool, filter: &str) {
        self.active = active;
        self.fold = None;
        self.enter = false;
        self.scroll = false;
        if filter != self.filter {
            self.filter = filter.to_string();
            self.mark = None;
        }
        if !active {
            return;
        }
        let (step, fold, enter) = ui.input_mut(|i| {
            let none = egui::Modifiers::NONE;
            let step = if i.consume_key(none, egui::Key::ArrowDown) {
                1
            } else if i.consume_key(none, egui::Key::ArrowUp) {
                -1
            } else {
                0
            };
            // Right and Left are the search's while it has text to move in.
            let fold = if filter.is_empty() && i.consume_key(none, egui::Key::ArrowRight) {
                Some(Fold::Open)
            } else if filter.is_empty() && i.consume_key(none, egui::Key::ArrowLeft) {
                Some(Fold::Close)
            } else {
                None
            };
            (step, fold, i.consume_key(none, egui::Key::Enter))
        });
        if step != 0 && !self.order.is_empty() {
            let at = self
                .mark
                .as_ref()
                .and_then(|m| self.order.iter().position(|r| r == m));
            let next = match at {
                Some(at) => (at as isize + step).clamp(0, self.order.len() as isize - 1) as usize,
                None => 0,
            };
            self.mark = Some(self.order[next].clone());
            self.scroll = true;
        }
        self.fold = fold;
        if enter {
            self.fold = Some(Fold::Toggle);
            self.enter = true;
        }
    }

    /// Before a folder's row is drawn: whether it is to be opened (`true`)
    /// or closed, by the keys.
    pub fn fold_for(&self, row: &Row, open: bool) -> Option<bool> {
        if self.mark.as_ref() != Some(row) {
            return None;
        }
        match self.fold? {
            Fold::Open => Some(true),
            Fold::Close => Some(false),
            Fold::Toggle => Some(!open),
        }
    }

    /// A folder's place in the order, taken before its row is drawn (its
    /// items are drawn inside it, after it): for [`TreeNav::drawn`].
    pub fn place(&mut self, row: Row) -> usize {
        self.shown.push(row);
        self.shown.len() - 1
    }

    /// The row placed at `at`, drawn: outlined if marked while the list
    /// has the keys. Whether Enter opens it now.
    pub fn drawn(&mut self, ui: &egui::Ui, at: usize, response: &egui::Response) -> bool {
        let row = self.shown[at].clone();
        self.mark_row(ui, &row, response)
    }

    /// An item's row as it is drawn: [`TreeNav::place`] and
    /// [`TreeNav::drawn`] at once.
    pub fn row(&mut self, ui: &egui::Ui, row: Row, response: &egui::Response) -> bool {
        let at = self.place(row);
        self.drawn(ui, at, response)
    }

    fn mark_row(&mut self, ui: &egui::Ui, row: &Row, response: &egui::Response) -> bool {
        let marked = self.active && self.mark.as_ref() == Some(row);
        if marked {
            ui.painter().rect_stroke(
                response.rect.shrink(0.5),
                egui::CornerRadius::same(3),
                egui::Stroke::new(1.5, ui.visuals().selection.stroke.color),
                egui::StrokeKind::Inside,
            );
            if self.scroll {
                response.scroll_to_me(None);
            }
        }
        marked && self.enter && matches!(row, Row::Item(_))
    }

    /// After the list: what it showed is what the arrows move through next.
    /// With no mark (just opened, or a new search), its first item is
    /// marked: what Enter opens.
    /// The paths of the rows shown at the last frame, in order.
    pub fn order_paths(&self) -> Vec<PathBuf> {
        self.order
            .iter()
            .map(|r| match r {
                Row::Folder(p) | Row::Item(p) => p.clone(),
            })
            .collect()
    }

    pub fn end(&mut self) {
        self.order = std::mem::take(&mut self.shown);
        if self.mark.as_ref().is_none_or(|m| !self.order.contains(m)) {
            self.mark = self
                .order
                .iter()
                .find(|r| matches!(r, Row::Item(_)))
                .cloned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(nav: &mut TreeNav, list: &[Row]) {
        for r in list {
            nav.shown.push(r.clone());
        }
        nav.end();
    }

    #[test]
    fn the_first_item_is_marked_then_the_arrows_move() {
        let folder = Row::Folder("lab".into());
        let a = Row::Item("lab/a".into());
        let b = Row::Item("b".into());
        let mut nav = TreeNav::default();
        rows(&mut nav, &[folder.clone(), a.clone(), b.clone()]);
        // Not the folder: the first item.
        assert_eq!(nav.mark, Some(a.clone()));
        // Down, down (past the end it stays), up to the folder.
        for (step, want) in [(1, &b), (1, &b), (-1, &a), (-1, &folder), (-1, &folder)] {
            let at = nav
                .order
                .iter()
                .position(|r| Some(r) == nav.mark.as_ref())
                .unwrap();
            let next = (at as isize + step).clamp(0, 2) as usize;
            nav.mark = Some(nav.order[next].clone());
            assert_eq!(nav.mark.as_ref(), Some(want));
        }
        // The folder is closed: its item gone, the mark stays on it.
        rows(&mut nav, &[folder.clone(), b.clone()]);
        assert_eq!(nav.mark, Some(folder.clone()));
        // A mark no longer shown goes to the first item.
        nav.mark = Some(a);
        rows(&mut nav, &[folder, b.clone()]);
        assert_eq!(nav.mark, Some(b));
    }

    #[test]
    fn enter_and_the_side_arrows_open_and_close_the_marked_folder() {
        let folder = Row::Folder("lab".into());
        let mut nav = TreeNav {
            mark: Some(folder.clone()),
            ..TreeNav::default()
        };
        nav.fold = Some(Fold::Open);
        assert_eq!(nav.fold_for(&folder, false), Some(true));
        nav.fold = Some(Fold::Close);
        assert_eq!(nav.fold_for(&folder, true), Some(false));
        nav.fold = Some(Fold::Toggle);
        assert_eq!(nav.fold_for(&folder, true), Some(false));
        assert_eq!(nav.fold_for(&folder, false), Some(true));
        // Another folder is left as it is.
        assert_eq!(nav.fold_for(&Row::Folder("other".into()), true), None);
    }
}
