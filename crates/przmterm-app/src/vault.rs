//! The password vault window: create the vault, unlock it, and add, change
//! or delete its entries. Also the short "unlock the vault" prompt shown
//! when a session that uses the vault is opened.

use crate::theme::FitScreen as _;
use std::path::Path;
use std::sync::Arc;

use eframe::egui;
use przmterm_session::vault::{
    KdfCost, MIN_MASTER_LEN, Vault, VaultEntry, VaultError, files_using, rename_references,
    vault_path,
};
use zeroize::Zeroize;

/// What happened in the vault windows this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum VaultEvent {
    None,
    /// The prompt (or the window) unlocked the vault.
    Unlocked,
    /// The prompt was dismissed without unlocking.
    Cancelled,
}

struct EntryEdit {
    /// `None` for a new entry.
    old_name: Option<String>,
    entry: VaultEntry,
    /// The password and the passphrase shown as typed (their eye).
    show_password: bool,
    show_passphrase: bool,
    error: Option<String>,
    focused: bool,
}

impl EntryEdit {
    fn new(old_name: Option<String>, entry: VaultEntry) -> Self {
        Self {
            old_name,
            entry,
            show_password: false,
            show_passphrase: false,
            error: None,
            focused: false,
        }
    }
}

struct ChangeMaster {
    current: String,
    new: String,
    again: String,
    error: Option<String>,
}

impl Drop for ChangeMaster {
    fn drop(&mut self) {
        self.current.zeroize();
        self.new.zeroize();
        self.again.zeroize();
    }
}

pub struct VaultUi {
    vault: Option<Vault>,
    /// The entries, shared with the panes for logging in.
    snapshot: Option<Arc<Vec<VaultEntry>>>,
    /// The vault window is open.
    pub window: bool,
    /// The unlock prompt is open, saying why.
    prompt: Option<String>,
    /// The prompt asks for the master password even if the vault is open:
    /// to confirm a change, not to unlock.
    confirm: bool,
    master: String,
    again: String,
    error: Option<String>,
    /// The master password field should take the focus.
    focus: bool,
    edit: Option<EntryEdit>,
    /// An entry waiting for "really delete?", and how many files use it.
    delete: Option<(String, usize)>,
    change: Option<ChangeMaster>,
    /// What the entry list is narrowed to.
    search: String,
    /// How many session and folder files use each entry; worked out again
    /// after a change.
    usage: Option<std::collections::HashMap<String, usize>>,
    /// A message for the status bar.
    pub notice: Option<String>,
}

impl VaultUi {
    pub fn new() -> Self {
        Self {
            vault: None,
            snapshot: None,
            window: false,
            prompt: None,
            confirm: false,
            master: String::new(),
            again: String::new(),
            error: None,
            focus: true,
            edit: None,
            delete: None,
            change: None,
            search: String::new(),
            usage: None,
            notice: None,
        }
    }

    /// The open vault's entries; `None` while locked.
    pub fn credentials(&self) -> Option<Arc<Vec<VaultEntry>>> {
        self.snapshot.clone()
    }

    pub fn is_unlocked(&self) -> bool {
        self.vault.is_some()
    }

    /// Adds the entries the vault does not have yet (by name), with their
    /// user name and no password; returns how many. The vault must be open.
    pub fn add_missing(&mut self, entries: &[(String, String)]) -> Result<usize, String> {
        let Some(vault) = self.vault.as_mut() else {
            return Err("the vault is locked".into());
        };
        let mut added = 0;
        for (name, username) in entries {
            if vault.get(name).is_some() {
                continue;
            }
            let mut entry = VaultEntry::default();
            entry.name = name.clone();
            entry.username = username.clone();
            vault.put(None, entry).map_err(|e| e.to_string())?;
            added += 1;
        }
        if added > 0 {
            tracing::info!("vault: {added} entries added by an import");
            self.refresh();
        }
        Ok(added)
    }

    /// Entry names, while unlocked.
    pub fn names(&self) -> Option<Vec<String>> {
        self.vault.as_ref().map(Vault::names)
    }

    pub fn lock(&mut self) {
        if self.vault.is_some() {
            tracing::info!("vault locked");
        }
        self.vault = None;
        self.snapshot = None;
        self.edit = None;
        self.delete = None;
        self.change = None;
        self.clear_fields();
    }

    /// Opens the unlock prompt; `why` says which session needs it.
    pub fn ask_unlock(&mut self, why: String) {
        self.prompt = Some(why);
        self.confirm = false;
        self.clear_fields();
    }

    /// Asks for the master password even when the vault is open, to
    /// confirm a change; `why` says which. Answered like the unlock prompt
    /// ([`VaultEvent::Unlocked`] or [`VaultEvent::Cancelled`]).
    pub fn ask_master(&mut self, why: String) {
        self.prompt = Some(why);
        self.confirm = true;
        self.clear_fields();
    }

    pub fn open_window(&mut self) {
        self.window = true;
        self.usage = None;
        self.clear_fields();
    }

    pub fn modal(&self) -> bool {
        self.window || self.prompt.is_some()
    }

    fn clear_fields(&mut self) {
        self.master.zeroize();
        self.again.zeroize();
        self.error = None;
        self.focus = true;
    }

    fn opened(&mut self, vault: Vault) {
        self.usage = None;
        self.snapshot = Some(Arc::new(vault.entries.clone()));
        self.vault = Some(vault);
        self.clear_fields();
    }

    fn refresh(&mut self) {
        self.snapshot = self.vault.as_ref().map(|v| Arc::new(v.entries.clone()));
        self.usage = None;
    }

    fn unlock(&mut self, config_dir: &Path) -> bool {
        match Vault::open(&vault_path(config_dir), &self.master) {
            Ok(vault) => {
                tracing::info!("vault unlocked ({} entries)", vault.entries.len());
                self.opened(vault);
                true
            }
            Err(e) => {
                tracing::info!("vault not unlocked: {e}");
                self.error = Some(match e {
                    VaultError::WrongPassword => "Wrong master password.".to_string(),
                    e => e.to_string(),
                });
                self.master.zeroize();
                self.focus = true;
                false
            }
        }
    }

    /// The master password field, with the focus when it should have it.
    fn master_field(&mut self, ui: &mut egui::Ui, hint: &str, width: f32) -> egui::Response {
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.master)
                .password(true)
                .hint_text(hint)
                .desired_width(width),
        );
        // Asked until it sticks: the menu that opened the window may still
        // hold the focus on the first frame.
        if self.focus {
            if response.has_focus() {
                self.focus = false;
            } else {
                response.request_focus();
            }
        }
        response
    }

    /// Draws the prompt and the window.
    pub fn show(&mut self, ctx: &egui::Context, config_dir: &Path) -> VaultEvent {
        let mut event = VaultEvent::None;
        let (enter, escape) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        let center = ctx.content_rect().center();

        if let Some(why) = self.prompt.clone() {
            let mut done = None; // Some(true) unlock, Some(false) cancel
            let (title, go) = if self.confirm {
                ("Master password", "Continue")
            } else {
                ("Unlock the vault", "Unlock")
            };
            // Held in the middle, as About: it cannot be moved.
            egui::Window::new(title)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .collapsible(false)
                .resizable(false)
                .auto_sized()
                .show_fit(ctx, |ui| {
                    ui.set_width(crate::theme::DIALOG_WIDTH);
                    ui.label(&why);
                    self.master_field(ui, "Master password", f32::INFINITY);
                    // Enter unlocks whatever has the focus: the field may
                    // not have it if the window was not told it is in front.
                    if enter && !self.master.is_empty() {
                        done = Some(true);
                    }
                    if let Some(err) = &self.error {
                        ui.colored_label(ui.visuals().error_fg_color, err);
                    }
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if crate::widgets::primary_button(ui, go).clicked() {
                                done = Some(true);
                            }
                            if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                                done = Some(false);
                            }
                        });
                    });
                });
            match done {
                Some(true) => {
                    if self.unlock(config_dir) {
                        self.prompt = None;
                        event = VaultEvent::Unlocked;
                    }
                }
                Some(false) => {
                    self.prompt = None;
                    self.clear_fields();
                    event = VaultEvent::Cancelled;
                }
                None => {}
            }
            return event;
        }

        if !self.window {
            return event;
        }
        let mut open = true;
        let exists = vault_path(config_dir).is_file();
        // Sub-dialogs take Enter and Esc for themselves.
        let busy = self.edit.is_some() || self.delete.is_some() || self.change.is_some();
        // Locked or not created yet, the window fits its few fields; open,
        // it is wide enough for the entries. (Two ids: egui keeps a
        // window's size.)
        let unlocked = self.vault.is_some();
        let mut window = egui::Window::new(crate::theme::window_title(ctx, "Password vault"))
            .id(egui::Id::unique(if unlocked {
                "vault-window"
            } else {
                "vault-window-locked"
            }))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(center)
            .open(&mut open)
            .collapsible(false)
            .resizable(false);
        window = if unlocked {
            window.default_width(620.0)
        } else {
            // As narrow as its field, not egui's default width; held in
            // the middle while it asks for the password, as About.
            window
                .auto_sized()
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        };
        window.show_fit(ctx, |ui| {
            if self.vault.is_some() {
                self.entries_ui(ui, config_dir);
            } else if exists {
                ui.set_width(crate::theme::DIALOG_WIDTH);
                lead(
                    ui,
                    crate::icons::Icon::Lock,
                    "The vault is locked",
                    "Its master password opens it until PrzmTerm closes or it is locked again.",
                );
                self.master_field(ui, "Master password", crate::theme::DIALOG_WIDTH);
                // As in the prompt: Enter unlocks wherever the focus is.
                let mut go = enter && !self.master.is_empty();
                if let Some(err) = &self.error {
                    ui.colored_label(crate::theme::p().danger_text, err);
                }
                ui.add_space(crate::theme::SPACE_8);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        go |= crate::widgets::primary_button(ui, "Unlock").clicked();
                    });
                });
                if go && self.unlock(config_dir) {
                    event = VaultEvent::Unlocked;
                }
            } else {
                self.create_ui(ui, config_dir, enter);
            }
        });
        if !open || (escape && !busy && self.prompt.is_none()) {
            self.window = false;
            self.edit = None;
            self.delete = None;
            self.change = None;
            self.clear_fields();
        }
        self.entry_dialog(ctx, config_dir, enter, escape);
        self.delete_dialog(ctx, escape);
        self.change_dialog(ctx, enter, escape);
        event
    }

    fn create_ui(&mut self, ui: &mut egui::Ui, config_dir: &Path, enter: bool) {
        let width = crate::theme::DIALOG_WIDTH + 40.0;
        ui.set_width(width);
        lead(
            ui,
            crate::icons::Icon::Key,
            "Create the password vault",
            "User names, passwords and key passphrases in one encrypted file, which \
             sessions and folders pick from.",
        );
        ui.label(
            egui::RichText::new(
                "The master password cannot be recovered: without it the vault cannot \
                 be opened.",
            )
            .font(crate::theme::caption_font())
            .color(crate::theme::p().warning),
        );
        labelled(
            ui,
            "Master password",
            &format!("At least {MIN_MASTER_LEN} characters"),
            |ui| {
                self.master_field(ui, "", width);
            },
        );
        let mut go = false;
        labelled(
            ui,
            "Again",
            "The same, to be sure it was typed right",
            |ui| {
                let again = crate::widgets::Field::new(&mut self.again)
                    .password(true)
                    .width(width)
                    .show(ui);
                go = again.lost_focus() && enter;
            },
        );
        if let Some(err) = &self.error {
            ui.colored_label(crate::theme::p().danger_text, err);
        }
        ui.add_space(crate::theme::SPACE_8);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                go |= crate::widgets::primary_button(ui, "Create Vault").clicked();
            });
        });
        if go {
            self.create(config_dir);
        }
    }

    fn create(&mut self, config_dir: &Path) {
        if self.master != self.again {
            self.error = Some("The two passwords differ.".into());
            return;
        }
        match Vault::create(&vault_path(config_dir), &self.master, KdfCost::default()) {
            Ok(vault) => {
                self.notice = Some("Vault created.".into());
                self.opened(vault);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// The open vault: a search and New Entry, the entries (each with what
    /// it holds, how many sessions use it, and Edit and Delete), then Lock
    /// and Change Master Password.
    fn entries_ui(&mut self, ui: &mut egui::Ui, config_dir: &Path) {
        let Some(vault) = &self.vault else { return };
        let pal = crate::theme::p();
        let usage = self.usage.get_or_insert_with(|| {
            vault
                .entries
                .iter()
                .map(|e| (e.name.clone(), files_using(config_dir, &e.name).len()))
                .collect()
        });
        let wanted = self.search.trim().to_lowercase();
        let mut entries: Vec<&VaultEntry> = vault
            .entries
            .iter()
            .filter(|e| {
                wanted.is_empty()
                    || e.name.to_lowercase().contains(&wanted)
                    || e.username.to_lowercase().contains(&wanted)
            })
            .collect();
        entries.sort_by_key(|e| e.name.to_lowercase());
        let total = vault.entries.len();
        let mut new_entry = false;
        let mut edit: Option<VaultEntry> = None;
        let mut delete: Option<String> = None;

        if total > 0 {
            ui.horizontal(|ui| {
                // Only says what the field is for.
                let (mark, _) = ui.allocate_exact_size(
                    egui::vec2(16.0, ui.spacing().interact_size.y),
                    egui::Sense::hover(),
                );
                crate::icons::draw(
                    ui.painter(),
                    crate::icons::Icon::Search,
                    mark,
                    pal.text_secondary,
                );
                crate::widgets::Field::new(&mut self.search)
                    .hint("Find an entry or a user name")
                    .width(ui.available_width())
                    .show(ui);
            });
            ui.add_space(crate::theme::SPACE_8);
        }

        let row_h = 44.0;
        egui::ScrollArea::vertical()
            .max_height(row_h * 7.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if total == 0 {
                    empty_state(ui, &mut new_entry);
                    return;
                }
                if entries.is_empty() {
                    ui.add_space(crate::theme::SPACE_16);
                    ui.vertical_centered(|ui| {
                        ui.weak(format!("No entry matches “{}”.", self.search.trim()));
                    });
                    ui.add_space(crate::theme::SPACE_16);
                    return;
                }
                for (i, entry) in entries.iter().enumerate() {
                    let rect = egui::Rect::from_min_size(
                        ui.cursor().min,
                        egui::vec2(ui.available_width(), row_h),
                    );
                    if i > 0 {
                        ui.painter().hline(
                            rect.x_range().shrink(crate::theme::SPACE_8),
                            rect.top(),
                            egui::Stroke::new(1.0, pal.border_subtle),
                        );
                    }
                    ui.scope_builder(
                        egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(10.0, 0.0))),
                        |ui| {
                            ui.horizontal_centered(|ui| {
                                // The key, in the accent: the entry's mark.
                                let (mark, _) = ui.allocate_exact_size(
                                    egui::vec2(28.0, 28.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    mark,
                                    crate::theme::RADIUS_CONTROL,
                                    pal.primary.gamma_multiply(0.16),
                                );
                                crate::icons::draw(
                                    ui.painter(),
                                    crate::icons::Icon::Key,
                                    mark,
                                    pal.primary_text,
                                );
                                ui.add_space(crate::theme::SPACE_4);
                                ui.label(
                                    egui::RichText::new(&entry.name)
                                        .font(egui::FontId::new(
                                            crate::theme::TEXT_BODY,
                                            crate::theme::semibold(),
                                        ))
                                        .color(pal.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if crate::icons::tinted_button(
                                            ui,
                                            crate::icons::Icon::Delete,
                                            pal.danger_text,
                                        )
                                        .on_hover_text("Delete")
                                        .clicked()
                                        {
                                            delete = Some(entry.name.clone());
                                        }
                                        if crate::icons::tinted_button(
                                            ui,
                                            crate::icons::Icon::Edit,
                                            pal.primary_text,
                                        )
                                        .on_hover_text("Edit")
                                        .clicked()
                                        {
                                            edit = Some((*entry).clone());
                                        }
                                        ui.add_space(crate::theme::SPACE_8);
                                        let used = usage.get(&entry.name).copied().unwrap_or(0);
                                        chip(
                                            ui,
                                            &match used {
                                                0 => "Not used".to_string(),
                                                1 => "1 session or folder".to_string(),
                                                n => format!("{n} sessions or folders"),
                                            },
                                            used > 0,
                                        );
                                    },
                                );
                            });
                        },
                    );
                    ui.advance_cursor_after_rect(rect);
                }
            });

        ui.add_space(crate::theme::SPACE_8);
        ui.separator();
        ui.horizontal(|ui| {
            if crate::icons::icon_text_button(
                ui,
                crate::icons::Icon::Lock,
                pal.text_secondary,
                "Lock",
                None,
                None,
            )
            .on_hover_text("Forget the entries until the master password is typed again")
            .clicked()
            {
                self.lock();
                self.notice = Some("Vault locked.".into());
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Empty, the list itself offers the first entry.
                if total > 0 {
                    new_entry |= crate::widgets::primary_button(ui, "New Entry").clicked();
                }
                if crate::widgets::secondary_button(ui, "Change Master Password").clicked() {
                    self.change = Some(ChangeMaster {
                        current: String::new(),
                        new: String::new(),
                        again: String::new(),
                        error: None,
                    });
                }
            });
        });

        if new_entry {
            self.edit = Some(EntryEdit::new(None, VaultEntry::default()));
        }
        if let Some(entry) = edit {
            self.edit = Some(EntryEdit::new(Some(entry.name.clone()), entry));
        }
        if let Some(name) = delete {
            let users = self
                .usage
                .as_ref()
                .and_then(|u| u.get(&name))
                .copied()
                .unwrap_or(0);
            self.delete = Some((name, users));
        }
    }

    fn entry_dialog(&mut self, ctx: &egui::Context, config_dir: &Path, enter: bool, escape: bool) {
        let Some(edit) = &mut self.edit else { return };
        let mut done = None;
        let shown = egui::Window::new(if edit.old_name.is_some() {
            "Edit Entry"
        } else {
            "New Entry"
        })
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
        .resizable(false)
        .show_fit(ctx, |ui| {
            let width = 440.0;
            ui.set_width(width);
            labelled(ui, "Name", "", |ui| {
                let name = crate::widgets::Field::new(&mut edit.entry.name)
                    .hint("NOC, Lab admin…")
                    .width(width)
                    .show(ui);
                if !edit.focused {
                    name.request_focus();
                    edit.focused = true;
                }
            });
            labelled(ui, "User name", "", |ui| {
                crate::widgets::Field::new(&mut edit.entry.username)
                    .hint("asked when connecting")
                    .mono()
                    .width(width)
                    .show(ui);
            });
            labelled(ui, "Password", "", |ui| {
                secret(ui, &mut edit.entry.password, &mut edit.show_password, width);
            });
            // Rarely needed: folded away, open when the entry has one.
            ui.add_space(crate::theme::SPACE_4);
            egui::CollapsingHeader::new(
                egui::RichText::new("More").color(crate::theme::p().text_primary),
            )
            .id_salt(("vault-entry-more", edit.old_name.clone()))
            .icon(crate::icons::toggle_arrow)
            .default_open(!edit.entry.passphrase.is_empty())
            .show_unindented(ui, |ui| {
                labelled(
                    ui,
                    "Key passphrase",
                    "Only for SSH keys protected by a passphrase: it opens the key file \
                     on this computer and is never sent to the server. Leave it empty \
                     for logins with a password.",
                    |ui| {
                        secret(
                            ui,
                            &mut edit.entry.passphrase,
                            &mut edit.show_passphrase,
                            width,
                        );
                    },
                );
            });
            if let Some(err) = &edit.error {
                ui.colored_label(crate::theme::p().danger_text, err);
            }
            ui.add_space(crate::theme::SPACE_8);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save = crate::widgets::primary_button(ui, "Save");
                    let cancel = crate::widgets::secondary_button(ui, "Cancel");
                    if save.clicked() || (enter && !cancel.has_focus()) {
                        done = Some(true);
                    }
                    if cancel.clicked() || escape {
                        done = Some(false);
                    }
                })
            });
        });
        crate::widgets::keep_focus_in(ctx, shown.as_ref());
        match done {
            Some(true) => {
                let Some(vault) = &mut self.vault else { return };
                let old = edit.old_name.clone();
                let new = edit.entry.name.trim().to_string();
                match vault.put(old.as_deref(), edit.entry.clone()) {
                    Ok(()) => {
                        self.notice = Some(match old {
                            Some(old) if old != new => {
                                match rename_references(config_dir, &old, &new) {
                                    Ok(0) => format!("Saved {new}."),
                                    Ok(n) => format!(
                                        "Saved {new}; {n} session or folder file(s) now use the new name."
                                    ),
                                    Err(e) => format!("Saved {new}, but: {e}"),
                                }
                            }
                            _ => format!("Saved {new}."),
                        });
                        self.edit = None;
                        self.refresh();
                    }
                    Err(e) => edit.error = Some(e.to_string()),
                }
            }
            Some(false) => self.edit = None,
            None => {}
        }
    }

    fn delete_dialog(&mut self, ctx: &egui::Context, escape: bool) {
        let Some((name, users)) = self.delete.clone() else {
            return;
        };
        let mut done = None;
        let shown = egui::Window::new("Delete entry")
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                ui.label(format!("Delete the vault entry {name}?"));
                if users > 0 {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!(
                            "{users} session or folder file(s) use it. They will fail to \
                             connect until they get another entry."
                        ),
                    );
                }
                ui.horizontal(|ui| {
                    // It deletes: the keyboard starts on Cancel.
                    done = crate::widgets::question_buttons(
                        ui,
                        ("Delete", crate::widgets::Yes::Danger),
                        "Cancel",
                        true,
                    );
                    if escape {
                        done = Some(false);
                    }
                });
            });
        crate::widgets::keep_focus_in(ctx, shown.as_ref());
        match done {
            Some(true) => {
                if let Some(vault) = &mut self.vault {
                    self.notice = Some(match vault.remove(&name) {
                        Ok(()) => format!("Deleted {name}."),
                        Err(e) => format!("Could not delete {name}: {e}"),
                    });
                }
                self.delete = None;
                self.refresh();
            }
            Some(false) => self.delete = None,
            None => {}
        }
    }

    fn change_dialog(&mut self, ctx: &egui::Context, enter: bool, escape: bool) {
        let Some(change) = &mut self.change else {
            return;
        };
        let mut done = None;
        egui::Window::new("Change master password")
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                ui.set_width(crate::theme::DIALOG_WIDTH + 40.0);
                egui::Grid::new("vault-master")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        for (label, value, hint) in [
                            ("Current", &mut change.current, String::new()),
                            (
                                "New",
                                &mut change.new,
                                format!("at least {MIN_MASTER_LEN} characters"),
                            ),
                            ("Again", &mut change.again, String::new()),
                        ] {
                            ui.label(label);
                            ui.add(
                                egui::TextEdit::singleline(value)
                                    .password(true)
                                    .hint_text(hint)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.end_row();
                        }
                    });
                if let Some(err) = &change.error {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::widgets::primary_button(ui, "Change").clicked() || enter {
                            done = Some(true);
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() || escape {
                            done = Some(false);
                        }
                    });
                });
            });
        match done {
            Some(true) => {
                let Some(vault) = &mut self.vault else { return };
                if change.new != change.again {
                    change.error = Some("The two new passwords differ.".into());
                } else if Vault::open(vault.path(), &change.current).is_err() {
                    change.error = Some("The current master password is wrong.".into());
                } else {
                    match vault.change_master(&change.new) {
                        Ok(()) => {
                            self.notice = Some("Master password changed.".into());
                            self.change = None;
                        }
                        Err(e) => change.error = Some(e.to_string()),
                    }
                }
            }
            Some(false) => self.change = None,
            None => {}
        }
    }
}

/// The top of a vault screen: an icon in the accent, a title and a line.
fn lead(ui: &mut egui::Ui, icon: crate::icons::Icon, title: &str, about: &str) {
    let pal = crate::theme::p();
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
        ui.painter().rect_filled(
            mark,
            crate::theme::RADIUS_CONTROL,
            pal.primary.gamma_multiply(0.16),
        );
        crate::icons::draw_scaled(ui.painter(), icon, mark, pal.primary_text, 1.2);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(
                egui::RichText::new(title)
                    .font(crate::theme::section_font())
                    .color(pal.text_primary),
            );
            ui.label(
                egui::RichText::new(about)
                    .font(crate::theme::caption_font())
                    .color(pal.text_secondary),
            );
        });
    });
    ui.add_space(crate::theme::SPACE_8);
}

/// A small rounded label; `lit` in the accent, otherwise grey.
fn chip(ui: &mut egui::Ui, text: &str, lit: bool) {
    let pal = crate::theme::p();
    let (fill, ink) = if lit {
        (pal.primary.gamma_multiply(0.16), pal.primary_text)
    } else {
        (pal.bg_hover, pal.text_secondary)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), crate::theme::caption_font(), ink);
    let size = galley.size() + egui::vec2(16.0, 6.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, crate::theme::RADIUS_CONTROL, fill);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, ink);
}

/// The list of a vault with no entries: what an entry is for, and the
/// button to make the first.
fn empty_state(ui: &mut egui::Ui, new_entry: &mut bool) {
    let pal = crate::theme::p();
    ui.add_space(crate::theme::SPACE_16);
    ui.vertical_centered(|ui| {
        let (mark, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
        ui.painter().rect_filled(
            mark,
            crate::theme::RADIUS_WINDOW,
            pal.primary.gamma_multiply(0.16),
        );
        crate::icons::draw_scaled(
            ui.painter(),
            crate::icons::Icon::Key,
            mark,
            pal.primary_text,
            1.4,
        );
        ui.add_space(crate::theme::SPACE_8);
        ui.label(
            egui::RichText::new("No entries yet")
                .font(crate::theme::section_font())
                .color(pal.text_primary),
        );
        ui.add_space(crate::theme::SPACE_4);
        ui.label(
            egui::RichText::new(
                "An entry keeps a user name and a password (and, for SSH keys, the \
                 key's passphrase). Sessions and folders pick one in Authentication, \
                 so a password changed here changes for all of them.",
            )
            .color(pal.text_secondary),
        );
        ui.add_space(crate::theme::SPACE_12);
        *new_entry |= crate::widgets::primary_button(ui, "Add the First Entry").clicked();
    });
    ui.add_space(crate::theme::SPACE_16);
}

/// A field's label and a line about it, then the field.
fn labelled(ui: &mut egui::Ui, label: &str, about: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(crate::theme::SPACE_4);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.label(egui::RichText::new(label).color(crate::theme::p().text_primary));
    if !about.is_empty() {
        ui.label(
            egui::RichText::new(about)
                .font(crate::theme::caption_font())
                .color(crate::theme::p().text_secondary),
        );
    }
    ui.add_space(2.0);
    add(ui);
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.add_space(crate::theme::SPACE_4);
}

/// A secret's field, with an eye at its end that shows or hides it.
fn secret(ui: &mut egui::Ui, value: &mut String, show: &mut bool, width: f32) {
    ui.horizontal(|ui| {
        let eye_w = crate::icons::BUTTON.x + ui.spacing().item_spacing.x;
        crate::widgets::Field::new(value)
            .password(!*show)
            .mono()
            .width(width - eye_w)
            .show(ui);
        let (icon, tip) = if *show {
            (crate::icons::Icon::EyeOff, "Hide")
        } else {
            (crate::icons::Icon::Eye, "Show")
        };
        if crate::icons::button(ui, icon, false)
            .on_hover_text(tip)
            .clicked()
        {
            *show = !*show;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlocking_shares_the_entries_and_locking_forgets_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::create(
            &vault_path(dir.path()),
            "correct horse",
            KdfCost::for_tests(),
        )
        .unwrap();
        vault
            .put(
                None,
                VaultEntry {
                    name: "NOC".into(),
                    username: "noc".into(),
                    password: "pw".into(),
                    passphrase: String::new(),
                },
            )
            .unwrap();
        let mut ui = VaultUi::new();
        assert!(ui.credentials().is_none());
        ui.master = "wrong horse".into();
        assert!(!ui.unlock(dir.path()));
        assert_eq!(ui.error.as_deref(), Some("Wrong master password."));
        assert!(ui.master.is_empty(), "a wrong password is cleared");
        ui.master = "correct horse".into();
        assert!(ui.unlock(dir.path()));
        assert_eq!(ui.credentials().unwrap()[0].password, "pw");
        assert_eq!(ui.names().unwrap(), ["NOC"]);
        assert!(ui.master.is_empty(), "the master password is not kept");
        ui.lock();
        assert!(ui.credentials().is_none() && !ui.is_unlocked());
    }
}
