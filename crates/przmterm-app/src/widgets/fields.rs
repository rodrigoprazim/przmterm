//! Text fields: plain, monospace (hosts, ports, paths, patterns) and a
//! path with Browse…, each able to show an error under itself.

use eframe::egui::{self, Margin, Stroke};

use crate::theme::{FIELD_WIDTH, SPACE_8, caption_font, p};

/// A one-line text field. `show` draws it; with an error, the border turns
/// red and the message goes under the field.
pub struct Field<'a> {
    value: &'a mut String,
    hint: &'a str,
    mono: bool,
    width: f32,
    error: Option<&'a str>,
    password: bool,
}

impl<'a> Field<'a> {
    pub fn new(value: &'a mut String) -> Self {
        Self {
            value,
            hint: "",
            mono: false,
            width: FIELD_WIDTH,
            error: None,
            password: false,
        }
    }

    /// Grey text shown while the field is empty (often the inherited value).
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    /// In the monospace font: for addresses, ports, paths and patterns.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// The width, padding included ([`FIELD_WIDTH`] unless set).
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Dots instead of the characters (a password), when `hidden`.
    pub fn password(mut self, hidden: bool) -> Self {
        self.password = hidden;
        self
    }

    /// What is wrong with the value, if anything.
    pub fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    pub fn show(self, ui: &mut egui::Ui) -> egui::Response {
        let Self {
            value,
            hint,
            mono,
            width,
            error,
            password,
        } = self;
        let mut field = |ui: &mut egui::Ui| {
            ui.scope(|ui| {
                if error.is_some() {
                    let red = Stroke::new(1.0, p().danger);
                    let v = ui.visuals_mut();
                    v.widgets.inactive.bg_stroke = red;
                    v.widgets.hovered.bg_stroke = red;
                    v.selection.stroke = red;
                }
                let mut edit = egui::TextEdit::singleline(value)
                    .hint_text(hint)
                    .desired_width(width)
                    .margin(PADDING)
                    .password(password);
                if mono {
                    edit = edit.font(egui::TextStyle::Monospace);
                }
                ui.add(edit)
            })
            .inner
        };
        // The same layout with or without an error: the field keeps its id,
        // so the keyboard stays in it when what is typed turns wrong.
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let response = field(ui);
            if let Some(message) = error {
                ui.label(
                    egui::RichText::new(message)
                        .font(caption_font())
                        .color(p().danger_text),
                );
            }
            response
        })
        .inner
    }
}

/// The room between a field's border and its text.
const PADDING: Margin = Margin::symmetric(SPACE_8 as i8, 4);

/// A text field of [`FIELD_WIDTH`].
pub fn text_field(ui: &mut egui::Ui, value: &mut String, hint: &str) -> egui::Response {
    Field::new(value).hint(hint).show(ui)
}

/// A monospace text field of [`FIELD_WIDTH`].
pub fn mono_field(ui: &mut egui::Ui, value: &mut String, hint: &str) -> egui::Response {
    Field::new(value).hint(hint).mono().show(ui)
}

/// A path: a monospace field and Browse…, the two `width` wide, with
/// `error` under them if any. `pick` asks for the file or folder (a system
/// dialog) and gives the text to put in; the response is the field's,
/// marked changed when a path was picked.
pub fn path_field(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    error: Option<&str>,
    pick: impl FnOnce() -> Option<String>,
) -> egui::Response {
    path_field_labelled(ui, value, hint, width, error, "Browse…", pick)
}

/// [`path_field`] with its button saying `browse`.
pub fn path_field_labelled(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    error: Option<&str>,
    browse: &str,
    pick: impl FnOnce() -> Option<String>,
) -> egui::Response {
    ui.horizontal_top(|ui| {
        let gap = ui.spacing().item_spacing.x;
        let browse_width = ui
            .painter()
            .layout_no_wrap(
                browse.to_owned(),
                egui::TextStyle::Button.resolve(ui.style()),
                egui::Color32::PLACEHOLDER,
            )
            .size()
            .x
            + 2.0 * ui.spacing().button_padding.x;
        let mut response = Field::new(value)
            .hint(hint)
            .mono()
            .width((width - browse_width - gap).max(80.0))
            .error(error)
            .show(ui);
        if super::secondary_button(ui, browse).clicked()
            && let Some(path) = pick()
        {
            *value = path;
            response.mark_changed();
        }
        response
    })
    .inner
}

/// What [`path_or_folder_field`]'s *Browse…* menu picks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    File,
    Folder,
}

/// A path field whose *Browse…* button offers a file or a folder: `pick`
/// opens the dialog for the one chosen.
pub fn path_or_folder_field(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    pick: impl FnOnce(Pick) -> Option<String>,
) -> egui::Response {
    ui.horizontal_top(|ui| {
        let gap = ui.spacing().item_spacing.x;
        let browse = "Browse";
        let browse_width = ui
            .painter()
            .layout_no_wrap(
                browse.to_owned(),
                egui::TextStyle::Button.resolve(ui.style()),
                egui::Color32::PLACEHOLDER,
            )
            .size()
            .x
            + 2.0 * ui.spacing().button_padding.x;
        let mut response = Field::new(value)
            .hint(hint)
            .mono()
            .width((width - browse_width - gap).max(80.0))
            .show(ui);
        let button = super::secondary_button(ui, browse);
        let mut chosen = None;
        egui::Popup::menu(&button).show(|ui| {
            crate::theme::compact_menu(ui);
            if ui.button("Choose a File").clicked() {
                chosen = Some(Pick::File);
            }
            if ui.button("Choose a Folder").clicked() {
                chosen = Some(Pick::Folder);
            }
        });
        if let Some(path) = chosen.and_then(pick) {
            *value = path;
            response.mark_changed();
        }
        response
    })
    .inner
}
