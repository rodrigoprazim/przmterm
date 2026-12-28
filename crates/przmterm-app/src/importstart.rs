//! The first step of every import: where from and which file. *Next* opens
//! the step for that source (restoring a backup or importing an export of
//! PrzmTerm's, or the import wizard of another terminal's export), whose
//! *Back* returns here as it was left.

use crate::theme::FitScreen as _;
use std::path::PathBuf;

use eframe::egui;
use przmterm_session::others::Program;

/// What an import reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A backup or export of PrzmTerm's (`.przm`).
    PrzmTerm,
    /// SecureCRT's XML export, or its configuration folder.
    SecureCrt,
    /// PuTTY's sessions exported from the registry (`.reg`), or its
    /// `sessions` folder.
    PuTTY,
    /// MTPuTTY's servers, `mtputty.xml`.
    MtPutty,
    /// Xshell's `Sessions` folder.
    Xshell,
    /// MobaXterm's `MobaXterm.ini`, or sessions exported from it
    /// (`.mxtsessions`).
    MobaXterm,
    /// ZOC's host directory, `HostDirectory.zhd`.
    Zoc,
    /// OpenSSH's client configuration, `~/.ssh/config`.
    SshConfig,
    /// iTerm2's profiles exported as JSON, or its preferences.
    ITerm2,
    /// A Royal TSX or Royal TS document (`.rtsz`).
    RoyalTs,
    /// WezTerm's configuration, `wezterm.lua`.
    WezTerm,
}

impl Source {
    pub const ALL: [Source; 11] = [
        Source::PrzmTerm,
        Source::SecureCrt,
        Source::PuTTY,
        Source::MtPutty,
        Source::Xshell,
        Source::MobaXterm,
        Source::Zoc,
        Source::SshConfig,
        Source::ITerm2,
        Source::RoyalTs,
        Source::WezTerm,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Source::PrzmTerm => "PrzmTerm backup or export",
            Source::SecureCrt => "SecureCRT",
            Source::PuTTY => "PuTTY",
            Source::MtPutty => "MTPuTTY",
            Source::Xshell => "Xshell",
            Source::MobaXterm => "MobaXterm",
            Source::Zoc => "ZOC",
            Source::SshConfig => "SSH config (~/.ssh/config)",
            Source::ITerm2 => "iTerm2",
            Source::RoyalTs if cfg!(target_os = "macos") => "Royal TSX",
            Source::RoyalTs => "Royal TS",
            Source::WezTerm => "WezTerm",
        }
    }

    /// The program, for another terminal's sessions.
    pub fn program(self) -> Option<Program> {
        match self {
            Source::PrzmTerm => None,
            Source::SecureCrt => Some(Program::SecureCrt),
            Source::PuTTY => Some(Program::PuTTY),
            Source::MtPutty => Some(Program::MtPutty),
            Source::Xshell => Some(Program::Xshell),
            Source::MobaXterm => Some(Program::MobaXterm),
            Source::Zoc => Some(Program::Zoc),
            Source::SshConfig => Some(Program::SshConfig),
            Source::ITerm2 => Some(Program::ITerm2),
            Source::RoyalTs => Some(Program::RoyalTs),
            Source::WezTerm => Some(Program::WezTerm),
        }
    }

    /// The name of the field.
    fn field(self) -> &'static str {
        if self == Source::PrzmTerm {
            "File"
        } else {
            "File or folder"
        }
    }

    /// What file to pick, under the choice.
    fn about(self) -> &'static str {
        match self {
            Source::PrzmTerm => {
                "A backup (Back Up Settings) or sessions exported from PrzmTerm, a .przm file."
            }
            Source::SecureCrt => {
                "The export of all settings, an .xml file (File › Export Settings there), or \
                 its Config folder. Sessions, keyword lists, button bars, credentials, host \
                 keys and options come along; passwords stay behind. A folder holding a copy \
                 (a backup, OneDrive…) is looked through."
            }
            Source::PuTTY => {
                "Its key exported from the registry, a .reg file (reg export \
                 HKCU\\Software\\SimonTatham\\PuTTY putty.reg: sessions and host keys), \
                 or the ~/.putty/sessions folder. PuTTY keeps no passwords. A folder \
                 holding a copy (a backup, OneDrive…) is looked through."
            }
            Source::MtPutty => {
                "Its servers, mtputty.xml (in %APPDATA%\\TTYPlus), or servers exported from \
                 it. Its folders come along; SSH, Telnet and serial servers become sessions, \
                 with the port, key, tunnels and a one-line script from their PuTTY command \
                 line; passwords stay behind. The PuTTY sessions it lists are imported from \
                 PuTTY."
            }
            Source::Xshell => {
                "Its export, an .xts file (File › Export there), or its Sessions folder \
                 (NetSarang Computer\\<version>\\Xshell, in Documents). Passwords stay \
                 behind. A folder holding a copy (a backup, OneDrive…) is looked through."
            }
            Source::MobaXterm => {
                "MobaXterm.ini (in %APPDATA%\\MobaXterm, or next to the portable edition), or \
                 sessions exported from it, an .mxtsessions file. Passwords stay behind. A \
                 folder holding a copy (a backup, OneDrive…) is looked through."
            }
            Source::Zoc => {
                if cfg!(target_os = "macos") {
                    "Its export, a .zcfg file (File › Export Configuration there), or its host \
                     directory, HostDirectory.zhd (Options, in Application Support/ZOC<version> Files). \
                     Tabs and folders become folders; passwords stay behind. A folder holding a \
                     copy (a backup, OneDrive…) is looked through."
                } else {
                    "Its export, a .zcfg file (File › Export Configuration there), or its host \
                     directory, HostDirectory.zhd (Options, in Documents\\ZOC<version> Files). Tabs \
                     and folders become folders; passwords stay behind. A folder holding a copy \
                     (a backup, OneDrive…) is looked through."
                }
            }
            Source::SshConfig => {
                "OpenSSH's configuration, ~/.ssh/config: each host named in a Host line \
                 becomes a session, with its address, user, port, key, jump host and tunnels. \
                 Include is followed. A folder holding a copy is looked through."
            }
            Source::ITerm2 => {
                "Its profiles exported as JSON (Settings › Profiles › Other Actions › Save All \
                 Profiles as JSON there), or its preferences, com.googlecode.iterm2.plist. Each \
                 profile that runs ssh becomes a session, in a folder named after its first \
                 tag. A folder holding a copy is looked through."
            }
            Source::RoyalTs => {
                "A document, an .rtsz file saved without a document password. Its folders \
                 come along; terminal connections (SSH and Telnet) become sessions, the others \
                 are listed as not imported; passwords stay behind. A folder holding a copy is \
                 looked through."
            }
            Source::WezTerm => {
                "Its configuration, wezterm.lua, read and never run: the ssh_domains and the \
                 launch menu items that run ssh, as written there. Hosts that are in \
                 ~/.ssh/config too are left out (import them from SSH config); lists built by \
                 code cannot be read."
            }
        }
    }

    fn extensions(self) -> &'static [&'static str] {
        match self {
            Source::PrzmTerm => &[przmterm_session::bundle::EXTENSION],
            Source::SecureCrt => &["xml"],
            Source::PuTTY => &["reg"],
            Source::MtPutty => &["xml"],
            Source::Xshell => &["xts", "xsh"],
            Source::MobaXterm => &["ini", "mxtsessions"],
            Source::Zoc => &["zcfg", "zhd"],
            // `config`, with no extension: any file.
            Source::SshConfig => &[],
            Source::ITerm2 => &["json", "plist"],
            Source::RoyalTs => &["rtsz", "rtsx"],
            Source::WezTerm => &["lua"],
        }
    }

    /// The file dialog's title.
    fn pick_title(self) -> &'static str {
        match self {
            Source::PrzmTerm => "PrzmTerm backup or export",
            Source::SecureCrt => "Exported settings (.xml)",
            Source::PuTTY => "PuTTY sessions (.reg)",
            Source::MtPutty => "MTPuTTY servers (mtputty.xml or an export)",
            Source::Xshell => "Xshell export (.xts) or session (.xsh)",
            Source::MobaXterm => "MobaXterm sessions (.ini, .mxtsessions)",
            Source::Zoc => "ZOC export (.zcfg) or host directory (.zhd)",
            Source::SshConfig => "SSH configuration (config)",
            Source::ITerm2 => "iTerm2 profiles (.json) or preferences (.plist)",
            Source::RoyalTs => "Royal TS document (.rtsz)",
            Source::WezTerm => "WezTerm configuration (wezterm.lua)",
        }
    }
}

/// What the window asks for once it is closed.
pub enum StartResult {
    Open,
    Cancel,
    /// Read this file of this source.
    Next(Source, PathBuf),
    /// Look for other terminals' sessions on this computer.
    Others,
}

#[derive(Clone)]
pub struct ImportStart {
    pub source: Source,
    pub path: String,
    /// Why the file could not be read, under the field.
    pub error: Option<String>,
    /// Pictures of the window with its list of programs open.
    #[cfg(test)]
    open_list: bool,
}

impl ImportStart {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            path: String::new(),
            error: None,
            #[cfg(test)]
            open_list: false,
        }
    }

    /// The file chosen fits the source chosen.
    fn fits(&self) -> bool {
        let path = std::path::Path::new(self.path.trim());
        if path.is_dir() {
            return self.source != Source::PrzmTerm;
        }
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            self.source
                .extensions()
                .iter()
                .any(|x| x.eq_ignore_ascii_case(e))
        })
    }

    pub fn show(&mut self, ctx: &egui::Context) -> StartResult {
        let mut result = StartResult::Open;
        let mut open = true;
        egui::Window::new(crate::theme::window_title(ctx, "Import"))
            .id(egui::Id::unique("import-start"))
            .open(&mut open)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .show_fit(ctx, |ui| {
                let width = crate::theme::dialog_width(ui, 460.0);
                ui.set_width(width);
                // The fields end where the buttons under them end.
                let gap = 12.0;
                let labels = ["Import from", self.source.field()].map(|t| {
                    egui::WidgetText::from(t)
                        .into_galley(
                            ui,
                            Some(egui::TextWrapMode::Extend),
                            f32::INFINITY,
                            egui::TextStyle::Body,
                        )
                        .size()
                        .x
                });
                let field_width = width - labels[0].max(labels[1]) - gap;
                egui::Grid::new("import-start-grid")
                    .num_columns(2)
                    .spacing([gap, 10.0])
                    .show(ui, |ui| {
                        ui.label("Import from");
                        let before = self.source;
                        #[cfg(test)]
                        if self.open_list {
                            let salt = egui::IdSalt::new("import-source");
                            let id = ui.make_persistent_id(salt).with("popup");
                            egui::Popup::open_id(ui.ctx(), id);
                        }
                        // Every program in sight: egui's list stops at 200
                        // points and scrolls, with its bar hidden at rest, so
                        // the last ones looked missing.
                        crate::theme::combo("import-source")
                            .width(field_width)
                            .height(f32::INFINITY)
                            .selected_text(self.source.label())
                            .show_ui(ui, |ui| {
                                for source in Source::ALL {
                                    ui.selectable_value(&mut self.source, source, source.label());
                                }
                            });
                        if self.source != before {
                            self.error = None;
                            if !self.fits() {
                                self.path.clear();
                            }
                        }
                        ui.end_row();
                        ui.label(self.source.field());
                        let source = self.source;
                        let hint = match source {
                            Source::PrzmTerm => "backup.przm",
                            Source::SecureCrt => "export.xml or Config",
                            Source::PuTTY => "putty.reg or sessions",
                            Source::MtPutty => "mtputty.xml",
                            Source::Xshell => "export.xts or Sessions",
                            Source::MobaXterm => "MobaXterm.ini",
                            Source::Zoc => "export.zcfg or HostDirectory.zhd",
                            Source::SshConfig => "~/.ssh/config",
                            Source::ITerm2 => "Profiles.json",
                            Source::RoyalTs => "document.rtsz",
                            Source::WezTerm => "~/.wezterm.lua",
                        };
                        let file = || {
                            let dialog = rfd::FileDialog::new().set_title(source.pick_title());
                            let dialog = if source.extensions().is_empty() {
                                dialog
                            } else {
                                dialog.add_filter(source.label(), source.extensions())
                            };
                            dialog.pick_file().map(|p| p.display().to_string())
                        };
                        let field = if source == Source::PrzmTerm {
                            crate::widgets::path_field_labelled(
                                ui,
                                &mut self.path,
                                hint,
                                field_width,
                                None,
                                "Browse",
                                file,
                            )
                        } else {
                            crate::widgets::path_or_folder_field(
                                ui,
                                &mut self.path,
                                hint,
                                field_width,
                                |pick| match pick {
                                    crate::widgets::Pick::File => file(),
                                    crate::widgets::Pick::Folder => rfd::FileDialog::new()
                                        .set_title(format!(
                                            "A folder with {}'s sessions",
                                            source.label()
                                        ))
                                        .pick_folder()
                                        .map(|p| p.display().to_string()),
                                },
                            )
                        };
                        if field.changed() {
                            self.error = None;
                        }
                        ui.end_row();
                    });
                if let Some(error) = &self.error {
                    ui.add_space(4.0);
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.add_space(4.0);
                // As tall as the longest, so choosing another source does
                // not change the window's size.
                let wrap = ui.available_width();
                let tallest = Source::ALL
                    .iter()
                    .map(|s| {
                        egui::WidgetText::from(egui::RichText::new(s.about()).weak())
                            .into_galley(
                                ui,
                                Some(egui::TextWrapMode::Wrap),
                                wrap,
                                egui::TextStyle::Body,
                            )
                            .size()
                            .y
                    })
                    .fold(0.0, f32::max);
                ui.allocate_ui_with_layout(
                    egui::vec2(wrap, tallest),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_height(tallest);
                        ui.weak(self.source.about());
                    },
                );
                ui.add_space(10.0);
                let ready = !self.path.trim().is_empty();
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let next = ui
                            .add_enabled_ui(ready, |ui| crate::widgets::primary_button(ui, "Next"))
                            .inner;
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ready && (next.clicked() || enter) {
                            result =
                                StartResult::Next(self.source, PathBuf::from(self.path.trim()));
                        }
                        if crate::widgets::secondary_button(ui, "Cancel").clicked() {
                            result = StartResult::Cancel;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let find = crate::icons::icon_text_button(
                                ui,
                                crate::icons::Icon::Search,
                                ui.visuals().text_color(),
                                "Find on This Computer",
                                None,
                                None,
                            );
                            crate::widgets::focus_ring(ui, &find);
                            if find
                                .on_hover_text(
                                    "Look for other terminals' sessions on this computer",
                                )
                                .clicked()
                            {
                                result = StartResult::Others;
                            }
                        });
                    });
                });
            });
        if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            result = StartResult::Cancel;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_gives_the_window_the_same_size() {
        let ctx = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };
        let mut start = ImportStart::new(Source::PrzmTerm);
        let mut sizes = Vec::new();
        for source in Source::ALL {
            start.source = source;
            for _ in 0..3 {
                let mut out = ctx.run_ui(input(), |ui| {
                    start.show(ui.ctx());
                });
                out.textures_delta.clear();
            }
            let size = ctx
                .memory(|m| m.area_rect(egui::Id::unique("import-start")))
                .expect("the window was shown")
                .size();
            sizes.push((source, size));
        }
        let first = sizes[0].1;
        for (source, size) in &sizes {
            assert!(
                (size.x - first.x).abs() < 1.0 && (size.y - first.y).abs() < 1.0,
                "{source:?}: {size:?}, not {first:?}"
            );
        }
    }
}

#[cfg(test)]
mod snapshots {
    use super::*;

    #[test]
    #[ignore = "writes a picture to look at"]
    fn snapshot_start() {
        let mut start = ImportStart::new(Source::Zoc);
        start.path = r"C:\Users\someone\OneDrive\Backup".into();
        let path = crate::snapshot::snapshot("start", egui::vec2(800.0, 520.0), |ctx| {
            start.show(ctx);
        });
        eprintln!("{}", path.display());
        let mut open = ImportStart::new(Source::SecureCrt);
        open.open_list = true;
        let path = crate::snapshot::snapshot("start-list", egui::vec2(800.0, 620.0), |ctx| {
            open.show(ctx);
        });
        eprintln!("{}", path.display());
    }
}
