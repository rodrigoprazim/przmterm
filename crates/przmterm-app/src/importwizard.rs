//! The import wizard for another terminal's export: what was found, what
//! to import, and what to do with what is already there, before anything
//! is written.

use crate::theme::FitScreen as _;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui;
use przmterm_session::securecrt::{self, Existing, Report};

/// What the wizard asks for once it is closed.
pub enum WizardResult {
    Open,
    Cancel,
    /// Back to choosing the source and file.
    Back,
    /// Import this (the chosen part of the report) into this folder.
    Import(Box<Report>, String, Existing),
}

pub struct ImportWizard {
    report: Report,
    config_dir: PathBuf,
    /// The folder below `sessions/` the sessions go to.
    into: String,
    /// What `exists` was worked out for.
    exists_for: String,
    sessions: Vec<bool>,
    /// Per session: already there in `into`.
    exists: Vec<bool>,
    keyword_sets: Vec<bool>,
    keyword_exists: Vec<bool>,
    groups: Vec<bool>,
    /// Per button group: buttons not there yet.
    new_buttons: Vec<usize>,
    existing: Existing,
    known_hosts: bool,
    preferences: bool,
    /// "What the options set" was just opened: the list scrolls to it.
    reveal_options: bool,
    /// The program the report is from, for its badge.
    source: String,
    /// Folders opened in the list, by path.
    open_folders: std::collections::HashMap<String, bool>,
}

impl ImportWizard {
    pub fn new(report: Report, config_dir: &Path, into: &str) -> Self {
        let keyword_exists = report
            .keyword_sets
            .iter()
            .map(|(name, _)| securecrt::keyword_set_exists(config_dir, name))
            .collect();
        let new_buttons: Vec<usize> = report
            .button_groups
            .iter()
            .map(|g| securecrt::new_buttons(config_dir, g))
            .collect();
        let mut wizard = Self {
            sessions: vec![true; report.sessions.len()],
            exists: Vec::new(),
            keyword_sets: vec![true; report.keyword_sets.len()],
            keyword_exists,
            // A group whose buttons are all there already: nothing to add.
            groups: new_buttons.iter().map(|&n| n > 0).collect(),
            new_buttons,
            report,
            config_dir: config_dir.to_path_buf(),
            into: into.to_string(),
            exists_for: String::new(),
            existing: Existing::Skip,
            known_hosts: true,
            preferences: false,
            reveal_options: false,
            source: into.to_string(),
            open_folders: Default::default(),
        };
        wizard.check_existing();
        wizard
    }

    /// Works out which sessions are already there, for the folder chosen.
    fn check_existing(&mut self) {
        if self.exists_for == self.into && self.exists.len() == self.report.sessions.len() {
            return;
        }
        self.exists = self
            .report
            .sessions
            .iter()
            .map(|s| securecrt::session_exists(&self.config_dir, &self.into, s))
            .collect();
        self.exists_for = self.into.clone();
    }

    /// The chosen part of the report.
    fn chosen(&self) -> Report {
        let mut report = self.report.clone();
        let mut keep = self.sessions.iter();
        report.sessions.retain(|_| *keep.next().unwrap_or(&false));
        let mut keep = self.keyword_sets.iter();
        report
            .keyword_sets
            .retain(|_| *keep.next().unwrap_or(&false));
        let mut keep = self.groups.iter();
        report
            .button_groups
            .retain(|_| *keep.next().unwrap_or(&false));
        if !self.known_hosts {
            report.known_hosts.clear();
        }
        if !self.preferences {
            report.preferences = Default::default();
        }
        report
    }

    pub fn show(&mut self, ctx: &egui::Context) -> WizardResult {
        self.check_existing();
        let mut result = WizardResult::Open;
        let mut open = true;
        let pal = crate::theme::p();
        let already = self.exists.iter().filter(|&&e| e).count()
            + self.keyword_exists.iter().filter(|&&e| e).count();
        egui::Window::new(crate::theme::window_title(ctx, "Import"))
            // A new window each time: one widened by a long list does not
            // stay wide for the next import.
            .id(crate::theme::reopen_id(
                ctx,
                egui::Id::unique("import-wizard"),
            ))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                ui.set_width(crate::theme::dialog_width(ui, 560.0));
                self.header(ui);
                ui.add_space(12.0);
                // Only sessions go into a folder: keyword sets and buttons
                // are for every session.
                if !self.report.sessions.is_empty() {
                    ui.horizontal(|ui| {
                        crate::icons::label(ui, crate::icons::Icon::Folder, pal.folder);
                        ui.label(egui::RichText::new("Into").color(pal.text_secondary))
                            .on_hover_text("The folder the sessions go into; empty: the top level");
                        let width = ui.available_width();
                        crate::editor::name_field(ui, &mut self.into, "top level", width);
                    });
                    ui.add_space(10.0);
                }
                // A list box of a fixed height: folders opened or closed
                // do not change the window's size.
                let height = self
                    .list_height()
                    .min(ctx.content_rect().height() * 0.45)
                    .max(120.0);
                crate::importui::well(ui, |ui| {
                    // A bar that shows there is more below.
                    ui.spacing_mut().scroll = crate::theme::visible_scroll();
                    egui::ScrollArea::vertical()
                        .min_scrolled_height(height)
                        .max_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // Long names are cut ("…", whole on hover), so a
                            // long list never widens the window.
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.spacing_mut().item_spacing.y = 2.0;
                            self.sessions_ui(ui);
                            self.keywords_ui(ui);
                            self.buttons_ui(ui);
                            self.other_ui(ui);
                        });
                });
                if already > 0 {
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        crate::icons::label(ui, crate::icons::Icon::Warning, pal.warning);
                        ui.label(format!(
                            "{already} {} already here",
                            if already == 1 { "is" } else { "are" }
                        ));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut choice = self.existing;
                            // Right to left: the last one first.
                            crate::widgets::segmented_control(
                                ui,
                                &mut choice,
                                &[
                                    (Existing::Skip, "Skip"),
                                    (Existing::Replace, "Replace"),
                                    (Existing::KeepBoth, "Keep both"),
                                ],
                            )
                            .on_hover_text(
                                "Skip: keep what is here. Replace: write the imported ones \
                                 over them. Keep both: import them with (2) after the name.",
                            );
                            self.existing = choice;
                        });
                    });
                }
                if !self.report.skipped.is_empty() {
                    ui.add_space(6.0);
                    let id = ui.make_persistent_id("import-skipped");
                    let state = egui::collapsing_header::CollapsingState::load_with_default_open(
                        ui.ctx(),
                        id,
                        false,
                    );
                    crate::theme::tree_node(
                        state,
                        ui,
                        |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} not imported",
                                    self.report.skipped.len()
                                ))
                                .color(pal.text_secondary),
                            );
                        },
                        |ui| {
                            for (name, why) in &self.report.skipped {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("{name}: {why}"))
                                            .color(pal.text_disabled),
                                    )
                                    .wrap(),
                                );
                            }
                        },
                    );
                }
                ui.add_space(14.0);
                let count = self.count();
                ui.horizontal(|ui| {
                    if crate::widgets::secondary_button(ui, "Back").clicked() {
                        result = WizardResult::Back;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let text = if count > 0 {
                            format!("Import {count}")
                        } else {
                            "Nothing new".to_string()
                        };
                        let import = ui
                            .add_enabled_ui(count > 0, |ui| {
                                crate::widgets::primary_button(ui, &text)
                            })
                            .inner;
                        if import.clicked() {
                            result = WizardResult::Import(
                                Box::new(self.chosen()),
                                self.into.trim().to_string(),
                                self.existing,
                            );
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                            result = WizardResult::Cancel;
                        }
                    });
                });
            });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            result = WizardResult::Cancel;
        }
        result
    }

    /// The program's badge, and what was found in a line.
    fn header(&self, ui: &mut egui::Ui) {
        let pal = crate::theme::p();
        let folders = self
            .report
            .sessions
            .iter()
            .map(|s| &s.folder)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let mut found = Vec::new();
        let count = |n: usize, one: &str, many: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {many}")
            }
        };
        if !self.report.sessions.is_empty() {
            found.push(format!(
                "{} in {}",
                count(self.report.sessions.len(), "session", "sessions"),
                count(folders, "folder", "folders")
            ));
        }
        if !self.report.keyword_sets.is_empty() {
            found.push(count(
                self.report.keyword_sets.len(),
                "keyword set",
                "keyword sets",
            ));
        }
        if !self.report.button_groups.is_empty() {
            found.push(count(
                self.report.button_groups.len(),
                "button group",
                "button groups",
            ));
        }
        if !self.report.known_hosts.is_empty() {
            found.push(count(
                self.report.known_hosts.len(),
                "host key",
                "host keys",
            ));
        }
        ui.horizontal(|ui| {
            crate::importui::badge(ui, &self.source, 42.0);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new(format!("From {}", self.source))
                        .font(crate::theme::title_font())
                        .color(pal.text_primary),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(found.join("  ·  ")).color(pal.text_secondary),
                    )
                    .truncate(),
                );
            });
        });
    }

    /// The list's height with every folder open, so that opening or
    /// closing one does not change it.
    fn list_height(&self) -> f32 {
        let row = 28.0;
        let heading = 30.0;
        let folders = self
            .report
            .sessions
            .iter()
            .map(|s| &s.folder)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let mut height = 8.0;
        if !self.report.sessions.is_empty() {
            height += heading + row * (self.report.sessions.len() + folders) as f32;
        }
        if !self.report.keyword_sets.is_empty() {
            height += heading + row * self.report.keyword_sets.len() as f32;
        }
        if !self.report.button_groups.is_empty() {
            height += heading + row * self.report.button_groups.len() as f32;
        }
        let other = usize::from(!self.report.known_hosts.is_empty())
            + usize::from(!self.report.preferences.is_empty()) * 2;
        if other > 0 {
            height += heading + row * other as f32;
        }
        height
    }

    /// How many things the Import button imports: what is chosen, less
    /// what is already here when that is skipped.
    fn count(&self) -> usize {
        let skip = self.existing == Existing::Skip;
        let on = |picks: &[bool], there: &[bool]| {
            picks
                .iter()
                .zip(there.iter().chain(std::iter::repeat(&false)))
                .filter(|&(&pick, &there)| pick && !(skip && there))
                .count()
        };
        on(&self.sessions, &self.exists)
            + on(&self.keyword_sets, &self.keyword_exists)
            + self.groups.iter().filter(|&&b| b).count()
            + usize::from(self.known_hosts && !self.report.known_hosts.is_empty())
            + usize::from(self.preferences && !self.report.preferences.is_empty())
    }

    /// Host keys and options: one box each.
    fn other_ui(&mut self, ui: &mut egui::Ui) {
        let hosts = self.report.known_hosts.len();
        let options = self.report.preferences.lines();
        if hosts + options.len() == 0 {
            return;
        }
        let pal = crate::theme::p();
        crate::importui::list_heading(ui, "Other", "", &[]);
        if hosts > 0 {
            let ((), clicked) =
                crate::importui::box_row(ui, ui.scope_id().with("import-hosts"), |ui| {
                    ui.add_space(6.0);
                    crate::theme::checkbox(ui, &mut self.known_hosts, "").on_hover_text(
                        "The keys of the servers already trusted: connecting to them \
                         asks nothing",
                    );
                    crate::icons::label(ui, crate::icons::Icon::Key, pal.text_secondary);
                    ui.label("Host keys");
                    crate::importui::pill(ui, &hosts.to_string(), pal.text_secondary);
                });
            if clicked {
                self.known_hosts = !self.known_hosts;
            }
        }
        if !options.is_empty() {
            let ((), clicked) =
                crate::importui::box_row(ui, ui.scope_id().with("import-options-row"), |ui| {
                    ui.add_space(6.0);
                    crate::theme::checkbox(ui, &mut self.preferences, "")
                        .on_hover_text("These replace the same options in Settings");
                    crate::icons::label(ui, crate::icons::Icon::Gear, pal.text_secondary);
                    ui.label("Options");
                    crate::importui::pill(ui, &options.len().to_string(), pal.text_secondary);
                });
            if clicked {
                self.preferences = !self.preferences;
            }
            let shown = egui::CollapsingHeader::new(
                egui::RichText::new("What the options set").color(pal.text_secondary),
            )
            .id_salt("import-options")
            .icon(crate::icons::toggle_arrow)
            .show(ui, |ui| {
                for line in &options {
                    ui.add(egui::Label::new(egui::RichText::new(line).weak()).wrap());
                }
            });
            // Opened at the foot of the list, it would grow out of sight:
            // the list follows it down while it opens, once.
            let opened = shown.header_response.clicked() && shown.openness < 0.5;
            if opened {
                self.reveal_options = true;
            } else if self.reveal_options {
                if let Some(body) = &shown.body_response {
                    ui.scroll_to_rect(body.rect, Some(egui::Align::BOTTOM));
                }
                if shown.fully_open() || shown.fully_closed() {
                    self.reveal_options = false;
                }
            }
        }
    }

    /// The sessions, by folder: a row for each folder (opened or closed,
    /// with its box for all its sessions) and each session.
    fn sessions_ui(&mut self, ui: &mut egui::Ui) {
        if self.report.sessions.is_empty() {
            return;
        }
        let pal = crate::theme::p();
        let mut folders: BTreeMap<Vec<String>, Vec<usize>> = BTreeMap::new();
        for (i, s) in self.report.sessions.iter().enumerate() {
            folders.entry(s.folder.clone()).or_default().push(i);
        }
        let on = self.sessions.iter().filter(|&&b| b).count();
        match crate::importui::list_heading(
            ui,
            "Sessions",
            &format!("{on} of {}", self.sessions.len()),
            &["All", "None"],
        ) {
            Some(0) => self.sessions.iter_mut().for_each(|p| *p = true),
            Some(1) => self.sessions.iter_mut().for_each(|p| *p = false),
            _ => {}
        }
        // Open at first when the list is short.
        let start_open = self.report.sessions.len() <= 40;
        for (folder, items) in folders {
            let key = folder.join("/");
            let open = *self.open_folders.entry(key.clone()).or_insert(start_open);
            let all = items.iter().all(|&i| self.sessions[i]);
            let some = items.iter().any(|&i| self.sessions[i]);
            let name = if folder.is_empty() {
                "Top level".to_string()
            } else {
                folder.join("  ›  ")
            };
            // The row (or its box) ticks all its sessions, or none when all
            // are; its arrow alone opens it.
            let ((toggled, boxed), clicked) =
                crate::importui::box_row(ui, ui.scope_id().with(("import-folder", &key)), |ui| {
                    let arrow = if open {
                        crate::icons::Icon::ChevronDown
                    } else {
                        crate::icons::Icon::ChevronRight
                    };
                    let toggle = crate::icons::button(ui, arrow, false);
                    let mut ticked = all;
                    let boxed = crate::theme::checkbox_some(ui, &mut ticked, some, "").changed();
                    crate::icons::label(ui, crate::icons::Icon::Folder, pal.folder);
                    named_label(ui, &name);
                    crate::importui::pill(ui, &items.len().to_string(), pal.text_secondary);
                    (toggle.clicked(), boxed)
                });
            if boxed || clicked {
                for &i in &items {
                    self.sessions[i] = !all;
                }
            }
            if toggled {
                self.open_folders.insert(key, !open);
            }
            if !open {
                continue;
            }
            for i in items {
                let s = &self.report.sessions[i];
                let protocol = s.settings.protocol.unwrap_or(przmterm_core::Protocol::Ssh);
                let target = s
                    .settings
                    .host
                    .clone()
                    .or_else(|| s.settings.serial_port.clone())
                    .unwrap_or_else(|| {
                        if protocol == przmterm_core::Protocol::Local {
                            "local shell".into()
                        } else {
                            String::new()
                        }
                    });
                let exists = self.exists[i];
                let ((), clicked) =
                    crate::importui::box_row(ui, ui.scope_id().with(("import-session", i)), |ui| {
                        // Under the folder's own box.
                        ui.add_space(54.0);
                        crate::theme::checkbox(ui, &mut self.sessions[i], "");
                        crate::icons::label(
                            ui,
                            crate::icons::Icon::of_protocol(protocol),
                            pal.text_secondary,
                        );
                        named_label(ui, &s.name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(&target)
                                    .font(egui::FontId::monospace(crate::theme::TEXT_SMALL))
                                    .color(pal.text_disabled),
                            );
                            if exists {
                                crate::importui::pill(ui, "already here", pal.warning);
                            }
                        });
                    });
                if clicked {
                    self.sessions[i] = !self.sessions[i];
                }
            }
        }
    }

    fn keywords_ui(&mut self, ui: &mut egui::Ui) {
        if self.report.keyword_sets.is_empty() {
            return;
        }
        let pal = crate::theme::p();
        let on = self.keyword_sets.iter().filter(|&&b| b).count();
        match crate::importui::list_heading(
            ui,
            "Keyword sets",
            &format!("{on} of {}", self.keyword_sets.len()),
            &["All", "None"],
        ) {
            Some(0) => self.keyword_sets.iter_mut().for_each(|p| *p = true),
            Some(1) => self.keyword_sets.iter_mut().for_each(|p| *p = false),
            _ => {}
        }
        for (i, (name, set)) in self.report.keyword_sets.iter().enumerate() {
            let exists = self.keyword_exists[i];
            let ((), clicked) =
                crate::importui::box_row(ui, ui.scope_id().with(("import-keywords", i)), |ui| {
                    ui.add_space(6.0);
                    crate::theme::checkbox(ui, &mut self.keyword_sets[i], "");
                    crate::icons::label(ui, crate::icons::Icon::Highlight, pal.text_secondary);
                    named_label(ui, name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        crate::importui::pill(
                            ui,
                            &match set.rules.len() {
                                1 => "1 rule".to_string(),
                                n => format!("{n} rules"),
                            },
                            pal.text_secondary,
                        );
                        if exists {
                            crate::importui::pill(ui, "already here", pal.warning);
                        }
                    });
                });
            if clicked {
                self.keyword_sets[i] = !self.keyword_sets[i];
            }
        }
    }

    fn buttons_ui(&mut self, ui: &mut egui::Ui) {
        if self.report.button_groups.is_empty() {
            return;
        }
        let pal = crate::theme::p();
        let on = self.groups.iter().filter(|&&b| b).count();
        match crate::importui::list_heading(
            ui,
            "Button groups",
            &format!("{on} of {}", self.groups.len()),
            &["All", "None"],
        ) {
            Some(0) => self.groups.iter_mut().for_each(|p| *p = true),
            Some(1) => self.groups.iter_mut().for_each(|p| *p = false),
            _ => {}
        }
        for (i, group) in self.report.button_groups.iter().enumerate() {
            let new = self.new_buttons[i];
            let total = group.buttons.len();
            let ((), clicked) =
                crate::importui::box_row(ui, ui.scope_id().with(("import-buttons", i)), |ui| {
                    ui.add_space(6.0);
                    crate::theme::checkbox(ui, &mut self.groups[i], "");
                    crate::icons::label(ui, crate::icons::Icon::ButtonBar, pal.text_secondary);
                    named_label(ui, &group.name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        let text = if new == total {
                            format!("{total} button{}", if total == 1 { "" } else { "s" })
                        } else if new == 0 {
                            "all already here".to_string()
                        } else {
                            format!("{new} of {total} new")
                        };
                        let color = if new == 0 {
                            pal.warning
                        } else {
                            pal.text_secondary
                        };
                        crate::importui::pill(ui, &text, color);
                    });
                });
            if clicked {
                self.groups[i] = !self.groups[i];
            }
        }
    }
}

/// A row's name: at most two thirds of what is left (cut, whole on
/// hover), so what follows it always has room.
fn named_label(ui: &mut egui::Ui, name: &str) {
    let room = ui.available_width() * 2.0 / 3.0;
    ui.scope(|ui| {
        ui.set_max_width(room);
        ui.add(
            egui::Label::new(egui::RichText::new(name).color(crate::theme::p().text_primary))
                .truncate(),
        )
        .on_hover_text(name);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use przmterm_session::securecrt::Imported;

    /// The wizard's width for `report`, on a 1200 × 800 screen, shown in
    /// `ctx` after what it showed before, as its `opened`th opening there.
    fn width(ctx: &egui::Context, report: Report, opened: u64) -> f32 {
        let dir = tempfile::tempdir().unwrap();
        let mut wizard = ImportWizard::new(report, dir.path(), "Xshell");
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };
        // A frame without it: closed, then opened again.
        let mut out = ctx.run_ui(input(), |_| {});
        out.textures_delta.clear();
        for _ in 0..3 {
            let mut out = ctx.run_ui(input(), |ui| {
                wizard.show(ui.ctx());
            });
            out.textures_delta.clear();
        }
        let id = egui::Id::unique("import-wizard").with(("opened", opened));
        ctx.memory(|m| m.area_rect(id))
            .expect("the wizard was shown")
            .width()
    }

    fn sessions(n: usize, name: &str) -> Report {
        let mut report = Report::default();
        report.sessions = (0..n)
            .map(|i| Imported {
                folder: vec![format!("{name} folder {}", i % 7)],
                name: format!("{name} {i}"),
                settings: przmterm_session::SessionSettings {
                    host: Some(format!("{name}-{i}.example.net")),
                    ..Default::default()
                },
            })
            .collect();
        report
    }

    #[test]
    fn long_names_never_widen_the_window() {
        let ctx = egui::Context::default();
        let short = width(&ctx, sessions(1, "router"), 0);
        assert!(short < 600.0, "{short}");
        let long = "a session with a very long name that goes on and on and on".repeat(3);
        let wide = width(&ctx, sessions(189, &long), 1);
        assert!((wide - short).abs() < 1.0, "{short} then {wide}");
        // And the next import, after it, is as wide as the first.
        let after = width(&ctx, sessions(1, "router"), 2);
        assert!((after - short).abs() < 1.0, "{short} then {after}");
    }
}

#[cfg(test)]
mod snapshots {
    use super::*;
    use przmterm_session::securecrt::Imported;

    /// A report like one from a large export, with fictional sessions.
    pub(crate) fn sample() -> Report {
        let mut report = Report::default();
        let folders: [&[&str]; 4] = [&[], &["Lab"], &["Lab", "Core"], &["Customers", "North"]];
        for (i, folder) in folders.iter().cycle().take(23).enumerate() {
            report.sessions.push(Imported {
                folder: folder.iter().map(|f| f.to_string()).collect(),
                name: format!("router-{i:02}"),
                settings: przmterm_session::SessionSettings {
                    host: Some(format!("192.0.2.{}", 10 + i)),
                    protocol: (i % 5 == 4).then_some(przmterm_core::Protocol::Telnet),
                    ..Default::default()
                },
            });
        }
        report.sessions.push(Imported {
            folder: vec!["Consoles".into()],
            name: "COM3 console".into(),
            settings: przmterm_session::SessionSettings {
                protocol: Some(przmterm_core::Protocol::Serial),
                serial_port: Some("COM3".into()),
                ..Default::default()
            },
        });
        report
            .keyword_sets
            .push(("Standard".into(), Default::default()));
        report
            .button_groups
            .push(przmterm_session::buttons::ButtonTab {
                name: "Lab".into(),
                buttons: vec![Default::default(); 3],
            });
        report.known_hosts = vec!["192.0.2.10 ssh-ed25519 AAAA".into(); 182];
        report.skipped = vec![(
            "desktop".into(),
            "sessions other than SSH, Telnet and serial are not supported".into(),
        )];
        report
    }

    #[test]
    #[ignore = "writes a picture to look at"]
    fn snapshot_wizard() {
        let dir = tempfile::tempdir().unwrap();
        let mut wizard = ImportWizard::new(sample(), dir.path(), "ZOC");
        let path = crate::snapshot::snapshot("wizard", egui::vec2(900.0, 760.0), |ctx| {
            wizard.show(ctx);
        });
        eprintln!("{}", path.display());
    }
}
